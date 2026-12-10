//! O plano de contas visto pelo financeiro: a árvore para a tela, contas novas (até 5 níveis),
//! os modelos por segmento e o vínculo **categoria → conta** que faz um lançamento cair na conta
//! certa (e a DRE separar aluguel de energia de pró-labore).

use cardeal_kernel::Id;
use cardeal_ledger::ModeloDePlano;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::Risco;
use cardeal_modkit::{Comando, Consulta};
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use cardeal_kernel::{CodigoErro, Erro, Resultado};
#[cfg(feature = "sqlite")]
use rusqlite::{params, Connection, OptionalExtension};

#[cfg(feature = "sqlite")]
use crate::repositorio::{blob, id_de, persist};
#[cfg(feature = "sqlite")]
use crate::titulo::EspecieTitulo;

/// O máximo de níveis do plano.
pub const NIVEL_MAXIMO: u8 = 5;

/// Uma conta do plano para a árvore.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoPlano {
    /// A conta.
    pub id: Id,
    /// O código hierárquico.
    pub codigo: String,
    /// O nome.
    pub nome: String,
    /// `Ativo`, `Passivo`, `PatrimonioLiquido`, `Receita` ou `Despesa`.
    pub natureza: String,
    /// Agrupadora (recebe filhas) ou analítica (recebe lançamento).
    pub sintetica: bool,
    /// O nível (1 = raiz).
    pub nivel: u8,
    /// O pai.
    pub pai: Option<Id>,
    /// O papel semântico gravado na conta, se houver.
    pub papel: Option<String>,
    /// Ativa.
    pub ativa: bool,
}

#[cfg(feature = "sqlite")]
fn chave_de_codigo(c: &str) -> Vec<u32> {
    c.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// O plano inteiro, em ordem de código (pré-ordem natural, `1`, `1.1`, `1.1.01`, `1.2`, …).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PlanoDeContas;

impl Consulta for PlanoDeContas {
    type Saida = Vec<NoPlano>;
    const PERMISSAO: &'static str = "financeiro.plano.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let mut stmt = conexao
            .prepare(
                "SELECT id, codigo, nome, natureza, tipo, nivel, pai, papel_padrao, ativa
                 FROM razao_conta WHERE empresa = ?1",
            )
            .map_err(persist)?;
        let mut nos = stmt
            .query_map([blob(ctx.empresa)], |r| {
                Ok(NoPlano {
                    id: id_de(r.get::<_, Vec<u8>>(0)?),
                    codigo: r.get(1)?,
                    nome: r.get(2)?,
                    natureza: r.get(3)?,
                    sintetica: r.get::<_, String>(4)? == "Sintetica",
                    nivel: u8::try_from(r.get::<_, i64>(5)?).unwrap_or(1),
                    pai: r.get::<_, Option<Vec<u8>>>(6)?.map(id_de),
                    papel: r.get(7)?,
                    ativa: r.get::<_, i64>(8)? != 0,
                })
            })
            .map_err(persist)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)?;
        nos.sort_by_key(|n| chave_de_codigo(&n.codigo));
        Ok(nos)
    }
}

/// Quais categorias lançam em qual conta: pares `(conta, categoria)`.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CategoriasPorConta;

impl Consulta for CategoriasPorConta {
    type Saida = Vec<(Id, Id)>;
    const PERMISSAO: &'static str = "financeiro.plano.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let mut stmt = conexao
            .prepare(
                "SELECT conta, id FROM financeiro_categoria
                 WHERE empresa = ?1 AND ativa = 1 AND conta IS NOT NULL",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map([blob(ctx.empresa)], |r| {
                Ok((
                    id_de(r.get::<_, Vec<u8>>(0)?),
                    id_de(r.get::<_, Vec<u8>>(1)?),
                ))
            })
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }
}

/// A conta onde a categoria lança, se ela está vinculada a uma conta analítica, ativa e da
/// natureza certa para a espécie (`"Despesa"` para pagar, `"Receita"` para receber).
///
/// # Errors
/// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn conta_da_categoria(
    conexao: &Connection,
    empresa: Id,
    categoria: Id,
    natureza: &str,
) -> Resultado<Option<Id>> {
    conexao
        .query_row(
            "SELECT r.id FROM financeiro_categoria c JOIN razao_conta r ON r.id = c.conta
             WHERE c.id = ?1 AND c.empresa = ?2 AND r.tipo = 'Analitica' AND r.ativa = 1
               AND r.natureza = ?3",
            params![blob(categoria), blob(empresa), natureza],
            |r| r.get::<_, Vec<u8>>(0),
        )
        .optional()
        .map(|o| o.map(id_de))
        .map_err(persist)
}

/// Liga cada categoria sem conta à conta analítica de mesmo nome (sem diferenciar maiúsculas),
/// respeitando a natureza da espécie. Devolve quantas ligou.
///
/// # Errors
/// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn vincular_categorias_por_nome(conexao: &Connection, empresa: Id) -> Resultado<u32> {
    let mut stmt = conexao
        .prepare(
            "SELECT c.id, r.id FROM financeiro_categoria c
             JOIN razao_conta r ON lower(r.nome) = lower(c.nome)
             WHERE c.empresa = ?1 AND r.empresa = ?1 AND c.ativa = 1 AND c.conta IS NULL
               AND r.tipo = 'Analitica' AND r.ativa = 1 AND r.natureza IN ('Receita','Despesa')
               AND (c.especie IS NULL
                    OR (c.especie = 'Pagar' AND r.natureza = 'Despesa')
                    OR (c.especie = 'Receber' AND r.natureza = 'Receita'))",
        )
        .map_err(persist)?;
    let pares: Vec<(Vec<u8>, Vec<u8>)> = stmt
        .query_map([blob(empresa)], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(persist)?
        .collect::<rusqlite::Result<_>>()
        .map_err(persist)?;
    let mut ligadas = 0;
    for (cat, conta) in pares {
        // Uma categoria pode casar com mais de uma conta homônima: a primeira vence.
        ligadas += u32::try_from(
            conexao
                .execute(
                    "UPDATE financeiro_categoria SET conta = ?2 WHERE id = ?1 AND conta IS NULL",
                    params![cat, conta],
                )
                .map_err(persist)?,
        )
        .unwrap_or(0);
    }
    Ok(ligadas)
}

/// Cria uma conta nova no plano, filha de uma agrupadora.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CriarContaDoPlano {
    /// A conta pai (precisa ser agrupadora e ter menos de 5 níveis).
    pub pai: Id,
    /// O nome.
    pub nome: String,
    /// `true` cria uma agrupadora (recebe filhas); `false`, uma conta que recebe lançamento.
    pub agrupadora: bool,
}

/// A conta criada.
#[derive(Debug, Serialize, Deserialize)]
pub struct ContaDoPlanoCriada {
    /// A conta.
    pub conta: Id,
    /// O código que recebeu.
    pub codigo: String,
}

impl Comando for CriarContaDoPlano {
    type Saida = ContaDoPlanoCriada;
    const PERMISSAO: &'static str = "financeiro.plano.editar";
    const RISCO: Risco = Risco::Alto;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use cardeal_ledger::{CodigoConta, Conta, Natureza, PortaRazao, RepositorioRazao};

        let nome = self.nome.trim().to_owned();
        if nome.is_empty() {
            return Err(Erro::novo(
                CodigoErro::CAMPO_OBRIGATORIO,
                "dê um nome para a conta",
            ));
        }
        let natureza_txt: String = uow
            .conexao()
            .query_row(
                "SELECT natureza FROM razao_conta WHERE empresa = ?1 AND id = ?2",
                params![blob(ctx.empresa), blob(self.pai)],
                |r| r.get(0),
            )
            .optional()
            .map_err(persist)?
            .ok_or_else(|| Erro::nao_encontrado("conta pai"))?;
        let natureza = match natureza_txt.as_str() {
            "Ativo" => Natureza::Ativo,
            "Passivo" => Natureza::Passivo,
            "PatrimonioLiquido" => Natureza::PatrimonioLiquido,
            "Receita" => Natureza::Receita,
            _ => Natureza::Despesa,
        };
        let mut repo = RepositorioRazao::novo(uow);
        let pai = repo
            .info_conta(self.pai)
            .map_err(|e| Erro::de_dominio(&e))?
            .ok_or_else(|| Erro::nao_encontrado("conta pai"))?;
        let pai_codigo = CodigoConta::novo(pai.codigo.clone());
        if pai_codigo.nivel() >= NIVEL_MAXIMO {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                format!("o plano tem no máximo {NIVEL_MAXIMO} níveis"),
            ));
        }
        let ultimo = repo
            .ultimo_codigo_filho(ctx.empresa, self.pai)
            .map_err(|e| Erro::de_dominio(&e))?;
        let codigo = pai_codigo.proximo_filho(ultimo.as_ref());
        let conta = if self.agrupadora {
            Conta::abrir_filha_agrupadora(self.pai, &pai, codigo, nome, natureza, "financeiro")
        } else {
            Conta::abrir_filha(
                self.pai,
                &pai,
                codigo,
                nome,
                natureza,
                None,
                None,
                "financeiro",
            )
        }
        .map_err(|e| Erro::de_dominio(&e))?;
        let codigo_txt = conta.codigo.to_string();
        repo.inserir_conta(&conta)
            .map_err(|e| Erro::de_dominio(&e))?;
        Ok(ContaDoPlanoCriada {
            conta: conta.id,
            codigo: codigo_txt,
        })
    }
}

/// As receitas que o controle por categoria usa e o plano base já tem com outro nome: a categoria
/// da gestão financeira e o papel da conta em que ela lança.
#[cfg(feature = "sqlite")]
const RECEITAS_DA_BASE: &[(&str, &str)] = &[
    ("Venda de mercadorias", "ReceitaVendas"),
    ("Receita de serviços", "ReceitaServicos"),
    ("Outras receitas", "OutrasReceitas"),
];

/// Acrescenta ao plano as contas de um modelo de segmento e liga as categorias de mesmo nome.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AplicarModeloDePlano {
    /// O segmento.
    pub modelo: ModeloDePlano,
}

/// O que o modelo fez.
#[derive(Debug, Serialize, Deserialize)]
pub struct ModeloAplicado {
    /// Os códigos das contas criadas (as que já existiam ficam como estão).
    pub criadas: Vec<String>,
    /// Quantas categorias o modelo criou (a gestão financeira cria uma por conta).
    pub categorias_criadas: u32,
    /// Quantas categorias passaram a lançar numa conta nova.
    pub categorias_vinculadas: u32,
}

impl Comando for AplicarModeloDePlano {
    type Saida = ModeloAplicado;
    const PERMISSAO: &'static str = "financeiro.plano.editar";
    const RISCO: Risco = Risco::Alto;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        aplicar_modelo_comum(ctx.empresa, self.modelo, uow)
    }
}

/// O plano com que toda empresa nasce: o base mais a **gestão financeira** (o controle por
/// categoria, em linguagem de quem não é contador), com uma categoria por conta. Chamado na
/// criação da empresa, logo depois de `cardeal_ledger::semear_plano_padrao`, e ao abrir o
/// financeiro de uma empresa antiga ainda sem nenhuma categoria. Idempotente.
///
/// # Errors
/// Os de [`aplicar_modelo_comum`].
#[cfg(feature = "sqlite")]
pub fn semear_plano_gerencial(
    uow: &mut UnidadeDeTrabalho,
    empresa: Id,
) -> Resultado<ModeloAplicado> {
    aplicar_modelo_comum(empresa, ModeloDePlano::GestaoFinanceira, uow)
}

/// O corpo de [`AplicarModeloDePlano`]: cria as contas que faltam e liga as categorias.
///
/// # Errors
/// Plano base ausente (conta pai do modelo) e falha do SQLite.
#[cfg(feature = "sqlite")]
pub fn aplicar_modelo_comum(
    empresa: Id,
    modelo: ModeloDePlano,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<ModeloAplicado> {
    {
        use cardeal_ledger::{contas_do_modelo, CodigoConta, Conta, PortaRazao, RepositorioRazao};

        let mut criadas = Vec::new();
        {
            let mut repo = RepositorioRazao::novo(uow);
            for c in contas_do_modelo(modelo) {
                if repo
                    .conta_por_codigo(empresa, c.codigo)
                    .map_err(|e| Erro::de_dominio(&e))?
                    .is_some()
                {
                    continue;
                }
                let pai_codigo = CodigoConta::novo(&c.codigo[..c.codigo.rfind('.').unwrap_or(0)]);
                let pai_id = repo
                    .conta_por_codigo(empresa, pai_codigo.como_str())
                    .map_err(|e| Erro::de_dominio(&e))?
                    .ok_or_else(|| {
                        Erro::nao_encontrado("conta pai do modelo no plano (plano base ausente?)")
                    })?;
                let pai = repo
                    .info_conta(pai_id)
                    .map_err(|e| Erro::de_dominio(&e))?
                    .ok_or_else(|| Erro::nao_encontrado("conta pai do modelo"))?;
                let conta = if c.agrupadora {
                    let mut g = Conta::abrir_filha_agrupadora(
                        pai_id,
                        &pai,
                        CodigoConta::novo(c.codigo),
                        c.nome.to_owned(),
                        c.natureza,
                        "financeiro",
                    )
                    .map_err(|e| Erro::de_dominio(&e))?;
                    // As filhas herdam o papel da agrupadora (impostos, pessoal, financeiras).
                    g.papel = c.papel;
                    g
                } else {
                    Conta::abrir_filha(
                        pai_id,
                        &pai,
                        CodigoConta::novo(c.codigo),
                        c.nome.to_owned(),
                        c.natureza,
                        None,
                        c.papel,
                        "financeiro",
                    )
                    .map_err(|e| Erro::de_dominio(&e))?
                };
                repo.inserir_conta(&conta)
                    .map_err(|e| Erro::de_dominio(&e))?;
                criadas.push(c.codigo.to_owned());
            }
        }
        // A gestão financeira é o controle por categoria: uma categoria por conta, com o mesmo
        // nome (as que já existem ficam), para lançar já na conta certa.
        let gestao = modelo == ModeloDePlano::GestaoFinanceira;
        let categorias_criadas = if gestao {
            criar_categorias_da_gestao(empresa, uow)?
        } else {
            0
        };
        let mut categorias_vinculadas = vincular_categorias_por_nome(uow.conexao(), empresa)?;
        if gestao {
            categorias_vinculadas += vincular_receitas_da_base(uow.conexao(), empresa)?;
        }
        Ok(ModeloAplicado {
            criadas,
            categorias_criadas,
            categorias_vinculadas,
        })
    }
}

/// Já há uma categoria ativa ligada a uma conta analítica ativa desse papel.
#[cfg(feature = "sqlite")]
fn categoria_ligada_ao_papel(conexao: &Connection, empresa: Id, papel: &str) -> bool {
    conexao
        .query_row(
            "SELECT 1 FROM financeiro_categoria c JOIN razao_conta r ON r.id = c.conta
             WHERE c.empresa = ?1 AND c.ativa = 1 AND r.ativa = 1 AND r.tipo = 'Analitica'
               AND r.papel_padrao = ?2 LIMIT 1",
            params![blob(empresa), papel],
            |_| Ok(()),
        )
        .is_ok()
}

/// Os nomes que as pessoas dão às categorias do dia a dia (sem acento, minúsculos, no singular
/// ou no plural) e a conta do plano padrão onde elas lançam: (nome da categoria, nome da conta).
/// Só liga o que é inequívoco; o resto fica para o usuário (ou o contador) escolher.
#[cfg(feature = "sqlite")]
const SINONIMOS: &[(&str, &str)] = &[
    ("servico", "Receita de serviços"),
    ("servicos", "Receita de serviços"),
    ("servicos (os)", "Receita de serviços"),
    ("ordem de servico", "Receita de serviços"),
    ("ordens de servico", "Receita de serviços"),
    ("mao de obra", "Receita de serviços"),
    ("venda", "Receita de vendas de mercadorias"),
    ("vendas", "Receita de vendas de mercadorias"),
    ("vendas de produtos", "Receita de vendas de mercadorias"),
    ("venda de produtos", "Receita de vendas de mercadorias"),
    ("venda de mercadorias", "Receita de vendas de mercadorias"),
    ("vendas de mercadorias", "Receita de vendas de mercadorias"),
    ("peca", "Compra de mercadorias para revenda"),
    ("pecas", "Compra de mercadorias para revenda"),
    ("pecas e mercadorias", "Compra de mercadorias para revenda"),
    ("mercadoria", "Compra de mercadorias para revenda"),
    ("mercadorias", "Compra de mercadorias para revenda"),
    ("ferramenta", "Materiais de uso e consumo"),
    ("ferramentas", "Materiais de uso e consumo"),
    ("ferramentas e equipamentos", "Materiais de uso e consumo"),
    ("contabilidade", "Honorários do contador"),
    ("contador", "Honorários do contador"),
    ("luz", "Energia elétrica"),
    ("energia", "Energia elétrica"),
    ("agua", "Água"),
    ("internet e telefone", "Internet"),
    ("telefone", "Telefone / Celular"),
    ("salario", "Salários"),
    ("salarios", "Salários"),
    ("salarios e encargos", "Salários"),
    ("pro-labore", "Pró-labore"),
    ("marketing", "Publicidade e propaganda"),
    ("propaganda", "Publicidade e propaganda"),
    ("combustivel", "Combustíveis"),
    ("transporte e combustivel", "Combustíveis"),
    ("sistemas e assinaturas", "Sistemas"),
    ("sistemas", "Sistemas"),
    ("software", "Sistemas"),
    ("manutencao", "Manutenção de equipamentos"),
];

/// Liga as categorias ainda sem conta que têm um nome de [`SINONIMOS`] à conta analítica do plano
/// com o nome-alvo (respeitando a natureza da espécie). Devolve quantas ligou.
#[cfg(feature = "sqlite")]
fn vincular_por_sinonimo(conexao: &Connection, empresa: Id) -> Resultado<u32> {
    use cardeal_kernel::texto::chave_busca;

    let mut stmt = conexao
        .prepare(
            "SELECT id, nome, especie FROM financeiro_categoria
             WHERE empresa = ?1 AND ativa = 1 AND conta IS NULL",
        )
        .map_err(persist)?;
    let soltas: Vec<(Vec<u8>, String, Option<String>)> = stmt
        .query_map([blob(empresa)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(persist)?
        .collect::<rusqlite::Result<_>>()
        .map_err(persist)?;
    let mut ligadas = 0;
    for (id, nome, especie) in soltas {
        let chave = chave_busca(&nome);
        let Some((_, alvo)) = SINONIMOS.iter().find(|(n, _)| *n == chave) else {
            continue;
        };
        ligadas += u32::try_from(
            conexao
                .execute(
                    "UPDATE financeiro_categoria SET conta = (
                         SELECT id FROM razao_conta
                         WHERE empresa = ?1 AND lower(nome) = lower(?3) AND tipo = 'Analitica'
                           AND ativa = 1 AND natureza IN ('Receita','Despesa')
                           AND (?4 IS NULL
                                OR (?4 = 'Pagar' AND natureza = 'Despesa')
                                OR (?4 = 'Receber' AND natureza = 'Receita'))
                         ORDER BY LENGTH(codigo), codigo LIMIT 1)
                     WHERE id = ?2 AND conta IS NULL",
                    params![blob(empresa), id, alvo, especie],
                )
                .map_err(persist)?,
        )
        .unwrap_or(0);
    }
    Ok(ligadas)
}

/// Dá a categoria da receita que ela é às contas a receber de OS, venda e PDV que ficaram sem
/// (as de antes de a empresa ter o plano padrão). Só o rótulo dos relatórios: o lançamento
/// contábil já saiu pelo papel. Devolve quantas classificou.
#[cfg(feature = "sqlite")]
fn classificar_receitas_sem_categoria(conexao: &Connection, empresa: Id) -> Resultado<u32> {
    use crate::repositorio::categoria_padrao_da_origem;

    let mut classificadas = 0;
    for origem in ["os", "vendas", "pdv"] {
        let Some(categoria) =
            categoria_padrao_da_origem(conexao, empresa, EspecieTitulo::Receber, origem)?
        else {
            continue;
        };
        classificadas += u32::try_from(
            conexao
                .execute(
                    "UPDATE financeiro_titulo SET categoria = ?3
                     WHERE empresa = ?1 AND origem_modulo = ?2 AND especie = 'Receber'
                       AND categoria IS NULL AND cancelado_em IS NULL",
                    params![blob(empresa), origem, blob(categoria)],
                )
                .map_err(persist)?,
        )
        .unwrap_or(0);
    }
    Ok(classificadas)
}

/// O que [`GarantirPlanoPadrao`] fez.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PadraoGarantido {
    /// Contas novas no plano.
    pub contas_criadas: u32,
    /// Categorias novas.
    pub categorias_criadas: u32,
    /// Categorias que passaram a lançar numa conta.
    pub categorias_vinculadas: u32,
    /// Contas a receber de OS, venda e PDV que ganharam categoria.
    pub lancamentos_classificados: u32,
}

impl PadraoGarantido {
    /// Nada mudou (o plano já estava completo).
    #[must_use]
    pub const fn nada(&self) -> bool {
        self.contas_criadas == 0
            && self.categorias_criadas == 0
            && self.categorias_vinculadas == 0
            && self.lancamentos_classificados == 0
    }
}

/// Completa o plano de contas e as categorias da empresa com o padrão forte, **sem tirar nada
/// do que ela já tem**: acrescenta as contas e categorias da gestão financeira que faltam, liga
/// as categorias soltas ("Serviço", "Venda", "Peça"…) à conta do plano de mesmo sentido e
/// classifica o que entrou de OS, venda e PDV sem categoria. Idempotente: roda de novo e não
/// muda nada.
///
/// # Errors
/// Os de [`aplicar_modelo_comum`].
#[cfg(feature = "sqlite")]
pub fn garantir_padrao_do_plano(
    uow: &mut UnidadeDeTrabalho,
    empresa: Id,
) -> Resultado<PadraoGarantido> {
    // As categorias do usuário primeiro: assim a gestão financeira não cria uma segunda
    // "Receita de serviços" ao lado da "Serviço" que ele já usa.
    let mut ligadas = vincular_por_sinonimo(uow.conexao(), empresa)?;
    let m = aplicar_modelo_comum(empresa, ModeloDePlano::GestaoFinanceira, uow)?;
    ligadas += vincular_por_sinonimo(uow.conexao(), empresa)?;
    let classificados = classificar_receitas_sem_categoria(uow.conexao(), empresa)?;
    Ok(PadraoGarantido {
        contas_criadas: u32::try_from(m.criadas.len()).unwrap_or(u32::MAX),
        categorias_criadas: m.categorias_criadas,
        categorias_vinculadas: m.categorias_vinculadas + ligadas,
        lancamentos_classificados: classificados,
    })
}

/// Completa o plano e as categorias com o padrão forte (ver [`garantir_padrao_do_plano`]). O
/// financeiro chama ao abrir; quem pode editar o plano também pode pedir pelo botão da aba.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GarantirPlanoPadrao;

impl Comando for GarantirPlanoPadrao {
    type Saida = PadraoGarantido;
    const PERMISSAO: &'static str = "financeiro.plano.editar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        garantir_padrao_do_plano(uow, ctx.empresa)
    }
}

/// Uma categoria por conta analítica da gestão financeira, mais as receitas que o plano base já
/// tem com outro nome — pulando as que já existem (pelo nome, sem caixa nem espaços).
#[cfg(feature = "sqlite")]
fn criar_categorias_da_gestao(empresa: Id, uow: &mut UnidadeDeTrabalho) -> Resultado<u32> {
    use crate::categoria::CategoriaFinanceira;
    use crate::repositorio::RepositorioFinanceiro;

    let normalizar = |s: &str| s.trim().to_lowercase();
    let existentes: Vec<String> = RepositorioFinanceiro::novo(uow)
        .categorias_ativas(empresa)?
        .iter()
        .map(|c| normalizar(&c.nome))
        .collect();
    let contas = cardeal_ledger::contas_do_modelo(ModeloDePlano::GestaoFinanceira);
    let das_contas = contas.iter().filter(|c| !c.agrupadora).map(|c| {
        let especie = if c.natureza == cardeal_ledger::Natureza::Receita {
            EspecieTitulo::Receber
        } else {
            EspecieTitulo::Pagar
        };
        (c.nome, especie)
    });
    // As receitas do controle por categoria que o plano base já tem (com outro nome): a
    // categoria liga depois pela conta do papel (`vincular_receitas_da_base`).
    // (pulando a que o usuário já tem ligada à conta do mesmo papel: "Serviço" já é a receita de
    // serviços, e uma segunda categoria só dividiria os relatórios).
    let da_base: Vec<(&str, EspecieTitulo)> = RECEITAS_DA_BASE
        .iter()
        .filter(|(_, papel)| !categoria_ligada_ao_papel(uow.conexao(), empresa, papel))
        .map(|(nome, _)| (*nome, EspecieTitulo::Receber))
        .collect();
    let mut criadas = 0;
    for (nome, especie) in das_contas.chain(da_base) {
        if existentes.contains(&normalizar(nome)) {
            continue;
        }
        let cat = CategoriaFinanceira::nova(empresa, nome, Some(especie))
            .map_err(|e| Erro::de_dominio(&e))?;
        RepositorioFinanceiro::novo(uow).inserir_categoria(&cat)?;
        criadas += 1;
    }
    Ok(criadas)
}

/// Liga as categorias de [`RECEITAS_DA_BASE`] ainda sem conta à primeira conta analítica ativa
/// do papel delas; devolve quantas ligou.
#[cfg(feature = "sqlite")]
fn vincular_receitas_da_base(conexao: &Connection, empresa: Id) -> Resultado<u32> {
    let mut vinculadas = 0;
    for (nome, papel) in RECEITAS_DA_BASE {
        vinculadas += u32::try_from(
            conexao
                .execute(
                    "UPDATE financeiro_categoria SET conta = (
                         SELECT id FROM razao_conta
                         WHERE empresa = ?1 AND papel_padrao = ?3 AND tipo = 'Analitica'
                           AND ativa = 1
                         ORDER BY LENGTH(codigo), codigo LIMIT 1)
                     WHERE empresa = ?1 AND lower(nome) = lower(?2) AND ativa = 1
                       AND conta IS NULL",
                    params![blob(empresa), nome, papel],
                )
                .map_err(persist)?,
        )
        .unwrap_or(0);
    }
    Ok(vinculadas)
}

/// Faz as receitas/despesas lançadas com a categoria caírem numa conta do plano. `conta: None`
/// desfaz o vínculo (volta à conta genérica do papel).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct VincularCategoriaAConta {
    /// A categoria.
    pub categoria: Id,
    /// A conta analítica de receita (categoria de receber) ou despesa (de pagar).
    pub conta: Option<Id>,
}

impl Comando for VincularCategoriaAConta {
    type Saida = ();
    const PERMISSAO: &'static str = "financeiro.plano.editar";
    const RISCO: Risco = Risco::Medio;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        let conn = uow.conexao();
        let especie: Option<Option<String>> = conn
            .query_row(
                "SELECT especie FROM financeiro_categoria WHERE empresa = ?1 AND id = ?2",
                params![blob(ctx.empresa), blob(self.categoria)],
                |r| r.get(0),
            )
            .optional()
            .map_err(persist)?;
        let especie = especie.ok_or_else(|| Erro::nao_encontrado("categoria"))?;
        if let Some(conta) = self.conta {
            let (natureza, tipo, ativa): (String, String, i64) = conn
                .query_row(
                    "SELECT natureza, tipo, ativa FROM razao_conta WHERE empresa = ?1 AND id = ?2",
                    params![blob(ctx.empresa), blob(conta)],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()
                .map_err(persist)?
                .ok_or_else(|| Erro::nao_encontrado("conta"))?;
            let natureza_ok = match especie.as_deref() {
                Some("Pagar") => natureza == "Despesa",
                Some("Receber") => natureza == "Receita",
                _ => natureza == "Despesa" || natureza == "Receita",
            };
            if tipo != "Analitica" || ativa == 0 || !natureza_ok {
                return Err(Erro::novo(
                    CodigoErro::REGRA_VIOLADA,
                    "escolha uma conta ativa que recebe lançamento, de despesa (categoria de pagar) ou de receita (categoria de receber)",
                ));
            }
        }
        conn.execute(
            "UPDATE financeiro_categoria SET conta = ?3 WHERE empresa = ?1 AND id = ?2",
            params![
                blob(ctx.empresa),
                blob(self.categoria),
                self.conta.map(blob)
            ],
        )
        .map_err(persist)?;
        Ok(())
    }
}
