//! # cardeal-pdf
//!
//! Geração dos documentos PDF do Cardeal: o **orçamento profissional**, o **comprovante de
//! ordem de serviço** e o **relatório tabular** (o pacote do contador: DRE, DFC, balancete) — ambos com cabeçalho com a logo e os dados da empresa, tabela de itens
//! paginada, quadro de totais e rodapé de aceite. Os dois documentos compartilham o mesmo
//! motor de composição (`layout::Compositor`) — cabeçalho, tabela, totais e aceite são
//! literalmente o mesmo código; só os blocos de identificação (cliente+assunto vs.
//! cliente+equipamento+diagnóstico+garantia) são específicos de cada um.
//!
//! O escritor de PDF é próprio ([`documento`]) — PDF 1.7 mínimo com as fontes padrão
//! (Helvetica / Helvetica-Bold, `WinAnsiEncoding`), sem nenhuma biblioteca de PDF ou de
//! compressão. Só `image` entra, para decodificar a logo.
//!
//! ```no_run
//! use cardeal_pdf::{gerar_orcamento, IdentidadeEmpresa, OrcamentoPdf};
//! # fn exemplo(empresa: IdentidadeEmpresa, orc: OrcamentoPdf) -> Result<(), cardeal_pdf::ErroPdf> {
//! let bytes = gerar_orcamento(&empresa, &orc, cardeal_kernel::Instante::agora())?;
//! std::fs::write("orcamento.pdf", bytes).unwrap();
//! # Ok(()) }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs, clippy::pedantic)]
#![allow(clippy::module_name_repetitions, clippy::must_use_candidate)]
// Um crate de layout e de serialização de formato binário: converter coordenadas em `f32`,
// componentes de cor em byte e tamanhos de objeto em texto é o trabalho, não um descuido.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap,
    clippy::return_self_not_must_use
)]

mod barras;
mod bobina;
mod comprovante;
mod danfce;
mod danfe;
mod danfse;
mod documento;
mod escpos;
mod fonte;
mod imagem;
mod layout;
mod previa;

pub use bobina::Bobina;
pub use comprovante::{gerar_comprovante, ComprovantePdf, ItemComprovante};
pub use danfce::{chave_em_grupos, gerar_danfce, DanfcePdf, ItemDanfce};
pub use danfe::{
    gerar_danfe, DanfePdf, DestinatarioDanfe, DuplicataDanfe, ItemDanfe, TotaisDanfe,
    TransporteDanfe,
};
pub use danfse::{
    gerar_danfse, url_consulta_publica, DanfsePdf, DestinatarioDanfse, FederalDanfse, IbsCbsDanfse,
    IssqnDanfse, MarcaDanfse, PessoaDanfse, TotaisNfse,
};
pub use escpos::{comprovante_escpos, danfce_escpos, teste_escpos, OpcoesEscPos};
pub use previa::{renderizar, PaginaRenderizada};

use cardeal_kernel::{Data, Dinheiro, Instante, Percentual, Preco, Quantidade};

/// O que pode falhar ao gerar um PDF.
#[derive(Debug, thiserror::Error)]
pub enum ErroPdf {
    /// A logo cadastrada não é uma imagem PNG/JPEG válida.
    #[error("logo inválida: {0}")]
    Logo(String),
    /// O conteúdo não cabe num QR Code.
    #[error("QR Code: {0}")]
    QrCode(String),
    /// O PDF não abriu para a prévia.
    #[error("prévia do PDF: {0}")]
    Previa(String),
}

/// A identidade da empresa que aparece no cabeçalho e no rodapé do documento.
#[derive(Debug, Clone, Default)]
pub struct IdentidadeEmpresa {
    /// Nome fantasia — o nome grande do cabeçalho.
    pub nome_fantasia: String,
    /// Razão social — a linha discreta abaixo do nome fantasia.
    pub razao_social: String,
    /// CNPJ já formatado (`00.000.000/0000-00`).
    pub cnpj: String,
    /// Endereço em uma linha.
    pub endereco: String,
    /// Telefone.
    pub telefone: String,
    /// E-mail.
    pub email: String,
    /// Site.
    pub site: String,
    /// Bytes de um PNG/JPEG com a logo, se houver.
    pub logo_png: Option<Vec<u8>>,
}

/// Uma linha da tabela de itens.
#[derive(Debug, Clone)]
pub struct ItemPdf {
    /// Descrição livre (serviço, peça, etapa…).
    pub descricao: String,
    /// Quantidade.
    pub quantidade: Quantidade,
    /// Unidade (`un`, `h`, `m²`…). Pode ser vazia.
    pub unidade: String,
    /// Preço unitário.
    pub preco_unitario: Preco,
    /// Desconto do item em pontos percentuais.
    pub desconto_pct: Percentual,
    /// Total da linha, já com o desconto aplicado.
    pub total: Dinheiro,
}

/// Os dados de um orçamento a imprimir.
#[derive(Debug, Clone)]
pub struct OrcamentoPdf {
    /// Número sequencial.
    pub numero: u64,
    /// Nome do cliente.
    pub cliente_nome: String,
    /// Documento do cliente (pode ser vazio).
    pub cliente_documento: String,
    /// Contato do cliente — telefone/e-mail (pode ser vazio).
    pub cliente_contato: String,
    /// Assunto / título do trabalho.
    pub assunto: String,
    /// Texto de apresentação/escopo (pode ser vazio).
    pub descricao: String,
    /// Data de emissão.
    pub data_emissao: Data,
    /// Validade da proposta.
    pub validade: Data,
    /// Condições de pagamento (pode ser vazio).
    pub condicoes_pagamento: String,
    /// Prazo de entrega/execução (pode ser vazio).
    pub prazo_entrega: String,
    /// Observações gerais (pode ser vazio).
    pub observacoes: String,
    /// Nome de quem emitiu — vai no rodapé (pode ser vazio).
    pub responsavel: String,
    /// As linhas.
    pub itens: Vec<ItemPdf>,
    /// Soma dos itens antes do desconto.
    pub subtotal: Dinheiro,
    /// Desconto total (soma dos descontos de item).
    pub desconto: Dinheiro,
    /// Total líquido.
    pub total: Dinheiro,
}

/// Gera os bytes do PDF de um orçamento.
///
/// # Errors
/// [`ErroPdf::Logo`] se `empresa.logo_png` não decodificar.
pub fn gerar_orcamento(
    empresa: &IdentidadeEmpresa,
    orcamento: &OrcamentoPdf,
    gerado_em: Instante,
) -> Result<Vec<u8>, ErroPdf> {
    layout::gerar(empresa, orcamento, gerado_em)
}

/// Os dados de um **pedido de compra** a mandar ao fornecedor: o que se encomenda, a que
/// preço, o frete, a entrega e o pagamento combinados.
#[derive(Debug, Clone)]
pub struct PedidoCompraPdf {
    /// O número do pedido (o fornecedor o repete na nota, no `xPed`).
    pub numero: u64,
    /// O fornecedor.
    pub fornecedor_nome: String,
    /// O CNPJ/CPF do fornecedor, formatado (vazio se não houver).
    pub fornecedor_documento: String,
    /// Telefone ou e-mail do fornecedor (vazio se não houver).
    pub fornecedor_contato: String,
    /// O dia do pedido.
    pub data: Data,
    /// A entrega combinada.
    pub previsao_entrega: Option<Data>,
    /// A condição de pagamento.
    pub condicao_pagamento: String,
    /// Observações para o fornecedor.
    pub observacoes: String,
    /// Os itens.
    pub itens: Vec<ItemPdf>,
    /// A soma dos itens.
    pub subtotal: Dinheiro,
    /// O frete.
    pub frete: Dinheiro,
    /// Itens + frete.
    pub total: Dinheiro,
    /// Quem fez o pedido.
    pub responsavel: String,
}

/// Gera os bytes do PDF de um pedido de compra.
///
/// # Errors
/// [`ErroPdf::Logo`] se `empresa.logo_png` não decodificar.
pub fn gerar_pedido_compra(
    empresa: &IdentidadeEmpresa,
    pedido: &PedidoCompraPdf,
    gerado_em: Instante,
) -> Result<Vec<u8>, ErroPdf> {
    layout::gerar_pedido(empresa, pedido, gerado_em)
}

/// Os dados de um comprovante/laudo de Ordem de Serviço a imprimir — o registro que fica com
/// a assistência técnica e a via que o cliente leva na entrega do equipamento: o que era, o
/// diagnóstico, o que foi aplicado (peças + mão de obra), quanto custou e a garantia.
#[derive(Debug, Clone)]
pub struct ComprovanteOsPdf {
    /// Número sequencial da OS.
    pub numero: u64,
    /// Situação atual, já em texto amigável (ex.: "Concluída e faturada").
    pub situacao: String,
    /// Nome do cliente.
    pub cliente_nome: String,
    /// Documento do cliente (pode ser vazio).
    pub cliente_documento: String,
    /// Contato do cliente — telefone/e-mail (pode ser vazio).
    pub cliente_contato: String,
    /// Descrição do equipamento ("Notebook Dell XPS 13").
    pub equipamento: String,
    /// Número de série, IMEI ou etiqueta (vazio = não informado).
    pub numero_serie: String,
    /// Acessórios e condição na entrada ("carregador, tela trincada no canto"); vazio = omitido.
    pub acessorios: String,
    /// A data prometida ao cliente.
    pub previsao_entrega: Option<Data>,
    /// Data de abertura.
    pub data_abertura: Data,
    /// Defeito relatado pelo cliente na abertura (pode ser vazio se ainda não há laudo).
    pub defeito_relatado: String,
    /// Diagnóstico técnico (pode ser vazio se ainda não há laudo).
    pub diagnostico: String,
    /// As linhas de peça e mão de obra aplicadas/orçadas, já formatadas para impressão.
    pub itens: Vec<ItemPdf>,
    /// Soma dos itens.
    pub subtotal: Dinheiro,
    /// Total (igual a `subtotal` — a OS não tem desconto de cabeçalho separado).
    pub total: Dinheiro,
    /// Dias de garantia sobre o serviço (0 = sem garantia).
    pub garantia_dias: u16,
    /// Nome de quem aprovou o orçamento, se já aprovado (pode ser vazio).
    pub aprovado_por: String,
    /// Nome do técnico responsável (pode ser vazio, se não resolvido).
    pub tecnico_responsavel: String,
}

/// Gera os bytes do PDF de um comprovante de Ordem de Serviço.
///
/// # Errors
/// [`ErroPdf::Logo`] se `empresa.logo_png` não decodificar.
pub fn gerar_comprovante_os(
    empresa: &IdentidadeEmpresa,
    comprovante: &ComprovanteOsPdf,
    gerado_em: Instante,
) -> Result<Vec<u8>, ErroPdf> {
    layout::gerar_os(
        empresa,
        comprovante,
        &OpcoesDocumentoOs::default(),
        gerado_em,
    )
}

/// Que documento sai de uma OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TipoDocumentoOs {
    /// O comprovante de sempre (entrada, andamento ou entrega).
    #[default]
    Comprovante,
    /// O orçamento para o cliente aprovar — valor estimado, válido até `validade`.
    Orcamento {
        /// Até quando o orçamento vale.
        validade: Data,
    },
    /// O relatório do serviço feito — "a nota do que foi feito", para a entrega.
    Relatorio,
}

/// Uma forma de pagamento com o seu total (ex.: "Pix" — "5% de desconto" — R$ 95,00).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormaPagamentoPdf {
    /// A forma ("Pix", "Dinheiro", "Cartão de crédito").
    pub forma: String,
    /// A condição ("à vista, 5% de desconto", "em até 10x de R$ 10,00").
    pub condicao: String,
    /// O total nessa forma.
    pub total: Dinheiro,
}

/// Como montar o documento de uma OS ([`gerar_documento_os`]).
#[derive(Debug, Clone, Default)]
pub struct OpcoesDocumentoOs {
    /// Comprovante, orçamento ou relatório.
    pub tipo: TipoDocumentoOs,
    /// `true`: a tabela com o valor de cada peça e serviço. `false`: só o que entra (sem
    /// valores por linha) e o total.
    pub detalhado: bool,
    /// As formas de pagamento com o total de cada uma (vazio = bloco omitido).
    pub formas_pagamento: Vec<FormaPagamentoPdf>,
    /// Observações livres no fim (pode ser vazio).
    pub observacoes: String,
}

/// Gera o PDF de um documento de OS — orçamento, relatório do serviço ou comprovante —, com
/// ou sem o valor de cada item e com as formas de pagamento.
///
/// # Errors
/// [`ErroPdf::Logo`] se `empresa.logo_png` não decodificar.
pub fn gerar_documento_os(
    empresa: &IdentidadeEmpresa,
    os: &ComprovanteOsPdf,
    opcoes: &OpcoesDocumentoOs,
    gerado_em: Instante,
) -> Result<Vec<u8>, ErroPdf> {
    layout::gerar_os(empresa, os, opcoes, gerado_em)
}

/// Uma coluna de um relatório tabular.
#[derive(Debug, Clone)]
pub struct ColunaRelatorio {
    /// O título no cabeçalho da tabela.
    pub titulo: String,
    /// O peso na largura (a página é dividida na proporção dos pesos).
    pub peso: f32,
    /// Alinhar à direita (números).
    pub direita: bool,
}

/// Uma linha de um relatório tabular.
#[derive(Debug, Clone, Default)]
pub struct LinhaRelatorio {
    /// Os textos de cada coluna, já formatados.
    pub celulas: Vec<String>,
    /// Em negrito (totais, agrupadoras).
    pub destaque: bool,
    /// O recuo da primeira coluna, em níveis (árvore de contas).
    pub recuo: u8,
}

/// Uma seção: título, nota explicativa e a tabela.
#[derive(Debug, Clone)]
pub struct SecaoRelatorio {
    /// O título da seção.
    pub titulo: String,
    /// Um parágrafo explicativo, se houver.
    pub nota: Option<String>,
    /// As colunas.
    pub colunas: Vec<ColunaRelatorio>,
    /// As linhas.
    pub linhas: Vec<LinhaRelatorio>,
}

/// Um relatório tabular com o cabeçalho da empresa: título, subtítulo e seções.
#[derive(Debug, Clone)]
pub struct RelatorioPdf {
    /// O título ("Pacote do contador").
    pub titulo: String,
    /// O subtítulo ("Outubro de 2026").
    pub subtitulo: String,
    /// As seções, na ordem.
    pub secoes: Vec<SecaoRelatorio>,
}

/// Gera os bytes de um relatório tabular.
///
/// # Errors
/// [`ErroPdf::Logo`] se `empresa.logo_png` não decodificar.
pub fn gerar_relatorio(
    empresa: &IdentidadeEmpresa,
    relatorio: &RelatorioPdf,
    gerado_em: Instante,
) -> Result<Vec<u8>, ErroPdf> {
    layout::gerar_relatorio(empresa, relatorio, gerado_em)
}
