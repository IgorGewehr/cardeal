//! Editar e excluir uma conta a pagar/receber pela lista do financeiro.
//!
//! - **Editar** ([`EditarTitulo`]): a partir de uma parcela, muda o vencimento dela, a
//!   observação, com quem, a categoria e o valor dela. Vencimento e observação valem para
//!   qualquer origem (são da cobrança). O que mexe no Razão (valor, com quem, categoria) só no
//!   título lançado pelo próprio financeiro e sem baixa: os lançamentos das parcelas são
//!   estornados e lançados de novo, nas mesmas contas (a de resultado muda só se a categoria
//!   nova apontar outra conta do plano). Nunca se edita um lançamento do Razão.
//! - **Excluir** ([`ExcluirTitulo`]): o "apagar" de quem manda na empresa. Estorna as baixas
//!   que houver e cancela o título (o Razão estorna, nada some do histórico); a conta sai das
//!   listas. Só o título do financeiro: o que veio de compra, venda ou OS se desfaz pela origem.

use cardeal_kernel::{Data, Dinheiro, Id};
#[cfg(feature = "sqlite")]
use cardeal_kernel::{Erro, Resultado};
use cardeal_ledger::Contraparte;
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
use crate::repositorio::RepositorioFinanceiro;
#[cfg(feature = "sqlite")]
use crate::titulo::{EspecieTitulo, EstadoParcela};

/// Edita uma conta a partir de uma das suas parcelas.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditarTitulo {
    /// A parcela editada (o valor e o vencimento são dela).
    pub parcela: Id,
    /// O novo vencimento da parcela.
    pub vencimento: Data,
    /// O novo valor da parcela.
    pub valor: Dinheiro,
    /// Com quem (o título todo).
    pub contraparte: Option<Contraparte>,
    /// A categoria (o título todo).
    pub categoria: Option<Id>,
    /// A descrição/observação (o título todo).
    pub observacao: Option<String>,
}

impl Comando for EditarTitulo {
    type Saida = ();
    const PERMISSAO: &'static str = "financeiro.titulo.editar";
    const RISCO: Risco = Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        // 1. Carregar.
        let parcela = RepositorioFinanceiro::novo(uow)
            .buscar_parcela(self.parcela)?
            .ok_or_else(|| Erro::nao_encontrado("parcela"))?;
        let mut titulo = RepositorioFinanceiro::novo(uow)
            .buscar_titulo(parcela.titulo)?
            .ok_or_else(|| Erro::nao_encontrado("título"))?;

        // 2. Validar.
        if titulo.esta_cancelado() || !parcela.estado.aceita_baixa() {
            return Err(Erro::de_dominio(&ErroFinanceiro::ParcelaNaoBaixavel(
                parcela.estado,
            )));
        }
        let do_financeiro = super::ajustar_titulo::e_do_financeiro(&titulo.origem_modulo);
        // Zero só na conta de outra origem: dispensar o que falta é abater o saldo todo.
        if self.valor.e_negativo() || (do_financeiro && !self.valor.e_positivo()) {
            return Err(Erro::de_dominio(&ErroFinanceiro::ValorInvalido));
        }
        let observacao = self
            .observacao
            .map(|o| o.trim().to_owned())
            .filter(|o| !o.is_empty());
        let mexe_no_razao = self.valor != parcela.valor
            || self.contraparte != titulo.contraparte
            || self.categoria != titulo.categoria;
        // Conta de outra origem (OS, venda, compra): o lançamento é da origem (o da OS junta
        // receita e custo das peças) e não se refaz aqui. O valor só **diminui** — o acordo com
        // o cliente, o desconto do fornecedor —, e a diferença vira um abatimento: uma baixa
        // sem dinheiro em Descontos concedidos (a receber) ou Outras receitas (a pagar), como
        // a devolução faz. Fica no histórico da parcela e se estorna como qualquer baixa.
        let abatimento = if !do_financeiro && self.valor != parcela.valor {
            if self.contraparte != titulo.contraparte || self.categoria != titulo.categoria {
                return Err(Erro::de_dominio(&ErroFinanceiro::TituloDeOutraOrigem(
                    "de outro módulo: aqui mudam o valor (para menos), o vencimento e a descrição",
                )));
            }
            if self.valor > parcela.valor {
                return Err(Erro::de_dominio(&ErroFinanceiro::TituloDeOutraOrigem(
                    "de outro módulo: para cobrar mais, mude na origem (a OS, a venda, a nota)",
                )));
            }
            if self.valor < parcela.valor_baixado {
                return Err(Erro::de_dominio(&ErroFinanceiro::TituloComMovimento(
                    "o valor novo é menor que o já recebido ou pago (estorne a baixa antes)",
                )));
            }
            Some(parcela.valor - self.valor)
        } else {
            None
        };
        let mexe_no_razao = mexe_no_razao && abatimento.is_none();
        if mexe_no_razao {
            if !do_financeiro {
                return Err(Erro::de_dominio(&ErroFinanceiro::TituloDeOutraOrigem(
                    "de outro módulo: aqui mudam o valor (para menos), o vencimento e a descrição",
                )));
            }
            let parcelas = RepositorioFinanceiro::novo(uow).parcelas_do_titulo(titulo.id)?;
            if parcelas.iter().any(|p| {
                !matches!(p.estado, EstadoParcela::Aberta | EstadoParcela::Cancelada)
                    || p.valor_baixado.e_positivo()
            }) {
                return Err(Erro::de_dominio(&ErroFinanceiro::TituloComMovimento(
                    "pagamento ou recebimento registrado (estorne a baixa para mudar o valor)",
                )));
            }
        }

        // 3. Vencimento (qualquer origem): o mesmo comando de sempre.
        if self.vencimento != parcela.vencimento {
            super::ajustar_titulo::alterar_vencimento_comum(parcela.id, self.vencimento, uow)?;
        }

        // 4. Razão: estorna e relança as parcelas, nas mesmas contas.
        titulo.observacao = observacao;
        if mexe_no_razao {
            titulo.contraparte = self.contraparte;
            // Só a categoria trocada por outra aponta conta nova; tirar a categoria mantém a conta.
            let nova_categoria = self
                .categoria
                .filter(|_| self.categoria != titulo.categoria);
            titulo.categoria = self.categoria;
            relancar(
                &mut titulo,
                self.parcela,
                self.valor,
                nova_categoria,
                ctx,
                uow,
            )?;
        }
        if let Some(x) = abatimento {
            abater_diferenca(&titulo, self.parcela, x, ctx, uow)?;
        }
        titulo.versao = titulo.versao.proxima();
        RepositorioFinanceiro::novo(uow).atualizar_dados_do_titulo(&titulo)
    }
}

/// Abate `x` da parcela de uma conta de outra origem (o valor combinado a menos).
#[cfg(feature = "sqlite")]
fn abater_diferenca(
    titulo: &crate::titulo::Titulo,
    parcela: Id,
    x: Dinheiro,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<()> {
    use cardeal_ledger::{Contas, PapelConta, RepositorioRazao};

    // Relê: o vencimento pode ter acabado de mudar.
    let mut p = RepositorioFinanceiro::novo(uow)
        .buscar_parcela(parcela)?
        .ok_or_else(|| Erro::nao_encontrado("parcela"))?;
    let saldo = p.valor - p.valor_baixado;
    let contas = {
        let repo = RepositorioRazao::novo(uow);
        let contas = Contas::nova(&repo, ctx.empresa);
        let (divida, contrapartida) = match titulo.especie {
            EspecieTitulo::Receber => (
                PapelConta::ClientesAReceber,
                PapelConta::DescontosConcedidos,
            ),
            EspecieTitulo::Pagar => (PapelConta::Fornecedores, PapelConta::OutrasReceitas),
        };
        (
            contas.papel(divida).map_err(|e| Erro::de_dominio(&e))?,
            contas
                .papel(contrapartida)
                .map_err(|e| Erro::de_dominio(&e))?,
        )
    };
    let historico = match titulo.especie {
        EspecieTitulo::Receber => "Desconto combinado com o cliente",
        EspecieTitulo::Pagar => "Desconto combinado com o fornecedor",
    };
    super::abatimento::abater_parcela(&mut p, x, saldo, titulo, contas, historico, ctx, uow)
}

/// Estorna o lançamento de cada parcela viva e lança de novo com os dados novos, nas contas do
/// lançamento original (a de resultado troca se `nova_categoria` apontar outra conta do plano).
/// Grava parcelas e o total do título (quem chama grava o título).
#[cfg(feature = "sqlite")]
fn relancar(
    titulo: &mut crate::titulo::Titulo,
    parcela_editada: Id,
    valor: Dinheiro,
    nova_categoria: Option<Id>,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<()> {
    use cardeal_ledger::{PortaRazao, Razao, RepositorioRazao};

    let mut parcelas: Vec<_> = RepositorioFinanceiro::novo(uow)
        .parcelas_do_titulo(titulo.id)?
        .into_iter()
        .filter(|p| p.estado == EstadoParcela::Aberta)
        .collect();

    // As contas do lançamento original: no a pagar o débito é o resultado; no a receber, o crédito.
    let original = parcelas
        .iter()
        .find_map(|p| p.lancamento)
        .ok_or_else(|| Erro::nao_encontrado("lançamento da parcela"))?;
    let lanc = RepositorioRazao::novo(uow)
        .buscar_lancamento(original)
        .map_err(|e| Erro::de_dominio(&e))?
        .ok_or_else(|| Erro::nao_encontrado("lançamento da parcela"))?;
    let debito = lanc.partidas.iter().find(|p| p.valor.e_positivo());
    let credito = lanc.partidas.iter().find(|p| p.valor.e_negativo());
    let (Some(debito), Some(credito)) = (debito, credito) else {
        return Err(Erro::de_dominio(&ErroFinanceiro::ValorInvalido));
    };
    let (mut resultado, contraparte) = match titulo.especie {
        EspecieTitulo::Pagar => (debito.conta, credito.conta),
        EspecieTitulo::Receber => (credito.conta, debito.conta),
    };
    if let Some(cat) = nova_categoria {
        let natureza = match titulo.especie {
            EspecieTitulo::Receber => "Receita",
            EspecieTitulo::Pagar => "Despesa",
        };
        if let Some(conta) =
            crate::plano::conta_da_categoria(uow.conexao(), ctx.empresa, cat, natureza)?
        {
            resultado = conta;
        }
    }

    // Estorna cada lançamento uma vez (um lançamento pode cobrir mais de uma parcela).
    let mut estornados: Vec<Id> = Vec::new();
    for l in parcelas.iter().filter_map(|p| p.lancamento) {
        if estornados.contains(&l) {
            continue;
        }
        let mut repo = RepositorioRazao::novo(uow);
        Razao::estornar(&mut repo, l, "Conta editada no financeiro", ctx.hoje())
            .map_err(|e| Erro::de_dominio(&e))?;
        estornados.push(l);
    }

    for p in &mut parcelas {
        if p.id == parcela_editada {
            p.valor = valor;
        }
    }
    let todas = RepositorioFinanceiro::novo(uow).parcelas_do_titulo(titulo.id)?;
    titulo.valor_original = todas
        .iter()
        .map(|p| {
            if p.id == parcela_editada {
                valor
            } else {
                p.valor
            }
        })
        .sum();

    let tcp = crate::titulo::TituloComParcelas {
        titulo: titulo.clone(),
        parcelas,
    };
    let lancs = crate::receituario::lancar_titulo(
        &tcp,
        crate::receituario::ContasTitulo {
            contraparte,
            resultado,
        },
        super::autoria_de(ctx),
    )
    .map_err(|e| Erro::de_dominio(&e))?;
    for (mut p, l) in tcp.parcelas.into_iter().zip(lancs) {
        let id = {
            let mut repo = RepositorioRazao::novo(uow);
            Razao::registrar(&mut repo, l).map_err(|e| Erro::de_dominio(&e))?
        };
        p.lancamento = Some(id);
        p.versao = p.versao.proxima();
        RepositorioFinanceiro::novo(uow).atualizar_valor_da_parcela(&p)?;
    }
    Ok(())
}

/// Exclui uma conta: estorna as baixas e cancela o título (nada some do histórico).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ExcluirTitulo {
    /// O título.
    pub titulo: Id,
}

/// O que a exclusão devolve.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct TituloExcluido {
    /// Quantos pagamentos/recebimentos foram estornados antes.
    pub baixas_estornadas: usize,
    /// Quanto eles somavam (o dinheiro que volta para a conta).
    pub valor_estornado: Dinheiro,
}

impl Comando for ExcluirTitulo {
    type Saida = TituloExcluido;
    const PERMISSAO: &'static str = "financeiro.titulo.excluir";
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        let titulo = RepositorioFinanceiro::novo(uow)
            .buscar_titulo(self.titulo)?
            .ok_or_else(|| Erro::nao_encontrado("título"))?;
        if titulo.esta_cancelado() {
            return Err(Erro::de_dominio(&ErroFinanceiro::TituloJaCancelado));
        }
        if !super::ajustar_titulo::e_do_financeiro(&titulo.origem_modulo) {
            return Err(Erro::de_dominio(&ErroFinanceiro::TituloDeOutraOrigem(
                super::ajustar_titulo::origem_por_extenso(&titulo.origem_modulo),
            )));
        }
        let desfeito =
            super::ajustar_titulo::desfazer_titulo_comum(titulo, "Conta excluída", ctx, uow)?;
        Ok(TituloExcluido {
            baixas_estornadas: desfeito.baixas_estornadas,
            valor_estornado: desfeito.valor_estornado,
        })
    }
}
