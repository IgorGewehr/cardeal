//! A NFC-e a emitir e o retorno da SEFAZ — os tipos que atravessam a [`crate::PortaFiscal`].
//!
//! Espelham o `NFCeRequest`/`SefazResponse` do `sefaz-api`, mas com os tipos do Cardeal
//! (dinheiro exato, CNPJ validado, UF). Quem monta a nota é `mod-fiscal`, a partir da venda;
//! quem converte para o JSON da API é o adaptador ([`crate::ApiFiscalHttp`]). A nota é
//! guardada (sem segredo nenhum) junto do documento fiscal, como foi emitida.

use cardeal_kernel::{
    Arredondamento, Cnpj, Cpf, Dinheiro, Fuso, Instante, Percentual, Preco, Quantidade, Uf,
};
use cardeal_storage::Segredo;
use serde::{Deserialize, Serialize};

/// O regime do emitente na NF-e (CRT).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Crt {
    /// 1 — Simples Nacional (inclui o MEI).
    SimplesNacional,
    /// 2 — Simples Nacional com receita acima do sublimite.
    SimplesExcessoSublimite,
    /// 3 — Regime normal (Lucro Presumido/Real).
    RegimeNormal,
}

impl Crt {
    /// O código do XML.
    #[must_use]
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::SimplesNacional => "1",
            Self::SimplesExcessoSublimite => "2",
            Self::RegimeNormal => "3",
        }
    }

    /// Verdadeiro para o Simples (usa CSOSN no lugar do CST do ICMS).
    #[must_use]
    pub const fn e_simples(self) -> bool {
        !matches!(self, Self::RegimeNormal)
    }
}

/// O endereço do emitente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnderecoEmitente {
    /// Logradouro.
    pub logradouro: String,
    /// Número.
    pub numero: String,
    /// Complemento.
    pub complemento: String,
    /// Bairro.
    pub bairro: String,
    /// Código IBGE do município (7 dígitos).
    pub codigo_municipio: String,
    /// Município.
    pub municipio: String,
    /// UF.
    pub uf: Uf,
    /// CEP (8 dígitos).
    pub cep: String,
    /// Telefone (só dígitos), se houver.
    pub telefone: Option<String>,
}

/// O emitente.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Emitente {
    /// CNPJ.
    pub cnpj: Cnpj,
    /// Razão social.
    pub razao_social: String,
    /// Nome fantasia.
    pub nome_fantasia: String,
    /// Inscrição estadual (ou `ISENTO`).
    pub inscricao_estadual: String,
    /// Inscrição municipal.
    pub inscricao_municipal: Option<String>,
    /// Regime.
    pub crt: Crt,
    /// Endereço.
    pub endereco: EnderecoEmitente,
}

/// O ICMS do item: CST (regime normal) ou CSOSN (Simples), com base, alíquota e valor quando
/// tributado.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IcmsItem {
    /// Origem da mercadoria (0 a 8).
    pub origem: u8,
    /// CST (regime normal).
    pub cst: Option<String>,
    /// CSOSN (Simples).
    pub csosn: Option<String>,
    /// Base de cálculo.
    pub base: Option<Dinheiro>,
    /// Alíquota.
    pub aliquota: Option<Percentual>,
    /// Valor.
    pub valor: Option<Dinheiro>,
    /// Redução da base, quando houver (CST 20).
    pub reducao_base: Option<Percentual>,
}

/// PIS ou COFINS do item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContribuicaoItem {
    /// CST (2 dígitos).
    pub cst: String,
    /// Base de cálculo.
    pub base: Option<Dinheiro>,
    /// Alíquota.
    pub aliquota: Option<Percentual>,
    /// Valor.
    pub valor: Option<Dinheiro>,
}

/// O grupo `IBSCBS` de um item (Reforma Tributária, NT 2025.002-RTC): a classificação (CST e
/// `cClassTrib`) e o IBS e a CBS destacados sobre uma base única. A nota guarda os valores — uma
/// nota emitida não se recalcula.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IbsCbsItem {
    /// CST do IBS/CBS (3 dígitos).
    pub cst: String,
    /// `cClassTrib` (6 dígitos).
    pub cclass_trib: String,
    /// A base de cálculo (única para o IBS e a CBS).
    pub base: Dinheiro,
    /// Alíquota do IBS da UF.
    pub aliquota_ibs_uf: Percentual,
    /// Valor do IBS da UF.
    pub valor_ibs_uf: Dinheiro,
    /// Alíquota do IBS do município.
    pub aliquota_ibs_mun: Percentual,
    /// Valor do IBS do município.
    pub valor_ibs_mun: Dinheiro,
    /// Alíquota da CBS.
    pub aliquota_cbs: Percentual,
    /// Valor da CBS.
    pub valor_cbs: Dinheiro,
}

impl IbsCbsItem {
    /// Calcula os valores: cada um é `base × alíquota`, arredondado ao centavo.
    #[must_use]
    pub fn calcular(
        cst: &str,
        cclass_trib: &str,
        base: Dinheiro,
        aliquota_ibs_uf: Percentual,
        aliquota_ibs_mun: Percentual,
        aliquota_cbs: Percentual,
    ) -> Self {
        let valor = |p: Percentual| base.aplicar(p, Arredondamento::MeioAcima);
        Self {
            cst: cst.to_owned(),
            cclass_trib: cclass_trib.to_owned(),
            base,
            aliquota_ibs_uf,
            valor_ibs_uf: valor(aliquota_ibs_uf),
            aliquota_ibs_mun,
            valor_ibs_mun: valor(aliquota_ibs_mun),
            aliquota_cbs,
            valor_cbs: valor(aliquota_cbs),
        }
    }

    /// O IBS total do item (UF + município) — o `vIBS`.
    #[must_use]
    pub fn valor_ibs(&self) -> Dinheiro {
        self.valor_ibs_uf + self.valor_ibs_mun
    }

    /// A classificação é bem formada: CST de 3 e `cClassTrib` de 6 dígitos.
    ///
    /// # Errors
    /// A frase do que está errado.
    pub fn conferir(&self) -> Result<(), String> {
        let digitos = |t: &str, n: usize| t.len() == n && t.bytes().all(|b| b.is_ascii_digit());
        if !digitos(&self.cst, 3) {
            return Err(format!(
                "o CST do IBS/CBS \"{}\" precisa ter 3 dígitos",
                self.cst
            ));
        }
        if !digitos(&self.cclass_trib, 6) {
            return Err(format!(
                "o cClassTrib \"{}\" precisa ter 6 dígitos",
                self.cclass_trib
            ));
        }
        Ok(())
    }
}

/// Os impostos de um item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpostosItem {
    /// ICMS.
    pub icms: IcmsItem,
    /// PIS.
    pub pis: ContribuicaoItem,
    /// COFINS.
    pub cofins: ContribuicaoItem,
    /// IBS e CBS (grupo `IBSCBS`), quando a nota destaca. Sem ele o grupo sai omitido.
    #[serde(default)]
    pub ibs_cbs: Option<IbsCbsItem>,
}

/// Um item da nota.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDocumento {
    /// Código do produto no emitente.
    pub codigo: String,
    /// GTIN/EAN (`None` sai como `SEM GTIN`).
    pub gtin: Option<String>,
    /// Descrição.
    pub descricao: String,
    /// NCM (8 dígitos).
    pub ncm: String,
    /// CEST (7 dígitos), quando houver.
    pub cest: Option<String>,
    /// CFOP (4 dígitos).
    pub cfop: String,
    /// Unidade comercial ("UN", "KG"...).
    pub unidade: String,
    /// Quantidade.
    pub quantidade: Quantidade,
    /// Valor unitário.
    pub valor_unitario: Preco,
    /// Valor bruto do item (`quantidade × valor_unitario`, arredondado) — o `vProd`.
    pub valor_bruto: Dinheiro,
    /// Desconto do item — o `vDesc`.
    pub desconto: Dinheiro,
    /// Impostos.
    pub impostos: ImpostosItem,
}

impl ItemDocumento {
    /// O valor líquido do item (bruto − desconto).
    #[must_use]
    pub fn valor_liquido(&self) -> Dinheiro {
        self.valor_bruto - self.desconto
    }
}

/// O meio de pagamento (`tPag`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MeioPagamento {
    /// 01 — dinheiro.
    Dinheiro,
    /// 03 — cartão de crédito.
    CartaoCredito,
    /// 04 — cartão de débito.
    CartaoDebito,
    /// 17 — Pix.
    Pix,
    /// 05 — crédito loja (a venda a prazo, o fiado, o crediário).
    CreditoLoja,
    /// 99 — outros.
    Outros,
}

impl MeioPagamento {
    /// O código `tPag`.
    #[must_use]
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::Dinheiro => "01",
            Self::CartaoCredito => "03",
            Self::CartaoDebito => "04",
            Self::Pix => "17",
            Self::CreditoLoja => "05",
            Self::Outros => "99",
        }
    }

    /// Pagamento eletrônico (cartão e Pix) leva o grupo `card` na NFC-e — a NT 2025.001 o exige
    /// também no Pix (aqui sempre "não integrado": POS/QR à parte). É o que o `gestao-raiz`, em
    /// produção, manda (`03`, `04`, `17`).
    #[must_use]
    pub const fn exige_grupo_cartao(self) -> bool {
        matches!(self, Self::CartaoCredito | Self::CartaoDebito | Self::Pix)
    }
}

/// Um pagamento.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PagamentoDocumento {
    /// O meio.
    pub meio: MeioPagamento,
    /// O valor.
    pub valor: Dinheiro,
}

/// O documento do consumidor. Enum próprio (e não o `Documento` do kernel, que é serializado
/// com etiqueta adjacente) porque a nota é guardada em `postcard`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentoConsumidor {
    /// Pessoa física.
    Cpf(Cpf),
    /// Pessoa jurídica.
    Cnpj(Cnpj),
}

/// O consumidor identificado ("CPF na nota").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Consumidor {
    /// CPF ou CNPJ.
    pub documento: DocumentoConsumidor,
    /// Nome, se informado.
    pub nome: Option<String>,
}

/// Se o destinatário da NF-e é contribuinte do ICMS (`indIEDest`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IndicadorIe {
    /// 1 — contribuinte, com a inscrição estadual.
    Contribuinte,
    /// 2 — contribuinte isento de inscrição.
    Isento,
    /// 9 — não contribuinte (o consumidor; quem não tem IE).
    NaoContribuinte,
}

impl IndicadorIe {
    /// O código `indIEDest`.
    #[must_use]
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::Contribuinte => "1",
            Self::Isento => "2",
            Self::NaoContribuinte => "9",
        }
    }
}

/// O destinatário da NF-e.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Destinatario {
    /// CPF ou CNPJ.
    pub documento: DocumentoConsumidor,
    /// O nome (ou a razão social).
    pub nome: String,
    /// Se é contribuinte do ICMS.
    pub indicador_ie: IndicadorIe,
    /// A inscrição estadual (do contribuinte).
    pub inscricao_estadual: Option<String>,
    /// O endereço, com o código IBGE do município.
    pub endereco: EnderecoEmitente,
    /// O e-mail (a SEFAZ manda o XML para ele).
    pub email: Option<String>,
}

/// Uma NF-e (modelo 55) pronta para emitir — sem certificado.
// Os quatro `bool` são os indicadores da nota (`tpNF`, `indFinal`, `indPres`, `indPag`).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nfe {
    /// O emitente.
    pub emitente: Emitente,
    /// O destinatário.
    pub destinatario: Destinatario,
    /// Os itens.
    pub itens: Vec<ItemDocumento>,
    /// A natureza da operação ("Venda de mercadoria").
    pub natureza: String,
    /// Saída (`tpNF = 1`) ou entrada (`0`, a devolução que a empresa recebe).
    pub saida: bool,
    /// A finalidade.
    pub finalidade: crate::nfe::FinalidadeNfe,
    /// As chaves das notas referenciadas (obrigatórias na devolução).
    pub referencias: Vec<String>,
    /// Operação com consumidor final (`indFinal`).
    pub consumidor_final: bool,
    /// Presencial (`indPres = 1`) ou não (`9`).
    pub presencial: bool,
    /// Os pagamentos.
    pub pagamentos: Vec<PagamentoDocumento>,
    /// A prazo (`indPag = 1`): com as duplicatas.
    pub a_prazo: bool,
    /// As duplicatas (`cobr/dup`).
    pub duplicatas: Vec<crate::nfe::Duplicata>,
    /// A série.
    pub serie: u32,
    /// O número.
    pub numero: u64,
    /// Informações complementares.
    pub informacoes: Option<String>,
    /// Na devolução, o que cada item devolve além do ICMS próprio (alinhado com `itens`;
    /// vazio na venda).
    pub devolvidos: Vec<DevolucaoDoItem>,
    /// O transporte (`transp`): sem frete por padrão. Fica no fim: as notas guardadas antes
    /// dele se leem por [`Nfe::de_postcard`].
    pub transporte: crate::transporte::Transporte,
}

/// A NF-e como era guardada antes do transporte (postcard não descreve os campos: a nota antiga
/// termina antes). Só para ler.
#[derive(Deserialize)]
#[allow(clippy::struct_excessive_bools)]
struct NfeSemTransporte {
    emitente: Emitente,
    destinatario: Destinatario,
    itens: Vec<ItemDocumento>,
    natureza: String,
    saida: bool,
    finalidade: crate::nfe::FinalidadeNfe,
    referencias: Vec<String>,
    consumidor_final: bool,
    presencial: bool,
    pagamentos: Vec<PagamentoDocumento>,
    a_prazo: bool,
    duplicatas: Vec<crate::nfe::Duplicata>,
    serie: u32,
    numero: u64,
    informacoes: Option<String>,
    devolvidos: Vec<DevolucaoDoItem>,
}

impl From<NfeSemTransporte> for Nfe {
    fn from(n: NfeSemTransporte) -> Self {
        Self {
            emitente: n.emitente,
            destinatario: n.destinatario,
            itens: n.itens,
            natureza: n.natureza,
            saida: n.saida,
            finalidade: n.finalidade,
            referencias: n.referencias,
            consumidor_final: n.consumidor_final,
            presencial: n.presencial,
            pagamentos: n.pagamentos,
            a_prazo: n.a_prazo,
            duplicatas: n.duplicatas,
            serie: n.serie,
            numero: n.numero,
            informacoes: n.informacoes,
            devolvidos: n.devolvidos,
            transporte: crate::transporte::Transporte::default(),
        }
    }
}

impl Nfe {
    /// Lê a nota guardada (postcard), inclusive a de antes do transporte (sem frete).
    ///
    /// # Errors
    /// Os bytes não são uma NF-e de nenhuma das duas formas.
    pub fn de_postcard(bytes: &[u8]) -> Result<Self, postcard::Error> {
        postcard::from_bytes::<Self>(bytes)
            .or_else(|_| postcard::from_bytes::<NfeSemTransporte>(bytes).map(Into::into))
    }

    /// O total da nota (`vNF`): os líquidos dos itens, mais o ST, o FCP do ST e o IPI
    /// devolvidos.
    #[must_use]
    pub fn total(&self) -> Dinheiro {
        let itens: Dinheiro = self.itens.iter().map(ItemDocumento::valor_liquido).sum();
        itens + self.devolvidos.iter().map(DevolucaoDoItem::soma).sum()
    }
}

/// O que um item da NF-e de devolução devolve além do ICMS próprio: o ST e o FCP do ST que a
/// compra destacou e o IPI que o comércio pagou (`impostoDevol`, NT 2016.002) — na proporção do
/// que volta.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevolucaoDoItem {
    /// A modalidade da base do ST (`modBCST`), quando há ST.
    pub modalidade_st: Option<String>,
    /// A margem do ST (`pMVAST`).
    pub mva_st: Option<Percentual>,
    /// A base do ST.
    pub base_st: Dinheiro,
    /// A alíquota do ST.
    pub aliquota_st: Option<Percentual>,
    /// O ST.
    pub valor_st: Dinheiro,
    /// A base do FCP do ST.
    pub base_fcp_st: Dinheiro,
    /// A alíquota do FCP do ST.
    pub aliquota_fcp_st: Option<Percentual>,
    /// O FCP do ST.
    pub valor_fcp_st: Dinheiro,
    /// Quanto da mercadoria da compra volta (`pDevol`).
    pub percentual_devolvido: Percentual,
    /// O IPI devolvido (`vIPIDevol`).
    pub ipi_devolvido: Dinheiro,
    /// O frete da compra que volta com o item (`vFrete`).
    pub frete: Dinheiro,
    /// O seguro (`vSeg`).
    pub seguro: Dinheiro,
    /// As outras despesas (`vOutro`).
    pub outras: Dinheiro,
}

impl DevolucaoDoItem {
    /// O que soma no total da nota além do líquido do item: ST, FCP do ST, IPI devolvido,
    /// frete, seguro e outras despesas.
    #[must_use]
    pub fn soma(&self) -> Dinheiro {
        self.valor_st
            + self.valor_fcp_st
            + self.ipi_devolvido
            + self.frete
            + self.seguro
            + self.outras
    }
}

/// Uma NFC-e (modelo 65) pronta para emitir — sem certificado nem CSC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Nfce {
    /// O emitente.
    pub emitente: Emitente,
    /// Os itens.
    pub itens: Vec<ItemDocumento>,
    /// Os pagamentos (somam o total da nota, ou mais — a diferença é o troco).
    pub pagamentos: Vec<PagamentoDocumento>,
    /// O troco.
    pub troco: Dinheiro,
    /// O consumidor, se identificado.
    pub consumidor: Option<Consumidor>,
    /// A série.
    pub serie: u32,
    /// O número.
    pub numero: u64,
    /// Informações complementares (vão impressas no DANFCE).
    pub informacoes: Option<String>,
}

impl Nfce {
    /// O total da nota (`vNF` = soma dos líquidos).
    #[must_use]
    pub fn total(&self) -> Dinheiro {
        self.itens.iter().map(ItemDocumento::valor_liquido).sum()
    }
}

/// O Código de Segurança do Contribuinte da NFC-e (cadastrado na SEFAZ da UF).
#[derive(Debug, Clone)]
pub struct Csc {
    /// O identificador (ex.: "000001").
    pub id: String,
    /// O token.
    pub token: Segredo<String>,
}

/// O pedido de inutilização de uma faixa de números que nunca vão ser usados.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoInutilizacao {
    /// O CNPJ do emitente.
    pub cnpj: Cnpj,
    /// NF-e ou NFC-e.
    pub modelo: crate::porta::ModeloFiscal,
    /// A série.
    pub serie: u32,
    /// O primeiro número.
    pub inicio: u64,
    /// O último número.
    pub fim: u64,
    /// O ano (dois dígitos) em que os números seriam usados.
    pub ano: u16,
    /// A justificativa (15 a 255 caracteres).
    pub justificativa: String,
    /// A UF do emitente.
    pub uf: Uf,
}

/// Como a SEFAZ (ou o provedor) respondeu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SituacaoRetorno {
    /// Autorizado o uso (100) ou autorizado fora de prazo (150).
    Autorizado,
    /// Rejeitado — o número não foi usado; corrige e reenvia.
    Rejeitado,
    /// Denegado — irregularidade cadastral; o número foi consumido.
    Denegado,
    /// Ainda processando, ou o resultado não chegou: consultar pela chave antes de reenviar.
    Processando,
    /// Cancelado (na consulta de uma nota cancelada).
    Cancelado,
    /// Erro do provedor (falha ao montar/assinar/enviar); se veio chave, consultar antes.
    Erro,
}

/// O retorno de uma emissão ou consulta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetornoSefaz {
    /// A situação.
    pub situacao: SituacaoRetorno,
    /// O código (`cStat`), ou o do provedor ("ERR", "TIMEOUT", "400").
    pub codigo: String,
    /// O motivo (`xMotivo`).
    pub motivo: String,
    /// A chave de acesso — vem mesmo em erro, quando o provedor chegou a gerá-la.
    pub chave: Option<String>,
    /// O protocolo de autorização.
    pub protocolo: Option<String>,
    /// Quando a SEFAZ recebeu.
    pub recebido_em: Option<String>,
    /// O XML da nota com o protocolo (`nfeProc`), quando autorizada ou denegada. No
    /// cancelamento e na inutilização, o XML do evento (`procEventoNFe`, `procInutNFe`) — a
    /// guarda dele é obrigatória por 5 anos. Na consulta, o `nfeProc` quando ela recebeu o XML
    /// assinado.
    pub xml: Option<String>,
    /// A nota assinada que foi à SEFAZ, quando o desfecho ficou incerto (processando, falha de
    /// comunicação): guardada, vai de volta na consulta, que então devolve o `nfeProc` — sem
    /// ela, a nota confirmada pela consulta fica sem o XML.
    pub xml_assinado: Option<String>,
    /// Na consulta de nota cancelada, o XML do cancelamento (`procEventoNFe`).
    pub xml_cancelamento: Option<String>,
    /// Os erros de validação do provedor.
    pub erros: Vec<String>,
    /// O pedido **com certeza** não chegou à SEFAZ (sem conexão, serviço fora, 503): o
    /// documento não existe lá e o número continua livre — vem sem chave, não há o que
    /// consultar.
    #[serde(default)]
    pub nao_enviado: bool,
}

impl RetornoSefaz {
    /// A SEFAZ está fora e a nota não chegou a ela: paralisada (108, 109) ou inalcançável (o
    /// provedor diz que não enviou). O número continua livre — é quando a NFC-e pode ir em
    /// contingência com ele.
    #[must_use]
    pub fn sefaz_fora(&self) -> bool {
        self.nao_enviado || matches!(self.codigo.as_str(), "108" | "109")
    }
}

/// A entrada em contingência off-line da NFC-e (`tpEmis = 9`): quando e por quê — vão na nota
/// (`dhCont`, `xJust`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntradaEmContingencia {
    /// Quando a contingência começou (`dhCont`).
    pub inicio: Instante,
    /// O motivo, de 15 a 256 caracteres (`xJust`).
    pub justificativa: String,
    /// O fuso da empresa (o `dhCont` vai com o deslocamento).
    pub fuso: Fuso,
    /// O responsável técnico (`infRespTec`) para a nota montada no próprio Cardeal — o da
    /// última nota autorizada da empresa, ou o das variáveis. Sem ele, só o `sefaz-api` assina.
    pub responsavel_tecnico: Option<crate::nfce_offline::ResponsavelTecnico>,
}

/// A NFC-e assinada em contingência: a chave (com `tpEmis = 9`) e o XML com o QR Code — o que
/// vai impresso no DANFCE e é transmitido depois, sem mudar nada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotaEmContingencia {
    /// A chave de acesso.
    pub chave: String,
    /// A nota assinada, com o `infNFeSupl` (QR Code).
    pub xml: String,
}

/// O tipo de emissão na chave de acesso (a 35ª posição): `9` é a contingência off-line da
/// NFC-e.
#[must_use]
pub fn chave_de_contingencia(chave: &str) -> bool {
    chave.len() == 44 && chave.as_bytes()[34] == b'9'
}

/// Uma NFC-e de exemplo para os testes do crate: dois itens (um com desconto), Simples
/// Nacional, paga em Pix e cartão de débito, CPF na nota.
#[cfg(test)]
pub(crate) fn exemplo() -> Nfce {
    let impostos = || ImpostosItem {
        icms: IcmsItem {
            origem: 0,
            cst: None,
            csosn: Some("102".into()),
            base: None,
            aliquota: None,
            valor: None,
            reducao_base: None,
        },
        pis: ContribuicaoItem {
            cst: "49".into(),
            base: Some(Dinheiro::ZERO),
            aliquota: Some(Percentual::ZERO),
            valor: Some(Dinheiro::ZERO),
        },
        cofins: ContribuicaoItem {
            cst: "49".into(),
            base: Some(Dinheiro::ZERO),
            aliquota: Some(Percentual::ZERO),
            valor: Some(Dinheiro::ZERO),
        },
        ibs_cbs: None,
    };
    Nfce {
        emitente: Emitente {
            cnpj: Cnpj::novo("11222333000181").unwrap(),
            razao_social: "EMPRESA TESTE LTDA".into(),
            nome_fantasia: "Teste".into(),
            inscricao_estadual: "0960000000".into(),
            inscricao_municipal: None,
            crt: Crt::SimplesNacional,
            endereco: EnderecoEmitente {
                logradouro: "Rua A".into(),
                numero: "1".into(),
                complemento: String::new(),
                bairro: "Centro".into(),
                codigo_municipio: "4314902".into(),
                municipio: "Porto Alegre".into(),
                uf: Uf::Rs,
                cep: "90010000".into(),
                telefone: None,
            },
        },
        itens: vec![
            ItemDocumento {
                codigo: "P1".into(),
                gtin: Some("7891000315507".into()),
                descricao: "Cabo USB-C".into(),
                ncm: "85444200".into(),
                cest: None,
                cfop: "5102".into(),
                unidade: "UN".into(),
                quantidade: Quantidade::unidades(2),
                valor_unitario: Preco::centavos(2_990),
                valor_bruto: Dinheiro::centavos(5_980),
                desconto: Dinheiro::centavos(580),
                impostos: impostos(),
            },
            ItemDocumento {
                codigo: "P2".into(),
                gtin: None,
                descricao: "Película".into(),
                ncm: "39199090".into(),
                cest: Some("1001200".into()),
                cfop: "5102".into(),
                unidade: "UN".into(),
                quantidade: Quantidade::unidades(1),
                valor_unitario: Preco::centavos(1_500),
                valor_bruto: Dinheiro::centavos(1_500),
                desconto: Dinheiro::ZERO,
                impostos: impostos(),
            },
        ],
        pagamentos: vec![
            PagamentoDocumento {
                meio: MeioPagamento::Pix,
                valor: Dinheiro::centavos(4_000),
            },
            PagamentoDocumento {
                meio: MeioPagamento::CartaoDebito,
                valor: Dinheiro::centavos(2_900),
            },
        ],
        troco: Dinheiro::ZERO,
        consumidor: Some(Consumidor {
            documento: DocumentoConsumidor::Cpf(Cpf::novo("52998224725").unwrap()),
            nome: None,
        }),
        serie: 1,
        numero: 42,
        informacoes: None,
    }
}

#[cfg(test)]
mod testes {
    #[test]
    fn a_nota_guardada_volta_igual_em_postcard() {
        // A nota vai para a base em postcard (que não aceita enum com etiqueta adjacente,
        // como o `Documento` do kernel) — por isso o consumidor tem documento próprio.
        let nota = super::exemplo();
        let bytes = postcard::to_stdvec(&nota).unwrap();
        assert_eq!(postcard::from_bytes::<super::Nfce>(&bytes).unwrap(), nota);
    }
}
