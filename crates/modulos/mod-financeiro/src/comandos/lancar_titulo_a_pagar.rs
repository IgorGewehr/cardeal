//! Lança um título a pagar avulso — o espelho de [`LancarTituloAReceber`].
//!
//! Receituário (`docs/modulos/financeiro.md` §7): D Despesa administrativa · C Fornecedores
//! (a obrigação existe; o dinheiro ainda não saiu).
//!
//! [`LancarTituloAReceber`]: super::LancarTituloAReceber

#[cfg(feature = "sqlite")]
use cardeal_kernel::Resultado;
use cardeal_kernel::{Data, Dinheiro, Id};
#[cfg(feature = "sqlite")]
use cardeal_ledger::{Contraparte, PapelConta};
use cardeal_modkit::Comando;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::Risco;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use crate::comandos::quitado_agora;
use crate::comandos::quitado_agora::QuitadoAgora;
#[cfg(feature = "sqlite")]
use crate::comandos::{lancar_titulo_comum, DadosLancamentoTitulo};
#[cfg(feature = "sqlite")]
use crate::titulo::EspecieTitulo;

/// Lança um título a pagar com uma ou mais parcelas.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LancarTituloAPagar {
    /// O fornecedor credor. Opcional — pedido explícito do usuário: lançar um título avulso
    /// não deve exigir uma pessoa cadastrada (ex.: uma despesa genérica sem fornecedor
    /// identificado).
    pub fornecedor: Option<Id>,
    /// O valor total (soma das parcelas).
    pub valor_total: Dinheiro,
    /// A data de emissão.
    pub emissao: Data,
    /// Quantas parcelas (1..=360).
    pub parcelas: u16,
    /// O vencimento da primeira parcela.
    pub primeiro_vencimento: Data,
    /// Dias entre parcelas consecutivas.
    pub intervalo_dias: i32,
    /// Observação livre.
    pub observacao: Option<String>,
    /// Categoria de relatório, opcional — "Aluguel", "Internet" (não afeta a contabilização,
    /// só alimenta gráficos de custo por categoria/mês).
    pub categoria: Option<Id>,
    /// `Some` = já foi pago agora (uma parcela só, baixada na emissão, no mesmo COMMIT);
    /// `None` = fica em aberto até a baixa.
    pub quitado_agora: Option<QuitadoAgora>,
}

/// O que o comando devolve.
#[derive(Debug, Serialize, Deserialize)]
pub struct TituloAPagarLancado {
    /// O título criado.
    pub titulo: Id,
    /// As parcelas, em ordem.
    pub parcelas: Vec<Id>,
    /// Os lançamentos `Confirmado` gerados, um por parcela.
    pub lancamentos: Vec<Id>,
}

impl Comando for LancarTituloAPagar {
    type Saida = TituloAPagarLancado;
    const PERMISSAO: &'static str = "financeiro.pagar.criar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        if self.quitado_agora.is_some() {
            quitado_agora::validar(EspecieTitulo::Pagar, self.parcelas, ctx)?;
        }
        let g = lancar_titulo_comum(
            DadosLancamentoTitulo {
                especie: EspecieTitulo::Pagar,
                contraparte: self.fornecedor.map(Contraparte::Fornecedor),
                valor_total: self.valor_total,
                emissao: self.emissao,
                parcelas: self.parcelas,
                primeiro_vencimento: self.primeiro_vencimento,
                intervalo_dias: self.intervalo_dias,
                cronograma: None,
                centro_custo: None,
                observacao: self.observacao,
                categoria: self.categoria,
                origem_modulo: "avulso",
                origem_id: None,
                papel_contraparte: PapelConta::Fornecedores,
                papel_resultado: PapelConta::DespesaAdministrativa,
            },
            ctx,
            uow,
        )?;
        if let Some(q) = self.quitado_agora {
            quitado_agora::quitar(
                EspecieTitulo::Pagar,
                g.parcelas.first().copied(),
                self.valor_total,
                self.emissao,
                q,
                ctx,
                uow,
            )?;
        }
        Ok(TituloAPagarLancado {
            titulo: g.titulo,
            parcelas: g.parcelas,
            lancamentos: g.lancamentos,
        })
    }
}
