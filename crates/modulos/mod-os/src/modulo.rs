//! O `impl Modulo` de OS — o ponto por onde o motor coleta manifesto, migrações e comandos
//! (`docs/contratos-internos.md` §4). Sem lógica: só amarração.

use cardeal_kernel::Resultado;
use cardeal_modkit::{Manifesto, Modulo, Registro};
use cardeal_storage::ConjuntoMigracoes;

use crate::comandos::{
    AbrirOrdemComClienteNovo, AbrirOrdemServico, AjustarApontamento, AplicarPeca, AplicarPecas,
    AprovarOrcamentoOs, CancelarOrdemServico, ConcluirExecucao, DesfaturarOrdemServico,
    EditarDadosDaOrdem, EncerrarApontamento, EnviarParaAprovacao, FaturarOrdemServico,
    IniciarApontamento, IniciarExecucao, MontarOrcamentoOs, ReabrirOrdemServico, RegistrarLaudo,
    RegistrarMaoDeObra, RemoverItemOrcamento, ReprovarOrcamentoOs,
};
use crate::consultas::MargemDaOrdem;
use crate::consultas::OrdensDoCliente;
use crate::consultas::{
    ApontamentosDaOrdem, BuscarDetalheOrdem, BuscarOrdens, HistoricoDoEquipamento,
    MargemDasOrdensNoPeriodo, OrdensAguardandoAprovacao, OrdensEmAberto, OrdensPorId,
    PecasAguardandoEstoque, TempoPorTecnicoNoPeriodo, TempoTotalDaOrdem, TodasAsOrdens,
    UltimoPrecoDaPeca,
};
use crate::manifesto::MANIFESTO;
use crate::migracoes;

/// O módulo de ordens de serviço, para registrar no
/// [`Despachante`](cardeal_modkit::Despachante).
pub struct ModuloOs;

impl Modulo for ModuloOs {
    fn manifesto(&self) -> &'static Manifesto {
        &MANIFESTO
    }

    fn migracoes(&self) -> ConjuntoMigracoes {
        migracoes::conjunto()
    }

    fn registrar(&self, registro: &mut Registro) -> Resultado<()> {
        registro
            .comando::<crate::DefinirCustoHora>("os.definir_custo_hora.v1")
            .comando::<crate::RegistrarCustoInterno>("os.registrar_custo_interno.v1")
            .comando::<crate::RemoverCustoInterno>("os.remover_custo_interno.v1")
            .consulta::<crate::CustosInternosDaOrdem>("os.custos_internos_da_ordem.v1")
            .comando::<crate::AcionarGarantia>("os.acionar_garantia.v1")
            .comando::<crate::AjustarGarantia>("os.ajustar_garantia.v1")
            .comando::<crate::TrocarPecaNaGarantia>("os.trocar_peca_na_garantia.v1")
            .comando::<crate::EstornarPecaDaGarantia>("os.estornar_peca_da_garantia.v1")
            .comando::<crate::RegistrarDevolucaoNaGarantia>("os.registrar_devolucao_na_garantia.v1")
            .comando::<crate::ResponderDevolucao>("os.responder_devolucao.v1")
            .comando::<crate::DesfazerRespostaDaDevolucao>("os.desfazer_resposta_da_devolucao.v1")
            .comando::<crate::RemoverDevolucao>("os.remover_devolucao.v1")
            .comando::<crate::LancarCustoNaGarantia>("os.lancar_custo_na_garantia.v1")
            .comando::<crate::EncerrarGarantia>("os.encerrar_garantia.v1")
            .comando::<crate::ReabrirGarantia>("os.reabrir_garantia.v1")
            .consulta::<crate::GarantiaDaOrdemServico>("os.garantia_da_ordem.v1")
            .consulta::<crate::OrdensEmGarantia>("os.ordens_em_garantia.v1")
            .comando::<AbrirOrdemServico>("os.abrir_ordem_servico.v1")
            .comando::<AbrirOrdemComClienteNovo>("os.abrir_ordem_com_cliente_novo.v1")
            .comando::<EditarDadosDaOrdem>("os.editar_dados_da_ordem.v1")
            .comando::<RegistrarLaudo>("os.registrar_laudo.v1")
            .comando::<MontarOrcamentoOs>("os.montar_orcamento.v1")
            .comando::<RemoverItemOrcamento>("os.remover_item_orcamento.v1")
            .comando::<crate::DefinirPrecoDaPeca>("os.definir_preco_da_peca.v1")
            .comando::<crate::EditarItemMaoDeObra>("os.editar_item_mao_de_obra.v1")
            .comando::<crate::IniciarServicoNoBalcao>("os.iniciar_servico_no_balcao.v1")
            .comando::<EnviarParaAprovacao>("os.enviar_para_aprovacao.v1")
            .comando::<AprovarOrcamentoOs>("os.aprovar_orcamento.v1")
            .comando::<ReprovarOrcamentoOs>("os.reprovar_orcamento.v1")
            .comando::<CancelarOrdemServico>("os.cancelar_ordem_servico.v1")
            .comando::<IniciarExecucao>("os.iniciar_execucao.v1")
            .comando::<AplicarPeca>("os.aplicar_peca.v1")
            .comando::<AplicarPecas>("os.aplicar_pecas.v1")
            .comando::<crate::comandos::EncomendarPeca>("os.encomendar_peca.v1")
            .comando::<crate::comandos::RegistrarChegadaDaPeca>("os.registrar_chegada_da_peca.v1")
            .comando::<RegistrarMaoDeObra>("os.registrar_mao_de_obra.v1")
            .comando::<ConcluirExecucao>("os.concluir_execucao.v1")
            .comando::<FaturarOrdemServico>("os.faturar_ordem_servico.v1")
            .comando::<DesfaturarOrdemServico>("os.desfaturar_ordem_servico.v1")
            .comando::<ReabrirOrdemServico>("os.reabrir_ordem_servico.v1")
            .comando::<IniciarApontamento>("os.iniciar_apontamento.v1")
            .comando::<EncerrarApontamento>("os.encerrar_apontamento.v1")
            .comando::<AjustarApontamento>("os.ajustar_apontamento.v1")
            .consulta::<OrdensEmAberto>("os.ordens_em_aberto.v1")
            .consulta::<TodasAsOrdens>("os.todas_as_ordens.v1")
            .consulta::<BuscarOrdens>("os.buscar_ordens.v1")
            .consulta::<crate::consultas::ListarOrdens>("os.ordens.v2")
            .consulta::<OrdensPorId>("os.ordens_por_id.v1")
            .consulta::<OrdensDoCliente>("os.ordens_do_cliente.v1")
            .consulta::<MargemDasOrdensNoPeriodo>("os.margem_das_ordens_no_periodo.v1")
            .consulta::<MargemDaOrdem>("os.margem_da_ordem.v1")
            .consulta::<crate::MargemPrevistaDaOrdem>("os.margem_prevista_da_ordem.v1")
            .consulta::<crate::ReceitaPorProduto>("os.receita_por_produto.v1")
            .consulta::<crate::RendimentoDasOrdens>("os.rendimento_das_ordens.v1")
            .consulta::<UltimoPrecoDaPeca>("os.ultimo_preco_da_peca.v1")
            .consulta::<BuscarDetalheOrdem>("os.buscar_detalhe_ordem.v1")
            .consulta::<OrdensAguardandoAprovacao>("os.ordens_aguardando_aprovacao.v1")
            .consulta::<HistoricoDoEquipamento>("os.historico_do_equipamento.v1")
            .consulta::<PecasAguardandoEstoque>("os.pecas_aguardando_estoque.v1")
            .consulta::<ApontamentosDaOrdem>("os.apontamentos_da_ordem.v1")
            .consulta::<TempoTotalDaOrdem>("os.tempo_total_da_ordem.v1")
            .consulta::<TempoPorTecnicoNoPeriodo>("os.tempo_por_tecnico_no_periodo.v1")
            .consulta::<crate::CustosHora>("os.custos_hora.v1");
        Ok(())
    }
}
