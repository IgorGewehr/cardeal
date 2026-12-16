//! O `impl Modulo` do financeiro — o ponto por onde o motor coleta manifesto, migrações e
//! manipuladores (`docs/contratos-internos.md` §4). Sem lógica: só amarração.

use cardeal_kernel::Resultado;
use cardeal_modkit::{Manifesto, Modulo, Registro};
use cardeal_storage::ConjuntoMigracoes;

use crate::comandos::{
    AbrirCaixa, AlterarVencimento, BaixarPagamento, BaixarRecebimento, CadastrarCaixa,
    CancelarTitulo, CriarCategoria, CriarContaBancaria, CriarRecorrencia, EstornarBaixa,
    FecharCaixa, LancarTituloAPagar, LancarTituloAReceber, MaterializarRecorrencias,
    RegistrarSangria, RegistrarSuprimento, RenegociarTitulo,
};
use crate::comandos::{BaixarPagamentosEmLote, BaixarRecebimentosEmLote};
use crate::consultas::SituacaoDaParcela;
use crate::consultas::{
    BaixasDaParcela, Caixas, Categorias, ContasDeCaixa, ContasDeResultado, ContasDisponiveis,
    ExtratoDisponivel, ParcelasAPagarNoPeriodo, ParcelasAReceberNoPeriodo, Recorrencias,
    TituloDaOrigem, TitulosAPagarEmAberto, TitulosAReceberEmAberto, TotalPagoNoPeriodo,
    TotalPorCategoriaNoPeriodo, TotalRecebidoNoPeriodo,
};
use crate::manifesto::MANIFESTO;
use crate::migracoes;
use crate::pessoal;

/// O módulo financeiro, para registrar no [`Despachante`](cardeal_modkit::Despachante).
pub struct ModuloFinanceiro;

impl Modulo for ModuloFinanceiro {
    fn manifesto(&self) -> &'static Manifesto {
        &MANIFESTO
    }

    fn migracoes(&self) -> ConjuntoMigracoes {
        migracoes::conjunto()
    }

    /// Toda empresa nasce com o plano gerencial (gestão financeira) e as categorias dele.
    fn semeadura_da_empresa(&self) -> Option<cardeal_modkit::SemeaduraDaEmpresa> {
        Some(|uow, empresa| crate::plano::semear_plano_gerencial(uow, empresa).map(|_| ()))
    }

    // A lista de registro cresce com o módulo: uma linha por comando, consulta ou tarefa.
    #[allow(clippy::too_many_lines)]
    fn registrar(&self, registro: &mut Registro) -> Resultado<()> {
        registro
            .comando::<crate::GarantirPlanoPadrao>("financeiro.garantir_plano_padrao.v1")
            .consulta::<crate::plano_financeiro::PlanoFinanceiro>("financeiro.plano_financeiro.v1")
            .comando::<crate::plano_financeiro::CriarCategoriaNoPlano>(
                "financeiro.criar_categoria_no_plano.v1",
            )
            .comando::<crate::plano_financeiro::MoverCategoriaNoPlano>(
                "financeiro.mover_categoria_no_plano.v1",
            )
            .comando::<LancarTituloAReceber>("financeiro.lancar_titulo_a_receber.v1")
            .comando::<LancarTituloAPagar>("financeiro.lancar_titulo_a_pagar.v1")
            .comando::<crate::LancarTituloAPagarCompleto>(
                "financeiro.lancar_titulo_a_pagar_completo.v1",
            )
            .comando::<crate::LancarTituloAReceberCompleto>(
                "financeiro.lancar_titulo_a_receber_completo.v1",
            )
            .comando::<crate::CriarCentroDeCusto>("financeiro.criar_centro_custo.v1")
            .comando::<crate::DesativarCentroDeCusto>("financeiro.desativar_centro_custo.v1")
            .consulta::<crate::CentrosDeCusto>("financeiro.centros_custo.v1")
            .comando::<BaixarRecebimento>("financeiro.baixar_recebimento.v1")
            .comando::<BaixarPagamento>("financeiro.baixar_pagamento.v1")
            .comando::<BaixarRecebimentosEmLote>("financeiro.baixar_recebimentos_em_lote.v1")
            .comando::<BaixarPagamentosEmLote>("financeiro.baixar_pagamentos_em_lote.v1")
            .comando::<CadastrarCaixa>("financeiro.cadastrar_caixa.v1")
            .comando::<AbrirCaixa>("financeiro.abrir_caixa.v1")
            .comando::<RegistrarSuprimento>("financeiro.registrar_suprimento.v1")
            .comando::<RegistrarSangria>("financeiro.registrar_sangria.v1")
            .comando::<FecharCaixa>("financeiro.fechar_caixa.v1")
            .comando::<EstornarBaixa>("financeiro.estornar_baixa.v1")
            .comando::<RenegociarTitulo>("financeiro.renegociar_titulo.v1")
            .comando::<CancelarTitulo>("financeiro.cancelar_titulo.v1")
            .comando::<crate::ImportarContasEmAberto>("financeiro.importar_contas.v1")
            .consulta::<crate::PreviaDaImportacaoDeContas>("financeiro.previa_importacao_contas.v1")
            .comando::<crate::DefinirSaldoInicial>("financeiro.definir_saldo_inicial.v1")
            .comando::<crate::TransferirEntreContas>("financeiro.transferir_entre_contas.v1")
            .comando::<crate::CancelarTransferencia>("financeiro.cancelar_transferencia.v1")
            .comando::<crate::DesativarContaDisponivel>("financeiro.desativar_conta.v1")
            .consulta::<crate::Transferencias>("financeiro.transferencias.v1")
            .comando::<AlterarVencimento>("financeiro.alterar_vencimento.v1")
            .comando::<crate::EditarTitulo>("financeiro.editar_titulo.v1")
            .comando::<crate::ExcluirTitulo>("financeiro.excluir_titulo.v1")
            .comando::<CriarContaBancaria>("financeiro.criar_conta_bancaria.v1")
            .comando::<crate::DefinirDadosContaBancaria>(
                "financeiro.definir_dados_conta_bancaria.v1",
            )
            .comando::<CriarCategoria>("financeiro.criar_categoria.v1")
            .comando::<crate::comandos::CriarCategoriasSugeridas>(
                "financeiro.criar_categorias_sugeridas.v1",
            )
            .comando::<CriarRecorrencia>("financeiro.criar_recorrencia.v1")
            .comando::<crate::EditarRecorrencia>("financeiro.editar_recorrencia.v1")
            .comando::<crate::EncerrarRecorrencia>("financeiro.encerrar_recorrencia.v1")
            .comando::<MaterializarRecorrencias>("financeiro.materializar_recorrencias.v1")
            .consulta::<TitulosAReceberEmAberto>("financeiro.titulos_a_receber_em_aberto.v1")
            .consulta::<crate::listagem::ListarParcelasAReceber>("financeiro.parcelas_a_receber.v2")
            .consulta::<crate::listagem::ListarParcelasAPagar>("financeiro.parcelas_a_pagar.v2")
            .consulta::<TitulosAPagarEmAberto>("financeiro.titulos_a_pagar_em_aberto.v1")
            .consulta::<ParcelasAReceberNoPeriodo>("financeiro.parcelas_a_receber_no_periodo.v1")
            .consulta::<ParcelasAPagarNoPeriodo>("financeiro.parcelas_a_pagar_no_periodo.v1")
            .consulta::<TotalRecebidoNoPeriodo>("financeiro.total_recebido_no_periodo.v1")
            .consulta::<TotalPagoNoPeriodo>("financeiro.total_pago_no_periodo.v1")
            .consulta::<Categorias>("financeiro.categorias.v1")
            .consulta::<TotalPorCategoriaNoPeriodo>("financeiro.total_por_categoria_no_periodo.v1")
            .consulta::<ContasDeResultado>("financeiro.contas_de_resultado.v1")
            .consulta::<Recorrencias>("financeiro.recorrencias.v1")
            .consulta::<Caixas>("financeiro.caixas.v1")
            .consulta::<ContasDeCaixa>("financeiro.contas_caixa.v1")
            .consulta::<ContasDisponiveis>("financeiro.contas_disponiveis.v1")
            .consulta::<crate::DadosContasBancarias>("financeiro.dados_contas_bancarias.v1")
            .consulta::<crate::aprovacao::AprovacoesDePagamento>(
                "financeiro.aprovacoes_de_pagamento.v1",
            )
            .comando::<crate::aprovacao::DefinirLimiteDeAprovacao>(
                "financeiro.definir_limite_de_aprovacao.v1",
            )
            .comando::<crate::aprovacao::DecidirPagamento>("financeiro.decidir_pagamento.v1")
            .consulta::<ExtratoDisponivel>("financeiro.extrato_disponivel.v1")
            .consulta::<TituloDaOrigem>("financeiro.titulo_da_origem.v1")
            .consulta::<BaixasDaParcela>("financeiro.baixas_da_parcela.v1")
            .consulta::<SituacaoDaParcela>("financeiro.situacao_da_parcela.v1")
            .comando::<crate::ImportarExtrato>("financeiro.importar_extrato.v1")
            .comando::<crate::ConciliarItem>("financeiro.conciliar_item.v1")
            .comando::<crate::IgnorarItemDoExtrato>("financeiro.ignorar_item_do_extrato.v1")
            .comando::<crate::LancarItemDoExtrato>("financeiro.lancar_item_do_extrato.v1")
            .consulta::<crate::ItensDoExtrato>("financeiro.itens_do_extrato.v1")
            .consulta::<crate::CategoriaSugeridaDoExtrato>(
                "financeiro.categoria_sugerida_do_extrato.v1",
            )
            .consulta::<crate::ConferenciaDasContas>("financeiro.conferencia_das_contas.v1")
            .consulta::<crate::UltimoLancamentoAReceber>(
                "financeiro.ultimo_lancamento_a_receber.v1",
            )
            .consulta::<crate::UltimoLancamentoAPagar>("financeiro.ultimo_lancamento_a_pagar.v1")
            .comando::<crate::InformarSaldoDoBanco>("financeiro.informar_saldo_do_banco.v1")
            .comando::<crate::RegistrarCheque>("financeiro.registrar_cheque.v1")
            .comando::<crate::CompensarCheque>("financeiro.compensar_cheque.v1")
            .comando::<crate::DevolverCheque>("financeiro.devolver_cheque.v1")
            .consulta::<crate::CarteiraDeCheques>("financeiro.carteira_de_cheques.v1")
            .consulta::<crate::ReguaDeCobranca>("financeiro.regua_de_cobranca.v1")
            .consulta::<crate::FilaDeCobranca>("financeiro.fila_de_cobranca.v1")
            .comando::<crate::DefinirReguaDeCobranca>("financeiro.definir_regua_de_cobranca.v1")
            .comando::<crate::RegistrarCobranca>("financeiro.registrar_cobranca.v1")
            .comando::<crate::CriarContaDoPlano>("financeiro.criar_conta_do_plano.v1")
            .comando::<crate::CriarCategoriaNoGrupo>("financeiro.criar_categoria_no_grupo.v1")
            .comando::<crate::RenomearCategoria>("financeiro.renomear_categoria.v1")
            .comando::<crate::DesativarCategoria>("financeiro.desativar_categoria.v1")
            .comando::<crate::AplicarModeloDePlano>("financeiro.aplicar_modelo_de_plano.v1")
            .comando::<crate::VincularCategoriaAConta>("financeiro.vincular_categoria_a_conta.v1")
            .consulta::<crate::PlanoDeContas>("financeiro.plano_de_contas.v1")
            .consulta::<crate::CategoriasPorConta>("financeiro.categorias_por_conta.v1")
            .consulta::<crate::AgingAReceber>("financeiro.aging_a_receber.v1")
            .consulta::<crate::AgingAPagar>("financeiro.aging_a_pagar.v1")
            .consulta::<crate::SaudeFinanceira>("financeiro.saude.v1")
            .consulta::<crate::DfcDoPeriodo>("financeiro.dfc_do_periodo.v1")
            .consulta::<crate::DfcIndiretoDoPeriodo>("financeiro.dfc_indireto_do_periodo.v1")
            .consulta::<crate::dfc_gerencial::DfcGerencialDoAno>(
                "financeiro.dfc_gerencial_do_ano.v1",
            )
            .consulta::<crate::vencimentos::VencimentosAReceber>(
                "financeiro.vencimentos_a_receber.v1",
            )
            .consulta::<crate::vencimentos::VencimentosAPagar>("financeiro.vencimentos_a_pagar.v1")
            .consulta::<crate::relatorios::RecebimentosNoPeriodo>(
                "financeiro.recebimentos_no_periodo.v1",
            )
            .consulta::<crate::relatorios::PagamentosNoPeriodo>(
                "financeiro.pagamentos_no_periodo.v1",
            )
            .consulta::<crate::BalanceteDoPeriodo>("financeiro.balancete_do_periodo.v1")
            .consulta::<crate::DiarioDoPeriodo>("financeiro.diario_do_periodo.v1")
            .consulta::<crate::DreDoPeriodo>("financeiro.dre_do_periodo.v1")
            .consulta::<crate::DreComparativa>("financeiro.dre_comparativa.v1")
            .consulta::<crate::orcamento::OrcamentoDoAno>("financeiro.orcamento_do_ano.v1")
            .consulta::<crate::contador::DeParaDoContador>("financeiro.de_para_do_contador.v1")
            .comando::<crate::contador::DefinirDePara>("financeiro.definir_de_para.v1")
            .consulta::<crate::contador::Apontamentos>("financeiro.apontamentos.v1")
            .comando::<crate::contador::RegistrarApontamento>("financeiro.registrar_apontamento.v1")
            .comando::<crate::contador::ResponderApontamento>("financeiro.responder_apontamento.v1")
            .comando::<crate::contador::ResolverApontamento>("financeiro.resolver_apontamento.v1")
            .consulta::<crate::pagamento::PerfisDePagamento>("financeiro.perfis_de_pagamento.v1")
            .comando::<crate::orcamento::DefinirOrcamentoDaConta>(
                "financeiro.definir_orcamento_da_conta.v1",
            )
            .comando::<crate::orcamento::DefinirOrcamentoDoAno>(
                "financeiro.definir_orcamento_do_ano.v1",
            )
            .comando::<crate::orcamento::CopiarOrcamentoDoAno>(
                "financeiro.copiar_orcamento_do_ano.v1",
            )
            .consulta::<crate::projecao::ProjecaoPorCategoria>(
                "financeiro.projecao_por_categoria.v1",
            )
            .comando::<pessoal::comandos::LancarPessoal>("financeiro.lancar_pessoal.v1")
            .comando::<pessoal::comandos::MarcarPessoalPago>("financeiro.marcar_pessoal_pago.v1")
            .comando::<pessoal::comandos::ExcluirPessoal>("financeiro.excluir_pessoal.v1")
            .consulta::<pessoal::consultas::LancamentosPessoais>(
                "financeiro.lancamentos_pessoais.v1",
            )
            .consulta::<pessoal::consultas::SugestoesPessoais>("financeiro.sugestoes_pessoais.v1");
        Ok(())
    }
}
