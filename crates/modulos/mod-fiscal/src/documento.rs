//! O documento fiscal como agregado próprio (`docs/10` §3): o estado, o resumo para as telas e a
//! **decisão** do que fazer com cada resposta da SEFAZ — a parte que não pode errar, por isso
//! pura e testada caso a caso.
//!
//! ```text
//! Pendente ──emitir──▶ Autorizada | Rejeitada | Denegada
//!    │  ▲                  (resposta sem resultado: Incerta)
//!    │  └──── 217 "não consta" ◀── Incerta ──consultar──▶ Autorizada | Cancelada | Denegada
//!    └── API fora do ar: continua Pendente, tenta de novo mais tarde (30 s → 15 min)
//!    └── SEFAZ fora, nota não chegou a ela ──assinar em contingência──▶ Contingencia
//! Contingencia ──transmitir o mesmo XML──▶ Autorizada | Rejeitada | Denegada
//!    (204 duplicidade: Incerta, consulta a mesma chave; SEFAZ ainda fora: espera)
//! Rejeitada ──corrigir e reenviar──▶ Pendente (mesmo número: a rejeição não o consome)
//! ```
//!
//! **Contingência off-line** (`tpEmis = 9`): com a SEFAZ fora e o `sefaz-api` no ar, a nota é
//! assinada lá (chave própria, QR Code no XML) e o DANFCE sai na hora, com o aviso — o
//! consumidor leva o cupom fiscal. A fila transmite o mesmo XML quando a SEFAZ voltar (em até
//! 24 horas). Só vai em contingência a nota que **com certeza** não chegou à SEFAZ (paralisada,
//! 108/109; ou sem conexão, o "não enviado" do provedor): o número continua livre. A que pode
//! ter chegado (timeout depois do envio) fica `Incerta` — usar o mesmo número com outra chave
//! daria duplicidade (539).
//!
//! **Substituição** (NT 2018.004): a nota `Incerta` que segue sem resposta enquanto o cliente ainda
//! está no balcão (até 15 minutos da venda) ganha uma **substituta** — outra NFC-e, outro número,
//! sempre em contingência (a SEFAZ exige `tpEmis` 9 da substituta). A original segue o caminho dela:
//! se a consulta a achar autorizada, é **cancelada por substituição** (evento 110112, até 168 h,
//! depois de a substituta ser autorizada); se não a achar, não é emitida de novo — o número é
//! inutilizado.
//!
//! **Nunca reenviar às cegas:** o `sefaz-api` sorteia o código numérico a cada emissão, então
//! reenviar o mesmo número gera outra chave — se a primeira foi autorizada e a resposta se
//! perdeu, a SEFAZ rejeita por duplicidade (539). Por isso a resposta incerta vira `Incerta` e
//! é **consultada pela chave** antes de qualquer nova emissão; e a própria 539 traz a chave da
//! nota que já existe, que passa a ser consultada.

use cardeal_fiscal::{
    chave_de_contingencia, AmbienteFiscal, ModeloFiscal, NotaEmContingencia, RetornoSefaz,
    SituacaoRetorno,
};
use cardeal_kernel::{Dinheiro, Id, Instante};
use serde::{Deserialize, Serialize};

use crate::explicacao::explicar;

/// O estado de um documento fiscal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EstadoDocumento {
    /// Na fila para transmitir.
    Pendente,
    /// Enviado, mas o resultado não chegou — consultar pela chave antes de reenviar.
    Incerta,
    /// Assinada em contingência off-line (a SEFAZ estava fora): o DANFCE já vale com o aviso,
    /// e a fila transmite o XML quando a SEFAZ voltar.
    Contingencia,
    /// Autorizada.
    Autorizada,
    /// Rejeitada (pela SEFAZ ou antes, por um problema nos dados) — corrigir e reenviar.
    Rejeitada,
    /// Uso denegado — o número foi consumido.
    Denegada,
    /// Cancelada.
    Cancelada,
    /// O número foi inutilizado (a nota nunca saiu).
    Inutilizada,
}

/// Um pedido sobre um documento, que a fila leva à SEFAZ.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PedidoDocumento {
    /// Cancelar a nota autorizada.
    Cancelar,
    /// Inutilizar o número de uma nota que nunca foi autorizada.
    Inutilizar,
    /// Cancelar por substituição (evento 110112) a nota que ficou sem resposta e acabou
    /// autorizada, quando a substituta (em contingência) já está autorizada.
    CancelarPorSubstituicao,
}

impl PedidoDocumento {
    /// O texto guardado na base.
    #[must_use]
    pub const fn como_str(self) -> &'static str {
        match self {
            Self::Cancelar => "cancelar",
            Self::Inutilizar => "inutilizar",
            Self::CancelarPorSubstituicao => "cancelar_substituicao",
        }
    }

    /// O contrário de [`Self::como_str`].
    #[must_use]
    pub fn de_str(s: &str) -> Option<Self> {
        match s {
            "cancelar" => Some(Self::Cancelar),
            "inutilizar" => Some(Self::Inutilizar),
            "cancelar_substituicao" => Some(Self::CancelarPorSubstituicao),
            _ => None,
        }
    }

    /// Para a tela.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::Cancelar => "cancelamento na fila",
            Self::Inutilizar => "inutilização na fila",
            Self::CancelarPorSubstituicao => "cancelamento por substituição na fila",
        }
    }
}

impl EstadoDocumento {
    /// O texto guardado na base.
    #[must_use]
    pub const fn como_str(self) -> &'static str {
        match self {
            Self::Pendente => "Pendente",
            Self::Incerta => "Incerta",
            Self::Contingencia => "Contingencia",
            Self::Autorizada => "Autorizada",
            Self::Rejeitada => "Rejeitada",
            Self::Denegada => "Denegada",
            Self::Cancelada => "Cancelada",
            Self::Inutilizada => "Inutilizada",
        }
    }

    /// O contrário de [`Self::como_str`].
    #[must_use]
    pub fn de_str(s: &str) -> Option<Self> {
        Some(match s {
            "Pendente" => Self::Pendente,
            "Incerta" => Self::Incerta,
            "Contingencia" => Self::Contingencia,
            "Autorizada" => Self::Autorizada,
            "Rejeitada" => Self::Rejeitada,
            "Denegada" => Self::Denegada,
            "Cancelada" => Self::Cancelada,
            "Inutilizada" => Self::Inutilizada,
            _ => return None,
        })
    }

    /// Para a tela.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::Pendente => "Na fila",
            Self::Incerta => "Conferindo",
            Self::Contingencia => "Em contingência",
            Self::Autorizada => "Autorizada",
            Self::Rejeitada => "Rejeitada",
            Self::Denegada => "Denegada",
            Self::Cancelada => "Cancelada",
            Self::Inutilizada => "Inutilizada",
        }
    }
}

/// Um documento fiscal, para listas e detalhes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentoResumo {
    /// Identidade.
    pub id: Id,
    /// O modelo.
    pub modelo: ModeloFiscal,
    /// A série.
    pub serie: u32,
    /// O número.
    pub numero: u64,
    /// O ambiente em que foi (ou vai ser) emitido.
    pub ambiente: AmbienteFiscal,
    /// O estado.
    pub estado: EstadoDocumento,
    /// O total da nota.
    pub total: Dinheiro,
    /// A chave de acesso.
    pub chave: Option<String>,
    /// O protocolo de autorização.
    pub protocolo: Option<String>,
    /// O último código da SEFAZ (ou do provedor).
    pub codigo: Option<String>,
    /// A última mensagem, já explicada.
    pub motivo: Option<String>,
    /// O que originou o documento (o cupom do PDV).
    pub origem: Id,
    /// Quantas tentativas de transmissão.
    pub tentativas: u32,
    /// Quando foi criado.
    pub criado_em: Instante,
    /// Quando foi autorizado.
    pub autorizado_em: Option<Instante>,
    /// Um cancelamento ou inutilização esperando a fila.
    pub pedido: Option<PedidoDocumento>,
    /// A venda foi desfeita (estorno no PDV): a fila leva a nota ao cancelamento ou à
    /// inutilização, conforme o estado em que ela estiver.
    pub anulada: bool,
    /// Quando a nota foi assinada em contingência (o `dhCont`) — fica, mesmo depois de
    /// autorizada.
    pub contingencia_em: Option<Instante>,
    /// A nota que esta substitui (a que ficou sem resposta).
    pub substitui: Option<Id>,
    /// A substituta desta (que cobriu a venda): esta vai ser cancelada por substituição ou
    /// inutilizada.
    pub substituida_por: Option<Id>,
}

impl DocumentoResumo {
    /// Até quando a nota em contingência precisa chegar à SEFAZ — `None` se ela não está em
    /// contingência.
    #[must_use]
    pub fn prazo_da_contingencia(&self) -> Option<Instante> {
        (self.estado == EstadoDocumento::Contingencia)
            .then_some(self.contingencia_em)
            .flatten()
            .map(|i| i.mais_segundos(PRAZO_DA_CONTINGENCIA_SEGUNDOS))
    }

    /// Onde a nota autorizada está em relação ao prazo de cancelamento, em `agora` — `None` se
    /// ela não está autorizada (ou não se sabe quando foi).
    #[must_use]
    pub fn prazo_de_cancelamento(&self, agora: Instante) -> Option<PrazoDeCancelamento> {
        if self.estado != EstadoDocumento::Autorizada {
            return None;
        }
        let autorizado = self.autorizado_em?;
        Some(PrazoDeCancelamento {
            modelo: self.modelo,
            decorrido_segundos: (autorizado.micros_ate(agora) / 1_000_000).max(0),
        })
    }

    /// A venda foi desfeita, mas a nota ainda vale na SEFAZ e nada mais está em curso para
    /// mudar isso — o cancelamento foi recusado (fora do prazo, em geral). Pede uma NFC-e de
    /// devolução ou a ajuda do contador.
    #[must_use]
    pub fn anulacao_pendente(&self) -> bool {
        self.anulada && self.estado == EstadoDocumento::Autorizada && self.pedido.is_none()
    }
}

/// Onde uma nota autorizada está em relação ao prazo de cancelamento (30 minutos para a
/// NFC-e, 24 horas para a NF-e). O `gestao-raiz` **bloqueia** o pedido fora do prazo; aqui ele
/// só avisa: algumas UFs aceitam fora do prazo (155), e quem decide é a SEFAZ — recusado (501),
/// a nota continua autorizada com o motivo e a saída é uma nota de devolução.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrazoDeCancelamento {
    /// O modelo da nota (o prazo dele).
    pub modelo: ModeloFiscal,
    /// Quanto tempo passou desde a autorização.
    pub decorrido_segundos: i64,
}

/// Faltando menos que isso, o aviso lembra que o pedido vai pela fila.
const POUCO_TEMPO_SEGUNDOS: i64 = 5 * 60;

impl PrazoDeCancelamento {
    /// O prazo do modelo, em segundos.
    #[must_use]
    pub const fn prazo_segundos(self) -> i64 {
        self.modelo.prazo_de_cancelamento_segundos()
    }

    /// Ainda dentro do prazo.
    #[must_use]
    pub const fn dentro(self) -> bool {
        self.decorrido_segundos <= self.prazo_segundos()
    }

    /// Quanto falta para o prazo acabar (zero, se acabou).
    #[must_use]
    pub const fn restante_segundos(self) -> i64 {
        let r = self.prazo_segundos() - self.decorrido_segundos;
        if r > 0 {
            r
        } else {
            0
        }
    }

    /// Há quanto tempo foi autorizada (`"12 min"`, `"2 h 05 min"`).
    #[must_use]
    pub fn ha(self) -> String {
        duracao(self.decorrido_segundos)
    }

    /// Quanto falta (`"18 min"`).
    #[must_use]
    pub fn falta(self) -> String {
        duracao(self.restante_segundos())
    }

    /// O prazo do modelo (`"30 min"`, `"24 h"`).
    #[must_use]
    pub fn prazo(self) -> String {
        duracao(self.prazo_segundos())
    }

    /// Se falta pouco (5 minutos ou menos) — o pedido vai pela fila, e sem internet ele espera.
    #[must_use]
    pub const fn falta_pouco(self) -> bool {
        self.dentro() && self.restante_segundos() <= POUCO_TEMPO_SEGUNDOS
    }

    /// O aviso curto, para uma etiqueta: "cancela por mais 18 min" / "fora do prazo".
    #[must_use]
    pub fn curto(self) -> String {
        if self.dentro() {
            format!("cancela por mais {}", duracao(self.restante_segundos()))
        } else {
            "fora do prazo de cancelamento".to_owned()
        }
    }

    /// O aviso inteiro, para quem vai pedir o cancelamento.
    #[must_use]
    pub fn aviso(self) -> String {
        let ha = duracao(self.decorrido_segundos);
        let prazo = duracao(self.prazo_segundos());
        if self.dentro() {
            let mut t = format!(
                "Autorizada há {ha} — dá para cancelar por mais {} (o prazo é de {prazo}).",
                duracao(self.restante_segundos())
            );
            if self.falta_pouco() {
                t.push_str(
                    " Falta pouco: o pedido vai pela fila e, sem internet, espera — o prazo \
                     continua correndo.",
                );
            }
            t
        } else {
            format!(
                "Autorizada há {ha} — passou o prazo de {prazo}. A SEFAZ pode recusar o \
                 cancelamento (algumas UFs aceitam fora do prazo); se recusar, a nota continua \
                 valendo e a saída é uma nota de devolução."
            )
        }
    }
}

/// `"menos de 1 min"`, `"18 min"`, `"2 h 05 min"`, `"3 dias"`.
fn duracao(segundos: i64) -> String {
    let minutos = segundos / 60;
    match minutos {
        m if m < 1 => "menos de 1 min".to_owned(),
        m if m < 60 => format!("{m} min"),
        m if m <= 24 * 60 => match m % 60 {
            0 => format!("{} h", m / 60),
            r => format!("{} h {r:02} min", m / 60),
        },
        m if m < 2 * 24 * 60 => "1 dia".to_owned(),
        m => format!("{} dias", m / (24 * 60)),
    }
}

/// O pedido que a anulação gera para um documento no estado `estado` — `None` quando não há
/// o que pedir agora: a incerta e a pendente já tentada esperam a fila resolver (emitir ou
/// conferir) e só então recebem o pedido; a denegada, a cancelada e a inutilizada já acabaram.
/// A pendente que **nunca** foi transmitida não saiu desta máquina: inutiliza-se o número.
#[must_use]
pub const fn pedido_da_anulacao(
    estado: EstadoDocumento,
    tentativas: u32,
) -> Option<PedidoDocumento> {
    match estado {
        EstadoDocumento::Autorizada => Some(PedidoDocumento::Cancelar),
        EstadoDocumento::Rejeitada => Some(PedidoDocumento::Inutilizar),
        EstadoDocumento::Pendente if tentativas == 0 => Some(PedidoDocumento::Inutilizar),
        _ => None,
    }
}

/// O prazo para a nota em contingência chegar à SEFAZ: 24 horas (o das UFs mais estritas; o
/// manual da NFC-e fala em "até o primeiro dia útil", e algumas UFs dão mais).
pub const PRAZO_DA_CONTINGENCIA_SEGUNDOS: i64 = 24 * 60 * 60;

/// O resumo da fila fiscal — a faixa de estado do PDV (`docs/10` §4).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumoFiscal {
    /// Na fila.
    pub pendentes: u32,
    /// Conferindo.
    pub incertas: u32,
    /// Em contingência, esperando a SEFAZ voltar.
    pub em_contingencia: u32,
    /// Desde quando (a mais antiga em contingência) — o prazo de 24 h corre daí.
    pub contingencia_desde: Option<Instante>,
    /// Rejeitadas (exigem correção).
    pub rejeitadas: u32,
    /// Autorizadas hoje.
    pub autorizadas_hoje: u32,
    /// Desde quando há documento esperando (o mais antigo na fila ou conferindo).
    pub esperando_desde: Option<Instante>,
    /// Notas fechadas com XML a buscar na SEFAZ, já na hora (a fila busca).
    pub xmls_a_buscar: u32,
    /// Cartas de correção esperando a fila.
    pub cartas_pendentes: u32,
    /// NFS-e esperando a fila (a emitir, a conferir, a cancelar).
    pub nfse_na_fila: u32,
}

impl ResumoFiscal {
    /// A frase da faixa de estado.
    #[must_use]
    pub fn frase(&self) -> String {
        if self.rejeitadas > 0 {
            format!(
                "{} {} correção",
                cardeal_kernel::contagem(self.rejeitadas, "nota rejeitada", "notas rejeitadas"),
                cardeal_kernel::pl(self.rejeitadas, "exige", "exigem")
            )
        } else if self.em_contingencia > 0 {
            format!(
                "{} em contingência — a SEFAZ está fora; a fila transmite quando ela \
                 voltar (prazo de 24 h)",
                cardeal_kernel::contagem(self.em_contingencia, "nota", "notas")
            )
        } else if self.pendentes + self.incertas > 0 {
            format!(
                "{} na fila — transmitindo",
                cardeal_kernel::contagem(self.pendentes + self.incertas, "nota", "notas")
            )
        } else {
            "Fiscal em dia".to_string()
        }
    }
}

/// O que aconteceu numa tentativa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Desfecho {
    /// A API respondeu (autorizando, rejeitando, ou sem resultado).
    Resposta(RetornoSefaz),
    /// A API não respondeu: tentar de novo depois.
    Indisponivel(String),
    /// Nem a conexão com a API se completou (o caixa sem internet): o pedido **com certeza** não
    /// saiu. Para o resto da fila é o mesmo que [`Self::Indisponivel`]; a NFC-e pendente vai em
    /// contingência, assinada no próprio Cardeal (ADR-0021).
    SemConexao(String),
    /// A API (ou a instalação) recusou o pedido: precisa de correção.
    Recusado(String),
}

/// O que gravar depois de uma tentativa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mudanca {
    /// O novo estado.
    pub estado: EstadoDocumento,
    /// A chave (`None` = apagar; só muda quando [`Self::trocar_chave`]).
    pub chave: Option<String>,
    /// Se a chave deve ser gravada (`chave`) ou mantida.
    pub trocar_chave: bool,
    /// O protocolo, quando autorizado.
    pub protocolo: Option<String>,
    /// O XML autorizado, quando veio.
    pub xml: Option<String>,
    /// O código para a tela.
    pub codigo: Option<String>,
    /// A mensagem para a tela.
    pub motivo: Option<String>,
    /// Quanto esperar até a próxima tentativa (segundos); 0 = já.
    pub espera_segundos: i64,
    /// O pedido (cancelar/inutilizar) foi resolvido — aceito ou recusado.
    pub limpar_pedido: bool,
    /// O protocolo do evento (cancelamento/inutilização) aceito.
    pub protocolo_evento: Option<String>,
    /// O XML do evento aceito (`procEventoNFe`, `procInutNFe`), quando o provedor devolve.
    pub xml_evento: Option<String>,
    /// A nota assinada que foi à SEFAZ, quando o desfecho ficou incerto — guardada até chegar o
    /// `nfeProc`, vai na consulta.
    pub xml_assinado: Option<String>,
    /// Buscar depois, na consulta da nota, o XML do cancelamento que não veio.
    pub buscar_xml: bool,
    /// Quando a nota entrou em contingência (o `dhCont`).
    pub contingencia_em: Option<Instante>,
}

/// Depois de tantas tentativas com erro do emissor (não de rede), a nota sai da fila como
/// rejeitada, com o motivo — um erro que se repete não se resolve sozinho.
pub const TENTATIVAS_COM_ERRO: u32 = 6;

/// A espera antes da próxima tentativa: 30 s, 1, 2, 4, 8 min... até 15 min.
#[must_use]
pub fn espera(tentativas: u32) -> i64 {
    (30_i64 << tentativas.min(5)).min(15 * 60)
}

fn chave_no_motivo(motivo: &str) -> Option<String> {
    let i = motivo.find("chNFe:")? + "chNFe:".len();
    let digitos: String = motivo[i..]
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    (digitos.len() == 44).then_some(digitos)
}

/// Decide o que fazer com o desfecho de uma tentativa sobre um documento `estado`
/// (`Pendente` emite; `Incerta` consulta).
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn decidir(estado: EstadoDocumento, tentativas: u32, desfecho: Desfecho) -> Mudanca {
    let base = |estado| Mudanca {
        estado,
        chave: None,
        trocar_chave: false,
        protocolo: None,
        xml: None,
        codigo: None,
        motivo: None,
        espera_segundos: 0,
        limpar_pedido: false,
        protocolo_evento: None,
        xml_evento: None,
        xml_assinado: None,
        buscar_xml: false,
        contingencia_em: None,
    };
    let r = match desfecho {
        Desfecho::Indisponivel(m) => {
            return Mudanca {
                motivo: Some(m),
                espera_segundos: espera(tentativas),
                ..base(estado)
            }
        }
        // O código marca que o pedido não saiu: a próxima tentativa sem rede pode ir em
        // contingência (`pede_contingencia`).
        Desfecho::SemConexao(m) => {
            return Mudanca {
                codigo: Some(CODIGO_SEM_CONEXAO.into()),
                motivo: Some(m),
                espera_segundos: espera(tentativas),
                ..base(estado)
            }
        }
        Desfecho::Recusado(m) => {
            return Mudanca {
                motivo: Some(m),
                ..base(EstadoDocumento::Rejeitada)
            }
        }
        Desfecho::Resposta(r) => r,
    };
    let motivo = Some(explicar(&r.codigo, &r.motivo));
    let codigo = Some(r.codigo.clone());
    // A nota assinada (quando a emissão a devolveu) fica guardada para a consulta.
    let incerta = |chave: Option<String>, espera_segundos| Mudanca {
        chave,
        trocar_chave: true,
        codigo: codigo.clone(),
        motivo: motivo.clone(),
        espera_segundos,
        xml_assinado: r.xml_assinado.clone(),
        ..base(EstadoDocumento::Incerta)
    };
    let final_ = |estado| Mudanca {
        chave: r.chave.clone(),
        trocar_chave: r.chave.is_some(),
        codigo: codigo.clone(),
        motivo: motivo.clone(),
        ..base(estado)
    };
    // SEFAZ fora — paralisada (108/109) ou o pedido não chegou a ela: como API fora do ar. (A
    // nota pendente vai em contingência antes de chegar aqui: `pede_contingencia`.)
    if r.sefaz_fora() {
        return Mudanca {
            codigo,
            motivo,
            espera_segundos: espera(tentativas),
            ..base(estado)
        };
    }
    if estado == EstadoDocumento::Incerta {
        return match r.situacao {
            // Cancelada: a consulta traz o protocolo da autorização, o XML do cancelamento e,
            // se foi com a nota assinada, o da nota.
            _ if matches!(r.codigo.as_str(), "101" | "151" | "155") => Mudanca {
                protocolo: r.protocolo.clone(),
                xml: r.xml.clone(),
                protocolo_evento: r.xml_cancelamento.as_deref().and_then(protocolo_no_evento),
                xml_evento: r.xml_cancelamento.clone(),
                ..final_(EstadoDocumento::Cancelada)
            },
            SituacaoRetorno::Autorizado => Mudanca {
                protocolo: r.protocolo.clone(),
                xml: r.xml.clone(),
                ..final_(EstadoDocumento::Autorizada)
            },
            // A nota em contingência não consta (a consulta veio de uma duplicidade): volta a
            // ser transmitida, com o mesmo XML.
            SituacaoRetorno::Rejeitado
                if r.codigo == "217" && r.chave.as_deref().is_some_and(chave_de_contingencia) =>
            {
                Mudanca {
                    codigo,
                    motivo,
                    ..base(EstadoDocumento::Contingencia)
                }
            }
            SituacaoRetorno::Rejeitado if r.codigo == "217" => Mudanca {
                // Não consta: a emissão anterior não chegou. Emite de novo, já.
                chave: None,
                trocar_chave: true,
                codigo,
                motivo,
                ..base(EstadoDocumento::Pendente)
            },
            SituacaoRetorno::Denegado => Mudanca {
                xml: r.xml.clone(),
                ..final_(EstadoDocumento::Denegada)
            },
            SituacaoRetorno::Processando | SituacaoRetorno::Erro => Mudanca {
                codigo,
                motivo,
                espera_segundos: espera(tentativas),
                ..base(EstadoDocumento::Incerta)
            },
            SituacaoRetorno::Rejeitado | SituacaoRetorno::Cancelado => {
                final_(EstadoDocumento::Rejeitada)
            }
        };
    }
    if estado == EstadoDocumento::Contingencia {
        return match r.situacao {
            SituacaoRetorno::Autorizado => Mudanca {
                protocolo: r.protocolo.clone(),
                xml: r.xml.clone(),
                ..final_(EstadoDocumento::Autorizada)
            },
            // A mesma chave já chegou (a resposta de uma transmissão anterior se perdeu):
            // consulta — com a nota assinada guardada, que vira o `nfeProc`.
            SituacaoRetorno::Rejeitado if r.codigo == "204" => Mudanca {
                trocar_chave: false,
                ..incerta(None, 0)
            },
            // Outra nota com o número (539): é ela que vale — conferir.
            SituacaoRetorno::Rejeitado if r.codigo == "539" => match chave_no_motivo(&r.motivo) {
                Some(chave) => incerta(Some(chave), 0),
                None => final_(EstadoDocumento::Rejeitada),
            },
            SituacaoRetorno::Rejeitado | SituacaoRetorno::Cancelado => {
                final_(EstadoDocumento::Rejeitada)
            }
            SituacaoRetorno::Denegado => Mudanca {
                xml: r.xml.clone(),
                ..final_(EstadoDocumento::Denegada)
            },
            // Sem resultado: o mesmo XML vai de novo depois (a chave não muda; sem limite de
            // tentativas — o prazo de 24 h aparece na tela).
            SituacaoRetorno::Processando | SituacaoRetorno::Erro => Mudanca {
                codigo,
                motivo,
                espera_segundos: espera(tentativas),
                ..base(EstadoDocumento::Contingencia)
            },
        };
    }
    match r.situacao {
        SituacaoRetorno::Autorizado => Mudanca {
            protocolo: r.protocolo.clone(),
            xml: r.xml.clone(),
            ..final_(EstadoDocumento::Autorizada)
        },
        // Duplicidade: o número já tem nota na SEFAZ — a da chave que veio no motivo (539) ou
        // a nossa (204). Conferir antes de qualquer coisa.
        SituacaoRetorno::Rejeitado if r.codigo == "539" => match chave_no_motivo(&r.motivo) {
            Some(chave) => incerta(Some(chave), 0),
            None => final_(EstadoDocumento::Rejeitada),
        },
        SituacaoRetorno::Rejeitado if r.codigo == "204" && r.chave.is_some() => {
            incerta(r.chave.clone(), 0)
        }
        SituacaoRetorno::Rejeitado | SituacaoRetorno::Cancelado => {
            final_(EstadoDocumento::Rejeitada)
        }
        SituacaoRetorno::Denegado => Mudanca {
            xml: r.xml.clone(),
            ..final_(EstadoDocumento::Denegada)
        },
        SituacaoRetorno::Erro if tentativas + 1 >= TENTATIVAS_COM_ERRO => Mudanca {
            motivo: Some(format!(
                "o emissor falhou {} vezes seguidas — {}",
                tentativas + 1,
                explicar(&r.codigo, &r.motivo)
            )),
            ..final_(EstadoDocumento::Rejeitada)
        },
        SituacaoRetorno::Processando | SituacaoRetorno::Erro => match r.chave.clone() {
            Some(chave) => incerta(Some(chave), espera(0)),
            None if r.situacao == SituacaoRetorno::Processando => Mudanca {
                codigo,
                motivo,
                espera_segundos: espera(tentativas),
                ..base(EstadoDocumento::Pendente)
            },
            None => final_(EstadoDocumento::Rejeitada),
        },
    }
}

/// O código gravado quando a tentativa morreu antes de conectar à API (o pedido não saiu).
pub const CODIGO_SEM_CONEXAO: &str = "SEMREDE";

/// Se a emissão de uma nota pendente pede a contingência: a nota **com certeza** não chegou à
/// SEFAZ e o número continua livre —
/// - a SEFAZ está fora (paralisada, ou o provedor diz que não enviou); ou
/// - nem a conexão com a API se completou (o caixa sem internet) **e** nenhuma tentativa
///   anterior ficou sem resposta: a que conectou e não respondeu (`codigo_anterior` vazio
///   depois de tentar) pode ter levado a nota à SEFAZ, e outra com o mesmo número em
///   contingência seria duplicidade. Essa espera a rede.
///
/// Quem assina é o próprio Cardeal (ADR-0021).
#[must_use]
pub fn pede_contingencia(
    estado: EstadoDocumento,
    tentativas: u32,
    codigo_anterior: Option<&str>,
    desfecho: &Desfecho,
) -> bool {
    estado == EstadoDocumento::Pendente
        && nenhuma_ficou_sem_resposta(tentativas, codigo_anterior)
        && match desfecho {
            Desfecho::Resposta(r) => r.sefaz_fora(),
            Desfecho::SemConexao(_) => true,
            Desfecho::Indisponivel(_) | Desfecho::Recusado(_) => false,
        }
}

/// Se a NF-e pendente vai à **SVC** (a contingência da NF-e): a autorizadora da UF está fora e
/// a nota com certeza não chegou a ela — e nenhuma tentativa anterior ficou sem resposta (a
/// mesma regra da contingência da NFC-e). A SVC precisa estar ativa (o status confere).
#[must_use]
pub fn pede_svc(
    estado: EstadoDocumento,
    tentativas: u32,
    codigo_anterior: Option<&str>,
    desfecho: &Desfecho,
) -> bool {
    estado == EstadoDocumento::Pendente
        && nenhuma_ficou_sem_resposta(tentativas, codigo_anterior)
        && matches!(desfecho, Desfecho::Resposta(r) if r.sefaz_fora())
}

/// A nota nunca foi tentada, ou toda tentativa anterior terminou com um código (resposta, ou
/// [`CODIGO_SEM_CONEXAO`]): nenhuma conectou e ficou sem resposta.
fn nenhuma_ficou_sem_resposta(tentativas: u32, codigo_anterior: Option<&str>) -> bool {
    tentativas == 0 || codigo_anterior.is_some_and(|c| !c.is_empty())
}

/// A recusa da SVC que diz só que ela não atende agora (113 em desativação, 114 desabilitada):
/// a nota não tem erro — espera a autorizadora da UF.
#[must_use]
pub fn svc_nao_atende(r: &cardeal_fiscal::RetornoSefaz) -> bool {
    matches!(r.codigo.as_str(), "113" | "114")
}

/// A justificativa da entrada em contingência (`xJust`, de 15 a 256 caracteres): o que a
/// SEFAZ (ou a falta dela) respondeu.
#[must_use]
pub fn justificativa_da_contingencia(r: &RetornoSefaz) -> String {
    let motivo = r.motivo.trim();
    let j = if motivo.is_empty() {
        format!("SEFAZ indisponível para autorização (código {})", r.codigo)
    } else {
        format!("SEFAZ indisponível para autorização: {motivo}")
    };
    j.chars().take(256).collect()
}

/// A nota assinada em contingência em `inicio`: o DANFCE já sai, e a fila a transmite quando
/// a SEFAZ voltar.
#[must_use]
pub fn em_contingencia(nota: NotaEmContingencia, r: &RetornoSefaz, inicio: Instante) -> Mudanca {
    Mudanca {
        estado: EstadoDocumento::Contingencia,
        chave: Some(nota.chave),
        trocar_chave: true,
        protocolo: None,
        xml: None,
        codigo: Some(r.codigo.clone()),
        motivo: Some(format!(
            "Emitida em contingência — {}. O cupom fiscal já vale (com o aviso); a fila transmite \
             quando a SEFAZ voltar, em até 24 h.",
            explicar(&r.codigo, &r.motivo)
        )),
        espera_segundos: espera(0),
        limpar_pedido: false,
        protocolo_evento: None,
        xml_evento: None,
        xml_assinado: Some(nota.xml),
        buscar_xml: false,
        contingencia_em: Some(inicio),
    }
}

/// Até quanto tempo depois da venda a nota sem resposta ganha uma substituta: o cliente ainda
/// está no balcão. Depois disso a consulta resolve sozinha, sem pressa.
pub const JANELA_DA_SUBSTITUICAO_SEGUNDOS: i64 = 15 * 60;

/// A justificativa do cancelamento por substituição (15 a 255 caracteres).
pub const JUSTIFICATIVA_DA_SUBSTITUICAO: &str =
    "NFC-e sem resposta da SEFAZ, substituida por outra emitida em contingencia";

/// Se a nota ganha uma substituta agora: estava `Incerta`, a consulta respondeu (a API está no
/// ar) mas sem resultado, a venda foi há pouco (`idade_segundos`, até
/// [`JANELA_DA_SUBSTITUICAO_SEGUNDOS`]) e ela ainda não tem substituta.
#[must_use]
pub fn pede_substituicao(
    antes: EstadoDocumento,
    depois: &Mudanca,
    api_respondeu: bool,
    idade_segundos: i64,
    ja_substituida: bool,
) -> bool {
    antes == EstadoDocumento::Incerta
        && depois.estado == EstadoDocumento::Incerta
        && api_respondeu
        && !ja_substituida
        && (0..=JANELA_DA_SUBSTITUICAO_SEGUNDOS).contains(&idade_segundos)
}

/// A nota substituída que a consulta não achou na SEFAZ não é emitida de novo — a venda já saiu
/// na substituta: fica rejeitada, e o número vai ser inutilizado.
#[must_use]
pub fn nao_reemitir(m: Mudanca) -> Mudanca {
    if m.estado != EstadoDocumento::Pendente {
        return m;
    }
    Mudanca {
        estado: EstadoDocumento::Rejeitada,
        motivo: Some(
            "Não chegou à SEFAZ — a venda saiu na NFC-e substituta, e este número vai ser \
             inutilizado"
                .into(),
        ),
        espera_segundos: 0,
        ..m
    }
}

/// O pedido que a nota substituída recebe quando o destino dela se resolve: autorizada, o
/// cancelamento por substituição; rejeitada (ou não achada), a inutilização do número.
#[must_use]
pub const fn pedido_da_substituida(estado: EstadoDocumento) -> Option<PedidoDocumento> {
    match estado {
        EstadoDocumento::Autorizada => Some(PedidoDocumento::CancelarPorSubstituicao),
        EstadoDocumento::Rejeitada => Some(PedidoDocumento::Inutilizar),
        _ => None,
    }
}

/// Esperar, sem mudar o estado, com o motivo (o pedido que depende de outra nota).
#[must_use]
pub fn esperar(estado: EstadoDocumento, tentativas: u32, motivo: &str) -> Mudanca {
    Mudanca {
        estado,
        chave: None,
        trocar_chave: false,
        protocolo: None,
        xml: None,
        codigo: None,
        motivo: Some(motivo.to_owned()),
        espera_segundos: espera(tentativas),
        limpar_pedido: false,
        protocolo_evento: None,
        xml_evento: None,
        xml_assinado: None,
        buscar_xml: false,
        contingencia_em: None,
    }
}

/// Decide o que fazer com o desfecho de um pedido (cancelar uma autorizada, inutilizar o
/// número de uma rejeitada). Aceito, o documento muda de estado; recusado, volta ao que era,
/// sem o pedido e com o motivo; sem resposta, o pedido espera a próxima rodada.
#[must_use]
pub fn decidir_evento(
    pedido: PedidoDocumento,
    estado: EstadoDocumento,
    tentativas: u32,
    desfecho: Desfecho,
) -> Mudanca {
    let base = Mudanca {
        estado,
        chave: None,
        trocar_chave: false,
        protocolo: None,
        xml: None,
        codigo: None,
        motivo: None,
        espera_segundos: 0,
        limpar_pedido: false,
        protocolo_evento: None,
        xml_evento: None,
        xml_assinado: None,
        buscar_xml: false,
        contingencia_em: None,
    };
    let (aceito, ja_feito, nome) = match pedido {
        PedidoDocumento::Cancelar => (
            EstadoDocumento::Cancelada,
            &["573", "218"][..],
            "O cancelamento",
        ),
        PedidoDocumento::CancelarPorSubstituicao => (
            EstadoDocumento::Cancelada,
            &["573", "218"][..],
            "O cancelamento por substituição",
        ),
        PedidoDocumento::Inutilizar => (
            EstadoDocumento::Inutilizada,
            &["563", "206", "256"][..],
            "A inutilização",
        ),
    };
    let r = match desfecho {
        Desfecho::Indisponivel(m) | Desfecho::SemConexao(m) => {
            return Mudanca {
                motivo: Some(m),
                espera_segundos: espera(tentativas),
                ..base
            }
        }
        Desfecho::Recusado(m) => {
            return Mudanca {
                motivo: Some(format!("{nome} não foi aceito: {m}")),
                limpar_pedido: true,
                ..base
            }
        }
        Desfecho::Resposta(r) => r,
    };
    let codigo = Some(r.codigo.clone());
    match r.situacao {
        SituacaoRetorno::Autorizado => {
            let xml_evento = r.xml.clone().filter(|x| !x.is_empty());
            Mudanca {
                estado: aceito,
                codigo,
                motivo: Some(explicar(&r.codigo, &r.motivo)),
                limpar_pedido: true,
                protocolo_evento: r.protocolo.clone().filter(|p| !p.is_empty()),
                // Sem o XML (provedor antigo): a consulta da nota cancelada o traz.
                buscar_xml: xml_evento.is_none() && pedido != PedidoDocumento::Inutilizar,
                xml_evento,
                ..base
            }
        }
        // Já feito (a resposta do primeiro pedido se perdeu): o XML do cancelamento vem da
        // consulta da nota; o da inutilização não tem consulta que o devolva.
        SituacaoRetorno::Rejeitado if ja_feito.contains(&r.codigo.as_str()) => Mudanca {
            estado: aceito,
            codigo,
            motivo: Some(explicar(&r.codigo, &r.motivo)),
            limpar_pedido: true,
            buscar_xml: pedido != PedidoDocumento::Inutilizar,
            ..base
        },
        SituacaoRetorno::Rejeitado | SituacaoRetorno::Denegado | SituacaoRetorno::Cancelado => {
            Mudanca {
                codigo,
                motivo: Some(format!(
                    "{nome} não foi aceito — {}",
                    explicar(&r.codigo, &r.motivo)
                )),
                limpar_pedido: true,
                ..base
            }
        }
        SituacaoRetorno::Processando | SituacaoRetorno::Erro => Mudanca {
            codigo,
            motivo: Some(explicar(&r.codigo, &r.motivo)),
            espera_segundos: espera(tentativas),
            ..base
        },
    }
}

/// O protocolo do evento dentro do `procEventoNFe` — o `nProt` do `retEvento`.
#[must_use]
pub fn protocolo_no_evento(xml: &str) -> Option<String> {
    let ret = &xml[xml.find("<retEvento")?..];
    let i = ret.find("<nProt>")? + "<nProt>".len();
    let fim = ret[i..].find('<')?;
    Some(ret[i..i + fim].trim().to_owned()).filter(|p| !p.is_empty())
}

/// Quantas vezes a busca de um XML tenta, quando a SEFAZ responde com erro (a API fora do ar
/// não conta) — depois desiste, até ser pedida de novo (o pacote do contador pede).
pub const TENTATIVAS_DA_BUSCA: u32 = 3;

/// A espera depois de uma busca que a SEFAZ respondeu com erro (a API fora do ar espera menos).
const ESPERA_DA_BUSCA_COM_ERRO: i64 = 15 * 60;
const ESPERA_DA_BUSCA_SEM_API: i64 = 5 * 60;

/// O que fazer depois de buscar, na consulta da nota, os XMLs que faltam a um documento já
/// fechado (o cancelamento que não veio; a nota confirmada pela consulta, com a nota assinada
/// guardada). A busca não muda o estado do documento: só guarda o que veio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Busca {
    /// Guardar o que veio (pode não ter vindo nada: a SEFAZ não tinha) e encerrar.
    Encerrar {
        /// O `nfeProc`.
        xml: Option<String>,
        /// O `procEventoNFe` do cancelamento.
        xml_evento: Option<String>,
        /// O protocolo do cancelamento (de dentro do XML dele).
        protocolo_evento: Option<String>,
    },
    /// Tentar de novo depois de `espera_segundos`; `gasta` conta como tentativa (a SEFAZ
    /// respondeu com erro — a API fora do ar não conta).
    TentarDeNovo {
        /// Segundos até a próxima.
        espera_segundos: i64,
        /// Se gasta uma das [`TENTATIVAS_DA_BUSCA`].
        gasta: bool,
    },
}

/// Decide o que fazer com a consulta feita para buscar XMLs.
#[must_use]
pub fn decidir_busca(desfecho: Desfecho) -> Busca {
    let r = match desfecho {
        Desfecho::Indisponivel(_) | Desfecho::SemConexao(_) => {
            return Busca::TentarDeNovo {
                espera_segundos: ESPERA_DA_BUSCA_SEM_API,
                gasta: false,
            }
        }
        Desfecho::Recusado(_) => {
            return Busca::Encerrar {
                xml: None,
                xml_evento: None,
                protocolo_evento: None,
            }
        }
        Desfecho::Resposta(r) => r,
    };
    let paralisada = matches!(r.codigo.as_str(), "108" | "109");
    if paralisada
        || matches!(
            r.situacao,
            SituacaoRetorno::Processando | SituacaoRetorno::Erro
        )
    {
        return Busca::TentarDeNovo {
            espera_segundos: ESPERA_DA_BUSCA_COM_ERRO,
            gasta: true,
        };
    }
    Busca::Encerrar {
        protocolo_evento: r.xml_cancelamento.as_deref().and_then(protocolo_no_evento),
        xml: r.xml,
        xml_evento: r.xml_cancelamento,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const CHAVE: &str = "43261011222333000181650010000000421100000001";

    fn r(situacao: SituacaoRetorno, codigo: &str, chave: Option<&str>) -> Desfecho {
        Desfecho::Resposta(RetornoSefaz {
            situacao,
            codigo: codigo.into(),
            motivo: format!("motivo {codigo}"),
            chave: chave.map(Into::into),
            protocolo: Some("143".into()),
            recebido_em: None,
            xml: Some("<nfeProc/>".into()),
            xml_assinado: None,
            xml_cancelamento: None,
            erros: vec![],
            nao_enviado: false,
        })
    }

    #[test]
    fn prazo_de_cancelamento_avisa_sem_bloquear() {
        let autorizado = Instante::de_micros(1_000_000_000_000);
        let mut d = DocumentoResumo {
            id: Id::novo(),
            modelo: ModeloFiscal::Nfce,
            serie: 1,
            numero: 42,
            ambiente: AmbienteFiscal::Homologacao,
            estado: EstadoDocumento::Autorizada,
            total: Dinheiro::reais(10),
            chave: None,
            protocolo: None,
            codigo: None,
            motivo: None,
            origem: Id::novo(),
            tentativas: 1,
            criado_em: autorizado,
            autorizado_em: Some(autorizado),
            pedido: None,
            anulada: false,
            contingencia_em: None,
            substitui: None,
            substituida_por: None,
        };
        let em = |d: &DocumentoResumo, min: i64| {
            d.prazo_de_cancelamento(autorizado.mais_segundos(min * 60))
        };
        let doze = em(&d, 12).unwrap();
        assert!(doze.dentro());
        assert_eq!(doze.restante_segundos(), 18 * 60);
        assert_eq!(doze.curto(), "cancela por mais 18 min");
        assert!(doze
            .aviso()
            .starts_with("Autorizada há 12 min — dá para cancelar por mais 18 min"));
        assert!(!doze.aviso().contains("Falta pouco"));
        assert!(em(&d, 27).unwrap().aviso().contains("Falta pouco"));
        let fora = em(&d, 125).unwrap();
        assert!(!fora.dentro());
        assert_eq!(fora.restante_segundos(), 0);
        assert!(fora
            .aviso()
            .starts_with("Autorizada há 2 h 05 min — passou o prazo de 30 min"));
        // A NF-e tem 24 horas.
        d.modelo = ModeloFiscal::Nfe;
        assert!(em(&d, 125).unwrap().dentro());
        assert!(em(&d, 25 * 60)
            .unwrap()
            .aviso()
            .contains("passou o prazo de 24 h"));
        // Só a autorizada tem prazo.
        d.estado = EstadoDocumento::Cancelada;
        assert!(em(&d, 1).is_none());
        assert_eq!(duracao(30), "menos de 1 min");
        assert_eq!(duracao(3 * 24 * 3600), "3 dias");
    }

    use EstadoDocumento::{Autorizada, Cancelada, Denegada, Incerta, Pendente, Rejeitada};
    use SituacaoRetorno::{Autorizado, Cancelado, Denegado, Erro, Processando, Rejeitado};

    #[test]
    fn emissao_autoriza_rejeita_e_denega() {
        let m = decidir(Pendente, 0, r(Autorizado, "100", Some(CHAVE)));
        assert_eq!(m.estado, Autorizada);
        assert_eq!(m.chave.as_deref(), Some(CHAVE));
        assert_eq!(m.xml.as_deref(), Some("<nfeProc/>"));
        assert_eq!(
            decidir(Pendente, 0, r(Rejeitado, "778", None)).estado,
            Rejeitada
        );
        assert_eq!(
            decidir(Pendente, 0, r(Denegado, "302", Some(CHAVE))).estado,
            Denegada
        );
        assert_eq!(
            decidir(Pendente, 0, r(Cancelado, "101", None)).estado,
            Rejeitada
        );
    }

    #[test]
    fn resposta_sem_resultado_vira_incerta_e_nunca_reemite_as_cegas() {
        let m = decidir(Pendente, 0, r(Processando, "TIMEOUT", Some(CHAVE)));
        assert_eq!((m.estado, m.chave.as_deref()), (Incerta, Some(CHAVE)));
        assert_eq!(m.espera_segundos, 30);
        assert_eq!(
            decidir(Pendente, 0, r(Erro, "ERR", Some(CHAVE))).estado,
            Incerta
        );
        // Erro que se repete: sai da fila como rejeitada (não gira para sempre).
        let cansou = decidir(
            Pendente,
            TENTATIVAS_COM_ERRO - 1,
            r(Erro, "ERR", Some(CHAVE)),
        );
        assert_eq!(cansou.estado, Rejeitada);
        assert!(cansou.motivo.unwrap().contains("6 vezes"));
        // Erro sem chave: falhou antes de enviar — precisa de atenção.
        assert_eq!(decidir(Pendente, 0, r(Erro, "ERR", None)).estado, Rejeitada);
        // Processando sem chave: continua na fila.
        assert_eq!(
            decidir(Pendente, 2, r(Processando, "105", None)).estado,
            Pendente
        );
    }

    #[test]
    fn duplicidade_passa_a_conferir_a_chave_que_ja_existe() {
        let desfecho = Desfecho::Resposta(RetornoSefaz {
            situacao: Rejeitado,
            codigo: "539".into(),
            motivo: format!("Rejeição: Duplicidade de NF-e com diferença na Chave de Acesso [chNFe: {CHAVE}][nRec:1]"),
            chave: Some("9".repeat(44)),
            protocolo: None,
            recebido_em: None,
            xml: None,
            xml_assinado: None,
            xml_cancelamento: None,
            erros: vec![],
            nao_enviado: false,
        });
        let m = decidir(Pendente, 0, desfecho);
        assert_eq!(m.estado, Incerta);
        assert_eq!(m.chave.as_deref(), Some(CHAVE));
        assert_eq!(m.espera_segundos, 0);
        // 539 sem a chave no motivo: não há o que conferir.
        assert_eq!(
            decidir(Pendente, 0, r(Rejeitado, "539", None)).estado,
            Rejeitada
        );
        assert_eq!(
            decidir(Pendente, 0, r(Rejeitado, "204", Some(CHAVE))).estado,
            Incerta
        );
    }

    #[test]
    fn consulta_resolve_a_incerta() {
        let m = decidir(Incerta, 1, r(Autorizado, "100", Some(CHAVE)));
        assert_eq!(m.estado, Autorizada);
        assert_eq!(m.protocolo.as_deref(), Some("143"));
        let nao_consta = decidir(Incerta, 1, r(Rejeitado, "217", Some(CHAVE)));
        assert_eq!(nao_consta.estado, Pendente);
        assert!(nao_consta.trocar_chave && nao_consta.chave.is_none());
        assert_eq!(nao_consta.espera_segundos, 0);
        // O sefaz-api devolve "autorizado" para o 101 da consulta: é cancelada.
        assert_eq!(
            decidir(Incerta, 1, r(Autorizado, "101", Some(CHAVE))).estado,
            Cancelada
        );
        let ainda = decidir(Incerta, 3, r(Erro, "ERR", None));
        assert_eq!((ainda.estado, ainda.espera_segundos), (Incerta, 240));
        assert_eq!(
            decidir(Incerta, 1, r(Denegado, "301", Some(CHAVE))).estado,
            Denegada
        );
    }

    #[test]
    fn fora_do_ar_espera_e_recusa_pede_correcao() {
        let m = decidir(Pendente, 4, Desfecho::Indisponivel("sem internet".into()));
        assert_eq!((m.estado, m.espera_segundos), (Pendente, 480));
        assert_eq!(espera(10), 900);
        let m = decidir(Incerta, 0, Desfecho::Indisponivel("x".into()));
        assert_eq!(m.estado, Incerta);
        let m = decidir(
            Pendente,
            0,
            Desfecho::Recusado("CNPJ do certificado".into()),
        );
        assert_eq!(m.estado, Rejeitada);
        // SEFAZ paralisada: como fora do ar.
        let m = decidir(Pendente, 1, r(Rejeitado, "108", None));
        assert_eq!((m.estado, m.espera_segundos), (Pendente, 60));
    }

    #[test]
    fn cancelamento_e_inutilizacao() {
        use PedidoDocumento::{Cancelar, Inutilizar};
        let m = decidir_evento(Cancelar, Autorizada, 0, r(Autorizado, "135", Some(CHAVE)));
        assert_eq!((m.estado, m.limpar_pedido), (Cancelada, true));
        assert_eq!(m.protocolo_evento.as_deref(), Some("143"));
        // O XML do evento vem junto, para guardar (aqui o `r` de teste traz um).
        assert_eq!(m.xml_evento.as_deref(), Some("<nfeProc/>"));
        assert!(m.xml.is_none(), "o XML da nota não muda no cancelamento");
        // Já cancelada antes (duplicidade de evento): está cancelada.
        assert_eq!(
            decidir_evento(Cancelar, Autorizada, 0, r(Rejeitado, "573", None)).estado,
            Cancelada
        );
        // Fora do prazo: continua autorizada, sem o pedido, com o motivo.
        let prazo = decidir_evento(Cancelar, Autorizada, 0, r(Rejeitado, "501", None));
        assert_eq!((prazo.estado, prazo.limpar_pedido), (Autorizada, true));
        assert!(prazo
            .motivo
            .unwrap()
            .starts_with("O cancelamento não foi aceito"));
        // Sem resposta: o pedido espera.
        let fora = decidir_evento(Cancelar, Autorizada, 2, Desfecho::Indisponivel("x".into()));
        assert_eq!(
            (fora.estado, fora.limpar_pedido, fora.espera_segundos),
            (Autorizada, false, 120)
        );

        let m = decidir_evento(Inutilizar, Rejeitada, 0, r(Autorizado, "102", None));
        assert_eq!(
            (m.estado, m.limpar_pedido),
            (EstadoDocumento::Inutilizada, true)
        );
        assert_eq!(
            decidir_evento(Inutilizar, Rejeitada, 0, r(Rejeitado, "563", None)).estado,
            EstadoDocumento::Inutilizada
        );
        let recusada = decidir_evento(Inutilizar, Rejeitada, 0, r(Rejeitado, "241", None));
        assert_eq!((recusada.estado, recusada.limpar_pedido), (Rejeitada, true));
    }

    #[test]
    fn a_anulacao_pede_conforme_o_estado() {
        use PedidoDocumento::{Cancelar, Inutilizar};
        assert_eq!(pedido_da_anulacao(Autorizada, 3), Some(Cancelar));
        assert_eq!(pedido_da_anulacao(Rejeitada, 1), Some(Inutilizar));
        assert_eq!(pedido_da_anulacao(Pendente, 0), Some(Inutilizar));
        // Já tentada: pode ter chegado à SEFAZ sem resposta — a fila emite (a duplicidade
        // revela a chave) e só então cancela.
        assert_eq!(pedido_da_anulacao(Pendente, 1), None);
        assert_eq!(pedido_da_anulacao(Incerta, 0), None);
        assert_eq!(pedido_da_anulacao(Denegada, 0), None);
        assert_eq!(pedido_da_anulacao(Cancelada, 0), None);
    }

    fn fora(codigo: &str, nao_enviado: bool) -> Desfecho {
        Desfecho::Resposta(RetornoSefaz {
            situacao: SituacaoRetorno::Erro,
            codigo: codigo.into(),
            motivo: "Erro de conexão com SEFAZ: connect ETIMEDOUT".into(),
            chave: None,
            protocolo: None,
            recebido_em: None,
            xml: None,
            xml_assinado: None,
            xml_cancelamento: None,
            erros: vec![],
            nao_enviado,
        })
    }

    const CHAVE_9: &str = "43261011222333000181650010000000429100000001";

    #[test]
    fn so_a_nota_que_nao_chegou_a_sefaz_vai_em_contingencia() {
        use EstadoDocumento::{Incerta, Pendente};
        assert!(pede_contingencia(Pendente, 0, None, &fora("ERR", true)));
        assert!(pede_contingencia(Pendente, 0, None, &fora("108", false)));
        // Pode ter chegado (timeout depois do envio): consulta, não contingência.
        assert!(!pede_contingencia(Pendente, 0, None, &fora("ERR", false)));
        // A API que conectou e não respondeu: pode ter levado a nota — espera; e a incerta, nunca.
        assert!(!pede_contingencia(
            Pendente,
            0,
            None,
            &Desfecho::Indisponivel("x".into())
        ));
        assert!(!pede_contingencia(Incerta, 0, None, &fora("ERR", true)));

        // Sem conexão com a API (o caixa sem internet): o pedido não saiu — contingência local.
        let sem = Desfecho::SemConexao("sem internet".into());
        assert!(pede_contingencia(Pendente, 0, None, &sem));
        assert!(
            pede_contingencia(Pendente, 3, Some(CODIGO_SEM_CONEXAO), &sem),
            "as tentativas anteriores também não saíram"
        );
        assert!(
            pede_contingencia(Pendente, 1, Some("217"), &sem),
            "a SEFAZ disse que não tem"
        );
        assert!(
            !pede_contingencia(Pendente, 2, None, &sem),
            "uma tentativa anterior conectou e ficou sem resposta: pode ter chegado"
        );
        assert!(!pede_contingencia(Incerta, 0, None, &sem));
        // A regra da tentativa anterior vale também com a SEFAZ fora.
        assert!(!pede_contingencia(Pendente, 2, None, &fora("ERR", true)));

        // A NF-e: a SVC, com a mesma regra — e sem conexão não há SVC a alcançar.
        assert!(pede_svc(Pendente, 0, None, &fora("108", false)));
        assert!(!pede_svc(Pendente, 2, None, &fora("108", false)));
        assert!(!pede_svc(Pendente, 0, None, &sem));
        assert!(!pede_svc(Pendente, 0, None, &fora("ERR", false)));
        // A espera sem conexão grava o código que diz que o pedido não saiu.
        let m = decidir(Pendente, 0, sem);
        assert_eq!(m.estado, Pendente);
        assert_eq!(m.codigo.as_deref(), Some(CODIGO_SEM_CONEXAO));
        // A pendente que não foi em contingência (a assinatura falhou) espera, sem virar
        // rejeitada — e sem gastar as tentativas de erro.
        let m = decidir(Pendente, TENTATIVAS_COM_ERRO, fora("ERR", true));
        assert_eq!(m.estado, Pendente);
        assert!(m.espera_segundos > 0);
    }

    #[test]
    fn a_nota_em_contingencia_guarda_o_xml_e_a_chave_e_tem_prazo() {
        let Desfecho::Resposta(r) = fora("ERR", true) else {
            unreachable!()
        };
        let j = justificativa_da_contingencia(&r);
        assert_eq!(
            j,
            "SEFAZ indisponível para autorização: Erro de conexão com SEFAZ: connect ETIMEDOUT"
        );
        assert!((15..=256).contains(&j.chars().count()));
        let inicio = Instante::de_micros(1_000_000_000_000);
        let m = em_contingencia(
            NotaEmContingencia {
                chave: CHAVE_9.into(),
                xml: "<NFe/>".into(),
            },
            &r,
            inicio,
        );
        assert_eq!(m.estado, EstadoDocumento::Contingencia);
        assert_eq!((m.chave.as_deref(), m.trocar_chave), (Some(CHAVE_9), true));
        assert_eq!(m.xml_assinado.as_deref(), Some("<NFe/>"));
        assert_eq!(m.contingencia_em, Some(inicio));
        assert!(m.motivo.unwrap().starts_with("Emitida em contingência"));
        assert!(chave_de_contingencia(CHAVE_9) && !chave_de_contingencia(CHAVE));
    }

    #[test]
    fn a_transmissao_da_contingencia() {
        use EstadoDocumento::{Autorizada, Contingencia, Incerta, Pendente, Rejeitada};
        let autorizada = decidir(
            Contingencia,
            3,
            r(SituacaoRetorno::Autorizado, "100", Some(CHAVE_9)),
        );
        assert_eq!(autorizada.estado, Autorizada);
        assert_eq!(autorizada.xml.as_deref(), Some("<nfeProc/>"));
        // A SEFAZ ainda fora, ou sem resultado: espera, sem limite de tentativas.
        for d in [fora("ERR", true), fora("109", false), fora("ERR", false)] {
            let m = decidir(Contingencia, 40, d);
            assert_eq!(m.estado, Contingencia);
            assert!(!m.trocar_chave);
            assert_eq!(m.espera_segundos, 15 * 60);
        }
        // 204: a mesma chave já chegou — consulta, mantendo a chave e a nota assinada.
        let dup = decidir(
            Contingencia,
            1,
            r(SituacaoRetorno::Rejeitado, "204", Some(CHAVE_9)),
        );
        assert_eq!((dup.estado, dup.trocar_chave), (Incerta, false));
        // A consulta dela que não acha a nota devolve à contingência, não à emissão normal.
        let volta = decidir(
            Incerta,
            2,
            r(SituacaoRetorno::Rejeitado, "217", Some(CHAVE_9)),
        );
        assert_eq!((volta.estado, volta.trocar_chave), (Contingencia, false));
        let normal = decidir(
            Incerta,
            2,
            r(SituacaoRetorno::Rejeitado, "217", Some(CHAVE)),
        );
        assert_eq!(normal.estado, Pendente);
        // Rejeitada: corrigir e reenviar (em emissão normal).
        assert_eq!(
            decidir(Contingencia, 1, r(SituacaoRetorno::Rejeitado, "225", None)).estado,
            Rejeitada
        );
        // A anulação espera a contingência se resolver.
        assert_eq!(pedido_da_anulacao(Contingencia, 1), None);
    }

    #[test]
    fn a_substituicao_e_o_destino_da_substituida() {
        use EstadoDocumento::{Autorizada, Incerta, Pendente, Rejeitada};
        let sem_resultado = decidir(Incerta, 1, fora("ERR", true));
        assert_eq!(sem_resultado.estado, Incerta);
        // Sem resultado, com a API no ar, logo depois da venda, e uma vez só.
        assert!(pede_substituicao(Incerta, &sem_resultado, true, 90, false));
        assert!(!pede_substituicao(
            Incerta,
            &sem_resultado,
            false,
            90,
            false
        ));
        assert!(!pede_substituicao(
            Incerta,
            &sem_resultado,
            true,
            16 * 60,
            false
        ));
        assert!(!pede_substituicao(Incerta, &sem_resultado, true, 90, true));
        assert!(!pede_substituicao(
            Pendente,
            &sem_resultado,
            true,
            90,
            false
        ));
        let autorizada = decidir(
            Incerta,
            1,
            r(SituacaoRetorno::Autorizado, "100", Some(CHAVE)),
        );
        assert!(!pede_substituicao(Incerta, &autorizada, true, 90, false));
        // Não achada na SEFAZ: não volta a ser emitida — vira rejeitada, para inutilizar.
        let nao_consta = decidir(
            Incerta,
            1,
            r(SituacaoRetorno::Rejeitado, "217", Some(CHAVE)),
        );
        assert_eq!(nao_consta.estado, Pendente);
        let m = nao_reemitir(nao_consta);
        assert_eq!(m.estado, Rejeitada);
        assert!(m.motivo.unwrap().contains("inutilizado"));
        assert_eq!(nao_reemitir(autorizada.clone()).estado, Autorizada);
        assert_eq!(
            pedido_da_substituida(Autorizada),
            Some(PedidoDocumento::CancelarPorSubstituicao)
        );
        assert_eq!(
            pedido_da_substituida(Rejeitada),
            Some(PedidoDocumento::Inutilizar)
        );
        assert_eq!(pedido_da_substituida(Incerta), None);
        assert!((15..=255).contains(&JUSTIFICATIVA_DA_SUBSTITUICAO.chars().count()));
        // O cancelamento por substituição aceito: cancelada; sem o XML, busca na consulta.
        let mut aceito = resposta(SituacaoRetorno::Autorizado, "135");
        aceito.xml = None;
        let c = decidir_evento(
            PedidoDocumento::CancelarPorSubstituicao,
            Autorizada,
            0,
            Desfecho::Resposta(aceito),
        );
        assert_eq!(c.estado, EstadoDocumento::Cancelada);
        assert!(c.limpar_pedido && c.buscar_xml);
        assert_eq!(
            PedidoDocumento::de_str(PedidoDocumento::CancelarPorSubstituicao.como_str()),
            Some(PedidoDocumento::CancelarPorSubstituicao)
        );
    }

    #[test]
    fn frase_da_faixa() {
        let mut r = ResumoFiscal::default();
        assert_eq!(r.frase(), "Fiscal em dia");
        r.pendentes = 2;
        r.incertas = 1;
        assert!(r.frase().starts_with("3 notas na fila"));
        r.em_contingencia = 2;
        assert!(r.frase().starts_with("2 notas em contingência"));
        r.rejeitadas = 1;
        assert!(r.frase().contains("rejeitada"));
    }

    fn resposta(situacao: SituacaoRetorno, codigo: &str) -> RetornoSefaz {
        let Desfecho::Resposta(mut r) = r(situacao, codigo, Some(CHAVE)) else {
            unreachable!()
        };
        r.xml = None;
        r
    }

    const EVENTO: &str =
        "<procEventoNFe><evento><infEvento><nProt>NAO</nProt></infEvento></evento>\
                          <retEvento><infEvento><cStat>135</cStat><nProt>135260000000777</nProt>\
                          </infEvento></retEvento></procEventoNFe>";

    #[test]
    fn a_emissao_incerta_guarda_a_nota_assinada_para_a_consulta() {
        let mut r = resposta(Erro, "ERR");
        r.xml_assinado = Some("<NFe/>".into());
        let m = decidir(Pendente, 0, Desfecho::Resposta(r));
        assert_eq!(m.estado, Incerta);
        assert_eq!(m.xml_assinado.as_deref(), Some("<NFe/>"));
        // A consulta com ela devolve o nfeProc, que fica.
        let mut c = resposta(Autorizado, "100");
        c.xml = Some("<nfeProc/>".into());
        let m = decidir(Incerta, 1, Desfecho::Resposta(c));
        assert_eq!(m.estado, Autorizada);
        assert_eq!(m.xml.as_deref(), Some("<nfeProc/>"));
        // A denegada também guarda o XML (o da denegação).
        let mut d = resposta(Denegado, "302");
        d.xml = Some("<nfeProc>denegada</nfeProc>".into());
        assert_eq!(
            decidir(Pendente, 0, Desfecho::Resposta(d)).xml.as_deref(),
            Some("<nfeProc>denegada</nfeProc>")
        );
    }

    #[test]
    fn a_consulta_da_cancelada_traz_o_cancelamento() {
        let mut c = resposta(Cancelado, "101");
        c.xml_cancelamento = Some(EVENTO.into());
        let m = decidir(Incerta, 1, Desfecho::Resposta(c));
        assert_eq!(m.estado, Cancelada);
        assert_eq!(m.protocolo.as_deref(), Some("143"));
        assert_eq!(m.xml_evento.as_deref(), Some(EVENTO));
        assert_eq!(m.protocolo_evento.as_deref(), Some("135260000000777"));
        assert_eq!(protocolo_no_evento("<procEventoNFe/>"), None);
    }

    #[test]
    fn cancelamento_sem_o_xml_vai_buscar_na_consulta() {
        use PedidoDocumento::{Cancelar, Inutilizar};
        // Aceito com o XML: nada a buscar.
        let mut com = resposta(Autorizado, "135");
        com.xml = Some(EVENTO.into());
        assert!(!decidir_evento(Cancelar, Autorizada, 0, Desfecho::Resposta(com)).buscar_xml);
        // Aceito sem o XML (provedor antigo) ou já registrado (573): busca.
        let sem = decidir_evento(
            Cancelar,
            Autorizada,
            0,
            Desfecho::Resposta(resposta(Autorizado, "135")),
        );
        assert!(sem.buscar_xml && sem.xml_evento.is_none());
        let ja = decidir_evento(
            Cancelar,
            Autorizada,
            0,
            Desfecho::Resposta(resposta(Rejeitado, "573")),
        );
        assert_eq!(ja.estado, Cancelada);
        assert!(ja.buscar_xml);
        // A inutilização não tem consulta que devolva o XML.
        let inut = decidir_evento(
            Inutilizar,
            Rejeitada,
            0,
            Desfecho::Resposta(resposta(Rejeitado, "563")),
        );
        assert_eq!(inut.estado, EstadoDocumento::Inutilizada);
        assert!(!inut.buscar_xml);
    }

    #[test]
    fn a_busca_guarda_o_que_veio_e_insiste_pouco() {
        let mut c = resposta(Cancelado, "101");
        c.xml = Some("<nfeProc/>".into());
        c.xml_cancelamento = Some(EVENTO.into());
        assert_eq!(
            decidir_busca(Desfecho::Resposta(c)),
            Busca::Encerrar {
                xml: Some("<nfeProc/>".into()),
                xml_evento: Some(EVENTO.into()),
                protocolo_evento: Some("135260000000777".into()),
            }
        );
        // A SEFAZ não tinha: encerra sem nada (o pacote diz o que falta).
        assert_eq!(
            decidir_busca(Desfecho::Resposta(resposta(Autorizado, "100"))),
            Busca::Encerrar {
                xml: None,
                xml_evento: None,
                protocolo_evento: None
            }
        );
        // API fora do ar não gasta tentativa; erro da SEFAZ gasta.
        assert!(matches!(
            decidir_busca(Desfecho::Indisponivel("fora".into())),
            Busca::TentarDeNovo { gasta: false, .. }
        ));
        assert!(matches!(
            decidir_busca(Desfecho::Resposta(resposta(Erro, "ERR"))),
            Busca::TentarDeNovo { gasta: true, .. }
        ));
        assert!(matches!(
            decidir_busca(Desfecho::Resposta(resposta(Rejeitado, "108"))),
            Busca::TentarDeNovo { gasta: true, .. }
        ));
    }
}
