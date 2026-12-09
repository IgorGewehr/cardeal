//! A **NFC-e das peças da OS**: a mão de obra sai na NFS-e ([`crate::nfse`]); as peças cobradas
//! são mercadoria e saem numa NFC-e, pela mesma fila das vendas do PDV (sem rede, espera; sem
//! resposta, confere pela chave; SEFAZ fora, contingência).
//!
//! Uma NFC-e por **faturamento**: a origem do documento é o lançamento do faturamento da OS
//! (`mod_os::lancamentos_do_faturamento`), não a OS. Assim a OS desfaturada (com a nota
//! cancelada) e faturada de novo ganha uma nota nova, e a antiga fica no histórico.
//! `fiscal_os_pecas` guarda, por faturamento, a OS e o meio de pagamento — o reenvio remonta a
//! nota com eles.
//!
//! Ligada em Configurações › Fiscal ("NFC-e das peças ao faturar a OS"), a tela de faturar já
//! vem marcada para emitir; o usuário pode desmarcar em cada OS, e emitir depois pela OS.

use cardeal_fiscal::MeioPagamento;
use cardeal_kernel::Id;
#[cfg(feature = "sqlite")]
use cardeal_kernel::Resultado;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::{Comando, Consulta, Risco};
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::documento::DocumentoResumo;

/// A origem dos documentos da NFC-e das peças da OS (o id é o lançamento do faturamento).
pub const ORIGEM_OS_PECAS: &str = "os_pecas";

/// A justificativa da inutilização do número da NFC-e que não saiu quando a OS é desfaturada.
pub const JUSTIFICATIVA_DO_DESFATURAMENTO: &str =
    "OS desfaturada antes de a NFC-e das pecas ser autorizada";

/// Emite a NFC-e das peças cobradas da OS faturada. Não fala com a rede: a nota vai para a fila
/// (ou nasce rejeitada, com o que corrigir). Repetir devolve o mesmo documento.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EmitirNfceDasPecasDaOs {
    /// A ordem de serviço (faturada).
    pub ordem: Id,
    /// Como o cliente pagou; `None` = a prazo (crédito loja, `tPag 05`).
    pub meio: Option<MeioPagamento>,
}

impl Comando for EmitirNfceDasPecasDaOs {
    type Saida = DocumentoResumo;
    const PERMISSAO: &'static str = "fiscal.emitir";
    const RISCO: Risco = Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<DocumentoResumo> {
        sqlite::emitir(ctx, uow, self.ordem, self.meio)
    }
}

/// A NFC-e das peças do faturamento atual da OS, se há.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct NfceDasPecasDaOs {
    /// A ordem de serviço.
    pub ordem: Id,
}

impl Consulta for NfceDasPecasDaOs {
    type Saida = Option<DocumentoResumo>;
    const PERMISSAO: &'static str = "fiscal.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, c: &Connection) -> Resultado<Option<DocumentoResumo>> {
        sqlite::da_os(c, ctx.empresa, self.ordem)
    }
}

/// A origem da **NF-e** (modelo 55) das peças da OS — a alternativa à NFC-e quando o cliente é
/// empresa e pede nota com destinatário completo (o id também é o lançamento do faturamento).
/// Uma exclui a outra: as mesmas peças nunca saem em duas notas.
pub const ORIGEM_OS_PECAS_NFE: &str = "os_pecas_nfe";

/// Emite a NF-e das peças cobradas da OS faturada, para o cliente do cadastro (documento, IE e
/// endereço viram o destinatário; a cobrança a prazo vira as duplicatas). Recusa se a NFC-e das
/// mesmas peças já saiu ou está a caminho. Repetir devolve o mesmo documento.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EmitirNfeDasPecasDaOs {
    /// A ordem de serviço (faturada).
    pub ordem: Id,
}

impl Comando for EmitirNfeDasPecasDaOs {
    type Saida = DocumentoResumo;
    const PERMISSAO: &'static str = "fiscal.emitir";
    const RISCO: Risco = Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<DocumentoResumo> {
        sqlite::emitir_nfe(ctx, uow, self.ordem)
    }
}

/// A NF-e das peças do faturamento atual da OS, se há.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct NfeDasPecasDaOs {
    /// A ordem de serviço.
    pub ordem: Id,
}

impl Consulta for NfeDasPecasDaOs {
    type Saida = Option<DocumentoResumo>;
    const PERMISSAO: &'static str = "fiscal.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, c: &Connection) -> Resultado<Option<DocumentoResumo>> {
        sqlite::nfe_da_os(c, ctx.empresa, self.ordem)
    }
}

/// O que as notas fiscais da OS impedem (ou fazem) ao desfaturar — o recurso que a
/// distribuição injeta no motor para o `mod-os` (`DesfaturarOrdemServico`):
/// - a NFS-e autorizada ou a caminho impede (cancele a NFS-e antes);
/// - a NFC-e das peças autorizada ou a caminho impede (cancele a NFC-e antes);
/// - a NFC-e que não saiu (rejeitada, ou na fila sem nenhuma tentativa) é anulada, e a fila
///   inutiliza o número.
#[cfg(feature = "sqlite")]
#[must_use]
pub fn notas_fiscais_da_os() -> mod_os::NotasFiscaisDaOs {
    mod_os::NotasFiscaisDaOs::nova(sqlite::ao_desfaturar)
}

#[cfg(feature = "sqlite")]
pub(crate) mod sqlite {
    use cardeal_fiscal::{AmbienteFiscal, MeioPagamento, Nfce};
    use cardeal_kernel::{CodigoErro, Dinheiro, Erro, Id, Instante, Resultado};
    use cardeal_modkit::Ctx;
    use cardeal_storage::UnidadeDeTrabalho;
    use rusqlite::{params, Connection, OptionalExtension};

    use super::{JUSTIFICATIVA_DO_DESFATURAMENTO, ORIGEM_OS_PECAS, ORIGEM_OS_PECAS_NFE};
    use crate::documento::{pedido_da_anulacao, DocumentoResumo, EstadoDocumento};
    use crate::montagem::{marcar_homologacao, montar_nfce, DadosDaVenda, ItemDaVenda};
    use crate::nfce::sqlite::{consumidor, emitente, pendencias_de_configuracao, MODELO};
    use crate::sql_documento as sqld;

    #[allow(clippy::needless_pass_by_value)]
    fn falha(e: rusqlite::Error) -> Erro {
        Erro::novo(CodigoErro::FALHA_INTERNA, e.to_string())
    }

    fn meio_em_codigo(m: MeioPagamento) -> &'static str {
        m.codigo()
    }

    fn meio_de_codigo(c: &str) -> MeioPagamento {
        match c {
            "01" => MeioPagamento::Dinheiro,
            "03" => MeioPagamento::CartaoCredito,
            "04" => MeioPagamento::CartaoDebito,
            "17" => MeioPagamento::Pix,
            "99" => MeioPagamento::Outros,
            _ => MeioPagamento::CreditoLoja,
        }
    }

    /// O lançamento do faturamento que vale hoje (o último), se a OS está faturada.
    fn faturamento_atual(c: &Connection, empresa: Id, ordem: Id) -> Resultado<Option<Id>> {
        Ok(mod_os::lancamentos_do_faturamento(c, empresa, ordem)?
            .last()
            .copied())
    }

    pub(crate) fn da_os(
        c: &Connection,
        empresa: Id,
        ordem: Id,
    ) -> Resultado<Option<DocumentoResumo>> {
        match faturamento_atual(c, empresa, ordem)? {
            Some(l) => sqld::documento_da_origem(c, empresa, ORIGEM_OS_PECAS, l),
            None => Ok(None),
        }
    }

    /// As peças cobradas da OS, como itens de venda.
    fn itens_cobrados(uow: &mut UnidadeDeTrabalho, ordem: Id) -> Resultado<Vec<ItemDaVenda>> {
        Ok(mod_os::RepositorioOs::novo(uow)
            .itens_peca_da_ordem(ordem)?
            .into_iter()
            .filter(|i| i.aplicada && !i.estornada && i.total_cobrado().e_positivo())
            .map(|i| ItemDaVenda {
                produto: i.produto,
                quantidade: i.quantidade,
                preco_unitario: i.preco_unitario,
                valor_bruto: i.total_cobrado(),
                desconto: Dinheiro::ZERO,
            })
            .collect())
    }

    pub(crate) fn emitir(
        ctx: &Ctx,
        uow: &mut UnidadeDeTrabalho,
        ordem: Id,
        meio: Option<MeioPagamento>,
    ) -> Resultado<DocumentoResumo> {
        let os = mod_os::RepositorioOs::novo(uow)
            .buscar_ordem(ordem)?
            .ok_or_else(|| Erro::nao_encontrado("ordem de serviço"))?;
        if os.estado != mod_os::EstadoOs::Faturada {
            return Err(Erro::novo(
                CodigoErro::ESTADO_INVALIDO,
                "A NFC-e das peças sai da OS faturada",
            ));
        }
        let lancamento =
            faturamento_atual(uow.conexao(), ctx.empresa, ordem)?.ok_or_else(|| {
                Erro::novo(
                    CodigoErro::REGRA_VIOLADA,
                    "A OS não tem cobrança faturada — sem peça cobrada, não há NFC-e",
                )
            })?;
        if let Some(d) =
            sqld::documento_da_origem(uow.conexao(), ctx.empresa, ORIGEM_OS_PECAS, lancamento)?
        {
            return Ok(d);
        }
        if viva(sqld::documento_da_origem(
            uow.conexao(),
            ctx.empresa,
            ORIGEM_OS_PECAS_NFE,
            lancamento,
        )?) {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "As peças desta OS já estão numa NF-e — não sai NFC-e das mesmas peças",
            ));
        }
        if itens_cobrados(uow, ordem)?.is_empty() {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "A OS não tem peça cobrada — não há NFC-e (a mão de obra sai na NFS-e)",
            ));
        }
        let meio = meio.unwrap_or(MeioPagamento::CreditoLoja);
        uow.conexao()
            .execute(
                "INSERT INTO fiscal_os_pecas (lancamento, empresa, ordem, meio)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (lancamento) DO UPDATE SET meio = excluded.meio",
                params![
                    lancamento.em_bytes().as_slice(),
                    ctx.empresa.em_bytes().as_slice(),
                    ordem.em_bytes().as_slice(),
                    meio_em_codigo(meio)
                ],
            )
            .map_err(falha)?;
        let (serie, ambiente) = {
            let c = uow.conexao();
            (
                sqld::config_nfce(c, ctx.empresa)?.serie,
                crate::sql::ambiente(c, ctx.empresa)?,
            )
        };
        let numero = sqld::reservar_numero(uow.conexao(), ctx.empresa, MODELO, serie, ambiente)?;
        let (total, nota, trilha) = montar(ctx, uow, lancamento, serie, numero, ambiente)?;
        let (estado, blob, motivo) = match nota {
            Ok(n) => (
                EstadoDocumento::Pendente,
                Some(
                    postcard::to_stdvec(&n)
                        .map_err(|e| Erro::novo(CodigoErro::FALHA_INTERNA, e.to_string()))?,
                ),
                None,
            ),
            Err(p) => (EstadoDocumento::Rejeitada, None, Some(p.join("; "))),
        };
        let c = uow.conexao();
        sqld::inserir_documento(
            c,
            &sqld::NovoDocumento {
                id: Id::novo(),
                empresa: ctx.empresa,
                modelo: MODELO,
                serie,
                numero,
                ambiente,
                origem_modulo: ORIGEM_OS_PECAS,
                origem: lancamento,
                estado,
                total,
                nota: blob,
                motivo,
                agora: ctx.agora,
                substitui: None,
                trilha: &trilha,
            },
        )?;
        sqld::documento_da_origem(c, ctx.empresa, ORIGEM_OS_PECAS, lancamento)?
            .ok_or_else(|| Erro::nao_encontrado("documento fiscal"))
    }

    /// Monta a NFC-e das peças de um faturamento (a emissão e o reenvio) — ou o que impede.
    pub(crate) fn montar(
        ctx: &Ctx,
        uow: &mut UnidadeDeTrabalho,
        lancamento: Id,
        serie: u32,
        numero: u64,
        ambiente: AmbienteFiscal,
    ) -> Resultado<(Dinheiro, Result<Nfce, Vec<String>>, crate::regras::Trilha)> {
        let (ordem, meio): (Vec<u8>, String) = uow
            .conexao()
            .query_row(
                "SELECT ordem, meio FROM fiscal_os_pecas WHERE lancamento = ?1 AND empresa = ?2",
                params![
                    lancamento.em_bytes().as_slice(),
                    ctx.empresa.em_bytes().as_slice()
                ],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(falha)?
            .ok_or_else(|| Erro::nao_encontrado("faturamento da OS"))?;
        let ordem = <[u8; 16]>::try_from(ordem.as_slice())
            .map(Id::de_bytes)
            .map_err(|_| Erro::novo(CodigoErro::FALHA_INTERNA, "id da OS inválido"))?;
        let os = mod_os::RepositorioOs::novo(uow)
            .buscar_ordem(ordem)?
            .ok_or_else(|| Erro::nao_encontrado("ordem de serviço"))?;
        let itens = itens_cobrados(uow, ordem)?;
        let total: Dinheiro = itens.iter().map(|i| i.valor_bruto - i.desconto).sum();
        let c = uow.conexao();
        let ids: Vec<Id> = itens.iter().map(|i| i.produto).collect();
        let produtos = mod_estoque::produtos_para_nota(c, ctx.organizacao, &ids)?;
        let mut problemas = pendencias_de_configuracao(ctx, c)?;
        let motor = crate::regras::MotorDaNota::da_sessao(c, ctx)?;
        let mut trilha = crate::regras::Trilha::default();
        let nota = match emitente(c, ctx.empresa)? {
            Ok(emitente) => montar_nfce(
                emitente,
                &DadosDaVenda {
                    itens,
                    pagamentos: vec![(meio_de_codigo(&meio), total)],
                    consumidor: consumidor(c, ctx.organizacao, os.cliente)?,
                },
                &produtos,
                serie,
                numero,
                &motor,
                &mut trilha,
            ),
            Err(p) => Err(p),
        };
        let nota = match nota {
            Ok(mut n) if problemas.is_empty() => {
                crate::tributos_aproximados::sqlite::aplicar(
                    c,
                    ctx.empresa,
                    &n.itens,
                    &mut n.informacoes,
                )?;
                if ambiente == AmbienteFiscal::Homologacao {
                    marcar_homologacao(&mut n);
                }
                Ok(n)
            }
            Ok(_) => Err(problemas),
            Err(mut p) => {
                problemas.append(&mut p);
                Err(problemas)
            }
        };
        Ok((total, nota, trilha))
    }

    /// A nota existe e vale (ou ainda pode valer): não anulada nem cancelada, inutilizada,
    /// denegada ou rejeitada. Rejeitada não conta: ela não saiu, e a outra pode ser emitida
    /// (a rejeitada é anulada nessa hora — ver `anular_rejeitada_da_outra`).
    fn viva(doc: Option<DocumentoResumo>) -> bool {
        doc.is_some_and(|d| {
            !d.anulada
                && !matches!(
                    d.estado,
                    EstadoDocumento::Cancelada
                        | EstadoDocumento::Inutilizada
                        | EstadoDocumento::Denegada
                        | EstadoDocumento::Rejeitada
                )
        })
    }

    pub(crate) fn nfe_da_os(
        c: &Connection,
        empresa: Id,
        ordem: Id,
    ) -> Resultado<Option<DocumentoResumo>> {
        match faturamento_atual(c, empresa, ordem)? {
            Some(l) => sqld::documento_da_origem(c, empresa, ORIGEM_OS_PECAS_NFE, l),
            None => Ok(None),
        }
    }

    pub(crate) fn emitir_nfe(
        ctx: &Ctx,
        uow: &mut UnidadeDeTrabalho,
        ordem: Id,
    ) -> Resultado<DocumentoResumo> {
        let os = mod_os::RepositorioOs::novo(uow)
            .buscar_ordem(ordem)?
            .ok_or_else(|| Erro::nao_encontrado("ordem de serviço"))?;
        if os.estado != mod_os::EstadoOs::Faturada {
            return Err(Erro::novo(
                CodigoErro::ESTADO_INVALIDO,
                "A NF-e das peças sai da OS faturada",
            ));
        }
        let lancamento =
            faturamento_atual(uow.conexao(), ctx.empresa, ordem)?.ok_or_else(|| {
                Erro::novo(
                    CodigoErro::REGRA_VIOLADA,
                    "A OS não tem cobrança faturada — sem peça cobrada, não há NF-e",
                )
            })?;
        if let Some(d) =
            sqld::documento_da_origem(uow.conexao(), ctx.empresa, ORIGEM_OS_PECAS_NFE, lancamento)?
        {
            return Ok(d);
        }
        let nfce =
            sqld::documento_da_origem(uow.conexao(), ctx.empresa, ORIGEM_OS_PECAS, lancamento)?;
        if viva(nfce.clone()) {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "A NFC-e das peças desta OS já saiu (ou está a caminho) — cancele-a em Notas                  fiscais antes de emitir a NF-e",
            ));
        }
        // A NFC-e rejeitada (nunca saiu) dá lugar à NF-e: anulada, e o número inutilizado.
        if let Some(doc) = nfce.filter(|d| !d.anulada && d.estado == EstadoDocumento::Rejeitada) {
            anular_que_nao_saiu(uow.conexao(), ctx.empresa, &doc)?;
        }
        if itens_cobrados(uow, ordem)?.is_empty() {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "A OS não tem peça cobrada — não há NF-e (a mão de obra sai na NFS-e)",
            ));
        }
        let (serie, ambiente) = {
            let c = uow.conexao();
            (
                sqld::serie_nfe(c, ctx.empresa)?,
                crate::sql::ambiente(c, ctx.empresa)?,
            )
        };
        let modelo = cardeal_fiscal::ModeloFiscal::Nfe;
        let numero = sqld::reservar_numero(uow.conexao(), ctx.empresa, modelo, serie, ambiente)?;
        let (total, nota, trilha) = montar_nfe_da_os(ctx, uow, ordem, serie, numero)?;
        let (estado, blob, motivo) = match nota {
            Ok(n) => (
                EstadoDocumento::Pendente,
                Some(
                    postcard::to_stdvec(&n)
                        .map_err(|e| Erro::novo(CodigoErro::FALHA_INTERNA, e.to_string()))?,
                ),
                None,
            ),
            Err(p) => (EstadoDocumento::Rejeitada, None, Some(p.join("; "))),
        };
        let c = uow.conexao();
        sqld::inserir_documento(
            c,
            &sqld::NovoDocumento {
                id: Id::novo(),
                empresa: ctx.empresa,
                modelo,
                serie,
                numero,
                ambiente,
                origem_modulo: ORIGEM_OS_PECAS_NFE,
                origem: lancamento,
                estado,
                total,
                nota: blob,
                motivo,
                agora: ctx.agora,
                substitui: None,
                trilha: &trilha,
            },
        )?;
        sqld::documento_da_origem(c, ctx.empresa, ORIGEM_OS_PECAS_NFE, lancamento)?
            .ok_or_else(|| Erro::nao_encontrado("documento fiscal"))
    }

    /// A OS dona de um faturamento (o lançamento é a origem das notas das peças).
    fn ordem_do_lancamento(c: &Connection, empresa: Id, lancamento: Id) -> Resultado<Id> {
        let origem: Option<Vec<u8>> = c
            .query_row(
                "SELECT origem_id FROM razao_lancamento
                 WHERE id = ?1 AND empresa = ?2 AND origem_modulo = 'os'
                   AND origem_tipo = 'ordem_servico'",
                params![
                    lancamento.em_bytes().as_slice(),
                    empresa.em_bytes().as_slice()
                ],
                |r| r.get(0),
            )
            .optional()
            .map_err(falha)?
            .flatten();
        origem
            .and_then(|b| <[u8; 16]>::try_from(b.as_slice()).ok())
            .map(Id::de_bytes)
            .ok_or_else(|| Erro::nao_encontrado("faturamento da OS"))
    }

    /// Remonta a NF-e das peças de um faturamento (o reenvio depois de corrigir o cadastro).
    pub(crate) fn remontar_nfe(
        ctx: &Ctx,
        uow: &mut UnidadeDeTrabalho,
        lancamento: Id,
        serie: u32,
        numero: u64,
    ) -> Resultado<(
        Dinheiro,
        Result<cardeal_fiscal::Nfe, Vec<String>>,
        crate::regras::Trilha,
    )> {
        let ordem = ordem_do_lancamento(uow.conexao(), ctx.empresa, lancamento)?;
        montar_nfe_da_os(ctx, uow, ordem, serie, numero)
    }

    /// Monta a NF-e das peças cobradas da OS — ou o que impede (cadastro do cliente, do produto,
    /// do emitente, o certificado).
    fn montar_nfe_da_os(
        ctx: &Ctx,
        uow: &mut UnidadeDeTrabalho,
        ordem: Id,
        serie: u32,
        numero: u64,
    ) -> Resultado<(
        Dinheiro,
        Result<cardeal_fiscal::Nfe, Vec<String>>,
        crate::regras::Trilha,
    )> {
        let os = mod_os::RepositorioOs::novo(uow)
            .buscar_ordem(ordem)?
            .ok_or_else(|| Erro::nao_encontrado("ordem de serviço"))?;
        let itens = itens_cobrados(uow, ordem)?;
        let total: Dinheiro = itens.iter().map(|i| i.valor_bruto - i.desconto).sum();
        // A prazo: as parcelas do título da OS viram as duplicatas — só quando a OS é só peças
        // (com mão de obra, o título também cobra a NFS-e, e as duplicatas não fechariam).
        let parcelas =
            match mod_financeiro::titulo_da_origem(uow.conexao(), ctx.empresa, "os", ordem)? {
                Some(t) if t.valor_original == total => {
                    mod_financeiro::RepositorioFinanceiro::novo(uow)
                        .parcelas_do_titulo(t.id)?
                        .into_iter()
                        .map(|p| (p.vencimento, p.valor))
                        .collect()
                }
                _ => Vec::new(),
            };
        let c = uow.conexao();
        let ids: Vec<Id> = itens.iter().map(|i| i.produto).collect();
        let produtos = mod_estoque::produtos_para_nota(c, ctx.organizacao, &ids)?;
        let mut problemas = Vec::new();
        if crate::sql::certificado(c, ctx.empresa)?.is_none() {
            problemas.push(
                "o certificado digital A1 não está instalado (Configurações › Fiscal)".to_owned(),
            );
        }
        let emitente = emitente(c, ctx.empresa)?;
        let destinatario = crate::nfe_venda::sqlite::destinatario(c, ctx.organizacao, os.cliente)?;
        let motor = crate::regras::MotorDaNota::da_sessao(c, ctx)?;
        let mut trilha = crate::regras::Trilha::default();
        let nota = match (emitente, destinatario) {
            (Ok(e), Ok(d)) => crate::montagem::montar_nfe(
                e,
                d,
                &crate::montagem::DadosDoPedido { itens, parcelas },
                &produtos,
                serie,
                numero,
                &motor,
                &mut trilha,
            ),
            (Err(mut a), Err(mut b)) => {
                a.append(&mut b);
                Err(a)
            }
            (Err(a), _) | (_, Err(a)) => Err(a),
        };
        let nota = match nota {
            Ok(mut n) if problemas.is_empty() => {
                crate::tributos_aproximados::sqlite::na_nfe(c, ctx.empresa, &mut n)?;
                Ok(n)
            }
            Ok(_) => Err(problemas),
            Err(mut p) => {
                problemas.append(&mut p);
                Err(problemas)
            }
        };
        Ok((total, nota, trilha))
    }

    /// [`super::notas_fiscais_da_os`].
    pub(crate) fn ao_desfaturar(
        c: &Connection,
        empresa: Id,
        ordem: Id,
    ) -> Resultado<Option<String>> {
        let e = empresa.em_bytes();
        let o = ordem.em_bytes();
        let nfse: Option<(String, bool)> = c
            .query_row(
                "SELECT estado, cancelar FROM fiscal_nfse
                 WHERE empresa = ?1 AND origem_modulo = ?2 AND origem = ?3
                   AND estado IN ('Pendente','Incerta','Autorizada')",
                params![e.as_slice(), crate::nfse::ORIGEM_OS, o.as_slice()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(falha)?;
        if let Some((estado, cancelando)) = nfse {
            return Ok(Some(match (estado.as_str(), cancelando) {
                ("Autorizada", true) => {
                    "O cancelamento da NFS-e desta OS está na fila — desfature depois que ele sair"
                        .to_owned()
                }
                ("Autorizada", false) => {
                    "A NFS-e desta OS está autorizada — cancele a NFS-e antes de desfaturar"
                        .to_owned()
                }
                _ => "A NFS-e desta OS está a caminho do município — espere a resposta e, se \
                      autorizada, cancele antes de desfaturar"
                    .to_owned(),
            }));
        }
        let Some(lancamento) = faturamento_atual(c, empresa, ordem)? else {
            return Ok(None);
        };
        for (origem, nome) in [(ORIGEM_OS_PECAS, "NFC-e"), (ORIGEM_OS_PECAS_NFE, "NF-e")] {
            if let Some(doc) = sqld::documento_da_origem(c, empresa, origem, lancamento)? {
                if let Some(motivo) = impedimento_da_nota(c, empresa, &doc, nome)? {
                    return Ok(Some(motivo));
                }
            }
        }
        Ok(None)
    }

    /// O que a nota das peças (`nome` = "NFC-e" ou "NF-e") impede ao desfaturar; a que não
    /// saiu é anulada.
    fn impedimento_da_nota(
        c: &Connection,
        empresa: Id,
        doc: &DocumentoResumo,
        nome: &str,
    ) -> Resultado<Option<String>> {
        if doc.anulada {
            return Ok(None);
        }
        match doc.estado {
            EstadoDocumento::Cancelada
            | EstadoDocumento::Inutilizada
            | EstadoDocumento::Denegada => Ok(None),
            EstadoDocumento::Autorizada if doc.pedido.is_some() => Ok(Some(format!(
                "O cancelamento da {nome} das peças está na fila — desfature depois que ele sair"
            ))),
            EstadoDocumento::Autorizada => Ok(Some(format!(
                "A {nome} das peças desta OS está autorizada — cancele a {nome} (Notas fiscais) \
                 antes de desfaturar"
            ))),
            EstadoDocumento::Rejeitada => {
                anular_que_nao_saiu(c, empresa, doc)?;
                Ok(None)
            }
            EstadoDocumento::Pendente if doc.tentativas == 0 => {
                anular_que_nao_saiu(c, empresa, doc)?;
                Ok(None)
            }
            EstadoDocumento::Pendente
            | EstadoDocumento::Incerta
            | EstadoDocumento::Contingencia => Ok(Some(format!(
                "A {nome} das peças desta OS está a caminho da SEFAZ — espere a resposta e, se \
                 autorizada, cancele antes de desfaturar"
            ))),
        }
    }

    /// A NFC-e que não saiu: anulada, e a fila inutiliza o número (não fica buraco).
    fn anular_que_nao_saiu(c: &Connection, empresa: Id, doc: &DocumentoResumo) -> Resultado<()> {
        let pedido =
            pedido_da_anulacao(doc.estado, doc.tentativas).filter(|_| doc.pedido.is_none());
        sqld::anular(
            c,
            empresa,
            doc.id,
            JUSTIFICATIVA_DO_DESFATURAMENTO,
            pedido,
            Instante::agora(),
        )?;
        Ok(())
    }
}
