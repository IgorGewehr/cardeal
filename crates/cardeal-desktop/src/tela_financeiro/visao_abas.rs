//! As abas do Dashboard do Financeiro e o resumo de semana, mês e próximo mês (previsto,
//! realizado e pendente), pedidos pelo cliente.

use super::visao::{grafico_caixa, kpi};
use super::*;

/// A aba aberta no Dashboard.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum AbaDashboard {
    #[default]
    VisaoGeral,
    Vencimentos,
    Temporal,
    Indicadores,
    Projecoes,
}

const ABAS: [(AbaDashboard, &str); 5] = [
    (AbaDashboard::VisaoGeral, "Visão geral"),
    (AbaDashboard::Vencimentos, "Próximos vencimentos"),
    (AbaDashboard::Temporal, "Análise temporal"),
    (AbaDashboard::Indicadores, "Indicadores"),
    (AbaDashboard::Projecoes, "Projeções"),
];

/// Um lado (a receber ou a pagar) de um período, pelo vencimento das parcelas.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Lado {
    previsto: Dinheiro,
    realizado: Dinheiro,
    pendente: Dinheiro,
}

/// Um cartão do resumo.
#[derive(Debug, Clone, Default)]
pub(super) struct ResumoDoPeriodo {
    titulo: &'static str,
    de: Data,
    ate: Data,
    receber: Lado,
    pagar: Lado,
}

/// Semana corrente (segunda a domingo), mês corrente e próximo mês.
fn periodos(hoje: Data) -> [(&'static str, Data, Data); 3] {
    let desde_segunda = (hoje.dia_da_semana() as i32 + 6) % 7;
    let segunda = hoje.mais_dias(-desde_segunda);
    let proximo = hoje.inicio_do_mes().mais_meses(1);
    [
        ("Resumo semanal", segunda, segunda.mais_dias(6)),
        ("Mês corrente", hoje.inicio_do_mes(), hoje.fim_do_mes()),
        ("Próximo mês", proximo, proximo.fim_do_mes()),
    ]
}

fn lado(parcelas: &[ItemTituloEmAberto], de: Data, ate: Data) -> Lado {
    use mod_financeiro::EstadoParcela as E;
    let mut l = Lado::default();
    for p in parcelas {
        if p.vencimento < de
            || p.vencimento > ate
            || matches!(p.estado, E::Cancelada | E::Renegociada)
        {
            continue;
        }
        l.previsto += p.valor_original;
        l.realizado += p.valor_baixado;
        if p.estado.aceita_baixa() {
            l.pendente += p.saldo();
        }
    }
    l
}

impl EstadoTelaFinanceiro {
    pub(super) fn carregar_resumos(&mut self, motor: &Motor, sessao: &Sessao) {
        let hoje = Data::hoje(Fuso::BRASILIA);
        let janelas = periodos(hoje);
        let de = janelas.iter().map(|j| j.1).min().unwrap_or(hoje);
        let periodo = Periodo::novo(de, janelas[2].2);
        let receber = motor.consultar(
            sessao,
            "financeiro.parcelas_a_receber_no_periodo.v1",
            &ParcelasAReceberNoPeriodo { periodo },
        );
        let receber: Vec<ItemTituloEmAberto> = self.anotar(receber).unwrap_or_default();
        let pagar = motor.consultar(
            sessao,
            "financeiro.parcelas_a_pagar_no_periodo.v1",
            &ParcelasAPagarNoPeriodo { periodo },
        );
        let pagar: Vec<ItemTituloEmAberto> = self.anotar(pagar).unwrap_or_default();
        self.resumos = janelas
            .into_iter()
            .map(|(titulo, de, ate)| ResumoDoPeriodo {
                titulo,
                de,
                ate,
                receber: lado(&receber, de, ate),
                pagar: lado(&pagar, de, ate),
            })
            .collect();
    }
}

pub(super) fn painel_visao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    if let Some(aba) = Abas::nova(&ABAS)
        .selecionada(estado.aba_dashboard)
        .id_salt("financeiro-dashboard")
        .mostrar(ui)
    {
        estado.aba_dashboard = aba;
    }
    ui.add_space(Espaco::E16);
    match estado.aba_dashboard {
        AbaDashboard::VisaoGeral => visao_geral(ui, motor, sessao, estado),
        AbaDashboard::Vencimentos => super::visao::proximos_vencimentos(ui, estado),
        AbaDashboard::Temporal => super::visao::analise_temporal(ui, motor, sessao, estado),
        AbaDashboard::Indicadores => super::visao::indicadores(ui, estado),
        AbaDashboard::Projecoes => projecoes(ui, estado),
    }
}

fn visao_geral(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    super::visao::topo_do_dashboard(ui, estado);
    ui.add_space(Espaco::E16);
    super::conferencia::alerta_na_visao(ui, motor, sessao, estado);
    super::regua::aviso_na_visao(ui, motor, sessao, estado);
    super::contador::aviso_na_visao(ui, motor, sessao, estado);
    super::visao::aviso_do_certificado(ui, estado);
    ui.columns(estado.resumos.len().max(1), |colunas| {
        for (ui, r) in colunas.iter_mut().zip(&estado.resumos) {
            cartao_do_periodo(ui, r);
        }
    });
    ui.add_space(Espaco::E16);
    let mut acao = None;
    ui.horizontal_wrapped(|ui| {
        if sessao.concede("financeiro.receber.criar")
            && ui.add(Botao::secundario("Nova receita")).clicked()
        {
            acao = Some(Dlg::Lancar(FormLancar::novo(true)));
        }
        if sessao.concede("financeiro.pagar.criar")
            && ui.add(Botao::secundario("Nova despesa")).clicked()
        {
            acao = Some(Dlg::Lancar(FormLancar::novo(false)));
        }
        if sessao.concede("financeiro.banco.transferir")
            && ui.add(Botao::secundario("Nova transferência")).clicked()
        {
            acao = Some(Dlg::Transferir(super::bancos::FormTransferencia {
                data: Data::hoje(Fuso::BRASILIA).to_string(),
                ..Default::default()
            }));
        }
    });
    if let Some(dlg) = acao {
        estado.dlg = dlg;
    }
}

fn cartao_do_periodo(ui: &mut egui::Ui, r: &ResumoDoPeriodo) {
    Painel::novo().plano().titulo(r.titulo).mostrar(ui, |ui| {
        ui.add(Rotulo::apoio(format!(
            "{} a {}",
            r.de.formatar_curta(),
            r.ate.formatar_curta()
        )));
        let blocos = [
            ("Previsto", r.receber.previsto, r.pagar.previsto),
            ("Realizado", r.receber.realizado, r.pagar.realizado),
            ("Pendente", r.receber.pendente, r.pagar.pendente),
        ];
        for (nome, entra, sai) in blocos {
            ui.add_space(Espaco::E8);
            ui.add(Divisor::novo());
            ui.add_space(Espaco::E4);
            ui.add(Rotulo::sobrelinha(nome));
            for (rotulo, valor) in [
                ("A receber", entra),
                ("A pagar", -sai),
                ("Saldo", entra - sai),
            ] {
                ui.horizontal(|ui| {
                    ui.add(Rotulo::campo(rotulo));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(if valor.e_zero() {
                            ValorDinheiro::novo(valor).neutro()
                        } else {
                            ValorDinheiro::novo(valor).por_sinal()
                        });
                    });
                });
            }
        }
    });
}

fn projecoes(ui: &mut egui::Ui, estado: &EstadoTelaFinanceiro) {
    let serie = super::visao::serie_atual(estado);
    let hoje = Data::hoje(Fuso::BRASILIA);
    let em = |dias: i32| {
        serie
            .iter()
            .find(|(d, _)| *d == hoje.mais_dias(dias))
            .map_or(Dinheiro::ZERO, |(_, v)| *v)
    };
    let tom = |v: Dinheiro| {
        if v.e_negativo() {
            Tom::Negativo
        } else {
            Tom::Positivo
        }
    };
    FaixaKpi::nova(vec![
        kpi("Disponível hoje", em(0), tom(em(0)), None),
        kpi("Previsto em 30 dias", em(30), tom(em(30)), None),
        kpi("Previsto em 60 dias", em(60), tom(em(60)), None),
    ])
    .mostrar(ui);
    ui.add_space(Espaco::E16);
    grafico_caixa(ui, &serie);
}

#[cfg(test)]
mod testes {
    use super::*;
    use mod_financeiro::EstadoParcela as E;

    fn d(dia: u32, mes: u32) -> Data {
        Data::de_ymd(2026, mes, dia).unwrap()
    }

    fn parcela(vence: Data, valor: i64, baixado: i64, estado: E) -> ItemTituloEmAberto {
        ItemTituloEmAberto {
            parcela: Id::novo(),
            titulo: Id::novo(),
            numero: 1,
            especie: EspecieTitulo::Pagar,
            contraparte: None,
            vencimento: vence,
            valor_original: Dinheiro::reais(valor),
            valor_baixado: Dinheiro::reais(baixado),
            estado,
            descricao: None,
            origem_modulo: "financeiro".to_owned(),
            origem_id: None,
            categoria: None,
        }
    }

    #[test]
    fn as_janelas_sao_semana_mes_e_proximo_mes() {
        let p = periodos(d(16, 12));
        assert_eq!((p[0].1, p[0].2), (d(14, 12), d(20, 12)));
        assert_eq!((p[1].1, p[1].2), (d(1, 12), d(31, 12)));
        assert_eq!(p[2].1, Data::de_ymd(2027, 1, 1).unwrap());
        assert_eq!(p[2].2, Data::de_ymd(2027, 1, 31).unwrap());
    }

    #[test]
    fn previsto_realizado_e_pendente_ignoram_cancelada_e_fora_da_janela() {
        let v = [
            parcela(d(3, 12), 100, 100, E::Quitada),
            parcela(d(10, 12), 200, 50, E::Parcial),
            parcela(d(20, 12), 300, 0, E::Aberta),
            parcela(d(20, 12), 999, 0, E::Cancelada),
            parcela(d(2, 11), 999, 0, E::Aberta),
        ];
        assert_eq!(
            lado(&v, d(1, 12), d(31, 12)),
            Lado {
                previsto: Dinheiro::reais(600),
                realizado: Dinheiro::reais(150),
                pendente: Dinheiro::reais(450),
            }
        );
    }
}
