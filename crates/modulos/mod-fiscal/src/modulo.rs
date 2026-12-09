//! O `impl Modulo` — só amarração.

use cardeal_kernel::Resultado;
use cardeal_modkit::{Manifesto, Modulo, Registro};
use cardeal_storage::ConjuntoMigracoes;

use crate::comandos::{DefinirAmbienteFiscal, InstalarCertificado, RemoverCertificado};
use crate::consultas::{SituacaoFiscal, StatusDaSefaz};
use crate::correcao::{CartasDeCorrecao, EmitirCartaDeCorrecao};
use crate::fechamento::NotasFiscaisDoMes;
use crate::manifesto::MANIFESTO;
use crate::nfce::{
    AnularDocumentoDaVenda, BuscarXmlsQueFaltam, CancelarNfce, ConfiguracaoDaNfce, ConfigurarNfce,
    DocumentoDaVenda, DocumentoFiscal, DocumentosDasVendas, DocumentosFiscais, EmitirNfceDoCupom,
    InutilizarNumero, ReenviarDocumento, ResumoDaFilaFiscal, TAREFA_TRANSMITIR,
};
use crate::nfe_venda::{ConfiguracaoDaNfe, ConfigurarNfe, DocumentoDoPedido, EmitirNfeDoPedido};
use crate::terminal::{DefinirSerieDoTerminal, SeriesDosTerminais};

/// O módulo, para registrar no [`Despachante`](cardeal_modkit::Despachante).
pub struct ModuloFiscal;

impl Modulo for ModuloFiscal {
    fn manifesto(&self) -> &'static Manifesto {
        &MANIFESTO
    }

    fn migracoes(&self) -> ConjuntoMigracoes {
        crate::migracoes::conjunto()
    }

    fn registrar(&self, registro: &mut Registro) -> Resultado<()> {
        registro
            .comando::<InstalarCertificado>("fiscal.instalar_certificado.v1")
            .comando::<RemoverCertificado>("fiscal.remover_certificado.v1")
            .comando::<DefinirAmbienteFiscal>("fiscal.definir_ambiente.v1")
            .comando::<crate::comandos::DefinirChaveDaApiFiscal>("fiscal.definir_chave_da_api.v1")
            .consulta::<SituacaoFiscal>("fiscal.situacao.v1")
            .consulta::<StatusDaSefaz>("fiscal.status_sefaz.v1")
            .comando::<ConfigurarNfce>("fiscal.configurar_nfce.v1")
            .comando::<crate::tributos_aproximados::ImportarTabelaIbpt>(
                "fiscal.importar_tabela_ibpt.v1",
            )
            .comando::<crate::tributos_aproximados::DefinirTributosPadrao>(
                "fiscal.definir_tributos_padrao.v1",
            )
            .consulta::<crate::tributos_aproximados::SituacaoTributosAproximados>(
                "fiscal.tributos_aproximados.v1",
            )
            .comando::<EmitirNfceDoCupom>("fiscal.emitir_nfce_do_cupom.v1")
            .comando::<ReenviarDocumento>("fiscal.reenviar_documento.v1")
            .comando::<CancelarNfce>("fiscal.cancelar_nfce.v1")
            .comando::<InutilizarNumero>("fiscal.inutilizar_numero.v1")
            .comando::<AnularDocumentoDaVenda>("fiscal.anular_documento_da_venda.v1")
            .comando::<DefinirSerieDoTerminal>("fiscal.definir_serie_do_terminal.v1")
            .comando::<ConfigurarNfe>("fiscal.configurar_nfe.v1")
            .comando::<EmitirCartaDeCorrecao>("fiscal.emitir_carta_de_correcao.v1")
            .consulta::<CartasDeCorrecao>("fiscal.cartas_de_correcao.v1")
            .consulta::<crate::devolucao_compra::DocumentoDaDevolucao>(
                "fiscal.documento_da_devolucao.v1",
            )
            .consulta::<crate::calendario::ObrigacoesDoMes>("fiscal.obrigacoes_do_mes.v1")
            .comando::<crate::nfse::ConfigurarNfse>("fiscal.configurar_nfse.v1")
            .consulta::<crate::nfse::ConfiguracaoDaNfse>("fiscal.configuracao_nfse.v1")
            .comando::<crate::nfse::EmitirNfseDaOs>("fiscal.emitir_nfse_da_os.v1")
            .consulta::<crate::nfse::NfseDaOs>("fiscal.nfse_da_os.v1")
            .consulta::<crate::nfse::XmlDaNfse>("fiscal.xml_da_nfse.v1")
            .consulta::<crate::nfse::NfsesEmitidas>("fiscal.nfses_emitidas.v1")
            .comando::<crate::nfse::CancelarNfse>("fiscal.cancelar_nfse.v1")
            .comando::<crate::nfce_os::EmitirNfceDasPecasDaOs>(
                "fiscal.emitir_nfce_das_pecas_da_os.v1",
            )
            .consulta::<crate::nfce_os::NfceDasPecasDaOs>("fiscal.nfce_das_pecas_da_os.v1")
            .comando::<crate::nfce_os::EmitirNfeDasPecasDaOs>(
                "fiscal.emitir_nfe_das_pecas_da_os.v1",
            )
            .consulta::<crate::nfce_os::NfeDasPecasDaOs>("fiscal.nfe_das_pecas_da_os.v1")
            .comando::<crate::devolucao_venda::EmitirNfeDaDevolucaoDeVenda>(
                "fiscal.emitir_nfe_da_devolucao_de_venda.v1",
            )
            .consulta::<crate::devolucao_venda::DocumentoDaDevolucaoDeVenda>(
                "fiscal.documento_da_devolucao_de_venda.v1",
            )
            .consulta::<ConfiguracaoDaNfe>("fiscal.configuracao_nfe.v1")
            .comando::<EmitirNfeDoPedido>("fiscal.emitir_nfe_do_pedido.v1")
            .comando::<crate::DefinirTransporteDoPedido>("fiscal.definir_transporte_do_pedido.v1")
            .consulta::<crate::TransporteDoPedido>("fiscal.transporte_do_pedido.v1")
            .consulta::<DocumentoDoPedido>("fiscal.documento_do_pedido.v1")
            .consulta::<SeriesDosTerminais>("fiscal.series_dos_terminais.v1")
            .consulta::<ConfiguracaoDaNfce>("fiscal.configuracao_nfce.v1")
            .consulta::<DocumentosFiscais>("fiscal.documentos.v1")
            .consulta::<ResumoDaFilaFiscal>("fiscal.resumo_da_fila.v1")
            .consulta::<DocumentoFiscal>("fiscal.documento.v1")
            .consulta::<DocumentoDaVenda>("fiscal.documento_da_venda.v1")
            .consulta::<DocumentosDasVendas>("fiscal.documentos_das_vendas.v1")
            .consulta::<NotasFiscaisDoMes>("fiscal.notas_do_mes.v1")
            .comando::<crate::efd::ConfigurarEfd>("fiscal.configurar_efd.v1")
            .consulta::<crate::efd::ConfiguracaoDaEfd>("fiscal.configuracao_efd.v1")
            .consulta::<crate::efd::GerarEfd>("fiscal.gerar_efd.v1")
            .comando::<crate::efd::RegistrarApuracaoIcms>("fiscal.registrar_apuracao_icms.v1")
            .comando::<BuscarXmlsQueFaltam>("fiscal.buscar_xmls_que_faltam.v1")
            .comando::<crate::GravarRegraDeCfop>("fiscal.gravar_regra_de_cfop.v1")
            .comando::<crate::GravarRegraDeIbsCbs>("fiscal.gravar_regra_de_ibs_cbs.v1")
            .comando::<crate::EncerrarRegra>("fiscal.encerrar_regra.v1")
            .comando::<crate::AjustarOperacao>("fiscal.ajustar_operacao.v1")
            .comando::<crate::CopiarRegraDeOutraEmpresa>("fiscal.copiar_regra_de_outra_empresa.v1")
            .consulta::<crate::OperacoesFiscais>("fiscal.operacoes.v1")
            .consulta::<crate::RegrasDaOperacao>("fiscal.regras_da_operacao.v1")
            .consulta::<crate::SituacaoIbsCbs>("fiscal.situacao_ibs_cbs.v1")
            .consulta::<crate::RegrasDeOutraEmpresa>("fiscal.regras_de_outra_empresa.v1")
            .consulta::<crate::SimularCfop>("fiscal.simular_cfop.v1")
            .consulta::<crate::TrilhaDoDocumento>("fiscal.trilha_do_documento.v1")
            .consulta::<crate::OperacaoDoDocumento>("fiscal.operacao_do_documento.v1")
            .tarefa(
                TAREFA_TRANSMITIR,
                "fiscal.emitir",
                crate::nfce::sqlite::transmitir_pendentes,
            );
        Ok(())
    }
}
