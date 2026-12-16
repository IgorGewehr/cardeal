//! # mod-financeiro
//!
//! O substrato de dinheiro do Cardeal: caixa, contas a receber e a pagar, bancos,
//! conciliação, projeção de fluxo e o Pulso. Ver `docs/modulos/financeiro.md` para a
//! especificação funcional completa.
//!
//! > O financeiro **não implementa o Razão** (isso é `cardeal-ledger`). Ele é o principal
//! > operador dele: cada título lançado, cada baixa, cada sessão de caixa vira partida
//! > dobrada no mesmo instante, pelo receituário de `docs/modulos/financeiro.md` §7.
//!
//! ## O que este crate contém agora
//!
//! O **domínio puro**, sem banco nem `async` (`docs/19-estado-e-processo.md` §3.2):
//!
//! - [`manifesto`] — a identidade declarativa do módulo (submódulos, permissões, menu,
//!   contas requeridas, eventos), validada por [`Manifesto::validar`](cardeal_modkit::Manifesto::validar).
//! - [`ConstrutorTitulo`] → [`TituloComParcelas`] — monta título e parcelas com rateio que
//!   **conserva o total ao centavo** (`docs/modulos/financeiro.md` §11.2).
//! - [`Parcela::situacao_em`] / [`Parcela::planejar_baixa`] — juros, multa e desconto
//!   **calculados na leitura**, nunca materializados fora da baixa (§11.1).
//! - [`SessaoCaixa`] — abertura com suprimento, suprimento/sangria e **fechamento cego**
//!   com apuração de quebra (§11.3), cada transição produzindo seu lançamento.
//! - [`Recorrencia`] — a regra que **projeta ocorrências sem gravar linha** (§11.7):
//!   enumera vencimentos numa janela e materializa um só quando entra na antecedência.
//! - [`CategoriaFinanceira`] — rótulo livre de custo/receita, fora do plano de contas
//!   (§11.9): "Aluguel", "Assinatura `SaaS` — Cliente X". Nunca contabiliza nada sozinho — só
//!   alimenta agregações por categoria/mês (`TotalPorCategoriaNoPeriodo`), a base para
//!   gráficos de custo recorrente, MRR por projeto/cliente e churn.
//! - [`receituario`] — funções que transformam esses eventos em
//!   [`LancamentoBalanceado`](cardeal_ledger::LancamentoBalanceado).
//!
//! E a **amarração ao motor** ([`ModuloFinanceiro`]): manifesto, migrações
//! (`financeiro_titulo`/`financeiro_parcela`/`financeiro_baixa`, desde a v2
//! `financeiro_caixa`/`financeiro_sessao_caixa`/`financeiro_movimento_caixa`, e desde a v3
//! `financeiro_categoria`/`financeiro_recorrencia` + a coluna `financeiro_titulo.categoria`)
//! e os comandos — título/baixa nas duas espécies (receber e pagar, ambos com `categoria`
//! opcional), o ciclo inteiro de caixa (**[`CadastrarCaixa`]**, **[`AbrirCaixa`]**,
//! **[`RegistrarSuprimento`]**, **[`RegistrarSangria`]**, **[`FecharCaixa`]**), os dois de
//! risco Alto que faltavam: **[`EstornarBaixa`]** (reverte o `Realizado` no Razão via
//! `Razao::estornar`, reabre a parcela) e **[`RenegociarTitulo`]** (fecha o saldo em aberto
//! como `Renegociada`, abre um `Titulo` novo com as condições novas — sem lançamento novo,
//! porque a receita/despesa já foi reconhecida na emissão original, ver o doc do próprio
//! comando) — e agora **[`CriarCategoria`]**/**[`CriarRecorrencia`]** (grava a regra; nenhum
//! `Titulo` nasce na hora) com **[`materializar_recorrencias_pendentes`]** pronta para um
//! agendador chamar (não é `Comando`: `docs/modulos/financeiro.md` §5 já descrevia
//! `MaterializarRecorrencia` como "tarefa agendada, sem permissão de usuário", e nenhum
//! crate deste workspace tem agendador ainda — mesmo padrão de
//! `mod_compras::importar_nota_da_sefaz`). Cada comando nas cinco etapas de
//! `docs/15-convencoes-codigo.md` §3, com o SQL isolado em [`repositorio`] e os eventos em
//! [`eventos`]. O saldo que a sangria e o fechamento cego usam não é um contador à parte: é
//! `RepositorioRazao::saldo_realizado` (nova em `cardeal-ledger`) sobre a própria conta do
//! caixa — a mesma fonte de verdade que qualquer relatório vai ler depois.
//!
//! ## O que falta (ver `docs/17-roadmap.md`, Fase 1)
//!
//! A **conciliação bancária**, a **projeção de fluxo** e o **Pulso** (ambos podem reaproveitar
//! `TotalPorCategoriaNoPeriodo` para a faixa "onde o dinheiro está"). As assinaturas estão em
//! `docs/modulos/financeiro.md` §5. `CadastrarCaixa` não estava no §5 original — a decisão
//! tomada e o motivo estão no doc do próprio comando (`src/comandos/cadastrar_caixa.rs`) e em
//! `docs/modulos/financeiro.md` §5/§9.

#![forbid(unsafe_code)]
#![warn(missing_docs, clippy::pedantic)]
#![allow(clippy::module_name_repetitions, clippy::must_use_candidate)]
// Ver a mesma justificativa em cardeal-kernel: Erro carrega Detalhes de propósito.
#![allow(clippy::result_large_err)]

pub mod aging;
pub mod aprovacao;
mod baixa;
mod caixa;
mod categoria;
mod categoria_no_plano;
mod centro_custo;
pub mod cheque;
mod comandos;
mod conciliacao;
mod conferencia;
mod consultas;
pub mod contador;
pub mod dfc;
pub mod dfc_gerencial;
pub mod dre;
mod dre_consulta;
mod erros;
pub mod eventos;
pub mod extrato;
pub mod importacao;
mod listagem;
mod manifesto;
mod meio_pagamento;
#[cfg(feature = "sqlite")]
pub mod migracoes;
#[cfg(feature = "sqlite")]
mod modulo;
pub mod orcamento;
pub mod pagamento;
pub mod pessoal;
mod plano;
mod projecao;
pub mod receituario;
mod recorrencia;
pub mod regua;
pub mod relatorios;
#[cfg(feature = "sqlite")]
mod repositorio;
pub mod saude;
pub mod sugestao;
mod titulo;
mod ultimo_lancamento;
pub mod vencimentos;

pub use aging::{AgingAPagar, AgingAReceber};
pub use baixa::{PlanoBaixa, SituacaoParcela};
pub use caixa::{
    AberturaCaixa, Caixa, ContasCaixa, EstadoSessao, FechamentoCaixa, MovimentoCaixa, SessaoCaixa,
    TipoMovimento, TOLERANCIA_QUEBRA,
};
pub use categoria::CategoriaFinanceira;
pub use categoria_no_plano::{
    CategoriaNoGrupoCriada, CriarCategoriaNoGrupo, DesativarCategoria, RenomearCategoria,
};
pub use centro_custo::{
    CentroDeCustoCriado, CentrosDeCusto, CriarCentroDeCusto, DesativarCentroDeCusto,
    ItemCentroDeCusto,
};
#[cfg(feature = "sqlite")]
pub use comandos::lancar_conta_a_pagar_avulsa;
#[cfg(feature = "sqlite")]
pub use comandos::lancar_titulo_comum;
pub use comandos::AbatimentoFeito;
pub use comandos::QuitadoAgora;
#[cfg(feature = "sqlite")]
pub use comandos::{
    abater_titulo_da_origem_comum, baixar_pagamento_comum, baixar_recebimento_comum,
    desfazer_titulo_da_origem_comum, estornar_baixa_comum, materializar_recorrencias_pendentes,
    DadosAbatimento,
};
pub use comandos::{
    AbrirCaixa, AlterarVencimento, BaixaFoiEstornada, BaixarPagamento, BaixarRecebimento,
    CadastrarCaixa, CaixaCadastrado, CaixaFoiAberto, CaixaFoiFechado, CancelarTitulo,
    CarteiraDeCheques, CategoriaCriada, ChequeCompensado, ChequeFoiDevolvido, ChequeRegistrado,
    CompensarCheque, ContaBancariaCriada, CriarCategoria, CriarContaBancaria, CriarRecorrencia,
    DadosContaBancaria, DadosContasBancarias, DadosLancamentoTitulo, DefinirDadosContaBancaria,
    DevolverCheque, EstornarBaixa, FecharCaixa, ItemCheque, LancarTituloAPagar,
    LancarTituloAReceber, MaterializarRecorrencias, PagamentoBaixado, RecebimentoBaixado,
    RecorrenciaCriada, RegistrarCheque, RegistrarSangria, RegistrarSuprimento, RenegociarTitulo,
    SangriaFoiRegistrada, SuprimentoFoiRegistrado, TipoContaBancaria, TituloAPagarLancado,
    TituloAReceberLancado, TituloDesfeito, TituloFoiCancelado, TituloFoiRenegociado, TituloGravado,
};
pub use comandos::{
    BaixarPagamentosEmLote, BaixarRecebimentosEmLote, BaixasEmLoteFeitas, DadosBaixaEmLote,
};
pub use comandos::{
    CancelarTransferencia, DefinirSaldoInicial, DesativarContaDisponivel, ItemTransferencia,
    SaldoInicialDefinido, TransferenciaFeita, Transferencias, TransferirEntreContas,
};
pub use comandos::{ContasImportadas, ImportarContasEmAberto, PreviaDaImportacaoDeContas};
pub use comandos::{CriarCategoriasSugeridas, CATEGORIAS_SUGERIDAS};
pub use comandos::{DadosContaAvulsa, PagamentoAvulso};
pub use comandos::{EditarRecorrencia, EncerrarRecorrencia, RecorrenciaEncerrada};
pub use comandos::{EditarTitulo, ExcluirTitulo, TituloExcluido};
pub use comandos::{LancarTituloAPagarCompleto, LancarTituloAReceberCompleto};
pub use conciliacao::{
    chave_da_descricao, CategoriaSugeridaDoExtrato, ConciliarItem, EstadoItem, ExtratoImportado,
    IgnorarItemDoExtrato, ImportarExtrato, ItemDoExtrato, ItensDoExtrato, LancarItemDoExtrato,
};
pub use conferencia::{
    ConferenciaDaConta, ConferenciaDasContas, FechamentoDoSaldo, InformarSaldoDoBanco,
    OrigemDoSaldo, SaldoDoBanco, Soma,
};
#[cfg(feature = "sqlite")]
pub use consultas::{
    em_aberto_a_receber_do_cliente, situacao_do_titulo_da_origem, titulo_da_origem,
};
pub use consultas::{
    BaixasDaParcela, Caixas, Categorias, ContasDeCaixa, ContasDeResultado, ContasDisponiveis,
    ExtratoDisponivel, ItemBaixa, ItemCaixa, ItemContaDisponivel, ItemContaResultado,
    ItemMovimentoDisponivel, ItemTituloEmAberto, ItemTotalPorCategoria, ParcelasAPagarNoPeriodo,
    ParcelasAReceberNoPeriodo, Recorrencias, TituloDaOrigem, TitulosAPagarEmAberto,
    TitulosAReceberEmAberto, TotalPagoNoPeriodo, TotalPorCategoriaNoPeriodo,
    TotalRecebidoNoPeriodo,
};
pub use consultas::{SituacaoDaParcela, SituacaoNaData};
pub use dre_consulta::{
    BalanceteDoPeriodo, ComparativoDre, DfcDoPeriodo, DfcIndiretoDoPeriodo, DiarioDoPeriodo,
    DreComparativa, DreDoPeriodo, SaudeFinanceira,
};
pub use erros::ErroFinanceiro;
pub use listagem::{
    FiltroParcelas, ListarParcelasAPagar, ListarParcelasAReceber, PaginaParcelas, SituacaoParcelas,
};
pub use manifesto::{manifesto, MANIFESTO};
pub use meio_pagamento::MeioPagamento;
#[cfg(feature = "sqlite")]
pub use modulo::ModuloFinanceiro;
pub mod plano_financeiro;
#[cfg(feature = "sqlite")]
pub use plano::{aplicar_modelo_comum, garantir_padrao_do_plano, semear_plano_gerencial};
pub use plano::{
    AplicarModeloDePlano, CategoriasPorConta, ContaDoPlanoCriada, CriarContaDoPlano,
    GarantirPlanoPadrao, ModeloAplicado, NoPlano, PadraoGarantido, PlanoDeContas,
    VincularCategoriaAConta, NIVEL_MAXIMO as NIVEL_MAXIMO_DO_PLANO,
};
pub use projecao::{ItemProjecaoCategoria, ProjecaoPorCategoria};
pub use receituario::Autoria;
pub use recorrencia::{Periodicidade, Recorrencia, TipoValor};
pub use regua::{
    DefinirReguaDeCobranca, EtapaRegua, FilaDeCobranca, FilaDoDia, ItemDaFila, RegistrarCobranca,
    ReguaDeCobranca,
};
#[cfg(feature = "sqlite")]
pub use repositorio::{BaixaGravada, RepositorioFinanceiro};
pub use titulo::{
    ConstrutorTitulo, EspecieTitulo, EstadoParcela, FormaCobranca, Parcela, PoliticaJuros, Titulo,
    TituloComParcelas,
};
pub use ultimo_lancamento::{UltimoLancamento, UltimoLancamentoAPagar, UltimoLancamentoAReceber};
