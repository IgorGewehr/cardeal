//! As categorias vistas como o leigo as entende: "Aluguel" dentro de "Despesas de estrutura".
//! Cada categoria lança numa conta do plano com o mesmo nome; estes comandos mexem nas duas
//! juntas, para quem não é contador nunca precisar saber que existe uma "conta analítica".
//!
//! - [`CriarCategoriaNoGrupo`]: a conta nova dentro do grupo e a categoria ligada a ela.
//! - [`RenomearCategoria`]: a categoria e, se for só dela, a conta.
//! - [`DesativarCategoria`]: some das listas; a conta também, se for só dela. O histórico fica.
//!
//! As contas do plano base (as que o sistema usa sozinho: CMV, receita de vendas…) nunca são
//! renomeadas nem desativadas por aqui — só as criadas pelo financeiro (modelo ou usuário).

use cardeal_kernel::Id;
use cardeal_modkit::{Comando, Risco};
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use cardeal_kernel::{CodigoErro, Erro, Resultado};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::{params, OptionalExtension};

#[cfg(feature = "sqlite")]
use crate::repositorio::{blob, id_de, persist};

/// Cria uma categoria dentro de um grupo (uma conta agrupadora de receitas ou despesas).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CriarCategoriaNoGrupo {
    /// O grupo (conta agrupadora de receita ou despesa).
    pub grupo: Id,
    /// O nome da categoria (e da conta).
    pub nome: String,
}

/// A categoria criada.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CategoriaNoGrupoCriada {
    /// A categoria.
    pub categoria: Id,
    /// A conta do plano onde ela lança.
    pub conta: Id,
}

impl Comando for CriarCategoriaNoGrupo {
    type Saida = CategoriaNoGrupoCriada;
    const PERMISSAO: &'static str = "financeiro.plano.editar";
    const RISCO: Risco = Risco::Medio;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::categoria::CategoriaFinanceira;
        use crate::repositorio::RepositorioFinanceiro;
        use crate::titulo::EspecieTitulo;

        let nome = self.nome.trim().to_owned();
        if nome.is_empty() {
            return Err(Erro::novo(
                CodigoErro::CAMPO_OBRIGATORIO,
                "dê um nome para a categoria",
            ));
        }
        let (natureza, tipo): (String, String) = uow
            .conexao()
            .query_row(
                "SELECT natureza, tipo FROM razao_conta WHERE empresa = ?1 AND id = ?2 AND ativa = 1",
                params![blob(ctx.empresa), blob(self.grupo)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(persist)?
            .ok_or_else(|| Erro::nao_encontrado("grupo"))?;
        let especie = match natureza.as_str() {
            "Receita" => EspecieTitulo::Receber,
            "Despesa" => EspecieTitulo::Pagar,
            _ => {
                return Err(Erro::novo(
                    CodigoErro::REGRA_VIOLADA,
                    "categorias ficam em grupos de entradas ou de saídas",
                ))
            }
        };
        if tipo != "Sintetica" {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "escolha um grupo (a categoria fica dentro dele)",
            ));
        }
        let existe = RepositorioFinanceiro::novo(uow)
            .categorias_ativas(ctx.empresa)?
            .iter()
            .any(|c| c.nome.trim().eq_ignore_ascii_case(&nome));
        if existe {
            return Err(Erro::novo(
                CodigoErro::DUPLICADO,
                format!("já existe uma categoria \"{nome}\""),
            ));
        }
        let conta = crate::CriarContaDoPlano {
            pai: self.grupo,
            nome: nome.clone(),
            agrupadora: false,
        }
        .executar(ctx, uow)?
        .conta;
        let categoria = CategoriaFinanceira::nova(ctx.empresa, nome, Some(especie))
            .map_err(|e| Erro::de_dominio(&e))?;
        RepositorioFinanceiro::novo(uow).inserir_categoria(&categoria)?;
        uow.conexao()
            .execute(
                "UPDATE financeiro_categoria SET conta = ?2 WHERE id = ?1",
                params![blob(categoria.id), blob(conta)],
            )
            .map_err(persist)?;
        Ok(CategoriaNoGrupoCriada {
            categoria: categoria.id,
            conta,
        })
    }
}

/// Renomeia uma categoria (e a conta, quando a conta é só dela e foi criada pelo financeiro).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenomearCategoria {
    /// A categoria.
    pub categoria: Id,
    /// O nome novo.
    pub nome: String,
}

impl Comando for RenomearCategoria {
    type Saida = ();
    const PERMISSAO: &'static str = "financeiro.plano.editar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        let nome = self.nome.trim().to_owned();
        if nome.is_empty() {
            return Err(Erro::novo(
                CodigoErro::CAMPO_OBRIGATORIO,
                "dê um nome para a categoria",
            ));
        }
        let duplicada: bool = uow
            .conexao()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM financeiro_categoria
                 WHERE empresa = ?1 AND ativa = 1 AND id <> ?2 AND lower(trim(nome)) = lower(?3))",
                params![blob(ctx.empresa), blob(self.categoria), nome],
                |r| r.get(0),
            )
            .map_err(persist)?;
        if duplicada {
            return Err(Erro::novo(
                CodigoErro::DUPLICADO,
                format!("já existe uma categoria \"{nome}\""),
            ));
        }
        let conta = conta_da(uow, ctx.empresa, self.categoria)?;
        uow.conexao()
            .execute(
                "UPDATE financeiro_categoria SET nome = ?2 WHERE id = ?1",
                params![blob(self.categoria), nome],
            )
            .map_err(persist)?;
        if let Some(conta) = conta.filter(|c| so_desta_e_do_financeiro(uow, *c, self.categoria)) {
            uow.conexao()
                .execute(
                    "UPDATE razao_conta SET nome = ?2 WHERE id = ?1",
                    params![blob(conta), nome],
                )
                .map_err(persist)?;
        }
        Ok(())
    }
}

/// Desativa uma categoria: some das listas de seleção; os lançamentos antigos ficam como estão.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DesativarCategoria {
    /// A categoria.
    pub categoria: Id,
}

impl Comando for DesativarCategoria {
    type Saida = ();
    const PERMISSAO: &'static str = "financeiro.plano.editar";
    const RISCO: Risco = Risco::Medio;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        let conta = conta_da(uow, ctx.empresa, self.categoria)?;
        // A recorrência ativa ainda geraria contas com ela: peça para encerrar antes.
        let em_recorrencia: bool = uow
            .conexao()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM financeiro_recorrencia
                 WHERE empresa = ?1 AND categoria = ?2 AND ativa = 1)",
                params![blob(ctx.empresa), blob(self.categoria)],
                |r| r.get(0),
            )
            .map_err(persist)?;
        if em_recorrencia {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "uma recorrência ativa usa esta categoria: encerre-a ou troque a categoria dela antes",
            ));
        }
        if let Some(conta) = conta.filter(|c| so_desta_e_do_financeiro(uow, *c, self.categoria)) {
            uow.conexao()
                .execute(
                    "UPDATE razao_conta SET ativa = 0 WHERE id = ?1",
                    params![blob(conta)],
                )
                .map_err(persist)?;
        }
        uow.conexao()
            .execute(
                "UPDATE financeiro_categoria SET ativa = 0 WHERE id = ?1",
                params![blob(self.categoria)],
            )
            .map_err(persist)?;
        Ok(())
    }
}

/// A conta onde a categoria lança (`None` = sem vínculo). Erro se a categoria não é da empresa.
#[cfg(feature = "sqlite")]
fn conta_da(uow: &UnidadeDeTrabalho, empresa: Id, categoria: Id) -> Resultado<Option<Id>> {
    let conta: Option<Option<Vec<u8>>> = uow
        .conexao()
        .query_row(
            "SELECT conta FROM financeiro_categoria WHERE id = ?1 AND empresa = ?2 AND ativa = 1",
            params![blob(categoria), blob(empresa)],
            |r| r.get(0),
        )
        .optional()
        .map_err(persist)?;
    conta
        .map(|c| c.map(id_de))
        .ok_or_else(|| Erro::nao_encontrado("categoria"))
}

/// A conta foi criada pelo financeiro (modelo ou usuário, não o plano base) e nenhuma outra
/// categoria ativa lança nela.
#[cfg(feature = "sqlite")]
fn so_desta_e_do_financeiro(uow: &UnidadeDeTrabalho, conta: Id, categoria: Id) -> bool {
    uow.conexao()
        .query_row(
            "SELECT (SELECT modulo_origem FROM razao_conta WHERE id = ?1) = 'financeiro'
                AND NOT EXISTS(SELECT 1 FROM financeiro_categoria
                               WHERE conta = ?1 AND id <> ?2 AND ativa = 1)",
            params![blob(conta), blob(categoria)],
            |r| r.get::<_, bool>(0),
        )
        .unwrap_or(false)
}
