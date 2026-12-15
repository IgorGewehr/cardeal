//! Centro de custo — "para onde vai o gasto" dentro da empresa: Administrativo, Comercial,
//! Fábrica, Logística. Um rótulo escolhido no lançamento (e na recorrência) para o relatório
//! cortar por área; **não** participa da contabilização. Sem escolha, o lançamento fica no
//! centro "Geral" (ausência de vínculo — a tela mostra "Geral").

use cardeal_kernel::Id;
#[cfg(feature = "sqlite")]
use cardeal_kernel::{Erro, Resultado};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::{Comando, Consulta, Risco};
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use crate::erros::ErroFinanceiro;
#[cfg(feature = "sqlite")]
use crate::repositorio::{blob, id_de, persist};

/// Um centro de custo ativo, para o seletor e a lista de cadastro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemCentroDeCusto {
    /// Identidade.
    pub id: Id,
    /// O nome.
    pub nome: String,
}

/// Cria um centro de custo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CriarCentroDeCusto {
    /// O nome ("Administrativo", "Fábrica"…).
    pub nome: String,
}

/// O que o comando devolve.
#[derive(Debug, Serialize, Deserialize)]
pub struct CentroDeCustoCriado {
    /// O centro criado.
    pub centro: Id,
}

impl Comando for CriarCentroDeCusto {
    type Saida = CentroDeCustoCriado;
    const PERMISSAO: &'static str = "financeiro.centro_custo.criar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        let nome = self.nome.trim().to_owned();
        if nome.is_empty() {
            return Err(Erro::de_dominio(&ErroFinanceiro::NomeDoCentroDeCustoVazio));
        }
        let conn = uow.conexao();
        let existe: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM financeiro_centro_custo
                 WHERE empresa = ?1 AND nome = ?2 COLLATE NOCASE AND ativo = 1",
                params![blob(ctx.empresa), nome],
                |r| r.get(0),
            )
            .map_err(persist)?;
        if existe > 0 {
            return Err(Erro::de_dominio(&ErroFinanceiro::CentroDeCustoDuplicado));
        }
        let id = Id::novo();
        conn.execute(
            "INSERT INTO financeiro_centro_custo (id, empresa, nome, ativo) VALUES (?1,?2,?3,1)",
            params![blob(id), blob(ctx.empresa), nome],
        )
        .map_err(persist)?;
        Ok(CentroDeCustoCriado { centro: id })
    }
}

/// Desativa um centro de custo: some do seletor; os títulos antigos mantêm o vínculo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesativarCentroDeCusto {
    /// O centro.
    pub centro: Id,
}

impl Comando for DesativarCentroDeCusto {
    type Saida = ();
    const PERMISSAO: &'static str = "financeiro.centro_custo.criar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        uow.conexao()
            .execute(
                "UPDATE financeiro_centro_custo SET ativo = 0 WHERE id = ?1 AND empresa = ?2",
                params![blob(self.centro), blob(ctx.empresa)],
            )
            .map_err(persist)?;
        Ok(())
    }
}

/// Os centros de custo ativos da empresa, por nome.
///
/// # Errors
/// Falha interna do SQLite.
#[cfg(feature = "sqlite")]
pub fn centros_ativos(conexao: &Connection, empresa: Id) -> Resultado<Vec<ItemCentroDeCusto>> {
    let mut stmt = conexao
        .prepare(
            "SELECT id, nome FROM financeiro_centro_custo
             WHERE empresa = ?1 AND ativo = 1 ORDER BY nome COLLATE NOCASE",
        )
        .map_err(persist)?;
    let linhas = stmt
        .query_map([blob(empresa)], |r| {
            Ok(ItemCentroDeCusto {
                id: id_de(r.get::<_, Vec<u8>>(0)?),
                nome: r.get(1)?,
            })
        })
        .map_err(persist)?;
    linhas
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(persist)
}

/// Lista os centros de custo ativos — o seletor do lançamento e o cadastro.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CentrosDeCusto;

impl Consulta for CentrosDeCusto {
    type Saida = Vec<ItemCentroDeCusto>;
    const PERMISSAO: &'static str = "financeiro.centro_custo.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        centros_ativos(conexao, ctx.empresa)
    }
}
