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

/// Desenha a Visão geral. Devolve o atalho clicado, se algum foi.
pub fn mostrar_inicio(
    ui: &mut egui::Ui,
    _motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) -> Option<Destino> {
    let mut destino = None;
    LayoutTela::nova("Visão geral").mostrar(
        ui,
        estado,
        |_, _| {},
        |ui, estado| {
            let cores = ui.cores();
            ui.add(Rotulo::apoio(
                "O que importa agora, sem planilha — com a opinião do Consultor no fim.",
            ));
            ui.add_space(Espaco::E12);

            let entrou = estado.dash_recebido_mes;
            let saiu = estado.dash_pago_mes;
            let saldo = entrou - saiu;
            let lado_a_lado = ui.available_width() >= 760.0;
            let resultado = |ui: &mut egui::Ui| {
                Painel::novo()
                    .realce(if saldo.e_negativo() {
                        Tom::Negativo
                    } else {
                        Tom::Positivo
                    })
                    .mostrar(ui, |ui| {
                        ui.add(Rotulo::sobrelinha("Resultado do mês"));
                        ui.add(ValorDinheiro::novo(saldo).por_sinal().destaque());
                        ui.add_space(Espaco::E4);
                        ui.add(Rotulo::apoio(format!(
                            "Entrou {} · saiu {}",
                            real(entrou),
                            real(saiu)
                        )));
                    });
            };
            let saude = |ui: &mut egui::Ui| {
                Painel::novo().mostrar(ui, |ui| {
                    ui.add(Rotulo::sobrelinha("Saúde financeira"));
                    match &estado.saude {
                        Some(s) => {
                            ui.horizontal(|ui| {
                                ui.add(Rotulo::novo(
                                    cardeal_ui::tokens::Papel::ValorDestaque,
                                    format!("{}", s.score),
                                ));
                                ui.add(Rotulo::apoio(" de 100"));
                                ui.add_space(Espaco::E8);
                                let (txt, tom) = match s.semaforo {
                                    Semaforo::Verde => ("saudável", Tom::Positivo),
                                    Semaforo::Amarelo => ("atenção", Tom::Atencao),
                                    Semaforo::Vermelho => ("em risco", Tom::Negativo),
                                };
                                ui.add(Etiqueta::nova(txt, tom));
                            });
                            if let Some(p) = s.puxando_para_baixo().first() {
                                ui.add(Rotulo::apoio(format!("Puxa para baixo: {}", p.nome)));
                            }
                        }
                        None => {
                            ui.add(Rotulo::apoio("Sem dados ainda."));
                        }
                    }
                });
            };
            if lado_a_lado {
                ui.columns(2, |c| {
                    resultado(&mut c[0]);
                    saude(&mut c[1]);
                });
            } else {
                resultado(ui);
                ui.add_space(Espaco::E12);
                saude(ui);
            }
            ui.add_space(Espaco::E16);

            // O único gráfico: entrou × saiu, seis meses.
            Painel::novo()
                .plano()
                .titulo("Entrou × saiu — últimos 6 meses")
                .mostrar(ui, |ui| {
                    let n = estado.serie.len();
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
                            valores: meses
                                .iter()
                                .map(|m| reais_para_grafico(m.receita))
                                .collect(),
                        },
                        SerieBarras {
                            rotulo: "Saiu".to_owned(),
                            cor: cores.negativo,
                            valores: meses.iter().map(|m| reais_para_grafico(m.custo)).collect(),
                        },
                    ];
                    GraficoBarras::novo(&eixo, &series)
                        .altura(210.0)
                        .mostrar(ui);
                });
            ui.add_space(Espaco::E16);

            // Próximos 7 dias.
            let (np, vp) = estado.dash_venc_pagar;
            let (nr, vr) = estado.dash_venc_receber;
            let cartao_dias = |ui: &mut egui::Ui,
                               titulo: &str,
                               n: usize,
                               v: Dinheiro,
                               tom: Tom,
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
                    let _ = tom;
                });
                d
            };
            ui.add(Rotulo::sobrelinha("Próximos 7 dias"));
            ui.add_space(Espaco::E4);
            ui.columns(2, |c| {
                destino = destino.or(cartao_dias(
                    &mut c[0],
                    "A pagar",
                    np,
                    vp,
                    Tom::Negativo,
                    Destino::Pagar,
                ));
                destino = destino.or(cartao_dias(
                    &mut c[1],
                    "A receber",
                    nr,
                    vr,
                    Tom::Positivo,
                    Destino::Receber,
                ));
            });
            ui.add_space(Espaco::E16);

            // O Consultor.
            let frase = frase_do_consultor(&Fatos {
                entrou,
                saiu,
                receber_aberto: estado.dash_receber,
                vence_pagar: (np, vp),
                vence_receber: (nr, vr),
                score: estado.saude.as_ref().map(|s| s.score),
            });
            Painel::novo().realce(Tom::Info).mostrar(ui, |ui| {
                ui.add(Rotulo::sobrelinha("Consultor"));
                ui.add(Rotulo::campo(frase.texto.clone()).quebravel());
                ui.add_space(Espaco::E8);
                ui.horizontal(|ui| {
                    if let Some((rotulo, d)) = frase.atalho {
                        if ui.add(Botao::secundario(rotulo)).clicked() {
                            destino = Some(d);
                        }
                    }
                    if sessao.concede("financeiro.receber.ver")
                        && ui
                            .add(Botao::primario("Pedir uma leitura completa"))
                            .clicked()
                    {
                        pedir_consultor(ui.ctx());
                    }
                });
            });
        },
    );
    destino
}

#[cfg(test)]
mod testes {
    use super::*;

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
