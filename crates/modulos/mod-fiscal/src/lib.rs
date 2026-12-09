//! # mod-fiscal
//!
//! O fiscal da empresa sobre o **`sefaz-api`**, o motor fiscal próprio da operação (ADR-0006,
//! `docs/modulos/fiscal.md`). Esta primeira fatia da onda 7 é a configuração — o que precisa
//! existir antes da primeira nota:
//!
//! - o **certificado digital A1**: conferido no envio (senha, CNPJ igual ao da empresa,
//!   validade), regravado se usar RC2 e guardado **cifrado** no cofre da instalação
//!   ([`cardeal_storage::Cofre`]) — a base só tem texto cifrado;
//! - o **ambiente** (homologação/produção);
//! - a **conexão**: o status do serviço da SEFAZ da UF da empresa, ponta a ponta;
//! - as **pendências** (sem certificado, vencendo, dados fiscais incompletos).
//!
//! Os recursos que o motor injeta ([`cardeal_modkit::Recursos`]): o `Cofre` e o
//! [`ProvedorFiscal`] (quem fala com a API — o `sefaz-api` de verdade, o simulado nos testes,
//! ou "não configurado"). [`porta_da_empresa`] junta os dois e devolve a porta fiscal pronta
//! para a empresa da sessão — é o que a emissão (próximas fatias) vai usar.

#![forbid(unsafe_code)]
#![warn(missing_docs, clippy::pedantic)]
#![allow(clippy::module_name_repetitions, clippy::must_use_candidate)]
#![allow(clippy::result_large_err)]

pub mod calendario;
pub mod cfop;
mod comandos;
mod consultas;
pub mod correcao;
pub mod devolucao_compra;
pub mod devolucao_venda;
mod documento;
pub mod efd;
mod erros;
mod explicacao;
mod fechamento;
mod manifesto;
#[cfg(feature = "sqlite")]
mod migracoes;
#[cfg(feature = "sqlite")]
mod modulo;
#[cfg(feature = "sqlite")]
mod montagem;
mod nfce;
pub mod nfce_os;
mod nfe_venda;
pub mod nfse;
mod provedor;
pub mod regras;
#[cfg(feature = "sqlite")]
mod sql;
#[cfg(feature = "sqlite")]
mod sql_documento;
mod terminal;
mod tipos;
pub mod transferencia;
mod transporte;
mod tributacao;
pub mod tributos_aproximados;

pub use cardeal_fiscal::{AmbienteFiscal, ModeloFiscal, StatusSefaz};
pub use cardeal_regras_fiscais as motor;
pub use comandos::{
    DefinirAmbienteFiscal, DefinirChaveDaApiFiscal, InstalarCertificado, RemoverCertificado,
};
pub use consultas::{SituacaoFiscal, StatusDaSefaz};
pub use documento::{
    decidir, decidir_busca, decidir_evento, em_contingencia, espera, esperar,
    justificativa_da_contingencia, nao_reemitir, pede_contingencia, pede_substituicao, pede_svc,
    pedido_da_anulacao, pedido_da_substituida, protocolo_no_evento, svc_nao_atende, Busca,
    Desfecho, DocumentoResumo, EstadoDocumento, Mudanca, PedidoDocumento, PrazoDeCancelamento,
    ResumoFiscal, JANELA_DA_SUBSTITUICAO_SEGUNDOS, JUSTIFICATIVA_DA_SUBSTITUICAO,
    PRAZO_DA_CONTINGENCIA_SEGUNDOS, TENTATIVAS_DA_BUSCA,
};
pub use erros::ErroModuloFiscal;
pub use explicacao::explicar;
pub use fechamento::{
    dia_da_emissao, CartaDoMes, NfseDoMes, NotaDoMes, NotasDoMes, NotasFiscaisDoMes, SituacaoNoMes,
    XmlQueFalta,
};
pub use manifesto::{ID, MANIFESTO};
#[cfg(feature = "sqlite")]
pub use modulo::ModuloFiscal;
#[cfg(feature = "sqlite")]
pub use montagem::{codigo_do_produto, marcar_homologacao, DESCRICAO_HOMOLOGACAO};
pub use nfce::{
    AnularDocumentoDaVenda, BuscarXmlsQueFaltam, CancelarNfce, ConfiguracaoDaNfce,
    ConfiguracaoNfce, ConfigurarNfce, DetalheDocumento, DocumentoDaVenda, DocumentoFiscal,
    DocumentosDasVendas, DocumentosFiscais, EmitirNfceDoCupom, InutilizarNumero, ReenviarDocumento,
    ResumoDaFilaFiscal, TAREFA_TRANSMITIR,
};
pub use nfe_venda::{
    ConfiguracaoDaNfe, ConfiguracaoNfe, ConfigurarNfe, DocumentoDoPedido, EmitirNfeDoPedido,
    ORIGEM_VENDAS,
};
pub use provedor::ProvedorFiscal;
#[cfg(feature = "sqlite")]
pub use provedor::{ambiente_da_empresa, porta_da_empresa, porta_da_empresa_no_ambiente};
pub use regras::{
    AjustarOperacao, ConjuntoDeRegras, CopiarRegraDeOutraEmpresa, EncerrarRegra, GravarRegraDeCfop,
    GravarRegraDeIbsCbs, LinhaDaTrilha, OperacaoDoDocumento, OperacaoNoDocumento, OperacoesFiscais,
    RegraGravada, RegraNaLista, RegrasDaOperacao, RegrasDeOutraEmpresa, SimulacaoCfop, SimularCfop,
    SituacaoDoIbsCbs, SituacaoIbsCbs, TrilhaDoDocumento,
};
pub use terminal::{DefinirSerieDoTerminal, SerieDoTerminal, SeriesDosTerminais};
pub use tipos::{
    CertificadoResumo, PendenciaFiscal, SituacaoFiscalDaEmpresa, ALERTA_VENCIMENTO_DIAS,
};
pub use transporte::{DefinirTransporteDoPedido, TransporteDaNota, TransporteDoPedido};
pub use tributacao::{tributar, TributacaoDoItem};
