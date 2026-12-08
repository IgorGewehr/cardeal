//! A aba "Visão geral": indicadores, gráfico recebido × pago e o recorte por categoria.

use super::*;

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

pub(super) fn painel_visao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let cores = ui.cores();
    if let Some(saude) = estado.saude.clone() {
        cartao_saude(ui, &saude);
    }
    super::conferencia::alerta_na_visao(ui, motor, sessao, estado);
    super::regua::aviso_na_visao(ui, motor, sessao, estado);
    super::contador::aviso_na_visao(ui, motor, sessao, estado);
    aviso_do_certificado(ui, estado);

    // Faixa de KPIs — três cartões esticados pra ocupar a largura toda, em vez de flutuar
    // colados à esquerda com um vão morto do lado (pedido explícito do usuário: a Visão
    // Geral estava "horrível", essa era a maior causa numa janela larga).
    // O saldo do mês fica no "Mês a mês", ao lado do mês anterior e da média.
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
    ui.add_space(Espaco::E12);

    // Faixa "vence em 7 dias".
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
    ui.add_space(Espaco::E24);
    super::vencimentos::painel(ui, estado);
    ui.add_space(Espaco::E24);
    mes_a_mes(ui, estado);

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

    let largura = ui.available_width();
    let lado_a_lado = largura >= LIMIAR_COLUNAS_VISAO && tem_dados && tem_categorias;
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
fn aviso_do_certificado(ui: &mut egui::Ui, estado: &mut EstadoTelaFinanceiro) {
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
