//! Aprovação de pagamento acima de um valor (`docs/modulos/financeiro.md`).
//!
//! A empresa define um limite (`DefinirLimiteDeAprovacao`). Conta a pagar cujo **valor total**
//! passa dele só pode ser paga depois de aprovada por quem tem `financeiro.pagar.autorizar`
//! (de fábrica: Administrador e Gerente; o papel Financeiro lança e paga, não aprova).
//!
//! - Quem tem a permissão aprova ao pagar: a baixa grava a aprovação junto.
//! - Rejeitada, a conta não se paga até alguém aprovar (a decisão pode ser revista).
//! - Vale para o que se decide no financeiro: baixa, baixa em lote e o "já pago" ao lançar.
//!   Não vale para a conciliação (o dinheiro já saiu do banco) nem para o pagamento no ato de
//!   uma compra ou encomenda (o módulo de origem decide).
//! - Sem limite definido, nada muda.

#[cfg(feature = "sqlite")]
use cardeal_kernel::{CodigoErro, Erro, Resultado};
use cardeal_kernel::{Data, Dinheiro, Id, Instante};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::{Comando, Consulta, Risco};
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use crate::repositorio::{blob, contraparte_join, data_de, id_de, persist};
use cardeal_ledger::Contraparte;

/// A permissão de aprovar (e de definir o limite).
pub const PERMISSAO_APROVAR: &str = "financeiro.pagar.autorizar";

/// Em que pé está a aprovação de uma conta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EstadoAprovacao {
    /// Acima do limite e ainda sem decisão.
    Pendente,
    /// Pode pagar.
    Aprovada,
    /// Não pode pagar (até alguém aprovar).
    Rejeitada,
}

/// Define (ou tira, com `None`) o limite acima do qual uma conta a pagar precisa de aprovação.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DefinirLimiteDeAprovacao {
    /// O limite; `None` = sem aprovação.
    pub limite: Option<Dinheiro>,
}

impl Comando for DefinirLimiteDeAprovacao {
    type Saida = ();
    const PERMISSAO: &'static str = PERMISSAO_APROVAR;
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        let c = uow.conexao();
        match self.limite {
            Some(v) if v.e_positivo() => {
                c.execute(
                    "INSERT INTO financeiro_aprovacao_limite (empresa, limite) VALUES (?1, ?2)
                     ON CONFLICT (empresa) DO UPDATE SET limite = excluded.limite",
                    params![blob(ctx.empresa), v.em_centavos()],
                )
                .map_err(persist)?;
            }
            Some(_) => {
                return Err(Erro::novo(
                    CodigoErro::VALOR_INVALIDO,
                    "O limite precisa ser maior que zero (para não exigir aprovação, tire o limite)",
                ));
            }
            None => {
                c.execute(
                    "DELETE FROM financeiro_aprovacao_limite WHERE empresa = ?1",
                    [blob(ctx.empresa)],
                )
                .map_err(persist)?;
            }
        }
        Ok(())
    }
}

/// Aprova ou rejeita o pagamento de uma conta a pagar.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecidirPagamento {
    /// O título a pagar.
    pub titulo: Id,
    /// Aprovar (`true`) ou rejeitar.
    pub aprovar: bool,
    /// O porquê (obrigatório ao rejeitar).
    pub comentario: String,
}

impl Comando for DecidirPagamento {
    type Saida = ();
    const PERMISSAO: &'static str = PERMISSAO_APROVAR;
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        let comentario = self.comentario.trim().chars().take(500).collect::<String>();
        if !self.aprovar && comentario.is_empty() {
            return Err(Erro::novo(
                CodigoErro::CAMPO_OBRIGATORIO,
                "Diga por que o pagamento foi rejeitado",
            ));
        }
        let especie: Option<String> = uow
            .conexao()
            .query_row(
                "SELECT especie FROM financeiro_titulo
                  WHERE id = ?1 AND empresa = ?2 AND cancelado_em IS NULL",
                params![blob(self.titulo), blob(ctx.empresa)],
                |r| r.get(0),
            )
            .optional()
            .map_err(persist)?;
        if especie.as_deref() != Some("Pagar") {
            return Err(Erro::nao_encontrado("conta a pagar"));
        }
        gravar_decisao(uow.conexao(), ctx, self.titulo, self.aprovar, &comentario)
    }
}

#[cfg(feature = "sqlite")]
fn gravar_decisao(
    c: &Connection,
    ctx: &Ctx,
    titulo: Id,
    aprovar: bool,
    comentario: &str,
) -> Resultado<()> {
    c.execute(
        "INSERT INTO financeiro_aprovacao (titulo, empresa, estado, comentario, decidido_por, decidido_em)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (titulo) DO UPDATE SET
            estado = excluded.estado, comentario = excluded.comentario,
            decidido_por = excluded.decidido_por, decidido_em = excluded.decidido_em",
        params![
            blob(titulo),
            blob(ctx.empresa),
            if aprovar { "Aprovada" } else { "Rejeitada" },
            comentario,
            blob(ctx.usuario),
            ctx.agora.em_micros(),
        ],
    )
    .map_err(persist)?;
    Ok(())
}

/// O limite da empresa, se houver.
#[cfg(feature = "sqlite")]
fn limite(c: &Connection, empresa: Id) -> Resultado<Option<Dinheiro>> {
    c.query_row(
        "SELECT limite FROM financeiro_aprovacao_limite WHERE empresa = ?1",
        [blob(empresa)],
        |r| r.get::<_, i64>(0),
    )
    .optional()
    .map(|o| o.map(Dinheiro::centavos))
    .map_err(persist)
}

/// A trava: antes de pagar a `parcela`, confere a aprovação do título dela. Quem pode aprovar
/// aprova ao pagar (fica gravado); os outros só pagam o que já foi aprovado.
///
/// # Errors
/// [`CodigoErro::REGRA_VIOLADA`] se a conta passa do limite e não está aprovada.
#[cfg(feature = "sqlite")]
pub(crate) fn exigir_aprovacao(
    parcela: Id,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<()> {
    let c = uow.conexao();
    let Some(limite) = limite(c, ctx.empresa)? else {
        return Ok(());
    };
    let titulo: Option<(Vec<u8>, String, i64)> = c
        .query_row(
            "SELECT t.id, t.especie, t.valor_original FROM financeiro_parcela p
               JOIN financeiro_titulo t ON t.id = p.titulo
              WHERE p.id = ?1",
            [blob(parcela)],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(persist)?;
    let Some((titulo, especie, valor)) = titulo else {
        return Ok(()); // a baixa responde "parcela não encontrada"
    };
    if especie != "Pagar" || Dinheiro::centavos(valor) <= limite {
        return Ok(());
    }
    let titulo = id_de(titulo);
    let decisao: Option<(String, String)> = c
        .query_row(
            "SELECT estado, comentario FROM financeiro_aprovacao WHERE titulo = ?1",
            [blob(titulo)],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(persist)?;
    if decisao.as_ref().is_some_and(|(e, _)| e == "Aprovada") {
        return Ok(());
    }
    if ctx.concede(PERMISSAO_APROVAR) {
        return gravar_decisao(c, ctx, titulo, true, "Aprovada ao pagar");
    }
    let acima = format!(
        "Esta conta passa do limite de aprovação ({})",
        limite.formatar_com_simbolo()
    );
    Err(Erro::novo(
        CodigoErro::REGRA_VIOLADA,
        match decisao {
            Some((_, motivo)) => format!("{acima} e o pagamento foi rejeitado: {motivo}"),
            None => format!("{acima}: precisa ser aprovada antes de pagar"),
        },
    ))
}

/// Uma conta a pagar acima do limite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemAprovacao {
    /// O título.
    pub titulo: Id,
    /// A observação do título (o que é).
    pub descricao: String,
    /// A quem.
    pub contraparte: Contraparte,
    /// O valor total.
    pub valor: Dinheiro,
    /// O próximo vencimento em aberto.
    pub vencimento: Data,
    /// A situação.
    pub estado: EstadoAprovacao,
    /// O comentário de quem decidiu.
    pub comentario: String,
    /// Quem decidiu (o nome).
    pub decidido_por: String,
    /// Quando.
    pub decidido_em: Option<Instante>,
}

/// O limite e as contas a pagar em aberto acima dele (pendentes primeiro).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PainelAprovacoes {
    /// O limite (`None` = sem aprovação).
    pub limite: Option<Dinheiro>,
    /// As contas.
    pub itens: Vec<ItemAprovacao>,
}

/// O painel de aprovações.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct AprovacoesDePagamento;

impl Consulta for AprovacoesDePagamento {
    type Saida = PainelAprovacoes;
    const PERMISSAO: &'static str = "financeiro.pagar.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, c: &Connection) -> Resultado<Self::Saida> {
        let Some(lim) = limite(c, ctx.empresa)? else {
            return Ok(PainelAprovacoes::default());
        };
        let mut stmt = c
            .prepare_cached(
                "SELECT t.id, COALESCE(t.observacao, ''), t.contraparte_tipo, t.contraparte_id,
                        t.valor_original,
                        (SELECT MIN(p.vencimento) FROM financeiro_parcela p
                          WHERE p.titulo = t.id AND p.estado IN ('Aberta','Parcial')),
                        a.estado, COALESCE(a.comentario, ''),
                        COALESCE(NULLIF(u.nome, ''), u.login, ''), a.decidido_em
                   FROM financeiro_titulo t
                   LEFT JOIN financeiro_aprovacao a ON a.titulo = t.id
                   LEFT JOIN nucleo_usuario u ON u.id = a.decidido_por
                  WHERE t.empresa = ?1 AND t.especie = 'Pagar' AND t.cancelado_em IS NULL
                    AND t.valor_original > ?2
                    AND EXISTS (SELECT 1 FROM financeiro_parcela p
                                 WHERE p.titulo = t.id AND p.estado IN ('Aberta','Parcial'))
                  ORDER BY CASE COALESCE(a.estado, 'Pendente')
                             WHEN 'Pendente' THEN 0 WHEN 'Rejeitada' THEN 1 ELSE 2 END,
                           6",
            )
            .map_err(persist)?;
        let itens = stmt
            .query_map(params![blob(ctx.empresa), lim.em_centavos()], |r| {
                let estado: Option<String> = r.get(6)?;
                Ok(ItemAprovacao {
                    titulo: id_de(r.get(0)?),
                    descricao: r.get(1)?,
                    contraparte: contraparte_join(&r.get::<_, String>(2)?, r.get(3)?),
                    valor: Dinheiro::centavos(r.get(4)?),
                    vencimento: data_de(r.get::<_, Option<i64>>(5)?.unwrap_or(0)),
                    estado: match estado.as_deref() {
                        Some("Aprovada") => EstadoAprovacao::Aprovada,
                        Some("Rejeitada") => EstadoAprovacao::Rejeitada,
                        _ => EstadoAprovacao::Pendente,
                    },
                    comentario: r.get(7)?,
                    decidido_por: r.get(8)?,
                    decidido_em: r.get::<_, Option<i64>>(9)?.map(Instante::de_micros),
                })
            })
            .map_err(persist)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)?;
        Ok(PainelAprovacoes {
            limite: Some(lim),
            itens,
        })
    }
}
