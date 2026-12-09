//! [`ApiFiscalHttp`] — o adaptador real de [`PortaFiscal`]: cliente do `sefaz-api`, o motor
//! fiscal próprio da operação (ADR-0006, `docs/modulos/fiscal.md`).
//!
//! O contrato do `sefaz-api` (branch `main`, a publicada): `Authorization: Bearer <chave>`, e o
//! certificado A1 (`pfxBase64` + `password`) **no corpo de toda chamada** — o serviço não
//! guarda nada. Por isso o adaptador é montado por empresa, já com o certificado aberto do
//! cofre, e descartado depois do uso.
//!
//! As chamadas são síncronas (a porta é síncrona — ver `porta`), feitas numa thread própria:
//! o cliente HTTP bloqueante não pode rodar dentro do runtime assíncrono do servidor.

use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use cardeal_kernel::{Cnpj, Erro, Resultado, Uf};
use cardeal_storage::Segredo;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::chave::ChaveAcesso;
use crate::dfe::{DocumentoDfe, Manifestacao, PaginaDfe, TipoDfe};
use crate::emissao::{
    Csc, EntradaEmContingencia, ItemDocumento, Nfce, Nfe, NotaEmContingencia, PedidoInutilizacao,
    RetornoSefaz, SituacaoRetorno,
};
use crate::erros::ErroFiscal;
use crate::porta::{AmbienteFiscal, ModeloFiscal, Nsu, PortaFiscal, StatusSefaz};

/// Onde está o `sefaz-api` e com que chave falar com ele.
#[derive(Debug, Clone)]
pub struct ConfigApiFiscal {
    /// A URL base (sem barra no fim).
    pub url: String,
    /// A chave de API (`Bearer`).
    pub token: Segredo<String>,
    /// Quanto esperar por uma resposta. A emissão de NF-e faz polling na SEFAZ do lado do
    /// `sefaz-api` (até ~30 s), então o padrão é folgado.
    pub tempo_limite: Duration,
}

impl ConfigApiFiscal {
    /// O `sefaz-api` publicado da operação.
    pub const URL_PADRAO: &'static str = "https://emissao.tensorroot.com";
    /// A variável de ambiente com a chave de API.
    pub const VAR_TOKEN: &'static str = "CARDEAL_FISCAL_TOKEN";
    /// A variável de ambiente que troca a URL (homologação local, outro servidor).
    pub const VAR_URL: &'static str = "CARDEAL_FISCAL_URL";

    /// Uma configuração com a URL e a chave dadas.
    #[must_use]
    pub fn nova(url: impl Into<String>, token: impl Into<String>) -> Self {
        Self {
            url: url.into().trim_end_matches('/').to_string(),
            token: Segredo::novo(token.into()),
            tempo_limite: Duration::from_secs(60),
        }
    }

    /// A URL do `sefaz-api`: [`Self::VAR_URL`] ou a publicada.
    #[must_use]
    pub fn url_do_ambiente() -> String {
        std::env::var(Self::VAR_URL)
            .ok()
            .filter(|u| !u.trim().is_empty())
            .unwrap_or_else(|| Self::URL_PADRAO.to_string())
    }

    /// A configuração do ambiente do processo: [`Self::VAR_TOKEN`] obrigatória,
    /// [`Self::VAR_URL`] opcional. `None` sem chave — o fiscal fica no simulado.
    #[must_use]
    pub fn do_ambiente() -> Option<Self> {
        let token = std::env::var(Self::VAR_TOKEN).ok()?;
        if token.trim().is_empty() {
            return None;
        }
        let url = std::env::var(Self::VAR_URL).unwrap_or_else(|_| Self::URL_PADRAO.to_string());
        Some(Self::nova(url, token.trim()))
    }
}

/// O certificado A1 aberto do cofre — só vive o tempo de uma conversa com a API.
#[derive(Clone)]
pub struct CertificadoA1 {
    /// Os bytes do `.pfx`.
    pub pfx: Segredo<Vec<u8>>,
    /// A senha.
    pub senha: Segredo<String>,
}

impl std::fmt::Debug for CertificadoA1 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CertificadoA1([oculto])")
    }
}

/// O cliente do `sefaz-api` para uma empresa.
#[derive(Debug, Clone)]
pub struct ApiFiscalHttp {
    config: Arc<ConfigApiFiscal>,
    certificado: CertificadoA1,
    ambiente: AmbienteFiscal,
}

impl ApiFiscalHttp {
    /// Monta o cliente para o certificado e o ambiente da empresa.
    #[must_use]
    pub const fn novo(
        config: Arc<ConfigApiFiscal>,
        certificado: CertificadoA1,
        ambiente: AmbienteFiscal,
    ) -> Self {
        Self {
            config,
            certificado,
            ambiente,
        }
    }

    fn corpo_base(&self) -> serde_json::Map<String, Value> {
        let pfx = base64::engine::general_purpose::STANDARD.encode(self.certificado.pfx.expor());
        let mut corpo = serde_json::Map::new();
        corpo.insert(
            "certificado".into(),
            json!({ "pfxBase64": pfx, "password": self.certificado.senha.expor() }),
        );
        corpo.insert(
            "ambiente".into(),
            Value::from(match self.ambiente {
                AmbienteFiscal::Homologacao => "homologacao",
                AmbienteFiscal::Producao => "producao",
            }),
        );
        corpo
    }

    /// Um pedido de NFS-e: a recusa do `sefaz-api` (a validação dele, 400) é a recusa do
    /// pedido — vira `Rejeitada` com o porquê; fora do ar e sem credencial são erro.
    fn pedir_nfse(
        &self,
        caminho: &str,
        corpo: serde_json::Map<String, Value>,
    ) -> Resultado<crate::RetornoNfse> {
        match self.postar::<crate::nfse::RespostaNfse>(caminho, &Value::Object(corpo)) {
            Ok(r) => Ok(r.em_retorno()),
            Err(ErroFiscal::ApiFiscalRecusou(m)) => Ok(crate::RetornoNfse {
                situacao: crate::SituacaoNfse::Rejeitada,
                numero: None,
                chave: None,
                codigo_verificacao: None,
                xml: None,
                mensagens: vec![m],
            }),
            Err(e) => Err(Erro::de_dominio(&e)),
        }
    }

    /// Faz um `POST` e lê a resposta (o `SefazResponse` do `sefaz-api`, ou o da distribuição).
    fn postar<T: DeserializeOwned>(&self, caminho: &str, corpo: &Value) -> Result<T, ErroFiscal> {
        let url = format!("{}{caminho}", self.config.url);
        let config = &self.config;
        let enviar = || -> Result<(u16, String), ErroFiscal> {
            let cliente = reqwest::blocking::Client::builder()
                .timeout(config.tempo_limite)
                .build()
                .map_err(|_| ErroFiscal::ApiFiscalInalcancavel)?;
            let resposta = cliente
                .post(&url)
                .bearer_auth(config.token.expor())
                .json(corpo)
                .send()
                .map_err(|e| {
                    tracing::warn!(erro = %e, conectou = !e.is_connect(), "sefaz-api não respondeu");
                    // Sem a conexão (DNS, recusa, TLS, tempo para conectar), o pedido não saiu;
                    // depois de conectar (tempo de resposta, queda), pode ter saído.
                    if e.is_connect() {
                        ErroFiscal::ApiFiscalInalcancavel
                    } else {
                        ErroFiscal::ServicoIndisponivel
                    }
                })?;
            let status = resposta.status().as_u16();
            let texto = resposta
                .text()
                .map_err(|_| ErroFiscal::ServicoIndisponivel)?;
            Ok((status, texto))
        };
        let (status, texto) = std::thread::scope(|s| {
            s.spawn(enviar)
                .join()
                .unwrap_or(Err(ErroFiscal::ServicoIndisponivel))
        })?;
        if status >= 400 {
            tracing::warn!(status, corpo = %texto.chars().take(300).collect::<String>(), "sefaz-api recusou");
            #[cfg(test)]
            eprintln!(
                "sefaz-api HTTP {status}: {}",
                texto.chars().take(300).collect::<String>()
            );
        }
        interpretar_resposta(status, &texto)
    }
}

/// O corpo de resposta do `sefaz-api` (`SefazResponse`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct RespostaSefazApi {
    pub success: bool,
    pub status: String,
    pub codigo_status: String,
    pub motivo_status: String,
    pub chave_acesso: Option<String>,
    pub protocolo: Option<String>,
    pub data_recebimento: Option<String>,
    pub xml: Option<String>,
    pub xml_assinado: Option<String>,
    pub xml_cancelamento: Option<String>,
    pub erros: Option<Vec<String>>,
    pub nao_enviado: bool,
}

impl RespostaSefazApi {
    /// A nota assinada em contingência (`status: "contingencia"`, com a chave e o XML) — ou
    /// o motivo de não ter vindo.
    fn em_contingencia(self) -> Result<NotaEmContingencia, ErroFiscal> {
        match (self.status.as_str(), self.chave_acesso, self.xml) {
            ("contingencia", Some(chave), Some(xml)) if chave.len() == 44 && !xml.is_empty() => {
                Ok(NotaEmContingencia { chave, xml })
            }
            _ => Err(ErroFiscal::ApiFiscalRecusou(format!(
                "a API fiscal não assinou a nota em contingência: {}",
                if self.motivo_status.is_empty() {
                    "resposta sem a chave ou o XML"
                } else {
                    &self.motivo_status
                }
            ))),
        }
    }

    /// Em [`RetornoSefaz`]. A validação do provedor ("erro" com código 400) é uma rejeição: o
    /// número não foi usado e a nota precisa de correção. O `sefaz-api` também chama de "erro"
    /// as rejeições com código abaixo de 200 (algumas UFs usam, ex.: SP 178) — pelo motivo
    /// ("Rejeição: ...", "Uso Denegado: ...") elas voltam ao que são.
    fn em_retorno(self) -> RetornoSefaz {
        let motivo = self.motivo_status.trim_start().to_lowercase();
        let situacao = match self.status.as_str() {
            "erro" if motivo.starts_with("rejei") => SituacaoRetorno::Rejeitado,
            "erro" if motivo.starts_with("uso denegado") => SituacaoRetorno::Denegado,
            "autorizado" => SituacaoRetorno::Autorizado,
            "rejeitado" => SituacaoRetorno::Rejeitado,
            "denegado" => SituacaoRetorno::Denegado,
            "processando" => SituacaoRetorno::Processando,
            "cancelado" => SituacaoRetorno::Cancelado,
            "erro" if self.codigo_status == "400" => SituacaoRetorno::Rejeitado,
            _ => SituacaoRetorno::Erro,
        };
        RetornoSefaz {
            situacao,
            codigo: self.codigo_status,
            motivo: self.motivo_status,
            chave: self.chave_acesso.filter(|c| !c.is_empty()),
            protocolo: self.protocolo.filter(|p| !p.is_empty()),
            recebido_em: self.data_recebimento.filter(|d| !d.is_empty()),
            xml: self.xml.filter(|x| !x.is_empty()),
            xml_assinado: self.xml_assinado.filter(|x| !x.is_empty()),
            xml_cancelamento: self.xml_cancelamento.filter(|x| !x.is_empty()),
            erros: self.erros.unwrap_or_default(),
            nao_enviado: self.nao_enviado,
        }
    }
}

/// Data e hora como a SEFAZ quer: `AAAA-MM-DDThh:mm:ss-03:00`, no fuso da empresa.
fn data_hora_sefaz(instante: cardeal_kernel::Instante, fuso: cardeal_kernel::Fuso) -> String {
    let minutos = fuso.em_minutos();
    let sinal = if minutos < 0 { '-' } else { '+' };
    let minutos = minutos.unsigned_abs();
    format!(
        "{}T{}{sinal}{:02}:{:02}",
        instante.data(fuso).formatar_iso(),
        instante.hora(fuso).formatar_com_segundos(),
        minutos / 60,
        minutos % 60
    )
}

/// Dinheiro, quantidade, preço e percentual como número JSON (o `sefaz-api` formata as
/// casas): centavos/100, 1e-4, 1e-6, pontos percentuais.
#[allow(clippy::cast_precision_loss)]
fn reais(d: cardeal_kernel::Dinheiro) -> f64 {
    d.em_centavos() as f64 / 100.0
}

#[allow(clippy::cast_precision_loss)]
fn numero_quantidade(q: cardeal_kernel::Quantidade) -> f64 {
    q.unidades_internas() as f64 / 10_000.0
}

#[allow(clippy::cast_precision_loss)]
fn numero_preco(p: cardeal_kernel::Preco) -> f64 {
    p.unidades_internas() as f64 / 1_000_000.0
}

#[allow(clippy::cast_precision_loss)]
fn numero_percentual(p: cardeal_kernel::Percentual) -> f64 {
    p.unidades_internas() as f64 / 1_000_000.0
}

fn item_json(numero: usize, item: &ItemDocumento) -> Value {
    let gtin = item.gtin.clone().unwrap_or_else(|| "SEM GTIN".into());
    let mut produto = json!({
        "codigo": item.codigo,
        "cEAN": gtin,
        "descricao": item.descricao,
        "ncm": item.ncm,
        "cfop": item.cfop,
        "unidade": item.unidade,
        "quantidade": numero_quantidade(item.quantidade),
        "valorUnitario": numero_preco(item.valor_unitario),
        "valorTotal": reais(item.valor_bruto),
        "cEANTrib": gtin,
        "unidadeTrib": item.unidade,
        "quantidadeTrib": numero_quantidade(item.quantidade),
        "valorUnitarioTrib": numero_preco(item.valor_unitario),
        "indTot": "1",
    });
    if let Some(cest) = &item.cest {
        produto["cest"] = Value::from(cest.as_str());
    }
    if !item.desconto.e_zero() {
        produto["valorDesconto"] = Value::from(reais(item.desconto));
    }
    let i = &item.impostos.icms;
    let mut icms = json!({ "orig": i.origem.to_string() });
    if let Some(cst) = &i.cst {
        icms["cst"] = Value::from(cst.as_str());
    }
    if let Some(csosn) = &i.csosn {
        icms["csosn"] = Value::from(csosn.as_str());
    }
    if let Some(base) = i.base {
        icms["modBC"] = Value::from("3");
        icms["valorBC"] = Value::from(reais(base));
    }
    if let Some(a) = i.aliquota {
        icms["aliquota"] = Value::from(numero_percentual(a));
    }
    if let Some(v) = i.valor {
        icms["valor"] = Value::from(reais(v));
    }
    if let Some(r) = i.reducao_base {
        icms["pRedBC"] = Value::from(numero_percentual(r));
    }
    let contribuicao = |c: &crate::emissao::ContribuicaoItem| {
        let mut v = json!({ "cst": c.cst });
        if let Some(b) = c.base {
            v["valorBC"] = Value::from(reais(b));
        }
        if let Some(a) = c.aliquota {
            v["aliquota"] = Value::from(numero_percentual(a));
        }
        if let Some(x) = c.valor {
            v["valor"] = Value::from(reais(x));
        }
        v
    };
    let mut imposto = json!({
        "icms": icms,
        "pis": contribuicao(&item.impostos.pis),
        "cofins": contribuicao(&item.impostos.cofins),
    });
    // IBS/CBS (NT 2025.002-RTC): sem o grupo o campo nem vai, e o `sefaz-api` omite o `IBSCBS`.
    if let Some(g) = &item.impostos.ibs_cbs {
        imposto["ibsCbs"] = json!({
            "cst": g.cst,
            "cClassTrib": g.cclass_trib,
            "valorBC": reais(g.base),
            "aliquotaIBSUF": numero_percentual(g.aliquota_ibs_uf),
            "valorIBSUF": reais(g.valor_ibs_uf),
            "aliquotaIBSMun": numero_percentual(g.aliquota_ibs_mun),
            "valorIBSMun": reais(g.valor_ibs_mun),
            "aliquotaCBS": numero_percentual(g.aliquota_cbs),
            "valorCBS": reais(g.valor_cbs),
        });
    }
    json!({
        "numero": numero,
        "produto": produto,
        "imposto": imposto,
    })
}

/// O ST, o FCP do ST e o IPI devolvidos no item da devolução.
fn devolvido_json(item: &mut Value, d: &crate::emissao::DevolucaoDoItem) {
    for (campo, v) in [
        ("valorFrete", d.frete),
        ("valorSeguro", d.seguro),
        ("valorOutro", d.outras),
    ] {
        if !v.e_zero() {
            item["produto"][campo] = Value::from(reais(v));
        }
    }
    let icms = &mut item["imposto"]["icms"];
    if !d.valor_st.e_zero() {
        icms["modBCST"] = Value::from(d.modalidade_st.clone().unwrap_or_else(|| "4".into()));
        if let Some(m) = d.mva_st {
            icms["mvaST"] = Value::from(numero_percentual(m));
        }
        icms["valorBCST"] = Value::from(reais(d.base_st));
        icms["aliquotaST"] = Value::from(numero_percentual(d.aliquota_st.unwrap_or_default()));
        icms["valorST"] = Value::from(reais(d.valor_st));
    }
    if !d.valor_fcp_st.e_zero() {
        icms["valorBCFCPST"] = Value::from(reais(d.base_fcp_st));
        icms["aliquotaFCPST"] =
            Value::from(numero_percentual(d.aliquota_fcp_st.unwrap_or_default()));
        icms["valorFCPST"] = Value::from(reais(d.valor_fcp_st));
    }
    if !d.ipi_devolvido.e_zero() {
        item["impostoDevol"] = json!({
            "percentualDevolvido": numero_percentual(d.percentual_devolvido),
            "valorIPIDevolvido": reais(d.ipi_devolvido),
        });
    }
}

/// O corpo do `POST /nfe/nfce/emitir` (sem certificado e ambiente, que o adaptador põe).
/// O endereço no formato do `sefaz-api` (emitente e destinatário).
fn endereco_json(en: &crate::emissao::EnderecoEmitente) -> Value {
    let mut endereco = json!({
        "logradouro": en.logradouro,
        "numero": en.numero,
        "bairro": en.bairro,
        "codigoMunicipio": en.codigo_municipio,
        "municipio": en.municipio,
        "uf": en.uf.sigla(),
        "cep": en.cep,
    });
    if !en.complemento.is_empty() {
        endereco["complemento"] = Value::from(en.complemento.as_str());
    }
    if let Some(t) = &en.telefone {
        endereco["telefone"] = Value::from(t.as_str());
    }
    endereco
}

/// O emitente no formato do `sefaz-api`.
fn emitente_json(e: &crate::emissao::Emitente) -> Value {
    let mut emitente = json!({
        "cnpj": e.cnpj.sem_mascara(),
        "nome": e.razao_social,
        "nomeFantasia": e.nome_fantasia,
        "inscricaoEstadual": e.inscricao_estadual,
        "crt": e.crt.codigo(),
        "endereco": endereco_json(&e.endereco),
    });
    if let Some(im) = &e.inscricao_municipal {
        emitente["inscricaoMunicipal"] = Value::from(im.as_str());
    }
    emitente
}

/// O destinatário no formato do `sefaz-api`.
fn destinatario_json(d: &crate::emissao::Destinatario) -> Value {
    let mut destinatario = match &d.documento {
        crate::emissao::DocumentoConsumidor::Cpf(cpf) => json!({ "cpf": cpf.sem_mascara() }),
        crate::emissao::DocumentoConsumidor::Cnpj(cnpj) => json!({ "cnpj": cnpj.sem_mascara() }),
    };
    destinatario["nome"] = Value::from(d.nome.as_str());
    destinatario["indicadorIE"] = Value::from(d.indicador_ie.codigo());
    if let Some(ie) = &d.inscricao_estadual {
        destinatario["inscricaoEstadual"] = Value::from(ie.as_str());
    }
    if let Some(email) = &d.email {
        destinatario["email"] = Value::from(email.as_str());
    }
    destinatario["endereco"] = endereco_json(&d.endereco);
    destinatario
}

/// A cobrança (fatura e duplicatas) no formato do `sefaz-api`.
fn cobranca_json(nota: &Nfe) -> Value {
    let total: cardeal_kernel::Dinheiro = nota.duplicatas.iter().map(|d| d.valor).sum();
    json!({
        "fatura": {
            "numero": nota.numero.to_string(),
            "valorOriginal": reais(total),
            "valorLiquido": reais(total),
        },
        "duplicatas": nota.duplicatas.iter().map(|d| json!({
            "numero": d.numero,
            "vencimento": d.vencimento.formatar_iso(),
            "valor": reais(d.valor),
        })).collect::<Vec<_>>(),
    })
}

/// O corpo da NF-e (`NFeRequest` do `sefaz-api`), sem o certificado.
pub(crate) fn nfe_json(nota: &Nfe) -> serde_json::Map<String, Value> {
    let devolucao = nota.finalidade == crate::nfe::FinalidadeNfe::Devolucao;
    // Sem o meio de verdade (o pedido não diz como vai ser pago), "outros" com a descrição. A
    // devolução não tem pagamento: tPag 90 com zero (rejeição 871 com qualquer outro).
    let mut formas: Vec<Value> = nota
        .pagamentos
        .iter()
        .map(|p| {
            let mut f = json!({ "tipo": p.meio.codigo(), "valor": reais(p.valor) });
            if p.meio.exige_grupo_cartao() {
                f["cartao"] = json!({ "tipoIntegracao": "2" });
            }
            if p.meio == crate::emissao::MeioPagamento::Outros {
                f["descricao"] = Value::from(if nota.a_prazo { "A prazo" } else { "A vista" });
            }
            f
        })
        .collect();
    if devolucao || formas.is_empty() {
        formas = vec![json!({ "tipo": "90", "valor": 0 })];
    }
    let mut corpo = serde_json::Map::new();
    corpo.insert("emitente".into(), emitente_json(&nota.emitente));
    corpo.insert("destinatario".into(), destinatario_json(&nota.destinatario));
    corpo.insert(
        "itens".into(),
        Value::Array(
            nota.itens
                .iter()
                .enumerate()
                .map(|(i, it)| {
                    let mut v = item_json(i + 1, it);
                    if let Some(d) = nota.devolvidos.get(i) {
                        devolvido_json(&mut v, d);
                    }
                    v
                })
                .collect(),
        ),
    );
    corpo.insert(
        "naturezaOperacao".into(),
        Value::from(nota.natureza.as_str()),
    );
    corpo.insert(
        "tipoOperacao".into(),
        Value::from(if nota.saida { "1" } else { "0" }),
    );
    corpo.insert("finalidade".into(), Value::from(nota.finalidade.codigo()));
    if !nota.referencias.is_empty() {
        corpo.insert(
            "referencias".into(),
            Value::Array(
                nota.referencias
                    .iter()
                    .map(|r| json!({ "refNFe": r }))
                    .collect(),
            ),
        );
    }
    corpo.insert(
        "consumidorFinal".into(),
        Value::from(if nota.consumidor_final { "1" } else { "0" }),
    );
    corpo.insert(
        "presencaComprador".into(),
        // A devolução não é presencial nem não presencial: "não se aplica" (0).
        Value::from(if devolucao {
            "0"
        } else if nota.presencial {
            "1"
        } else {
            "9"
        }),
    );
    corpo.insert("transporte".into(), transporte_json(&nota.transporte));
    corpo.insert(
        "pagamento".into(),
        json!({
            "indicadorPagamento": if nota.a_prazo { "1" } else { "0" },
            "formas": formas,
        }),
    );
    if !nota.duplicatas.is_empty() {
        corpo.insert("cobranca".into(), cobranca_json(nota));
    }
    if let Some(info) = &nota.informacoes {
        corpo.insert(
            "informacoesAdicionais".into(),
            json!({ "contribuinte": info }),
        );
    }
    corpo.insert("serie".into(), Value::from(nota.serie.to_string()));
    corpo.insert("numero".into(), Value::from(nota.numero));
    corpo.insert(
        "ufEmitente".into(),
        Value::from(nota.emitente.endereco.uf.sigla()),
    );
    corpo
}

/// O grupo `transporte` do pedido ao sefaz-api. A IE da transportadora só vai com dígitos: o
/// sefaz-api tira o que não é dígito, e "ISENTO" viraria `<IE></IE>`, que o XSD recusa.
fn transporte_json(t: &crate::transporte::Transporte) -> Value {
    let mut j = json!({ "modFrete": t.modalidade.codigo() });
    if t.modalidade == crate::transporte::ModalidadeFrete::SemFrete {
        return j;
    }
    if let Some(tr) = &t.transportadora {
        let mut o = serde_json::Map::new();
        match &tr.documento {
            crate::transporte::DocumentoTransportadora::Cnpj(c) => {
                o.insert("cnpj".into(), Value::from(c.sem_mascara()));
            }
            crate::transporte::DocumentoTransportadora::Cpf(c) => {
                o.insert("cpf".into(), Value::from(c.sem_mascara()));
            }
        }
        o.insert("nome".into(), Value::from(cortar(&tr.nome, 60)));
        if let Some(ie) = tr
            .inscricao_estadual
            .as_deref()
            .map(|ie| ie.chars().filter(char::is_ascii_digit).collect::<String>())
            .filter(|ie| ie.len() >= 2)
        {
            o.insert("inscricaoEstadual".into(), Value::from(ie));
        }
        if let Some(e) = tr.endereco.as_deref().filter(|e| !e.trim().is_empty()) {
            o.insert("endereco".into(), Value::from(cortar(e, 60)));
        }
        o.insert("municipio".into(), Value::from(cortar(&tr.municipio, 60)));
        o.insert("uf".into(), Value::from(tr.uf.sigla()));
        j["transportadora"] = Value::Object(o);
    }
    let volumes: Vec<Value> = t
        .volumes
        .iter()
        .filter(|v| v.quantidade > 0)
        .map(|v| {
            let mut o = json!({ "quantidade": v.quantidade, "especie": cortar(&v.especie, 60) });
            if let Some(m) = v.marca.as_deref().filter(|m| !m.trim().is_empty()) {
                o["marca"] = Value::from(cortar(m, 60));
            }
            if let Some(n) = v.numeracao.as_deref().filter(|n| !n.trim().is_empty()) {
                o["numeracao"] = Value::from(cortar(n, 60));
            }
            if let Some(p) = v.peso_liquido.filter(|p| p.e_positiva()) {
                o["pesoLiquido"] = Value::from(numero_quantidade(p));
            }
            if let Some(p) = v.peso_bruto.filter(|p| p.e_positiva()) {
                o["pesoBruto"] = Value::from(numero_quantidade(p));
            }
            o
        })
        .collect();
    if !volumes.is_empty() {
        j["volumes"] = Value::Array(volumes);
    }
    j
}

/// Até `n` caracteres, sem espaços nas pontas (os campos do leiaute têm tamanho máximo).
fn cortar(texto: &str, n: usize) -> String {
    texto.trim().chars().take(n).collect()
}

pub(crate) fn nfce_json(nota: &Nfce, csc: &Csc) -> serde_json::Map<String, Value> {
    let e = &nota.emitente;
    let en = &e.endereco;
    let formas: Vec<Value> = nota
        .pagamentos
        .iter()
        .map(|p| {
            let mut f = json!({ "tipo": p.meio.codigo(), "valor": reais(p.valor) });
            if p.meio.exige_grupo_cartao() {
                f["cartao"] = json!({ "tipoIntegracao": "2" });
            }
            if p.meio == crate::emissao::MeioPagamento::Outros {
                f["descricao"] = Value::from("Outros");
            }
            f
        })
        .collect();
    let mut pagamento = json!({ "indicadorPagamento": "0", "formas": formas });
    if !nota.troco.e_zero() {
        pagamento["troco"] = Value::from(reais(nota.troco));
    }
    let mut corpo = serde_json::Map::new();
    corpo.insert("emitente".into(), emitente_json(e));
    corpo.insert(
        "itens".into(),
        Value::Array(
            nota.itens
                .iter()
                .enumerate()
                .map(|(i, it)| item_json(i + 1, it))
                .collect(),
        ),
    );
    corpo.insert("pagamento".into(), pagamento);
    corpo.insert("transporte".into(), json!({ "modFrete": "9" }));
    corpo.insert(
        "csc".into(),
        json!({ "id": csc.id, "token": csc.token.expor() }),
    );
    corpo.insert("serie".into(), Value::from(nota.serie.to_string()));
    corpo.insert("numero".into(), Value::from(nota.numero));
    corpo.insert("ufEmitente".into(), Value::from(en.uf.sigla()));
    if let Some(c) = &nota.consumidor {
        let mut consumidor = match &c.documento {
            crate::emissao::DocumentoConsumidor::Cpf(cpf) => json!({ "cpf": cpf.sem_mascara() }),
            crate::emissao::DocumentoConsumidor::Cnpj(cnpj) => {
                json!({ "cnpj": cnpj.sem_mascara() })
            }
        };
        if let Some(n) = &c.nome {
            consumidor["nome"] = Value::from(n.as_str());
        }
        corpo.insert("consumidor".into(), consumidor);
    }
    if let Some(info) = &nota.informacoes {
        corpo.insert(
            "informacoesAdicionais".into(),
            json!({ "contribuinte": info }),
        );
    }
    corpo
}

#[derive(Deserialize)]
struct RespostaDeErro {
    error: String,
}

/// A resposta da distribuição `DFe` do `sefaz-api` (`DfeResponse`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RespostaDfe {
    status: String,
    #[serde(rename = "codigoStatus")]
    codigo_status: String,
    #[serde(rename = "motivoStatus")]
    motivo_status: String,
    #[serde(rename = "ultNSU")]
    ult_nsu: String,
    #[serde(rename = "maxNSU")]
    max_nsu: String,
    documentos: Vec<DocumentoDaApi>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct DocumentoDaApi {
    nsu: String,
    tipo: String,
    chave_acesso: String,
    xml: String,
}

impl RespostaDfe {
    /// Em [`PaginaDfe`]. A resposta que não serve (sem NSU, falha da API) é
    /// `ServicoIndisponivel` — nunca uma página que faça o NSU andar (ou voltar).
    fn em_pagina(self, exige_nsu: bool) -> Result<PaginaDfe, ErroFiscal> {
        let nsu = |s: &str| s.parse::<u64>().ok().map(Nsu);
        match self.status.as_str() {
            "ok" => {
                let ultimo = nsu(&self.ult_nsu);
                if exige_nsu && ultimo.is_none() {
                    return Err(ErroFiscal::ServicoIndisponivel);
                }
                let ultimo = ultimo.unwrap_or_default();
                Ok(PaginaDfe {
                    consumo_indevido: false,
                    ultimo_nsu: ultimo,
                    maior_nsu: nsu(&self.max_nsu).unwrap_or(ultimo),
                    documentos: self
                        .documentos
                        .into_iter()
                        .map(|d| DocumentoDfe {
                            nsu: nsu(&d.nsu).unwrap_or_default(),
                            tipo: match d.tipo.as_str() {
                                "resNFe" => TipoDfe::ResumoDaNota,
                                "procNFe" => TipoDfe::Nota,
                                "resEvento" => TipoDfe::ResumoDeEvento,
                                "procEventoNFe" => TipoDfe::Evento,
                                _ => TipoDfe::Outro,
                            },
                            chave: ChaveAcesso::nova(&d.chave_acesso).ok(),
                            xml: d.xml,
                        })
                        .collect(),
                })
            }
            // O 656 traz o ultNSU que a SEFAZ já entregou ("deve ser utilizado o ultNSU").
            "consumo_indevido" => {
                let ultimo = nsu(&self.ult_nsu).unwrap_or_default();
                Ok(PaginaDfe {
                    consumo_indevido: true,
                    ultimo_nsu: ultimo,
                    maior_nsu: nsu(&self.max_nsu).unwrap_or(ultimo),
                    documentos: Vec::new(),
                })
            }
            "rejeitado" => Err(ErroFiscal::ApiFiscalRecusou(format!(
                "a SEFAZ recusou a consulta das notas recebidas ({}): {}",
                self.codigo_status, self.motivo_status
            ))),
            _ => Err(ErroFiscal::ServicoIndisponivel),
        }
    }
}

/// Traduz o status HTTP e o corpo numa resposta ou num [`ErroFiscal`].
fn interpretar_resposta<T: DeserializeOwned>(status: u16, texto: &str) -> Result<T, ErroFiscal> {
    let mensagem = || {
        serde_json::from_str::<RespostaDeErro>(texto)
            .map_or_else(|_| texto.chars().take(200).collect(), |e| e.error)
    };
    match status {
        // 422: a SEFAZ (ou a validação do sefaz-api) recusou — vem no mesmo formato.
        200 | 422 => serde_json::from_str(texto).map_err(|_| {
            ErroFiscal::ApiFiscalRecusou("resposta da API fiscal em formato inesperado".into())
        }),
        401 => Err(ErroFiscal::CredencialDaApiFiscal),
        403 => {
            let m = mensagem();
            if m.contains("API key") {
                Err(ErroFiscal::CredencialDaApiFiscal)
            } else {
                Err(ErroFiscal::ApiFiscalRecusou(m))
            }
        }
        // 530: o Cloudflare sem o túnel até o sefaz-api (erro 1033) — o pedido não chegou a ele.
        530 => Err(ErroFiscal::ApiFiscalInalcancavel),
        429 | 500..=599 => Err(ErroFiscal::ServicoIndisponivel),
        _ => Err(ErroFiscal::ApiFiscalRecusou(mensagem())),
    }
}

impl PortaFiscal for ApiFiscalHttp {
    fn distribuicao_dfe(&self, cnpj: &Cnpj, uf: Uf, desde: Nsu) -> Resultado<PaginaDfe> {
        let mut corpo = self.corpo_base();
        corpo.insert("cnpj".into(), Value::from(cnpj.sem_mascara()));
        corpo.insert("ufAutor".into(), Value::from(uf.sigla()));
        corpo.insert("ultNSU".into(), Value::from(desde.0.to_string()));
        self.postar::<RespostaDfe>("/nfe/dfe/distribuicao", &Value::Object(corpo))
            .and_then(|r| r.em_pagina(true))
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn consultar_dfe_por_chave(
        &self,
        cnpj: &Cnpj,
        uf: Uf,
        chave: &ChaveAcesso,
    ) -> Resultado<PaginaDfe> {
        let mut corpo = self.corpo_base();
        corpo.insert("cnpj".into(), Value::from(cnpj.sem_mascara()));
        corpo.insert("ufAutor".into(), Value::from(uf.sigla()));
        corpo.insert("chaveAcesso".into(), Value::from(chave.como_str()));
        self.postar::<RespostaDfe>("/nfe/dfe/consulta-chave", &Value::Object(corpo))
            .and_then(|r| r.em_pagina(false))
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn manifestar(
        &self,
        cnpj: &Cnpj,
        chave: &ChaveAcesso,
        tipo: Manifestacao,
        justificativa: Option<&str>,
    ) -> Resultado<RetornoSefaz> {
        let mut corpo = self.corpo_base();
        corpo.insert("cnpj".into(), Value::from(cnpj.sem_mascara()));
        corpo.insert("chaveAcesso".into(), Value::from(chave.como_str()));
        corpo.insert("tipo".into(), Value::from(tipo.na_api()));
        if let Some(j) = justificativa {
            corpo.insert("justificativa".into(), Value::from(j));
        }
        self.postar("/nfe/manifestacao", &Value::Object(corpo))
            .map(RespostaSefazApi::em_retorno)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn emitir_nfe(&self, nota: &Nfe) -> Resultado<RetornoSefaz> {
        let mut corpo = self.corpo_base();
        corpo.extend(nfe_json(nota));
        self.postar("/nfe/emitir", &Value::Object(corpo))
            .map(RespostaSefazApi::em_retorno)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn status_da_svc(&self, uf: Uf) -> Resultado<StatusSefaz> {
        let mut corpo = self.corpo_base();
        corpo.insert("ufEmitente".into(), Value::from(uf.sigla()));
        corpo.insert("modelo".into(), Value::from("55"));
        corpo.insert("svc".into(), Value::from(true));
        let r: RespostaSefazApi = self
            .postar("/nfe/status", &Value::Object(corpo))
            .map_err(|e| Erro::de_dominio(&e))?;
        Ok(StatusSefaz {
            em_operacao: r.success && r.codigo_status == "107",
            codigo: r.codigo_status,
            motivo: r.motivo_status,
        })
    }

    fn emitir_nfe_em_svc(
        &self,
        nota: &Nfe,
        entrada: &EntradaEmContingencia,
    ) -> Resultado<RetornoSefaz> {
        let mut corpo = self.corpo_base();
        corpo.extend(nfe_json(nota));
        corpo.insert(
            "contingencia".into(),
            json!({
                "dhCont": data_hora_sefaz(entrada.inicio, entrada.fuso),
                "xJust": entrada.justificativa,
            }),
        );
        self.postar("/nfe/emitir", &Value::Object(corpo))
            .map(RespostaSefazApi::em_retorno)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn emitir_nfce(&self, nota: &Nfce, csc: &Csc) -> Resultado<RetornoSefaz> {
        let mut corpo = self.corpo_base();
        corpo.extend(nfce_json(nota, csc));
        self.postar("/nfe/nfce/emitir", &Value::Object(corpo))
            .map(RespostaSefazApi::em_retorno)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn preparar_nfce_em_contingencia(
        &self,
        nota: &Nfce,
        csc: &Csc,
        entrada: &EntradaEmContingencia,
    ) -> Resultado<NotaEmContingencia> {
        let mut corpo = self.corpo_base();
        corpo.extend(nfce_json(nota, csc));
        corpo.insert(
            "contingencia".into(),
            json!({
                "dhCont": data_hora_sefaz(entrada.inicio, entrada.fuso),
                "xJust": entrada.justificativa,
            }),
        );
        self.postar::<RespostaSefazApi>("/nfe/nfce/contingencia/prepare", &Value::Object(corpo))
            .and_then(RespostaSefazApi::em_contingencia)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn transmitir_nfce_em_contingencia(
        &self,
        xml_assinado: &str,
        uf: Uf,
    ) -> Resultado<RetornoSefaz> {
        let mut corpo = self.corpo_base();
        corpo.insert("signedXml".into(), Value::from(xml_assinado));
        corpo.insert("ufEmitente".into(), Value::from(uf.sigla()));
        self.postar("/nfe/nfce/contingencia/transmit", &Value::Object(corpo))
            .map(RespostaSefazApi::em_retorno)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn consultar_documento(
        &self,
        chave: &ChaveAcesso,
        uf: Uf,
        xml_assinado: Option<&str>,
    ) -> Resultado<RetornoSefaz> {
        let mut corpo = self.corpo_base();
        corpo.insert("chaveAcesso".into(), Value::from(chave.como_str()));
        corpo.insert("ufEmitente".into(), Value::from(uf.sigla()));
        if let Some(xml) = xml_assinado {
            corpo.insert("xmlAssinado".into(), Value::from(xml));
        }
        self.postar("/nfe/consultar", &Value::Object(corpo))
            .map(RespostaSefazApi::em_retorno)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn cancelar(
        &self,
        chave: &ChaveAcesso,
        protocolo: &str,
        justificativa: &str,
        uf: Uf,
    ) -> Resultado<RetornoSefaz> {
        let mut corpo = self.corpo_base();
        corpo.insert("chaveAcesso".into(), Value::from(chave.como_str()));
        corpo.insert("protocolo".into(), Value::from(protocolo));
        corpo.insert("justificativa".into(), Value::from(justificativa));
        corpo.insert("ufEmitente".into(), Value::from(uf.sigla()));
        self.postar("/nfe/cancelar", &Value::Object(corpo))
            .map(RespostaSefazApi::em_retorno)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn cancelar_por_substituicao(
        &self,
        chave: &ChaveAcesso,
        protocolo: &str,
        justificativa: &str,
        uf: Uf,
        substituta: &ChaveAcesso,
    ) -> Resultado<RetornoSefaz> {
        let mut corpo = self.corpo_base();
        corpo.insert("chaveAcesso".into(), Value::from(chave.como_str()));
        corpo.insert("protocolo".into(), Value::from(protocolo));
        corpo.insert("justificativa".into(), Value::from(justificativa));
        corpo.insert("ufEmitente".into(), Value::from(uf.sigla()));
        corpo.insert("chaveSubstituta".into(), Value::from(substituta.como_str()));
        self.postar("/nfe/cancelar", &Value::Object(corpo))
            .map(RespostaSefazApi::em_retorno)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn emitir_nfse(&self, nota: &crate::Nfse) -> Resultado<crate::RetornoNfse> {
        let mut corpo = self.corpo_base();
        corpo.extend(crate::nfse::nfse_json(nota));
        self.pedir_nfse("/nfse/emitir", corpo)
    }

    fn consultar_nfse_por_dps(
        &self,
        prestador: &crate::Emitente,
        serie: u32,
        numero: u64,
    ) -> Resultado<crate::RetornoNfse> {
        let mut corpo = self.corpo_base();
        corpo.insert("prestador".into(), crate::nfse::prestador_json(prestador));
        corpo.insert("serie".into(), Value::from(serie.to_string()));
        corpo.insert("numero".into(), Value::from(numero));
        corpo.insert(
            "codigoMunicipio".into(),
            Value::from(prestador.endereco.codigo_municipio.as_str()),
        );
        self.pedir_nfse("/nfse/consultar", corpo)
    }

    fn cancelar_nfse(
        &self,
        prestador: &crate::Emitente,
        c: &crate::CancelamentoNfse,
    ) -> Resultado<crate::RetornoNfse> {
        let mut corpo = self.corpo_base();
        corpo.insert("prestador".into(), crate::nfse::prestador_json(prestador));
        corpo.insert("numero".into(), Value::from(c.numero));
        corpo.insert("chaveNFSe".into(), Value::from(c.chave.as_str()));
        corpo.insert(
            "codigoMunicipio".into(),
            Value::from(prestador.endereco.codigo_municipio.as_str()),
        );
        corpo.insert("codigoCancelamento".into(), Value::from(c.motivo.codigo()));
        corpo.insert("motivo".into(), Value::from(c.justificativa.as_str()));
        self.pedir_nfse("/nfse/cancelar", corpo)
    }

    fn carta_de_correcao(
        &self,
        chave: &ChaveAcesso,
        texto: &str,
        sequencia: u32,
        uf: Uf,
    ) -> Resultado<RetornoSefaz> {
        let mut corpo = self.corpo_base();
        corpo.insert("chaveAcesso".into(), Value::from(chave.como_str()));
        corpo.insert("correcao".into(), Value::from(texto));
        corpo.insert("sequencia".into(), Value::from(sequencia));
        corpo.insert("ufEmitente".into(), Value::from(uf.sigla()));
        self.postar("/nfe/carta-correcao", &Value::Object(corpo))
            .map(RespostaSefazApi::em_retorno)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn inutilizar(&self, p: &PedidoInutilizacao) -> Resultado<RetornoSefaz> {
        let mut corpo = self.corpo_base();
        corpo.insert("cnpj".into(), Value::from(p.cnpj.sem_mascara()));
        corpo.insert("modelo".into(), Value::from(p.modelo.codigo()));
        corpo.insert("serie".into(), Value::from(p.serie.to_string()));
        corpo.insert("numeroInicial".into(), Value::from(p.inicio));
        corpo.insert("numeroFinal".into(), Value::from(p.fim));
        corpo.insert("ano".into(), Value::from(format!("{:02}", p.ano % 100)));
        corpo.insert(
            "justificativa".into(),
            Value::from(p.justificativa.as_str()),
        );
        corpo.insert("ufEmitente".into(), Value::from(p.uf.sigla()));
        self.postar("/nfe/inutilizar", &Value::Object(corpo))
            .map(RespostaSefazApi::em_retorno)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn status_servico(&self, uf: Uf, modelo: ModeloFiscal) -> Resultado<StatusSefaz> {
        let mut corpo = self.corpo_base();
        corpo.insert("ufEmitente".into(), Value::from(uf.sigla()));
        corpo.insert("modelo".into(), Value::from(modelo.codigo()));
        let r: RespostaSefazApi = self
            .postar("/nfe/status", &Value::Object(corpo))
            .map_err(|e| Erro::de_dominio(&e))?;
        Ok(StatusSefaz {
            em_operacao: r.success && r.codigo_status == "107",
            codigo: r.codigo_status,
            motivo: r.motivo_status,
        })
    }
}

#[cfg(test)]
mod testes {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    use super::*;

    /// Um servidor HTTP de uma requisição só: devolve `(status, corpo)` e entrega o que
    /// recebeu (cabeçalhos + corpo).
    fn servidor(status: u16, corpo: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let ouvinte = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", ouvinte.local_addr().unwrap());
        let tarefa = std::thread::spawn(move || {
            let (conexao, _) = ouvinte.accept().unwrap();
            let mut leitor = BufReader::new(conexao.try_clone().unwrap());
            let mut cabecalhos = String::new();
            let mut tamanho = 0usize;
            loop {
                let mut linha = String::new();
                leitor.read_line(&mut linha).unwrap();
                if let Some(v) = linha.to_ascii_lowercase().strip_prefix("content-length:") {
                    tamanho = v.trim().parse().unwrap();
                }
                if linha == "\r\n" {
                    break;
                }
                cabecalhos.push_str(&linha);
            }
            let mut recebido = vec![0u8; tamanho];
            leitor.read_exact(&mut recebido).unwrap();
            let mut escrita = conexao;
            write!(
                escrita,
                "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corpo}",
                corpo.len()
            )
            .unwrap();
            format!("{cabecalhos}\n{}", String::from_utf8(recebido).unwrap())
        });
        (url, tarefa)
    }

    fn cliente(url: &str) -> ApiFiscalHttp {
        ApiFiscalHttp::novo(
            Arc::new(ConfigApiFiscal::nova(format!("{url}/"), "chave-de-teste")),
            CertificadoA1 {
                pfx: Segredo::novo(b"PFX".to_vec()),
                senha: Segredo::novo("s3nha".into()),
            },
            AmbienteFiscal::Homologacao,
        )
    }

    #[test]
    fn status_manda_o_contrato_do_sefaz_api_e_le_a_resposta() {
        let (url, tarefa) = servidor(
            200,
            r#"{"success":true,"status":"autorizado","codigoStatus":"107","motivoStatus":"Servico em Operacao","dataRecebimento":"2026-10-14T17:00:00-03:00"}"#,
        );
        let status = cliente(&url)
            .status_servico(Uf::Sc, ModeloFiscal::Nfce)
            .unwrap();
        assert!(status.em_operacao);
        assert_eq!(status.motivo, "Servico em Operacao");

        let recebido = tarefa.join().unwrap();
        assert!(recebido.starts_with("POST /nfe/status "), "{recebido}");
        assert!(recebido
            .to_ascii_lowercase()
            .contains("authorization: bearer chave-de-teste"));
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(corpo["certificado"]["pfxBase64"], "UEZY");
        assert_eq!(corpo["certificado"]["password"], "s3nha");
        assert_eq!(corpo["ufEmitente"], "SC");
        assert_eq!(corpo["modelo"], "65");
        assert_eq!(corpo["ambiente"], "homologacao");
    }

    #[test]
    fn nfce_vira_o_json_do_sefaz_api() {
        let nota = crate::emissao::exemplo();
        assert_eq!(nota.total(), cardeal_kernel::Dinheiro::centavos(6_900));
        let csc = Csc {
            id: "000001".into(),
            token: Segredo::novo("TOKEN".into()),
        };
        let j = Value::Object(nfce_json(&nota, &csc));
        assert_eq!(j["emitente"]["cnpj"], "11222333000181");
        assert_eq!(j["emitente"]["crt"], "1");
        assert_eq!(j["emitente"]["endereco"]["uf"], "RS");
        assert!(j["emitente"]["endereco"].get("complemento").is_none());
        assert_eq!(j["ufEmitente"], "RS");
        assert_eq!(j["serie"], "1");
        assert_eq!(j["numero"], 42);
        assert_eq!(j["csc"]["token"], "TOKEN");
        assert_eq!(j["consumidor"]["cpf"], "52998224725");
        let i1 = &j["itens"][0];
        assert_eq!(i1["numero"], 1);
        assert_eq!(i1["produto"]["quantidade"], 2.0);
        assert_eq!(i1["produto"]["valorUnitario"], 29.9);
        assert_eq!(i1["produto"]["valorTotal"], 59.8);
        assert_eq!(i1["produto"]["valorDesconto"], 5.8);
        assert_eq!(i1["produto"]["cEAN"], "7891000315507");
        assert_eq!(i1["imposto"]["icms"]["orig"], "0");
        assert_eq!(i1["imposto"]["icms"]["csosn"], "102");
        assert!(i1["imposto"]["icms"].get("modBC").is_none());
        assert_eq!(i1["imposto"]["pis"]["cst"], "49");
        assert_eq!(i1["imposto"]["pis"]["valorBC"], 0.0);
        let i2 = &j["itens"][1];
        assert_eq!(i2["produto"]["cEAN"], "SEM GTIN");
        assert_eq!(i2["produto"]["cest"], "1001200");
        assert!(i2["produto"].get("valorDesconto").is_none());
        let formas = &j["pagamento"]["formas"];
        assert_eq!(formas[0]["tipo"], "17");
        assert_eq!(
            formas[0]["cartao"]["tipoIntegracao"], "2",
            "Pix leva o grupo card"
        );
        assert_eq!(formas[1]["tipo"], "04");
        assert_eq!(formas[1]["cartao"]["tipoIntegracao"], "2");
        assert!(j["pagamento"].get("troco").is_none());
        assert_eq!(j["transporte"]["modFrete"], "9");
    }

    #[test]
    fn retorno_da_api_vira_situacao() {
        let r = |status: &str, codigo: &str| {
            RespostaSefazApi {
                status: status.into(),
                codigo_status: codigo.into(),
                ..RespostaSefazApi::default()
            }
            .em_retorno()
            .situacao
        };
        assert_eq!(r("autorizado", "100"), SituacaoRetorno::Autorizado);
        assert_eq!(r("rejeitado", "539"), SituacaoRetorno::Rejeitado);
        assert_eq!(r("erro", "400"), SituacaoRetorno::Rejeitado);
        assert_eq!(r("erro", "ERR"), SituacaoRetorno::Erro);
        assert_eq!(r("processando", "TIMEOUT"), SituacaoRetorno::Processando);
        assert_eq!(r("denegado", "302"), SituacaoRetorno::Denegado);
        // SP devolve rejeição com código abaixo de 200, que o sefaz-api chama de "erro".
        let sp = RespostaSefazApi {
            status: "erro".into(),
            codigo_status: "178".into(),
            motivo_status: "Rejeição: CNPJ do emitente não cadastrado na Receita Federal".into(),
            ..RespostaSefazApi::default()
        };
        assert_eq!(sp.em_retorno().situacao, SituacaoRetorno::Rejeitado);
        let completo: RespostaSefazApi = serde_json::from_str(
            r#"{"success":true,"status":"autorizado","codigoStatus":"100","motivoStatus":"Autorizado o uso da NF-e","chaveAcesso":"43261011222333000181650010000000421100000001","protocolo":"143260000000001","xml":"<nfeProc/>"}"#,
        )
        .unwrap();
        let retorno = completo.em_retorno();
        assert_eq!(retorno.protocolo.as_deref(), Some("143260000000001"));
        assert_eq!(retorno.xml.as_deref(), Some("<nfeProc/>"));
        assert_eq!(retorno.xml_assinado, None);
        // A emissão incerta devolve a nota assinada; a consulta da cancelada, o cancelamento.
        let incerta: RespostaSefazApi = serde_json::from_str(
            r#"{"success":false,"status":"erro","codigoStatus":"ERR","motivoStatus":"socket hang up","chaveAcesso":"43261011222333000181650010000000421100000001","xmlAssinado":"<NFe/>"}"#,
        )
        .unwrap();
        let incerta = incerta.em_retorno();
        assert_eq!(incerta.situacao, SituacaoRetorno::Erro);
        assert_eq!(incerta.xml_assinado.as_deref(), Some("<NFe/>"));
        let cancelada: RespostaSefazApi = serde_json::from_str(
            r#"{"success":false,"status":"cancelado","codigoStatus":"101","motivoStatus":"Cancelamento de NF-e homologado","protocolo":"143260000000001","xml":"","xmlCancelamento":"<procEventoNFe/>"}"#,
        )
        .unwrap();
        let cancelada = cancelada.em_retorno();
        assert_eq!(cancelada.situacao, SituacaoRetorno::Cancelado);
        assert_eq!(cancelada.xml, None, "XML vazio não é XML");
        assert_eq!(
            cancelada.xml_cancelamento.as_deref(),
            Some("<procEventoNFe/>")
        );
    }

    #[test]
    fn a_distribuicao_manda_o_nsu_e_le_a_pagina() {
        let (url, tarefa) = servidor(
            200,
            r#"{"success":true,"status":"ok","codigoStatus":"138","motivoStatus":"Documento(s) localizado(s)","ultNSU":"000000000000012","maxNSU":"000000000000020","documentos":[{"nsu":"000000000000011","schema":"resNFe_v1.01.xsd","tipo":"resNFe","chaveAcesso":"43261011222333000181550010000001231000000010","xml":"<resNFe/>"},{"nsu":"000000000000012","schema":"x","tipo":"procNFe","chaveAcesso":"","xml":"<nfeProc/>"}]}"#,
        );
        let cnpj = Cnpj::novo("11222333000181").unwrap();
        let p = cliente(&url)
            .distribuicao_dfe(&cnpj, Uf::Rs, Nsu(10))
            .unwrap();
        assert!(!p.consumo_indevido);
        assert_eq!((p.ultimo_nsu, p.maior_nsu), (Nsu(12), Nsu(20)));
        assert_eq!(p.documentos.len(), 2);
        assert_eq!(p.documentos[0].tipo, TipoDfe::ResumoDaNota);
        assert_eq!(p.documentos[0].nsu, Nsu(11));
        assert!(p.documentos[0].chave.is_some());
        assert_eq!(p.documentos[1].tipo, TipoDfe::Nota);
        assert_eq!(p.documentos[1].chave, None);
        let recebido = tarefa.join().unwrap();
        assert!(
            recebido.starts_with("POST /nfe/dfe/distribuicao "),
            "{recebido}"
        );
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(corpo["cnpj"], "11222333000181");
        assert_eq!(corpo["ufAutor"], "RS");
        assert_eq!(corpo["ultNSU"], "10");
    }

    #[test]
    fn resposta_da_distribuicao_que_nao_serve_nao_anda_o_nsu() {
        let pagina = |json: &str| {
            serde_json::from_str::<RespostaDfe>(json)
                .unwrap()
                .em_pagina(true)
        };
        // Sem NSU, ou a API sem resposta da SEFAZ: indisponível (tenta depois).
        assert_eq!(
            pagina(r#"{"status":"ok","codigoStatus":"138","ultNSU":""}"#).unwrap_err(),
            ErroFiscal::ServicoIndisponivel
        );
        assert_eq!(
            pagina(r#"{"status":"erro","codigoStatus":"ERR"}"#).unwrap_err(),
            ErroFiscal::ServicoIndisponivel
        );
        // 656: a página diz "espere" — e traz o ultNSU que a SEFAZ já entregou, se veio.
        let p = pagina(r#"{"status":"consumo_indevido","codigoStatus":"656"}"#).unwrap();
        assert!(p.consumo_indevido && p.ultimo_nsu == Nsu(0));
        let p = pagina(
            r#"{"status":"consumo_indevido","codigoStatus":"656","ultNSU":"000000000000042","maxNSU":"000000000000050"}"#,
        )
        .unwrap();
        assert_eq!((p.ultimo_nsu, p.maior_nsu), (Nsu(42), Nsu(50)));
        // Recusa da SEFAZ: o motivo vai para a tela.
        let ErroFiscal::ApiFiscalRecusou(m) = pagina(
            r#"{"status":"rejeitado","codigoStatus":"593","motivoStatus":"CNPJ-Base difere"}"#,
        )
        .unwrap_err() else {
            panic!("esperava recusa")
        };
        assert!(m.contains("593") && m.contains("CNPJ-Base difere"));
        // A consulta por chave não exige NSU.
        let chave = serde_json::from_str::<RespostaDfe>(r#"{"status":"ok","codigoStatus":"138"}"#)
            .unwrap()
            .em_pagina(false)
            .unwrap();
        assert_eq!(chave.ultimo_nsu, Nsu(0));
    }

    #[test]
    fn a_manifestacao_manda_o_tipo() {
        let (url, tarefa) = servidor(
            200,
            r#"{"success":true,"status":"autorizado","codigoStatus":"135","motivoStatus":"Evento registrado","protocolo":"891260000000001","xml":"<procEventoNFe/>"}"#,
        );
        let chave = ChaveAcesso::nova("43261011222333000181550010000001231000000010").unwrap();
        let r = cliente(&url)
            .manifestar(
                &Cnpj::novo("11222333000181").unwrap(),
                &chave,
                Manifestacao::Ciencia,
                None,
            )
            .unwrap();
        assert_eq!(r.situacao, SituacaoRetorno::Autorizado);
        assert_eq!(r.xml.as_deref(), Some("<procEventoNFe/>"));
        let recebido = tarefa.join().unwrap();
        assert!(
            recebido.starts_with("POST /nfe/manifestacao "),
            "{recebido}"
        );
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(corpo["tipo"], "ciencia");
        assert!(corpo.get("justificativa").is_none());
    }

    #[test]
    fn a_consulta_leva_o_xml_assinado_quando_ha() {
        let (url, tarefa) = servidor(
            200,
            r#"{"success":true,"status":"autorizado","codigoStatus":"100","motivoStatus":"Autorizado o uso da NF-e","xml":"<nfeProc/>"}"#,
        );
        let chave = ChaveAcesso::nova("43261011222333000181650010000000421100000001").unwrap();
        let r = cliente(&url)
            .consultar_documento(&chave, Uf::Rs, Some("<NFe>assinada</NFe>"))
            .unwrap();
        assert_eq!(r.xml.as_deref(), Some("<nfeProc/>"));
        let recebido = tarefa.join().unwrap();
        assert!(recebido.starts_with("POST /nfe/consultar "), "{recebido}");
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(corpo["chaveAcesso"], chave.como_str());
        assert_eq!(corpo["xmlAssinado"], "<NFe>assinada</NFe>");

        // Sem o XML, o campo nem vai.
        let (url, tarefa) = servidor(200, r#"{"success":true,"status":"autorizado"}"#);
        cliente(&url)
            .consultar_documento(&chave, Uf::Rs, None)
            .unwrap();
        let recebido = tarefa.join().unwrap();
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert!(corpo.get("xmlAssinado").is_none());
    }

    #[test]
    fn erros_da_api_viram_erros_que_a_tela_explica() {
        assert_eq!(
            interpretar_resposta::<RespostaSefazApi>(403, r#"{"error":"API key inválida"}"#)
                .unwrap_err(),
            ErroFiscal::CredencialDaApiFiscal
        );
        assert_eq!(
            interpretar_resposta::<RespostaSefazApi>(
                403,
                r#"{"error":"CNPJ do certificado não corresponde ao CNPJ do emitente"}"#
            )
            .unwrap_err(),
            ErroFiscal::ApiFiscalRecusou(
                "CNPJ do certificado não corresponde ao CNPJ do emitente".into()
            )
        );
        assert_eq!(
            interpretar_resposta::<RespostaSefazApi>(502, "Bad gateway").unwrap_err(),
            ErroFiscal::ServicoIndisponivel
        );
        assert_eq!(
            interpretar_resposta::<RespostaSefazApi>(429, "{}").unwrap_err(),
            ErroFiscal::ServicoIndisponivel
        );
        let rejeitado = interpretar_resposta::<RespostaSefazApi>(
            422,
            r#"{"success":false,"status":"rejeitado","codigoStatus":"539","motivoStatus":"Duplicidade"}"#,
        )
        .unwrap();
        assert_eq!(rejeitado.codigo_status, "539");
    }

    #[test]
    fn sem_conexao_e_inalcancavel_e_sem_resposta_e_indisponivel() {
        // Uma porta que ninguém escuta: a conexão não se completa — o pedido não saiu.
        let porta = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let erro = cliente(&format!("http://127.0.0.1:{porta}"))
            .status_servico(Uf::Sc, ModeloFiscal::Nfe)
            .unwrap_err();
        assert_eq!(erro.codigo, cardeal_kernel::CodigoErro::FISCAL_INALCANCAVEL);

        // Conecta e não responde: o pedido pode ter saído — indisponível, não inalcançável.
        let ouvinte = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", ouvinte.local_addr().unwrap());
        let _segura = std::thread::spawn(move || {
            let conexao = ouvinte.accept();
            std::thread::sleep(std::time::Duration::from_secs(3));
            drop(conexao);
        });
        let mut config = ConfigApiFiscal::nova(format!("{url}/"), "chave-de-teste");
        config.tempo_limite = std::time::Duration::from_millis(500);
        let erro = ApiFiscalHttp::novo(
            Arc::new(config),
            CertificadoA1 {
                pfx: Segredo::novo(b"PFX".to_vec()),
                senha: Segredo::novo("s3nha".into()),
            },
            AmbienteFiscal::Homologacao,
        )
        .status_servico(Uf::Sc, ModeloFiscal::Nfe)
        .unwrap_err();
        assert_eq!(erro.codigo, cardeal_kernel::CodigoErro::FISCAL_INDISPONIVEL);
    }

    #[test]
    fn o_tunel_fora_e_inalcancavel() {
        // 530 do Cloudflare (túnel desconectado, 1033): o pedido não chegou ao sefaz-api.
        let r: Result<RespostaSefazApi, _> = interpretar_resposta(530, "error code: 1033");
        assert_eq!(r.unwrap_err(), ErroFiscal::ApiFiscalInalcancavel);
        let r: Result<RespostaSefazApi, _> = interpretar_resposta(502, "Bad gateway");
        assert_eq!(r.unwrap_err(), ErroFiscal::ServicoIndisponivel);
    }

    fn csc() -> Csc {
        Csc {
            id: "000001".into(),
            token: Segredo::novo("TOKEN".into()),
        }
    }

    #[test]
    fn contingencia_manda_o_dh_cont_e_a_justificativa_e_le_a_nota_assinada() {
        let (url, tarefa) = servidor(
            200,
            r#"{"success":true,"status":"contingencia","chaveAcesso":"43261011222333000181650010000000429100000001","numero":42,"xml":"<NFe><infNFeSupl><qrCode>q</qrCode></infNFeSupl></NFe>"}"#,
        );
        let entrada = EntradaEmContingencia {
            inicio: cardeal_kernel::Instante::de_micros(1_793_030_400_000_000),
            justificativa: "SEFAZ indisponível: sem conexão com o webservice".into(),
            fuso: cardeal_kernel::Fuso::BRASILIA,
            responsavel_tecnico: None,
        };
        let nota = cliente(&url)
            .preparar_nfce_em_contingencia(&crate::emissao::exemplo(), &csc(), &entrada)
            .unwrap();
        assert_eq!(nota.chave, "43261011222333000181650010000000429100000001");
        assert!(nota.xml.contains("<qrCode>"));
        let recebido = tarefa.join().unwrap();
        assert!(
            recebido.starts_with("POST /nfe/nfce/contingencia/prepare "),
            "{recebido}"
        );
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(corpo["contingencia"]["dhCont"], "2026-10-26T13:00:00-03:00");
        assert_eq!(
            corpo["contingencia"]["xJust"],
            "SEFAZ indisponível: sem conexão com o webservice"
        );
        assert_eq!(corpo["numero"], 42);

        // Sem a chave ou o XML: recusa, com o motivo.
        let (url, _t) = servidor(
            422,
            r#"{"success":false,"status":"erro","motivoStatus":"xJust deve ter 15-256 caracteres"}"#,
        );
        let erro = cliente(&url)
            .preparar_nfce_em_contingencia(&crate::emissao::exemplo(), &csc(), &entrada)
            .unwrap_err();
        assert!(
            erro.mensagem.contains("xJust deve ter"),
            "{}",
            erro.mensagem
        );
    }

    /// A NF-e de venda a prazo do teste.
    #[test]
    fn a_svc_manda_a_contingencia_no_emitir_e_o_svc_no_status() {
        let (url, tarefa) = servidor(
            200,
            r#"{"success":true,"status":"autorizado","codigoStatus":"107","motivoStatus":"Servico em Operacao"}"#,
        );
        let s = cliente(&url).status_da_svc(Uf::Sc).unwrap();
        assert!(s.em_operacao);
        let recebido = tarefa.join().unwrap();
        assert!(recebido.starts_with("POST /nfe/status "), "{recebido}");
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(
            (corpo["svc"].clone(), corpo["modelo"].clone()),
            (json!(true), json!("55"))
        );

        let (url, tarefa) = servidor(
            200,
            r#"{"success":true,"status":"autorizado","codigoStatus":"100","motivoStatus":"Autorizado o uso da NF-e","chaveAcesso":"42261111222333000181550020000000516100000017","protocolo":"342260000000001"}"#,
        );
        let entrada = EntradaEmContingencia {
            inicio: cardeal_kernel::Instante::de_micros(1_793_030_400_000_000),
            justificativa: "SEFAZ indisponível para autorização: Erro de conexão".into(),
            fuso: cardeal_kernel::Fuso::BRASILIA,
            responsavel_tecnico: None,
        };
        let r = cliente(&url)
            .emitir_nfe_em_svc(&nfe_a_prazo(), &entrada)
            .unwrap();
        assert_eq!(r.situacao, SituacaoRetorno::Autorizado);
        let recebido = tarefa.join().unwrap();
        assert!(recebido.starts_with("POST /nfe/emitir "), "{recebido}");
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(corpo["contingencia"]["dhCont"], "2026-10-26T13:00:00-03:00");
        assert_eq!(
            corpo["contingencia"]["xJust"],
            "SEFAZ indisponível para autorização: Erro de conexão"
        );
        assert!(
            corpo["destinatario"].is_object(),
            "o resto é a NF-e de sempre"
        );
    }

    #[test]
    fn o_transporte_vai_ao_sefaz_api_e_a_nota_antiga_se_le_sem_frete() {
        use crate::transporte::{
            DocumentoTransportadora, ModalidadeFrete, Transportadora, Transporte, Volume,
        };
        let mut n = nfe_a_prazo();
        assert_eq!(transporte_json(&n.transporte), json!({ "modFrete": "9" }));
        // A nota guardada antes do transporte termina antes dele: lê-se sem frete.
        let bytes = postcard::to_stdvec(&n).unwrap();
        let antiga = &bytes[..bytes.len() - 3];
        assert!(postcard::from_bytes::<Nfe>(antiga).is_err());
        assert_eq!(Nfe::de_postcard(antiga).unwrap(), n);
        n.transporte = Transporte {
            modalidade: ModalidadeFrete::PorContaDoDestinatario,
            transportadora: Some(Transportadora {
                documento: DocumentoTransportadora::Cnpj(
                    cardeal_kernel::Cnpj::novo("11444777000161").unwrap(),
                ),
                nome: "Transportes Exemplo".into(),
                // "ISENTO" não vai: o sefaz-api deixaria <IE></IE>, que o XSD recusa.
                inscricao_estadual: Some("ISENTO".into()),
                endereco: Some("Rua A, 1 - Centro".into()),
                municipio: "Chapecó".into(),
                uf: cardeal_kernel::Uf::Sc,
            }),
            volumes: vec![Volume {
                quantidade: 12,
                especie: "CAIXA".into(),
                peso_bruto: Some("52,75".parse().unwrap()),
                ..Volume::default()
            }],
        };
        let j = transporte_json(&n.transporte);
        assert_eq!(j["modFrete"], "1");
        assert_eq!(j["transportadora"]["cnpj"], "11444777000161");
        assert!(j["transportadora"].get("inscricaoEstadual").is_none());
        assert_eq!(j["transportadora"]["uf"], "SC");
        assert_eq!(j["volumes"][0]["quantidade"], 12);
        assert_eq!(j["volumes"][0]["pesoBruto"], 52.75);
        assert!(j["volumes"][0].get("pesoLiquido").is_none());
        // E a nota com transporte volta igual.
        assert_eq!(
            Nfe::de_postcard(&postcard::to_stdvec(&n).unwrap()).unwrap(),
            n
        );
    }

    fn nfe_a_prazo() -> Nfe {
        use crate::emissao::{Destinatario, DocumentoConsumidor, IndicadorIe, MeioPagamento};
        let base = crate::emissao::exemplo();
        let mut endereco = base.emitente.endereco.clone();
        endereco.municipio = "Caxias do Sul".into();
        endereco.codigo_municipio = "4305108".into();
        Nfe {
            emitente: base.emitente.clone(),
            destinatario: Destinatario {
                documento: DocumentoConsumidor::Cnpj(
                    cardeal_kernel::Cnpj::novo("11222333000181").unwrap(),
                ),
                nome: "CLIENTE LTDA".into(),
                indicador_ie: IndicadorIe::Contribuinte,
                inscricao_estadual: Some("0290000000".into()),
                endereco,
                email: Some("compras@cliente.com.br".into()),
            },
            itens: base.itens.clone(),
            natureza: "Venda de mercadoria".into(),
            saida: true,
            finalidade: crate::nfe::FinalidadeNfe::Normal,
            referencias: Vec::new(),
            consumidor_final: false,
            presencial: false,
            pagamentos: vec![crate::emissao::PagamentoDocumento {
                meio: MeioPagamento::Outros,
                valor: base.total(),
            }],
            a_prazo: true,
            duplicatas: vec![crate::nfe::Duplicata {
                numero: "001".into(),
                vencimento: cardeal_kernel::Data::de_ymd(2026, 11, 26).unwrap(),
                valor: base.total(),
            }],
            serie: 1,
            numero: 12,
            informacoes: None,
            devolvidos: Vec::new(),
            transporte: crate::transporte::Transporte::default(),
        }
    }

    #[test]
    fn a_nfe_de_venda_a_prazo_leva_destinatario_e_duplicatas() {
        let nota = nfe_a_prazo();
        let corpo = Value::Object(nfe_json(&nota));
        let d = &corpo["destinatario"];
        assert_eq!(d["cnpj"], "11222333000181");
        assert_eq!(d["indicadorIE"], "1");
        assert_eq!(d["inscricaoEstadual"], "0290000000");
        assert_eq!(d["endereco"]["codigoMunicipio"], "4305108");
        assert_eq!(corpo["naturezaOperacao"], "Venda de mercadoria");
        assert_eq!(corpo["tipoOperacao"], "1");
        assert_eq!(corpo["finalidade"], "1");
        assert_eq!(corpo["consumidorFinal"], "0");
        assert_eq!(corpo["presencaComprador"], "9");
        assert_eq!(corpo["pagamento"]["indicadorPagamento"], "1");
        assert_eq!(corpo["pagamento"]["formas"][0]["tipo"], "99");
        assert_eq!(corpo["pagamento"]["formas"][0]["descricao"], "A prazo");
        assert_eq!(
            corpo["cobranca"]["duplicatas"][0]["vencimento"],
            "2026-11-26"
        );
        assert_eq!(corpo["numero"], 12);
        assert!(corpo.get("csc").is_none() && corpo.get("referencias").is_none());
    }

    #[test]
    fn a_devolucao_leva_a_referencia_o_st_o_ipi_e_o_frete_sem_pagamento() {
        let nota = nfe_a_prazo();
        let base = crate::emissao::exemplo();
        // A devolução referencia a nota de origem.
        let mut devolucao = nota;
        devolucao.finalidade = crate::nfe::FinalidadeNfe::Devolucao;
        devolucao.referencias = vec!["4".repeat(44)];
        devolucao.duplicatas.clear();
        devolucao.devolvidos = vec![crate::emissao::DevolucaoDoItem {
            modalidade_st: Some("4".into()),
            mva_st: Some(cardeal_kernel::Percentual::de_str("40").unwrap()),
            base_st: cardeal_kernel::Dinheiro::centavos(2_520),
            aliquota_st: Some(cardeal_kernel::Percentual::de_str("17").unwrap()),
            valor_st: cardeal_kernel::Dinheiro::centavos(212),
            base_fcp_st: cardeal_kernel::Dinheiro::centavos(2_520),
            aliquota_fcp_st: Some(cardeal_kernel::Percentual::de_str("2").unwrap()),
            valor_fcp_st: cardeal_kernel::Dinheiro::centavos(50),
            percentual_devolvido: cardeal_kernel::Percentual::de_str("50").unwrap(),
            ipi_devolvido: cardeal_kernel::Dinheiro::centavos(150),
            frete: cardeal_kernel::Dinheiro::centavos(300),
            seguro: cardeal_kernel::Dinheiro::ZERO,
            outras: cardeal_kernel::Dinheiro::ZERO,
        }];
        let corpo = Value::Object(nfe_json(&devolucao));
        assert_eq!(corpo["finalidade"], "4");
        assert_eq!(corpo["referencias"][0]["refNFe"], "4".repeat(44));
        assert!(corpo.get("cobranca").is_none());
        assert_eq!(corpo["presencaComprador"], "0");
        assert_eq!(
            corpo["pagamento"]["formas"],
            json!([{ "tipo": "90", "valor": 0 }])
        );
        let icms = &corpo["itens"][0]["imposto"]["icms"];
        assert_eq!(icms["modBCST"], "4");
        assert_eq!(icms["mvaST"], 40.0);
        assert_eq!(icms["valorBCST"], 25.2);
        assert_eq!(icms["valorST"], 2.12);
        assert_eq!(icms["valorFCPST"], 0.5);
        assert_eq!(
            corpo["itens"][0]["impostoDevol"],
            json!({ "percentualDevolvido": 50.0, "valorIPIDevolvido": 1.5 })
        );
        assert_eq!(corpo["itens"][0]["produto"]["valorFrete"], 3.0);
        assert!(corpo["itens"][0]["produto"].get("valorSeguro").is_none());
        assert_eq!(
            devolucao.total(),
            base.total() + cardeal_kernel::Dinheiro::centavos(712)
        );
    }

    #[test]
    fn a_nfse_vai_ao_emitir_e_a_recusa_da_validacao_vira_rejeicao() {
        let (url, tarefa) = servidor(
            200,
            r#"{"success":true,"status":"autorizado","numeroNfse":42,"chaveAcesso":"43051082112233000181000000000004226100000000000017","codigoVerificacao":"ABC","xml":"<NFSe/>"}"#,
        );
        let nota = crate::nfse::testes::exemplo();
        let r = cliente(&url).emitir_nfse(&nota).unwrap();
        assert_eq!(r.situacao, crate::SituacaoNfse::Autorizada);
        assert_eq!(r.numero, Some(42));
        let recebido = tarefa.join().unwrap();
        assert!(recebido.starts_with("POST /nfse/emitir "), "{recebido}");
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(corpo["numeroDPS"], 7);
        assert!(corpo["certificado"]["pfxBase64"].is_string());

        let (url, _t) = servidor(
            400,
            r#"{"error":"Campos obrigatórios: prestador.cnpj, prestador.inscricaoMunicipal"}"#,
        );
        let r = cliente(&url).emitir_nfse(&nota).unwrap();
        assert_eq!(r.situacao, crate::SituacaoNfse::Rejeitada);
        assert!(r.motivo().contains("inscricaoMunicipal"));
    }

    #[test]
    fn a_carta_de_correcao_manda_o_texto_e_a_sequencia() {
        let (url, tarefa) = servidor(
            200,
            r#"{"success":true,"status":"autorizado","codigoStatus":"135","motivoStatus":"Evento registrado","protocolo":"135260000000003","xml":"<procEventoNFe/>"}"#,
        );
        let chave = ChaveAcesso::nova("43261011222333000181650010000000421100000001").unwrap();
        let r = cliente(&url)
            .carta_de_correcao(&chave, "Corrige o bairro para Centro", 2, Uf::Rs)
            .unwrap();
        assert_eq!(r.situacao, SituacaoRetorno::Autorizado);
        assert_eq!(r.xml.as_deref(), Some("<procEventoNFe/>"));
        let recebido = tarefa.join().unwrap();
        assert!(
            recebido.starts_with("POST /nfe/carta-correcao "),
            "{recebido}"
        );
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(corpo["correcao"], "Corrige o bairro para Centro");
        assert_eq!(corpo["sequencia"], 2);
        assert_eq!(corpo["ufEmitente"], "RS");
    }

    #[test]
    fn cancelar_por_substituicao_manda_a_chave_da_substituta() {
        let (url, tarefa) = servidor(
            200,
            r#"{"success":true,"status":"autorizado","codigoStatus":"135","motivoStatus":"Evento registrado","protocolo":"135260000000002","xml":"<procEventoNFe/>"}"#,
        );
        let chave = ChaveAcesso::nova("43261011222333000181650010000000421100000001").unwrap();
        let substituta = ChaveAcesso::nova("43261011222333000181650010000000439100000006").unwrap();
        let r = cliente(&url)
            .cancelar_por_substituicao(
                &chave,
                "143260000000001",
                "NFC-e sem resposta, substituida em contingencia",
                Uf::Rs,
                &substituta,
            )
            .unwrap();
        assert_eq!(r.situacao, SituacaoRetorno::Autorizado);
        let recebido = tarefa.join().unwrap();
        assert!(recebido.starts_with("POST /nfe/cancelar "), "{recebido}");
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(corpo["chaveSubstituta"], substituta.como_str());
        assert_eq!(corpo["protocolo"], "143260000000001");
    }

    #[test]
    fn transmitir_a_contingencia_manda_o_xml_e_le_o_nao_enviado() {
        let (url, tarefa) = servidor(
            422,
            r#"{"success":false,"status":"erro","codigoStatus":"ERR","motivoStatus":"Erro de conexão com SEFAZ: connect ETIMEDOUT","chaveAcesso":"43261011222333000181650010000000429100000001","naoEnviado":true}"#,
        );
        let r = cliente(&url)
            .transmitir_nfce_em_contingencia("<NFe>assinada</NFe>", Uf::Rs)
            .unwrap();
        assert_eq!(r.situacao, SituacaoRetorno::Erro);
        assert!(r.nao_enviado && r.sefaz_fora());
        let recebido = tarefa.join().unwrap();
        assert!(
            recebido.starts_with("POST /nfe/nfce/contingencia/transmit "),
            "{recebido}"
        );
        let corpo: Value = serde_json::from_str(recebido.rsplit('\n').next().unwrap()).unwrap();
        assert_eq!(corpo["signedXml"], "<NFe>assinada</NFe>");
        assert_eq!(corpo["ufEmitente"], "RS");
        assert_eq!(corpo["ambiente"], "homologacao");
    }

    /// A conferência de verdade, em homologação, contra o `sefaz-api` publicado. Precisa de
    /// `CARDEAL_FISCAL_TOKEN`, `CARDEAL_TESTE_PFX` (caminho do `.pfx`),
    /// `CARDEAL_TESTE_PFX_SENHA` e `CARDEAL_TESTE_UF`. Rodar com `--ignored`.
    #[test]
    #[ignore = "fala com a SEFAZ de verdade (homologação)"]
    fn homologacao_status_real() {
        let config = ConfigApiFiscal::do_ambiente().expect("CARDEAL_FISCAL_TOKEN");
        let pfx =
            std::fs::read(std::env::var("CARDEAL_TESTE_PFX").expect("CARDEAL_TESTE_PFX")).unwrap();
        let senha = std::env::var("CARDEAL_TESTE_PFX_SENHA").expect("CARDEAL_TESTE_PFX_SENHA");
        let uf =
            Uf::de_sigla(&std::env::var("CARDEAL_TESTE_UF").expect("CARDEAL_TESTE_UF")).unwrap();
        let preparado = crate::preparar_certificado_a1(&pfx, &senha).unwrap();
        eprintln!(
            "certificado: {} até {:?} (convertido: {})",
            preparado.info.titular, preparado.info.valido_ate, preparado.convertido
        );
        if let Ok(destino) = std::env::var("CARDEAL_TESTE_GRAVAR") {
            std::fs::write(destino, &preparado.pfx).unwrap();
        }
        let pfx = preparado.pfx;
        let api = ApiFiscalHttp::novo(
            Arc::new(config),
            CertificadoA1 {
                pfx: Segredo::novo(pfx),
                senha: Segredo::novo(senha),
            },
            AmbienteFiscal::Homologacao,
        );
        for modelo in [ModeloFiscal::Nfe, ModeloFiscal::Nfce] {
            let status = api.status_servico(uf, modelo).unwrap();
            eprintln!("{modelo:?}: {} {}", status.codigo, status.motivo);
            assert!(status.em_operacao, "{status:?}");
        }
    }

    /// Uma NFC-e de homologação de verdade, contra o `sefaz-api` publicado: confere o caminho
    /// inteiro (JSON → XML → assinatura → SEFAZ). Além das variáveis do teste de status, pede
    /// `CARDEAL_TESTE_IE`, `CARDEAL_TESTE_IBGE`, `CARDEAL_TESTE_MUNICIPIO`, `CARDEAL_TESTE_CEP`,
    /// `CARDEAL_TESTE_CSC_ID` e `CARDEAL_TESTE_CSC_TOKEN`. Rodar com `--ignored --nocapture`.
    #[test]
    #[ignore = "emite uma NFC-e de homologação de verdade"]
    fn homologacao_nfce_real() {
        let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n}"));
        let config = ConfigApiFiscal::do_ambiente().expect("CARDEAL_FISCAL_TOKEN");
        let pfx = std::fs::read(var("CARDEAL_TESTE_PFX")).unwrap();
        let preparado =
            crate::preparar_certificado_a1(&pfx, &var("CARDEAL_TESTE_PFX_SENHA")).unwrap();
        let uf = Uf::de_sigla(&var("CARDEAL_TESTE_UF")).unwrap();
        let mut nota = crate::emissao::exemplo();
        nota.emitente.cnpj = preparado.info.cnpj.unwrap();
        nota.emitente.razao_social = preparado.info.titular.clone();
        nota.emitente.inscricao_estadual = var("CARDEAL_TESTE_IE");
        nota.emitente.endereco.uf = uf;
        nota.emitente.endereco.codigo_municipio = var("CARDEAL_TESTE_IBGE");
        nota.emitente.endereco.municipio = var("CARDEAL_TESTE_MUNICIPIO");
        nota.emitente.endereco.cep = var("CARDEAL_TESTE_CEP");
        nota.consumidor = None;
        for item in &mut nota.itens {
            item.cest = None;
        }
        nota.itens[0].descricao =
            "NOTA FISCAL EMITIDA EM AMBIENTE DE HOMOLOGACAO - SEM VALOR FISCAL".into();
        let agora = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        nota.numero = 900_000_000 + agora % 99_999_999;
        let csc = Csc {
            id: var("CARDEAL_TESTE_CSC_ID"),
            token: Segredo::novo(var("CARDEAL_TESTE_CSC_TOKEN")),
        };
        let api = ApiFiscalHttp::novo(
            Arc::new(config),
            CertificadoA1 {
                pfx: Segredo::novo(preparado.pfx),
                senha: Segredo::novo(var("CARDEAL_TESTE_PFX_SENHA")),
            },
            AmbienteFiscal::Homologacao,
        );
        let r = api.emitir_nfce(&nota, &csc).unwrap();
        eprintln!(
            "NFC-e {}: {:?} {} {} chave={:?} protocolo={:?} erros={:?}",
            nota.numero, r.situacao, r.codigo, r.motivo, r.chave, r.protocolo, r.erros
        );
        // Schema (215/225) ou recusa do provedor (400) = o Cardeal montou algo errado.
        assert!(
            !matches!(r.codigo.as_str(), "215" | "225" | "400"),
            "nota mal formada: {} {}",
            r.codigo,
            r.motivo
        );
        if let Some(chave) = &r.chave {
            let consulta = api
                .consultar_documento(&ChaveAcesso::nova(chave).unwrap(), uf, None)
                .unwrap();
            eprintln!(
                "consulta: {:?} {} {}",
                consulta.situacao, consulta.codigo, consulta.motivo
            );
        }
    }

    /// O contrato com o `sefaz-api` de verdade (o mesmo código do servidor), rodando localmente
    /// com a SEFAZ trocada por uma falsa que guarda os XML: confere que cada chamada do Lunno
    /// passa nas validações do `sefaz-api`, vira XML assinado e volta lida. Os XML guardados
    /// são validados à parte contra o schema. Pede `CARDEAL_CONTRATO_URL`,
    /// `CARDEAL_CONTRATO_PFX` e `CARDEAL_CONTRATO_SENHA` (um A1 de teste do CNPJ do exemplo).
    #[test]
    #[ignore = "precisa do sefaz-api rodando com a SEFAZ falsa"]
    #[allow(clippy::too_many_lines, clippy::similar_names)]
    fn contrato_com_o_sefaz_api() {
        let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n}"));
        let pfx = std::fs::read(var("CARDEAL_CONTRATO_PFX")).unwrap();
        let api = ApiFiscalHttp::novo(
            Arc::new(ConfigApiFiscal::nova(
                var("CARDEAL_CONTRATO_URL"),
                "contrato",
            )),
            CertificadoA1 {
                pfx: Segredo::novo(pfx),
                senha: Segredo::novo(var("CARDEAL_CONTRATO_SENHA")),
            },
            AmbienteFiscal::Homologacao,
        );
        let autorizado = |nome: &str, r: RetornoSefaz| {
            eprintln!(
                "{nome}: {:?} {} {} chave={:?}",
                r.situacao, r.codigo, r.motivo, r.chave
            );
            assert_eq!(r.situacao, SituacaoRetorno::Autorizado, "{nome}: {r:?}");
            r
        };
        for modelo in [ModeloFiscal::Nfce, ModeloFiscal::Nfe] {
            assert!(api.status_servico(Uf::Rs, modelo).unwrap().em_operacao);
        }
        assert!(api.status_da_svc(Uf::Rs).unwrap().em_operacao);

        let nfce = autorizado(
            "nfce",
            api.emitir_nfce(&crate::emissao::exemplo(), &csc()).unwrap(),
        );
        let chave_nfce = ChaveAcesso::nova(nfce.chave.as_deref().unwrap()).unwrap();
        assert!(nfce.protocolo.is_some());

        let nfe = autorizado("nfe a prazo", api.emitir_nfe(&nfe_a_prazo()).unwrap());
        let chave_nfe = ChaveAcesso::nova(nfe.chave.as_deref().unwrap()).unwrap();

        let mut devolucao = nfe_a_prazo();
        devolucao.numero = 13;
        devolucao.finalidade = crate::nfe::FinalidadeNfe::Devolucao;
        devolucao.saida = false;
        devolucao.a_prazo = false;
        devolucao.natureza = "Devolucao de mercadoria".into();
        devolucao.referencias = vec![chave_nfe.como_str().to_string()];
        devolucao.duplicatas.clear();
        autorizado("nfe devolucao", api.emitir_nfe(&devolucao).unwrap());

        let entrada = EntradaEmContingencia {
            inicio: cardeal_kernel::Instante::de_micros(1_793_030_400_000_000),
            justificativa: "SEFAZ indisponível: sem conexão com o webservice".into(),
            fuso: cardeal_kernel::Fuso::BRASILIA,
            responsavel_tecnico: None,
        };
        let mut nfe_svc = nfe_a_prazo();
        nfe_svc.numero = 14;
        autorizado(
            "nfe svc",
            api.emitir_nfe_em_svc(&nfe_svc, &entrada).unwrap(),
        );

        let mut offline = crate::emissao::exemplo();
        offline.numero = 43;
        let off = api
            .preparar_nfce_em_contingencia(&offline, &csc(), &entrada)
            .unwrap();
        assert!(off.xml.contains("<qrCode>"), "{}", off.xml);
        autorizado(
            "nfce contingencia transmitida",
            api.transmitir_nfce_em_contingencia(&off.xml, Uf::Rs)
                .unwrap(),
        );

        let consulta = api.consultar_documento(&chave_nfce, Uf::Rs, None).unwrap();
        assert_eq!(
            consulta.situacao,
            SituacaoRetorno::Autorizado,
            "{consulta:?}"
        );

        autorizado(
            "cce",
            api.carta_de_correcao(
                &chave_nfe,
                "Corrige o bairro do destinatario para Centro",
                1,
                Uf::Rs,
            )
            .unwrap(),
        );
        autorizado(
            "cancelamento",
            api.cancelar(
                &chave_nfce,
                nfce.protocolo.as_deref().unwrap(),
                "Venda desfeita a pedido do cliente no balcao",
                Uf::Rs,
            )
            .unwrap(),
        );
        autorizado(
            "inutilizacao",
            api.inutilizar(&PedidoInutilizacao {
                cnpj: Cnpj::novo("11222333000181").unwrap(),
                modelo: ModeloFiscal::Nfce,
                serie: 1,
                inicio: 44,
                fim: 45,
                ano: 26,
                justificativa: "Numeracao pulada por falha no sistema".into(),
                uf: Uf::Rs,
            })
            .unwrap(),
        );
        let pagina = api
            .distribuicao_dfe(&Cnpj::novo("11222333000181").unwrap(), Uf::Rs, Nsu(0))
            .unwrap();
        assert!(pagina.documentos.is_empty());
        let ciencia = api
            .manifestar(
                &Cnpj::novo("11222333000181").unwrap(),
                &chave_nfe,
                Manifestacao::Ciencia,
                None,
            )
            .unwrap();
        assert_eq!(ciencia.situacao, SituacaoRetorno::Autorizado, "{ciencia:?}");

        // A NFS-e de município fora do padrão nacional (São Paulo) vai pelo sefaz-api: o pedido
        // passa nas validações dele (a SEFAZ falsa não fala o protocolo da prefeitura).
        let mut nfse = crate::nfse::testes::exemplo();
        nfse.prestador.endereco.codigo_municipio = "3550308".into();
        nfse.prestador.endereco.municipio = "Sao Paulo".into();
        nfse.prestador.endereco.uf = Uf::Sp;
        let r = api.emitir_nfse(&nfse).unwrap();
        eprintln!("nfse sp: {:?} {}", r.situacao, r.motivo());
        assert!(
            !r.motivo().contains("obrigat") && !r.motivo().contains("inválid"),
            "o sefaz-api recusou o pedido: {}",
            r.motivo()
        );
    }
}
