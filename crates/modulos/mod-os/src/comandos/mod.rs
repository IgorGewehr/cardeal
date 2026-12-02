//! Os comandos de OS (`docs/modulos/os.md` §5). Um arquivo, um comando, nas cinco etapas de
//! `docs/15-convencoes-codigo.md` §3. `AcionarGarantia` fica para depois (ver `src/lib.rs`).

mod abrir_ordem_servico;
mod ajustar_apontamento;
mod aplicar_peca;
mod aprovar_orcamento_os;
mod cancelar_ordem_servico;
mod concluir_execucao;
mod definir_custo_hora;
mod definir_preco_da_peca;
mod desfaturar_ordem_servico;
mod editar_dados_da_ordem;
mod editar_item_mao_de_obra;
mod encerrar_apontamento;
mod encomenda_de_peca;
mod enviar_para_aprovacao;
mod faturar_ordem_servico;
mod iniciar_apontamento;
mod iniciar_execucao;
mod iniciar_servico_no_balcao;
mod montar_orcamento_os;
mod reabrir_ordem_servico;
mod registrar_laudo;
mod registrar_mao_de_obra;
mod remover_item_orcamento;
mod reprovar_orcamento_os;

pub use abrir_ordem_servico::{
    AbrirOrdemComClienteNovo, AbrirOrdemServico, OrdemComClienteNovoAberta, OrdemServicoAberta,
};
pub use ajustar_apontamento::AjustarApontamento;
pub use aplicar_peca::{AplicarPeca, AplicarPecas, PecaFoiAplicada};
pub use aprovar_orcamento_os::AprovarOrcamentoOs;
pub use cancelar_ordem_servico::{CancelarOrdemServico, OrdemServicoCancelada};
pub use concluir_execucao::ConcluirExecucao;
pub use definir_custo_hora::DefinirCustoHora;
pub use definir_preco_da_peca::DefinirPrecoDaPeca;
#[cfg(feature = "sqlite")]
pub use desfaturar_ordem_servico::{lancamentos_do_faturamento, NotasFiscaisDaOs};
pub use desfaturar_ordem_servico::{DesfaturarOrdemServico, OrdemServicoDesfaturada};
pub use editar_dados_da_ordem::EditarDadosDaOrdem;
pub use editar_item_mao_de_obra::EditarItemMaoDeObra;
pub use encerrar_apontamento::EncerrarApontamento;
#[cfg(feature = "sqlite")]
pub use encomenda_de_peca::{
    desfazer_encomendas_do_pedido_comum, encomendar_pelo_pedido_comum, peca_espera_o_pedido,
};
pub use encomenda_de_peca::{
    ChegadaRegistrada, EncomendarPeca, PagamentoDaPeca, RegistrarChegadaDaPeca,
};
pub use enviar_para_aprovacao::EnviarParaAprovacao;
pub use faturar_ordem_servico::{FaturarOrdemServico, OrdemServicoFaturada, PagamentoNoAto};
pub use iniciar_apontamento::{ApontamentoIniciado, IniciarApontamento};
pub use iniciar_execucao::IniciarExecucao;
pub use iniciar_servico_no_balcao::IniciarServicoNoBalcao;
pub use montar_orcamento_os::{ItemOrcamentoNovo, MontarOrcamentoOs};
pub use reabrir_ordem_servico::ReabrirOrdemServico;
pub use registrar_laudo::RegistrarLaudo;
pub use registrar_mao_de_obra::RegistrarMaoDeObra;
pub use remover_item_orcamento::{RemoverItemOrcamento, TipoItemOrcamento};
pub use reprovar_orcamento_os::ReprovarOrcamentoOs;

#[cfg(feature = "sqlite")]
use cardeal_kernel::{Erro, Id, Resultado};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;

#[cfg(feature = "sqlite")]
use crate::ordem::OrdemServico;
#[cfg(feature = "sqlite")]
use crate::repositorio::RepositorioOs;

/// Carrega uma ordem de serviço ou devolve `NAO_ENCONTRADO`. Usado por todo comando que
/// opera sobre uma OS já existente.
#[cfg(feature = "sqlite")]
pub(crate) fn carregar_ordem(uow: &mut UnidadeDeTrabalho, id: Id) -> Resultado<OrdemServico> {
    RepositorioOs::novo(uow)
        .buscar_ordem(id)?
        .ok_or_else(|| Erro::nao_encontrado("ordem de serviço"))
}

/// A [`crate::receituario::Autoria`] extraída de um [`Ctx`] de comando.
#[cfg(feature = "sqlite")]
pub(crate) fn autoria_de(ctx: &Ctx) -> crate::receituario::Autoria {
    crate::receituario::Autoria {
        usuario: ctx.usuario,
        dispositivo: ctx.dispositivo,
        agora: ctx.agora,
        fuso: ctx.fuso,
    }
}
