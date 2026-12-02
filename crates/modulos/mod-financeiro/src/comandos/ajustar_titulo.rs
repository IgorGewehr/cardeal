//! Corrigir um título: **cancelar** o que foi lançado errado e **alterar o vencimento** de uma
//! parcela em aberto (`docs/modulos/financeiro.md` §5).
//!
//! Cancelar nunca apaga: estorna no Razão o lançamento `Confirmado` de cada parcela e marca
//! parcelas e título como cancelados (`cancelado_em`). Parcela cancelada não aceita baixa — a
//! lição do `gestao-raiz`: baixar um título cancelado "ressuscitaria" a receita e mexeria no
//! saldo. Só o título lançado **no financeiro** (avulso ou de recorrência) se cancela aqui; o
//! que veio de compra, venda, OS ou renegociação se desfaz pela origem, senão estoque e
//! contabilidade ficariam desencontrados. Com baixa válida, o cancelamento é recusado: estornar
//! um recebimento ou pagamento de verdade é decisão à parte (`EstornarBaixa`), não efeito
//! colateral.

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
use crate::erros::ErroFinanceiro;
#[cfg(feature = "sqlite")]
use crate::eventos::{TituloCancelado, VencimentoAlterado};
#[cfg(feature = "sqlite")]
use crate::repositorio::RepositorioFinanceiro;
#[cfg(feature = "sqlite")]
use crate::titulo::EstadoParcela;

/// As origens de título que o próprio financeiro lança — as únicas que ele cancela.
#[cfg(feature = "sqlite")]
const ORIGENS_DO_FINANCEIRO: &[&str] = &[
    "avulso",
    "financeiro_recorrencia",
    crate::importacao::ORIGEM_IMPORTACAO,
];

/// O título foi lançado pelo próprio financeiro (o único que ele cancela, edita e exclui).
#[cfg(feature = "sqlite")]
pub(super) fn e_do_financeiro(origem: &str) -> bool {
    ORIGENS_DO_FINANCEIRO.contains(&origem)
}

/// De onde veio o título, para a mensagem de recusa.
#[cfg(feature = "sqlite")]
pub(super) fn origem_por_extenso(origem: &str) -> &'static str {
    match origem {
        "compras" => "da entrada de uma nota de compra (estorne a entrada em Compras)",
        "vendas" => "de uma venda",
        "pdv" => "do PDV",
        "os" | "os_peca" => "de uma ordem de serviço",
        "financeiro" => "de uma renegociação",
        _ => "de outro módulo",
    }
}

/// Cancela um título lançado errado, sem baixa.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CancelarTitulo {
    /// O título.
    pub titulo: Id,
    /// Por que (ao menos 10 caracteres; vai ao histórico do estorno).
    pub motivo: String,
}

/// O que o cancelamento devolve.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TituloFoiCancelado {
    /// O valor original do título.
    pub valor: Dinheiro,
    /// Quantas parcelas foram canceladas.
    pub parcelas: usize,
}

impl Comando for CancelarTitulo {
    type Saida = TituloFoiCancelado;
    const PERMISSAO: &'static str = "financeiro.titulo.cancelar";
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        // 1. Carregar.
        let mut titulo = RepositorioFinanceiro::novo(uow)
            .buscar_titulo(self.titulo)?
            .ok_or_else(|| Erro::nao_encontrado("título"))?;
        let parcelas = RepositorioFinanceiro::novo(uow).parcelas_do_titulo(titulo.id)?;

        // 2. Validar.
        let motivo = self.motivo.trim().to_owned();
        if motivo.chars().count() < 10 {
            return Err(Erro::de_dominio(&ErroFinanceiro::MotivoDoCancelamentoCurto));
        }
        if titulo.esta_cancelado() {
            return Err(Erro::de_dominio(&ErroFinanceiro::TituloJaCancelado));
        }
        if !ORIGENS_DO_FINANCEIRO.contains(&titulo.origem_modulo.as_str()) {
            return Err(Erro::de_dominio(&ErroFinanceiro::TituloDeOutraOrigem(
                origem_por_extenso(&titulo.origem_modulo),
            )));
        }
        for p in &parcelas {
            match p.estado {
                EstadoParcela::Aberta if p.valor_baixado.e_zero() => {}
                EstadoParcela::Cancelada => {}
                EstadoParcela::Renegociada => {
                    return Err(Erro::de_dominio(&ErroFinanceiro::TituloComMovimento(
                        "parcela renegociada (cancele o título novo da renegociação)",
                    )));
                }
                _ => {
                    return Err(Erro::de_dominio(&ErroFinanceiro::TituloComMovimento(
                        "recebimento ou pagamento registrado",
                    )));
                }
            }
        }

        // 3–5. Estorna, cancela e publica.
        let historico = format!("Cancelamento de título — {motivo}");
        let canceladas = cancelar_sem_baixa(&mut titulo, parcelas, &historico, motivo, ctx, uow)?;
        Ok(TituloFoiCancelado {
            valor: titulo.valor_original,
            parcelas: canceladas,
        })
    }
}

/// Estorna no Razão o `Confirmado` de cada parcela em aberto (um lançamento pode cobrir mais
/// de uma — estorna cada um uma vez), cancela parcelas e título (nunca apaga) e publica
/// [`TituloCancelado`]. Quem chama já garantiu que não sobrou baixa válida. Devolve quantas
/// parcelas cancelou.
#[cfg(feature = "sqlite")]
fn cancelar_sem_baixa(
    titulo: &mut crate::titulo::Titulo,
    parcelas: Vec<crate::titulo::Parcela>,
    historico: &str,
    motivo: String,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<usize> {
    let mut estornados: Vec<Id> = Vec::new();
    for lancamento in parcelas
        .iter()
        .filter(|p| p.estado == EstadoParcela::Aberta)
        .filter_map(|p| p.lancamento)
    {
        if estornados.contains(&lancamento) {
            continue;
        }
        let mut repo = cardeal_ledger::RepositorioRazao::novo(uow);
        cardeal_ledger::Razao::estornar(&mut repo, lancamento, historico, ctx.hoje())
            .map_err(|e| Erro::de_dominio(&e))?;
        estornados.push(lancamento);
    }

    let mut canceladas = 0;
    {
        let mut repo = RepositorioFinanceiro::novo(uow);
        for mut p in parcelas {
            if p.estado == EstadoParcela::Aberta {
                p.cancelar();
                repo.atualizar_parcela(&p)?;
                canceladas += 1;
            }
        }
        titulo.cancelar(ctx.agora);
        repo.atualizar_titulo_cancelado(titulo)?;
    }

    uow.publicar(TituloCancelado {
        titulo: titulo.id,
        valor: titulo.valor_original,
        motivo,
    })
    .map_err(|e| Erro::de_dominio(&e))?;
    Ok(canceladas)
}

/// O que [`desfazer_titulo_da_origem_comum`] desfez.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct TituloDesfeito {
    /// O título cancelado.
    pub titulo: Id,
    /// Quantos pagamentos/recebimentos foram estornados antes.
    pub baixas_estornadas: usize,
    /// Quanto eles somavam (o dinheiro que volta para a conta).
    pub valor_estornado: Dinheiro,
}

/// Desfaz o título que outro módulo lançou (`origem_modulo` + `origem_id`): estorna as baixas
/// que ele tiver, estorna o lançamento de cada parcela e cancela parcelas e título — o caminho
/// "pela origem" que o [`CancelarTitulo`] aponta (o estorno da entrada de uma nota de compra).
/// Nunca apaga. Quem chama decide antes se estornar pagamento é aceitável. `Ok(None)` se a
/// origem não tem título vivo.
///
/// # Errors
/// [`ErroFinanceiro::TituloComMovimento`] se alguma parcela foi renegociada (a dívida vive no
/// título novo); os erros de [`super::estornar_baixa_comum`] e do Razão.
#[cfg(feature = "sqlite")]
pub fn desfazer_titulo_da_origem_comum(
    origem_modulo: &str,
    origem_id: Id,
    historico: &str,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<Option<TituloDesfeito>> {
    let Some(titulo) =
        crate::consultas::titulo_da_origem(uow.conexao(), ctx.empresa, origem_modulo, origem_id)?
            .filter(|t| !t.esta_cancelado())
    else {
        return Ok(None);
    };
    desfazer_titulo_comum(titulo, historico, ctx, uow).map(Some)
}

/// Estorna as baixas do título, estorna o lançamento de cada parcela e cancela parcelas e
/// título. O corpo de [`desfazer_titulo_da_origem_comum`] e da exclusão pela lista.
///
/// # Errors
/// Os de [`desfazer_titulo_da_origem_comum`].
#[cfg(feature = "sqlite")]
pub(super) fn desfazer_titulo_comum(
    mut titulo: crate::titulo::Titulo,
    historico: &str,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<TituloDesfeito> {
    let parcelas = RepositorioFinanceiro::novo(uow).parcelas_do_titulo(titulo.id)?;
    if parcelas
        .iter()
        .any(|p| p.estado == EstadoParcela::Renegociada)
    {
        return Err(Erro::de_dominio(&ErroFinanceiro::TituloComMovimento(
            "parcela renegociada (cancele o título novo da renegociação)",
        )));
    }
    let valor_estornado: Dinheiro = parcelas.iter().map(|p| p.valor_baixado).sum();
    let mut baixas_estornadas = 0;
    for p in &parcelas {
        for baixa in RepositorioFinanceiro::novo(uow).baixas_nao_estornadas_da_parcela(p.id)? {
            super::estornar_baixa_comum(baixa, historico, ctx, uow)?;
            baixas_estornadas += 1;
        }
    }
    // As parcelas voltaram a `Aberta` com o estorno das baixas: relê antes de cancelar.
    let parcelas = RepositorioFinanceiro::novo(uow).parcelas_do_titulo(titulo.id)?;
    cancelar_sem_baixa(
        &mut titulo,
        parcelas,
        historico,
        historico.to_owned(),
        ctx,
        uow,
    )?;
    Ok(TituloDesfeito {
        titulo: titulo.id,
        baixas_estornadas,
        valor_estornado,
    })
}

/// Muda o vencimento de uma parcela em aberto (ou com baixa parcial) — o fornecedor que
/// prorrogou, o cliente que combinou outra data. Vale para título de qualquer origem: o
/// vencimento é da cobrança, não do fato que gerou o título.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AlterarVencimento {
    /// A parcela.
    pub parcela: Id,
    /// O novo vencimento.
    pub vencimento: Data,
}

impl Comando for AlterarVencimento {
    type Saida = ();
    const PERMISSAO: &'static str = "financeiro.titulo.editar";
    const RISCO: Risco = Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, _ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        alterar_vencimento_comum(self.parcela, self.vencimento, uow)
    }
}

/// O corpo de [`AlterarVencimento`] (também usado por `EditarTitulo`).
///
/// # Errors
/// Parcela que não aceita baixa, título cancelado ou vencimento antes da emissão.
#[cfg(feature = "sqlite")]
pub(super) fn alterar_vencimento_comum(
    parcela: Id,
    vencimento: Data,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<()> {
    {
        // 1. Carregar.
        let mut parcela = RepositorioFinanceiro::novo(uow)
            .buscar_parcela(parcela)?
            .ok_or_else(|| Erro::nao_encontrado("parcela"))?;
        let titulo = RepositorioFinanceiro::novo(uow)
            .buscar_titulo(parcela.titulo)?
            .ok_or_else(|| Erro::nao_encontrado("título"))?;

        // 2. Validar.
        if titulo.esta_cancelado() || !parcela.estado.aceita_baixa() {
            return Err(Erro::de_dominio(&ErroFinanceiro::ParcelaNaoBaixavel(
                parcela.estado,
            )));
        }
        if vencimento < titulo.emissao {
            return Err(Erro::de_dominio(&ErroFinanceiro::VencimentoAntesDaEmissao(
                titulo.emissao,
            )));
        }
        if vencimento == parcela.vencimento {
            return Ok(());
        }
        let anterior = parcela.vencimento;
        parcela.vencimento = vencimento;
        parcela.versao = parcela.versao.proxima();

        // 4. Persistir.
        RepositorioFinanceiro::novo(uow).atualizar_vencimento(&parcela)?;

        // 5. Publicar.
        uow.publicar(VencimentoAlterado {
            parcela: parcela.id,
            de: anterior,
            para: parcela.vencimento,
        })
        .map_err(|e| Erro::de_dominio(&e))
    }
}
