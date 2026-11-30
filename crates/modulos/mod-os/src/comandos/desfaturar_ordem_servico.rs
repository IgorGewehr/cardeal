//! Desfatura a ordem de serviço: reverte o título/lançamento gerados no financeiro e volta a
//! `Concluida` — o oposto de [`crate::comandos::FaturarOrdemServico`], para corrigir uma OS
//! faturada com valor/serviço errado sem repetir o trâmite técnico inteiro.
//!
//! `docs/modulos/os.md` §5 e §7. Reaproveita `mod_financeiro::estornar_baixa_comum` (reverte
//! qualquer baixa já dada — seja `pago_no_ato` no faturamento, seja uma baixa manual dada
//! depois pela tela de Financeiro) e `Razao::estornar` (reverte o lançamento combinado
//! receita+CMV) — mesma decisão de arquitetura documentada em `faturar_ordem_servico.rs`: a
//! OS chama `mod_financeiro` direto, na mesma transação, em vez de ir pelo despacho de
//! `Comando` (`docs/contratos-internos.md` §7 regra 2).
//!
//! Nunca apaga título/parcela/lançamento — só cancela/estorna, preservando o rastro contábil
//! (mesma convenção de `EstornarBaixa`/`RenegociarTitulo`). Não mexe em estoque: a peça já foi
//! baixada do estoque físico em `AplicarPeca`, no momento da aplicação — o faturamento (e
//! portanto o desfaturamento) nunca tocou nisso.

use cardeal_kernel::Id;
#[cfg(feature = "sqlite")]
use cardeal_kernel::{Erro, Resultado};
#[cfg(feature = "sqlite")]
use cardeal_ledger::Razao;
#[cfg(feature = "sqlite")]
use cardeal_ledger::RepositorioRazao;
use cardeal_modkit::Comando;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::Risco;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use mod_financeiro::{estornar_baixa_comum, titulo_da_origem, RepositorioFinanceiro};
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use crate::comandos::carregar_ordem;
#[cfg(feature = "sqlite")]
use crate::eventos::OrdemDesfaturada;
#[cfg(feature = "sqlite")]
use crate::repositorio::RepositorioOs;

/// Desfatura a ordem de serviço.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DesfaturarOrdemServico {
    /// A ordem de serviço.
    pub ordem_servico: Id,
}

/// O que o comando devolve.
#[derive(Debug, Serialize, Deserialize)]
pub struct OrdemServicoDesfaturada {
    /// O título que foi cancelado, se havia um (uma OS de cortesia não gera título).
    pub titulo: Option<Id>,
    /// Quantas baixas foram estornadas antes de cancelar o título.
    pub baixas_estornadas: usize,
}

impl Comando for DesfaturarOrdemServico {
    type Saida = OrdemServicoDesfaturada;
    const PERMISSAO: &'static str = "os.desfaturar";
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        // 1. Carregar.
        let mut os = carregar_ordem(uow, self.ordem_servico)?;
        let titulo = titulo_da_origem(uow.conexao(), ctx.empresa, "os", os.id)?
            .filter(|t| !t.esta_cancelado());

        // 2. Validar (domínio puro): transiciona Faturada -> Concluida.
        os.desfaturar().map_err(|e| Erro::de_dominio(&e))?;
        // A garantia é de uma OS faturada: com atendimento lançado, desfaturar deixaria peças
        // trocadas, devoluções e títulos do fornecedor presos a uma OS que voltou a "Concluída".
        if crate::garantia::tem_garantia(uow.conexao(), ctx.empresa, os.id)? {
            return Err(Erro::novo(
                cardeal_kernel::CodigoErro::REGRA_VIOLADA,
                "esta OS tem garantia acionada — não dá para desfaturar",
            ));
        }
        // A nota fiscal da OS (NFS-e da mão de obra, NFC-e das peças) que vale ou está a
        // caminho barra o desfaturamento: a OS voltaria a "Concluída" com a nota emitida.
        // Quem sabe das notas é o `mod-fiscal`, pelo recurso que a distribuição injeta.
        if let Ok(notas) = ctx.recurso::<NotasFiscaisDaOs>() {
            if let Some(motivo) = notas.impedimento(uow.conexao(), ctx.empresa, os.id)? {
                return Err(Erro::novo(
                    cardeal_kernel::CodigoErro::REGRA_VIOLADA,
                    motivo,
                ));
            }
        }

        // 3. Reverter o financeiro, se houve cobrança.
        let mut baixas_estornadas = 0usize;
        let titulo_id = if let Some(mut titulo) = titulo {
            let parcelas = RepositorioFinanceiro::novo(uow).parcelas_do_titulo(titulo.id)?;

            for parcela in &parcelas {
                for baixa in
                    RepositorioFinanceiro::novo(uow).baixas_nao_estornadas_da_parcela(parcela.id)?
                {
                    estornar_baixa_comum(baixa, "Desfaturamento da ordem de serviço", ctx, uow)?;
                    baixas_estornadas += 1;
                }
            }

            // Cancela as parcelas e o título — nunca apaga a linha.
            let mut repo = RepositorioFinanceiro::novo(uow);
            for mut parcela in parcelas {
                parcela.cancelar();
                repo.atualizar_parcela(&parcela)?;
            }
            titulo.cancelar(ctx.agora);
            repo.atualizar_titulo_cancelado(&titulo)?;

            Some(titulo.id)
        } else {
            None
        };

        // 4. Reverter o lançamento do faturamento (receita + CMV). Procurado pela origem, não
        // pelo título: a OS de garantia (nada cobrado, peça com custo) lança o CMV sem gerar
        // título, e esse custo também tem de voltar — senão refaturar o lançaria duas vezes.
        for lancamento in lancamentos_do_faturamento(uow.conexao(), ctx.empresa, os.id)? {
            let mut repo = RepositorioRazao::novo(uow);
            Razao::estornar(
                &mut repo,
                lancamento,
                "Desfaturamento da ordem de serviço",
                ctx.hoje(),
            )
            .map_err(|e| Erro::de_dominio(&e))?;
        }

        // 5. Persistir.
        RepositorioOs::novo(uow).atualizar_ordem(&os)?;

        // 6. Publicar.
        uow.publicar(OrdemDesfaturada {
            ordem_servico: os.id,
            titulo: titulo_id,
        })
        .map_err(|e| Erro::de_dominio(&e))?;

        Ok(OrdemServicoDesfaturada {
            titulo: titulo_id,
            baixas_estornadas,
        })
    }
}

/// Os lançamentos do faturamento da OS que ainda valem (nem estornados, nem estornos) — o
/// receituário (`crate::receituario`) é o único que lança com a origem `os/ordem_servico`.
/// O `mod-fiscal` usa o último como a origem da NFC-e das peças (um por faturamento).
///
/// # Errors
/// Erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn lancamentos_do_faturamento(
    c: &rusqlite::Connection,
    empresa: Id,
    ordem: Id,
) -> Resultado<Vec<Id>> {
    use crate::repositorio::{blob, id_de, persist};
    let mut stmt = c
        .prepare(
            "SELECT id FROM razao_lancamento
             WHERE empresa = ?1 AND origem_modulo = 'os' AND origem_tipo = 'ordem_servico'
               AND origem_id = ?2 AND estado <> 'Estornado' AND estorna IS NULL
             ORDER BY numero",
        )
        .map_err(persist)?;
    let ids = stmt
        .query_map(rusqlite::params![blob(empresa), blob(ordem)], |r| {
            r.get::<_, Vec<u8>>(0)
        })
        .map_err(persist)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(persist)?;
    Ok(ids.into_iter().map(id_de).collect())
}

/// O que impede desfaturar uma OS por causa das notas fiscais dela — o `mod-fiscal` monta (ele
/// depende da OS, não o contrário) e a distribuição injeta como recurso
/// ([`cardeal_modkit::Recursos`]). Sem o recurso, nada impede (instalação sem fiscal).
#[cfg(feature = "sqlite")]
pub struct NotasFiscaisDaOs(Box<Consulta>);

#[cfg(feature = "sqlite")]
type Consulta =
    dyn Fn(&rusqlite::Connection, Id, Id) -> Resultado<Option<String>> + Send + Sync + 'static;

#[cfg(feature = "sqlite")]
impl NotasFiscaisDaOs {
    /// A partir da função `(conexão, empresa, ordem) -> motivo`, que devolve `Some` com a frase
    /// para o usuário quando há nota que impede.
    pub fn nova(
        f: impl Fn(&rusqlite::Connection, Id, Id) -> Resultado<Option<String>> + Send + Sync + 'static,
    ) -> Self {
        Self(Box::new(f))
    }

    /// O motivo que impede desfaturar a OS, se há.
    ///
    /// # Errors
    /// Erro do SQLite.
    pub fn impedimento(
        &self,
        c: &rusqlite::Connection,
        empresa: Id,
        ordem: Id,
    ) -> Resultado<Option<String>> {
        (self.0)(c, empresa, ordem)
    }
}

#[cfg(feature = "sqlite")]
impl std::fmt::Debug for NotasFiscaisDaOs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NotasFiscaisDaOs")
    }
}
