//! [`MotorLocal`]: abertura, primeiro acesso, autenticação e despacho.

use std::path::Path;
use std::sync::Arc;

use cardeal_auth::{Papel, PoliticaSenha, RepositorioAuth, Sessao, Usuario};
use cardeal_kernel::{ChaveIdempotencia, CodigoErro, Erro, Fuso, Id, Instante, Resultado};
use cardeal_ledger::semear_plano_padrao;
use cardeal_modkit::{Ambiente, Comando, Consulta, Modulo, PedidoAtivacao, Recursos};
use cardeal_storage::{Armazenamento, ConfigArmazenamento, ContextoEscrita, ErroArmazenamento};
use rusqlite::OptionalExtension;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::acesso::{
    autenticar_usuario, sessao_de_usuario_ativo, sincronizar_papeis_de_fabrica,
    sincronizar_papel_admin,
};
use crate::plano::Plano;
use crate::{como_erro_armazenamento, erro_armazenamento};

/// O motor rodando embutido no processo do desktop: armazenamento, despacho e o conjunto
/// efetivo de módulos de uma única empresa.
pub struct MotorLocal {
    pub(crate) arm: Armazenamento,
    pub(crate) plano: Arc<Plano>,
    pub(crate) ambiente: Ambiente,
    pub(crate) empresa: Id,
    pub(crate) dispositivo: Id,
    pub(crate) recursos: Arc<Recursos>,
    /// O CNPJ em que a tela está (ADR-0017): o que os dados cadastrais, a identidade e os
    /// usuários de [`MotorLocal::empresa_resumo`] e companhia mostram. `None`: a matriz.
    pub(crate) ativa: std::sync::Mutex<Option<Id>>,
}

/// Uma sessão autenticada — o que uma tela guarda depois do login para chamar `executar`/
/// `consultar`.
pub struct SessaoLocal {
    pub(crate) sessao: Sessao,
}

impl SessaoLocal {
    /// A empresa (CNPJ) em que a sessão age — numa organização com vários, cada sessão é de
    /// uma (ADR-0017).
    #[must_use]
    pub const fn empresa(&self) -> Id {
        self.sessao.escopo.empresa
    }

    /// O id do usuário autenticado.
    #[must_use]
    pub const fn usuario(&self) -> Id {
        self.sessao.usuario
    }

    /// Se a sessão concede esta permissão — para conferir um supervisor que se identificou por
    /// cima do operador (`docs/modulos/pdv.md` §11 regra 3) antes de agir em nome dele.
    #[must_use]
    pub fn concede(&self, permissao: &str) -> bool {
        self.sessao.autorizacoes().concede(permissao)
    }

    /// Todas as permissões concedidas, em ordem.
    pub fn permissoes(&self) -> impl Iterator<Item = &str> {
        self.sessao.autorizacoes().iter()
    }
}

impl MotorLocal {
    /// Abre (criando se preciso) o arquivo local, migra o núcleo + o razão + os módulos
    /// dados, e resolve o conjunto efetivo da empresa a partir do pedido de ativação.
    ///
    /// A empresa principal (a matriz) é lida de `nucleo_empresa` se já existir (base reaberta
    /// numa sessão posterior) ou gerada agora — só é persistida de fato quando
    /// [`Self::configurar_inicial`] gravar a linha. Uma base é uma organização: pode ter
    /// outros CNPJs ([`Self::adicionar_empresa`], ADR-0017).
    ///
    /// # Errors
    /// Erro de abertura/migração do armazenamento, ou manifesto/dependência inválida ao
    /// resolver o conjunto efetivo.
    pub fn abrir(
        caminho: &Path,
        modulos: &[&dyn Modulo],
        pedido: &PedidoAtivacao,
    ) -> Resultado<Self> {
        Self::abrir_com(ConfigArmazenamento::arquivo(caminho), modulos, pedido)
    }

    /// Como [`Self::abrir`], com a configuração de armazenamento explícita.
    ///
    /// # Errors
    /// Como [`Self::abrir`].
    pub fn abrir_com(
        cfg: ConfigArmazenamento,
        modulos: &[&dyn Modulo],
        pedido: &PedidoAtivacao,
    ) -> Resultado<Self> {
        Self::abrir_com_plano(cfg, &Plano::preparar(modulos, pedido)?)
    }

    /// Abre uma base sobre um [`Plano`] já preparado — o caminho do servidor multi-tenant, que
    /// prepara o plano uma vez e abre cada empresa com [`ConfigArmazenamento::servidor`]
    /// (ADR-0016).
    ///
    /// # Errors
    /// Erro de abertura/migração do armazenamento.
    pub fn abrir_com_plano(cfg: ConfigArmazenamento, plano: &Arc<Plano>) -> Resultado<Self> {
        let arm = Armazenamento::abrir(cfg).map_err(erro_armazenamento)?;
        // Mesma impressão do plano que a última abertura verificou: o programa não mudou desde
        // então, e migrações + sincronização do admin não têm o que fazer (~5 ms a menos na
        // abertura a frio de cada empresa no servidor).
        let em_dia = impressao_gravada(&arm)? == Some(plano.impressao);
        if !em_dia {
            arm.migrar(&plano.migracoes).map_err(erro_armazenamento)?;
        }

        let empresa_persistida = arm
            .leitor()
            .consultar(|c| {
                // A matriz: a empresa sem `matriz` (a primeira criada, em caso de dúvida).
                c.query_row(
                    "SELECT id FROM nucleo_empresa ORDER BY matriz IS NOT NULL, rowid LIMIT 1",
                    [],
                    |r| r.get::<_, Vec<u8>>(0),
                )
                .optional()
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            })
            .map_err(erro_armazenamento)?
            .and_then(|bytes| <[u8; 16]>::try_from(bytes).ok())
            .map(Id::de_bytes);
        let empresa = empresa_persistida.unwrap_or_else(Id::novo);

        // Auto-heal: uma base criada numa versão anterior tem o papel "Administrador" com um
        // catálogo de permissões defasado — o admin fica travado fora das telas novas com
        // "Sem permissão para ...". A cada abertura, completa esse papel com o que faltar do
        // catálogo atual dos módulos ativos (só adiciona; nunca remove).
        if !em_dia && empresa_persistida.is_some() {
            for e in crate::organizacao::ids_das_empresas(&arm)? {
                sincronizar_papel_admin(&arm, e, &plano.conjunto)?;
                sincronizar_papeis_de_fabrica(&arm, e, &plano.conjunto)?;
            }
            // Só depois de tudo verificado — e só com empresa: uma base nova ainda passa pelo
            // primeiro acesso, e a próxima abertura precisa sincronizar o admin criado nele.
            gravar_impressao(&arm, empresa, plano.impressao)?;
        }

        Ok(Self {
            arm,
            ambiente: ambiente_de(empresa, plano),
            plano: Arc::clone(plano),
            empresa,
            dispositivo: Id::novo(),
            recursos: Arc::default(),
            ativa: std::sync::Mutex::default(),
        })
    }

    /// Verdadeiro se a base é nova — nenhuma empresa cadastrada ainda, então a tela deve
    /// oferecer o assistente de primeiro acesso em vez do login.
    ///
    /// # Errors
    /// Erro de leitura do armazenamento.
    pub fn precisa_de_configuracao_inicial(&self) -> Resultado<bool> {
        let total: i64 = self
            .arm
            .leitor()
            .consultar(|c| {
                c.query_row("SELECT COUNT(*) FROM nucleo_empresa", [], |r| r.get(0))
                    .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            })
            .map_err(erro_armazenamento)?;
        Ok(total == 0)
    }

    /// O primeiro acesso: cadastra a empresa, semeia o plano de contas padrão, e cria o
    /// administrador com todas as permissões que o conjunto efetivo já resolveu. Devolve o id
    /// do administrador criado.
    ///
    /// # Errors
    /// Erro de escrita, ou [`cardeal_auth::ErroAuth`] se a senha viola a política.
    pub fn configurar_inicial(
        &self,
        razao_social: &str,
        cnpj: &str,
        admin_login: &str,
        admin_nome: &str,
        admin_senha: &str,
    ) -> Resultado<Id> {
        let empresa = self.empresa;
        let permissoes: Vec<String> = self
            .plano
            .conjunto
            .permissoes
            .iter()
            .map(|p| (*p).to_string())
            .collect();
        let razao_social = razao_social.to_string();
        let cnpj = cnpj.to_string();
        let admin_login = admin_login.to_string();
        let admin_nome = admin_nome.to_string();
        let admin_senha = admin_senha.to_string();

        let semeaduras = self.plano.semeaduras.clone();
        let ctx = ContextoEscrita::novo(empresa, Id::novo(), self.dispositivo, Id::novo());
        let admin = self.arm
            .escritor()
            .executar(ctx, move |uow| {
                uow.conexao()
                    .execute(
                        "INSERT INTO nucleo_empresa
                           (id, razao_social, nome_fantasia, cnpj, regime, endereco, perfil, criado_em)
                         VALUES (?1,?2,?2,?3,'SimplesNacional','{}','comercio',0)",
                        rusqlite::params![empresa.em_bytes().as_slice(), razao_social, cnpj],
                    )
                    .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))?;
                semear_plano_padrao(uow, empresa).map_err(|e| como_erro_armazenamento(&e))?;
                for semear in &semeaduras {
                    semear(uow, empresa).map_err(ErroArmazenamento::Dominio)?;
                }

                let agora = uow.agora();
                let mut papel = Papel::novo(empresa, "Administrador");
                for p in permissoes {
                    papel = papel.com_permissao(p);
                }
                papel.limites = cardeal_auth::PapelDeFabrica::Administrador.limites_padrao();
                let usuario = Usuario::novo(admin_login, admin_nome, &admin_senha, PoliticaSenha::PADRAO, agora)
                    .map_err(|e| como_erro_armazenamento(&e))?;

                let mut repo = RepositorioAuth::novo(uow);
                repo.inserir_papel(&papel).map_err(|e| como_erro_armazenamento(&e))?;
                repo.inserir_usuario(&usuario).map_err(|e| como_erro_armazenamento(&e))?;
                repo.atribuir_papel(usuario.id, papel.id, empresa).map_err(|e| como_erro_armazenamento(&e))?;
                Ok(usuario.id)
            })
            .map_err(erro_armazenamento)
            .map(|c| c.valor)?;
        // Migrações recém-verificadas e admin com o catálogo inteiro: a próxima abertura
        // não tem o que conferir.
        gravar_impressao(&self.arm, empresa, self.plano.impressao)?;
        Ok(admin)
    }

    /// Autentica um login/senha e monta a sessão, cruzando os papéis do usuário com o
    /// conjunto efetivo da empresa — o item que faltava para o login rodar fora de
    /// `cardeal-server` (`docs/19-estado-e-processo.md` §4, item f).
    ///
    /// # Errors
    /// [`cardeal_auth::ErroAuth`] em credencial inválida, conta inativa ou bloqueada.
    pub fn autenticar(&self, login: &str, senha: &str) -> Resultado<SessaoLocal> {
        let sessao = autenticar_usuario(&self.arm, self.empresa, login, senha)?;
        Ok(SessaoLocal { sessao })
    }

    /// O **login** desta empresa: a senha e, para quem tem verificação em duas etapas, o código
    /// do aplicativo autenticador (ou um de recuperação). [`Self::autenticar`] confere só a
    /// senha — é o da liberação por supervisor no PDV, não o da porta de entrada.
    ///
    /// # Errors
    /// `SEGUNDO_FATOR_NECESSARIO` (a senha confere, falta o código); credencial inválida
    /// (senha ou código); conta inativa ou bloqueada.
    pub fn entrar(&self, login: &str, senha: &str, codigo: Option<&str>) -> Resultado<SessaoLocal> {
        let sessao = crate::acesso::entrar_usuario(
            &self.arm,
            &self.recursos,
            self.empresa,
            login,
            senha,
            codigo,
        )?;
        // O login entra na matriz: a tela volta a ela.
        self.ativar_empresa(self.empresa);
        Ok(SessaoLocal { sessao })
    }

    /// Cadastra um usuário do banco local com a senha inicial (marcada para troca no primeiro
    /// acesso) e um papel. A senha é conferida pela política e vira hash **aqui** — o comando
    /// (`empresa.cadastrar_usuario.v1`, auditado) só leva o hash.
    ///
    /// # Errors
    /// Senha fora da política; sem permissão; login repetido; os do comando.
    pub fn cadastrar_usuario(
        &self,
        sessao: &SessaoLocal,
        login: &str,
        nome: &str,
        papel: cardeal_auth::PapelDeFabrica,
        senha_inicial: &str,
    ) -> Resultado<Id> {
        let hash = hash_conferido(senha_inicial)?;
        self.executar(
            sessao,
            "empresa.cadastrar_usuario.v1",
            &mod_empresa::CadastrarUsuario {
                login: login.to_owned(),
                nome: nome.to_owned(),
                papel,
                hash_senha: hash,
            },
        )
    }

    /// O administrador redefine a senha de quem esqueceu (a provisória fica marcada para troca).
    ///
    /// # Errors
    /// Senha fora da política; sem permissão; os do comando.
    pub fn redefinir_senha_de(
        &self,
        sessao: &SessaoLocal,
        usuario: Id,
        nova: &str,
    ) -> Resultado<()> {
        let hash = hash_conferido(nova)?;
        self.executar(
            sessao,
            "empresa.redefinir_senha_do_usuario.v1",
            &mod_empresa::RedefinirSenhaDoUsuario {
                usuario,
                hash_senha: hash,
            },
        )
    }

    /// A pessoa da sessão troca a própria senha, provando a atual. Tira a marca de "trocar no
    /// primeiro acesso".
    ///
    /// # Errors
    /// Senha atual errada; nova fora da política; erro de escrita.
    pub fn trocar_senha(&self, sessao: &SessaoLocal, atual: &str, nova: &str) -> Resultado<()> {
        let mut u = self.usuario_da_sessao(sessao)?;
        u.trocar_senha(
            atual,
            nova,
            cardeal_auth::PoliticaSenha::PADRAO,
            Instante::agora(),
        )
        .map_err(|e| Erro::de_dominio(&e).no_campo("senha"))?;
        let ctx = ContextoEscrita::novo(sessao.empresa(), u.id, self.dispositivo, Id::novo());
        self.arm
            .escritor()
            .executar(ctx, move |uow| {
                RepositorioAuth::novo(uow)
                    .atualizar_credenciais(&u)
                    .map_err(|e| como_erro_armazenamento(&e))
            })
            .map(|_| ())
            .map_err(erro_armazenamento)
    }

    /// A pessoa da sessão ainda está com a senha que outra pessoa definiu (a inicial ou uma
    /// redefinida) e precisa trocar antes de trabalhar?
    ///
    /// # Errors
    /// Erro de leitura.
    pub fn precisa_trocar_senha(&self, sessao: &SessaoLocal) -> Resultado<bool> {
        Ok(self.usuario_da_sessao(sessao)?.exige_troca_senha)
    }

    /// O CNPJ em que a tela está (a matriz, até trocar).
    #[must_use]
    pub fn empresa_ativa(&self) -> Id {
        self.ativa
            .lock()
            .map_or(self.empresa, |g| g.unwrap_or(self.empresa))
    }

    /// Troca o CNPJ em que a tela está — o que os dados cadastrais, a identidade dos documentos
    /// e a lista de usuários passam a mostrar. A sessão do CNPJ vem de
    /// [`Self::sessao_do_usuario_em`].
    pub fn ativar_empresa(&self, empresa: Id) {
        if let Ok(mut g) = self.ativa.lock() {
            *g = (empresa != self.empresa).then_some(empresa);
        }
    }

    /// A pessoa da sessão tem verificação em duas etapas?
    ///
    /// # Errors
    /// Erro de leitura.
    pub fn segundo_fator_ativo(&self, sessao: &SessaoLocal) -> Resultado<bool> {
        crate::segundo_fator::ativo(&self.arm, sessao.usuario())
    }

    /// Um segredo novo para a pessoa da sessão levar ao aplicativo (nada é gravado ainda).
    ///
    /// # Errors
    /// Usuário inexistente; erro de leitura.
    pub fn propor_segundo_fator(
        &self,
        sessao: &SessaoLocal,
    ) -> Resultado<crate::SegundoFatorProposto> {
        let u = self.usuario_da_sessao(sessao)?;
        Ok(crate::segundo_fator::propor(&u.login))
    }

    /// Ativa a verificação em duas etapas da pessoa da sessão: o primeiro código do aplicativo
    /// confirma o segredo. Devolve os códigos de recuperação, para mostrar uma vez.
    ///
    /// # Errors
    /// Segredo ou código que não confere; já ativa; erro do cofre ou de escrita.
    pub fn ativar_segundo_fator(
        &self,
        sessao: &SessaoLocal,
        segredo: &str,
        codigo: &str,
    ) -> Resultado<Vec<String>> {
        crate::segundo_fator::ativar(
            &self.arm,
            &self.recursos,
            sessao.empresa(),
            sessao.usuario(),
            segredo,
            codigo,
        )
    }

    /// Desativa a da pessoa da sessão: a senha e um código.
    ///
    /// # Errors
    /// Senha ou código que não confere; não estava ativa; erro de escrita.
    pub fn desativar_segundo_fator(
        &self,
        sessao: &SessaoLocal,
        senha: &str,
        codigo: &str,
    ) -> Resultado<()> {
        let u = self.usuario_da_sessao(sessao)?;
        crate::segundo_fator::desativar(
            &self.arm,
            &self.recursos,
            sessao.empresa(),
            &u,
            senha,
            codigo,
        )
    }

    /// O administrador desliga a verificação em duas etapas de outra pessoa (perdeu o celular
    /// e os códigos de recuperação). Exige `empresa.usuarios.gerenciar`.
    ///
    /// # Errors
    /// Sem permissão; erro de escrita.
    pub fn desligar_segundo_fator_de(&self, sessao: &SessaoLocal, usuario: Id) -> Resultado<()> {
        if !sessao.concede("empresa.usuarios.gerenciar") {
            return Err(Erro::novo(
                CodigoErro::SEM_PERMISSAO,
                "Desligar a verificação em duas etapas de outra pessoa exige a permissão de \
                 gerenciar usuários",
            ));
        }
        tracing::warn!(?usuario, por = ?sessao.usuario(), "verificação em duas etapas desligada pelo administrador");
        crate::segundo_fator::desligar(&self.arm, &self.recursos, sessao.empresa(), usuario)
    }

    fn usuario_da_sessao(&self, sessao: &SessaoLocal) -> Resultado<cardeal_auth::Usuario> {
        let id = sessao.usuario();
        self.arm
            .leitor()
            .consultar(move |c| {
                cardeal_auth::consultas::usuario_por_id(c, id)
                    .map_err(|e| como_erro_armazenamento(&e))
            })
            .map_err(erro_armazenamento)?
            .ok_or_else(|| Erro::novo(CodigoErro::SESSAO_INVALIDA, "usuário inexistente"))
    }

    /// A sessão de um usuário **já autenticado por outro meio** — a conta do servidor
    /// multi-tenant (ADR-0016), cuja senha mora no diretório, não nesta base. Confere que o
    /// usuário existe e está ativo, e cruza os papéis dele com o conjunto efetivo, exatamente
    /// como [`Self::autenticar`] faz depois de conferir a senha.
    ///
    /// # Errors
    /// `SESSAO_INVALIDA` se o usuário não existe ou está inativo; erro de leitura.
    pub fn sessao_do_usuario(&self, usuario: Id, dispositivo: Id) -> Resultado<SessaoLocal> {
        let sessao = sessao_de_usuario_ativo(&self.arm, self.empresa, usuario, dispositivo)?;
        Ok(SessaoLocal { sessao })
    }

    /// Fixa o id da empresa **antes** do primeiro acesso — o servidor multi-tenant escolhe o id
    /// (é o nome do arquivo e a chave do diretório) e a base tem de nascer com ele.
    ///
    /// # Errors
    /// `ESTADO_INVALIDO` se a base já tem empresa cadastrada; erro de leitura.
    pub fn definir_empresa_nova(&mut self, empresa: Id) -> Resultado<()> {
        if !self.precisa_de_configuracao_inicial()? {
            return Err(Erro::novo(
                CodigoErro::ESTADO_INVALIDO,
                "a base já tem empresa cadastrada — o id não pode mais mudar",
            ));
        }
        self.empresa = empresa;
        self.ambiente = ambiente_de(empresa, &self.plano).com_recursos(Arc::clone(&self.recursos));
        Ok(())
    }

    /// Apaga as respostas idempotentes gravadas antes de `antes_de` — reenvios depois disso
    /// executam de novo. Devolve quantas apagou.
    ///
    /// # Errors
    /// Erro de escrita.
    pub fn podar_idempotencia(&self, antes_de: Instante) -> Resultado<usize> {
        let ctx = ContextoEscrita::novo(self.empresa, Id::NULO, self.dispositivo, Id::novo());
        self.arm
            .escritor()
            .executar(ctx, move |uow| {
                uow.conexao()
                    .execute(
                        "DELETE FROM nucleo_idempotencia WHERE criado_em < ?1",
                        [antes_de.em_micros()],
                    )
                    .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            })
            .map(|c| c.valor)
            .map_err(erro_armazenamento)
    }

    /// A empresa desta base.
    #[must_use]
    pub const fn empresa(&self) -> Id {
        self.empresa
    }

    /// Executa um comando já serializado em `postcard`, com chave de idempotência, e devolve a
    /// saída também em `postcard` — o caminho da rede, onde os bytes chegam prontos e voltam
    /// sem passar por um tipo concreto (o servidor não conhece os módulos, só os nomes).
    ///
    /// # Errors
    /// Sem permissão, módulo inativo, chave reaproveitada ou erro de domínio do comando.
    pub fn executar_bruto(
        &self,
        sessao: &SessaoLocal,
        nome: &str,
        carga: &[u8],
        chave: Option<ChaveIdempotencia>,
    ) -> Resultado<Vec<u8>> {
        self.plano.despachante.executar_comando_idempotente(
            nome,
            carga,
            chave,
            &sessao.sessao,
            &self.ambiente_de(sessao),
            self.arm.escritor(),
        )
    }

    /// Executa uma consulta já serializada em `postcard` — par de [`Self::executar_bruto`].
    ///
    /// # Errors
    /// Sem permissão, módulo inativo ou erro de domínio da consulta.
    pub fn consultar_bruto(
        &self,
        sessao: &SessaoLocal,
        nome: &str,
        carga: &[u8],
    ) -> Resultado<Vec<u8>> {
        self.plano.despachante.executar_consulta(
            nome,
            carga,
            &sessao.sessao,
            &self.ambiente_de(sessao),
            self.arm.leitor(),
        )
    }

    /// Executa um comando na transação do escritor, autorizado pela sessão.
    ///
    /// # Errors
    /// Sem permissão, módulo inativo, ou erro de domínio do próprio comando.
    pub fn executar<C>(&self, sessao: &SessaoLocal, nome: &str, comando: &C) -> Resultado<C::Saida>
    where
        C: Comando + Serialize,
        C::Saida: DeserializeOwned,
    {
        self.plano.despachante.conferir_tipo_do_comando::<C>(nome)?;
        let carga = postcard::to_stdvec(comando)
            .map_err(|e| Erro::novo(CodigoErro::VALOR_INVALIDO, e.to_string()))?;
        let saida = self.plano.despachante.executar_comando(
            nome,
            &carga,
            &sessao.sessao,
            &self.ambiente_de(sessao),
            self.arm.escritor(),
        )?;
        postcard::from_bytes(&saida)
            .map_err(|e| Erro::novo(CodigoErro::VALOR_INVALIDO, e.to_string()))
    }

    /// Executa uma consulta sobre o pool de leitura, autorizada pela sessão.
    ///
    /// # Errors
    /// Sem permissão, módulo inativo, ou erro de domínio da própria consulta.
    pub fn consultar<Q>(
        &self,
        sessao: &SessaoLocal,
        nome: &str,
        consulta: &Q,
    ) -> Resultado<Q::Saida>
    where
        Q: Consulta + Serialize,
        Q::Saida: DeserializeOwned,
    {
        self.plano
            .despachante
            .conferir_tipo_da_consulta::<Q>(nome)?;
        let carga = postcard::to_stdvec(consulta)
            .map_err(|e| Erro::novo(CodigoErro::VALOR_INVALIDO, e.to_string()))?;
        let saida = self.plano.despachante.executar_consulta(
            nome,
            &carga,
            &sessao.sessao,
            &self.ambiente_de(sessao),
            self.arm.leitor(),
        )?;
        postcard::from_bytes(&saida)
            .map_err(|e| Erro::novo(CodigoErro::VALOR_INVALIDO, e.to_string()))
    }
}

/// Um executor de tarefas que pode ir para outra thread: carrega clones baratos do escritor,
/// do leitor, do plano e do ambiente, e a sessão de quem pediu. É assim que o desktop roda a
/// transmissão fiscal sem prender a tela (`docs/modulos/fiscal.md`).
#[derive(Clone)]
pub struct ExecutorDeTarefas {
    escritor: cardeal_storage::Escritor,
    leitor: cardeal_storage::Leitor,
    plano: Arc<Plano>,
    ambiente: Ambiente,
    sessao: Sessao,
}

impl ExecutorDeTarefas {
    /// Roda a tarefa `nome` (bloqueante: chame de uma thread própria).
    ///
    /// # Errors
    /// O da tarefa, de acesso, ou o armazenamento já fechado.
    pub fn executar(&self, nome: &str) -> Resultado<String> {
        self.plano.despachante.executar_tarefa(
            nome,
            &self.sessao,
            &self.ambiente,
            &self.leitor,
            &self.escritor,
        )
    }
}

impl MotorLocal {
    /// Roda uma tarefa de módulo na thread de quem chama.
    ///
    /// # Errors
    /// O da tarefa ou de acesso.
    pub fn executar_tarefa(&self, sessao: &SessaoLocal, nome: &str) -> Resultado<String> {
        self.executor_de_tarefas(sessao).executar(nome)
    }

    /// Um executor de tarefas para levar a outra thread (ver [`ExecutorDeTarefas`]).
    #[must_use]
    pub fn executor_de_tarefas(&self, sessao: &SessaoLocal) -> ExecutorDeTarefas {
        ExecutorDeTarefas {
            escritor: self.arm.escritor().clone(),
            leitor: self.arm.leitor().clone(),
            plano: Arc::clone(&self.plano),
            ambiente: self.ambiente_de(sessao).into_owned(),
            sessao: sessao.sessao.clone(),
        }
    }

    /// Injeta os recursos da instalação (cofre de segredos, provedor fiscal...) que os
    /// comandos pedem com `Ctx::recurso` — quem monta o motor sabe quais são; o núcleo não.
    #[must_use]
    pub fn com_recursos(mut self, recursos: Recursos) -> Self {
        self.recursos = Arc::new(recursos);
        self.ambiente = self.ambiente.com_recursos(Arc::clone(&self.recursos));
        self
    }

    /// O ambiente da empresa da sessão — o da matriz já vem pronto; o de outro CNPJ custa um
    /// `Arc::clone`.
    fn ambiente_de(&self, sessao: &SessaoLocal) -> std::borrow::Cow<'_, Ambiente> {
        if sessao.empresa() == self.empresa {
            std::borrow::Cow::Borrowed(&self.ambiente)
        } else {
            std::borrow::Cow::Owned(
                ambiente_de(sessao.empresa(), &self.plano)
                    .com_organizacao(self.empresa)
                    .com_recursos(Arc::clone(&self.recursos)),
            )
        }
    }
}

pub(crate) fn ambiente_de(empresa: Id, plano: &Plano) -> Ambiente {
    Ambiente::compartilhado(empresa, Arc::clone(&plano.conjunto)).com_fuso(Fuso::BRASILIA)
}

const CHAVE_IMPRESSAO: &str = "impressao_plano";

fn impressao_gravada(arm: &Armazenamento) -> Resultado<Option<[u8; 32]>> {
    arm.leitor()
        .consultar(|c| {
            c.query_row(
                "SELECT valor FROM nucleo_esquema WHERE chave = ?1",
                [CHAVE_IMPRESSAO],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()
            .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .map_err(erro_armazenamento)
        .map(|v| v.and_then(|b| <[u8; 32]>::try_from(b).ok()))
}

fn gravar_impressao(arm: &Armazenamento, empresa: Id, impressao: [u8; 32]) -> Resultado<()> {
    let ctx = ContextoEscrita::novo(empresa, Id::NULO, Id::NULO, Id::novo());
    arm.escritor()
        .executar(ctx, move |uow| {
            uow.conexao()
                .execute(
                    "INSERT INTO nucleo_esquema (chave, valor) VALUES (?1, ?2)
                     ON CONFLICT(chave) DO UPDATE SET valor = excluded.valor",
                    rusqlite::params![CHAVE_IMPRESSAO, impressao.as_slice()],
                )
                .map(|_| ())
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .map(|_| ())
        .map_err(erro_armazenamento)
}

/// A senha conferida pela política e transformada em hash Argon2id (formato PHC).
fn hash_conferido(senha: &str) -> Resultado<String> {
    cardeal_auth::PoliticaSenha::PADRAO
        .validar(senha)
        .and_then(|()| cardeal_auth::hash_senha(senha))
        .map(|h| h.como_phc().to_owned())
        .map_err(|e| Erro::de_dominio(&e).no_campo("senha"))
}
