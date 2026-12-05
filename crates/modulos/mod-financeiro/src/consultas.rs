//! As consultas do financeiro: leitura autorizada sobre `financeiro_titulo`/
//! `financeiro_parcela`, sem passar por SQL cru na tela — `docs/modulos/financeiro.md` §6/§10
//! (Contas a Receber/Pagar) e §6 do doc 12 (o Pulso usa a mesma consulta para "a receber
//! hoje"/"exige ação hoje").

#[cfg(feature = "sqlite")]
use std::collections::HashMap;

#[cfg(feature = "sqlite")]
use cardeal_kernel::Resultado;
use cardeal_kernel::{Competencia, Data, Dinheiro, Id, Periodo};
use cardeal_ledger::Contraparte;
use cardeal_modkit::Consulta;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
#[cfg(feature = "sqlite")]
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::categoria::CategoriaFinanceira;
use crate::recorrencia::Recorrencia;
#[cfg(feature = "sqlite")]
use crate::repositorio::{
    blob, categoria_de_linha, contraparte_join_opt, data_de, especie_de, especie_txt, estado_de,
    id_de, persist, recorrencia_de_linha, titulo_de_linha,
};
use crate::titulo::Titulo;
use crate::titulo::{EspecieTitulo, EstadoParcela};

/// Uma parcela em aberto, já com o suficiente para a grade de Contas a Receber/Pagar sem
/// consulta adicional: vencimento, contraparte, valores e estado.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemTituloEmAberto {
    /// A parcela.
    pub parcela: Id,
    /// O título dono.
    pub titulo: Id,
    /// Ordinal da parcela dentro do título.
    pub numero: u16,
    /// A receber ou a pagar.
    pub especie: EspecieTitulo,
    /// Com quem — `None` num título avulso sem pessoa informada.
    pub contraparte: Option<Contraparte>,
    /// Quando vence.
    pub vencimento: Data,
    /// O valor original da parcela.
    pub valor_original: Dinheiro,
    /// Quanto já foi baixado do principal.
    pub valor_baixado: Dinheiro,
    /// O estado atual (`Aberta`/`Parcial` — nunca outro, a consulta já filtra).
    pub estado: EstadoParcela,
    /// A observação do título ("Ordem de serviço #12", "Aluguel da loja"), para a grade
    /// dizer do que se trata sem abrir nada.
    pub descricao: Option<String>,
    /// O módulo que originou o título (`"os"`, `"vendas"`, `"financeiro"`…).
    pub origem_modulo: String,
    /// O registro de origem (a OS, a venda…), quando houver.
    pub origem_id: Option<Id>,
    /// A categoria do título ("Aluguel", "Pró-labore"…), quando informada.
    pub categoria: Option<Id>,
}

impl ItemTituloEmAberto {
    /// O saldo ainda em aberto (`valor_original - valor_baixado`).
    #[must_use]
    pub fn saldo(&self) -> Dinheiro {
        self.valor_original - self.valor_baixado
    }
}

/// As parcelas em aberto (`Aberta`/`Parcial`) de uma espécie, por vencimento. Sem cursor real
/// ainda (`docs/09-protocolo-api.md` §5 previa `Pagina<T>`) — sem corte silencioso — teto de segurança `cardeal_modkit::TETO_LISTA_COMPLETA` (a lista paginada para a rede é a `.v2`) é
/// suficiente para o volume de uma PME e evita construir paginação por chave antes de haver
/// um caso de uso que precise dela.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn titulos_em_aberto(
    conexao: &Connection,
    empresa: Id,
    especie: EspecieTitulo,
) -> Resultado<Vec<ItemTituloEmAberto>> {
    let mut stmt = conexao
        .prepare(
            "SELECT p.id, p.titulo, p.numero, t.contraparte_tipo, t.contraparte_id,
                    p.vencimento, p.valor, p.valor_baixado, p.estado,
                    t.observacao, t.origem_modulo, t.origem_id, t.categoria
             FROM financeiro_parcela p
             JOIN financeiro_titulo t ON t.id = p.titulo
             WHERE t.empresa = ?1 AND t.especie = ?2 AND p.estado IN ('Aberta','Parcial')
             ORDER BY p.vencimento ASC
             LIMIT 50000",
        )
        .map_err(persist)?;
    let linhas = stmt
        .query_map(params![blob(empresa), especie_txt(especie)], |r| {
            item_parcela_de_linha(r, especie)
        })
        .map_err(persist)?;
    linhas
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(persist)
}

/// Uma linha `p.id, p.titulo, p.numero, t.contraparte_tipo, t.contraparte_id, p.vencimento,
/// p.valor, p.valor_baixado, p.estado, t.observacao, t.origem_modulo, t.origem_id,
/// t.categoria` → [`ItemTituloEmAberto`]. Compartilhado com a listagem paginada.
#[cfg(feature = "sqlite")]
pub(crate) fn item_parcela_de_linha(
    r: &rusqlite::Row<'_>,
    especie: EspecieTitulo,
) -> rusqlite::Result<ItemTituloEmAberto> {
    let contraparte = contraparte_join_opt(&r.get::<_, String>(3)?, r.get(4)?);
    Ok(ItemTituloEmAberto {
        parcela: id_de(r.get(0)?),
        titulo: id_de(r.get(1)?),
        numero: u16::try_from(r.get::<_, i64>(2)?).unwrap_or(1),
        especie,
        contraparte,
        vencimento: data_de(r.get(5)?),
        valor_original: Dinheiro::centavos(r.get(6)?),
        valor_baixado: Dinheiro::centavos(r.get(7)?),
        estado: estado_de(&r.get::<_, String>(8)?),
        descricao: r.get(9)?,
        origem_modulo: r.get(10)?,
        origem_id: r.get::<_, Option<Vec<u8>>>(11)?.map(id_de),
        categoria: r.get::<_, Option<Vec<u8>>>(12)?.map(id_de),
    })
}

/// Lista as parcelas a receber em aberto (`Aberta`/`Parcial`), por vencimento.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TitulosAReceberEmAberto;

impl Consulta for TitulosAReceberEmAberto {
    type Saida = Vec<ItemTituloEmAberto>;
    const PERMISSAO: &'static str = "financeiro.receber.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        titulos_em_aberto(conexao, ctx.empresa, EspecieTitulo::Receber)
    }
}

/// Lista as parcelas a pagar em aberto (`Aberta`/`Parcial`), por vencimento.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TitulosAPagarEmAberto;

impl Consulta for TitulosAPagarEmAberto {
    type Saida = Vec<ItemTituloEmAberto>;
    const PERMISSAO: &'static str = "financeiro.pagar.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        titulos_em_aberto(conexao, ctx.empresa, EspecieTitulo::Pagar)
    }
}

/// As parcelas de uma espécie cujo vencimento cai dentro de `periodo`, **em qualquer
/// estado** — ao contrário de [`titulos_em_aberto`], não esconde `Quitada`/`Cancelada`/
/// `Renegociada`. Pedido explícito do usuário: as telas de Contas a Receber/Pagar devem
/// mostrar o que já foi pago/recebido, não só o que ainda está em aberto — só o Fluxo de
/// Caixa (`ExtratoDisponivel`) é o livro exclusivamente do que foi realizado.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn parcelas_no_periodo(
    conexao: &Connection,
    empresa: Id,
    especie: EspecieTitulo,
    periodo: Periodo,
) -> Resultado<Vec<ItemTituloEmAberto>> {
    let mut stmt = conexao
        .prepare(
            "SELECT p.id, p.titulo, p.numero, t.contraparte_tipo, t.contraparte_id,
                    p.vencimento, p.valor, p.valor_baixado, p.estado,
                    t.observacao, t.origem_modulo, t.origem_id, t.categoria
             FROM financeiro_parcela p
             JOIN financeiro_titulo t ON t.id = p.titulo
             WHERE t.empresa = ?1 AND t.especie = ?2 AND p.vencimento BETWEEN ?3 AND ?4
             ORDER BY p.vencimento ASC
             LIMIT 50000",
        )
        .map_err(persist)?;
    let linhas = stmt
        .query_map(
            params![
                blob(empresa),
                especie_txt(especie),
                i64::from(periodo.de.em_dias()),
                i64::from(periodo.ate.em_dias()),
            ],
            |r| {
                let contraparte = contraparte_join_opt(&r.get::<_, String>(3)?, r.get(4)?);
                Ok(ItemTituloEmAberto {
                    parcela: id_de(r.get(0)?),
                    titulo: id_de(r.get(1)?),
                    numero: u16::try_from(r.get::<_, i64>(2)?).unwrap_or(1),
                    especie,
                    contraparte,
                    vencimento: data_de(r.get(5)?),
                    valor_original: Dinheiro::centavos(r.get(6)?),
                    valor_baixado: Dinheiro::centavos(r.get(7)?),
                    estado: estado_de(&r.get::<_, String>(8)?),
                    descricao: r.get(9)?,
                    origem_modulo: r.get(10)?,
                    origem_id: r.get::<_, Option<Vec<u8>>>(11)?.map(id_de),
                    categoria: r.get::<_, Option<Vec<u8>>>(12)?.map(id_de),
                })
            },
        )
        .map_err(persist)?;
    linhas
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(persist)
}

/// As parcelas a receber (qualquer estado) com vencimento no período — a listagem da aba
/// "A receber".
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParcelasAReceberNoPeriodo {
    /// A janela de vencimento.
    pub periodo: Periodo,
}

impl Consulta for ParcelasAReceberNoPeriodo {
    type Saida = Vec<ItemTituloEmAberto>;
    const PERMISSAO: &'static str = "financeiro.receber.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        parcelas_no_periodo(conexao, ctx.empresa, EspecieTitulo::Receber, self.periodo)
    }
}

/// As parcelas a pagar (qualquer estado) com vencimento no período — a listagem da aba "A
/// pagar".
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParcelasAPagarNoPeriodo {
    /// A janela de vencimento.
    pub periodo: Periodo,
}

impl Consulta for ParcelasAPagarNoPeriodo {
    type Saida = Vec<ItemTituloEmAberto>;
    const PERMISSAO: &'static str = "financeiro.pagar.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        parcelas_no_periodo(conexao, ctx.empresa, EspecieTitulo::Pagar, self.periodo)
    }
}

/// A soma do que foi efetivamente baixado (recebido/pago) de uma espécie, na janela de
/// datas de **baixa** (não de vencimento) — o "quanto entrou/saiu no período" das telas de
/// Contas a Receber/Pagar. Mesma fonte de `TotalPorCategoriaNoPeriodo`, sem o agrupamento
/// por categoria/mês que aquela consulta faz para o gráfico.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn total_baixado_no_periodo(
    conexao: &Connection,
    empresa: Id,
    especie: EspecieTitulo,
    periodo: Periodo,
) -> Resultado<Dinheiro> {
    conexao
        .query_row(
            "SELECT COALESCE(SUM(b.valor_recebido), 0)
             FROM financeiro_baixa b
             JOIN financeiro_parcela p ON p.id = b.parcela
             JOIN financeiro_titulo t ON t.id = p.titulo
             WHERE t.empresa = ?1 AND t.especie = ?2 AND b.estornada_em IS NULL
                   AND b.data BETWEEN ?3 AND ?4",
            params![
                blob(empresa),
                especie_txt(especie),
                i64::from(periodo.de.em_dias()),
                i64::from(periodo.ate.em_dias()),
            ],
            |r| r.get::<_, i64>(0),
        )
        .map(Dinheiro::centavos)
        .map_err(persist)
}

/// Quanto foi recebido no período (baixas de parcelas a receber).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TotalRecebidoNoPeriodo {
    /// A janela de datas de baixa.
    pub periodo: Periodo,
}

impl Consulta for TotalRecebidoNoPeriodo {
    type Saida = Dinheiro;
    const PERMISSAO: &'static str = "financeiro.receber.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        total_baixado_no_periodo(conexao, ctx.empresa, EspecieTitulo::Receber, self.periodo)
    }
}

/// Quanto foi pago no período (baixas de parcelas a pagar).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TotalPagoNoPeriodo {
    /// A janela de datas de baixa.
    pub periodo: Periodo,
}

impl Consulta for TotalPagoNoPeriodo {
    type Saida = Dinheiro;
    const PERMISSAO: &'static str = "financeiro.pagar.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        total_baixado_no_periodo(conexao, ctx.empresa, EspecieTitulo::Pagar, self.periodo)
    }
}

/// Quanto o cliente deve hoje: a soma do que falta das parcelas a receber em aberto dele
/// (títulos não cancelados). É o "em aberto" que o limite de crédito confere.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn em_aberto_a_receber_do_cliente(
    conexao: &Connection,
    empresa: Id,
    cliente: Id,
) -> Resultado<Dinheiro> {
    conexao
        .query_row(
            "SELECT COALESCE(SUM(p.valor - p.valor_baixado), 0)
             FROM financeiro_parcela p
             JOIN financeiro_titulo t ON t.id = p.titulo
             WHERE t.empresa = ?1 AND t.especie = 'Receber' AND t.cancelado_em IS NULL
               AND t.contraparte_tipo = 'Cliente' AND t.contraparte_id = ?2
               AND p.estado IN ('Aberta', 'Parcial')",
            [blob(empresa), blob(cliente)],
            |r| r.get::<_, i64>(0),
        )
        .map(Dinheiro::centavos)
        .map_err(persist)
}

/// O título mais recente originado por um agregado de outro módulo (`origem_modulo` +
/// `origem_id`) — o vivo antes do cancelado: desfeita e refeita no mesmo dia, a origem tem dois
/// com a mesma emissão — o mesmo par de correlação que `Titulo` já carrega desde a origem
/// (`docs/19-estado-e-processo.md` §1.1). Usado por telas de outro módulo (ex.: o detalhe de
/// uma OS faturada) para mostrar "qual título isto gerou no financeiro", sem o outro módulo
/// nunca ler `financeiro_titulo` direto (`docs/contratos-internos.md` §7 regra 2).
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn titulo_da_origem(
    conexao: &Connection,
    empresa: Id,
    origem_modulo: &str,
    origem_id: Id,
) -> Resultado<Option<Titulo>> {
    conexao
        .query_row(
            "SELECT id, empresa, especie, contraparte_tipo, contraparte_id, origem_modulo,
                    origem_id, emissao, valor_original, forma_cobranca, centro_custo,
                    categoria, observacao, cancelado_em, versao
             FROM financeiro_titulo
             WHERE empresa = ?1 AND origem_modulo = ?2 AND origem_id = ?3
             ORDER BY cancelado_em IS NULL DESC, emissao DESC LIMIT 1",
            params![blob(empresa), origem_modulo, blob(origem_id)],
            titulo_de_linha,
        )
        .optional()
        .map_err(persist)
}

/// Busca o título gerado por um agregado de outro módulo (ex.: uma ordem de serviço
/// faturada), pelo par `origem_modulo`/`origem_id`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TituloDaOrigem {
    /// O módulo de origem (`"os"`, `"vendas"`, `"compras"`…).
    pub origem_modulo: String,
    /// O id do agregado de origem.
    pub origem_id: Id,
}

impl Consulta for TituloDaOrigem {
    type Saida = Option<Titulo>;
    const PERMISSAO: &'static str = "financeiro.receber.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        titulo_da_origem(conexao, ctx.empresa, &self.origem_modulo, self.origem_id)
    }
}

/// Uma baixa já registrada numa parcela — o histórico que a tela de baixa mostra, com o
/// suficiente para decidir se vale a pena estornar (`docs/modulos/financeiro.md` §5,
/// `EstornarBaixa`): quando, quanto de principal/juros/multa/desconto, e se já foi estornada.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemBaixa {
    /// A baixa.
    pub baixa: Id,
    /// A data em que foi dada.
    pub data: Data,
    /// O valor total que entrou/saiu nesta baixa (principal + juros + multa − desconto).
    pub valor_recebido: Dinheiro,
    /// A parte que abateu o principal da parcela.
    pub principal: Dinheiro,
    /// Juros de mora cobrados nesta baixa.
    pub juros: Dinheiro,
    /// Multa cobrada nesta baixa.
    pub multa: Dinheiro,
    /// Desconto por antecipação concedido nesta baixa.
    pub desconto: Dinheiro,
    /// Verdadeiro se esta baixa já foi estornada.
    pub estornada: bool,
}

/// Quanto uma parcela deve numa data: principal em aberto, juros e multa de atraso e o
/// desconto de antecipação, tudo calculado como a baixa calcularia
/// ([`crate::Parcela::situacao_em`]). A tela de baixa sugere `total_devido` — antes sugeria
/// só o principal, e uma parcela vencida "paga inteira" virava parcial.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SituacaoDaParcela {
    /// A parcela.
    pub parcela: Id,
    /// A data da baixa pretendida.
    pub data: Data,
}

/// O que [`SituacaoDaParcela`] devolve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SituacaoNaData {
    /// Dias de atraso na data (0 se em dia).
    pub dias_atraso: i32,
    /// Principal ainda em aberto.
    pub principal: Dinheiro,
    /// Juros de mora.
    pub juros: Dinheiro,
    /// Multa por atraso.
    pub multa: Dinheiro,
    /// Desconto por antecipação.
    pub desconto: Dinheiro,
    /// O que quita a parcela nessa data.
    pub total_devido: Dinheiro,
}

impl Consulta for SituacaoDaParcela {
    type Saida = SituacaoNaData;
    const PERMISSAO: &'static str = "financeiro.receber.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let parcela = crate::repositorio::parcela_por_id(conexao, ctx.empresa, self.parcela)?
            .ok_or_else(|| cardeal_kernel::Erro::nao_encontrado("parcela"))?;
        let s = parcela.situacao_em(self.data);
        Ok(SituacaoNaData {
            dias_atraso: s.dias_atraso,
            principal: s.saldo_principal,
            juros: s.juros,
            multa: s.multa,
            desconto: s.desconto,
            total_devido: s.total_devido(),
        })
    }
}

/// O histórico de baixas de uma parcela, mais recente primeiro — alimenta o painel de
/// "baixas anteriores" no diálogo de baixa da tela, de onde o operador estorna uma baixa
/// dada por engano.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaixasDaParcela {
    /// A parcela.
    pub parcela: Id,
}

impl Consulta for BaixasDaParcela {
    type Saida = Vec<ItemBaixa>;
    const PERMISSAO: &'static str = "financeiro.receber.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let mut stmt = conexao
            .prepare(
                "SELECT id, data, valor_recebido, principal, juros, multa, desconto, estornada_em
                 FROM financeiro_baixa
                 WHERE empresa = ?1 AND parcela = ?2
                 ORDER BY data DESC, criado_em DESC",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map(params![blob(ctx.empresa), blob(self.parcela)], |r| {
                Ok(ItemBaixa {
                    baixa: id_de(r.get(0)?),
                    data: data_de(r.get::<_, i64>(1)?),
                    valor_recebido: Dinheiro::centavos(r.get(2)?),
                    principal: Dinheiro::centavos(r.get(3)?),
                    juros: Dinheiro::centavos(r.get(4)?),
                    multa: Dinheiro::centavos(r.get(5)?),
                    desconto: Dinheiro::centavos(r.get(6)?),
                    estornada: r.get::<_, Option<i64>>(7)?.is_some(),
                })
            })
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }
}

/// As categorias ativas de uma empresa, por nome.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn categorias_ativas(conexao: &Connection, empresa: Id) -> Resultado<Vec<CategoriaFinanceira>> {
    let mut stmt = conexao
        .prepare(
            "SELECT id, empresa, nome, especie, ativa
             FROM financeiro_categoria WHERE empresa = ?1 AND ativa = 1 ORDER BY nome",
        )
        .map_err(persist)?;
    let linhas = stmt
        .query_map([blob(empresa)], categoria_de_linha)
        .map_err(persist)?;
    linhas
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(persist)
}

/// Lista as categorias financeiras ativas — alimenta o seletor de categoria na tela de
/// lançamento (`docs/modulos/financeiro.md` §11.9).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Categorias;

impl Consulta for Categorias {
    type Saida = Vec<CategoriaFinanceira>;
    const PERMISSAO: &'static str = "financeiro.categoria.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        categorias_ativas(conexao, ctx.empresa)
    }
}

/// Um total agregado por categoria, espécie e mês — a matéria-prima dos gráficos de custo/
/// receita recorrente (`docs/modulos/financeiro.md` §11.9): quanto cada categoria de custo
/// pesou, quanto cada categoria de receita (projeto/cliente de `SaaS`) rendeu, mês a mês. Somar
/// consecutivos e comparar (para churn, variação mês a mês) fica para a camada de análise —
/// esta consulta só entrega os fatos já agrupados, em memória, sem SQL de agregação.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemTotalPorCategoria {
    /// A categoria — `None` agrupa tudo que não foi categorizado.
    pub categoria: Option<Id>,
    /// A receber (receita) ou a pagar (custo).
    pub especie: EspecieTitulo,
    /// O mês de referência (mês da baixa, não da emissão — é dinheiro que efetivamente
    /// entrou ou saiu).
    pub competencia: Competencia,
    /// A soma do que foi efetivamente baixado (recebido/pago) neste mês, nesta categoria.
    pub total_baixado: Dinheiro,
}

/// Totais por categoria/espécie/mês, agregados sobre as baixas (não estornadas) cuja `data`
/// cai dentro de `periodo`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TotalPorCategoriaNoPeriodo {
    /// A janela de datas de baixa a considerar.
    pub periodo: Periodo,
}

impl Consulta for TotalPorCategoriaNoPeriodo {
    type Saida = Vec<ItemTotalPorCategoria>;
    const PERMISSAO: &'static str = "financeiro.categoria.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let mut stmt = conexao
            .prepare(
                "SELECT t.categoria, t.especie, b.data, b.valor_recebido
                 FROM financeiro_baixa b
                 JOIN financeiro_parcela p ON p.id = b.parcela
                 JOIN financeiro_titulo t ON t.id = p.titulo
                 WHERE t.empresa = ?1 AND b.estornada_em IS NULL
                       AND b.data BETWEEN ?2 AND ?3",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map(
                params![
                    blob(ctx.empresa),
                    i64::from(self.periodo.de.em_dias()),
                    i64::from(self.periodo.ate.em_dias()),
                ],
                |r| {
                    let categoria = r.get::<_, Option<Vec<u8>>>(0)?.map(id_de);
                    let especie = especie_de(&r.get::<_, String>(1)?);
                    let data = data_de(r.get::<_, i64>(2)?);
                    let valor = Dinheiro::centavos(r.get::<_, i64>(3)?);
                    Ok((categoria, especie, data, valor))
                },
            )
            .map_err(persist)?;

        let mut totais: HashMap<(Option<Id>, EspecieTitulo, Competencia), Dinheiro> =
            HashMap::new();
        for linha in linhas {
            let (categoria, especie, data, valor) = linha.map_err(persist)?;
            *totais
                .entry((categoria, especie, data.competencia()))
                .or_insert(Dinheiro::ZERO) += valor;
        }

        Ok(totais
            .into_iter()
            .map(
                |((categoria, especie, competencia), total_baixado)| ItemTotalPorCategoria {
                    categoria,
                    especie,
                    competencia,
                    total_baixado,
                },
            )
            .collect())
    }
}

/// Uma conta de resultado (Receita ou Despesa) analítica do plano — o que pode ser escolhido
/// como `conta_contrapartida` de uma recorrência (`docs/modulos/financeiro.md` §11.7).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemContaResultado {
    /// A conta do Razão.
    pub conta: Id,
    /// Código contábil ("3.1.01").
    pub codigo: String,
    /// Nome legível ("Aluguéis e condomínios").
    pub nome: String,
}

/// Lista as contas de resultado analíticas ativas da espécie pedida — Receitas para uma
/// recorrência a receber, Despesas para uma a pagar. Alimenta o seletor de
/// `conta_contrapartida` no formulário de recorrência; não há entidade de "plano de contas"
/// exposta, então a consulta lê `razao_conta` direto (mesma base — `mod-financeiro` depende
/// de `razao`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContasDeResultado {
    /// `Receber` devolve as contas de Receita; `Pagar`, as de Despesa.
    pub especie: EspecieTitulo,
}

impl Consulta for ContasDeResultado {
    type Saida = Vec<ItemContaResultado>;
    const PERMISSAO: &'static str = "financeiro.recorrencia.criar";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let natureza = match self.especie {
            EspecieTitulo::Receber => "Receita",
            EspecieTitulo::Pagar => "Despesa",
        };
        let mut stmt = conexao
            .prepare(
                "SELECT id, codigo, nome
                 FROM razao_conta
                 WHERE empresa = ?1 AND natureza = ?2 AND tipo = 'Analitica' AND ativa = 1
                 ORDER BY codigo ASC",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map(params![blob(ctx.empresa), natureza], |r| {
                Ok(ItemContaResultado {
                    conta: id_de(r.get(0)?),
                    codigo: r.get(1)?,
                    nome: r.get(2)?,
                })
            })
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }
}

/// Lista as regras de recorrência da empresa — ativas e inativas — para a tela de gestão
/// (`docs/modulos/financeiro.md` §11.7). Ordena por descrição.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recorrencias;

impl Consulta for Recorrencias {
    type Saida = Vec<Recorrencia>;
    const PERMISSAO: &'static str = "financeiro.recorrencia.criar";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let mut stmt = conexao
            .prepare(
                "SELECT id, empresa, descricao, especie, contraparte_tipo, contraparte_id,
                        tipo_valor, valor_fixo, indice, media_ultimos_n, periodicidade,
                        dia_referencia, expressao_cron, inicio, fim, conta_contrapartida,
                        centro_custo, categoria, antecedencia_geracao_dias, ativa, versao
                 FROM financeiro_recorrencia WHERE empresa = ?1 ORDER BY descricao ASC",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map([blob(ctx.empresa)], recorrencia_de_linha)
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }
}

/// Um caixa físico da empresa, com a sessão aberta (se houver) — a entrada da tela de PDV.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemCaixa {
    /// O caixa.
    pub caixa: Id,
    /// Nome exibido ("Caixa 1", "Cofre").
    pub nome: String,
    /// A conta do Razão vinculada.
    pub conta_razao: Id,
    /// A sessão em aberto, quando existe — o `sessao_caixa` que o PDV precisa.
    pub sessao_aberta: Option<Id>,
}

/// Lista os caixas ativos da empresa e, para cada um, a sessão aberta (no máximo uma).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Caixas;

impl Consulta for Caixas {
    type Saida = Vec<ItemCaixa>;
    const PERMISSAO: &'static str = "financeiro.caixa.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let mut stmt = conexao
            .prepare(
                "SELECT c.id, c.nome, c.conta_razao,
                        (SELECT s.id FROM financeiro_sessao_caixa s
                         WHERE s.caixa = c.id AND s.estado = 'Aberta' LIMIT 1)
                 FROM financeiro_caixa c
                 WHERE c.empresa = ?1 AND c.ativo = 1
                 ORDER BY c.nome ASC",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map([blob(ctx.empresa)], |r| {
                Ok(ItemCaixa {
                    caixa: id_de(r.get(0)?),
                    nome: r.get(1)?,
                    conta_razao: id_de(r.get(2)?),
                    sessao_aberta: r.get::<_, Option<Vec<u8>>>(3)?.map(id_de),
                })
            })
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }
}

/// Contas analíticas ativas elegíveis como conta do Razão de um caixa (papel `Caixa` ou
/// código no grupo `1.1`). Alimenta o cadastro de caixa da tela de PDV.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContasDeCaixa;

impl Consulta for ContasDeCaixa {
    type Saida = Vec<ItemContaResultado>;
    const PERMISSAO: &'static str = "financeiro.caixa.cadastrar";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let mut stmt = conexao
            .prepare(
                "SELECT id, codigo, nome
                 FROM razao_conta
                 WHERE empresa = ?1 AND tipo = 'Analitica' AND ativa = 1
                       AND (papel_padrao = 'Caixa' OR codigo LIKE '1.1%')
                 ORDER BY codigo ASC",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map([blob(ctx.empresa)], |r| {
                Ok(ItemContaResultado {
                    conta: id_de(r.get(0)?),
                    codigo: r.get(1)?,
                    nome: r.get(2)?,
                })
            })
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }
}

// ─── Fluxo de caixa e contas bancárias ───────────────────────────────────────
//
// Contas a Receber/Pagar são obrigações **futuras** ainda não liquidadas. Fluxo de caixa e
// extrato bancário são o oposto: o registro **realizado** do que entrou e saiu, direto do
// Razão (`razao_partida` sobre as contas do grupo "1.1 Disponível", só lançamentos
// `Realizado`). Livro de auditoria — nunca projeção.

/// Uma conta do grupo "Disponível" (caixa ou banco) com o saldo realizado.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemContaDisponivel {
    /// A conta do Razão.
    pub conta: Id,
    /// Código contábil ("1.1.01", "1.1.05").
    pub codigo: String,
    /// Nome ("Caixa", "Nubank — cc 1234").
    pub nome: String,
    /// Saldo realizado (soma das partidas de lançamentos `Realizado`/`Estornado`).
    pub saldo: Dinheiro,
    /// Verdadeiro se é a conta de caixa físico (papel `Caixa`), falso para bancos.
    pub e_caixa: bool,
}

/// Lista as contas do grupo "1.1 Disponível" (analíticas, ativas) com saldo realizado —
/// alimenta a aba "Contas bancárias" e o seletor do extrato.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContasDisponiveis;

impl Consulta for ContasDisponiveis {
    type Saida = Vec<ItemContaDisponivel>;
    const PERMISSAO: &'static str = "financeiro.banco.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let mut stmt = conexao
            .prepare(
                "SELECT rc.id, rc.codigo, rc.nome, rc.papel_padrao,
                        COALESCE((
                            SELECT SUM(rp.valor) FROM razao_partida rp
                            JOIN razao_lancamento rl ON rl.id = rp.lancamento
                            WHERE rp.conta = rc.id AND rl.estado IN ('Realizado','Estornado')
                        ), 0)
                 FROM razao_conta rc
                 WHERE rc.empresa = ?1 AND rc.tipo = 'Analitica' AND rc.ativa = 1
                       AND rc.codigo LIKE '1.1.%'
                 ORDER BY rc.codigo ASC",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map([blob(ctx.empresa)], |r| {
                let papel: Option<String> = r.get(3)?;
                Ok(ItemContaDisponivel {
                    conta: id_de(r.get(0)?),
                    codigo: r.get(1)?,
                    nome: r.get(2)?,
                    e_caixa: papel.as_deref() == Some("Caixa"),
                    saldo: Dinheiro::centavos(r.get::<_, i64>(4)?),
                })
            })
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }
}

/// Um movimento realizado de uma conta do Disponível.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemMovimentoDisponivel {
    /// Data da liquidação.
    pub data: Data,
    /// Histórico do lançamento.
    pub historico: String,
    /// A conta movimentada.
    pub conta_nome: String,
    /// O valor com sinal: entrada positiva, saída negativa.
    pub valor: Dinheiro,
    /// O módulo que originou o título por trás desta baixa (`"os"`, `"vendas"`, `"compras"`,
    /// `"avulso"`…), quando o movimento veio de uma baixa de título — pedido explícito do
    /// usuário: o fluxo de caixa deve dizer de onde veio o dinheiro, não só "Baixa da parcela
    /// N". `None` quando o movimento não é uma baixa de título (suprimento/sangria/venda de
    /// PDV direto no caixa, sem título nenhum).
    pub origem_modulo: Option<String>,
    /// O agregado de origem (a OS, o pedido, a nota…) — junto com [`Self::origem_modulo`], o
    /// par que a UI usa para resolver um rótulo amigável (`BuscarDetalheOrdem` etc.), sem o
    /// financeiro precisar conhecer a tabela de nenhum outro módulo
    /// (`docs/contratos-internos.md` §7 regra 2).
    pub origem_id: Option<Id>,
    /// A descrição do título a pagar/receber que esta baixa quitou — o mesmo texto da coluna
    /// "Descrição" de A pagar/A receber. O fluxo de caixa usa este nome (pedido do usuário,
    /// 2026-11-07: o fluxo é só o que a pagar/a receber já realizou, com o mesmo nome).
    /// `None` sem título por trás ou sem descrição.
    #[serde(default)]
    pub descricao_titulo: Option<String>,
}

/// O extrato realizado (livro-caixa) de todas as contas do Disponível, ou de uma só, num
/// período. Só lançamentos `Realizado` — o que efetivamente entrou/saiu.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtratoDisponivel {
    /// A janela de datas de liquidação.
    pub periodo: Periodo,
    /// Quando `Some`, restringe a essa conta.
    pub conta: Option<Id>,
}

impl Consulta for ExtratoDisponivel {
    type Saida = Vec<ItemMovimentoDisponivel>;
    const PERMISSAO: &'static str = "financeiro.banco.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        // `LEFT JOIN financeiro_baixa`/`financeiro_parcela`/`financeiro_titulo`: quando este
        // movimento é a baixa de uma parcela, remonta até o título de origem — sem o
        // financeiro precisar saber o que é uma "OS" ou uma "venda", só repassa o par
        // `origem_modulo`/`origem_id` que o título já carrega desde que nasceu. Suprimento/
        // sangria/venda de PDV direto no caixa não batem em nenhuma baixa — ficam `NULL`
        // (`None`), e é isso mesmo: não têm título nenhum por trás.
        let mut stmt = conexao
            .prepare(
                "SELECT rl.liquidacao, rl.historico, rc.nome, rp.valor,
                        t.origem_modulo, t.origem_id, NULLIF(TRIM(t.observacao), '')
                 FROM razao_partida rp
                 JOIN razao_lancamento rl ON rl.id = rp.lancamento
                 JOIN razao_conta rc ON rc.id = rp.conta
                 LEFT JOIN financeiro_baixa fb ON fb.lancamento = rl.id
                 LEFT JOIN financeiro_parcela fp ON fp.id = fb.parcela
                 LEFT JOIN financeiro_titulo t ON t.id = fp.titulo
                 WHERE rc.empresa = ?1 AND rc.codigo LIKE '1.1.%'
                       AND rl.estado = 'Realizado' AND rl.liquidacao IS NOT NULL
                       AND rl.liquidacao BETWEEN ?2 AND ?3
                       AND (?4 IS NULL OR rp.conta = ?4)
                 ORDER BY rl.liquidacao ASC, rl.numero ASC
                 LIMIT 50000",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map(
                params![
                    blob(ctx.empresa),
                    i64::from(self.periodo.de.em_dias()),
                    i64::from(self.periodo.ate.em_dias()),
                    self.conta.map(blob),
                ],
                |r| {
                    Ok(ItemMovimentoDisponivel {
                        data: data_de(r.get::<_, i64>(0)?),
                        historico: r.get(1)?,
                        conta_nome: r.get(2)?,
                        valor: Dinheiro::centavos(r.get::<_, i64>(3)?),
                        origem_modulo: r.get(4)?,
                        origem_id: r.get::<_, Option<Vec<u8>>>(5)?.map(id_de),
                        descricao_titulo: r.get(6)?,
                    })
                },
            )
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }
}

/// Quanto o título vivo de uma origem vale e quanto dele já foi pago/recebido — para a tela
/// de outro módulo avisar antes de desfazer a origem. `None` se a origem não tem título vivo.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn situacao_do_titulo_da_origem(
    conexao: &Connection,
    empresa: Id,
    origem_modulo: &str,
    origem_id: Id,
) -> Resultado<Option<(Dinheiro, Dinheiro)>> {
    let Some(titulo) = titulo_da_origem(conexao, empresa, origem_modulo, origem_id)?
        .filter(|t| !t.esta_cancelado())
    else {
        return Ok(None);
    };
    let pago: i64 = conexao
        .query_row(
            "SELECT COALESCE(SUM(valor_baixado), 0) FROM financeiro_parcela
             WHERE titulo = ?1 AND estado <> 'Cancelada'",
            params![blob(titulo.id)],
            |r| r.get(0),
        )
        .map_err(persist)?;
    Ok(Some((titulo.valor_original, Dinheiro::centavos(pago))))
}
