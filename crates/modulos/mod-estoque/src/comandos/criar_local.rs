//! Cadastra um local de estoque (loja, depósito, filial…).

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

#[cfg(feature = "sqlite")]
use crate::repositorio::RepositorioEstoque;

/// O tipo de um local de estoque.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TipoLocal {
    /// Ponto de venda.
    Loja,
    /// Depósito interno.
    Deposito,
    /// Outra filial.
    Filial,
    /// Tanque (posto de combustível).
    Tanque,
}

impl TipoLocal {
    #[cfg(feature = "sqlite")]
    const fn texto(self) -> &'static str {
        match self {
            Self::Loja => "Loja",
            Self::Deposito => "Deposito",
            Self::Filial => "Filial",
            Self::Tanque => "Tanque",
        }
    }
}

/// Cadastra um local de estoque.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CriarLocal {
    /// O nome ("Loja", "Depósito").
    pub nome: String,
    /// O tipo.
    pub tipo: TipoLocal,
}

/// O que o comando devolve.
#[derive(Debug, Serialize, Deserialize)]
pub struct LocalCriado {
    /// O local criado.
    pub local: Id,
}

impl Comando for CriarLocal {
    type Saida = LocalCriado;
    const PERMISSAO: &'static str = "estoque.local.criar";
    const RISCO: Risco = Risco::Medio;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        let nome = self.nome.trim();
        if nome.is_empty() {
            return Err(Erro::novo(
                CodigoErro::CAMPO_OBRIGATORIO,
                "o nome do local é obrigatório",
            ));
        }
        let id = Id::novo();
        RepositorioEstoque::novo(uow).inserir_local(ctx.empresa, id, nome, self.tipo.texto())?;
        Ok(LocalCriado { local: id })
    }
}

/// O local de onde as peças saem quando ninguém escolheu um: o de mais saldo do produto ou,
/// se a empresa ainda não tem nenhum local, um "Loja" criado agora. Quem nunca abriu o
/// estoque não pode ficar travado ao faturar uma OS porque falta um cadastro que ele nem sabia
/// que existia.
///
/// # Errors
/// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn local_de_saida_ou_padrao(
    produto: Id,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<Id> {
    if let Some(local) = crate::melhor_local_de_saida(uow.conexao(), ctx.empresa, produto)? {
        return Ok(local);
    }
    let id = Id::novo();
    RepositorioEstoque::novo(uow).inserir_local(
        ctx.empresa,
        id,
        "Loja",
        TipoLocal::Loja.texto(),
    )?;
    Ok(id)
}

/// Garante saldo para uma saída de uma peça comprada por fora (sem nota de entrada): se o
/// local tem menos que `quantidade`, dá entrada da diferença a `custo_unitario`, com a origem
/// de quem vai consumir. Assim a saída sai ao custo que o usuário informou, não a custo zero
/// nem como divergência. Devolve a quantidade que entrou (zero se já havia saldo).
///
/// # Errors
/// Os de [`crate::registrar_entrada_comum`].
#[cfg(feature = "sqlite")]
pub fn completar_saldo_para_saida(
    dados: crate::DadosEntrada,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<cardeal_kernel::Quantidade> {
    use cardeal_kernel::Quantidade;
    let disponivel = RepositorioEstoque::novo(uow)
        .buscar_saldo(dados.produto, dados.local)?
        .map_or(Quantidade::ZERO, |s| s.quantidade_disponivel);
    let disponivel = if disponivel.e_positiva() {
        disponivel
    } else {
        Quantidade::ZERO
    };
    if disponivel >= dados.quantidade {
        return Ok(Quantidade::ZERO);
    }
    let falta = dados.quantidade - disponivel;
    crate::registrar_entrada_comum(
        crate::DadosEntrada {
            quantidade: falta,
            ..dados
        },
        ctx,
        uow,
    )?;
    Ok(falta)
}
