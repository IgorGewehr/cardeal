//! O lançamento avulso **completo** da tela do Financeiro: o que os comandos
//! [`LancarTituloAPagar`]/[`LancarTituloAReceber`] fazem, mais as parcelas uma a uma (cada
//! vencimento e valor editáveis antes de salvar) e o centro de custo. Os comandos antigos
//! continuam como são — vendas, compras e OS não precisam dos dois campos.
//!
//! [`LancarTituloAPagar`]: super::LancarTituloAPagar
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
use crate::comandos::{TituloAPagarLancado, TituloAReceberLancado};
#[cfg(feature = "sqlite")]
use crate::titulo::EspecieTitulo;

/// Lança um título a pagar com cronograma e centro de custo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LancarTituloAPagarCompleto {
    /// O favorecido, se houver.
    pub fornecedor: Option<Id>,
    /// O valor total (soma das parcelas).
    pub valor_total: Dinheiro,
    /// A data da operação (competência).
    pub emissao: Data,
    /// Quantas parcelas (ignorado quando há `cronograma`).
    pub parcelas: u16,
    /// O vencimento da primeira parcela.
    pub primeiro_vencimento: Data,
    /// Dias entre parcelas.
    pub intervalo_dias: i32,
    /// As parcelas uma a uma (vencimento, valor); soma = `valor_total`.
    pub cronograma: Option<Vec<(Data, Dinheiro)>>,
    /// Observação livre.
    pub observacao: Option<String>,
    /// Categoria de relatório.
    pub categoria: Option<Id>,
    /// Centro de custo.
    pub centro_custo: Option<Id>,
    /// Já pago agora (parcela única).
    pub quitado_agora: Option<QuitadoAgora>,
}

impl Comando for LancarTituloAPagarCompleto {
    type Saida = TituloAPagarLancado;
    const PERMISSAO: &'static str = "financeiro.pagar.criar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        let g = lancar(
            EspecieTitulo::Pagar,
            self.fornecedor.map(Contraparte::Fornecedor),
            DadosComuns {
                valor_total: self.valor_total,
                emissao: self.emissao,
                parcelas: self.parcelas,
                primeiro_vencimento: self.primeiro_vencimento,
                intervalo_dias: self.intervalo_dias,
                cronograma: self.cronograma,
                observacao: self.observacao,
                categoria: self.categoria,
                centro_custo: self.centro_custo,
                quitado_agora: self.quitado_agora,
            },
            ctx,
            uow,
        )?;
        Ok(TituloAPagarLancado {
            titulo: g.titulo,
            parcelas: g.parcelas,
            lancamentos: g.lancamentos,
        })
    }
}

/// Lança um título a receber com cronograma e centro de custo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LancarTituloAReceberCompleto {
    /// O cliente, se houver.
    pub cliente: Option<Id>,
    /// O valor total (soma das parcelas).
    pub valor_total: Dinheiro,
    /// A data da operação (competência).
    pub emissao: Data,
    /// Quantas parcelas (ignorado quando há `cronograma`).
    pub parcelas: u16,
    /// O vencimento da primeira parcela.
    pub primeiro_vencimento: Data,
    /// Dias entre parcelas.
    pub intervalo_dias: i32,
    /// As parcelas uma a uma (vencimento, valor); soma = `valor_total`.
    pub cronograma: Option<Vec<(Data, Dinheiro)>>,
    /// Observação livre.
    pub observacao: Option<String>,
    /// Categoria de relatório.
    pub categoria: Option<Id>,
    /// Centro de custo.
    pub centro_custo: Option<Id>,
    /// Já recebido agora (parcela única).
    pub quitado_agora: Option<QuitadoAgora>,
}

impl Comando for LancarTituloAReceberCompleto {
    type Saida = TituloAReceberLancado;
    const PERMISSAO: &'static str = "financeiro.receber.criar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        let g = lancar(
            EspecieTitulo::Receber,
            self.cliente.map(Contraparte::Cliente),
            DadosComuns {
                valor_total: self.valor_total,
                emissao: self.emissao,
                parcelas: self.parcelas,
                primeiro_vencimento: self.primeiro_vencimento,
                intervalo_dias: self.intervalo_dias,
                cronograma: self.cronograma,
                observacao: self.observacao,
                categoria: self.categoria,
                centro_custo: self.centro_custo,
                quitado_agora: self.quitado_agora,
            },
            ctx,
            uow,
        )?;
        Ok(TituloAReceberLancado {
            titulo: g.titulo,
            parcelas: g.parcelas,
            lancamentos: g.lancamentos,
        })
    }
}

#[cfg(feature = "sqlite")]
struct DadosComuns {
    valor_total: Dinheiro,
    emissao: Data,
    parcelas: u16,
    primeiro_vencimento: Data,
    intervalo_dias: i32,
    cronograma: Option<Vec<(Data, Dinheiro)>>,
    observacao: Option<String>,
    categoria: Option<Id>,
    centro_custo: Option<Id>,
    quitado_agora: Option<QuitadoAgora>,
}

#[cfg(feature = "sqlite")]
fn lancar(
    especie: EspecieTitulo,
    contraparte: Option<Contraparte>,
    d: DadosComuns,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<crate::comandos::TituloGravado> {
    let parcelas = d
        .cronograma
        .as_ref()
        .map_or(d.parcelas, |c| u16::try_from(c.len()).unwrap_or(u16::MAX));
    if d.quitado_agora.is_some() {
        quitado_agora::validar(especie, parcelas, ctx)?;
    }
    let (papel_contraparte, papel_resultado) = match especie {
        EspecieTitulo::Receber => (PapelConta::ClientesAReceber, PapelConta::OutrasReceitas),
        EspecieTitulo::Pagar => (PapelConta::Fornecedores, PapelConta::DespesaAdministrativa),
    };
    let g = lancar_titulo_comum(
        DadosLancamentoTitulo {
            especie,
            contraparte,
            valor_total: d.valor_total,
            emissao: d.emissao,
            parcelas: d.parcelas,
            primeiro_vencimento: d.primeiro_vencimento,
            intervalo_dias: d.intervalo_dias,
            cronograma: d.cronograma,
            centro_custo: d.centro_custo,
            observacao: d.observacao,
            categoria: d.categoria,
            origem_modulo: "avulso",
            origem_id: None,
            papel_contraparte,
            papel_resultado,
        },
        ctx,
        uow,
    )?;
    if let Some(q) = d.quitado_agora {
        quitado_agora::quitar(
            especie,
            g.parcelas.first().copied(),
            d.valor_total,
            d.emissao,
            q,
            ctx,
            uow,
        )?;
    }
    Ok(g)
}
