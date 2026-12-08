//! Corrigir e encerrar uma regra de recorrência (`docs/modulos/financeiro.md` §11.7).
//!
//! - **Editar** ([`EditarRecorrencia`]): descrição, valor, dia, fim e categoria da regra. Vale
//!   para o que ainda vai nascer; as contas já geradas ficam como estão (cada uma se corrige
//!   pela própria parcela, com `EditarTitulo`).
//! - **Encerrar** ([`EncerrarRecorrencia`]): a regra para de gerar contas. Com
//!   `cancelar_futuras`, as contas já geradas que vencem de hoje em diante e não têm nenhuma
//!   baixa são canceladas também (o Razão estorna, nada some do histórico); as pagas e as
//!   vencidas ficam.

use cardeal_kernel::{Data, Dinheiro, Id};
#[cfg(feature = "sqlite")]
use cardeal_kernel::{Erro, Resultado};
use cardeal_modkit::Comando;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::Risco;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use crate::recorrencia::TipoValor;
#[cfg(feature = "sqlite")]
use crate::repositorio::RepositorioFinanceiro;
#[cfg(feature = "sqlite")]
use crate::titulo::EstadoParcela;

/// Corrige os dados de uma regra de recorrência.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditarRecorrencia {
    /// A regra.
    pub recorrencia: Id,
    /// A descrição nova.
    pub descricao: String,
    /// O valor novo de cada ocorrência (só numa regra de valor fixo).
    pub valor_fixo: Option<Dinheiro>,
    /// O dia de referência novo (dia do mês ou da semana, conforme a periodicidade).
    pub dia_referencia: Option<u8>,
    /// A última data em que a regra vale (`None` = sem fim).
    pub fim: Option<Data>,
    /// A categoria.
    pub categoria: Option<Id>,
}

impl Comando for EditarRecorrencia {
    type Saida = ();
    const PERMISSAO: &'static str = "financeiro.recorrencia.criar";
    const RISCO: Risco = Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, _ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        // 1. Carregar.
        let mut regra = RepositorioFinanceiro::novo(uow)
            .buscar_recorrencia(self.recorrencia)?
            .ok_or_else(|| Erro::nao_encontrado("recorrência"))?;

        // 2. Validar (a regra inteira, depois de aplicar a edição).
        self.descricao.trim().clone_into(&mut regra.descricao);
        if regra.tipo_valor == TipoValor::Fixo {
            regra.valor_fixo = self.valor_fixo;
        }
        regra.dia_referencia = self.dia_referencia;
        regra.fim = self.fim;
        regra.categoria = self.categoria;
        regra.validar().map_err(|e| Erro::de_dominio(&e))?;
        regra.versao = regra.versao.proxima();

        // 3. Persistir.
        RepositorioFinanceiro::novo(uow).atualizar_recorrencia(&regra)
    }
}

/// Encerra uma regra de recorrência.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EncerrarRecorrencia {
    /// A regra.
    pub recorrencia: Id,
    /// Cancela também as contas já geradas que vencem de hoje em diante e não têm baixa.
    pub cancelar_futuras: bool,
}

/// O que o encerramento devolve.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct RecorrenciaEncerrada {
    /// Quantas contas futuras foram canceladas.
    pub contas_canceladas: usize,
    /// Quanto elas somavam.
    pub valor_cancelado: Dinheiro,
}

impl Comando for EncerrarRecorrencia {
    type Saida = RecorrenciaEncerrada;
    const PERMISSAO: &'static str = "financeiro.recorrencia.criar";
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        // 1. Carregar.
        let mut regra = RepositorioFinanceiro::novo(uow)
            .buscar_recorrencia(self.recorrencia)?
            .ok_or_else(|| Erro::nao_encontrado("recorrência"))?;

        // 2. A regra para de gerar (idempotente: encerrar uma já encerrada só cancela as
        //    futuras, se pedido).
        if regra.ativa {
            regra.ativa = false;
            regra.versao = regra.versao.proxima();
            RepositorioFinanceiro::novo(uow).atualizar_recorrencia(&regra)?;
        }

        let mut saida = RecorrenciaEncerrada::default();
        if !self.cancelar_futuras {
            return Ok(saida);
        }

        // 3. As contas futuras sem baixa: canceladas (o Razão estorna os lançamentos).
        let hoje = ctx.hoje();
        let titulos = RepositorioFinanceiro::novo(uow).titulos_da_recorrencia(regra.id)?;
        for id in titulos {
            let repo = RepositorioFinanceiro::novo(uow);
            let Some(titulo) = repo.buscar_titulo(id)? else {
                continue;
            };
            if titulo.esta_cancelado() {
                continue;
            }
            let parcelas = repo.parcelas_do_titulo(id)?;
            let futura_sem_baixa = !parcelas.is_empty()
                && parcelas.iter().all(|p| {
                    p.estado == EstadoParcela::Aberta
                        && p.valor_baixado.e_zero()
                        && p.vencimento >= hoje
                });
            if !futura_sem_baixa {
                continue;
            }
            let valor = titulo.valor_original;
            super::ajustar_titulo::desfazer_titulo_comum(
                titulo,
                "Recorrência encerrada",
                ctx,
                uow,
            )?;
            saida.contas_canceladas += 1;
            saida.valor_cancelado += valor;
        }
        Ok(saida)
    }
}
