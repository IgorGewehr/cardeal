//! **Manifestação conclusiva** das notas de compra — o destinatário diz à SEFAZ o que aconteceu
//! com a NF-e emitida contra o seu CNPJ (o Ambiente Nacional, eventos 210200/210220/210240):
//!
//! - **Confirmação da Operação** — a mercadoria chegou; encerra a nota do lado de quem compra;
//! - **Desconhecimento da Operação** — a empresa não fez essa compra (nota fria contra o CNPJ:
//!   protege de responder por ela);
//! - **Operação não Realizada** — a compra existiu mas não se concretizou (devolvida sem
//!   entrar, recusada na entrega), com a justificativa (15 a 255 caracteres).
//!
//! A Ciência (210210) continua sozinha na busca ([`crate::dfe`]). O pedido grava aqui (um
//! comando, sem rede) e a tarefa [`TAREFA_ENVIAR_MANIFESTACOES`] o leva à SEFAZ pelo
//! `sefaz-api` — como a fila das notas: sem resposta, tenta de novo; recusada, fica com o porquê.
//! Uma linha por (nota, tipo): o XML do evento registrado fica guardado para o contador.
//! O prazo da SEFAZ é de 180 dias da autorização; passado ele, a recusa (596) diz isso.

use cardeal_kernel::Instante;
use cardeal_modkit::{Comando, Consulta, Risco};
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use cardeal_kernel::{CodigoErro, Erro, Resultado};
#[cfg(feature = "sqlite")]
use cardeal_modkit::{ContextoTarefa, Ctx};
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::{params, Connection, OptionalExtension};

/// A tarefa que leva os pedidos de manifestação à SEFAZ.
pub const TAREFA_ENVIAR_MANIFESTACOES: &str = "compras.enviar_manifestacoes";

/// O prazo da SEFAZ para a manifestação conclusiva, em dias da autorização.
pub const PRAZO_DA_MANIFESTACAO_DIAS: i32 = 180;

/// A manifestação conclusiva.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ManifestacaoConclusiva {
    /// 210200 — a mercadoria chegou.
    Confirmacao,
    /// 210220 — a empresa não fez essa compra.
    Desconhecimento,
    /// 210240 — a compra não se concretizou (com justificativa).
    NaoRealizada,
}

impl ManifestacaoConclusiva {
    /// Para a tela.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::Confirmacao => "Confirmação da operação",
            Self::Desconhecimento => "Desconhecimento da operação",
            Self::NaoRealizada => "Operação não realizada",
        }
    }

    /// O evento no porto fiscal.
    #[cfg(feature = "sqlite")]
    #[must_use]
    pub const fn evento(self) -> cardeal_fiscal::Manifestacao {
        match self {
            Self::Confirmacao => cardeal_fiscal::Manifestacao::Confirmacao,
            Self::Desconhecimento => cardeal_fiscal::Manifestacao::Desconhecimento,
            Self::NaoRealizada => cardeal_fiscal::Manifestacao::NaoRealizada,
        }
    }

    #[cfg(feature = "sqlite")]
    const fn chave(self) -> &'static str {
        match self {
            Self::Confirmacao => "Confirmacao",
            Self::Desconhecimento => "Desconhecimento",
            Self::NaoRealizada => "NaoRealizada",
        }
    }

    #[cfg(feature = "sqlite")]
    fn de_chave(s: &str) -> Self {
        match s {
            "Desconhecimento" => Self::Desconhecimento,
            "NaoRealizada" => Self::NaoRealizada,
            _ => Self::Confirmacao,
        }
    }
}

/// Em que pé está o pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EstadoManifestacao {
    /// Gravado; a tarefa ainda não o levou (ou a SEFAZ não respondeu).
    Pendente,
    /// A SEFAZ registrou o evento.
    Registrada,
    /// A SEFAZ recusou — o motivo diz por quê.
    Recusada,
}

impl EstadoManifestacao {
    #[cfg(feature = "sqlite")]
    const fn chave(self) -> &'static str {
        match self {
            Self::Pendente => "Pendente",
            Self::Registrada => "Registrada",
            Self::Recusada => "Recusada",
        }
    }

    #[cfg(feature = "sqlite")]
    fn de_chave(s: &str) -> Self {
        match s {
            "Registrada" => Self::Registrada,
            "Recusada" => Self::Recusada,
            _ => Self::Pendente,
        }
    }
}

/// Um pedido de manifestação e o que a SEFAZ respondeu.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SituacaoDaManifestacao {
    /// A chave da nota.
    pub chave: String,
    /// O tipo.
    pub tipo: ManifestacaoConclusiva,
    /// O estado.
    pub estado: EstadoManifestacao,
    /// A justificativa (só na não realizada).
    pub justificativa: Option<String>,
    /// O porquê da recusa, ou o que aconteceu na última tentativa.
    pub motivo: Option<String>,
    /// O protocolo do evento registrado.
    pub protocolo: Option<String>,
    /// Quando foi pedida.
    pub pedida_em: Instante,
    /// Quando a SEFAZ registrou.
    pub registrada_em: Option<Instante>,
}

/// Pede a manifestação conclusiva de uma NF-e recebida.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestarNota {
    /// A chave de acesso (44 dígitos) da NF-e (modelo 55).
    pub chave: String,
    /// O tipo.
    pub tipo: ManifestacaoConclusiva,
    /// A justificativa — obrigatória na não realizada (15 a 255 caracteres).
    pub justificativa: Option<String>,
}

/// Valida a chave e a justificativa; devolve a justificativa aparada (só na não realizada).
///
/// # Errors
/// A chave não é de uma NF-e, ou a justificativa falta / está fora do tamanho.
#[cfg(feature = "sqlite")]
pub fn validar(
    chave: &str,
    tipo: ManifestacaoConclusiva,
    justificativa: Option<&str>,
) -> Result<Option<String>, String> {
    let ch = cardeal_fiscal::ChaveAcesso::nova(chave)
        .map_err(|_| "a chave de acesso precisa ter 44 dígitos".to_owned())?;
    if &ch.como_str()[20..22] != "55" {
        return Err("só a NF-e (modelo 55) recebe manifestação do destinatário".into());
    }
    if tipo != ManifestacaoConclusiva::NaoRealizada {
        return Ok(None);
    }
    let j = justificativa.map(str::trim).unwrap_or_default();
    let n = j.chars().count();
    if !(15..=255).contains(&n) {
        return Err("diga por que a operação não se realizou (de 15 a 255 caracteres)".to_owned());
    }
    Ok(Some(j.to_owned()))
}

impl Comando for ManifestarNota {
    type Saida = ();
    const PERMISSAO: &'static str = "compras.nota.manifestar";
    const RISCO: Risco = Risco::Medio;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        let justificativa = validar(&self.chave, self.tipo, self.justificativa.as_deref())
            .map_err(|m| Erro::novo(CodigoErro::REGRA_VIOLADA, m))?;
        let c = uow.conexao();
        let e = ctx.empresa.em_bytes();
        let ja: Option<String> = c
            .query_row(
                "SELECT estado FROM compras_manifestacao
                 WHERE empresa = ?1 AND chave = ?2 AND tipo = ?3",
                params![e.as_slice(), self.chave, self.tipo.chave()],
                |r| r.get(0),
            )
            .optional()
            .map_err(sqlite::falha)?;
        if ja.as_deref() == Some("Registrada") {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                format!(
                    "a {} desta nota já está registrada na SEFAZ",
                    self.tipo.rotulo().to_lowercase()
                ),
            ));
        }
        let ambiente = mod_fiscal::ambiente_da_empresa(c, ctx.empresa)?;
        c.execute(
            "INSERT INTO compras_manifestacao
               (empresa, chave, tipo, ambiente, justificativa, estado, pedida_em, pedida_por,
                tentativas, proxima_tentativa)
             VALUES (?1,?2,?3,?4,?5,'Pendente',?6,?7,0,0)
             ON CONFLICT (empresa, chave, tipo) DO UPDATE SET
               ambiente = excluded.ambiente, justificativa = excluded.justificativa,
               estado = 'Pendente', motivo = NULL, pedida_em = excluded.pedida_em,
               pedida_por = excluded.pedida_por, tentativas = 0, proxima_tentativa = 0",
            params![
                e.as_slice(),
                self.chave,
                self.tipo.chave(),
                sqlite::ambiente_str(ambiente),
                justificativa,
                ctx.agora.em_micros(),
                ctx.usuario.em_bytes().as_slice(),
            ],
        )
        .map_err(sqlite::falha)?;
        Ok(())
    }
}

/// As manifestações pedidas para uma nota, da mais recente para a mais antiga.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestacoesDaNota {
    /// A chave da nota.
    pub chave: String,
}

impl Consulta for ManifestacoesDaNota {
    type Saida = Vec<SituacaoDaManifestacao>;
    const PERMISSAO: &'static str = "compras.entrada.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, c: &Connection) -> Resultado<Self::Saida> {
        sqlite::da_nota(c, ctx.empresa, &self.chave)
    }
}

/// Se há pedido esperando a vez — a vigia do desktop dispara a tarefa quando há.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct HaManifestacaoParaEnviar;

impl Consulta for HaManifestacaoParaEnviar {
    type Saida = bool;
    const PERMISSAO: &'static str = "compras.nota.manifestar";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, c: &Connection) -> Resultado<bool> {
        c.query_row(
            "SELECT EXISTS (SELECT 1 FROM compras_manifestacao
                            WHERE empresa = ?1 AND estado = 'Pendente' AND proxima_tentativa <= ?2)",
            params![ctx.empresa.em_bytes().as_slice(), ctx.agora.em_micros()],
            |r| r.get(0),
        )
        .map_err(sqlite::falha)
    }
}

#[cfg(feature = "sqlite")]
pub(crate) mod sqlite {
    use super::{
        params, CodigoErro, Connection, ContextoTarefa, Erro, EstadoManifestacao, Instante,
        ManifestacaoConclusiva, Resultado, SituacaoDaManifestacao,
    };
    use cardeal_fiscal::{AmbienteFiscal, ChaveAcesso, SituacaoRetorno};
    use cardeal_kernel::{Cnpj, Id};

    /// Pedidos por rodada.
    const POR_RODADA: i64 = 20;
    /// Sem resposta: tenta de novo depois disso.
    const ESPERA_SEM_RESPOSTA: i64 = 5 * 60 * 1_000_000;

    #[allow(clippy::needless_pass_by_value)]
    pub(super) fn falha(e: rusqlite::Error) -> Erro {
        Erro::novo(CodigoErro::FALHA_INTERNA, e.to_string())
    }

    pub(super) const fn ambiente_str(a: AmbienteFiscal) -> &'static str {
        match a {
            AmbienteFiscal::Producao => "producao",
            AmbienteFiscal::Homologacao => "homologacao",
        }
    }

    pub(super) fn da_nota(
        c: &Connection,
        empresa: Id,
        chave: &str,
    ) -> Resultado<Vec<SituacaoDaManifestacao>> {
        let mut stmt = c
            .prepare(
                "SELECT tipo, estado, justificativa, motivo, protocolo, pedida_em, registrada_em
                 FROM compras_manifestacao WHERE empresa = ?1 AND chave = ?2
                 ORDER BY pedida_em DESC",
            )
            .map_err(falha)?;
        let v = stmt
            .query_map(params![empresa.em_bytes().as_slice(), chave], |r| {
                Ok(SituacaoDaManifestacao {
                    chave: chave.to_owned(),
                    tipo: ManifestacaoConclusiva::de_chave(&r.get::<_, String>(0)?),
                    estado: EstadoManifestacao::de_chave(&r.get::<_, String>(1)?),
                    justificativa: r.get(2)?,
                    motivo: r.get(3)?,
                    protocolo: r.get(4)?,
                    pedida_em: Instante::de_micros(r.get(5)?),
                    registrada_em: r.get::<_, Option<i64>>(6)?.map(Instante::de_micros),
                })
            })
            .map_err(falha)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(falha);
        v
    }

    struct Pedido {
        chave: String,
        tipo: ManifestacaoConclusiva,
        justificativa: Option<String>,
    }

    fn gravar(
        t: &ContextoTarefa<'_>,
        p: &Pedido,
        estado: EstadoManifestacao,
        motivo: Option<String>,
        protocolo: Option<String>,
        xml: Option<String>,
        proxima: i64,
    ) -> Resultado<()> {
        let (empresa, chave, tipo) = (t.ctx.empresa, p.chave.clone(), p.tipo);
        let agora = Instante::agora().em_micros();
        t.escrever(move |uow| {
            let c = uow.conexao();
            c.execute(
                "UPDATE compras_manifestacao SET estado = ?4, motivo = ?5,
                   protocolo = COALESCE(?6, protocolo), xml = COALESCE(?7, xml),
                   registrada_em = CASE WHEN ?4 = 'Registrada' THEN ?8 ELSE registrada_em END,
                   tentativas = tentativas + 1, proxima_tentativa = ?9
                 WHERE empresa = ?1 AND chave = ?2 AND tipo = ?3",
                params![
                    empresa.em_bytes().as_slice(),
                    chave,
                    tipo.chave(),
                    estado.chave(),
                    motivo,
                    protocolo,
                    xml,
                    agora,
                    proxima
                ],
            )
            .map_err(falha)?;
            // A nota desconhecida (ou não realizada) que esperava a SEFAZ sai da espera: não
            // é compra da empresa.
            if estado == EstadoManifestacao::Registrada
                && tipo != ManifestacaoConclusiva::Confirmacao
            {
                c.execute(
                    "UPDATE compras_dfe_nota SET estado = 'Ignorada', motivo = ?3
                     WHERE empresa = ?1 AND chave = ?2 AND estado IN ('Aguardando','Erro')",
                    params![
                        empresa.em_bytes().as_slice(),
                        chave,
                        format!("{} registrada", tipo.rotulo().to_lowercase())
                    ],
                )
                .map_err(falha)?;
            }
            Ok(())
        })
    }

    fn pendentes(
        c: &Connection,
        empresa: Id,
        agora: Instante,
    ) -> Resultado<(Vec<Pedido>, AmbienteFiscal)> {
        let ambiente = mod_fiscal::ambiente_da_empresa(c, empresa)?;
        let mut stmt = c
            .prepare(
                "SELECT chave, tipo, justificativa FROM compras_manifestacao
                 WHERE empresa = ?1 AND ambiente = ?2 AND estado = 'Pendente'
                   AND proxima_tentativa <= ?3
                 ORDER BY pedida_em LIMIT ?4",
            )
            .map_err(falha)?;
        let v = stmt
            .query_map(
                params![
                    empresa.em_bytes().as_slice(),
                    ambiente_str(ambiente),
                    agora.em_micros(),
                    POR_RODADA
                ],
                |r| {
                    Ok(Pedido {
                        chave: r.get(0)?,
                        tipo: ManifestacaoConclusiva::de_chave(&r.get::<_, String>(1)?),
                        justificativa: r.get(2)?,
                    })
                },
            )
            .map_err(falha)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(falha)?;
        Ok((v, ambiente))
    }

    fn cnpj_da_empresa(c: &Connection, empresa: Id) -> Resultado<Cnpj> {
        let texto: String = c
            .query_row(
                "SELECT cnpj FROM nucleo_empresa WHERE id = ?1",
                [empresa.em_bytes().as_slice()],
                |r| r.get(0),
            )
            .map_err(falha)?;
        Cnpj::novo(&texto).map_err(|_| {
            Erro::novo(
                CodigoErro::ESTADO_INVALIDO,
                "o CNPJ cadastrado da empresa é inválido",
            )
        })
    }

    /// Leva os pedidos pendentes à SEFAZ.
    ///
    /// # Errors
    /// Sem certificado / provedor, ou a API fiscal fora — os pedidos ficam pendentes.
    pub(crate) fn enviar_manifestacoes(t: &ContextoTarefa<'_>) -> Resultado<String> {
        let empresa = t.ctx.empresa;
        let agora = Instante::agora();
        let (pedidos, ambiente) = t.ler(|c| pendentes(c, empresa, agora))?;
        if pedidos.is_empty() {
            return Ok("nenhuma manifestação para enviar".into());
        }
        let (cnpj, porta) = t.ler(|c| {
            Ok((
                cnpj_da_empresa(c, empresa)?,
                mod_fiscal::porta_da_empresa_no_ambiente(&t.ctx, c, ambiente)?,
            ))
        })?;
        let (mut registradas, mut recusadas) = (0, 0);
        for p in &pedidos {
            let Ok(chave) = ChaveAcesso::nova(&p.chave) else {
                gravar(
                    t,
                    p,
                    EstadoManifestacao::Recusada,
                    Some("chave de acesso inválida".into()),
                    None,
                    None,
                    0,
                )?;
                recusadas += 1;
                continue;
            };
            match porta.manifestar(&cnpj, &chave, p.tipo.evento(), p.justificativa.as_deref()) {
                // 573: o mesmo evento já estava registrado (um pedido anterior que chegou sem
                // a resposta voltar) — vale como registrado.
                Ok(ret) if ret.situacao == SituacaoRetorno::Autorizado || ret.codigo == "573" => {
                    let motivo =
                        (ret.codigo == "573").then(|| "já estava registrada na SEFAZ".to_owned());
                    gravar(
                        t,
                        p,
                        EstadoManifestacao::Registrada,
                        motivo,
                        ret.protocolo,
                        ret.xml,
                        0,
                    )?;
                    registradas += 1;
                }
                Ok(ret) => {
                    let porque = if ret.codigo == "596" {
                        "passou o prazo da SEFAZ para manifestar esta nota".to_owned()
                    } else {
                        ret.motivo.clone()
                    };
                    gravar(
                        t,
                        p,
                        EstadoManifestacao::Recusada,
                        Some(format!("{} ({})", porque, ret.codigo)),
                        None,
                        None,
                        0,
                    )?;
                    recusadas += 1;
                }
                Err(e)
                    if matches!(
                        e.codigo,
                        CodigoErro::FISCAL_INDISPONIVEL | CodigoErro::FISCAL_INALCANCAVEL
                    ) =>
                {
                    gravar(
                        t,
                        p,
                        EstadoManifestacao::Pendente,
                        Some(format!("a SEFAZ não respondeu: {}", e.mensagem)),
                        None,
                        None,
                        agora.em_micros() + ESPERA_SEM_RESPOSTA,
                    )?;
                    return Err(e);
                }
                Err(e) => {
                    gravar(
                        t,
                        p,
                        EstadoManifestacao::Pendente,
                        Some(e.mensagem.clone()),
                        None,
                        None,
                        agora.em_micros() + ESPERA_SEM_RESPOSTA,
                    )?;
                    return Err(e);
                }
            }
        }
        Ok(resumo_do_envio(registradas, recusadas))
    }

    /// "2 manifestações registradas na SEFAZ" / "1 registrada, 1 recusada pela SEFAZ".
    fn resumo_do_envio(registradas: u32, recusadas: u32) -> String {
        match (registradas, recusadas) {
            (r, 0) => format!(
                "{} na SEFAZ",
                cardeal_kernel::contagem(r, "manifestação registrada", "manifestações registradas")
            ),
            (r, x) => format!(
                "{}, {} pela SEFAZ",
                cardeal_kernel::contagem(r, "registrada", "registradas"),
                cardeal_kernel::contagem(x, "recusada", "recusadas")
            ),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const CHAVE_55: &str = "43261165609793000196550010000001231000001234";
    const CHAVE_65: &str = "43261165609793000196650010000001231000001234";

    #[test]
    fn valida_modelo_e_justificativa() {
        use ManifestacaoConclusiva as M;
        assert_eq!(validar(CHAVE_55, M::Confirmacao, None), Ok(None));
        assert!(
            validar(CHAVE_65, M::Confirmacao, None).is_err(),
            "NFC-e não"
        );
        assert!(validar("123", M::Desconhecimento, None).is_err());
        assert!(validar(CHAVE_55, M::NaoRealizada, Some("curta")).is_err());
        assert_eq!(
            validar(
                CHAVE_55,
                M::NaoRealizada,
                Some("  mercadoria recusada na entrega ")
            ),
            Ok(Some("mercadoria recusada na entrega".into()))
        );
        assert_eq!(
            validar(CHAVE_55, M::Desconhecimento, Some("ignorada")),
            Ok(None),
            "só a não realizada leva justificativa"
        );
    }
}
