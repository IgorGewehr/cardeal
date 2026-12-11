//! Acrescenta um item ao pedido, resolvendo o preço vigente na tabela do pedido e
//! congelando-o no item. `docs/modulos/vendas.md` §5 e §11.1.
//!
//! **Nota sobre permissão**: o spec original previa `vendas.pedido.descontar` (Médio) como
//! permissão própria para conceder desconto, separada de `vendas.pedido.editar` (Baixo) para
//! só adicionar item. Nesta fatia, desconto é só um parâmetro de `AdicionarItemPedido` — não
//! há como o despacho checar duas permissões num só `Comando` (`cardeal_modkit::Comando` tem
//! uma única `PERMISSAO`, o mesmo motivo que separa `LancarTituloAReceber`/
//! `LancarTituloAPagar` em `mod-financeiro`). Decisão: quem edita o pedido também pode
//! descontar, sempre limitado a `ctx.limite("vendas.desconto_maximo")` do próprio papel — a
//! permissão `vendas.pedido.descontar` do manifesto fica sem uso até valer a pena separar
//! `AdicionarItemPedido` em dois comandos.

#[cfg(feature = "sqlite")]
use cardeal_kernel::{Erro, Resultado};
use cardeal_kernel::{Id, Percentual, Preco, Quantidade};
use cardeal_modkit::Comando;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::Risco;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use mod_estoque::RepositorioEstoque;
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use crate::comandos::{carregar_pedido, limite_desconto};
#[cfg(feature = "sqlite")]
use crate::erros::ErroVendas;
#[cfg(feature = "sqlite")]
use crate::pedido::ItemVenda;
#[cfg(feature = "sqlite")]
use crate::preco::{preco_vigente, TipoTabela};
#[cfg(feature = "sqlite")]
use crate::repositorio::RepositorioVendas;

/// Acrescenta um item ao pedido (só em `Rascunho`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AdicionarItemPedido {
    /// O pedido.
    pub pedido: Id,
    /// O produto.
    pub produto: Id,
    /// A variação de grade, se houver.
    pub variacao: Option<Id>,
    /// A quantidade.
    pub quantidade: Quantidade,
    /// O desconto pedido, em pontos percentuais.
    pub desconto_percentual: Percentual,
}

/// O que o comando devolve.
#[derive(Debug, Serialize, Deserialize)]
pub struct ItemFoiAdicionado {
    /// O item criado.
    pub item: Id,
    /// O preço unitário resolvido.
    pub preco_unitario: Preco,
    /// O novo total do pedido.
    pub total_pedido: cardeal_kernel::Dinheiro,
}

impl Comando for AdicionarItemPedido {
    type Saida = ItemFoiAdicionado;
    const PERMISSAO: &'static str = "vendas.pedido.editar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        // 1. Carregar.
        let mut pedido = carregar_pedido(uow, self.pedido)?;
        let produto = RepositorioEstoque::novo(uow)
            .buscar_produto(self.produto)?
            .ok_or_else(|| Erro::nao_encontrado("produto"))?;
        let tabela = RepositorioVendas::novo(uow)
            .buscar_tabela_preco(pedido.tabela_preco)?
            .ok_or_else(|| Erro::nao_encontrado("tabela de preço"))?;
        let regras = RepositorioVendas::novo(uow).regras_da_tabela(tabela.id)?;

        // 2. Validar (domínio puro): resolve o preço vigente, congela no item.
        let preco_unitario = match preco_vigente(
            &tabela,
            &regras,
            self.produto,
            produto.grupo_produto,
            self.quantidade,
            pedido.data,
        ) {
            Ok(p) => p,
            // Sem regra na tabela: vale o preço sugerido pelo markup (custo + margem + imposto),
            // e a tabela passa a tê-lo — ela se preenche sozinha, ninguém precisa montá-la antes
            // de vender. Sem custo/margem para calcular, o erro diz o que fazer.
            Err(ErroVendas::PrecoNaoEncontrado) if tabela.tipo == TipoTabela::Venda => {
                preco_do_markup(uow, ctx, &tabela, self.produto)?
            }
            Err(e) => return Err(Erro::de_dominio(&e)),
        };
        let item = ItemVenda::novo(
            self.produto,
            self.variacao,
            self.quantidade,
            preco_unitario,
            self.desconto_percentual,
            limite_desconto(ctx),
        )
        .map_err(|e| Erro::de_dominio(&e))?;
        pedido
            .adicionar_item(item.clone())
            .map_err(|e| Erro::de_dominio(&e))?;

        // 4. Persistir.
        let mut repo = RepositorioVendas::novo(uow);
        repo.inserir_item(pedido.id, &item)?;
        repo.atualizar_pedido(&pedido)?;

        Ok(ItemFoiAdicionado {
            item: item.id,
            preco_unitario,
            total_pedido: pedido.total,
        })
    }
}

/// O preço sugerido do produto pelo markup, gravado como a regra permanente dele na tabela.
#[cfg(feature = "sqlite")]
fn preco_do_markup(
    uow: &mut UnidadeDeTrabalho,
    ctx: &Ctx,
    tabela: &crate::preco::TabelaPreco,
    produto: Id,
) -> Resultado<Preco> {
    let sem_preco = |motivo: String| {
        Erro::novo(
            cardeal_kernel::CodigoErro::NAO_ENCONTRADO,
            format!(
                "Este produto ainda não tem preço ({motivo}). Informe o custo e a margem dele em \
                 Estoque, ou defina o preço em Vendas › Tabelas de preço."
            ),
        )
    };
    let sugestoes = mod_estoque::sugerir_precos(uow.conexao(), ctx, None, Some(&[produto]))?;
    let calculo = sugestoes
        .iter()
        .find(|s| s.produto == produto)
        .and_then(|s| s.sugerido)
        .ok_or_else(|| {
            let motivo = sugestoes
                .iter()
                .find(|s| s.produto == produto)
                .and_then(|s| s.problema.clone())
                .unwrap_or_else(|| "sem custo ou margem".to_owned());
            sem_preco(motivo)
        })?;
    let preco = Preco::centavos(calculo.preco.em_centavos());
    RepositorioVendas::novo(uow).inserir_regra_preco(&crate::preco::RegraPreco {
        id: Id::novo(),
        empresa: ctx.empresa,
        tabela_preco: tabela.id,
        alvo: crate::preco::AlvoRegra::Produto(produto),
        quantidade_minima: None,
        preco,
        periodo_de: None,
        periodo_ate: None,
    })?;
    Ok(preco)
}
