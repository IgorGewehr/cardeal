//! A **Visão geral** — a tela de abertura do administrador: o que importa agora em poucos
//! blocos (o resultado do mês, a saúde do caixa, o gráfico simples dos últimos meses, os
//! próximos 7 dias) e o Consultor dizendo, em uma frase, o que ele faria primeiro. Referência:
//! a visão geral do financeiro do Aevo. Sem tabela, sem formulário: só leitura e atalhos para
//! quem é dono do número.

use super::*;
use cardeal_ui::organisms::pedir_consultor;
use mod_financeiro::saude::Semaforo;

/// Para onde um atalho da Visão geral leva.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destino {
    /// Contas a receber.
    Receber,
    /// Contas a pagar.
    Pagar,
    /// O Financeiro, na visão geral dele.
    Financeiro,
}

impl Destino {
    /// Deixa o Financeiro na aba certa antes de a tela abrir.
    pub fn preparar(self, estado: &mut EstadoTelaFinanceiro) {
        estado.aba = match self {
            Self::Receber => Aba::Receber,
            Self::Pagar => Aba::Pagar,
            Self::Financeiro => Aba::Visao,
        };
    }
}

/// O que o Consultor sabe para escolher a frase (tudo já calculado pelo sistema).
#[derive(Debug, Clone, Copy)]
pub(super) struct Fatos {
    pub entrou: Dinheiro,
    pub saiu: Dinheiro,
    pub receber_aberto: Dinheiro,
    pub vence_pagar: (usize, Dinheiro),
    pub vence_receber: (usize, Dinheiro),
    pub score: Option<u8>,
}

/// A frase do Consultor e, se couber, para onde levar a pessoa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Frase {
    pub texto: String,
    pub atalho: Option<(&'static str, Destino)>,
}

fn real(d: Dinheiro) -> String {
    d.formatar_com_simbolo()
}

/// Uma frase determinística — a regra mais importante que dispara. A IA, quando pedida,
/// só narra por cima dos mesmos números.
pub(super) fn frase_do_consultor(f: &Fatos) -> Frase {
    let saldo = f.entrou - f.saiu;
    if f.saiu.e_positivo() && saldo.e_negativo() {
        return Frase {
            texto: format!(
                "Neste mês saiu {} a mais do que entrou. Antes de assumir novas contas, veja o que \
                 dá para receber: há {} em aberto.",
                real(f.saiu - f.entrou),
                real(f.receber_aberto)
            ),
            atalho: Some(("Ver contas a receber", Destino::Receber)),
        };
    }
    let (np, vp) = f.vence_pagar;
    let (_, vr) = f.vence_receber;
    if np > 0 && vp > vr {
        return Frase {
            texto: format!(
                "Nos próximos 7 dias vencem {} a pagar e só {} a receber: a diferença de {} sai do \
                 caixa. Vale cobrar quem está em aberto.",
                real(vp),
                real(vr),
                real(vp - vr)
            ),
            atalho: Some(("Ver contas a pagar", Destino::Pagar)),
        };
    }
    if let Some(s) = f.score {
        if s < 50 {
            return Frase {
                texto: format!(
                    "A saúde financeira está em {s} de 100. Abra a visão do Financeiro para ver o \
                     que mais puxa o número para baixo."
                ),
                atalho: Some(("Ver a saúde financeira", Destino::Financeiro)),
            };
        }
    }
    if f.entrou.e_positivo() {
        return Frase {
            texto: format!(
                "Mês no azul: entrou {} e saiu {} — sobraram {}. Nos próximos 7 dias vencem {} a \
                 pagar.",
                real(f.entrou),
                real(f.saiu),
                real(saldo),
                real(vp)
            ),
            atalho: None,
        };
    }
    Frase {
        texto: "Ainda não há movimento neste mês. Lance suas vendas e contas, e eu leio o seu \
                negócio por aqui."
            .to_owned(),
        atalho: None,
    }
}

/// O que dá para tirar sem faltar para o que já tem dono: o saldo do caixa e dos bancos menos o
/// que vence em até 15 dias (e o que já venceu). Devolve `(compromissos, livre)`.
pub(super) fn disponivel(
    saldo: Dinheiro,
    a_pagar: &[(Data, Dinheiro)],
    hoje: Data,
) -> (Dinheiro, Dinheiro) {
    let limite = hoje.mais_dias(15);
    let compromissos = a_pagar
        .iter()
        .filter(|(v, _)| *v <= limite)
        .fold(Dinheiro::ZERO, |a, (_, x)| a + *x);
    (compromissos, saldo - compromissos)
}

/// O caixa previsto em hoje, +7, +14, +21 e +30 dias: o saldo mais o que vence a receber, menos
/// o que vence a pagar, acumulado até cada marco (o atrasado entra já no primeiro).
pub(super) fn projecao_de_30_dias(
    saldo: Dinheiro,
    receber: &[(Data, Dinheiro)],
    pagar: &[(Data, Dinheiro)],
    hoje: Data,
) -> [Dinheiro; 5] {
    let ate = |dias: i32| {
        let limite = hoje.mais_dias(dias);
        let r = receber
            .iter()
            .filter(|(v, _)| *v <= limite)
            .fold(Dinheiro::ZERO, |a, (_, x)| a + *x);
        let p = pagar
            .iter()
            .filter(|(v, _)| *v <= limite)
            .fold(Dinheiro::ZERO, |a, (_, x)| a + *x);
        saldo + r - p
    };
    [ate(0), ate(7), ate(14), ate(21), ate(30)]
}

/// Desenha a Visão geral. Devolve o atalho clicado, se algum foi.
#[allow(clippy::too_many_lines)]
pub fn mostrar_inicio(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) -> Option<Destino> {
    if !std::mem::replace(&mut estado.inicio_contas_lidas, true) {
        estado.carregar_fluxo(motor, sessao);
    }
    let mut destino = None;
    LayoutTela::nova("Visão geral").mostrar(
        ui,
        estado,
        |_, _| {},
        |ui, estado| {
            let cores = ui.cores();
            let hoje = Data::hoje(Fuso::BRASILIA);
            ui.add(Rotulo::apoio(
                "O que importa agora, sem planilha — a opinião do Consultor vem primeiro.",
            ));
            ui.add_space(Espaco::E12);

            // Os números.
            let a_receber: Vec<(Data, Dinheiro)> = estado
                .abertos_receber
                .iter()
                .map(|p| (p.vencimento, p.saldo()))
                .collect();
            let a_pagar: Vec<(Data, Dinheiro)> = estado
                .abertos_pagar
                .iter()
                .map(|p| (p.vencimento, p.saldo()))
                .collect();
            let saldo_hoje = estado
                .contas_disp
                .iter()
                .fold(Dinheiro::ZERO, |a, c| a + c.saldo);
            let (compromissos, livre) = disponivel(saldo_hoje, &a_pagar, hoje);
            let (np, vp) = estado.dash_venc_pagar;
            let (nr, vr) = estado.dash_venc_receber;
            let n = estado.serie.len();
            let atras = estado.inicio_mes_atras.min(n.saturating_sub(1));
            let mes = estado.serie.get(n.saturating_sub(1 + atras)).cloned();
            let (entrou, saiu, rotulo_mes) = mes.map_or(
                (Dinheiro::ZERO, Dinheiro::ZERO, String::new()),
                |m| (m.receita, m.custo, m.rotulo),
            );
            let saldo_mes = entrou - saiu;

            // ⓪ O Consultor, no topo: a frase do sistema e, sob demanda, a leitura da IA no próprio cartão.
            let frase = frase_do_consultor(&Fatos {
                entrou: estado.dash_recebido_mes,
                saiu: estado.dash_pago_mes,
                receber_aberto: estado.dash_receber,
                vence_pagar: (np, vp),
                vence_receber: (nr, vr),
                score: estado.saude.as_ref().map(|s| s.score),
            });
            let pode_ia = sessao.concede("financeiro.receber.ver");
            let mut ler_com_ia = false;
            Painel::novo().realce(Tom::Info).mostrar(ui, |ui| {
                ui.add(Rotulo::sobrelinha("Consultor"));
                ui.add(Rotulo::campo(frase.texto.clone()).quebravel());
                ui.add_space(Espaco::E8);
                if let Some(c) = &mut estado.leitura_ia {
                    if !c.mostrar_leitura(ui) {
                        ui.add(Rotulo::apoio(
                            "A IA está desligada nesta instalação (sem chave).",
                        ));
                    }
                    ui.add_space(Espaco::E8);
                }
                ui.horizontal(|ui| {
                    if let Some((rotulo, d)) = frase.atalho {
                        if ui.add(Botao::secundario(rotulo)).clicked() {
                            destino = Some(d);
                        }
                    }
                    if pode_ia {
                        let rotulo = if estado.leitura_ia.is_some() {
                            "Reler com IA"
                        } else {
                            "Ler o mês com IA"
                        };
                        if ui.add(Botao::primario(rotulo)).clicked() {
                            ler_com_ia = true;
                        }
                        if ui.add(Botao::fantasma("Perguntar…")).clicked() {
                            pedir_consultor(ui.ctx());
                        }
                    }
                });
            });
            if ler_com_ia {
                estado.leitura_ia = Some(crate::consultor::Consultor::abrir(
                    ui.ctx(),
                    motor,
                    sessao,
                    crate::diretorio_de_dados(),
                ));
            }
            ui.add_space(Espaco::E16);

            // ① "Você pode tirar até" e o resultado do mês.
            let hero = |ui: &mut egui::Ui| {
                Painel::novo()
                    .realce(if livre.e_negativo() {
                        Tom::Negativo
                    } else {
                        Tom::Positivo
                    })
                    .mostrar(ui, |ui| {
                        ui.add(Rotulo::sobrelinha("Você pode tirar até"));
                        ui.add(ValorDinheiro::novo(livre).por_sinal().destaque());
                        ui.add_space(Espaco::E4);
                        ui.add(Rotulo::apoio(format!(
                            "No caixa e nos bancos hoje {} · já tem dono (contas dos próximos 15 dias) {}",
                            real(saldo_hoje),
                            real(compromissos)
                        )));
                    });
            };
            let mut mudar_mes: Option<bool> = None;
            let resultado = |ui: &mut egui::Ui, mudar: &mut Option<bool>| {
                Painel::novo()
                    .realce(if saldo_mes.e_negativo() {
                        Tom::Negativo
                    } else {
                        Tom::Positivo
                    })
                    .mostrar(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(Rotulo::sobrelinha(format!("Resultado — {rotulo_mes}")));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .add(Botao::fantasma("›").pequeno().habilitado(atras > 0))
                                        .clicked()
                                    {
                                        *mudar = Some(false);
                                    }
                                    if ui
                                        .add(
                                            Botao::fantasma("‹")
                                                .pequeno()
                                                .habilitado(atras + 1 < n.min(12)),
                                        )
                                        .clicked()
                                    {
                                        *mudar = Some(true);
                                    }
                                },
                            );
                        });
                        ui.add(ValorDinheiro::novo(saldo_mes).por_sinal().destaque());
                        ui.add_space(Espaco::E4);
                        ui.add(Rotulo::apoio(format!(
                            "Entrou {} · saiu {}",
                            real(entrou),
                            real(saiu)
                        )));
                    });
            };
            if ui.available_width() >= 760.0 {
                ui.columns(2, |c| {
                    hero(&mut c[0]);
                    resultado(&mut c[1], &mut mudar_mes);
                });
            } else {
                hero(ui);
                ui.add_space(Espaco::E12);
                resultado(ui, &mut mudar_mes);
            }
            match mudar_mes {
                Some(true) => estado.inicio_mes_atras += 1,
                Some(false) => estado.inicio_mes_atras = estado.inicio_mes_atras.saturating_sub(1),
                None => {}
            }
            ui.add_space(Espaco::E16);

            // ② O caixa nos próximos 30 dias — o único gráfico grande.
            Painel::novo()
                .plano()
                .titulo("O caixa nos próximos 30 dias")
                .mostrar(ui, |ui| {
                    let pontos = projecao_de_30_dias(saldo_hoje, &a_receber, &a_pagar, hoje);
                    let eixo: Vec<String> = ["hoje", "em 7 dias", "em 14 dias", "em 21 dias", "em 30 dias"]
                        .iter()
                        .map(|t| (*t).to_owned())
                        .collect();
                    let serie = [SerieBarras {
                        rotulo: "Caixa previsto".to_owned(),
                        cor: cores.rubro,
                        valores: pontos.iter().map(|p| reais_para_grafico(*p)).collect(),
                    }];
                    GraficoBarras::novo(&eixo, &serie).altura(190.0).mostrar(ui);
                    if pontos.iter().any(|p| p.e_negativo()) {
                        ui.add(Rotulo::apoio(
                            "Barra abaixo de zero: nesse dia as contas passam do que há em caixa.",
                        ));
                    }
                });
            ui.add_space(Espaco::E16);

            // ③ Próximos 7 dias e a saúde.
            let cartao_dias = |ui: &mut egui::Ui,
                               titulo: &str,
                               n: usize,
                               v: Dinheiro,
                               ir: Destino|
             -> Option<Destino> {
                let mut d = None;
                Painel::novo().plano().compacto().mostrar(ui, |ui| {
                    ui.add(Rotulo::sobrelinha(titulo));
                    ui.add(ValorDinheiro::novo(v).destaque());
                    ui.add(Rotulo::apoio(cardeal_kernel::contagem(
                        u32::try_from(n).unwrap_or(u32::MAX),
                        "vencimento",
                        "vencimentos",
                    )));
                    ui.add_space(Espaco::E4);
                    if ui.add(Botao::fantasma("Ver").pequeno()).clicked() {
                        d = Some(ir);
                    }
                });
                d
            };
            ui.add(Rotulo::sobrelinha("Próximos 7 dias"));
            ui.add_space(Espaco::E4);
            ui.columns(3, |c| {
                destino = destino.or(cartao_dias(&mut c[0], "A pagar", np, vp, Destino::Pagar));
                destino =
                    destino.or(cartao_dias(&mut c[1], "A receber", nr, vr, Destino::Receber));
                Painel::novo().plano().compacto().mostrar(&mut c[2], |ui| {
                    ui.add(Rotulo::sobrelinha("Saúde financeira"));
                    match &estado.saude {
                        Some(s) => {
                            ui.horizontal(|ui| {
                                ui.add(Rotulo::novo(
                                    cardeal_ui::tokens::Papel::ValorDestaque,
                                    format!("{}", s.score),
                                ));
                                ui.add(Rotulo::apoio(" de 100"));
                            });
                            let (txt, tom) = match s.semaforo {
                                Semaforo::Verde => ("saudável", Tom::Positivo),
                                Semaforo::Amarelo => ("atenção", Tom::Atencao),
                                Semaforo::Vermelho => ("em risco", Tom::Negativo),
                            };
                            ui.add(Etiqueta::nova(txt, tom));
                        }
                        None => {
                            ui.add(Rotulo::apoio("Sem dados ainda."));
                        }
                    }
                });
            });
            ui.add_space(Espaco::E16);

            // ④ Entrou × saiu, seis meses (pequeno).
            Painel::novo()
                .plano()
                .titulo("Entrou × saiu — últimos 6 meses")
                .mostrar(ui, |ui| {
                    let meses = &estado.serie[n.saturating_sub(6)..];
                    if meses.iter().all(|m| m.receita.e_zero() && m.custo.e_zero()) {
                        ui.add(Rotulo::apoio(
                            "O gráfico aparece conforme você recebe e paga títulos.",
                        ));
                        return;
                    }
                    let eixo: Vec<String> = meses.iter().map(|m| m.rotulo.clone()).collect();
                    let series = [
                        SerieBarras {
                            rotulo: "Entrou".to_owned(),
                            cor: cores.positivo,
                            valores: meses.iter().map(|m| reais_para_grafico(m.receita)).collect(),
                        },
                        SerieBarras {
                            rotulo: "Saiu".to_owned(),
                            cor: cores.negativo,
                            valores: meses.iter().map(|m| reais_para_grafico(m.custo)).collect(),
                        },
                    ];
                    GraficoBarras::novo(&eixo, &series).altura(170.0).mostrar(ui);
                });
            ui.add_space(Espaco::E16);
        },
    );
    destino
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn disponivel_desconta_o_que_vence_em_15_dias_e_o_atrasado() {
        let hoje = Data::hoje(Fuso::BRASILIA);
        let pagar = [
            (hoje.mais_dias(-3), Dinheiro::centavos(10_000)), // atrasado
            (hoje.mais_dias(15), Dinheiro::centavos(20_000)), // no limite
            (hoje.mais_dias(16), Dinheiro::centavos(50_000)), // fora
        ];
        let (dono, livre) = disponivel(Dinheiro::centavos(100_000), &pagar, hoje);
        assert_eq!(dono, Dinheiro::centavos(30_000));
        assert_eq!(livre, Dinheiro::centavos(70_000));
    }

    #[test]
    fn projecao_acumula_por_marco_e_pode_ficar_negativa() {
        let hoje = Data::hoje(Fuso::BRASILIA);
        let receber = [(hoje.mais_dias(10), Dinheiro::centavos(5_000))];
        let pagar = [
            (hoje.mais_dias(5), Dinheiro::centavos(30_000)),
            (hoje.mais_dias(25), Dinheiro::centavos(1_000)),
        ];
        let p = projecao_de_30_dias(Dinheiro::centavos(20_000), &receber, &pagar, hoje);
        assert_eq!(p[0], Dinheiro::centavos(20_000));
        assert_eq!(p[1], Dinheiro::centavos(-10_000)); // pagou no dia 5
        assert_eq!(p[2], Dinheiro::centavos(-5_000)); // recebeu no 10
        assert_eq!(p[4], Dinheiro::centavos(-6_000)); // e o do dia 25
    }

    fn reais(v: i64) -> Dinheiro {
        Dinheiro::centavos(v * 100)
    }

    fn base() -> Fatos {
        Fatos {
            entrou: reais(1000),
            saiu: reais(400),
            receber_aberto: reais(300),
            vence_pagar: (0, Dinheiro::ZERO),
            vence_receber: (0, Dinheiro::ZERO),
            score: Some(80),
        }
    }

    #[test]
    fn mes_no_vermelho_manda_cobrar() {
        let f = frase_do_consultor(&Fatos {
            entrou: reais(100),
            saiu: reais(400),
            ..base()
        });
        assert_eq!(f.atalho.map(|a| a.1), Some(Destino::Receber));
        assert!(f.texto.contains("a mais do que entrou"), "{}", f.texto);
    }

    #[test]
    fn semana_com_mais_a_pagar_que_a_receber_avisa_do_caixa() {
        let f = frase_do_consultor(&Fatos {
            vence_pagar: (3, reais(900)),
            vence_receber: (1, reais(200)),
            ..base()
        });
        assert_eq!(f.atalho.map(|a| a.1), Some(Destino::Pagar));
    }

    #[test]
    fn saude_fraca_e_mes_no_azul_e_mes_vazio() {
        let fraca = frase_do_consultor(&Fatos {
            score: Some(30),
            ..base()
        });
        assert_eq!(fraca.atalho.map(|a| a.1), Some(Destino::Financeiro));
        let azul = frase_do_consultor(&base());
        assert!(azul.texto.starts_with("Mês no azul"), "{}", azul.texto);
        let vazio = frase_do_consultor(&Fatos {
            entrou: Dinheiro::ZERO,
            saiu: Dinheiro::ZERO,
            ..base()
        });
        assert!(vazio.texto.contains("Ainda não há movimento"));
    }
}
