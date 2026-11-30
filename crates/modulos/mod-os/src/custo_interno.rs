//! **Custos internos da OS** — pedido do usuário (2026-11-26): o que a OS custou e o cliente
//! não vê (deslocamento, motoboy, serviço terceirizado, material de consumo, uma taxa), lançado
//! na OS para o lucro do mês sair certo. Assim como o custo da peça, **nunca** aparece no que
//! vai para o cliente (PDF da OS, orçamento, nota fiscal): fica numa tabela à parte
//! (`os_custo_interno`), fora do orçamento e do total da OS.
//!
//! Entra no custo da OS em [`crate::MargemDaOrdem`], [`crate::MargemDasOrdensNoPeriodo`] e no
//! [`crate::RendimentoDasOrdens`]. É controle: não gera lançamento no Razão nem conta a pagar
//! (quem paga o motoboy pelo caixa já lança lá — aqui só se atribui o custo à OS).

#[cfg(feature = "sqlite")]
use cardeal_kernel::{CodigoErro, Erro, Resultado};
use cardeal_kernel::{Data, Dinheiro, Id};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::{Comando, Consulta, Risco};
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// Do que é o custo — para somar por tipo no fim do mês.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum CategoriaCustoInterno {
    /// Ida e volta até o cliente, combustível, pedágio, estacionamento.
    Deslocamento,
    /// Motoboy, correio, transportadora.
    Frete,
    /// Serviço feito por outra empresa ou técnico de fora.
    Terceirizado,
    /// Material de consumo que não é peça do estoque (solda, pasta térmica, fita, álcool).
    MaterialDeConsumo,
    /// Comissão paga por fora (indicação, parceiro).
    Comissao,
    /// Taxa (maquininha à parte, boleto, cartório).
    Taxa,
    /// Outro.
    Outro,
}

impl CategoriaCustoInterno {
    /// Todas, na ordem da tela.
    pub const TODAS: [Self; 7] = [
        Self::Deslocamento,
        Self::Frete,
        Self::Terceirizado,
        Self::MaterialDeConsumo,
        Self::Comissao,
        Self::Taxa,
        Self::Outro,
    ];

    /// O nome para a tela.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::Deslocamento => "Deslocamento",
            Self::Frete => "Frete / motoboy",
            Self::Terceirizado => "Serviço terceirizado",
            Self::MaterialDeConsumo => "Material de consumo",
            Self::Comissao => "Comissão",
            Self::Taxa => "Taxa",
            Self::Outro => "Outro",
        }
    }

    #[cfg(feature = "sqlite")]
    const fn chave(self) -> &'static str {
        match self {
            Self::Deslocamento => "Deslocamento",
            Self::Frete => "Frete",
            Self::Terceirizado => "Terceirizado",
            Self::MaterialDeConsumo => "MaterialDeConsumo",
            Self::Comissao => "Comissao",
            Self::Taxa => "Taxa",
            Self::Outro => "Outro",
        }
    }

    #[cfg(feature = "sqlite")]
    fn de_chave(s: &str) -> Self {
        Self::TODAS
            .into_iter()
            .find(|c| c.chave() == s)
            .unwrap_or(Self::Outro)
    }
}

/// Um custo interno lançado numa OS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustoInterno {
    /// O id.
    pub id: Id,
    /// A OS.
    pub ordem_servico: Id,
    /// A categoria.
    pub categoria: CategoriaCustoInterno,
    /// O que foi ("Motoboy até o fornecedor").
    pub descricao: String,
    /// Quanto custou.
    pub valor: Dinheiro,
    /// O dia do custo.
    pub data: Data,
    /// O atendimento de garantia em que entrou (`None` = custo da OS em si).
    #[serde(default)]
    pub garantia: Option<Id>,
}

/// Lança um custo interno numa OS.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistrarCustoInterno {
    /// A OS.
    pub ordem_servico: Id,
    /// A categoria.
    pub categoria: CategoriaCustoInterno,
    /// O que foi (pode ficar vazio: a categoria já diz).
    pub descricao: String,
    /// Quanto custou (maior que zero).
    pub valor: Dinheiro,
}

/// O custo lançado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustoInternoRegistrado {
    /// O id do custo.
    pub id: Id,
}

#[cfg(feature = "sqlite")]
fn conferir_ordem(uow: &mut UnidadeDeTrabalho, ctx: &Ctx, ordem: Id) -> Resultado<()> {
    let os = crate::comandos::carregar_ordem(uow, ordem)?;
    if os.empresa != ctx.empresa {
        return Err(Erro::nao_encontrado("ordem de serviço"));
    }
    if os.estado == crate::EstadoOs::Cancelada {
        return Err(Erro::novo(
            CodigoErro::REGRA_VIOLADA,
            "a OS está cancelada: não recebe custo",
        ));
    }
    Ok(())
}

/// Grava um custo interno — da OS ou de um atendimento de garantia dela
/// ([`crate::LancarCustoNaGarantia`]).
///
/// # Errors
/// Valor não positivo, descrição longa, OS de outra empresa ou cancelada.
#[cfg(feature = "sqlite")]
pub(crate) fn inserir_custo(
    uow: &mut UnidadeDeTrabalho,
    ctx: &Ctx,
    ordem: Id,
    categoria: CategoriaCustoInterno,
    descricao: &str,
    valor: Dinheiro,
    garantia: Option<Id>,
) -> Resultado<CustoInternoRegistrado> {
    use crate::repositorio::{blob, persist};

    if !valor.e_positivo() {
        return Err(Erro::novo(
            CodigoErro::FORA_DA_FAIXA,
            "o valor do custo precisa ser maior que zero",
        ));
    }
    let descricao = descricao.trim();
    if descricao.chars().count() > 200 {
        return Err(Erro::novo(
            CodigoErro::FORA_DA_FAIXA,
            "a descrição passa de 200 caracteres",
        ));
    }
    conferir_ordem(uow, ctx, ordem)?;
    let id = Id::novo();
    uow.conexao()
        .execute(
            "INSERT INTO os_custo_interno
               (id, empresa, ordem_servico, categoria, descricao, valor, data, criado_em,
                criado_por, garantia)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            rusqlite::params![
                blob(id),
                blob(ctx.empresa),
                blob(ordem),
                categoria.chave(),
                descricao,
                valor.em_centavos(),
                i64::from(ctx.agora.data(ctx.fuso).em_dias()),
                ctx.agora.em_micros(),
                blob(ctx.usuario),
                garantia.map(blob),
            ],
        )
        .map_err(persist)?;
    Ok(CustoInternoRegistrado { id })
}

impl Comando for RegistrarCustoInterno {
    type Saida = CustoInternoRegistrado;
    const PERMISSAO: &'static str = "os.custo_interno.registrar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        inserir_custo(
            uow,
            ctx,
            self.ordem_servico,
            self.categoria,
            &self.descricao,
            self.valor,
            None,
        )
    }
}

/// Tira um custo interno lançado por engano.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RemoverCustoInterno {
    /// A OS.
    pub ordem_servico: Id,
    /// O custo.
    pub custo: Id,
}

impl Comando for RemoverCustoInterno {
    type Saida = ();
    const PERMISSAO: &'static str = "os.custo_interno.registrar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, persist};

        conferir_ordem(uow, ctx, self.ordem_servico)?;
        let n = uow
            .conexao()
            .execute(
                "DELETE FROM os_custo_interno WHERE id = ?1 AND empresa = ?2 AND ordem_servico = ?3",
                rusqlite::params![blob(self.custo), blob(ctx.empresa), blob(self.ordem_servico)],
            )
            .map_err(persist)?;
        if n == 0 {
            return Err(Erro::nao_encontrado("custo interno"));
        }
        Ok(())
    }
}

/// Os custos internos de uma OS, na ordem em que foram lançados.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CustosInternosDaOrdem {
    /// A OS.
    pub ordem_servico: Id,
}

impl Consulta for CustosInternosDaOrdem {
    type Saida = Vec<CustoInterno>;
    const PERMISSAO: &'static str = "os.margem.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        custos_internos(conexao, ctx.empresa, self.ordem_servico)
    }
}

/// Os custos internos de uma OS.
///
/// # Errors
/// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn custos_internos(
    conexao: &Connection,
    empresa: Id,
    ordem: Id,
) -> Resultado<Vec<CustoInterno>> {
    use crate::repositorio::{blob, data_de, id_de, persist};

    let mut stmt = conexao
        .prepare_cached(
            "SELECT id, categoria, descricao, valor, data, garantia FROM os_custo_interno
             WHERE empresa = ?1 AND ordem_servico = ?2 ORDER BY criado_em, rowid",
        )
        .map_err(persist)?;
    let linhas = stmt
        .query_map([blob(empresa), blob(ordem)], |r| {
            Ok(CustoInterno {
                id: id_de(r.get(0)?),
                ordem_servico: ordem,
                categoria: CategoriaCustoInterno::de_chave(&r.get::<_, String>(1)?),
                descricao: r.get(2)?,
                valor: Dinheiro::centavos(r.get(3)?),
                data: data_de(r.get(4)?),
                garantia: r.get::<_, Option<Vec<u8>>>(5)?.map(id_de),
            })
        })
        .map_err(persist)?;
    linhas
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(persist)
}

/// A soma dos custos internos de uma OS.
///
/// # Errors
/// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn total_custos_internos(conexao: &Connection, empresa: Id, ordem: Id) -> Resultado<Dinheiro> {
    use crate::repositorio::{blob, persist};

    conexao
        .prepare_cached(
            "SELECT COALESCE(SUM(valor), 0) FROM os_custo_interno
             WHERE empresa = ?1 AND ordem_servico = ?2",
        )
        .map_err(persist)?
        .query_row([blob(empresa), blob(ordem)], |r| r.get::<_, i64>(0))
        .map(Dinheiro::centavos)
        .map_err(persist)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn categorias_tem_rotulo_e_voltam_da_chave() {
        for c in CategoriaCustoInterno::TODAS {
            assert!(!c.rotulo().is_empty());
            #[cfg(feature = "sqlite")]
            assert_eq!(CategoriaCustoInterno::de_chave(c.chave()), c);
        }
    }
}
