//! O **`DANFSe`** — o documento auxiliar da NFS-e do padrão nacional — no leiaute da NT 008/2026
//! v1.02 (SE/CGNFS-e): A4 retrato, uma página, o modelo do Anexo I (grade de quatro colunas, o
//! título de cada bloco sombreado na primeira coluna), o QR Code da consulta pública em
//! X 17,48 cm / Y 1,67 cm com 1,52 cm de lado, "NFS-e SEM VALIDADE JURÍDICA" em vermelho na
//! homologação e as marcas d'água "CANCELADA" / "SUBSTITUÍDA".
//!
//! Os textos chegam prontos ([`DanfsePdf`]): quem monta (o desktop) lê o XML autorizado da
//! NFS-e — a NT exige que o `DANFSe` represente as tags do XML, nada além. Campo vazio vira "-"
//! (nota 12); o que não cabe ganha reticências (item 2.4.5).
//!
//! Fontes: a NT pede Arial nos rótulos e Microsoft Sans Serif no conteúdo; o PDF usa a
//! Helvetica padrão (métrica de Arial), sem embutir fonte de terceiros.

use qrcodegen::{QrCode, QrCodeEcc};

use crate::bobina::quebrar;
use crate::documento::{Canvas, Cor, Documento, MM};
use crate::fonte::{largura_texto, Fonte};
use crate::imagem::decodificar_logo;
use crate::ErroPdf;

/// A logomarca da NFS-e (gov.br, "Logo - NFS-e - Horizontal"), achatada sobre branco.
const LOGO_NFSE: &[u8] = include_bytes!("../assets/nfse-logo.png");

const PRETO: Cor = Cor(0.0, 0.0, 0.0);
const VERMELHO: Cor = Cor(0.85, 0.0, 0.0);
/// Cinza claro (5% de densidade) do cabeçalho, dos títulos e dos campos destacados.
const SOMBRA: Cor = Cor(0.95, 0.95, 0.95);
/// O cinza K35 da marca d'água.
const MARCA: Cor = Cor(0.65, 0.65, 0.65);

/// A borda do corpo (0,30 cm da folha) e a largura útil (20,40 cm).
const X0: f32 = 3.0;
const LARGURA: f32 = 204.0;
const TOPO: f32 = 3.0;
const BASE: f32 = 294.0;
/// As quatro colunas (x e largura simples).
const COL: [f32; 4] = [3.0, 54.1, 105.1, 156.2];
const COL_L: f32 = 50.9;
const COL_L2: f32 = 101.9;
/// A altura de uma linha de campos.
const LINHA: f32 = 6.3;

/// Tamanhos de fonte (pontos), item 2.4.
const TITULO_BLOCO: f32 = 7.0;
const ROTULO: f32 = 6.0;
const CONTEUDO: f32 = 7.0;
const CABECALHO: f32 = 9.0;

/// Uma pessoa da nota (prestador, tomador, destinatário, intermediário), já formatada.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PessoaDanfse {
    /// CNPJ / CPF / NIF formatado.
    pub documento: String,
    /// Inscrição municipal.
    pub inscricao_municipal: String,
    /// Telefone.
    pub telefone: String,
    /// Nome / nome empresarial.
    pub nome: String,
    /// "Município / UF".
    pub municipio: String,
    /// "nnnnnnn / nn.nnn-nnn".
    pub ibge_cep: String,
    /// "logradouro, número, complemento, bairro".
    pub endereco: String,
    /// E-mail.
    pub email: String,
}

/// O destinatário da operação (bloco do IBS/CBS).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DestinatarioDanfse {
    /// A nota não traz destinatário.
    NaoIdentificado,
    /// O destinatário é o próprio tomador.
    ProprioTomador,
    /// Outro.
    Pessoa(PessoaDanfse),
}

/// A tributação municipal (ISSQN), já formatada.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IssqnDanfse {
    /// Tipo de tributação ("Operação Tributável").
    pub tipo: String,
    /// "Município / UF / País" da incidência.
    pub incidencia: String,
    /// Regime especial de tributação.
    pub regime_especial: String,
    /// Tipo de imunidade.
    pub imunidade: String,
    /// Suspensão da exigibilidade.
    pub suspensao: String,
    /// Número do processo da suspensão.
    pub processo: String,
    /// Benefício municipal.
    pub beneficio: String,
    /// Cálculo do benefício.
    pub calculo_bm: String,
    /// Total de deduções/reduções.
    pub deducoes: String,
    /// Desconto incondicionado.
    pub desconto_incondicionado: String,
    /// Base de cálculo.
    pub base: String,
    /// Alíquota aplicada.
    pub aliquota: String,
    /// Retenção ("Não Retido").
    pub retencao: String,
    /// ISSQN apurado.
    pub apurado: String,
}

/// A tributação federal (exceto CBS), já formatada.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FederalDanfse {
    /// IRRF.
    pub irrf: String,
    /// Contribuição previdenciária retida.
    pub cp_retida: String,
    /// Contribuições sociais retidas.
    pub contribuicoes_retidas: String,
    /// PIS — débito de apuração própria.
    pub pis: String,
    /// COFINS — débito de apuração própria.
    pub cofins: String,
    /// Descrição das contribuições sociais retidas.
    pub descricao_retidas: String,
    /// A linha de PIS/COFINS aparece (competência até 2026 — nota 6).
    pub com_pis_cofins: bool,
}

/// A tributação do IBS/CBS, já formatada.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IbsCbsDanfse {
    /// "CST / cClassTrib".
    pub cst: String,
    /// "Indicador / IBGE / Município / UF" da incidência.
    pub incidencia: String,
    /// Exclusões e reduções da base.
    pub exclusoes: String,
    /// Base após exclusões e reduções.
    pub base: String,
    /// "Red. IBS UF / Red. IBS Mun / Red. CBS".
    pub reducoes: String,
    /// "IBS UF / IBS Mun".
    pub aliquotas_ibs: String,
    /// Alíquota efetiva do IBS municipal.
    pub efetiva_mun: String,
    /// Valor apurado do IBS municipal.
    pub valor_mun: String,
    /// Alíquota efetiva do IBS estadual.
    pub efetiva_uf: String,
    /// Valor apurado do IBS estadual.
    pub valor_uf: String,
    /// Total do IBS.
    pub total_ibs: String,
    /// Alíquota da CBS.
    pub aliquota_cbs: String,
    /// Alíquota efetiva da CBS.
    pub efetiva_cbs: String,
    /// Total da CBS.
    pub total_cbs: String,
}

/// O valor total da NFS-e, já formatado.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TotaisNfse {
    /// Valor da operação / serviço.
    pub servico: String,
    /// Desconto incondicionado.
    pub desconto_incondicionado: String,
    /// Desconto condicionado.
    pub desconto_condicionado: String,
    /// Total das retenções.
    pub retencoes: String,
    /// Valor líquido.
    pub liquido: String,
    /// Total do IBS/CBS.
    pub ibs_cbs: String,
    /// Valor líquido + IBS/CBS.
    pub liquido_com_ibs_cbs: String,
}

/// A marca d'água da nota que não vale mais.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarcaDanfse {
    /// A nota vale.
    Nenhuma,
    /// Cancelada.
    Cancelada,
    /// Substituída.
    Substituida,
}

/// O `DANFSe`, com todos os textos prontos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DanfsePdf {
    /// "Município: Nome / UF" do emitente (vazio quando o código de tributação é 99).
    pub municipio_emissor: String,
    /// "Ambiente Gerador: ...".
    pub ambiente_gerador: String,
    /// "Tipo de Ambiente: ...".
    pub tipo_ambiente: String,
    /// Produção restrita (homologação): "NFS-e SEM VALIDADE JURÍDICA".
    pub homologacao: bool,
    /// A chave de acesso (50 dígitos).
    pub chave: String,
    /// Número da NFS-e.
    pub numero: String,
    /// Competência (DD/MM/AAAA).
    pub competencia: String,
    /// Emissão da NFS-e (DD/MM/AAAA hh:mm:ss).
    pub emissao_nfse: String,
    /// Número da DPS.
    pub numero_dps: String,
    /// Série da DPS.
    pub serie_dps: String,
    /// Emissão da DPS.
    pub emissao_dps: String,
    /// Quem emitiu ("Prestador").
    pub emitente: String,
    /// Situação ("NFS-e Gerada").
    pub situacao: String,
    /// Finalidade ("NFS-e regular").
    pub finalidade: String,
    /// O prestador.
    pub prestador: PessoaDanfse,
    /// "Simples Nacional na data de competência".
    pub simples_nacional: String,
    /// Regime de apuração pelo SN.
    pub regime_sn: String,
    /// O tomador, se identificado.
    pub tomador: Option<PessoaDanfse>,
    /// O destinatário.
    pub destinatario: DestinatarioDanfse,
    /// O intermediário, se há.
    pub intermediario: Option<PessoaDanfse>,
    /// "Nacional / Municipal".
    pub codigo_tributacao: String,
    /// Código NBS.
    pub nbs: String,
    /// "Município / UF / País" da prestação.
    pub local_prestacao: String,
    /// A descrição do código de tributação (municipal, se há; senão a nacional).
    pub descricao_codigo: String,
    /// A descrição do serviço.
    pub descricao_servico: String,
    /// A tributação municipal; `None` = operação não sujeita ao ISSQN.
    pub issqn: Option<IssqnDanfse>,
    /// A tributação federal.
    pub federal: FederalDanfse,
    /// A tributação do IBS/CBS.
    pub ibs_cbs: IbsCbsDanfse,
    /// O valor total.
    pub totais: TotaisNfse,
    /// As informações complementares, em linhas (a dos totais aproximados dos tributos sempre).
    pub informacoes: Vec<String>,
    /// A marca d'água.
    pub marca: MarcaDanfse,
}

/// "-" para o campo sem informação (nota 12).
fn ou_traco(s: &str) -> &str {
    if s.trim().is_empty() {
        "-"
    } else {
        s
    }
}

/// O texto que cabe em `largura_mm`, com reticências quando corta.
fn caber(texto: &str, fonte: Fonte, tam: f32, largura_mm: f32) -> String {
    let cabe = |s: &str| largura_texto(s, fonte, tam) / MM <= largura_mm;
    if cabe(texto) {
        return texto.to_owned();
    }
    let mut t: String = texto.to_owned();
    while !t.is_empty() && !cabe(&format!("{t}...")) {
        t.pop();
    }
    format!("{}...", t.trim_end())
}

fn linha_h(c: &mut Canvas, y: f32) {
    c.linha(X0, y, X0 + LARGURA, y, 0.5, PRETO);
}

/// Um campo: o rótulo (6 pt, negrito) e o conteúdo (7 pt) embaixo.
fn campo(c: &mut Canvas, x: f32, y: f32, w: f32, rotulo: &str, valor: &str) {
    c.texto(
        x + 0.8,
        y + 2.4,
        Fonte::Negrito,
        ROTULO,
        PRETO,
        &caber(rotulo, Fonte::Negrito, ROTULO, w - 1.6),
    );
    c.texto(
        x + 0.8,
        y + 5.3,
        Fonte::Regular,
        CONTEUDO,
        PRETO,
        &caber(ou_traco(valor), Fonte::Regular, CONTEUDO, w - 1.6),
    );
}

/// O título do bloco, sombreado na primeira coluna, e a linha que abre o bloco.
fn titulo_bloco(c: &mut Canvas, y: f32, titulo: &str) {
    linha_h(c, y);
    c.retangulo(X0 + 0.2, y + 0.2, COL_L - 0.4, 3.6, SOMBRA);
    c.texto(
        X0 + 0.8,
        y + 3.0,
        Fonte::Negrito,
        TITULO_BLOCO,
        PRETO,
        &caber(titulo, Fonte::Negrito, TITULO_BLOCO, COL_L - 1.6),
    );
}

/// O bloco que se resume a uma frase (a pessoa não identificada, a operação sem ISSQN).
fn bloco_frase(c: &mut Canvas, y: f32, frase: &str) -> f32 {
    linha_h(c, y);
    c.texto(
        X0 + 0.8,
        y + 2.6,
        Fonte::Negrito,
        TITULO_BLOCO,
        PRETO,
        frase,
    );
    y + 3.4
}

/// Um bloco de pessoa (prestador, tomador, intermediário: com inscrição; destinatário: sem).
fn bloco_pessoa(c: &mut Canvas, y: f32, titulo: &str, p: &PessoaDanfse, com_im: bool) -> f32 {
    titulo_bloco(c, y, titulo);
    campo(c, COL[1], y, COL_L, "CNPJ / CPF / NIF", &p.documento);
    if com_im {
        campo(
            c,
            COL[2],
            y,
            COL_L,
            "Indicador Municipal (Inscrição)",
            &p.inscricao_municipal,
        );
    }
    campo(c, COL[3], y, COL_L, "Telefone", &p.telefone);
    let y = y + LINHA;
    campo(c, COL[0], y, COL_L2, "Nome / Nome Empresarial", &p.nome);
    campo(c, COL[2], y, COL_L, "Município / Sigla UF", &p.municipio);
    campo(c, COL[3], y, COL_L, "Código IBGE / CEP", &p.ibge_cep);
    let y = y + LINHA;
    campo(c, COL[0], y, COL_L2, "Endereço", &p.endereco);
    campo(c, COL[2], y, COL_L2, "E-mail", &p.email);
    y + LINHA
}

fn cabecalho(c: &mut Canvas, d: &DanfsePdf, logo: Option<usize>) {
    c.retangulo(X0, TOPO, LARGURA, 11.6, SOMBRA);
    if let Some(i) = logo {
        // A logo (proporção 480 × 97) na caixa de 4,00 × 0,85 cm.
        c.imagem(i, 4.9, 4.4, 40.0, 8.1);
    }
    let centro = |c: &mut Canvas, y: f32, fonte: Fonte, cor: Cor, t: &str| {
        let w = largura_texto(t, fonte, CABECALHO) / MM;
        c.texto(54.1 + (101.9 - w) / 2.0, y, fonte, CABECALHO, cor, t);
    };
    centro(c, 7.0, Fonte::Negrito, PRETO, "DANFSe v2.0");
    centro(
        c,
        10.6,
        Fonte::Negrito,
        PRETO,
        "Documento Auxiliar da NFS-e",
    );
    if d.homologacao {
        centro(
            c,
            14.0,
            Fonte::Negrito,
            VERMELHO,
            "NFS-e SEM VALIDADE JURÍDICA",
        );
    }
    let x = COL[3] + 0.8;
    let w = COL_L - 1.6;
    for (i, linha) in quebrar(&d.municipio_emissor, Fonte::Regular, 8.0, w)
        .iter()
        .take(2)
        .enumerate()
    {
        c.texto(x, 6.2 + i as f32 * 3.0, Fonte::Regular, 8.0, PRETO, linha);
    }
    c.texto(
        x,
        11.6,
        Fonte::Regular,
        ROTULO,
        PRETO,
        &caber(&d.ambiente_gerador, Fonte::Regular, ROTULO, w),
    );
    c.texto(
        x,
        13.9,
        Fonte::Regular,
        ROTULO,
        PRETO,
        &caber(&d.tipo_ambiente, Fonte::Regular, ROTULO, w),
    );
}

/// Um campo da identificação: rótulo em caixa alta (7 pt) e conteúdo (7 pt).
fn campo_id(c: &mut Canvas, x: f32, y: f32, w: f32, rotulo: &str, valor: &str) {
    c.texto(
        x + 0.8,
        y + 2.6,
        Fonte::Negrito,
        TITULO_BLOCO,
        PRETO,
        rotulo,
    );
    c.texto(
        x + 0.8,
        y + 5.6,
        Fonte::Regular,
        CONTEUDO,
        PRETO,
        &caber(ou_traco(valor), Fonte::Regular, CONTEUDO, w - 1.6),
    );
}

fn qr_code(c: &mut Canvas, qr: &QrCode) {
    let (x0, y0, lado) = (174.8, 16.7, 15.2);
    let n = qr.size();
    let modulo = lado / f32::from(u16::try_from(n).unwrap_or(1));
    for linha in 0..n {
        let mut coluna = 0;
        while coluna < n {
            if qr.get_module(coluna, linha) {
                let inicio = coluna;
                while coluna < n && qr.get_module(coluna, linha) {
                    coluna += 1;
                }
                #[allow(clippy::cast_precision_loss)]
                c.retangulo(
                    x0 + inicio as f32 * modulo,
                    y0 + linha as f32 * modulo,
                    (coluna - inicio) as f32 * modulo,
                    modulo,
                    PRETO,
                );
            } else {
                coluna += 1;
            }
        }
    }
    for (i, t) in [
        "A autenticidade desta NFS-e pode ser verificada",
        "pela leitura deste código QR ou pela consulta da",
        "chave de acesso no portal nacional da NFS-e",
    ]
    .iter()
    .enumerate()
    {
        #[allow(clippy::cast_precision_loss)]
        c.texto(
            158.0,
            34.6 + i as f32 * 2.3,
            Fonte::Regular,
            ROTULO,
            PRETO,
            t,
        );
    }
}

fn identificacao(c: &mut Canvas, d: &DanfsePdf, qr: &QrCode) {
    linha_h(c, 14.8);
    campo_id(c, COL[0], 14.8, 153.0, "CHAVE DE ACESSO DA NFS-E", &d.chave);
    let y = 22.7;
    campo_id(c, COL[0], y, COL_L, "NÚMERO DA NFS-E", &d.numero);
    campo_id(c, COL[1], y, COL_L, "COMPETÊNCIA DA NFS-E", &d.competencia);
    campo_id(
        c,
        COL[2],
        y,
        COL_L,
        "DATA E HORA DA EMISSÃO DA NFS-E",
        &d.emissao_nfse,
    );
    let y = 29.6;
    campo_id(c, COL[0], y, COL_L, "NÚMERO DA DPS", &d.numero_dps);
    campo_id(c, COL[1], y, COL_L, "SÉRIE DA DPS", &d.serie_dps);
    campo_id(
        c,
        COL[2],
        y,
        COL_L,
        "DATA E HORA DA EMISSÃO DA DPS",
        &d.emissao_dps,
    );
    let y = 36.5;
    c.retangulo(COL[0] + 0.2, y + 0.2, COL_L - 0.4, 6.3, SOMBRA);
    campo_id(c, COL[0], y, COL_L, "EMITENTE DA NFS-E", &d.emitente);
    campo_id(c, COL[1], y, COL_L, "SITUAÇÃO DA NFS-E", &d.situacao);
    campo_id(c, COL[2], y, COL_L, "FINALIDADE", &d.finalidade);
    qr_code(c, qr);
}

fn bloco_issqn(c: &mut Canvas, y: f32, t: &IssqnDanfse) -> f32 {
    titulo_bloco(c, y, "TRIBUTAÇÃO MUNICIPAL (ISSQN)");
    campo(c, COL[1], y, COL_L, "Tipo de Tributação do ISSQN", &t.tipo);
    campo(
        c,
        COL[2],
        y,
        COL_L2,
        "Município / Sigla UF / País de Incidência do ISSQN",
        &t.incidencia,
    );
    let mut y = y + LINHA;
    // As linhas opcionais (nota 5): só quando algum campo delas está preenchido.
    let tem = |v: &[&String]| v.iter().any(|s| !s.trim().is_empty());
    if tem(&[&t.regime_especial, &t.imunidade, &t.suspensao, &t.processo]) {
        campo(
            c,
            COL[0],
            y,
            COL_L,
            "Regime Especial de Tributação do ISSQN",
            &t.regime_especial,
        );
        campo(
            c,
            COL[1],
            y,
            COL_L,
            "Tipo de Imunidade do ISSQN",
            &t.imunidade,
        );
        campo(
            c,
            COL[2],
            y,
            COL_L,
            "Suspensão da Exigibilidade do ISSQN",
            &t.suspensao,
        );
        campo(
            c,
            COL[3],
            y,
            COL_L,
            "Número Processo Suspensão",
            &t.processo,
        );
        y += LINHA;
    }
    if tem(&[
        &t.beneficio,
        &t.calculo_bm,
        &t.deducoes,
        &t.desconto_incondicionado,
    ]) {
        campo(c, COL[0], y, COL_L, "Benefício Municipal", &t.beneficio);
        campo(c, COL[1], y, COL_L, "Cálculo do BM", &t.calculo_bm);
        campo(c, COL[2], y, COL_L, "Total Deduções/Reduções", &t.deducoes);
        campo(
            c,
            COL[3],
            y,
            COL_L,
            "Desconto Incondicionado",
            &t.desconto_incondicionado,
        );
        y += LINHA;
    }
    campo(c, COL[0], y, COL_L, "BC ISSQN", &t.base);
    campo(c, COL[1], y, COL_L, "Alíquota Aplicada", &t.aliquota);
    campo(c, COL[2], y, COL_L, "Retenção do ISSQN", &t.retencao);
    campo(c, COL[3], y, COL_L, "ISSQN Apurado", &t.apurado);
    y + LINHA
}

fn bloco_federal(c: &mut Canvas, y: f32, f: &FederalDanfse) -> f32 {
    titulo_bloco(c, y, "TRIBUTAÇÃO FEDERAL (EXCETO CBS)");
    campo(c, COL[1], y, COL_L, "IRRF", &f.irrf);
    campo(
        c,
        COL[2],
        y,
        COL_L,
        "Contribuição Previdenciária - Retida",
        &f.cp_retida,
    );
    campo(
        c,
        COL[3],
        y,
        COL_L,
        "Contribuições Sociais - Retidas",
        &f.contribuicoes_retidas,
    );
    let mut y = y + LINHA;
    if f.com_pis_cofins {
        campo(c, COL[0], y, COL_L, "PIS - Débito Apuração Própria", &f.pis);
        campo(
            c,
            COL[1],
            y,
            COL_L,
            "COFINS - Débito Apuração Própria",
            &f.cofins,
        );
        campo(
            c,
            COL[2],
            y,
            COL_L2,
            "Descrição Contrib. Sociais - Retidas",
            &f.descricao_retidas,
        );
        y += LINHA;
    }
    y
}

#[allow(clippy::too_many_lines)]
fn bloco_ibs_cbs(c: &mut Canvas, y: f32, t: &IbsCbsDanfse) -> f32 {
    titulo_bloco(c, y, "TRIBUTAÇÃO IBS / CBS");
    campo(c, COL[1], y, COL_L, "CST / cClassTrib", &t.cst);
    campo(
        c,
        COL[2],
        y,
        COL_L2,
        "Indicador de Operação / Código IBGE Incidência / Município Incidência / Sigla UF",
        &t.incidencia,
    );
    let y = y + LINHA;
    campo(
        c,
        COL[0],
        y,
        COL_L,
        "Exclusões e Reduções da Base de Cálculo",
        &t.exclusoes,
    );
    campo(
        c,
        COL[1],
        y,
        COL_L,
        "Base de Cálculo Após Exclusões e Reduções",
        &t.base,
    );
    campo(
        c,
        COL[2],
        y,
        COL_L,
        "Red. Alíquota IBS / Red. Alíquota CBS",
        &t.reducoes,
    );
    campo(
        c,
        COL[3],
        y,
        COL_L,
        "Alíquota - IBS UF / IBS Mun",
        &t.aliquotas_ibs,
    );
    let y = y + LINHA;
    campo(
        c,
        COL[0],
        y,
        COL_L,
        "Alíq. Efetiva Municipal - IBS",
        &t.efetiva_mun,
    );
    campo(
        c,
        COL[1],
        y,
        COL_L,
        "Valor Apurado Municipal - IBS",
        &t.valor_mun,
    );
    campo(
        c,
        COL[2],
        y,
        COL_L,
        "Alíq. Efetiva Estadual - IBS",
        &t.efetiva_uf,
    );
    campo(
        c,
        COL[3],
        y,
        COL_L,
        "Valor Apurado Estadual - IBS",
        &t.valor_uf,
    );
    let y = y + LINHA;
    campo(
        c,
        COL[0],
        y,
        COL_L,
        "Valor Total Apurado - IBS",
        &t.total_ibs,
    );
    campo(c, COL[1], y, COL_L, "Alíquota - CBS", &t.aliquota_cbs);
    campo(
        c,
        COL[2],
        y,
        COL_L,
        "Alíquota Efetiva - CBS",
        &t.efetiva_cbs,
    );
    campo(
        c,
        COL[3],
        y,
        COL_L,
        "Valor Total Apurado - CBS",
        &t.total_cbs,
    );
    y + LINHA
}

fn bloco_totais(c: &mut Canvas, y: f32, t: &TotaisNfse) -> f32 {
    titulo_bloco(c, y, "VALOR TOTAL DA NFS-E");
    // Os dois valores principais em destaque (rótulo maior, como no modelo).
    let destaque = |c: &mut Canvas, x: f32, y: f32, rotulo: &str, valor: &str| {
        c.texto(
            x + 0.8,
            y + 2.6,
            Fonte::Negrito,
            TITULO_BLOCO,
            PRETO,
            rotulo,
        );
        c.texto(
            x + 0.8,
            y + 5.6,
            Fonte::Negrito,
            CONTEUDO,
            PRETO,
            ou_traco(valor),
        );
    };
    destaque(c, COL[1], y, "VALOR DA OPERAÇÃO / SERVIÇO", &t.servico);
    campo(
        c,
        COL[2],
        y,
        COL_L,
        "Desconto Incondicionado",
        &t.desconto_incondicionado,
    );
    campo(
        c,
        COL[3],
        y,
        COL_L,
        "Desconto Condicionado",
        &t.desconto_condicionado,
    );
    let y = y + LINHA;
    campo(
        c,
        COL[0],
        y,
        COL_L,
        "Total das Retenções (ISSQN / Federais)",
        &t.retencoes,
    );
    destaque(c, COL[1], y, "VALOR LÍQUIDO DA NFS-E", &t.liquido);
    campo(c, COL[2], y, COL_L, "Total do IBS/CBS", &t.ibs_cbs);
    c.retangulo(COL[3] + 0.2, y + 0.2, COL_L - 0.4, LINHA - 0.4, SOMBRA);
    destaque(
        c,
        COL[3],
        y,
        "VALOR LÍQUIDO DA NFS-E + IBS/CBS",
        &t.liquido_com_ibs_cbs,
    );
    y + LINHA + 0.6
}

/// Linhas de texto corrido num quadro de `altura` mm (a última com reticências se não couber).
fn texto_corrido(c: &mut Canvas, y: f32, altura: f32, linhas: &[String]) {
    let passo = 2.9;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cabem = (((altura + 0.05) / passo).floor() as usize).max(1);
    for (i, l) in linhas.iter().take(cabem).enumerate() {
        let texto = if i + 1 == cabem && linhas.len() > cabem {
            caber(&format!("{l} ..."), Fonte::Regular, CONTEUDO, LARGURA - 1.6)
        } else {
            l.clone()
        };
        #[allow(clippy::cast_precision_loss)]
        c.texto(
            X0 + 0.8,
            y + 2.6 + i as f32 * passo,
            Fonte::Regular,
            CONTEUDO,
            PRETO,
            &texto,
        );
    }
}

fn quebrar_tudo(textos: &[String]) -> Vec<String> {
    textos
        .iter()
        .flat_map(|t| {
            t.lines()
                .flat_map(|l| {
                    let q = quebrar(l, Fonte::Regular, CONTEUDO, LARGURA - 1.6);
                    if q.is_empty() {
                        vec![String::new()]
                    } else {
                        q
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

fn canhoto(c: &mut Canvas, d: &DanfsePdf) {
    let y = BASE - 6.7;
    linha_h(c, y);
    campo(c, COL[0], y, COL_L, "DATA CIENTIFICAÇÃO", "");
    campo(c, COL[1], y, COL_L, "IDENTIFICAÇÃO E ASSINATURA", "");
    campo(
        c,
        COL[2],
        y,
        COL_L2,
        "Nº NFS-E / CHAVE NFS-E",
        &format!("{} / {}", ou_traco(&d.numero), ou_traco(&d.chave)),
    );
}

/// A URL da consulta pública que o QR Code leva (item 2.4.3).
#[must_use]
pub fn url_consulta_publica(chave: &str) -> String {
    format!("https://www.nfse.gov.br/ConsultaPublica/?tpc=1&chave={chave}")
}

/// Gera o PDF do `DANFSe` (uma página A4).
///
/// # Errors
/// [`ErroPdf::QrCode`] se a chave não couber num QR Code (não acontece com 50 dígitos).
#[allow(clippy::too_many_lines)]
pub fn gerar_danfse(d: &DanfsePdf) -> Result<Vec<u8>, ErroPdf> {
    let qr = QrCode::encode_text(&url_consulta_publica(&d.chave), QrCodeEcc::Medium)
        .map_err(|e| ErroPdf::QrCode(format!("{e:?}")))?;
    let mut doc = Documento::novo();
    let logo = decodificar_logo(LOGO_NFSE)
        .ok()
        .map(|i| doc.adicionar_imagem(i));
    let mut c = Canvas::nova_a4();

    cabecalho(&mut c, d, logo);
    identificacao(&mut c, d, &qr);

    let mut y = 43.4;
    y = bloco_pessoa(&mut c, y, "PRESTADOR / FORNECEDOR", &d.prestador, true);
    campo(
        &mut c,
        COL[0],
        y,
        COL_L2,
        "Simples Nacional na Data de Competência",
        &d.simples_nacional,
    );
    campo(
        &mut c,
        COL[2],
        y,
        COL_L2,
        "Regime de Apuração Tributária pelo SN",
        &d.regime_sn,
    );
    y += LINHA;
    y = match &d.tomador {
        Some(t) => bloco_pessoa(&mut c, y, "TOMADOR / ADQUIRENTE", t, true),
        None => bloco_frase(
            &mut c,
            y,
            "TOMADOR/ADQUIRENTE DA OPERAÇÃO NÃO IDENTIFICADO NA NFS-e",
        ),
    };
    y = match &d.destinatario {
        DestinatarioDanfse::Pessoa(p) => {
            bloco_pessoa(&mut c, y, "DESTINATÁRIO DA OPERAÇÃO", p, false)
        }
        DestinatarioDanfse::ProprioTomador => bloco_frase(
            &mut c,
            y,
            "O DESTINATÁRIO É O PRÓPRIO TOMADOR/ADQUIRENTE DA OPERAÇÃO",
        ),
        DestinatarioDanfse::NaoIdentificado => bloco_frase(
            &mut c,
            y,
            "DESTINATÁRIO DA OPERAÇÃO NÃO IDENTIFICADO NA NFS-e",
        ),
    };
    y = match &d.intermediario {
        Some(i) => bloco_pessoa(&mut c, y, "INTERMEDIÁRIO DA OPERAÇÃO", i, true),
        None => bloco_frase(
            &mut c,
            y,
            "INTERMEDIÁRIO DA OPERAÇÃO NÃO IDENTIFICADO NA NFS-e",
        ),
    };

    // Serviço prestado: a descrição do serviço cresce até onde o resto da página deixa.
    titulo_bloco(&mut c, y, "SERVIÇO PRESTADO");
    campo(
        &mut c,
        COL[1],
        y,
        COL_L,
        "Código de Tributação Nacional / Municipal",
        &d.codigo_tributacao,
    );
    campo(&mut c, COL[2], y, COL_L, "Código da NBS", &d.nbs);
    campo(
        &mut c,
        COL[3],
        y,
        COL_L,
        "Local da Prestação / Sigla UF / País",
        &d.local_prestacao,
    );
    y += LINHA;
    c.texto(
        X0 + 0.8,
        y + 2.8,
        Fonte::Regular,
        CONTEUDO,
        PRETO,
        &caber(
            ou_traco(&d.descricao_codigo),
            Fonte::Regular,
            CONTEUDO,
            LARGURA - 1.6,
        ),
    );
    y += 3.8;
    c.texto(
        X0 + 0.8,
        y + 2.4,
        Fonte::Negrito,
        ROTULO,
        PRETO,
        "Descrição do Serviço",
    );
    let servico = quebrar_tudo(std::slice::from_ref(&d.descricao_servico));
    let informacoes = quebrar_tudo(&d.informacoes);

    // O que vem depois da descrição, de baixo para cima: canhoto, informações (no mínimo o que
    // elas pedem, até 6 linhas), totais, IBS/CBS, federal, ISSQN.
    let issqn_alt = d.issqn.as_ref().map_or(3.4, |t| {
        let opcional = |v: &[&String]| v.iter().any(|s| !s.trim().is_empty());
        let mut n = 2.0;
        if opcional(&[&t.regime_especial, &t.imunidade, &t.suspensao, &t.processo]) {
            n += 1.0;
        }
        if opcional(&[
            &t.beneficio,
            &t.calculo_bm,
            &t.deducoes,
            &t.desconto_incondicionado,
        ]) {
            n += 1.0;
        }
        n * LINHA
    });
    let federal_alt = if d.federal.com_pis_cofins {
        2.0 * LINHA
    } else {
        LINHA
    };
    #[allow(clippy::cast_precision_loss)]
    let info_min = 4.0 + 2.9 * informacoes.len().clamp(2, 6) as f32;
    let fixo = issqn_alt + federal_alt + 4.0 * LINHA + 2.0 * LINHA + 0.6 + info_min + 6.7;
    #[allow(clippy::cast_precision_loss)]
    let quer = (3.6 + 2.9 * servico.len().max(1) as f32).max(18.0);
    let disponivel = (BASE - fixo) - (y + 3.6);
    let alt_servico = quer.min(disponivel.max(LINHA));
    texto_corrido(&mut c, y + 3.6, alt_servico - 3.6, &servico);
    y += 3.6 + alt_servico.max(LINHA - 3.6);

    y = match &d.issqn {
        Some(t) => bloco_issqn(&mut c, y, t),
        None => bloco_frase(
            &mut c,
            y,
            "TRIBUTAÇÃO MUNICIPAL (ISSQN) - OPERAÇÃO NÃO SUJEITA AO ISSQN",
        ),
    };
    y = bloco_federal(&mut c, y, &d.federal);
    y = bloco_ibs_cbs(&mut c, y, &d.ibs_cbs);
    y = bloco_totais(&mut c, y, &d.totais);

    linha_h(&mut c, y);
    c.texto(
        X0 + 0.8,
        y + 3.0,
        Fonte::Negrito,
        TITULO_BLOCO,
        PRETO,
        "INFORMAÇÕES COMPLEMENTARES",
    );
    let fim_info = BASE - 6.7;
    texto_corrido(&mut c, y + 3.9, fim_info - (y + 3.9) - 0.8, &informacoes);
    canhoto(&mut c, d);

    // A borda da página: 1 ponto.
    for (x1, y1, x2, y2) in [
        (X0, TOPO, X0 + LARGURA, TOPO),
        (X0, BASE, X0 + LARGURA, BASE),
        (X0, TOPO, X0, BASE),
        (X0 + LARGURA, TOPO, X0 + LARGURA, BASE),
    ] {
        c.linha(x1, y1, x2, y2, 1.0, PRETO);
    }

    let marca = match d.marca {
        MarcaDanfse::Nenhuma => None,
        MarcaDanfse::Cancelada => Some("CANCELADA"),
        MarcaDanfse::Substituida => Some("SUBSTITUÍDA"),
    };
    if let Some(m) = marca {
        c.texto_girado(40.0, 230.0, Fonte::Regular, 72.0, MARCA, 45.0, m);
    }
    doc.pagina(c);
    Ok(doc.finalizar())
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;

    fn pessoa(nome: &str) -> PessoaDanfse {
        PessoaDanfse {
            documento: "11.222.333/0001-81".into(),
            inscricao_municipal: "12345".into(),
            telefone: "(54) 3333-4444".into(),
            nome: nome.into(),
            municipio: "Caxias do Sul / RS".into(),
            ibge_cep: "4305108 / 95.020-002".into(),
            endereco: "Rua Sinimbu, 1500, Sala 2, Centro".into(),
            email: "contato@exemplo.com.br".into(),
        }
    }

    pub(crate) fn exemplo() -> DanfsePdf {
        DanfsePdf {
            municipio_emissor: "Município: Caxias do Sul / RS".into(),
            ambiente_gerador: "Ambiente Gerador: Sefin Nacional NFS-e".into(),
            tipo_ambiente: "Tipo de Ambiente: Produção".into(),
            homologacao: false,
            chave: "43051082211222333000181000000000004226115801234567".into(),
            numero: "42".into(),
            competencia: "23/11/2026".into(),
            emissao_nfse: "23/11/2026 10:15:07".into(),
            numero_dps: "42".into(),
            serie_dps: "1".into(),
            emissao_dps: "23/11/2026 10:15:00".into(),
            emitente: "Prestador".into(),
            situacao: "NFS-e Gerada".into(),
            finalidade: String::new(),
            prestador: pessoa("EMPRESA TESTE LTDA"),
            simples_nacional: "Optante - Microempresa ou Empresa de Pequeno Porte (ME/EPP)".into(),
            regime_sn: "Regime de apuração dos tributos federais e municipal pelo Simples Nacional"
                .into(),
            tomador: Some(pessoa("Maria da Silva")),
            destinatario: DestinatarioDanfse::ProprioTomador,
            intermediario: None,
            codigo_tributacao: "14.01.01 / -".into(),
            nbs: "105011000".into(),
            local_prestacao: "Caxias do Sul / RS / BR".into(),
            descricao_codigo: "Lubrificação, limpeza, lustração, revisão, carga e recarga, \
                               conserto, restauração..."
                .into(),
            descricao_servico: "OS 42 - iPhone 13: troca de tela (R$ 450,00)\nGarantia de 90 dias"
                .into(),
            issqn: Some(IssqnDanfse {
                tipo: "Operação Tributável".into(),
                incidencia: "Caxias do Sul / RS / BR".into(),
                base: "R$ 400,00".into(),
                retencao: "Não Retido".into(),
                ..IssqnDanfse::default()
            }),
            federal: FederalDanfse {
                com_pis_cofins: true,
                ..FederalDanfse::default()
            },
            ibs_cbs: IbsCbsDanfse::default(),
            totais: TotaisNfse {
                servico: "R$ 450,00".into(),
                desconto_incondicionado: "R$ 50,00".into(),
                liquido: "R$ 400,00".into(),
                liquido_com_ibs_cbs: "R$ 400,00".into(),
                ..TotaisNfse::default()
            },
            informacoes: vec![
                "Inf. Cont.: Atendimento no balcão".into(),
                "Totais Aproximados dos Tributos cfe. Lei nº 12.741/2012: Simples Nacional: \
                 6,00%"
                    .into(),
            ],
            marca: MarcaDanfse::Nenhuma,
        }
    }

    fn texto_do_pdf(pdf: &[u8]) -> String {
        String::from_utf8_lossy(pdf).into_owned()
    }

    #[test]
    fn gera_uma_pagina_a4_com_o_qr_da_consulta_publica() {
        let pdf = gerar_danfse(&exemplo()).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        let t = texto_do_pdf(&pdf);
        assert!(t.contains("/Count 1 "), "uma página só");
        assert!(t.contains("(DANFSe v2.0)"));
        assert!(t.contains("PRESTADOR / FORNECEDOR"));
        assert!(
            t.contains("O DESTINAT"),
            "destinatário = tomador vira a frase"
        );
        assert!(!t.contains("SEM VALIDADE"));
        assert!(!t.contains("(CANCELADA)"));
        assert_eq!(
            url_consulta_publica("123"),
            "https://www.nfse.gov.br/ConsultaPublica/?tpc=1&chave=123"
        );
    }

    #[test]
    fn homologacao_e_cancelada_marcam_o_documento() {
        let mut d = exemplo();
        d.homologacao = true;
        d.marca = MarcaDanfse::Cancelada;
        d.tomador = None;
        d.issqn = None;
        let t = texto_do_pdf(&gerar_danfse(&d).unwrap());
        assert!(t.contains("NFS-e SEM VALIDADE JUR"));
        assert!(t.contains("(CANCELADA)"));
        assert!(t.contains("TOMADOR/ADQUIRENTE DA OPERA"));
        assert!(t.contains("SUJEITA AO ISSQN"));
    }

    /// `CARDEAL_DANFSE_SAIDA=/pasta cargo test -p cardeal-pdf danfse` grava os exemplos para ver.
    #[test]
    fn grava_os_exemplos_quando_pedido() {
        let Ok(pasta) = std::env::var("CARDEAL_DANFSE_SAIDA") else {
            return;
        };
        let pasta = std::path::Path::new(&pasta);
        std::fs::write(pasta.join("danfse.pdf"), gerar_danfse(&exemplo()).unwrap()).unwrap();
        let mut d = exemplo();
        d.homologacao = true;
        d.marca = MarcaDanfse::Cancelada;
        std::fs::write(
            pasta.join("danfse-cancelada.pdf"),
            gerar_danfse(&d).unwrap(),
        )
        .unwrap();
    }

    #[test]
    fn campo_vazio_vira_traco_e_o_longo_ganha_reticencias() {
        assert_eq!(ou_traco("  "), "-");
        let longo = "x".repeat(400);
        let cortado = caber(&longo, Fonte::Regular, CONTEUDO, 20.0);
        assert!(cortado.ends_with("..."));
        assert!(largura_texto(&cortado, Fonte::Regular, CONTEUDO) / MM <= 20.0);
    }

    #[test]
    fn descricao_enorme_continua_numa_pagina() {
        let mut d = exemplo();
        d.descricao_servico = "Serviço muito detalhado. ".repeat(300);
        d.informacoes = (0..40).map(|i| format!("Linha {i}")).collect();
        let t = texto_do_pdf(&gerar_danfse(&d).unwrap());
        assert!(t.contains("/Count 1 "));
        assert!(t.contains("..."));
    }
}
