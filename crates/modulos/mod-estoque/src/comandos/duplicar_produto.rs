//! Duplica o cadastro de um produto: nasce igual (grupo, unidade, NCM, perfil fiscal, margem,
//! comissão, ponto de pedido, detalhes técnicos…) e **sem** código de barras — que é do item de
//! verdade, não pode se repetir. É o "copiar um cadastro parecido" do cadastro de produtos: a
//! pessoa parte de um similar e só troca o que muda (nome, marca, conteúdo). Estoque, lotes e
//! histórico não vão junto.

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

use super::criar_produto::ProdutoCriado;

/// Copia um produto para um novo cadastro.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicarProduto {
    /// O produto de origem.
    pub origem: Id,
    /// O nome do novo (obrigatório e diferente em quem for ler a lista).
    pub nome: String,
    /// O código de barras do novo, quando já se sabe; senão fica em branco.
    pub codigo_barras: Option<String>,
}

impl Comando for DuplicarProduto {
    type Saida = ProdutoCriado;
    const PERMISSAO: &'static str = "estoque.produto.criar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, persist};
        use rusqlite::params;

        let nome = self.nome.trim().to_owned();
        if nome.is_empty() {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "dê um nome ao produto novo",
            ));
        }
        let gtin = match self.codigo_barras.as_deref().map(str::trim) {
            Some(g) if !g.is_empty() => {
                Some(crate::produto::validar_gtin(g).map_err(|e| Erro::de_dominio(&e))?)
            }
            _ => None,
        };
        if let Some(g) = &gtin {
            let ja: i64 = uow
                .conexao()
                .query_row(
                    "SELECT COUNT(*) FROM estoque_produto WHERE empresa = ?1 AND codigo_barras = ?2",
                    params![blob(ctx.organizacao), g],
                    |l| l.get(0),
                )
                .map_err(persist)?;
            if ja > 0 {
                return Err(Erro::novo(
                    CodigoErro::REGRA_VIOLADA,
                    "já existe um produto com esse código de barras",
                ));
            }
        }
        let novo = Id::novo();
        let copiadas = uow
            .conexao()
            .execute(
                "INSERT INTO estoque_produto
                   (id, empresa, grupo_produto, nome, ncm, cest, codigo_barras, fabricante,
                    codigo_fabricante, categoria_tecnica, especificacao_tecnica, compatibilidade,
                    garantia_fornecedor_dias, localizacao_fisica, controla_grade, controla_lote,
                    controla_validade, unidade_padrao, ponto_pedido, estoque_minimo,
                    estoque_maximo, ativo, versao, margem_desejada, perfil_fiscal, comissao)
                 SELECT ?1, empresa, grupo_produto, ?3, ncm, cest, ?4, fabricante,
                    codigo_fabricante, categoria_tecnica, especificacao_tecnica, compatibilidade,
                    garantia_fornecedor_dias, localizacao_fisica, controla_grade, controla_lote,
                    controla_validade, unidade_padrao, ponto_pedido, estoque_minimo,
                    estoque_maximo, 1, 1, margem_desejada, perfil_fiscal, comissao
                 FROM estoque_produto WHERE id = ?2 AND empresa = ?5",
                params![
                    blob(novo),
                    blob(self.origem),
                    nome,
                    gtin,
                    blob(ctx.organizacao),
                ],
            )
            .map_err(persist)?;
        if copiadas == 0 {
            return Err(Erro::novo(
                CodigoErro::NAO_ENCONTRADO,
                "o produto a duplicar não existe",
            ));
        }
        Ok(ProdutoCriado { produto: novo })
    }
}
