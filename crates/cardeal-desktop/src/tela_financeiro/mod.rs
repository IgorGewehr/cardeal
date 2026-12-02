//! Tela de Financeiro — Contas a Receber / a Pagar. `docs/modulos/financeiro.md`.
//!
//! Duas abas (a receber / a pagar), cada uma a lista inteira de parcelas em aberto.
//! "+ Lançar título" e o clique numa linha abrem o `Dialogo` — ver a parcela e **dar baixa**.

mod ajustes;
mod baixa;
mod balancete;
mod bancos;
mod cadastro_rapido;
mod carga;
mod cheques;
mod cobranca;
mod conciliacao_banco;
mod conferencia;
mod contador;
mod contas;
mod custos;
mod dfc_mensal;
mod dre;
pub(crate) mod exportar;
mod fluxo;
mod grupo;
mod importacao;
mod lancar;
mod orcamento;
mod orcamento_planilha;
mod pacote_contador;
mod pessoal;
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

use std::collections::HashMap;

use ajustes::*;
use baixa::*;
use bancos::*;
use cadastro_rapido::*;
use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Competencia, Data, Dinheiro, Fuso, Id, Periodo};
use cardeal_ledger::Contraparte;
use cardeal_modkit::Icone;
use cardeal_ui::atoms::{Botao, Divisor, Etiqueta, Rotulo, Tom, ValorDinheiro, ATALHO_NOVO};
use cardeal_ui::molecules::{
    dado, Abas, BarraFiltros, Campo, CartaoKpi, EstadoVazio, Mascara, SecaoExpansivel, SeletorOpcao,
};
use cardeal_ui::organisms::{
    notificar, ColunaGrade, Dialogo, Direcao, FaixaKpi, Grade, GraficoBarras,
    GraficoBarrasHorizontais, LayoutTela, Notificacao, Ordenacao, Painel, SerieBarras,
};
use cardeal_ui::tokens::{Espaco, TemaUi};
use cobranca::*;
use conciliacao_banco::*;
use contas::*;
use custos::*;
use dre::*;
use eframe::egui;
use fluxo::*;
use lancar::*;
use mod_clientes::{ItemPessoa, Papel, PessoaCadastrada, PessoasPorPapel};
use mod_financeiro::{
    BaixarPagamento, BaixarRecebimento, BaixasDaParcela, CategoriaFinanceira, Categorias,
    ContaBancariaCriada, ContasDeResultado, ContasDisponiveis, CriarCategoria, CriarContaBancaria,
    CriarRecorrencia, EspecieTitulo, EstadoParcela, EstornarBaixa, ExtratoDisponivel, ItemBaixa,
    ItemContaDisponivel, ItemContaResultado, ItemMovimentoDisponivel, ItemTituloEmAberto,
    ItemTotalPorCategoria, LancarTituloAPagar, LancarTituloAReceber, MeioPagamento,
    ParcelasAPagarNoPeriodo, ParcelasAReceberNoPeriodo, Periodicidade, Recorrencia, Recorrencias,
    TipoValor, TitulosAPagarEmAberto, TitulosAReceberEmAberto, TotalPagoNoPeriodo,
    TotalPorCategoriaNoPeriodo, TotalRecebidoNoPeriodo,
};
use plano_contas::*;
use recorrencias::*;
use renegociar::*;
use saude::*;
use visao::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Aba {
    #[default]
    Visao,
    Receber,
    Pagar,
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
    NovaContaBancaria {
        nome: String,
        /// O saldo de hoje, opcional — vira o saldo inicial da conta.
        saldo: String,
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
            pessoa: crate::pessoa::EstadoPessoa::sem_pessoa(),
            descricao: String::new(),
            valor: String::new(),
            data: Data::hoje(Fuso::BRASILIA).to_string(),
            categoria: None,
            pagamento: crate::pagamento::EstadoPagamento::novo(MeioPagamento::Pix),
            preenchido_para: None,
            aviso_preenchido: None,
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
    /// Aba Custos: receitas em vez de custos, quantos meses, e a projeção carregada.
    custos_receitas: bool,
    custos_meses: u8,
    /// Aba Resultado (DRE): o mês escolhido (`None` = o atual) e o comparativo carregado.
    /// Aba Cobrança: o aging carregado e se está olhando o a pagar.
    aging: Option<mod_financeiro::aging::Aging>,
    cobranca_pagar: bool,
    /// A fila de hoje da régua de cobrança.
    fila_cobranca: Option<mod_financeiro::FilaDoDia>,
    /// A situação fiscal (para o aviso do certificado na Visão).
    situacao_fiscal: Option<mod_fiscal::SituacaoFiscalDaEmpresa>,
    /// O aviso do certificado pediu para abrir Configurações › Fiscal (o `main` atende).
    pub pedido_config_fiscal: bool,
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
    analise: Vec<ItemTotalPorCategoria>,
    analise_meses: u8,
    recorrencias: Vec<Recorrencia>,
    contas: Vec<ItemContaResultado>,
    contas_receber: bool,
    // Dashboard ("Visão geral").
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

/// Desenha a tela inteira.
pub fn mostrar(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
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
    LayoutTela::nova(titulo).mostrar(
        ui,
        estado,
        |ui, estado| match estado.modo {
            Modo::Empresa => acoes_empresa(ui, motor, sessao, estado),
            Modo::Pessoal => pessoal::acoes(ui, &mut estado.pessoal),
        },
        |ui, estado| {
            chave_modo(ui, estado);
            ui.add_space(Espaco::E12);
            if estado.modo == Modo::Pessoal {
                pessoal::corpo(ui, motor, sessao, &mut estado.pessoal);
                return;
            }
            abas(ui, motor, sessao, estado);
            ui.add_space(Espaco::E16);

            if let Some(erro) = &estado.erro {
                ui.add(
                    Rotulo::interface(erro.clone())
                        .quebravel()
                        .cor(ui.cores().negativo),
                );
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
                Aba::Grupo => grupo::painel(ui, motor, sessao, &mut estado.grupo),
                Aba::Contador => contador::painel(ui, motor, sessao, &mut estado.contador),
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
        Dlg::NovaContaBancaria { .. } => dialogo_conta_bancaria(ui.ctx(), motor, sessao, estado),
        Dlg::SaldoInicial { .. } => dialogo_saldo_inicial(ui.ctx(), motor, sessao, estado),
        Dlg::Transferir(_) => dialogo_transferir(ui.ctx(), motor, sessao, estado),
        Dlg::CancelarTransferencia { .. } => {
            dialogo_cancelar_transferencia(ui.ctx(), motor, sessao, estado);
        }
        Dlg::DesativarConta { .. } => confirmar_desativacao(ui.ctx(), motor, sessao, estado),
        Dlg::NovaCategoria { .. } => dialogo_categoria(ui.ctx(), motor, sessao, estado),
        Dlg::ImportarContas(_) => importacao::dialogo(ui.ctx(), motor, sessao, estado),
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
        // Verde = dinheiro que entra, vermelho = que sai: o botão já diz o lado do caixa.
        let tom = if a_receber {
            Tom::Positivo
        } else {
            Tom::Negativo
        };
        let b = if a_receber == !pagar_primeiro {
            Botao::primario(rot).tom(tom).tecla(ATALHO_NOVO)
        } else {
            Botao::secundario(rot).tom(tom)
        };
        if ui.add(b).clicked() {
            estado.dlg = Dlg::Lancar(FormLancar::novo(a_receber));
        }
    }
    let (rot, papel) = if pagar_primeiro {
        ("+ Favorecido", Papel::Fornecedor)
    } else {
        ("+ Cliente", Papel::Cliente)
    };
    // Cadastros e configurações ficam um degrau abaixo dos lançamentos (fantasma), para o
    // olho achar primeiro "+ A receber"/"+ A pagar".
    if ui.add(Botao::fantasma(rot)).clicked() {
        estado.dlg_rapido = Some(DlgRapido::Pessoa {
            alvo: AlvoRapido::Nenhum,
            papel,
            pessoa: crate::pessoa::EstadoPessoa::cadastro(),
        });
    }
    if ui.add(Botao::fantasma("+ Categoria")).clicked() {
        estado.dlg = Dlg::NovaCategoria {
            nome: String::new(),
            especie: None,
        };
    }
    if ui.add(Botao::fantasma("Recorrências")).clicked() {
        estado.carregar_recorrencias(motor, sessao);
        estado.dlg = Dlg::Recorrencias;
    }
    // A implantação: o que já estava em aberto no sistema antigo.
    if sessao.concede("financeiro.titulo.importar")
        && ui
            .add(Botao::fantasma("Importar contas em aberto…"))
            .clicked()
    {
        estado.dlg = Dlg::ImportarContas(importacao::EstadoImportacaoContas::default());
    }
}

/// Os grupos do primeiro nível de abas: 6 em vez de 13 telas soltas, cada um com as suas
/// subabas — quem não é do financeiro acha "onde está" pelo assunto, não pela lista inteira.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GrupoAba {
    Visao,
    Receber,
    Pagar,
    CaixaBancos,
    Resultados,
    PlanoContador,
}

impl Aba {
    const fn grupo(self) -> GrupoAba {
        match self {
            Self::Visao => GrupoAba::Visao,
            Self::Receber | Self::Cobranca => GrupoAba::Receber,
            Self::Pagar => GrupoAba::Pagar,
            Self::Fluxo | Self::Bancos | Self::Conciliacao | Self::Cheques => GrupoAba::CaixaBancos,
            Self::Resultado | Self::Custos | Self::Relatorios | Self::Grupo => GrupoAba::Resultados,
            Self::Plano | Self::Contador => GrupoAba::PlanoContador,
        }
    }
}

/// As subabas de um grupo, na ordem (só as que a sessão e a empresa têm).
fn subabas(
    grupo: GrupoAba,
    sessao: &Sessao,
    estado: &EstadoTelaFinanceiro,
) -> Vec<(Aba, &'static str)> {
    match grupo {
        GrupoAba::Visao => vec![(Aba::Visao, "Visão geral")],
        GrupoAba::Receber => vec![
            (Aba::Receber, "Contas a receber"),
            (Aba::Cobranca, "Cobrança"),
        ],
        GrupoAba::Pagar => vec![(Aba::Pagar, "Contas a pagar")],
        GrupoAba::CaixaBancos => vec![
            (Aba::Fluxo, "Movimento"),
            (Aba::Bancos, "Contas bancárias"),
            (Aba::Conciliacao, "Conciliação"),
            (Aba::Cheques, "Cheques"),
        ],
        GrupoAba::Resultados => {
            let mut v = vec![
                (Aba::Resultado, "DRE e caixa"),
                (Aba::Custos, "Por categoria"),
                (Aba::Relatorios, "Relatórios"),
            ];
            if estado.grupo.ha_grupo() {
                v.push((Aba::Grupo, "Grupo de empresas"));
            }
            v
        }
        GrupoAba::PlanoContador => {
            let mut v = vec![(Aba::Plano, "Plano de contas")];
            if sessao.concede("financeiro.contador.ver") {
                v.push((Aba::Contador, "Contador"));
            }
            v
        }
    }
}

fn abas(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaFinanceiro) {
    let grupos = [
        (GrupoAba::Visao, "Visão geral"),
        (GrupoAba::Receber, "A receber"),
        (GrupoAba::Pagar, "A pagar"),
        (GrupoAba::CaixaBancos, "Caixa e bancos"),
        (GrupoAba::Resultados, "Resultados"),
        (GrupoAba::PlanoContador, "Plano e contador"),
    ];
    let mut nova = None;
    if let Some(g) = Abas::nova(&grupos)
        .navegacao()
        .selecionada(estado.aba.grupo())
        .mostrar(ui)
    {
        nova = subabas(g, sessao, estado).first().map(|(a, _)| *a);
    }
    let subs = subabas(estado.aba.grupo(), sessao, estado);
    if subs.len() > 1 {
        ui.add_space(Espaco::E12);
        if let Some(a) = Abas::nova(&subs)
            .selecionada(estado.aba)
            .id_salt("financeiro-subabas")
            .mostrar(ui)
        {
            nova = Some(a);
        }
    }
    if let Some(nova) = nova.filter(|a| *a != estado.aba) {
        estado.aba = nova;
        estado.carregar(motor, sessao);
    }
}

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
            "financeiro-custos" => self.aba = Aba::Custos,
            "financeiro-dre" => self.aba = Aba::Resultado,
            "financeiro-cobranca" => self.aba = Aba::Cobranca,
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
                    _ => relatorios::QualRelatorio::ContasAPagar,
                };
            }
            "financeiro-pagar" => self.aba = Aba::Pagar,
            "financeiro-fluxo" => self.aba = Aba::Fluxo,
            "financeiro-bancos" => self.aba = Aba::Bancos,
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
                self.dlg = Dlg::Baixar {
                    parcela: p.parcela,
                    valor: p.saldo().formatar(),
                    data: Data::hoje(Fuso::BRASILIA).to_string(),
                    pagamento: crate::pagamento::EstadoPagamento::novo(MeioPagamento::Pix),
                    baixas: Vec::new(),
                    baixas_carregadas: false,
                    motivo_estorno: String::new(),
                    situacao: None,
                    valor_sugerido: String::new(),
                    renegociar: FormRenegociar::default(),
                    ajuste: FormAjuste::default(),
                };
            }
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
