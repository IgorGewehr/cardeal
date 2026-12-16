//! A árvore do plano financeiro para a tela, e os dois gestos sobre ela: criar uma categoria
//! dentro de uma agrupadora e levar uma categoria para outra.

use cardeal_kernel::Id;
use cardeal_modkit::{Comando, Consulta, Risco};
use serde::{Deserialize, Serialize};

use crate::titulo::EspecieTitulo;

#[cfg(feature = "sqlite")]
use super::arvore::{grupo_por_codigo, proximo_codigo, GRUPOS};
#[cfg(feature = "sqlite")]
use super::garantir::codigos_em_uso;
#[cfg(feature = "sqlite")]
use crate::repositorio::{blob, id_de, persist};
#[cfg(feature = "sqlite")]
use cardeal_kernel::{CodigoErro, Erro, Resultado};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::{params, Connection, OptionalExtension};

/// Uma linha da árvore: uma agrupadora (`categoria: None`) ou uma categoria.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDoPlanoFinanceiro {
    /// O código (`"03.01.01"`); vazio na categoria que ainda não tem grupo.
    pub codigo: String,
    /// O nome.
    pub nome: String,
    /// A categoria; `None` = agrupadora.
    pub categoria: Option<Id>,
    /// Para que serve a categoria (`None` = as duas, ou agrupadora).
    pub especie: Option<EspecieTitulo>,
}

/// O plano financeiro da empresa: as agrupadoras 01–06 com as categorias ativas dentro, na ordem
/// do código; as categorias sem grupo vêm por último.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct PlanoFinanceiro;

impl Consulta for PlanoFinanceiro {
    type Saida = Vec<ItemDoPlanoFinanceiro>;
    const PERMISSAO: &'static str = "financeiro.categoria.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let mut stmt = conexao
            .prepare(
                "SELECT id, nome, especie, codigo_plano FROM financeiro_categoria
                 WHERE empresa = ?1 AND ativa = 1",
            )
            .map_err(persist)?;
        let mut itens = stmt
            .query_map([blob(ctx.empresa)], |r| {
                Ok(ItemDoPlanoFinanceiro {
                    categoria: Some(id_de(r.get::<_, Vec<u8>>(0)?)),
                    nome: r.get(1)?,
                    especie: r
                        .get::<_, Option<String>>(2)?
                        .map(|e| crate::repositorio::especie_de(&e)),
                    codigo: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                })
            })
            .map_err(persist)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)?;
        itens.extend(GRUPOS.iter().map(|g| ItemDoPlanoFinanceiro {
            codigo: g.codigo.to_owned(),
            nome: g.nome.to_owned(),
            categoria: None,
            especie: None,
        }));
        itens.sort_by(|a, b| {
            (a.codigo.is_empty(), &a.codigo, &a.nome).cmp(&(
                b.codigo.is_empty(),
                &b.codigo,
                &b.nome,
            ))
        });
        Ok(itens)
    }
}

/// Cria uma categoria dentro de uma agrupadora do plano financeiro. Nas agrupadoras de resultado
/// nasce junto a conta contábil dela; nas patrimoniais (financiamentos, investimentos) e nas
/// deduções ela usa a conta que já existe.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CriarCategoriaNoPlano {
    /// O código da agrupadora (`"03.04"`).
    pub grupo: String,
    /// O nome da categoria.
    pub nome: String,
    /// Entrada ou saída. Só é usada onde a agrupadora aceita as duas (06).
    pub especie: EspecieTitulo,
}

/// A categoria criada.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoriaNoPlanoCriada {
    /// A categoria.
    pub categoria: Id,
    /// O código que recebeu.
    pub codigo: String,
}

/// A espécie que a agrupadora impõe; `None` = aceita as duas.
#[cfg(feature = "sqlite")]
fn especie_do_grupo(grupo: &str) -> Option<EspecieTitulo> {
    match grupo {
        "01.01" | "04.01" | "05.01" => Some(EspecieTitulo::Receber),
        "06" => None,
        _ => Some(EspecieTitulo::Pagar),
    }
}

#[cfg(feature = "sqlite")]
fn conta_para_o_grupo(
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
    grupo: &str,
    nome: &str,
) -> Resultado<Id> {
    let g = grupo_por_codigo(grupo).ok_or_else(|| Erro::nao_encontrado("grupo"))?;
    let buscar = |uow: &UnidadeDeTrabalho, codigo: &str| -> Resultado<Option<Id>> {
        uow.conexao()
            .query_row(
                "SELECT id FROM razao_conta WHERE empresa = ?1 AND codigo = ?2 AND ativa = 1",
                params![blob(ctx.empresa), codigo],
                |r| r.get::<_, Vec<u8>>(0),
            )
            .optional()
            .map(|o| o.map(id_de))
            .map_err(persist)
    };
    if let Some(codigo) = g.conta_fixa {
        return buscar(uow, codigo)?.ok_or_else(|| Erro::nao_encontrado("conta do grupo"));
    }
    let Some(pai) = g.pai_no_razao else {
        return Err(Erro::novo(
            CodigoErro::REGRA_VIOLADA,
            "escolha um subgrupo: a categoria fica dentro dele",
        ));
    };
    let pai = buscar(uow, pai)?.ok_or_else(|| Erro::nao_encontrado("conta do grupo"))?;
    let conta = crate::CriarContaDoPlano {
        pai,
        nome: nome.to_owned(),
        agrupadora: false,
    }
    .executar(ctx, uow)?
    .conta;
    if grupo == "01.01" {
        // A raiz das receitas não tem papel para herdar; sem ele a DRE não a lê como faturamento.
        uow.conexao()
            .execute(
                "UPDATE razao_conta SET papel_padrao = 'ReceitaVendas' WHERE id = ?1",
                params![blob(conta)],
            )
            .map_err(persist)?;
    }
    Ok(conta)
}

impl Comando for CriarCategoriaNoPlano {
    type Saida = CategoriaNoPlanoCriada;
    const PERMISSAO: &'static str = "financeiro.plano.editar";
    const RISCO: Risco = Risco::Medio;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::categoria::CategoriaFinanceira;
        use crate::repositorio::RepositorioFinanceiro;

        let nome = self.nome.trim().to_owned();
        if nome.is_empty() {
            return Err(Erro::novo(
                CodigoErro::CAMPO_OBRIGATORIO,
                "dê um nome para a categoria",
            ));
        }
        let chave = cardeal_kernel::texto::chave_busca(&nome);
        if RepositorioFinanceiro::novo(uow)
            .categorias_ativas(ctx.empresa)?
            .iter()
            .any(|c| cardeal_kernel::texto::chave_busca(&c.nome) == chave)
        {
            return Err(Erro::novo(
                CodigoErro::DUPLICADO,
                format!("já existe uma categoria \"{nome}\""),
            ));
        }
        let conta = conta_para_o_grupo(ctx, uow, &self.grupo, &nome)?;
        let especie = especie_do_grupo(&self.grupo).unwrap_or(self.especie);
        let em_uso = codigos_em_uso(uow.conexao(), ctx.empresa)?;
        let codigo = proximo_codigo(&self.grupo, em_uso.iter().map(String::as_str));
        let cat = CategoriaFinanceira::nova(ctx.empresa, nome, Some(especie))
            .map_err(|e| Erro::de_dominio(&e))?;
        RepositorioFinanceiro::novo(uow).inserir_categoria(&cat)?;
        uow.conexao()
            .execute(
                "UPDATE financeiro_categoria SET conta = ?2, codigo_plano = ?3 WHERE id = ?1",
                params![blob(cat.id), blob(conta), codigo],
            )
            .map_err(persist)?;
        Ok(CategoriaNoPlanoCriada {
            categoria: cat.id,
            codigo,
        })
    }
}

/// Leva uma categoria para uma agrupadora do plano financeiro (a que estava sem grupo, ou a que
/// caiu no lugar errado). Muda onde ela aparece no plano e no DFC, inclusive o que já foi
/// lançado; a conta contábil só é escolhida aqui se a categoria ainda não tinha uma.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MoverCategoriaNoPlano {
    /// A categoria.
    pub categoria: Id,
    /// O código da agrupadora de destino.
    pub grupo: String,
}

impl Comando for MoverCategoriaNoPlano {
    type Saida = CategoriaNoPlanoCriada;
    const PERMISSAO: &'static str = "financeiro.plano.editar";
    const RISCO: Risco = Risco::Medio;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        let (nome, especie, conta): (String, Option<String>, Option<Vec<u8>>) = uow
            .conexao()
            .query_row(
                "SELECT nome, especie, conta FROM financeiro_categoria
                 WHERE empresa = ?1 AND id = ?2 AND ativa = 1",
                params![blob(ctx.empresa), blob(self.categoria)],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(persist)?
            .ok_or_else(|| Erro::nao_encontrado("categoria"))?;
        let g = grupo_por_codigo(&self.grupo).ok_or_else(|| Erro::nao_encontrado("grupo"))?;
        if g.pai_no_razao.is_none() && g.conta_fixa.is_none() {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "escolha um subgrupo: a categoria fica dentro dele",
            ));
        }
        let do_grupo = especie_do_grupo(&self.grupo);
        if let (Some(e), Some(g)) = (especie.as_deref(), do_grupo) {
            if crate::repositorio::especie_de(e) != g {
                return Err(Erro::novo(
                    CodigoErro::REGRA_VIOLADA,
                    if g == EspecieTitulo::Receber {
                        "este grupo é de entradas, e a categoria é de saída"
                    } else {
                        "este grupo é de saídas, e a categoria é de entrada"
                    },
                ));
            }
        }
        let em_uso = codigos_em_uso(uow.conexao(), ctx.empresa)?;
        let codigo = proximo_codigo(&self.grupo, em_uso.iter().map(String::as_str));
        if conta.is_none() {
            let nova = conta_para_o_grupo(ctx, uow, &self.grupo, &nome)?;
            uow.conexao()
                .execute(
                    "UPDATE financeiro_categoria SET conta = ?2 WHERE id = ?1",
                    params![blob(self.categoria), blob(nova)],
                )
                .map_err(persist)?;
        }
        uow.conexao()
            .execute(
                "UPDATE financeiro_categoria SET codigo_plano = ?2 WHERE id = ?1",
                params![blob(self.categoria), codigo],
            )
            .map_err(persist)?;
        Ok(CategoriaNoPlanoCriada {
            categoria: self.categoria,
            codigo,
        })
    }
}
