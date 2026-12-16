//! A aba "Visão geral": indicadores, gráfico recebido × pago e o recorte por categoria.

use super::*;
use cardeal_ui::organisms::GraficoLinha;

pub(super) fn dialogo_analise(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    // Agrega o que veio (categoria × mês) em uma linha por categoria: receita, custo, saldo.
    let mut por_cat: std::collections::BTreeMap<String, (Dinheiro, Dinheiro)> =
        std::collections::BTreeMap::new();
    for it in &estado.analise {
        let nome = estado.nome_categoria(it.categoria);
        let e = por_cat
            .entry(nome)
            .or_insert((Dinheiro::ZERO, Dinheiro::ZERO));
        match it.especie {
            EspecieTitulo::Receber => e.0 += it.total_baixado,
            EspecieTitulo::Pagar => e.1 += it.total_baixado,
        }
    }
    let linhas: Vec<(String, Dinheiro, Dinheiro)> =
        por_cat.into_iter().map(|(k, (r, c))| (k, r, c)).collect();
    let meses = estado.analise_meses;

    let fechar = Dialogo::nova("Onde o dinheiro entrou e saiu")
        .largura(720.0)
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                if let Some(m) = Abas::nova(&[(3_u8, "3 meses"), (6, "6 meses"), (12, "12 meses")])
                    .selecionada(meses)
                    .id_salt("analise-meses")
                    .mostrar(ui)
                {
                    estado.analise_meses = m;
                    estado.carregar_analise(motor, sessao);
                }
                ui.add_space(Espaco::E12);

                if linhas.is_empty() {
                    ui.add(Rotulo::apoio(
                        "Nada baixado com categoria no período — categorize os títulos ao lançar.",
                    ));
                    return;
                }

                let colunas = vec![
                    ColunaGrade::nova("Categoria"),
                    ColunaGrade::nova("Recebido").largura(140.0).numero(),
                    ColunaGrade::nova("Pago").largura(140.0).numero(),
                    ColunaGrade::nova("Saldo").largura(140.0).numero(),
                ];
                Grade::nova(colunas).mostrar(ui, linhas.len(), |i, row| {
                    let (nome, rec, pago) = &linhas[i];
                    row.col(|ui| {
                        ui.add(Rotulo::interface(nome.clone()));
                    });
                    row.col(|ui| {
                        ui.add(ValorDinheiro::novo(*rec));
                    });
                    row.col(|ui| {
                        ui.add(ValorDinheiro::novo(*pago));
                    });
                    row.col(|ui| {
                        ui.add(ValorDinheiro::novo(*rec - *pago).com_sinal());
                    });
                });
            },
            |ui, estado| {
                if ui.add(Botao::secundario("Fechar")).clicked() {
                    estado.dlg = Dlg::Fechado;
                }
            },
        );
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

/// Um cartão de indicador da Visão Geral: o `CartaoKpi` do design system no tamanho compacto
/// (a contagem do valor e o acento vêm dele). Vai numa `FaixaKpi`, que iguala as alturas.
pub(super) fn kpi(rotulo: &str, valor: Dinheiro, tom: Tom, apoio: Option<&str>) -> CartaoKpi {
    let cartao = CartaoKpi::novo(rotulo, valor).compacto().tom(tom);
    match apoio {
        Some(a) => cartao.variacao(a),
        None => cartao,
    }
}

/// Largura abaixo da qual o gráfico principal e o recorte "por categoria" empilham em vez
/// de ficar lado a lado — mesma ideia de `LayoutTela::mostrar_com_detalhe`, só que local a
/// este painel (não é uma tela mestre-detalhe).
pub(super) const LIMIAR_COLUNAS_VISAO: f32 = 760.0;

/// A aba "Indicadores": a saúde do negócio e o que está em aberto.
pub(super) fn indicadores(ui: &mut egui::Ui, estado: &EstadoTelaFinanceiro) {
    if let Some(saude) = estado.saude.clone() {
        cartao_saude(ui, &saude);
    }
    let mut cartoes = vec![
        kpi(
            "A receber em aberto",
            estado.dash_receber,
            Tom::Positivo,
            None,
        ),
        kpi("A pagar em aberto", estado.dash_pagar, Tom::Negativo, None),
    ];
    if let Some(m) = estado.dash_margem_os {
        let margem = m.margem();
        cartoes.push(kpi(
            "Margem das OS no mês",
            margem,
            if margem.e_negativo() {
                Tom::Negativo
            } else {
                Tom::Positivo
            },
            Some(&format!(
                "{} OS · receita {} · peças {} · mão de obra {}{}",
                m.ordens,
                m.receita.formatar_com_simbolo(),
                m.custo_pecas.formatar_com_simbolo(),
                m.custo_mao_de_obra.formatar_com_simbolo(),
                if m.mao_de_obra_sem_custo {
                    " (há horas sem custo-hora)"
                } else {
                    ""
                }
            )),
        ));
    }
    FaixaKpi::nova(cartoes).mostrar(ui);
}

/// A aba "Próximos vencimentos".
pub(super) fn proximos_vencimentos(ui: &mut egui::Ui, estado: &mut EstadoTelaFinanceiro) {
    let cores = ui.cores();
    let (nr, vr) = estado.dash_venc_receber;
    let (np, vp) = estado.dash_venc_pagar;
    // Só chama atenção quando há o que pagar na semana; senão é um cartão comum.
    let faixa = if np > 0 {
        Painel::novo().realce(Tom::Atencao)
    } else {
        Painel::novo()
    };
    faixa.compacto().mostrar(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.add(Rotulo::sobrelinha("Próximos 7 dias"));
            ui.add_space(Espaco::E16);
            ui.add(
                Rotulo::interface(format!("{np} a pagar · {}", vp.formatar_com_simbolo()))
                    .cor(cores.negativo),
            );
            ui.add_space(Espaco::E16);
            ui.add(
                Rotulo::interface(format!("{nr} a receber · {}", vr.formatar_com_simbolo()))
                    .cor(cores.positivo),
            );
        });
    });
    ui.add_space(Espaco::E16);
    super::vencimentos::painel(ui, estado);
}

/// A aba "Análise temporal": mês a mês, recebido × pago e o recorte por categoria.
pub(super) fn analise_temporal(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let cores = ui.cores();
    mes_a_mes(ui, estado);
    ui.add_space(Espaco::E16);

    let tem_dados = estado
        .serie
        .iter()
        .any(|m| m.receita.e_positivo() || m.custo.e_positivo());
    let tem_categorias = !estado.analise.is_empty();

    let cartao_grafico = |ui: &mut egui::Ui, titulo: &str, corpo: &dyn Fn(&mut egui::Ui)| {
        Painel::novo().plano().titulo(titulo).mostrar(ui, corpo);
    };
    // O recorte por categoria leva o atalho para a tabela completa no próprio cabeçalho.
    let mut ver_categorias = false;
    let mut cartao_categorias = |ui: &mut egui::Ui| {
        Painel::novo()
            .plano()
            .titulo("Por categoria — últimos 6 meses")
            .mostrar_com_acoes(
                ui,
                |ui| {
                    ver_categorias = ui.add(Botao::fantasma("Ver tabela").pequeno()).clicked();
                },
                |ui| GraficoBarrasHorizontais::novo(&estado.top_categorias()).mostrar(ui),
            );
    };

    let lado_a_lado = ui.available_width() >= LIMIAR_COLUNAS_VISAO && tem_dados && tem_categorias;
    if lado_a_lado {
        ui.columns(2, |col| {
            cartao_grafico(
                &mut col[0],
                "Recebido × pago — últimos 12 meses",
                &|ui| grafico_fluxo(ui, estado, &cores),
            );
            cartao_categorias(&mut col[1]);
        });
    } else {
        cartao_grafico(ui, "Recebido × pago — últimos 12 meses", &|ui| {
            grafico_fluxo(ui, estado, &cores)
        });
        if tem_categorias {
            ui.add_space(Espaco::E16);
            cartao_categorias(ui);
        }
    }
    if ver_categorias {
        estado.carregar_analise(motor, sessao);
        estado.dlg = Dlg::Analise;
    }
}

/// O corpo do cartão "Recebido × pago" — extraído de [`painel_visao`] porque aparece tanto
/// no layout lado a lado quanto no empilhado.
pub(super) fn grafico_fluxo(
    ui: &mut egui::Ui,
    estado: &EstadoTelaFinanceiro,
    cores: &cardeal_ui::tokens::Cores,
) {
    let tem_dados = estado
        .serie
        .iter()
        .any(|m| m.receita.e_positivo() || m.custo.e_positivo());
    if !tem_dados {
        ui.add(Rotulo::apoio(
            "Sem baixas nos últimos 12 meses — o gráfico aparece conforme você recebe e paga títulos.",
        ));
        return;
    }
    let eixo: Vec<String> = estado.serie.iter().map(|m| m.rotulo.clone()).collect();
    let series = [
        SerieBarras {
            rotulo: "Recebido".to_owned(),
            cor: cores.positivo,
            valores: estado
                .serie
                .iter()
                .map(|m| reais_para_grafico(m.receita))
                .collect(),
        },
        SerieBarras {
            rotulo: "Pago".to_owned(),
            cor: cores.negativo,
            valores: estado
                .serie
                .iter()
                .map(|m| reais_para_grafico(m.custo))
                .collect(),
        },
    ];
    let saldo = SerieBarras {
        rotulo: "Saldo".to_owned(),
        cor: cores.rubro,
        valores: estado
            .serie
            .iter()
            .map(|m| reais_para_grafico(m.receita - m.custo))
            .collect(),
    };
    GraficoBarras::novo(&eixo, &series)
        .linha(&saldo)
        .altura(260.0)
        .mostrar(ui);
}

/// Quantos meses fechados entram na média móvel do "Mês a mês".
const MESES_DA_MEDIA: usize = 3;

/// O mês corrente até hoje ao lado do mês anterior inteiro e da média dos últimos meses
/// fechados. Não há percentual de variação: um mês pela metade contra um mês inteiro daria
/// sempre "queda" no começo do mês — mostra-se o valor de cada um, lado a lado.
fn mes_a_mes(ui: &mut egui::Ui, estado: &EstadoTelaFinanceiro) {
    let n = estado.serie.len();
    if n < 2 {
        return;
    }
    let atual = &estado.serie[n - 1];
    let anterior = &estado.serie[n - 2];
    let fechados = &estado.serie[n.saturating_sub(1 + MESES_DA_MEDIA)..n - 1];
    if atual.receita.e_zero()
        && atual.custo.e_zero()
        && fechados
            .iter()
            .all(|m| m.receita.e_zero() && m.custo.e_zero())
    {
        return;
    }
    let qtd = i64::try_from(fechados.len().max(1)).unwrap_or(1);
    let soma =
        |f: fn(&MesFluxo) -> Dinheiro| fechados.iter().fold(Dinheiro::ZERO, |acc, m| acc + f(m));
    let media_receita = soma(|m| m.receita).ratear(usize::try_from(qtd).unwrap_or(1))[0];
    let media_custo = soma(|m| m.custo).ratear(usize::try_from(qtd).unwrap_or(1))[0];
    let saldo = |m: &MesFluxo| m.receita - m.custo;

    ui.add(Rotulo::titulo_secao("Mês a mês"));
    ui.add_space(Espaco::E8);
    FaixaKpi::nova(vec![
        CartaoKpi::novo(
            format!("Recebido em {} (até hoje)", atual.rotulo),
            atual.receita,
        )
        .compacto()
        .variacao(format!(
            "{}: {}",
            anterior.rotulo,
            anterior.receita.formatar_com_simbolo()
        )),
        CartaoKpi::novo(format!("Pago em {} (até hoje)", atual.rotulo), atual.custo)
            .compacto()
            .variacao(format!(
                "{}: {}",
                anterior.rotulo,
                anterior.custo.formatar_com_simbolo()
            )),
        CartaoKpi::novo(
            format!("Saldo de {} (até hoje)", atual.rotulo),
            saldo(atual),
        )
        .compacto()
        .tom(if saldo(atual).e_negativo() {
            Tom::Negativo
        } else {
            Tom::Positivo
        })
        .variacao(format!(
            "{}: {}",
            anterior.rotulo,
            saldo(anterior).formatar_com_simbolo()
        )),
        CartaoKpi::novo(
            format!("Média dos últimos {} meses", fechados.len()),
            media_receita - media_custo,
        )
        .compacto()
        .variacao(format!(
            "recebe {} · paga {} por mês",
            media_receita.formatar_com_simbolo(),
            media_custo.formatar_com_simbolo()
        )),
    ])
    .mostrar(ui);
}

/// O certificado digital vencido ou perto de vencer (até 30 dias) — sem ele nenhuma nota sai.
/// Empresa sem certificado não vê aviso aqui: nem toda empresa emite.
pub(super) fn aviso_do_certificado(ui: &mut egui::Ui, estado: &mut EstadoTelaFinanceiro) {
    let Some(p) = estado.situacao_fiscal.as_ref().and_then(|s| {
        s.pendencias.iter().find(|p| {
            matches!(
                p,
                mod_fiscal::PendenciaFiscal::CertificadoVencido { .. }
                    | mod_fiscal::PendenciaFiscal::CertificadoVencendo { .. }
            )
        })
    }) else {
        return;
    };
    let tom = if p.impede_emissao() {
        Tom::Negativo
    } else {
        Tom::Atencao
    };
    let mensagem = p.mensagem();
    let mut abrir = false;
    Painel::novo().realce(tom).mostrar(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(Rotulo::interface(mensagem));
            ui.add_space(Espaco::E12);
            abrir = ui
                .add(Botao::secundario("Abrir a configuração fiscal").pequeno())
                .clicked();
        });
    });
    ui.add_space(Espaco::E12);
    if abrir {
        estado.pedido_config_fiscal = true;
    }
}

/// Dias que o gráfico do caixa mostra antes de hoje e depois dele.
const DIAS_ATRAS: i32 = 30;
const DIAS_A_FRENTE: i32 = 60;

/// O saldo do disponível ao fim de cada dia, de `hoje - DIAS_ATRAS` a `hoje + DIAS_A_FRENTE`.
///
/// Até hoje, volta no tempo desfazendo o que entrou e saiu depois de cada dia (o extrato). Dali
/// em diante, projeta: o saldo de hoje mais o que vence a receber, menos o que vence a pagar,
/// acumulado dia a dia. O vencido e ainda em aberto fica de fora (está no quadro "Em atraso"):
/// não se sabe em que dia vai entrar ou sair.
pub(super) fn serie_do_caixa(
    saldo_hoje: Dinheiro,
    movimentos: &[(Data, Dinheiro)],
    receber: &[(Data, Dinheiro)],
    pagar: &[(Data, Dinheiro)],
    hoje: Data,
) -> Vec<(Data, Dinheiro)> {
    (-DIAS_ATRAS..=DIAS_A_FRENTE)
        .map(|k| {
            let dia = hoje.mais_dias(k);
            let valor = if k <= 0 {
                let depois = movimentos
                    .iter()
                    .filter(|(d, _)| *d > dia)
                    .fold(Dinheiro::ZERO, |a, (_, v)| a + *v);
                saldo_hoje - depois
            } else {
                let ate = |v: &[(Data, Dinheiro)]| {
                    v.iter()
                        .filter(|(d, _)| *d > hoje && *d <= dia)
                        .fold(Dinheiro::ZERO, |a, (_, x)| a + *x)
                };
                saldo_hoje + ate(receber) - ate(pagar)
            };
            (dia, valor)
        })
        .collect()
}

/// A série do caixa com o que está carregado na tela.
pub(super) fn serie_atual(estado: &EstadoTelaFinanceiro) -> Vec<(Data, Dinheiro)> {
    let hoje = Data::hoje(Fuso::BRASILIA);
    let movimentos: Vec<(Data, Dinheiro)> =
        estado.extrato.iter().map(|m| (m.data, m.valor)).collect();
    let pares = |v: &[ItemTituloEmAberto]| -> Vec<(Data, Dinheiro)> {
        v.iter().map(|p| (p.vencimento, p.saldo())).collect()
    };
    serie_do_caixa(
        saldo_do_disponivel(estado),
        &movimentos,
        &pares(&estado.abertos_receber),
        &pares(&estado.abertos_pagar),
        hoje,
    )
}

fn saldo_do_disponivel(estado: &EstadoTelaFinanceiro) -> Dinheiro {
    estado
        .contas_disp
        .iter()
        .fold(Dinheiro::ZERO, |a, c| a + c.saldo)
}

/// O painel com o gráfico do caixa (30 dias atrás e 60 à frente).
pub(super) fn grafico_caixa(ui: &mut egui::Ui, serie: &[(Data, Dinheiro)]) {
    let rotulos: Vec<String> = serie
        .iter()
        .map(|(d, _)| format!("{:02}/{:02}", d.dia(), d.mes()))
        .collect();
    let valores: Vec<f64> = serie.iter().map(|(_, v)| reais_para_grafico(*v)).collect();
    let corte = usize::try_from(DIAS_ATRAS).unwrap_or(30) + 1;
    let cor = ui.cores().rubro;
    Painel::novo()
        .plano()
        .titulo("Fluxo de caixa · 30 dias atrás e 60 à frente")
        .mostrar(ui, |ui| {
            GraficoLinha::novo(&rotulos, &valores, corte, cor)
                .altura(210.0)
                .mostrar(ui);
            ui.add(
                Rotulo::apoio(
                    "Tracejado: previsão pelo que vence a receber e a pagar a partir de amanhã. \
                     O que já venceu está em Próximos vencimentos.",
                )
                .quebravel(),
            );
        });
}

/// O topo do Dashboard: as contas e caixas com o saldo (cada uma abre o extrato) e, ao lado, o
/// fluxo de caixa dos últimos 30 dias e a projeção dos próximos 60.
pub(super) fn topo_do_dashboard(ui: &mut egui::Ui, estado: &mut EstadoTelaFinanceiro) {
    let serie = serie_atual(estado);
    let saldo_hoje = saldo_do_disponivel(estado);
    let mut extrato: Option<String> = None;
    let mut gerenciar = false;
    let tem_contas = !estado.contas_disp.is_empty();
    let mut contas = |ui: &mut egui::Ui| {
        Painel::novo()
            .plano()
            .titulo("Saldo das contas")
            .mostrar_com_acoes(
                ui,
                |ui| {
                    gerenciar = ui.add(Botao::fantasma("Gerenciar contas").pequeno()).clicked();
                },
                |ui| {
                    if !tem_contas {
                        ui.add(Rotulo::apoio(
                            "Nenhuma conta ou caixa cadastrado. Cadastre em Cadastros › Contas bancárias.",
                        ));
                        return;
                    }
                    ui.add(
                        Rotulo::apoio("Clique numa conta para abrir o extrato.").quebravel(),
                    );
                    ui.add_space(Espaco::E4);
                    egui::ScrollArea::vertical()
                        .max_height(190.0)
                        .id_salt("dashboard-contas")
                        .show(ui, |ui| {
                            for c in &estado.contas_disp {
                                ui.horizontal(|ui| {
                                    if ui.add(Botao::fantasma(c.nome.clone()).pequeno()).clicked() {
                                        extrato = Some(c.nome.clone());
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.add(ValorDinheiro::novo(c.saldo).por_sinal());
                                        },
                                    );
                                });
                            }
                        });
                    ui.add_space(Espaco::E4);
                    ui.add(Divisor::novo());
                    ui.horizontal(|ui| {
                        ui.add(Rotulo::campo("Total disponível"));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(ValorDinheiro::novo(saldo_hoje).por_sinal().destaque());
                        });
                    });
                },
            );
    };
    let fluxo = |ui: &mut egui::Ui| grafico_caixa(ui, &serie);
    if ui.available_width() >= LIMIAR_COLUNAS_VISAO + 120.0 {
        ui.columns(2, |c| {
            contas(&mut c[0]);
            fluxo(&mut c[1]);
        });
    } else {
        contas(ui);
        ui.add_space(Espaco::E12);
        fluxo(ui);
    }
    if gerenciar {
        estado.aba = Aba::Bancos;
    }
    if let Some(nome) = extrato {
        estado.fluxo_conta = Some(nome);
        estado.fluxo_recorte = 0;
        estado.aba = Aba::Fluxo;
    }
}

#[cfg(test)]
mod testes_do_caixa {
    use super::*;

    fn d(dia: u32, mes: u32) -> Data {
        Data::de_ymd(2026, mes, dia).expect("data")
    }

    #[test]
    fn o_passado_desfaz_o_extrato_e_o_futuro_soma_o_que_vence() {
        let hoje = d(15, 12);
        let reais = Dinheiro::reais;
        // Hoje há R$ 1.000. Ontem entraram 200 e anteontem saíram 50.
        let movimentos = [(d(14, 12), reais(200)), (d(13, 12), -reais(50))];
        let receber = [(d(20, 12), reais(300)), (d(1, 12), reais(999))];
        let pagar = [(d(18, 12), reais(100))];
        let s = serie_do_caixa(reais(1000), &movimentos, &receber, &pagar, hoje);
        assert_eq!(s.len(), 91, "30 atrás + hoje + 60 à frente");
        let em = |data: Data| s.iter().find(|(x, _)| *x == data).map(|(_, v)| *v).unwrap();
        assert_eq!(em(d(15, 12)), reais(1000), "hoje é o saldo");
        assert_eq!(
            em(d(14, 12)),
            reais(1000),
            "fim de ontem: ainda inclui os 200 de ontem"
        );
        assert_eq!(em(d(13, 12)), reais(800), "fim de anteontem: sem os 200");
        assert_eq!(em(d(12, 12)), reais(850), "antes: sem a saída de 50 também");
        assert_eq!(em(d(17, 12)), reais(1000));
        assert_eq!(em(d(18, 12)), reais(900), "vence a pagar de 100");
        assert_eq!(em(d(20, 12)), reais(1200), "vence a receber de 300");
        // O vencido (1/12) não entra na projeção.
        assert_eq!(em(hoje.mais_dias(60)), reais(1200));
    }
}
