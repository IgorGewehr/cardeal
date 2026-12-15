//! Erros do módulo financeiro.
//!
//! Todos implementam [`ErroDominio`](cardeal_kernel::ErroDominio) — é o que a UI usa para
//! transformar a falha em conversa (`docs/09-protocolo-api.md` §3), não em stack trace.

use cardeal_kernel::{AcaoSugerida, CodigoErro, Data, Detalhes, Dinheiro, ErroDominio};

use crate::titulo::EstadoParcela;

/// Tudo que pode dar errado ao montar um título, calcular ou planejar uma baixa.
///
/// Erros que envolvem o Razão (conta inexistente, período fechado) continuam sendo
/// [`ErroRazao`](cardeal_ledger::ErroRazao) — este enum cobre só as regras próprias do
/// financeiro (`docs/modulos/financeiro.md` §11).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErroFinanceiro {
    /// Um título precisa de valor total positivo.
    #[error("O valor do título precisa ser maior que zero")]
    ValorInvalido,

    /// Número de parcelas fora da faixa aceitável (1 a 360).
    #[error("Um título tem de 1 a 360 parcelas; {0} está fora da faixa")]
    NumeroDeParcelasInvalido(u16),

    /// As parcelas informadas uma a uma não somam o valor do título.
    #[error("As parcelas somam {soma}, mas o título é de {total}")]
    CronogramaNaoFecha {
        /// A soma das parcelas.
        soma: Dinheiro,
        /// O valor do título.
        total: Dinheiro,
    },

    /// Uma parcela informada uma a uma sem valor.
    #[error("Toda parcela precisa de valor maior que zero")]
    ParcelaSemValor,

    /// A política de juros exige uma taxa, e ela não foi informada (ou veio zerada).
    #[error("A política de juros \"{0}\" exige uma taxa maior que zero")]
    TaxaDeJurosAusente(&'static str),

    /// A parcela referenciada não pertence ao título informado.
    #[error("A parcela não pertence a este título")]
    ParcelaDeOutroTitulo,

    /// A parcela já foi quitada, cancelada ou renegociada — não aceita nova baixa.
    #[error("Esta parcela está \"{0:?}\" e não aceita baixa")]
    ParcelaNaoBaixavel(EstadoParcela),

    /// O valor informado na baixa passa do total devido na data (principal + juros + multa
    /// − desconto).
    #[error("O valor da baixa ({recebido}) passa do total devido ({devido})")]
    ValorSuperaSaldo {
        /// O valor que se tentou baixar.
        recebido: Dinheiro,
        /// O total efetivamente devido na data de referência.
        devido: Dinheiro,
    },

    /// Uma baixa precisa de valor positivo.
    #[error("O valor recebido na baixa precisa ser maior que zero")]
    BaixaZerada,

    /// A regra de uma recorrência é inconsistente (valor fixo sem valor, índice sem nome,
    /// periodicidade personalizada sem cron, `inicio` depois de `fim`…).
    #[error("Regra de recorrência inválida: {0}")]
    RegraDeRecorrenciaInvalida(&'static str),

    /// A renegociação foi pedida sobre um título sem saldo em aberto.
    #[error("Não há saldo em aberto para renegociar")]
    SemSaldoParaRenegociar,

    /// O título já foi cancelado.
    #[error("Este título já foi cancelado")]
    TituloJaCancelado,

    /// O título nasceu de outro módulo (compra, venda, OS, renegociação): cancelá-lo só no
    /// financeiro deixaria estoque e contabilidade desencontrados.
    #[error("Este título veio {0}: desfaça por lá, não pelo financeiro")]
    TituloDeOutraOrigem(&'static str),

    /// O título tem baixa (recebimento ou pagamento) ainda válida, ou parcela renegociada.
    #[error("Este título já tem {0}: estorne antes de cancelar")]
    TituloComMovimento(&'static str),

    /// O motivo do cancelamento vai ao histórico do estorno: ao menos 10 caracteres.
    #[error("Explique o motivo do cancelamento (ao menos 10 caracteres)")]
    MotivoDoCancelamentoCurto,

    /// A conta informada não serve para esta operação (não é do Disponível, está inativa, é
    /// de outra empresa, é uma conta do sistema…).
    #[error("{0}")]
    ContaDisponivelInvalida(&'static str),

    /// Origem e destino da transferência são a mesma conta.
    #[error("Escolha contas diferentes para a origem e o destino")]
    TransferenciaParaAMesmaConta,

    /// O caixa de origem não tem o dinheiro (dinheiro em espécie não fica negativo).
    #[error("Saldo insuficiente no caixa de origem: há {disponivel}")]
    SaldoInsuficienteNaOrigem {
        /// O que há no caixa.
        disponivel: Dinheiro,
    },

    /// A transferência já foi cancelada.
    #[error("Esta transferência já foi cancelada")]
    TransferenciaJaCancelada,

    /// Desativar conta com saldo deixaria o dinheiro numa conta escondida.
    #[error("A conta ainda tem saldo de {0}: transfira antes de desativar")]
    ContaComSaldo(Dinheiro),

    /// O novo vencimento cai antes da emissão do título.
    #[error("O vencimento não pode ser antes da emissão ({0})")]
    VencimentoAntesDaEmissao(Data),

    /// A quebra de caixa no fechamento passou da tolerância e nenhum motivo foi informado.
    #[error("A quebra de {quebra} passa da tolerância — informe o motivo")]
    QuebraExigeMotivo {
        /// A diferença apurada (negativa = falta).
        quebra: Dinheiro,
    },

    /// Sangria (ou pagamento em espécie) de valor acima do que há no caixa.
    #[error("O valor de {valor} supera o saldo do caixa ({saldo})")]
    ValorSuperaSaldoDoCaixa {
        /// O valor pedido.
        valor: Dinheiro,
        /// O saldo disponível na sessão.
        saldo: Dinheiro,
    },

    /// A operação exige uma sessão de caixa aberta, e a informada já está fechada.
    #[error("A sessão de caixa não está aberta")]
    CaixaFechado,

    /// Tentativa de fechar (ou operar) uma sessão que não está no estado esperado.
    #[error("A sessão de caixa está \"{atual}\", não \"{esperado}\"")]
    EstadoDeSessaoInvalido {
        /// O estado atual da sessão.
        atual: &'static str,
        /// O estado que a operação exigia.
        esperado: &'static str,
    },

    /// `AbrirCaixa` pedido para um caixa que já tem uma sessão aberta.
    #[error("Este caixa já tem uma sessão aberta")]
    CaixaJaAberto,

    /// `AbrirCaixa` pedido para um caixa marcado como inativo.
    #[error("Este caixa está inativo")]
    CaixaInativo,

    /// Um `CadastrarCaixa` apontou para uma conta que não serve de conta de caixa: de outra
    /// empresa, sintética (agrupadora) ou inativa.
    #[error("A conta informada não pode representar um caixa")]
    ContaDeCaixaInvalida,

    /// `CadastrarCaixa` com nome vazio.
    #[error("O caixa precisa de um nome")]
    NomeDeCaixaVazio,

    /// `EstornarBaixa` pedido sobre uma baixa que já foi estornada antes.
    #[error("Esta baixa já foi estornada")]
    BaixaJaEstornada,

    /// `EstornarBaixa` pedido sobre uma baixa cuja parcela já foi cancelada ou renegociada —
    /// reverter reabriria uma parcela cujo saldo já foi absorvido em outro lugar (o título
    /// novo da renegociação, ou o cancelamento), duplicando a dívida.
    #[error(
        "Esta parcela está \"{0:?}\" — para estornar essa baixa, desfaça antes a renegociação \
         (ou o cancelamento) que a encerrou"
    )]
    ParcelaEncerradaNaoReverte(EstadoParcela),

    /// `CriarCategoria` com nome vazio.
    #[error("A categoria precisa de um nome")]
    NomeDeCategoriaVazio,

    /// O mesmo cheque (banco, agência, conta e número) já está na carteira.
    #[error("Este cheque (banco, agência, conta e número) já está na carteira")]
    ChequeDuplicado,

    /// Operação que o estado do cheque não permite.
    #[error("O cheque está \"{atual}\" — não dá para {operacao}")]
    ChequeEmEstadoInvalido {
        /// O estado atual.
        atual: &'static str,
        /// O que se tentou.
        operacao: &'static str,
    },

    /// Dados do cheque incompletos ou mal formados.
    #[error("Dados do cheque: {0}")]
    DadosDoChequeInvalidos(&'static str),

    /// Data impossível para o cheque.
    #[error("Data do cheque: {0}")]
    DataDoChequeInvalida(&'static str),

    /// `CriarCentroDeCusto` com nome vazio.
    #[error("O centro de custo precisa de um nome")]
    NomeDoCentroDeCustoVazio,

    /// Já existe um centro de custo com este nome na empresa.
    #[error("Já existe um centro de custo com este nome")]
    CentroDeCustoDuplicado,
}

impl ErroDominio for ErroFinanceiro {
    fn codigo(&self) -> CodigoErro {
        match self {
            Self::ValorInvalido
            | Self::NumeroDeParcelasInvalido(_)
            | Self::CronogramaNaoFecha { .. }
            | Self::ParcelaSemValor
            | Self::TaxaDeJurosAusente(_)
            | Self::RegraDeRecorrenciaInvalida(_)
            | Self::ContaDeCaixaInvalida
            | Self::NomeDeCaixaVazio
            | Self::NomeDeCategoriaVazio
            | Self::NomeDoCentroDeCustoVazio
            | Self::DadosDoChequeInvalidos(_)
            | Self::DataDoChequeInvalida(_)
            | Self::BaixaZerada
            | Self::MotivoDoCancelamentoCurto
            | Self::VencimentoAntesDaEmissao(_)
            | Self::ContaDisponivelInvalida(_)
            | Self::TransferenciaParaAMesmaConta => CodigoErro::ENTRADA_INVALIDA,
            Self::ParcelaDeOutroTitulo
            | Self::SemSaldoParaRenegociar
            | Self::TituloDeOutraOrigem(_)
            | Self::TituloComMovimento(_)
            | Self::SaldoInsuficienteNaOrigem { .. }
            | Self::ContaComSaldo(_)
            | Self::ValorSuperaSaldo { .. }
            | Self::QuebraExigeMotivo { .. }
            | Self::CaixaInativo
            | Self::ChequeDuplicado
            | Self::CentroDeCustoDuplicado
            | Self::ValorSuperaSaldoDoCaixa { .. } => CodigoErro::REGRA_VIOLADA,
            Self::ParcelaNaoBaixavel(_)
            | Self::EstadoDeSessaoInvalido { .. }
            | Self::CaixaJaAberto
            | Self::BaixaJaEstornada
            | Self::TituloJaCancelado
            | Self::TransferenciaJaCancelada
            | Self::ChequeEmEstadoInvalido { .. }
            | Self::ParcelaEncerradaNaoReverte(_) => CodigoErro::ESTADO_INVALIDO,
            Self::CaixaFechado => CodigoErro::CAIXA_FECHADO,
        }
    }

    fn detalhes(&self) -> Option<Detalhes> {
        match self {
            Self::QuebraExigeMotivo { quebra } => Some(Detalhes::nova(
                "A conferência do caixa não bate",
                format!(
                    "A diferença apurada foi de {}. Diferenças acima da tolerância precisam de \
                     uma justificativa antes do fechamento — ela vira um lançamento visível, \
                     nunca some silenciosamente.",
                    quebra.formatar_com_simbolo()
                ),
            )),
            Self::CaixaFechado => Some(
                Detalhes::nova(
                    "O caixa deste terminal está fechado",
                    "Recebimentos em espécie só entram com uma sessão de caixa aberta \
                     vinculada a este dispositivo.",
                )
                .com(AcaoSugerida::primaria(
                    "Abrir o caixa",
                    "financeiro.caixa.abrir",
                )),
            ),
            _ => None,
        }
    }
}
