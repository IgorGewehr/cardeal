//! Os tipos do motor: a operação, a regra (condições → resultado) e o contexto de um item.

use std::borrow::Cow;

use cardeal_kernel::{Data, Id, Percentual};
use serde::{Deserialize, Serialize};

/// Para que lado a mercadoria vai.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TipoOperacao {
    /// Entra na empresa.
    Entrada,
    /// Sai da empresa.
    Saida,
    /// Movimento interno, sem nota.
    Interna,
}

/// A finalidade da NF-e (`finNFe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Finalidade {
    /// 1 — normal.
    Normal,
    /// 4 — devolução.
    Devolucao,
    /// 2 — complementar.
    Complementar,
    /// 3 — ajuste.
    Ajuste,
}

/// O que a operação faz no estoque.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EfeitoEstoque {
    /// Entra.
    Soma,
    /// Sai.
    Baixa,
    /// Não mexe.
    NaoMovimenta,
}

/// O que a operação faz no financeiro.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EfeitoFinanceiro {
    /// Gera conta a receber.
    AReceber,
    /// Gera conta a pagar.
    APagar,
    /// Não gera conta.
    NaoGera,
}

/// O que está acontecendo — a única escolha fiscal da pessoa. Os efeitos de estoque e de
/// financeiro são, por ora, **descritivos**: os fluxos que já existem fazem o que fazem, e a
/// operação diz o quê.
// Os quatro booleanos são os campos da especificação (atualiza custo, exige referência, emite
// documento, ativa), independentes entre si.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operacao {
    /// Identidade (na biblioteca, derivada da chave: a mesma em toda versão).
    pub id: Id,
    /// O código que a pessoa vê (100, 120…).
    pub codigo: u32,
    /// A chave estável da biblioteca (`devolucao_compra`); `None` na operação criada pela
    /// empresa.
    pub chave: Option<String>,
    /// O nome do dia a dia.
    pub nome: String,
    /// Entrada, saída ou interna.
    pub tipo: TipoOperacao,
    /// A finalidade da NF-e.
    pub finalidade: Finalidade,
    /// A natureza da operação impressa na nota (`natOp`).
    pub natureza: String,
    /// O efeito no estoque.
    pub estoque: EfeitoEstoque,
    /// O efeito no financeiro.
    pub financeiro: EfeitoFinanceiro,
    /// Atualiza o custo médio.
    pub atualiza_custo: bool,
    /// Exige a nota de origem referenciada (a tributação vem dela).
    pub exige_referencia: bool,
    /// A operação de retorno (a remessa para conserto volta pelo retorno de conserto).
    pub retorno: Option<Id>,
    /// Emite documento fiscal (falso: movimento interno).
    pub emite_documento: bool,
    /// Ativa na empresa.
    pub ativa: bool,
}

/// O tributo de que uma regra trata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Tributo {
    /// O CFOP do item.
    Cfop,
    /// O IBS e a CBS do item (Reforma Tributária): CST, `cClassTrib` e alíquotas.
    IbsCbs,
}

impl Tributo {
    /// O nome nas frases.
    #[must_use]
    pub const fn nome(self) -> &'static str {
        match self {
            Self::Cfop => "CFOP",
            Self::IbsCbs => "IBS/CBS",
        }
    }

    /// O código gravado.
    #[must_use]
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::Cfop => "cfop",
            Self::IbsCbs => "ibs_cbs",
        }
    }

    /// O tributo do código gravado.
    #[must_use]
    pub fn do_codigo(codigo: &str) -> Option<Self> {
        match codigo {
            "cfop" => Some(Self::Cfop),
            "ibs_cbs" => Some(Self::IbsCbs),
            _ => None,
        }
    }
}

/// O que a regra de IBS/CBS preenche: a classificação e as alíquotas do item. As alíquotas vêm
/// da regra (e a regra tem vigência), não do código: a de 2026 é a de teste e as de 2027 em
/// diante a empresa ou o contador configuram quando forem fixadas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IbsCbs {
    /// O CST do IBS/CBS (3 dígitos).
    pub cst: String,
    /// O `cClassTrib` (6 dígitos).
    pub cclass_trib: String,
    /// A alíquota do IBS da UF.
    pub aliquota_ibs_uf: Percentual,
    /// A alíquota do IBS do município.
    pub aliquota_ibs_mun: Percentual,
    /// A alíquota da CBS.
    pub aliquota_cbs: Percentual,
}

impl IbsCbs {
    /// A classificação é bem formada: CST de 3 e `cClassTrib` de 6 dígitos.
    ///
    /// # Errors
    /// A frase do que está errado.
    pub fn conferir(&self) -> Result<(), String> {
        let digitos = |t: &str, n: usize| t.len() == n && t.bytes().all(|b| b.is_ascii_digit());
        if !digitos(&self.cst, 3) {
            return Err("O CST do IBS/CBS tem 3 dígitos (ex.: 000)".into());
        }
        if !digitos(&self.cclass_trib, 6) {
            return Err("O cClassTrib tem 6 dígitos (ex.: 000001)".into());
        }
        Ok(())
    }
}

/// O que a regra preenche — um caso por tributo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resultado {
    /// O CFOP (4 dígitos).
    Cfop(String),
    /// O IBS e a CBS.
    IbsCbs(IbsCbs),
}

impl Resultado {
    /// O tributo deste resultado.
    #[must_use]
    pub const fn tributo(&self) -> Tributo {
        match self {
            Self::Cfop(_) => Tributo::Cfop,
            Self::IbsCbs(_) => Tributo::IbsCbs,
        }
    }

    /// O valor, em texto: o CFOP, ou "CST 000 · cClassTrib 000001 · IBS UF 0,10% · IBS município
    /// 0,00% · CBS 0,90%" (é o que a trilha grava e a lista mostra).
    #[must_use]
    pub fn valor(&self) -> Cow<'_, str> {
        match self {
            Self::Cfop(c) => Cow::Borrowed(c),
            Self::IbsCbs(g) => Cow::Owned(format!(
                "CST {} · cClassTrib {} · IBS UF {} · IBS município {} · CBS {}",
                g.cst,
                g.cclass_trib,
                g.aliquota_ibs_uf.formatar_com_simbolo(),
                g.aliquota_ibs_mun.formatar_com_simbolo(),
                g.aliquota_cbs.formatar_com_simbolo()
            )),
        }
    }
}

/// Para onde a mercadoria vai, visto do emitente.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Destino {
    /// Dentro da UF.
    Interna,
    /// Outra UF.
    Interestadual,
    /// Outro país.
    Exterior,
}

impl Destino {
    /// Em português, minúsculo.
    #[must_use]
    pub const fn nome(self) -> &'static str {
        match self {
            Self::Interna => "interna",
            Self::Interestadual => "interestadual",
            Self::Exterior => "exterior",
        }
    }
}

/// Quem recebe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TipoDestinatario {
    /// Contribuinte do ICMS (com inscrição estadual).
    Contribuinte,
    /// Não contribuinte (isento de inscrição, ou sem ela).
    NaoContribuinte,
    /// O consumidor final da NFC-e.
    ConsumidorFinal,
}

impl TipoDestinatario {
    /// Em português, minúsculo.
    #[must_use]
    pub const fn nome(self) -> &'static str {
        match self {
            Self::Contribuinte => "contribuinte",
            Self::NaoContribuinte => "não contribuinte",
            Self::ConsumidorFinal => "consumidor final",
        }
    }
}

/// O regime tributário (o MEI conta como Simples).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Regime {
    /// Simples Nacional (CSOSN).
    Simples,
    /// Regime normal: Lucro Presumido ou Real (CST).
    Normal,
}

/// O estado de uma regra. Só a aprovada vale na nota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EstadoRegra {
    /// Esperando aprovação.
    Rascunho,
    /// Vale.
    Aprovada,
    /// Encerrada.
    Inativa,
}

/// Quando a regra se aplica. `None` = qualquer valor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Condicoes {
    /// A operação.
    pub operacao: Option<Id>,
    /// O grupo do estoque (vale para os grupos abaixo dele).
    pub grupo_produto: Option<Id>,
    /// O produto.
    pub produto: Option<Id>,
    /// O começo do NCM ("2203").
    pub ncm_prefixo: Option<String>,
    /// A origem da mercadoria (0 a 8).
    pub origem: Option<u8>,
    /// A UF do emitente.
    pub uf_origem: Option<String>,
    /// A UF do destinatário.
    pub uf_destino: Option<String>,
    /// Interna, interestadual ou exterior.
    pub destino: Option<Destino>,
    /// Quem recebe.
    pub destinatario: Option<TipoDestinatario>,
    /// O regime do emitente.
    pub regime_emitente: Option<Regime>,
    /// O regime do destinatário.
    pub regime_destinatario: Option<Regime>,
    /// O item tem ICMS por substituição tributária.
    pub com_st: Option<bool>,
}

/// De onde veio a regra.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FonteRegra {
    /// A biblioteca padrão do Lunno.
    Biblioteca,
    /// O CFOP preenchido no cadastro do produto (ou do grupo), lido na hora da nota.
    CadastroDoProduto,
    /// Gravada na empresa.
    Empresa {
        /// Quem gravou.
        criada_por: Id,
        /// Quem aprovou.
        aprovada_por: Option<Id>,
    },
    /// Copiada de outra empresa da organização.
    Replicada {
        /// Quem copiou.
        criada_por: Id,
    },
}

impl FonteRegra {
    /// Em português, para a lista e o "por quê".
    #[must_use]
    pub const fn nome(&self) -> &'static str {
        match self {
            Self::Biblioteca => "Biblioteca padrão do Lunno",
            Self::CadastroDoProduto => "Cadastro do produto",
            Self::Empresa { .. } => "Regra da empresa",
            Self::Replicada { .. } => "Replicada de outra empresa",
        }
    }
}

/// Uma regra fiscal: condições → resultado, para um tributo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Regra {
    /// A identidade, estável entre as versões (`bib:…` na biblioteca, `emp:…` na empresa).
    pub id: String,
    /// A versão.
    pub versao: u32,
    /// As condições.
    pub condicoes: Condicoes,
    /// O que preenche (diz também o tributo).
    pub resultado: Resultado,
    /// Desempata regras igualmente específicas (maior vence).
    pub prioridade: i32,
    /// Vale de (inclusive) até (exclusive; `None` = sem fim).
    pub vigencia: (Data, Option<Data>),
    /// O estado.
    pub estado: EstadoRegra,
    /// A regra que esta substitui (tira a outra do conjunto, qualquer que seja o estado desta).
    pub substitui: Option<String>,
    /// De onde veio.
    pub fonte: FonteRegra,
}

impl Regra {
    /// O tributo.
    #[must_use]
    pub const fn tributo(&self) -> Tributo {
        self.resultado.tributo()
    }

    /// Vale na data.
    #[must_use]
    pub fn vigente_em(&self, data: Data) -> bool {
        self.vigencia.0 <= data && self.vigencia.1.is_none_or(|fim| data < fim)
    }
}

/// O que se sabe da nota para resolver (o mesmo para todos os itens).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contexto {
    /// A operação.
    pub operacao: Id,
    /// A data da nota.
    pub data: Data,
    /// A UF do emitente.
    pub uf_emitente: String,
    /// O regime do emitente.
    pub regime_emitente: Regime,
    /// A UF do destinatário (`None`: consumidor sem endereço).
    pub uf_destinatario: Option<String>,
    /// O destinatário é de fora do país.
    pub exterior: bool,
    /// Quem recebe.
    pub destinatario: TipoDestinatario,
    /// O regime do destinatário, se conhecido.
    pub regime_destinatario: Option<Regime>,
}

/// O que se sabe de um item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemDoContexto {
    /// O produto.
    pub produto: Id,
    /// Os grupos do produto, do mais próximo até a raiz.
    pub grupos: Vec<Id>,
    /// O NCM (só dígitos).
    pub ncm: String,
    /// A origem da mercadoria.
    pub origem: u8,
    /// Tem ICMS por substituição tributária.
    pub com_st: bool,
}

/// A regra que venceu, para a nota e para a trilha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decisao {
    /// A regra.
    pub regra: String,
    /// A versão.
    pub versao: u32,
    /// O resultado.
    pub resultado: Resultado,
    /// De onde veio.
    pub fonte: FonteRegra,
}

/// Por que não há decisão.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Falta {
    /// Nenhuma regra bate.
    SemRegra {
        /// A frase para a pessoa.
        frase: String,
    },
    /// Duas ou mais regras empatam (configuração errada).
    Empate {
        /// As que empataram.
        regras: Vec<String>,
    },
}

impl std::fmt::Display for Falta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SemRegra { frase } => f.write_str(frase),
            Self::Empate { regras } => write!(
                f,
                "As regras {} empatam: ajuste a prioridade de uma delas em Configurações › Fiscal › Operações e regras",
                regras.join(", ")
            ),
        }
    }
}
