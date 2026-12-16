//! Tela de Financeiro — Contas a Receber / a Pagar. `docs/modulos/financeiro.md`.
//!
//! Duas abas (a receber / a pagar), cada uma a lista inteira de parcelas em aberto.
//! "+ Lançar título" e o clique numa linha abrem o `Dialogo` — ver a parcela e **dar baixa**.

mod ajustes;
mod aprovacoes;
mod atrasadas;
mod baixa;
mod balancete;
mod bancos;
mod cadastro_rapido;
mod carga;
pub(crate) use carga::montar_plano_padrao;
mod centros;
mod cheques;
mod cobranca;
mod conciliacao_banco;
mod conferencia;
mod contador;
mod contas;
mod custos;
mod dfc_mensal;
mod dre;
pub(crate) use crate::relatorio as exportar;
mod fluxo;
mod grupo;
mod importacao;
mod inicio;
mod lancar;
mod orcamento;
mod orcamento_planilha;
mod pacote_contador;
mod pessoal;
mod plano_categorias;
mod plano_contas;
mod recorrencias;
mod regua;
mod relatorios;
mod renegociar;
mod saude;
mod simples;
#[cfg(test)]
mod testes;
mod vencimentos;
mod visao;
mod visao_abas;

use std::collections::HashMap;

use ajustes::*;
use baixa::*;
use bancos::*;
use cadastro_rapido::*;
use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Competencia, Data, Dinheiro, Fuso, Id, Periodo};
use cardeal_ledger::Contraparte;
use cardeal_modkit::Icone;
use cardeal_ui::atoms::{Botao, Caixa, Divisor, Etiqueta, Rotulo, Tom, ValorDinheiro, ATALHO_NOVO};
use cardeal_ui::molecules::{
    dado, Abas, BarraFiltros, Campo, CartaoKpi, EstadoVazio, Mascara, MenuAcoes, SecaoExpansivel,
    SeletorOpcao,
};
use cardeal_ui::organisms::{
    notificar, AbasEmGrupos, ColunaGrade, Dialogo, Direcao, FaixaKpi, Grade, GraficoBarras,
    GraficoBarrasHorizontais, Grupo, LayoutTela, Notificacao, Ordenacao, Painel, SerieBarras,
};
use cardeal_ui::tokens::{Espaco, TemaUi};
use cobranca::*;
use conciliacao_banco::*;
use contas::*;
use custos::*;
use dre::*;
use eframe::egui;
use fluxo::*;
pub use inicio::mostrar_inicio;
use lancar::*;
use mod_clientes::{ItemPessoa, Papel, PessoaCadastrada, PessoasPorPapel};
use mod_financeiro::{
    BaixarPagamento, BaixarRecebimento, BaixasDaParcela, CategoriaFinanceira, Categorias,
    ContaBancariaCriada, ContasDeResultado, ContasDisponiveis, CriarCategoria, CriarContaBancaria,
    CriarRecorrencia, EspecieTitulo, EstadoParcela, EstornarBaixa, ExtratoDisponivel, ItemBaixa,
    ItemContaDisponivel, ItemContaResultado, ItemMovimentoDisponivel, ItemTituloEmAberto,
    ItemTotalPorCategoria, MeioPagamento, ParcelasAPagarNoPeriodo, ParcelasAReceberNoPeriodo,
    Periodicidade, Recorrencia, Recorrencias, TipoValor, TitulosAPagarEmAberto,
    TitulosAReceberEmAberto, TotalPagoNoPeriodo, TotalPorCategoriaNoPeriodo,
    TotalRecebidoNoPeriodo,
};
use plano_categorias::*;
use plano_contas::*;
use recorrencias::*;
use renegociar::*;
use saude::*;
use visao::*;
use visao_abas::painel_visao;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Aba {
    #[default]
    Visao,
    Receber,
    Pagar,
    /// As contas a pagar acima do limite de aprovação.
    Aprovacoes,
    Custos,
    Cobranca,
    Resultado,
    /// Os relatórios do caixa: contas por vencimento, por dia, o previsto.
    Relatorios,
    Plano,
    Conciliacao,
    Cheques,
    Fluxo,
    Bancos,
    /// Os CNPJs do grupo lado a lado (só com mais de um).
    Grupo,
    /// O Portal do Contador: apontamentos e DE/PARA.
    Contador,
    /// As regras que geram contas sozinhas (aluguel, assinaturas…).
    Recorrencias,
    /// Cadastros › Centros de custo.
    Centros,
    /// Cadastros › Pessoas: atalho para a tela de Pessoas, nunca fica aberta aqui.
    Pessoas,
    /// Planejamento › Orçamento do ano.
    Orcamento,
}

/// A chave do topo: as contas da empresa ou as finanças pessoais do usuário.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Modo {
    #[default]
    Empresa,
    Pessoal,
}

impl Aba {
    const fn a_receber(self) -> bool {
        matches!(self, Self::Receber)
    }
}

/// Um mês da série de recebido × pago — em `Dinheiro`; só o gráfico converte para `f64`.
#[derive(Clone, Default)]
struct MesFluxo {
    rotulo: String,
    receita: Dinheiro,
    custo: Dinheiro,
}

/// Reais em `f64`, só para alimentar gráfico (nunca para somar ou exibir valor).
#[allow(clippy::cast_precision_loss)]
fn reais_para_grafico(d: Dinheiro) -> f64 {
    d.em_centavos() as f64 / 100.0
}

#[derive(Default)]
// Uma única instância por tela (o diálogo aberto): o tamanho da variante "Baixar" não custa
// nada, e encaixotar os campos só espalharia `Box` pelo formulário — mesma decisão de
// `tela_os::Dlg`.
#[allow(clippy::large_enum_variant)]
enum Dlg {
    #[default]
    Fechado,
    Lancar(FormLancar),
    Baixar {
        /// A parcela pelo `Id` — nunca pela posição no vetor, que muda quando a lista
        /// recarrega (depois de um estorno) ou é reordenada com o diálogo aberto.
        parcela: Id,
        valor: String,
        data: String,
        /// Meio (Dinheiro vai para o Caixa, Pix/cartão para o banco) e a conta bancária de
        /// destino, quando há mais de uma.
        pagamento: crate::pagamento::EstadoPagamento,
        /// O histórico de baixas da parcela — carregado uma vez na abertura do diálogo
        /// (`baixas_carregadas` marca isso, já que uma parcela recém-lançada legitimamente
        /// tem histórico vazio).
        baixas: Vec<ItemBaixa>,
        baixas_carregadas: bool,
        /// O motivo do estorno, digitado antes de clicar em "Estornar" numa baixa do
        /// histórico — `EstornarBaixa` exige um motivo não vazio.
        motivo_estorno: String,
        /// Quanto a parcela deve na `data` (juros/multa/desconto já calculados) e a data
        /// para a qual foi calculado — refeito quando a data muda.
        /// `None` dentro do par = a consulta falhou (sem permissão, por exemplo) e fica o
        /// principal que já estava no campo.
        situacao: Option<(String, Option<mod_financeiro::SituacaoNaData>)>,
        /// O valor que a tela sugeriu por último: enquanto o campo não for editado à mão,
        /// ele acompanha o total devido quando a data muda.
        valor_sugerido: String,
        /// A renegociação do saldo (seção recolhida no mesmo diálogo).
        renegociar: FormRenegociar,
        /// Alterar o vencimento e cancelar a conta (seções recolhidas no mesmo diálogo).
        ajuste: FormAjuste,
    },
    /// Quitar várias parcelas selecionadas de uma vez (pelo total devido de cada uma).
    BaixarLote {
        data: String,
        pagamento: crate::pagamento::EstadoPagamento,
    },
    Analise,
    Recorrencias,
    NovaRecorrencia(FormRecorrencia),
    EditarRecorrencia(FormEditarRecorrencia),
    EncerrarRecorrencia {
        id: Id,
        descricao: String,
        cancelar_futuras: bool,
    },
    NovaContaBancaria {
        nome: String,
        /// O saldo de hoje, opcional — vira o saldo inicial da conta.
        saldo: String,
        /// O tipo, o banco, a agência e o número.
        dados: bancos::FormDadosConta,
    },
    /// Editar o tipo e os dados bancários de uma conta.
    DadosConta {
        conta: Id,
        nome: String,
        dados: bancos::FormDadosConta,
    },
    /// O saldo inicial de uma conta do Disponível.
    SaldoInicial {
        conta: Id,
        nome: String,
        valor: String,
        data: String,
    },
    /// Transferir entre contas (caixa → banco, banco → banco).
    Transferir(FormTransferencia),
    /// Cancelar uma transferência (estorna os dois lados).
    CancelarTransferencia {
        id: Id,
        descricao: String,
        motivo: String,
    },
    /// Confirmação de desativar uma conta sem saldo.
    DesativarConta {
        conta: Id,
        nome: String,
    },
    NovaCategoria {
        nome: String,
        /// `None` = serve para as duas espécies.
        especie: Option<EspecieTitulo>,
    },
    /// "Importar contas em aberto…": a planilha escolhida e a prévia.
    ImportarContas(importacao::EstadoImportacaoContas),
    /// As contas vencidas e em aberto, a receber ou a pagar (aberto pelo Dashboard).
    Atrasadas {
        receber: bool,
    },
}

/// Para qual formulário o cadastro rápido ([`DlgRapido`]) devolve o `Id` recém-criado —
/// `dlg_rapido` é independente do `dlg` principal (um dialog pequeno empilhado por cima),
/// então precisa saber em qual campo, de qual `Dlg`, escrever o resultado.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AlvoRapido {
    Lancar,
    Recorrencia,
    /// Cadastro avulso, pelo botão do cabeçalho — não devolve a ninguém.
    Nenhum,
}

/// Cadastro rápido de cliente/fornecedor ou categoria, sem sair do dialog de lançamento —
/// pedido explícito do usuário: "deve ser prático de criar um cliente por ali rapidinho".
/// Reaproveita os comandos de cadastro já existentes (`CriarPessoa`, já pensado para um
/// "cadastro de balcão" só com nome; `CriarCategoria`), só oferecendo um atalho de UI: um
/// segundo `Dialogo` menor, empilhado por cima do formulário principal (que continua aberto
/// por trás).
enum DlgRapido {
    Pessoa {
        alvo: AlvoRapido,
        papel: Papel,
        pessoa: crate::pessoa::EstadoPessoa,
    },
    Categoria {
        alvo: AlvoRapido,
        nome: String,
        especie: Option<EspecieTitulo>,
    },
    /// Um centro de custo novo (Administrativo, Fábrica…), direto do lançamento.
    Centro { nome: String },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PeriodoRec {
    Mensal,
    Semanal,
    Anual,
}

impl PeriodoRec {
    const fn dominio(self) -> Periodicidade {
        match self {
            Self::Mensal => Periodicidade::Mensal,
            Self::Semanal => Periodicidade::Semanal,
            Self::Anual => Periodicidade::Anual,
        }
    }
}

/// O período pré-definido do filtro de Contas a Receber/Pagar (`FiltroPeriodo`) — pedido
/// explícito do usuário: dia, semana, mês, trimestre, semestre, ano, ou uma faixa digitada
/// à mão.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum PresetPeriodo {
    Dia,
    Semana,
    #[default]
    Mes,
    Trimestre,
    Semestre,
    Ano,
    Personalizado,
}

/// O filtro de período das abas "A receber"/"A pagar" — um preset de calendário (o mais
/// comum) ou uma faixa `De`/`Até` digitada, quando `preset == Personalizado`.
#[derive(Default)]
struct FiltroPeriodo {
    preset: PresetPeriodo,
    de_personalizado: String,
    ate_personalizado: String,
}

impl FiltroPeriodo {
    /// Resolve o preset (ou a faixa personalizada) num [`Periodo`] concreto, sempre a
    /// unidade de calendário inteira — não só "até hoje": um preset de "Mês" cobre o mês
    /// inteiro (passado e futuro), porque a projeção precisa enxergar até o fim dele.
    fn resolver(&self, hoje: Data) -> Periodo {
        match self.preset {
            PresetPeriodo::Dia => Periodo::novo(hoje, hoje),
            PresetPeriodo::Semana => {
                let inicio = hoje.mais_dias(-(hoje.dia_da_semana() as i32));
                Periodo::novo(inicio, inicio.mais_dias(6))
            }
            PresetPeriodo::Mes => Periodo::novo(hoje.inicio_do_mes(), hoje.fim_do_mes()),
            PresetPeriodo::Trimestre => {
                let mes_inicio = ((hoje.mes() - 1) / 3) * 3 + 1;
                let inicio = Data::de_ymd(hoje.ano(), mes_inicio, 1)
                    .unwrap_or(hoje)
                    .inicio_do_mes();
                Periodo::novo(inicio, inicio.mais_meses(2).fim_do_mes())
            }
            PresetPeriodo::Semestre => {
                let mes_inicio = if hoje.mes() <= 6 { 1 } else { 7 };
                let inicio = Data::de_ymd(hoje.ano(), mes_inicio, 1)
                    .unwrap_or(hoje)
                    .inicio_do_mes();
                Periodo::novo(inicio, inicio.mais_meses(5).fim_do_mes())
            }
            PresetPeriodo::Ano => {
                let inicio = hoje.inicio_do_ano();
                Periodo::novo(inicio, inicio.mais_meses(11).fim_do_mes())
            }
            PresetPeriodo::Personalizado => {
                let de = self.de_personalizado.parse::<Data>().unwrap_or(hoje);
                let ate = self.ate_personalizado.parse::<Data>().unwrap_or(hoje);
                Periodo::novo(de.min(ate), de.max(ate))
            }
        }
    }
}

struct FormRecorrencia {
    a_receber: bool,
    descricao: String,
    contraparte: Option<Id>,
    conta: Option<Id>,
    categoria: Option<Id>,
    valor: String,
    periodicidade: PeriodoRec,
    dia_referencia: String,
    inicio: String,
    fim: String,
    antecedencia: String,
}

impl Default for FormRecorrencia {
    fn default() -> Self {
        Self {
            a_receber: false,
            descricao: String::new(),
            contraparte: None,
            conta: None,
            categoria: None,
            valor: String::new(),
            periodicidade: PeriodoRec::Mensal,
            dia_referencia: "10".to_owned(),
            inicio: Data::hoje(Fuso::BRASILIA).to_string(),
            fim: String::new(),
            antecedencia: "5".to_owned(),
        }
    }
}

/// O lançamento: quem, o quê, quanto e como — "à vista" já nasce pago/recebido (título e
/// baixa num COMMIT, `quitado_agora`), "a prazo" fica em aberto em parcelas.
struct FormLancar {
    /// A receber ou a pagar — escolhido pelo botão, não pela aba (dá para lançar os dois de
    /// qualquer aba).
    a_receber: bool,
    /// Cliente/favorecido do catálogo, cadastrado ali mesmo ou ninguém (o padrão: a maioria
    /// dos lançamentos do dia — luz, aluguel, venda avulsa — não precisa de pessoa).
    pessoa: crate::pessoa::EstadoPessoa,
    /// O que é ("Conta de luz", "Conserto do notebook") — vira a descrição na grade.
    descricao: String,
    valor: String,
    /// Data do lançamento (emissão; também a da baixa quando à vista).
    data: String,
    categoria: Option<Id>,
    pagamento: crate::pagamento::EstadoPagamento,
    /// A pessoa cujo último lançamento já foi consultado (para não consultar a cada quadro).
    preenchido_para: Option<Id>,
    /// O aviso do pré-preenchimento ("Preenchido com o último lançamento…").
    aviso_preenchido: Option<String>,
    /// A prazo: o valor digitado é o de cada parcela ("3 × R$ 100,00"), não o total.
    valor_por_parcela: bool,
    /// O vencimento (a data em que vence ou venceu; na 1ª parcela quando parcelado).
    vencimento: String,
    /// O centro de custo; `None` = "Geral".
    centro: Option<Id>,
    /// O painel "Recorrência ou parcelamento" está ligado.
    repetir: bool,
    /// Qual das duas abas do painel.
    repetir_como: Repeticao,
    /// Parcelamento: quantas parcelas (texto).
    parcelas: String,
    /// Parcelamento: o vencimento de cada parcela, editável antes de salvar.
    datas_parcelas: Vec<String>,
    /// Com que `(parcelas, vencimento)` as datas acima foram geradas — mudou, gera de novo.
    chave_datas: Option<(u16, String)>,
    /// Recorrência: de quanto em quanto tempo.
    rec_periodo: PeriodoRec,
    /// Recorrência: até quando.
    rec_termino: Termino,
    /// Recorrência: quantas ocorrências (quando o término é "Após N ocorrências").
    rec_ocorrencias: String,
    /// Recorrência: a data final (quando o término é "Até a data").
    rec_fim: String,
    /// Recorrência: a conta do plano (receita/despesa).
    rec_conta: Option<Id>,
    /// Recorrência: a categoria de onde `rec_conta` veio, quando veio de uma.
    rec_conta_de: Option<Id>,
    /// Recorrência mensal: de quantos em quantos meses.
    rec_meses: String,
}

/// As duas abas do painel "Recorrência ou parcelamento".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Repeticao {
    #[default]
    Parcelamento,
    Recorrencia,
}

/// Até quando uma recorrência se repete.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Termino {
    #[default]
    Indeterminado,
    Ocorrencias,
    AteData,
}

impl FormLancar {
    fn novo(a_receber: bool) -> Self {
        Self {
            a_receber,
            ..Self::default()
        }
    }
}

impl Default for FormLancar {
    fn default() -> Self {
        Self {
            a_receber: true,
            pessoa: crate::pessoa::EstadoPessoa::sem_pessoa_generica(),
            descricao: String::new(),
            valor: String::new(),
            data: Data::hoje(Fuso::BRASILIA).to_string(),
            categoria: None,
            pagamento: crate::pagamento::EstadoPagamento::novo(MeioPagamento::Dinheiro)
                .com_todas_as_contas(),
            preenchido_para: None,
            aviso_preenchido: None,
            valor_por_parcela: false,
            vencimento: Data::hoje(Fuso::BRASILIA).to_string(),
            centro: None,
            repetir: false,
            repetir_como: Repeticao::default(),
            parcelas: "2".to_owned(),
            datas_parcelas: Vec::new(),
            chave_datas: None,
            rec_periodo: PeriodoRec::Mensal,
            rec_termino: Termino::default(),
            rec_ocorrencias: "12".to_owned(),
            rec_fim: String::new(),
            rec_conta: None,
            rec_conta_de: None,
            rec_meses: "1".to_owned(),
        }
    }
}

/// Estado local da tela.
#[derive(Default)]
pub struct EstadoTelaFinanceiro {
    aba: Aba,
    /// O painel do grupo (os CNPJs em que a pessoa entra).
    grupo: grupo::EstadoGrupo,
    /// O Portal do Contador.
    contador: contador::EstadoContador,
    /// As parcelas da aba ativa (Receber/Pagar) com vencimento em `periodo` — **qualquer
    /// estado**, não só em aberto (pedido explícito do usuário: a aba deve mostrar também o
    /// que já foi pago/recebido, igual ao histórico do fluxo de caixa).
    parcelas: Vec<ItemTituloEmAberto>,
    /// O filtro de período das abas Receber/Pagar — compartilhado entre as duas (mesmo
    /// padrão de `parcelas`: um só conjunto de campos, recarregado a cada troca de aba).
    periodo: FiltroPeriodo,
    /// Quanto foi efetivamente recebido/pago dentro de `periodo` (soma de baixas, não de
    /// vencimento) — o card "Recebido/Pago no período".
    baixado_periodo: Dinheiro,
    /// Saldo em aberto (qualquer vencimento) que já vence até o fim de `periodo` — o card
    /// de projeção: "até `periodo.ate` você vai receber/pagar X, baseado no que já está em
    /// aberto hoje".
    projecao_periodo: Dinheiro,
    busca: String,
    /// Filtro de situação da lista de parcelas; `None` = todas (o padrão).
    filtro_situacao: Option<FiltroParcelas>,
    /// Filtro de categoria da lista; `None` = todas.
    filtro_categoria: Option<FiltroCategoria>,
    /// Recorte da lista de parcelas pelo grupo da pessoa (clientes, funcionários, sócios…).
    filtro_grupo: Option<FiltroGrupo>,
    /// Quem está em cada grupo de pessoas, para o recorte acima.
    grupos_das_pessoas: Vec<(Papel, std::collections::HashSet<Id>)>,
    /// Aba Custos: receitas em vez de custos, quantos meses, e a projeção carregada.
    custos_receitas: bool,
    custos_meses: u8,
    /// Aba Resultado (DRE): o mês escolhido (`None` = o atual) e o comparativo carregado.
    /// Aba Cobrança: o aging carregado e se está olhando o a pagar.
    aging: Option<mod_financeiro::aging::Aging>,
    cobranca_pagar: bool,
    busca_devedores: String,
    ordenacao_devedores: Ordenacao,
    /// A ordem da lista de recorrências (pelo cabeçalho).
    ordenacao_recorrencias: Ordenacao,
    /// A fila de hoje da régua de cobrança.
    fila_cobranca: Option<mod_financeiro::FilaDoDia>,
    /// A situação fiscal (para o aviso do certificado na Visão).
    situacao_fiscal: Option<mod_fiscal::SituacaoFiscalDaEmpresa>,
    /// O aviso do certificado pediu para abrir Configurações › Fiscal (o `main` atende).
    pub pedido_config_fiscal: bool,
    /// Cadastros › Pessoas foi clicado: o `main` troca para a tela de Pessoas.
    pub pedido_pessoas: bool,
    /// O editor da régua aberto.
    regua_edicao: Option<Vec<regua::EtapaEmEdicao>>,
    plano: plano_contas::EstadoPlano,
    conciliacao: conciliacao_banco::EstadoConciliacao,
    /// A carteira de cheques (aba Cheques).
    cheques: cheques::EstadoCheques,
    saude: Option<mod_financeiro::saude::Saude>,
    dre_mes: Option<Competencia>,
    dre: Option<mod_financeiro::ComparativoDre>,
    dfc: Option<mod_financeiro::dfc::Dfc>,
    /// O DFC pelo método indireto (do lucro ao caixa) do mesmo mês.
    dfc_indireto: Option<mod_financeiro::dfc::DfcIndireto>,
    /// A subaba do DFC: 0 = método direto, 1 = indireto, 2 = mês a mês, 3 = orçado × realizado.
    dfc_visao: u8,
    /// O DFC do ano por conta (mês a mês e orçado × realizado).
    dfc_mensal: dfc_mensal::EstadoDfcMensal,
    /// Dentro de Resultado: 0 = DRE, 1 = DFC, 2 = balancete, 3 = Simples, 4 = orçamento.
    visao_resultado: u8,
    aba_dashboard: visao_abas::AbaDashboard,
    resumos: Vec<visao_abas::ResumoDoPeriodo>,
    /// O resumo do Simples do mês (`None`: sem a permissão).
    simples: Option<Result<mod_estoque::simples::ResumoDoSimples, String>>,
    /// O formulário do mês de abertura e do faturamento de antes do Cardeal.
    form_simples: simples::FormHistoricoSimples,
    /// O orçamento do ano do mês escolhido (Resultado › Orçamento).
    orcamento: Option<Result<mod_financeiro::orcamento::OrcamentoAnual, String>>,
    /// O editor do orçamento de uma conta e a cópia do ano anterior.
    form_orcamento: orcamento::FormOrcamento,
    /// O balancete do mês (aba Resultado › Balancete).
    balancete: Option<Vec<cardeal_ledger::LinhaBalancete>>,
    projecao: Vec<mod_financeiro::ItemProjecaoCategoria>,
    ordenacao: Ordenacao,
    nomes: HashMap<Id, String>,
    clientes: Vec<ItemPessoa>,
    fornecedores: Vec<ItemPessoa>,
    categorias: Vec<CategoriaFinanceira>,
    /// Os centros de custo ativos (seletor do lançamento e cadastro).
    centros: Vec<mod_financeiro::ItemCentroDeCusto>,
    /// Todas as pessoas que podem ser parte de um lançamento: clientes, fornecedores,
    /// funcionários e sócios (sem repetir quem tem mais de um papel).
    pessoas: Vec<ItemPessoa>,
    analise: Vec<ItemTotalPorCategoria>,
    analise_meses: u8,
    recorrencias: Vec<Recorrencia>,
    contas: Vec<ItemContaResultado>,
    contas_receber: bool,
    // Dashboard ("Visão geral").
    /// A leitura do Consultor dentro da Visão geral (aberta por clique; nunca sozinha).
    leitura_ia: Option<crate::consultor::Consultor>,
    /// Quantos meses para trás a Visão geral mostra no "Resultado do mês" (0 = o atual).
    inicio_mes_atras: usize,
    /// As contas do disponível já foram lidas para a Visão geral.
    inicio_contas_lidas: bool,
    dash_receber: Dinheiro,
    dash_pagar: Dinheiro,
    dash_venc_receber: (usize, Dinheiro),
    dash_venc_pagar: (usize, Dinheiro),
    /// A aba Relatórios.
    relatorios: relatorios::EstadoRelatorios,
    /// Os quadros da semana, do mês, do próximo mês e do atraso (Visão geral).
    vencimentos: vencimentos::EstadoVencimentos,
    dash_recebido_mes: Dinheiro,
    dash_pago_mes: Dinheiro,
    /// O "em aberto" de cada espécie, carregado uma vez pelo painel e reaproveitado pela
    /// projeção das abas A receber/A pagar (antes cada uma consultava de novo).
    abertos_receber: Vec<ItemTituloEmAberto>,
    abertos_pagar: Vec<ItemTituloEmAberto>,
    /// Quantos títulos a geração de recorrências criou ao entrar — vira aviso no próximo
    /// quadro (o `carregar` não tem `egui::Context` para notificar).
    recorrencias_geradas: usize,
    /// O plano padrão já foi garantido nesta sessão (roda uma vez ao abrir o financeiro).
    padrao_garantido: bool,
    /// O que o plano padrão fez, para avisar quem abriu o financeiro.
    aviso_padrao: Option<String>,
    /// Receita, custo das peças e margem das OS faturadas no mês (`os.margem_das_ordens…`);
    /// `None` sem permissão de ver OS (o cartão some).
    dash_margem_os: Option<mod_os::MargemDasOrdens>,
    /// `Some` = modo "baixar várias": as parcelas marcadas na grade.
    selecao: Option<Vec<Id>>,
    serie: Vec<MesFluxo>,
    // Fluxo de caixa / bancos.
    fluxo_dias: i64,
    /// O recorte do extrato: 0 = tudo, 1 = só o caixa (fluxo de caixa), 2 = só os bancos
    /// (fluxo bancário).
    fluxo_recorte: u8,
    /// O extrato de uma conta só (o nome dela), aberto pelo "Extrato" de Contas bancárias.
    fluxo_conta: Option<String>,
    extrato: Vec<ItemMovimentoDisponivel>,
    /// Rótulo amigável por `origem_id` ("OS #123 — João Silva"), resolvido uma vez ao
    /// carregar o extrato — pedido explícito do usuário: o fluxo de caixa deve dizer de onde
    /// veio o dinheiro. Resolvido aqui na UI, nunca no financeiro (`docs/contratos-internos.md`
    /// §7 regra 2 — o financeiro só sabe `origem_modulo`/`origem_id`, não o que é uma OS).
    origem_labels: HashMap<Id, String>,
    /// Receita, custo das peças e margem por OS (`os.margem_da_ordem`), consultada ao abrir a
    /// baixa de uma parcela da OS; `None` dentro = sem permissão ou OS não achada. Limpo a
    /// cada `carregar` (a OS pode ter mudado).
    margens_os: HashMap<Id, Option<mod_os::MargemDaOrdemServico>>,
    contas_disp: Vec<ItemContaDisponivel>,
    /// O limite de aprovação e as contas a pagar acima dele.
    aprovacoes: aprovacoes::EstadoAprovacoes,
    /// O tipo e os dados bancários de cada conta do Disponível.
    dados_contas: Vec<mod_financeiro::DadosContaBancaria>,
    /// As transferências entre contas (aba Contas bancárias).
    transferencias: Vec<mod_financeiro::ItemTransferencia>,
    erro: Option<String>,
    dlg: Dlg,
    /// Cadastro rápido (cliente/fornecedor/categoria) aberto por cima do `dlg` principal —
    /// ver [`DlgRapido`].
    dlg_rapido: Option<DlgRapido>,
    /// Empresa ou pessoal.
    modo: Modo,
    /// A parte pessoal (carregada na primeira vez que a chave vai para "Pessoal").
    pessoal: pessoal::EstadoPessoal,
}

impl EstadoTelaFinanceiro {
    /// Depois de editar, encerrar ou criar uma recorrência: volta para a lista — a aba, se a
    /// pessoa veio por ela, ou o diálogo da lista.
    fn voltar_as_recorrencias(&mut self) {
        self.dlg = if self.aba == Aba::Recorrencias {
            Dlg::Fechado
        } else {
            Dlg::Recorrencias
        };
    }
}

/// Desenha a tela inteira.
pub fn mostrar(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    if let Some(aviso) = estado.aviso_padrao.take() {
        notificar(ui.ctx(), Notificacao::info(aviso));
    }
    if estado.recorrencias_geradas > 0 {
        let n = std::mem::take(&mut estado.recorrencias_geradas);
        notificar(
            ui.ctx(),
            Notificacao::info(if n == 1 {
                "1 título gerado de recorrência".to_owned()
            } else {
                format!("{n} títulos gerados de recorrências")
            }),
        );
    }

    let titulo = match estado.modo {
        Modo::Empresa => "Financeiro",
        Modo::Pessoal => "Financeiro pessoal",
    };
    LayoutTela::nova(titulo).mostrar_com_chave_e_abas(
        ui,
        estado,
        // A chave empresa/pessoal abre o cabeçalho; no da empresa, os grupos de abas vêm ao
        // lado, na mesma linha das ações (ou embaixo, na janela estreita).
        chave_modo,
        |ui, estado| {
            if estado.modo == Modo::Empresa {
                abas(ui, motor, sessao, estado, Nivel::Grupos);
            }
        },
        |ui, estado| match estado.modo {
            Modo::Empresa => acoes_empresa(ui, motor, sessao, estado),
            Modo::Pessoal => pessoal::acoes(ui, &mut estado.pessoal),
        },
        |ui, estado| {
            if estado.modo == Modo::Pessoal {
                pessoal::corpo(ui, motor, sessao, &mut estado.pessoal);
                return;
            }
            if matches!(estado.aba, Aba::Receber | Aba::Pagar) {
                // As contas: subabas e período numa linha só — eram duas faixas antes dos
                // indicadores, e a 1280 a grade ficava com uma linha acima da dobra.
                let mut mudou = false;
                ui.horizontal(|ui| {
                    abas(ui, motor, sessao, estado, Nivel::Subabas);
                    mudou = contas::presets_de_periodo(ui, &mut estado.periodo);
                });
                if mudou {
                    estado.carregar_parcelas_periodo(motor, sessao);
                }
                ui.add_space(Espaco::E12);
            } else {
                abas(ui, motor, sessao, estado, Nivel::Subabas);
            }

            if let Some(erro) = &estado.erro {
                ui.add(cardeal_ui::molecules::MensagemErro::nova(erro.clone()));
                ui.add_space(Espaco::E12);
            }
            match estado.aba {
                Aba::Visao => painel_visao(ui, motor, sessao, estado),
                Aba::Fluxo => painel_fluxo(ui, motor, sessao, estado),
                Aba::Bancos => painel_bancos(ui, sessao, estado),
                Aba::Custos => painel_custos(ui, motor, sessao, estado),
                Aba::Cobranca => painel_cobranca(ui, motor, sessao, estado),
                Aba::Resultado => painel_dre(ui, motor, sessao, estado),
                Aba::Relatorios => relatorios::painel(ui, motor, sessao, estado),
                Aba::Plano => painel_plano(ui, motor, sessao, estado),
                Aba::Conciliacao => painel_conciliacao(ui, motor, sessao, estado),
                Aba::Cheques => cheques::painel_cheques(ui, motor, sessao, estado),
                Aba::Aprovacoes => aprovacoes::painel(ui, motor, sessao, estado),
                Aba::Grupo => grupo::painel(ui, motor, sessao, &mut estado.grupo),
                Aba::Contador => contador::painel(ui, motor, sessao, &mut estado.contador),
                Aba::Recorrencias => painel_recorrencias(ui, motor, sessao, estado),
                Aba::Centros => centros::painel(ui, motor, sessao, estado),
                Aba::Pessoas => {}
                Aba::Orcamento => painel_dre(ui, motor, sessao, estado),
                _ => lista(ui, motor, sessao, estado),
            }
        },
    );

    if estado.modo == Modo::Pessoal {
        pessoal::dialogos(ui.ctx(), motor, sessao, &mut estado.pessoal);
        return;
    }
    match estado.dlg {
        Dlg::Fechado => {}
        Dlg::Lancar(_) => dialogo_lancar(ui.ctx(), motor, sessao, estado),
        Dlg::Baixar { .. } => dialogo_baixar(ui.ctx(), motor, sessao, estado),
        Dlg::BaixarLote { .. } => dialogo_baixar_lote(ui.ctx(), motor, sessao, estado),
        Dlg::Analise => dialogo_analise(ui.ctx(), motor, sessao, estado),
        Dlg::Recorrencias => dialogo_recorrencias(ui.ctx(), motor, sessao, estado),
        Dlg::NovaRecorrencia(_) => dialogo_nova_recorrencia(ui.ctx(), motor, sessao, estado),
        Dlg::EditarRecorrencia(_) => dialogo_editar_recorrencia(ui.ctx(), motor, sessao, estado),
        Dlg::EncerrarRecorrencia { .. } => {
            dialogo_encerrar_recorrencia(ui.ctx(), motor, sessao, estado);
        }
        Dlg::NovaContaBancaria { .. } => dialogo_conta_bancaria(ui.ctx(), motor, sessao, estado),
        Dlg::DadosConta { .. } => bancos::dialogo_dados_conta(ui.ctx(), motor, sessao, estado),
        Dlg::SaldoInicial { .. } => dialogo_saldo_inicial(ui.ctx(), motor, sessao, estado),
        Dlg::Transferir(_) => dialogo_transferir(ui.ctx(), motor, sessao, estado),
        Dlg::CancelarTransferencia { .. } => {
            dialogo_cancelar_transferencia(ui.ctx(), motor, sessao, estado);
        }
        Dlg::DesativarConta { .. } => confirmar_desativacao(ui.ctx(), motor, sessao, estado),
        Dlg::NovaCategoria { .. } => dialogo_categoria(ui.ctx(), motor, sessao, estado),
        Dlg::ImportarContas(_) => importacao::dialogo(ui.ctx(), motor, sessao, estado),
        Dlg::Atrasadas { receber } => atrasadas::dialogo(ui.ctx(), sessao, estado, receber),
    }
    if estado.dlg_rapido.is_some() {
        dialogo_rapido(ui.ctx(), motor, sessao, estado);
    }
}

/// "CONTAS  [Da empresa | Pessoais]" — a chave entre o financeiro da empresa e o do usuário.
fn chave_modo(ui: &mut egui::Ui, estado: &mut EstadoTelaFinanceiro) {
    ui.horizontal(|ui| {
        ui.add(Rotulo::sobrelinha("Contas"));
        ui.add_space(Espaco::E8);
        if let Some(modo) =
            Abas::nova(&[(Modo::Empresa, "Da empresa"), (Modo::Pessoal, "Pessoais")])
                .selecionada(estado.modo)
                .id_salt("financeiro-modo")
                .mostrar(ui)
        {
            estado.modo = modo;
        }
    });
}

fn acoes_empresa(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    // Os dois lançamentos de qualquer aba; o da aba "A pagar" vem primeiro nela.
    let pagar_primeiro = estado.aba == Aba::Pagar;
    for a_receber in [!pagar_primeiro, pagar_primeiro] {
        let rot = if a_receber {
            "+ A receber"
        } else {
            "+ A pagar"
        };
        // Na cor da marca, como todo botão principal: um botão vermelho cheio lia como "apagar"
        // numa tela em que pagar conta é rotina. O rótulo já diz o lado do caixa.
        let b = if a_receber == !pagar_primeiro {
            Botao::primario(rot).tecla(ATALHO_NOVO)
        } else {
            Botao::secundario(rot)
        };
        if ui.add(b).clicked() {
            estado.dlg = Dlg::Lancar(FormLancar::novo(a_receber));
        }
    }
    let (rot, papel) = if pagar_primeiro {
        ("Novo favorecido", Papel::Fornecedor)
    } else {
        ("Novo cliente", Papel::Cliente)
    };
    // Os lançamentos ficam à mostra; cadastros rápidos, recorrências e a importação (coisa de
    // vez em quando) vão para o "Mais…" — uma fileira de links coloridos competia com eles.
    let importar = sessao.concede("financeiro.titulo.importar");
    let mut menu = MenuAcoes::novo("Mais…")
        .id_salt("financeiro-cabecalho")
        .item(rot)
        .item("Nova categoria")
        .item_explicado("Recorrências", "Aluguel, salários, mensalidades…");
    if importar {
        menu = menu.item_explicado("Importar contas em aberto…", "Planilha do sistema antigo");
    }
    match menu.mostrar(ui) {
        Some(0) => {
            estado.dlg_rapido = Some(DlgRapido::Pessoa {
                alvo: AlvoRapido::Nenhum,
                papel,
                pessoa: crate::pessoa::EstadoPessoa::cadastro(),
            });
        }
        Some(1) => {
            estado.dlg = Dlg::NovaCategoria {
                nome: String::new(),
                especie: None,
            };
        }
        Some(2) => {
            estado.carregar_recorrencias(motor, sessao);
            estado.aba = Aba::Recorrencias;
        }
        Some(3) if importar => {
            estado.dlg = Dlg::ImportarContas(importacao::EstadoImportacaoContas::default());
        }
        _ => {}
    }
}

/// As abas em 6 grupos (eram 13 soltas): quem não é do financeiro acha "onde está" pelo
/// assunto. O componente é o `AbasEmGrupos` do design system.
#[derive(Clone, Copy)]
enum Nivel {
    Grupos,
    Subabas,
}

fn abas(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    nivel: Nivel,
) {
    let mut relatorios = vec![
        (Aba::Resultado, "DRE e caixa"),
        (Aba::Relatorios, "Relatórios"),
    ];
    if estado.grupo.ha_grupo() {
        relatorios.push((Aba::Grupo, "Grupo de empresas"));
    }
    if sessao.concede("financeiro.contador.ver") {
        relatorios.push((Aba::Contador, "Contador"));
    }
    let rotulo_aprovacoes = match estado.aprovacoes.pendentes() {
        0 => "Aprovações".to_owned(),
        n => format!("Aprovações · {n}"),
    };
    let grupos = [
        Grupo::novo("Dashboard", vec![(Aba::Visao, "Dashboard")]),
        Grupo::novo("Movimentações", {
            let mut mov = vec![
                (Aba::Receber, "Contas a receber"),
                (Aba::Pagar, "Contas a pagar"),
            ];
            if estado.aprovacoes.painel.limite.is_some()
                || sessao.concede(mod_financeiro::aprovacao::PERMISSAO_APROVAR)
            {
                mov.push((Aba::Aprovacoes, rotulo_aprovacoes.as_str()));
            }
            mov.push((Aba::Cobranca, "Cobrança"));
            mov.push((Aba::Fluxo, "Extrato e movimento"));
            mov.push((Aba::Cheques, "Cheques"));
            mov
        }),
        Grupo::novo("Recorrências", vec![(Aba::Recorrencias, "Recorrências")]),
        Grupo::novo(
            "Planejamento",
            vec![
                (Aba::Custos, "Por categoria"),
                (Aba::Orcamento, "Orçamento"),
            ],
        ),
        Grupo::novo("Relatórios", relatorios),
        Grupo::novo(
            "Cadastros",
            vec![
                (Aba::Plano, "Plano de contas"),
                (Aba::Centros, "Centros de custo"),
                (Aba::Pessoas, "Pessoas"),
                (Aba::Bancos, "Contas bancárias"),
            ],
        ),
        Grupo::novo(
            "Conciliações",
            vec![(Aba::Conciliacao, "Conciliação bancária")],
        ),
    ];
    let barra = AbasEmGrupos::novas(&grupos, estado.aba).id_salt("financeiro-abas");
    let nova = match nivel {
        Nivel::Grupos => barra.mostrar_grupos(ui),
        Nivel::Subabas => barra.mostrar_subabas(ui),
    };
    if let Some(nova) = nova {
        if nova == Aba::Pessoas {
            estado.pedido_pessoas = true;
            return;
        }
        estado.aba = nova;
        match nova {
            Aba::Orcamento => estado.visao_resultado = 4,
            Aba::Resultado if estado.visao_resultado == 4 => estado.visao_resultado = 0,
            _ => {}
        }
        estado.carregar(motor, sessao);
        if nova == Aba::Recorrencias {
            estado.carregar_recorrencias(motor, sessao);
        }
    }
}

/// Recorte da lista de parcelas pelo grupo de quem paga ou recebe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FiltroGrupo {
    Todos,
    De(Papel),
}

/// Os grupos de pessoas que o Financeiro lista, com o nome no filtro.
const GRUPOS_DE_PESSOAS: [(Papel, &str); 7] = [
    (Papel::Cliente, "Clientes"),
    (Papel::Fornecedor, "Fornecedores"),
    (Papel::Funcionario, "Funcionários"),
    (Papel::Socio, "Sócios"),
    (Papel::Banco, "Bancos"),
    (Papel::Transportadora, "Transportadoras"),
    (Papel::Vendedor, "Vendedores"),
];

/// Recorte de categoria da lista de parcelas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FiltroCategoria {
    Todas,
    /// Só as sem categoria (para classificar).
    Sem,
    Uma(Id),
}

impl FiltroCategoria {
    fn combina(self, categoria: Option<Id>) -> bool {
        match self {
            Self::Todas => true,
            Self::Sem => categoria.is_none(),
            Self::Uma(id) => categoria == Some(id),
        }
    }
}

/// Recorte de situação da lista de parcelas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FiltroParcelas {
    Todas,
    EmAberto,
    Vencidas,
    Quitadas,
}

impl FiltroParcelas {
    fn combina(self, p: &ItemTituloEmAberto, hoje: Data) -> bool {
        match self {
            Self::Todas => true,
            Self::EmAberto => p.estado.aceita_baixa(),
            Self::Vencidas => p.estado.aceita_baixa() && p.vencimento < hoje,
            Self::Quitadas => p.estado == EstadoParcela::Quitada,
        }
    }
}

fn nome_mes(comp: Competencia) -> String {
    const M: [&str; 12] = [
        "jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez",
    ];
    let i = (comp.mes().clamp(1, 12) - 1) as usize;
    format!("{}/{:02}", M[i], comp.ano() % 100)
}

#[cfg(feature = "demo")]
impl EstadoTelaFinanceiro {
    /// Leva a tela à cena de demonstração (`demo_app`).
    pub fn preparar_demo(&mut self, motor: &Motor, sessao: &Sessao, cena: &str) {
        match cena {
            "financeiro" => {}
            "financeiro-lancar-simples"
            | "financeiro-lancar-parcelas"
            | "financeiro-lancar-parcelado"
            | "financeiro-lancar-recorrencia" => {
                self.aba = Aba::Pagar;
                let mut f = FormLancar::novo(false);
                f.valor = "2.400,00".to_owned();
                f.descricao = "Aluguel do galpão".to_owned();
                f.pagamento.condicao.pago = false;
                if cena != "financeiro-lancar-simples" {
                    f.repetir = true;
                    f.parcelas = "4".to_owned();
                    f.repetir_como = if cena == "financeiro-lancar-recorrencia" {
                        Repeticao::Recorrencia
                    } else {
                        Repeticao::Parcelamento
                    };
                }
                self.dlg = Dlg::Lancar(f);
            }
            "financeiro-custos" => self.aba = Aba::Custos,
            "financeiro-centros" => {
                self.aba = Aba::Centros;
                for nome in ["Administrativo", "Comercial", "Fábrica", "Logística"] {
                    let _: Result<mod_financeiro::CentroDeCustoCriado, _> = motor.executar(
                        sessao,
                        "financeiro.criar_centro_custo.v1",
                        &mod_financeiro::CriarCentroDeCusto {
                            nome: nome.to_owned(),
                        },
                    );
                }
                self.carregar_centros(motor, sessao);
            }
            "financeiro-recorrencias" => {
                self.aba = Aba::Recorrencias;
                self.carregar_recorrencias(motor, sessao);
            }
            "financeiro-atrasadas" => self.dlg = Dlg::Atrasadas { receber: false },
            "financeiro-dre" => self.aba = Aba::Resultado,
            "financeiro-cobranca" => self.aba = Aba::Cobranca,
            "financeiro-cheques" => {
                self.aba = Aba::Cheques;
                cheques::preparar_demo(motor, sessao);
            }
            "financeiro-plano" => self.aba = Aba::Plano,
            "financeiro-conciliacao" => self.aba = Aba::Conciliacao,
            "financeiro-dfc" => {
                self.aba = Aba::Resultado;
                self.visao_resultado = 1;
            }
            "financeiro-dfc-mensal" | "financeiro-dfc-projetado" => {
                self.aba = Aba::Resultado;
                self.visao_resultado = 1;
                self.dfc_visao = 2;
                if cena == "financeiro-dfc-projetado" {
                    self.dfc_mensal.fonte = dfc_mensal::Fonte::Projetado;
                }
            }
            "financeiro-orcado" | "financeiro-orcado-mensal" => {
                self.aba = Aba::Resultado;
                self.visao_resultado = 1;
                self.dfc_visao = 3;
                self.dfc_mensal.comparado_mes_a_mes = cena == "financeiro-orcado-mensal";
            }
            "financeiro-orcamento" => {
                self.aba = Aba::Resultado;
                self.visao_resultado = 4;
                self.form_orcamento.planilha = true;
            }
            "financeiro-relatorios"
            | "financeiro-relatorio-dia"
            | "financeiro-relatorio-previsto" => {
                self.aba = Aba::Relatorios;
                self.relatorios.qual = match cena {
                    "financeiro-relatorio-dia" => relatorios::QualRelatorio::PagamentosPorDia,
                    "financeiro-relatorio-previsto" => relatorios::QualRelatorio::FluxoPrevisto,
                    "financeiro-relatorios" => relatorios::QualRelatorio::Central,
                    _ => relatorios::QualRelatorio::ContasAPagar,
                };
            }
            "financeiro-pagar" => self.aba = Aba::Pagar,
            "financeiro-aprovacoes" => {
                self.aba = Aba::Aprovacoes;
                let _: Result<(), _> = motor.executar(
                    sessao,
                    "financeiro.definir_limite_de_aprovacao.v1",
                    &mod_financeiro::aprovacao::DefinirLimiteDeAprovacao {
                        limite: Some(Dinheiro::reais(1_000)),
                    },
                );
            }
            "financeiro-fluxo" => self.aba = Aba::Fluxo,
            "financeiro-bancos" | "financeiro-conta-editar" => self.aba = Aba::Bancos,
            "financeiro-extrato-conta" => {
                self.aba = Aba::Fluxo;
                self.fluxo_dias = 90;
            }
            "financeiro-pessoal" | "financeiro-cartoes" | "financeiro-pessoal-novo" => {
                self.modo = Modo::Pessoal;
                self.pessoal.preparar_demo(motor, sessao, cena);
            }
            _ => {
                self.aba = Aba::Receber;
                self.periodo.preset = PresetPeriodo::Semestre;
            }
        }
        self.carregar(motor, sessao);
        if matches!(
            cena,
            "financeiro-recorrencias"
                | "financeiro-recorrencia-editar"
                | "financeiro-recorrencia-encerrar"
        ) {
            self.carregar_recorrencias(motor, sessao);
            self.dlg = Dlg::Recorrencias;
            if let Some(r) = self.recorrencias.iter().find(|r| r.ativa) {
                if cena == "financeiro-recorrencia-encerrar" {
                    self.dlg = Dlg::EncerrarRecorrencia {
                        id: r.id,
                        descricao: r.descricao.clone(),
                        cancelar_futuras: true,
                    };
                } else if cena == "financeiro-recorrencia-editar" {
                    self.dlg = Dlg::EditarRecorrencia(recorrencias::FormEditarRecorrencia::de(r));
                }
            }
        }
        if cena == "financeiro-aprovacoes" {
            // Uma rejeitada, para a cena mostrar as situações.
            if let Some(i) = self.aprovacoes.painel.itens.get(1) {
                let _: Result<(), _> = motor.executar(
                    sessao,
                    "financeiro.decidir_pagamento.v1",
                    &mod_financeiro::aprovacao::DecidirPagamento {
                        titulo: i.titulo,
                        aprovar: false,
                        comentario: "Conferir a nota antes".into(),
                    },
                );
                self.aprovacoes.carregar(motor, sessao);
            }
        }
        if cena == "financeiro-conta-editar" {
            if let Some(c) = self.contas_disp.iter().find(|c| c.nome == "Nubank") {
                self.dlg = Dlg::DadosConta {
                    conta: c.conta,
                    nome: c.nome.clone(),
                    dados: bancos::FormDadosConta::default(),
                };
            }
        }
        if cena == "financeiro-extrato-conta" {
            self.fluxo_conta = self
                .contas_disp
                .iter()
                .find(|c| !c.e_caixa)
                .map(|c| c.nome.clone());
        }
        if cena == "financeiro-lancar" {
            let mut f = FormLancar::novo(false);
            f.pessoa.nenhuma = false;
            f.pessoa.novo = true;
            f.pessoa.nome = "Distribuidora Peças BH".to_owned();
            f.pessoa.telefone = "(31) 3333-4444".to_owned();
            f.descricao = "Tela de reposição — OS 12".to_owned();
            f.valor = "180,00".to_owned();
            self.dlg = Dlg::Lancar(f);
        }
        if cena == "financeiro-lote" {
            self.selecao = Some(
                self.parcelas
                    .iter()
                    .filter(|p| p.estado.aceita_baixa())
                    .map(|p| p.parcela)
                    .collect(),
            );
        }
        if cena == "financeiro-baixa" {
            let da_os = self.parcelas.iter().find(|p| p.origem_modulo == "os");
            if let Some(p) = da_os.or_else(|| self.parcelas.first()) {
                self.dlg = Dlg::da_parcela(p, None);
            }
        }
    }
}

impl Dlg {
    /// O diálogo de uma parcela (baixa, histórico e ajustes); `secao` abre uma das seções de
    /// ajuste já expandida — o caminho do "Editar"/"Excluir" da linha da lista.
    pub(super) fn da_parcela(p: &ItemTituloEmAberto, secao: Option<SecaoAjuste>) -> Self {
        Self::Baixar {
            parcela: p.parcela,
            valor: p.saldo().formatar(),
            data: Data::hoje(Fuso::BRASILIA).to_string(),
            pagamento: crate::pagamento::EstadoPagamento::novo(MeioPagamento::Pix)
                .com_todas_as_contas(),
            baixas: Vec::new(),
            baixas_carregadas: false,
            motivo_estorno: String::new(),
            situacao: None,
            valor_sugerido: String::new(),
            renegociar: FormRenegociar::default(),
            ajuste: FormAjuste {
                abrir: secao,
                so_ajuste: secao.is_some(),
                ..FormAjuste::default()
            },
        }
    }
}

impl EstadoTelaFinanceiro {
    /// Abre direto em "Contas bancárias" (os primeiros passos levam para cá).
    pub fn abrir_bancos(&mut self, motor: &Motor, sessao: &Sessao) {
        self.aba = Aba::Bancos;
        self.carregar(motor, sessao);
    }
}
