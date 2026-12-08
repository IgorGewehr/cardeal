//! O despacho: a trait [`Modulo`], os traits [`Comando`]/[`Consulta`], o [`Registro`] onde
//! um módulo declara seus manipuladores e o [`Despachante`] que os executa.
//!
//! `docs/04-pilar-modularidade.md` §3 e `docs/contratos-internos.md` §4. O fluxo de um
//! comando é sempre o mesmo (`docs/15-convencoes-codigo.md` §3):
//!
//! 1. O transporte entrega `(nome, carga)` ao [`Despachante`].
//! 2. O despachante confere que o **módulo dono está ativo** na empresa e chama
//!    [`cardeal_auth::autorizar`] — permissão **e** escopo (`docs/08 §3.5`: o servidor é a
//!    fonte de verdade).
//! 3. Passa um fecho a [`Escritor::executar`]: desserializa a carga no tipo concreto `C`,
//!    roda `C::executar(&Ctx, &mut UnidadeDeTrabalho)` dentro do `SAVEPOINT` da tarefa,
//!    serializa a saída.
//! 4. Um erro de domínio desfaz o `SAVEPOINT` e sobe intacto (via
//!    [`ErroArmazenamento::Dominio`](cardeal_storage::ErroArmazenamento)).
//!
//! Consultas seguem o mesmo caminho, mas sobre o [`Leitor`](cardeal_storage::Leitor) e sem
//! transação.
//!
//! ## O que ainda não está aqui
//!
//! `Ctx::contas()` (espera um resolvedor não-genérico em `cardeal-ledger`), `Registro`
//! para assinaturas de evento / tarefas agendadas / portas / itens do Pulso, replay de
//! e replay de idempotência.
//!
//! ## Auditoria
//!
//! Comando com `Comando::AUDITA` grava, na mesma transação, uma linha na trilha encadeada por
//! hash (`nucleo_auditoria`): quem, quando, o nome do comando e a permissão que ele exige.
//! **Nunca a carga**: há comandos com hash de senha e certificado, e a trilha é lida por
//! quem administra a empresa.

use std::collections::HashMap;
use std::sync::Arc;

use cardeal_auth::{autorizar, AutorizacoesEfetivas, Escopo, Sessao, ValorLimite};
use cardeal_kernel::{ChaveIdempotencia, CodigoErro, Data, Erro, Fuso, Id, Instante, Resultado};
use cardeal_storage::{
    ConjuntoMigracoes, ContextoEscrita, ErroArmazenamento, Escritor, Leitor, UnidadeDeTrabalho,
};
use rusqlite::Connection;

use crate::contrato::{Comando, Consulta};
use crate::manifesto::Manifesto;
use crate::permissao::Risco;
use crate::recursos::Recursos;
use crate::registro::ConjuntoEfetivo;

/// O contexto de execução de um comando ou consulta: quem, onde, quando — e o que a
/// empresa tem ativo. Ver `docs/contratos-internos.md` §4.
#[derive(Debug, Clone)]
pub struct Ctx {
    /// A empresa (o CNPJ) em que se age.
    pub empresa: Id,
    /// A organização (o id da matriz): **dona dos cadastros do grupo** — clientes,
    /// fornecedores e catálogo de produtos são da organização, não de um CNPJ (ADR-0017).
    /// Com um CNPJ só, é a própria `empresa`.
    pub organizacao: Id,
    /// O usuário responsável.
    pub usuario: Id,
    /// O dispositivo de origem.
    pub dispositivo: Id,
    /// A sessão.
    pub sessao: Id,
    /// O instante da operação.
    pub agora: Instante,
    /// O fuso da empresa.
    pub fuso: Fuso,
    /// O id de correlação, para rastrear a operação ponta a ponta.
    pub correlacao: Id,
    conjunto: Arc<ConjuntoEfetivo>,
    autorizacoes: Arc<AutorizacoesEfetivas>,
    recursos: Arc<Recursos>,
}

impl Ctx {
    /// O recurso do tipo `T` que o motor injetou (o cofre de segredos, o provedor fiscal...).
    ///
    /// # Errors
    /// [`CodigoErro::ESTADO_INVALIDO`] se esta instalação não configurou o recurso.
    pub fn recurso<T: Send + Sync + 'static>(&self) -> Resultado<Arc<T>> {
        self.recursos.obter::<T>().ok_or_else(|| {
            Erro::novo(
                CodigoErro::ESTADO_INVALIDO,
                format!(
                    "recurso não configurado nesta instalação: {}",
                    std::any::type_name::<T>()
                ),
            )
        })
    }

    /// A data corrente, no fuso da empresa.
    #[must_use]
    pub fn hoje(&self) -> Data {
        self.agora.data(self.fuso)
    }

    /// Verdadeiro se o módulo está ativo na empresa.
    #[must_use]
    pub fn ativo(&self, modulo: &str) -> bool {
        self.conjunto.modulo_ativo(modulo)
    }

    /// Verdadeiro se o submódulo está ativo na empresa.
    #[must_use]
    pub fn submodulo_ativo(&self, modulo: &str, submodulo: &str) -> bool {
        self.conjunto.submodulo_ativo(modulo, submodulo)
    }

    /// Verdadeiro se a sessão concede a permissão — para o comando checar um poder
    /// secundário (ex.: ver custo enquanto vende).
    #[must_use]
    pub fn concede(&self, permissao: &str) -> bool {
        self.autorizacoes.concede(permissao)
    }

    /// O limite quantitativo associado a uma chave (`docs/08 §3.4`) — o comando decide
    /// entre barrar e escalar ao supervisor.
    #[must_use]
    pub fn limite(&self, chave: &str) -> Option<ValorLimite> {
        self.autorizacoes.limite(chave)
    }

    /// O conjunto efetivo de módulos da empresa.
    #[must_use]
    pub fn conjunto(&self) -> &ConjuntoEfetivo {
        &self.conjunto
    }

    /// Monta um `Ctx` a partir de uma sessão e um ambiente já resolvidos — sem passar pelo
    /// nome de comando do [`Despachante`].
    ///
    /// [`Self::executar_comando`] chama isto por baixo dos panos; existe como construtor
    /// público para quem precisa de um `Ctx` de verdade (empresa/conjunto/autorizações reais,
    /// nada de permissivo) fora do lookup por nome — hoje, funções `pub fn` de um módulo que
    /// chamam direto a `pub fn comum` de outro dentro da mesma transação, mas que não são
    /// elas próprias um [`Comando`] porque dependem de algo que o despacho ainda não injeta
    /// (`docs/contratos-internos.md` §4, "adiado": `Ctx::porta()`) — ex.: as funções de
    /// importação fiscal do `mod-compras`, chamadas por um teste de integração hoje e, no
    /// futuro, por uma tarefa agendada. Continua exigindo um [`Escritor::executar`] em volta
    /// para obter a `UnidadeDeTrabalho` — não é um atalho para fora da transação.
    #[must_use]
    pub fn de_sessao(sessao: &Sessao, ambiente: &Ambiente) -> Self {
        montar_ctx(sessao, ambiente)
    }
}

/// Um módulo de negócio, do ponto de vista do motor. Ver `docs/contratos-internos.md` §4.
pub trait Modulo: Send + Sync + 'static {
    /// O manifesto estático do módulo.
    fn manifesto(&self) -> &'static Manifesto;

    /// As migrações de esquema que o módulo traz.
    fn migracoes(&self) -> ConjuntoMigracoes;

    /// Declara os comandos e consultas do módulo no [`Registro`].
    ///
    /// # Errors
    /// Um erro de configuração do módulo (raro; a maioria dos módulos devolve `Ok`).
    fn registrar(&self, registro: &mut Registro) -> Resultado<()>;

    /// O que o módulo grava numa empresa recém-criada, na mesma transação que cria a empresa
    /// (depois do plano de contas base) — por exemplo, o plano gerencial e as categorias do
    /// financeiro. `None` (o padrão) = nada a semear.
    fn semeadura_da_empresa(&self) -> Option<SemeaduraDaEmpresa> {
        None
    }
}

/// Semeia os dados iniciais de um módulo numa empresa nova ([`Modulo::semeadura_da_empresa`]).
/// Ponteiro de função (não closure): o motor guarda e chama de dentro da transação de criação.
pub type SemeaduraDaEmpresa = fn(&mut UnidadeDeTrabalho<'_>, Id) -> Resultado<()>;

type ExecutorComando = Arc<
    dyn Fn(&Ctx, &mut UnidadeDeTrabalho, &[u8]) -> Result<Vec<u8>, ErroArmazenamento> + Send + Sync,
>;

type ExecutorConsulta =
    Arc<dyn Fn(&Ctx, &Connection, &[u8]) -> Result<Vec<u8>, ErroArmazenamento> + Send + Sync>;

type ExecutorTarefa = Arc<dyn Fn(&ContextoTarefa<'_>) -> Resultado<String> + Send + Sync>;

struct EntradaTarefa {
    permissao: &'static str,
    executor: ExecutorTarefa,
}

/// O que uma tarefa recebe: o [`Ctx`] da sessão e acesso direto à leitura e à escrita — para o
/// trabalho que **não cabe numa transação** (ler, falar com a rede, gravar o resultado), como a
/// transmissão fiscal. Roda no processo do motor (desktop ou servidor), nunca pela rede: os
/// segredos que a tarefa abre (certificado) não saem dali.
pub struct ContextoTarefa<'a> {
    /// O contexto da sessão que pediu a tarefa.
    pub ctx: Ctx,
    sessao: &'a Sessao,
    ambiente: &'a Ambiente,
    leitor: &'a Leitor,
    escritor: &'a Escritor,
}

impl ContextoTarefa<'_> {
    /// Uma leitura sobre o pool de leitura.
    ///
    /// # Errors
    /// O erro do fecho, ou o do armazenamento.
    pub fn ler<T>(&self, f: impl FnOnce(&Connection) -> Resultado<T>) -> Resultado<T> {
        match self
            .leitor
            .consultar(|c| f(c).map_err(ErroArmazenamento::from))
        {
            Ok(v) => Ok(v),
            Err(ErroArmazenamento::Dominio(e)) => Err(e),
            Err(outro) => Err(Erro::de_dominio(&outro)),
        }
    }

    /// Uma escrita: uma transação do escritor, com o mesmo contexto de escrita de um comando
    /// da sessão (autoria, correlação).
    ///
    /// # Errors
    /// O erro do fecho (desfaz a transação), ou o do armazenamento.
    pub fn escrever<T, F>(&self, f: F) -> Resultado<T>
    where
        F: for<'u> FnOnce(&mut UnidadeDeTrabalho<'u>) -> Resultado<T> + Send + 'static,
        T: Send + 'static,
    {
        let mut cte = ContextoEscrita::novo(
            self.ambiente.empresa,
            self.sessao.usuario,
            self.sessao.dispositivo,
            self.sessao.id,
        )
        .da_organizacao(self.ambiente.organizacao);
        cte.agora = Instante::agora();
        cte.correlacao = self.ctx.correlacao;
        match self
            .escritor
            .executar(cte, move |uow| f(uow).map_err(ErroArmazenamento::from))
        {
            Ok(confirmado) => Ok(confirmado.valor),
            Err(ErroArmazenamento::Dominio(e)) => Err(e),
            Err(outro) => Err(Erro::de_dominio(&outro)),
        }
    }
}

struct EntradaComando {
    /// O tipo Rust registrado sob o nome (`std::any::type_name`), para conferir quem chama.
    tipo: &'static str,
    permissao: &'static str,
    risco: Risco,
    audita: bool,
    executor: ExecutorComando,
}

struct EntradaConsulta {
    tipo: &'static str,
    permissao: &'static str,
    executor: ExecutorConsulta,
}

/// Onde um módulo declara seus manipuladores. Estilo encadeável; erros de declaração
/// (nome repetido) são acumulados e checados por [`Despachante::construir`].
#[derive(Default)]
pub struct Registro {
    comandos: HashMap<&'static str, EntradaComando>,
    consultas: HashMap<&'static str, EntradaConsulta>,
    tarefas: HashMap<&'static str, EntradaTarefa>,
    erros: Vec<String>,
}

impl Registro {
    /// Um registro vazio.
    #[must_use]
    pub fn novo() -> Self {
        Self::default()
    }

    /// Declara um comando sob o nome versionado `nome` (ex.: `"financeiro.baixar_parcela.v1"`).
    pub fn comando<C: Comando>(&mut self, nome: &'static str) -> &mut Self {
        let executor: ExecutorComando =
            Arc::new(|ctx: &Ctx, uow: &mut UnidadeDeTrabalho, carga: &[u8]| {
                let cmd: C = postcard::from_bytes(carga).map_err(carga_invalida)?;
                let saida = cmd.executar(ctx, uow)?;
                postcard::to_stdvec(&saida).map_err(saida_invalida)
            });
        if self
            .comandos
            .insert(
                nome,
                EntradaComando {
                    tipo: std::any::type_name::<C>(),
                    permissao: C::PERMISSAO,
                    risco: C::RISCO,
                    audita: C::AUDITA,
                    executor,
                },
            )
            .is_some()
        {
            self.erros
                .push(format!("comando \"{nome}\" declarado duas vezes"));
        }
        self
    }

    /// Declara uma tarefa sob o nome `nome`, exigindo `permissao` de quem a pede. A tarefa
    /// devolve um resumo em texto (para log e tela). Não é exposta pela rede.
    pub fn tarefa<F>(&mut self, nome: &'static str, permissao: &'static str, f: F) -> &mut Self
    where
        F: Fn(&ContextoTarefa<'_>) -> Resultado<String> + Send + Sync + 'static,
    {
        if self
            .tarefas
            .insert(
                nome,
                EntradaTarefa {
                    permissao,
                    executor: Arc::new(f),
                },
            )
            .is_some()
        {
            self.erros
                .push(format!("tarefa \"{nome}\" declarada duas vezes"));
        }
        self
    }

    /// Declara uma consulta sob o nome `nome`.
    pub fn consulta<Q: Consulta>(&mut self, nome: &'static str) -> &mut Self {
        let executor: ExecutorConsulta =
            Arc::new(|ctx: &Ctx, conexao: &Connection, carga: &[u8]| {
                let q: Q = postcard::from_bytes(carga).map_err(carga_invalida)?;
                let saida = q.executar(ctx, conexao)?;
                postcard::to_stdvec(&saida).map_err(saida_invalida)
            });
        if self
            .consultas
            .insert(
                nome,
                EntradaConsulta {
                    tipo: std::any::type_name::<Q>(),
                    permissao: Q::PERMISSAO,
                    executor,
                },
            )
            .is_some()
        {
            self.erros
                .push(format!("consulta \"{nome}\" declarada duas vezes"));
        }
        self
    }
}

#[allow(clippy::needless_pass_by_value)] // usado como `.map_err(carga_invalida)`
fn carga_invalida(e: postcard::Error) -> ErroArmazenamento {
    Erro::novo(
        CodigoErro::ENTRADA_INVALIDA,
        format!("carga do comando/consulta inválida: {e}"),
    )
    .into()
}

#[allow(clippy::needless_pass_by_value)] // usado como `.map_err(saida_invalida)`
fn saida_invalida(e: postcard::Error) -> ErroArmazenamento {
    Erro::novo(
        CodigoErro::FALHA_INTERNA,
        format!("falha ao serializar a saída: {e}"),
    )
    .into()
}

/// O que a empresa tem ativo — resolvido uma vez (por `RegistroModulos::resolver`) e
/// reusado em cada despacho.
#[derive(Debug, Clone)]
pub struct Ambiente {
    empresa: Id,
    organizacao: Id,
    conjunto: Arc<ConjuntoEfetivo>,
    fuso: Fuso,
    recursos: Arc<Recursos>,
}

impl Ambiente {
    /// Monta o ambiente de uma empresa a partir do seu conjunto efetivo. Fuso padrão:
    /// Brasília (`docs/06 §1`).
    #[must_use]
    pub fn novo(empresa: Id, conjunto: ConjuntoEfetivo) -> Self {
        Self {
            empresa,
            organizacao: empresa,
            conjunto: Arc::new(conjunto),
            fuso: Fuso::BRASILIA,
            recursos: Arc::default(),
        }
    }

    /// Como [`Self::novo`], com um conjunto efetivo já compartilhado — muitas empresas com a
    /// mesma distribuição (o servidor multi-tenant, ADR-0016) apontam para o mesmo conjunto em
    /// vez de cada uma guardar uma cópia.
    #[must_use]
    pub fn compartilhado(empresa: Id, conjunto: Arc<ConjuntoEfetivo>) -> Self {
        Self {
            empresa,
            organizacao: empresa,
            conjunto,
            fuso: Fuso::BRASILIA,
            recursos: Arc::default(),
        }
    }

    /// Fixa a organização (a matriz) de um CNPJ que não é ela (ADR-0017).
    #[must_use]
    pub const fn com_organizacao(mut self, organizacao: Id) -> Self {
        self.organizacao = organizacao;
        self
    }

    /// Fixa os recursos da instalação ([`Recursos`]) que os manipuladores podem pedir.
    #[must_use]
    pub fn com_recursos(mut self, recursos: Arc<Recursos>) -> Self {
        self.recursos = recursos;
        self
    }

    /// Fixa o fuso da empresa.
    #[must_use]
    pub const fn com_fuso(mut self, fuso: Fuso) -> Self {
        self.fuso = fuso;
        self
    }

    /// A empresa.
    #[must_use]
    pub const fn empresa(&self) -> Id {
        self.empresa
    }
}

fn conferir_tipo(nome: &str, registrado: Option<&str>, enviado: &str) -> Resultado<()> {
    match registrado {
        Some(tipo) if tipo != enviado => Err(Erro::novo(
            CodigoErro::FALHA_INTERNA,
            format!("\"{nome}\" espera {tipo}, mas recebeu {enviado}"),
        )),
        _ => Ok(()),
    }
}

/// Executa comandos e consultas por nome, resolvendo autorização e transação. Construído
/// uma vez no boot a partir dos módulos compilados.
pub struct Despachante {
    comandos: HashMap<&'static str, EntradaComando>,
    consultas: HashMap<&'static str, EntradaConsulta>,
    tarefas: HashMap<&'static str, EntradaTarefa>,
}

impl std::fmt::Debug for Despachante {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Despachante")
            .field("comandos", &self.comandos.len())
            .field("consultas", &self.consultas.len())
            .field("tarefas", &self.tarefas.len())
            .finish()
    }
}

impl Despachante {
    /// Coleta os manipuladores de todos os módulos.
    ///
    /// # Errors
    /// [`CodigoErro::DUPLICADO`] se dois módulos declaram o mesmo nome de comando/consulta,
    /// ou o erro que um `Modulo::registrar` devolver.
    pub fn construir(modulos: &[&dyn Modulo]) -> Resultado<Self> {
        let mut registro = Registro::novo();
        for m in modulos {
            m.registrar(&mut registro)?;
        }
        if let Some(erro) = registro.erros.first() {
            return Err(Erro::novo(CodigoErro::DUPLICADO, erro.clone()));
        }
        Ok(Self {
            comandos: registro.comandos,
            consultas: registro.consultas,
            tarefas: registro.tarefas,
        })
    }

    /// Quantos comandos e consultas foram registrados.
    #[must_use]
    pub fn total(&self) -> (usize, usize) {
        (self.comandos.len(), self.consultas.len())
    }

    /// Verdadeiro se um comando com esse nome está registrado.
    #[must_use]
    pub fn tem_comando(&self, nome: &str) -> bool {
        self.comandos.contains_key(nome)
    }

    /// Verdadeiro se uma tarefa com esse nome está registrada.
    #[must_use]
    pub fn tem_tarefa(&self, nome: &str) -> bool {
        self.tarefas.contains_key(nome)
    }

    /// Verdadeiro se uma consulta com esse nome está registrada.
    #[must_use]
    pub fn tem_consulta(&self, nome: &str) -> bool {
        self.consultas.contains_key(nome)
    }

    /// Confere que `C` é o tipo registrado sob o comando `nome`. Com o `postcard` (que não
    /// descreve os campos), um tipo trocado pode desserializar lixo em vez de falhar.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] quando o nome existe e o tipo é outro.
    pub fn conferir_tipo_do_comando<C: Comando>(&self, nome: &str) -> Resultado<()> {
        conferir_tipo(
            nome,
            self.comandos.get(nome).map(|e| e.tipo),
            std::any::type_name::<C>(),
        )
    }

    /// Como [`Self::conferir_tipo_do_comando`], para as consultas.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] quando o nome existe e o tipo é outro.
    pub fn conferir_tipo_da_consulta<Q: Consulta>(&self, nome: &str) -> Resultado<()> {
        conferir_tipo(
            nome,
            self.consultas.get(nome).map(|e| e.tipo),
            std::any::type_name::<Q>(),
        )
    }

    /// O risco e o flag de auditoria de um comando — o transporte usa para decidir
    /// confirmação extra e a auditoria para saber se registra a operação.
    #[must_use]
    pub fn metadados_comando(&self, nome: &str) -> Option<(Risco, bool)> {
        self.comandos.get(nome).map(|e| (e.risco, e.audita))
    }

    /// Executa um comando: confere módulo ativo, autoriza, roda na transação do escritor.
    /// A carga e a saída são `postcard`.
    ///
    /// # Errors
    /// - [`CodigoErro::NAO_ENCONTRADO`] se o comando não existe.
    /// - [`CodigoErro::ESTADO_INVALIDO`] se o módulo dono está inativo na empresa.
    /// - O erro de [`cardeal_auth::autorizar`] (sem permissão / fora do escopo).
    /// - Qualquer erro de domínio do próprio comando.
    pub fn executar_comando(
        &self,
        nome: &str,
        carga: &[u8],
        sessao: &Sessao,
        ambiente: &Ambiente,
        escritor: &Escritor,
    ) -> Resultado<Vec<u8>> {
        self.executar_comando_idempotente(nome, carga, None, sessao, ambiente, escritor)
    }

    /// Como [`Self::executar_comando`], com chave de idempotência: se o mesmo comando já foi
    /// confirmado com esta chave, devolve a resposta gravada **sem executar de novo**; senão,
    /// executa e grava a resposta na mesma transação (`docs/09-protocolo-api.md` §1, princípio
    /// 3). É o caminho de todo comando que chega pela rede, onde reenvio é rotina.
    ///
    /// # Errors
    /// Como [`Self::executar_comando`]; e `DUPLICADO` se a chave já foi usada por outro comando.
    pub fn executar_comando_idempotente(
        &self,
        nome: &str,
        carga: &[u8],
        chave: Option<ChaveIdempotencia>,
        sessao: &Sessao,
        ambiente: &Ambiente,
        escritor: &Escritor,
    ) -> Resultado<Vec<u8>> {
        let entrada = self
            .comandos
            .get(nome)
            .ok_or_else(|| nao_encontrado("comando", nome))?;

        verificar_acesso(entrada.permissao, sessao, ambiente)?;

        let ctx = montar_ctx(sessao, ambiente);
        let executor = Arc::clone(&entrada.executor);
        let carga = carga.to_vec();
        let auditoria = entrada.audita.then_some(entrada.permissao);

        let mut cte = ContextoEscrita::novo(
            ambiente.empresa,
            sessao.usuario,
            sessao.dispositivo,
            sessao.id,
        )
        .da_organizacao(ambiente.organizacao);
        cte.agora = ctx.agora;
        cte.correlacao = ctx.correlacao;
        cte.chave = chave;
        let nome = nome.to_owned();

        let trabalho = move |uow: &mut UnidadeDeTrabalho<'_>| {
            if let Some(resposta) = uow.resposta_idempotente(&nome)? {
                return Ok(resposta);
            }
            let resposta = executor(&ctx, uow, &carga)?;
            if let Some(permissao) = auditoria {
                uow.auditar(cardeal_storage::RegistroAuditoria {
                    acao: nome.clone(),
                    entidade: permissao.to_owned(),
                    entidade_id: None,
                    antes: None,
                    depois: None,
                })?;
            }
            uow.gravar_resposta_idempotente(&nome, &resposta)?;
            // Toda alteração entra no fluxo de tempo real, na mesma transação.
            uow.registrar_alteracao(&nome)?;
            Ok(resposta)
        };
        match escritor.executar(cte, trabalho) {
            Ok(confirmado) => Ok(confirmado.valor),
            Err(ErroArmazenamento::Dominio(e)) => Err(e),
            Err(outro) => Err(Erro::de_dominio(&outro)),
        }
    }

    /// Executa uma consulta: confere módulo ativo, autoriza, roda sobre o pool de leitura.
    ///
    /// # Errors
    /// Como [`Self::executar_comando`], menos a parte transacional.
    pub fn executar_consulta(
        &self,
        nome: &str,
        carga: &[u8],
        sessao: &Sessao,
        ambiente: &Ambiente,
        leitor: &Leitor,
    ) -> Resultado<Vec<u8>> {
        let entrada = self
            .consultas
            .get(nome)
            .ok_or_else(|| nao_encontrado("consulta", nome))?;

        verificar_acesso(entrada.permissao, sessao, ambiente)?;

        let ctx = montar_ctx(sessao, ambiente);
        let executor = Arc::clone(&entrada.executor);

        match leitor.consultar(move |conexao| executor(&ctx, conexao, carga)) {
            Ok(saida) => Ok(saida),
            Err(ErroArmazenamento::Dominio(e)) => Err(e),
            Err(outro) => Err(Erro::de_dominio(&outro)),
        }
    }
}

impl Despachante {
    /// Executa uma tarefa: confere módulo ativo e permissão e roda o manipulador com acesso a
    /// leitura e escrita (ver [`ContextoTarefa`]).
    ///
    /// # Errors
    /// [`CodigoErro::NAO_ENCONTRADO`] se a tarefa não existe; o erro de acesso; o da tarefa.
    pub fn executar_tarefa(
        &self,
        nome: &str,
        sessao: &Sessao,
        ambiente: &Ambiente,
        leitor: &Leitor,
        escritor: &Escritor,
    ) -> Resultado<String> {
        let entrada = self
            .tarefas
            .get(nome)
            .ok_or_else(|| nao_encontrado("tarefa", nome))?;
        verificar_acesso(entrada.permissao, sessao, ambiente)?;
        let contexto = ContextoTarefa {
            ctx: montar_ctx(sessao, ambiente),
            sessao,
            ambiente,
            leitor,
            escritor,
        };
        (entrada.executor)(&contexto)
    }
}

fn verificar_acesso(permissao: &str, sessao: &Sessao, ambiente: &Ambiente) -> Resultado<()> {
    let modulo = permissao.split('.').next().unwrap_or(permissao);
    if !ambiente.conjunto.modulo_ativo(modulo) {
        return Err(Erro::novo(
            CodigoErro::ESTADO_INVALIDO,
            format!("o módulo \"{modulo}\" não está ativo nesta empresa"),
        ));
    }
    autorizar(
        sessao,
        permissao,
        &Escopo::empresa_inteira(ambiente.empresa),
    )
    .map_err(|e| Erro::de_dominio(&e))
}

fn montar_ctx(sessao: &Sessao, ambiente: &Ambiente) -> Ctx {
    Ctx {
        empresa: ambiente.empresa,
        organizacao: ambiente.organizacao,
        usuario: sessao.usuario,
        dispositivo: sessao.dispositivo,
        sessao: sessao.id,
        agora: Instante::agora(),
        fuso: ambiente.fuso,
        correlacao: Id::novo(),
        conjunto: Arc::clone(&ambiente.conjunto),
        autorizacoes: Arc::new(sessao.autorizacoes().clone()),
        recursos: Arc::clone(&ambiente.recursos),
    }
}

fn nao_encontrado(especie: &str, nome: &str) -> Erro {
    Erro::novo(
        CodigoErro::NAO_ENCONTRADO,
        format!("{especie} \"{nome}\" não está registrado"),
    )
}

#[cfg(test)]
mod testes;
