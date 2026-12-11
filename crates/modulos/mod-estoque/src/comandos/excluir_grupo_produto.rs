//! Exclui um grupo da estrutura mercadológica. Só sai o que está sem subitens; os produtos que
//! ainda estavam nele passam para o grupo de destino (obrigatório quando há produto), e o que
//! apontava para o grupo (inventário, conferência tributária) fica sem grupo. Nada se perde sem
//! aviso: quem tem subitens precisa movê-los ou excluí-los antes.

use cardeal_kernel::Id;
#[cfg(feature = "sqlite")]
use cardeal_kernel::{CodigoErro, Erro, Resultado};
use cardeal_modkit::Comando;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::Risco;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
use serde::{Deserialize, Serialize};

/// Exclui o grupo.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ExcluirGrupoProduto {
    /// O grupo.
    pub grupo: Id,
    /// Para onde vão os produtos que ainda estão nele.
    pub destino_dos_produtos: Option<Id>,
}

/// Quantos produtos foram para o destino.
#[derive(Debug, Serialize, Deserialize)]
pub struct GrupoExcluido {
    /// A contagem.
    pub produtos_movidos: u32,
}

impl Comando for ExcluirGrupoProduto {
    type Saida = GrupoExcluido;
    const PERMISSAO: &'static str = "estoque.produto.editar";
    const RISCO: Risco = Risco::Alto;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, persist, RepositorioEstoque};
        use rusqlite::params;

        let mut repo = RepositorioEstoque::novo(uow);
        if !repo.grupo_existe(ctx.organizacao, self.grupo)? {
            return Err(Erro::nao_encontrado("grupo de produto"));
        }
        let regra = |m: &str| Erro::novo(CodigoErro::REGRA_VIOLADA, m.to_owned());
        let (filhos, produtos): (i64, i64) = repo
            .conn()
            .query_row(
                "SELECT (SELECT COUNT(*) FROM estoque_grupo_produto WHERE empresa = ?1 AND pai = ?2),
                        (SELECT COUNT(*) FROM estoque_produto WHERE empresa = ?1 AND grupo_produto = ?2)",
                params![blob(ctx.organizacao), blob(self.grupo)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(persist)?;
        if filhos > 0 {
            return Err(regra(
                "este grupo tem subgrupos: mova-os para outro lugar ou exclua-os antes",
            ));
        }
        let mut movidos = 0;
        if produtos > 0 {
            let Some(destino) = self.destino_dos_produtos.filter(|d| *d != self.grupo) else {
                return Err(regra(
                    "há produtos neste grupo: escolha para onde eles vão antes de excluir",
                ));
            };
            if !repo.grupo_existe(ctx.organizacao, destino)? {
                return Err(Erro::nao_encontrado("grupo de destino"));
            }
            let ids: Vec<Id> = {
                let mut s = repo
                    .conn()
                    .prepare(
                        "SELECT id FROM estoque_produto WHERE empresa = ?1 AND grupo_produto = ?2",
                    )
                    .map_err(persist)?;
                let linhas = s
                    .query_map(params![blob(ctx.organizacao), blob(self.grupo)], |r| {
                        r.get::<_, Vec<u8>>(0)
                    })
                    .map_err(persist)?;
                linhas
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(persist)?
                    .into_iter()
                    .map(crate::repositorio::id_de)
                    .collect()
            };
            movidos = repo.mover_produtos_de_grupo(ctx.organizacao, &ids, destino)?;
        }
        for sql in [
            "UPDATE estoque_inventario SET grupo = NULL WHERE empresa = ?1 AND grupo = ?2",
            "UPDATE estoque_tributacao_a_conferir SET grupo = NULL WHERE empresa = ?1 AND grupo = ?2",
            "DELETE FROM estoque_grupo_produto WHERE empresa = ?1 AND id = ?2",
        ] {
            repo.conn()
                .execute(sql, params![blob(ctx.organizacao), blob(self.grupo)])
                .map_err(persist)?;
        }
        Ok(GrupoExcluido {
            produtos_movidos: u32::try_from(movidos).unwrap_or(u32::MAX),
        })
    }
}
