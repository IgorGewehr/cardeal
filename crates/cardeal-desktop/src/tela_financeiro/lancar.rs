//! Lançar um título a receber/pagar e cadastrar categoria.

use super::*;

pub(super) fn dialogo_categoria(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let fechar = Dialogo::nova("Nova categoria").largura(460.0).mostrar(
        ctx,
        estado,
        |ui, estado| {
            let Dlg::NovaCategoria { nome, especie } = &mut estado.dlg else {
                return;
            };
            ui.add(Rotulo::apoio(
                "Rótulo livre para relatório — \"Aluguel\", \"Peças\", \"Assinatura SaaS\". \
                 Não afeta a contabilização, só agrupa os gráficos de \"Por categoria\".",
            ));
            ui.add_space(Espaco::E8);
            ui.add(Campo::novo("Nome", nome).marcador("Aluguel"));
            ui.add_space(Espaco::E12);
            ui.horizontal(|ui| {
                ui.add(Rotulo::campo("Serve para"));
                ui.add_space(Espaco::E8);
                if let Some(e) = Abas::nova(&[
                    (None, "Ambas"),
                    (Some(EspecieTitulo::Receber), "Só a receber"),
                    (Some(EspecieTitulo::Pagar), "Só a pagar"),
                ])
                .selecionada(*especie)
                .id_salt("categoria-especie")
                .mostrar(ui)
                {
                    *especie = e;
                }
            });
        },
        |ui, estado| {
            if ui.add(Botao::primario("Criar")).clicked() {
                if let Dlg::NovaCategoria { nome, especie } = &estado.dlg {
                    let nome = nome.trim().to_owned();
                    if nome.is_empty() {
                        notificar(ui.ctx(), Notificacao::aviso("Informe o nome da categoria."));
                        return;
                    }
                    let especie = *especie;
                    match motor
                        .executar(
                            sessao,
                            "financeiro.criar_categoria.v1",
                            &CriarCategoria { nome, especie },
                        )
                        .map(|_: mod_financeiro::CategoriaCriada| ())
                    {
                        Ok(()) => {
                            estado.dlg = Dlg::Fechado;
                            estado.carregar_categorias(motor, sessao);
                            notificar(ui.ctx(), Notificacao::sucesso("Categoria criada"));
                        }
                        Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
                    }
                }
            }
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                estado.dlg = Dlg::Fechado;
            }
        },
    );
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

pub(super) fn dialogo_lancar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let a_receber = matches!(&estado.dlg, Dlg::Lancar(f) if f.a_receber);
    if estado.contas_receber != a_receber || estado.contas.is_empty() {
        estado.carregar_contas(motor, sessao, a_receber);
    }
    let titulo = if a_receber {
        "Lançar a receber"
    } else {
        "Lançar a pagar"
    };
    let cats: Vec<(Id, String)> = estado
        .categorias
        .iter()
        .filter(|c| {
            c.especie
                .is_none_or(|e| (e == EspecieTitulo::Receber) == a_receber)
        })
        .map(|c| (c.id, estado.plano.rotulo_da_categoria(c.id, &c.nome)))
        .collect();
    // A conta contábil da categoria: a recorrência lança nela, sem perguntar.
    let contas_das_categorias = estado.plano.vinculos.clone();
    let centros: Vec<(Id, String)> = estado
        .centros
        .iter()
        .map(|c| (c.id, c.nome.clone()))
        .collect();
    let contas_plano: Vec<(Id, String)> = estado
        .contas
        .iter()
        .map(|c| (c.conta, format!("{} · {}", c.codigo, c.nome)))
        .collect();
    let conta_padrao = estado
        .contas
        .iter()
        .find(|c| c.codigo == if a_receber { "4.7" } else { "5.4" })
        .or_else(|| estado.contas.first())
        .map(|c| c.conta);
    let dica = "Os campos com * são obrigatórios. Data da operação é a competência; o vencimento \
                é quando o dinheiro entra ou sai.";
    let fechar = Dialogo::nova(titulo)
        .descricao(dica)
        .largura(780.0)
        .alto()
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                let Dlg::Lancar(f) = &mut estado.dlg else {
                    return;
                };
                if f.rec_conta.is_none() {
                    f.rec_conta = conta_padrao;
                }
                ui.columns(2, |c| {
                    c[0].add(
                        Campo::novo("Data da operação", &mut f.data)
                            .obrigatorio()
                            .mascara(Mascara::Data),
                    );
                    c[1].add(
                        Campo::novo("Data de vencimento", &mut f.vencimento)
                            .obrigatorio()
                            .mascara(Mascara::Data),
                    );
                });
                ui.add_space(Espaco::E16);
                let papel = if a_receber {
                    Papel::Cliente
                } else {
                    Papel::Fornecedor
                };
                f.pessoa.mostrar(ui, &estado.pessoas, papel, true, false);
                // Escolheu a pessoa: o que estiver em branco vem do último lançamento dela.
                let escolhida = f.pessoa.escolhida();
                if escolhida != f.preenchido_para {
                    f.preenchido_para = escolhida;
                    f.aviso_preenchido =
                        escolhida.and_then(|p| preencher_com_o_ultimo(motor, sessao, f, p));
                }
                if let Some(aviso) = &f.aviso_preenchido {
                    ui.add(Rotulo::apoio(aviso.clone()).quebravel());
                }
                ui.add_space(Espaco::E16);
                let mut nova_categoria = false;
                let mut novo_centro = false;
                ui.columns(2, |c| {
                    c[0].add(
                        Campo::novo("Valor", &mut f.valor)
                            .obrigatorio()
                            .marcador("0,00"),
                    );
                    SeletorOpcao::novo(
                        if a_receber {
                            "Categoria"
                        } else {
                            "Categoria — para onde vai o dinheiro"
                        },
                        &mut f.categoria,
                    )
                    .obrigatorio()
                    .opcoes(cats.clone())
                    .placeholder("Escolha (aluguel, pró-labore, peças…)")
                    .mostrar(&mut c[1]);
                });
                ui.horizontal(|ui| {
                    ui.add_space(ui.available_width() / 2.0);
                    nova_categoria = ui.add(botao_cadastro_rapido("+ Nova categoria")).clicked();
                });
                ui.add_space(Espaco::E8);
                ui.columns(2, |c| {
                    c[0].add(
                        Campo::novo("Descrição (opcional)", &mut f.descricao).marcador(
                            if a_receber {
                                "ex.: conserto do notebook, sinal da OS"
                            } else {
                                "ex.: aluguel de outubro, conta de luz"
                            },
                        ),
                    );
                    SeletorOpcao::novo("Centro de custo (opcional)", &mut f.centro)
                        .opcoes(centros.clone())
                        .placeholder("Geral")
                        .mostrar(&mut c[1]);
                });
                ui.horizontal(|ui| {
                    ui.add_space(ui.available_width() / 2.0);
                    novo_centro = ui
                        .add(botao_cadastro_rapido("+ Novo centro de custo"))
                        .clicked();
                });
                if nova_categoria {
                    estado.dlg_rapido = Some(DlgRapido::Categoria {
                        alvo: AlvoRapido::Lancar,
                        nome: String::new(),
                        especie: Some(if a_receber {
                            EspecieTitulo::Receber
                        } else {
                            EspecieTitulo::Pagar
                        }),
                    });
                }
                if novo_centro {
                    estado.dlg_rapido = Some(DlgRapido::Centro {
                        nome: String::new(),
                    });
                }
                let Dlg::Lancar(f) = &mut estado.dlg else {
                    return;
                };
                ui.add_space(Espaco::E12);
                let conta_da_categoria = contas_das_categorias
                    .iter()
                    .find(|(_, c)| Some(*c) == f.categoria)
                    .map(|(conta, _)| *conta);
                if conta_da_categoria.is_some() {
                    f.rec_conta = conta_da_categoria;
                    f.rec_conta_de = f.categoria;
                } else if f.rec_conta_de.is_some() {
                    // A conta era da categoria anterior: a nova não tem, então pergunta.
                    f.rec_conta = None;
                    f.rec_conta_de = None;
                }
                let contas_plano = conta_da_categoria.is_none().then_some(&contas_plano);
                if f.repetir {
                    painel_repetir(ui, f, a_receber, contas_plano);
                } else {
                    ui.columns(2, |c| {
                        c[0].add(Rotulo::campo("Forma de pagamento"));
                        c[0].add_space(Espaco::E4);
                        f.pagamento.mostrar_com(
                            &mut c[0],
                            motor,
                            sessao,
                            "lancar",
                            crate::pagamento::Prazo::Externo,
                            Some(if a_receber {
                                "Já recebido"
                            } else {
                                "Já pago"
                            }),
                        );
                        painel_repetir(&mut c[1], f, a_receber, contas_plano);
                    });
                }
            },
            |ui, estado| {
                // Na cor da marca: o título do diálogo já diz se é a receber ou a pagar
                // (docs/12 §1.1 — o botão principal não muda de cor com o assunto).
                if ui.add(Botao::primario("Lançar e continuar")).clicked() {
                    lancar(ui.ctx(), motor, sessao, estado, true);
                }
                if ui.add(Botao::secundario("Lançar e fechar")).clicked() {
                    lancar(ui.ctx(), motor, sessao, estado, false);
                }
                if ui.add(Botao::secundario("Cancelar")).clicked() {
                    estado.dlg = Dlg::Fechado;
                }
            },
        );
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

/// Quantas parcelas cabem no painel antes de rolar.
const ALTURA_PARCELAS: f32 = 220.0;

/// O painel "Recorrência ou parcelamento": desligado, o lançamento é de uma conta só.
fn painel_repetir(
    ui: &mut egui::Ui,
    f: &mut FormLancar,
    a_receber: bool,
    contas_plano: Option<&Vec<(Id, String)>>,
) {
    ui.add(Caixa::nova(&mut f.repetir, "Recorrência ou parcelamento"));
    if !f.repetir {
        return;
    }
    ui.add_space(Espaco::E8);
    if let Some(c) = Abas::nova(&[
        (Repeticao::Parcelamento, "Parcelamento"),
        (Repeticao::Recorrencia, "Recorrência"),
    ])
    .selecionada(f.repetir_como)
    .id_salt("lancar-repetir")
    .mostrar(ui)
    {
        f.repetir_como = c;
    }
    ui.add_space(Espaco::E8);
    match f.repetir_como {
        Repeticao::Parcelamento => painel_parcelas(ui, f),
        Repeticao::Recorrencia => painel_recorrencia(ui, f, a_receber, contas_plano),
    }
}

fn painel_parcelas(ui: &mut egui::Ui, f: &mut FormLancar) {
    ui.add(Rotulo::apoio(
        "Baixa imediata não vale para parcelamento: cada parcela é baixada na sua vez.",
    ));
    ui.add_space(Espaco::E8);
    ui.columns(2, |c| {
        c[0].add(Campo::novo("Quantas parcelas", &mut f.parcelas).marcador("2"));
        c[1].add(Rotulo::campo("O valor digitado é"));
        if let Some(v) = Abas::nova(&[(false, "O total"), (true, "De cada parcela")])
            .selecionada(f.valor_por_parcela)
            .id_salt("lancar-valor-por-parcela")
            .mostrar(&mut c[1])
        {
            f.valor_por_parcela = v;
        }
    });
    let Some(n) = f
        .parcelas
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|n| (2..=60).contains(n))
    else {
        ui.add(Rotulo::apoio("Informe de 2 a 60 parcelas."));
        return;
    };
    let Ok(primeiro) = f.vencimento.parse::<Data>() else {
        ui.add(Rotulo::apoio(
            "Informe a data de vencimento: ela é a da 1ª parcela.",
        ));
        return;
    };
    // As datas sugeridas (a cada mês, no mesmo dia) nascem de novo quando o número de parcelas
    // ou o 1º vencimento mudam; o que a pessoa editou à mão vale até lá.
    let chave = (n, f.vencimento.clone());
    if f.chave_datas.as_ref() != Some(&chave) {
        f.datas_parcelas = (0..i32::from(n))
            .map(|k| primeiro.mais_meses(k).to_string())
            .collect();
        f.chave_datas = Some(chave);
    }
    let Some(total) = total_do_lancamento(f) else {
        ui.add(Rotulo::apoio("Informe o valor para ver as parcelas."));
        return;
    };
    let valores = total.ratear(usize::from(n));
    ui.add_space(Espaco::E8);
    ui.add(Rotulo::apoio(format!(
        "{n} parcelas, {} no total. Mude a data de qualquer parcela antes de lançar.",
        total.formatar_com_simbolo()
    )));
    ui.add_space(Espaco::E4);
    egui::ScrollArea::vertical()
        .max_height(ALTURA_PARCELAS)
        .id_salt("lancar-parcelas")
        .show(ui, |ui| {
            for (i, valor) in valores.iter().enumerate() {
                ui.push_id(i, |ui| {
                    ui.columns(3, |c| {
                        c[0].add(Rotulo::interface(format!("Parcela {}", i + 1)));
                        if let Some(d) = f.datas_parcelas.get_mut(i) {
                            c[1].add(Campo::novo("", d).mascara(Mascara::Data));
                        }
                        c[2].add(Rotulo::interface(valor.formatar_com_simbolo()));
                    });
                });
            }
        });
}

fn painel_recorrencia(
    ui: &mut egui::Ui,
    f: &mut FormLancar,
    a_receber: bool,
    contas_plano: Option<&Vec<(Id, String)>>,
) {
    ui.add(Rotulo::apoio(
        "O sistema cria a conta sozinho a cada período, a partir do vencimento. Baixa imediata \
         não vale: dê baixa em cada conta quando ela chegar.",
    ));
    ui.add_space(Espaco::E8);
    ui.horizontal(|ui| {
        ui.add(Rotulo::campo("Repetir"));
        ui.add_space(Espaco::E8);
        if let Some(p) = Abas::nova(&[
            (PeriodoRec::Mensal, "Todo mês"),
            (PeriodoRec::Semanal, "Toda semana"),
            (PeriodoRec::Anual, "Todo ano"),
        ])
        .selecionada(f.rec_periodo)
        .id_salt("lancar-rec-periodo")
        .mostrar(ui)
        {
            f.rec_periodo = p;
        }
    });
    if f.rec_periodo == PeriodoRec::Mensal {
        ui.add_space(Espaco::E8);
        ui.add(Campo::novo("A cada quantos meses", &mut f.rec_meses).marcador("1"));
    }
    ui.add_space(Espaco::E8);
    ui.horizontal(|ui| {
        ui.add(Rotulo::campo("Término"));
        ui.add_space(Espaco::E8);
        if let Some(t) = Abas::nova(&[
            (Termino::Indeterminado, "Indeterminado"),
            (Termino::Ocorrencias, "Após N ocorrências"),
            (Termino::AteData, "Até uma data"),
        ])
        .selecionada(f.rec_termino)
        .id_salt("lancar-rec-termino")
        .mostrar(ui)
        {
            f.rec_termino = t;
        }
    });
    match f.rec_termino {
        Termino::Indeterminado => {}
        Termino::Ocorrencias => {
            ui.add_space(Espaco::E8);
            ui.add(Campo::novo("Quantas ocorrências", &mut f.rec_ocorrencias).marcador("12"));
        }
        Termino::AteData => {
            ui.add_space(Espaco::E8);
            ui.add(Campo::novo("Até", &mut f.rec_fim).mascara(Mascara::Data));
        }
    }
    // Categoria do plano de contas já diz a conta; só a que não tem conta pergunta.
    let Some(contas_plano) = contas_plano else {
        return;
    };
    ui.add_space(Espaco::E8);
    SeletorOpcao::novo(
        if a_receber {
            "Conta de receita"
        } else {
            "Conta de despesa"
        },
        &mut f.rec_conta,
    )
    .obrigatorio()
    .opcoes(contas_plano.iter().cloned())
    .placeholder("Escolha a conta do plano")
    .mostrar(ui);
}

/// O total do título: o valor digitado, ou ele vezes as parcelas quando é o de cada uma.
fn total_do_lancamento(f: &FormLancar) -> Option<Dinheiro> {
    let valor = f
        .valor
        .parse::<Dinheiro>()
        .ok()
        .filter(|v| v.e_positivo())?;
    if f.valor_por_parcela && f.repetir && f.repetir_como == Repeticao::Parcelamento {
        let n = f.parcelas.trim().parse::<u16>().ok()?;
        Some(valor * i64::from(n))
    } else {
        Some(valor)
    }
}

/// Preenche o que está em branco (descrição, categoria, valor) com o último lançamento à mão da
/// pessoa na mesma espécie; devolve o aviso do que foi preenchido, `None` se nada.
pub(super) fn preencher_com_o_ultimo(
    motor: &Motor,
    sessao: &Sessao,
    f: &mut FormLancar,
    pessoa: Id,
) -> Option<String> {
    let ultimo: Option<mod_financeiro::UltimoLancamento> = if f.a_receber {
        motor.consultar(
            sessao,
            "financeiro.ultimo_lancamento_a_receber.v1",
            &mod_financeiro::UltimoLancamentoAReceber { pessoa },
        )
    } else {
        motor.consultar(
            sessao,
            "financeiro.ultimo_lancamento_a_pagar.v1",
            &mod_financeiro::UltimoLancamentoAPagar { pessoa },
        )
    }
    .ok()
    .flatten();
    let u = ultimo?;
    let mut preenchidos = Vec::new();
    if f.descricao.trim().is_empty() {
        if let Some(o) = u.observacao.as_ref().filter(|o| !o.trim().is_empty()) {
            f.descricao = o.clone();
            preenchidos.push("descrição");
        }
    }
    if f.categoria.is_none() && u.categoria.is_some() {
        f.categoria = u.categoria;
        preenchidos.push("categoria");
    }
    if f.valor.trim().is_empty() {
        f.valor = u.valor_total.formatar();
        preenchidos.push("valor");
    }
    (!preenchidos.is_empty()).then(|| {
        format!(
            "Preenchido com o último lançamento desta pessoa, de {}: {}. Confira antes de lançar.",
            u.emissao.formatar(),
            preenchidos.join(", ")
        )
    })
}

/// O que o formulário pede para gravar, já validado.
enum Plano {
    /// Uma conta só (talvez já paga).
    Unica(Option<mod_financeiro::QuitadoAgora>),
    /// Parcelas com as datas que a pessoa deixou.
    Parcelas(Vec<(Data, Dinheiro)>),
    /// Uma regra que gera as contas sozinha.
    Recorrente {
        periodicidade: Periodicidade,
        intervalo_meses: u8,
        fim: Option<Data>,
        conta: Id,
    },
}

/// Valida o painel de repetição e a forma de pagamento. `Err` = aviso pronto para a tela.
fn planejar(f: &FormLancar, total: Dinheiro, vencimento: Data) -> Result<Plano, String> {
    if !f.repetir {
        if f.pagamento.condicao.a_prazo || !f.pagamento.condicao.pago {
            return Ok(Plano::Unica(None));
        }
        let meio = f.pagamento.meio_validado().map_err(str::to_owned)?;
        return Ok(Plano::Unica(Some(mod_financeiro::QuitadoAgora {
            meio_pagamento: meio,
            conta: f.pagamento.conta_destino(),
        })));
    }
    match f.repetir_como {
        Repeticao::Parcelamento => {
            let n = f
                .parcelas
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|n| (2..=60).contains(n))
                .ok_or("Parcelas: um número de 2 a 60.")?;
            if f.datas_parcelas.len() != usize::from(n) {
                return Err("Confira as datas das parcelas.".to_owned());
            }
            let datas = f
                .datas_parcelas
                .iter()
                .enumerate()
                .map(|(i, d)| {
                    d.parse::<Data>()
                        .map_err(|_| format!("Data da parcela {} inválida (dd/mm/aaaa).", i + 1))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Plano::Parcelas(
                datas
                    .into_iter()
                    .zip(total.ratear(usize::from(n)))
                    .collect(),
            ))
        }
        Repeticao::Recorrencia => {
            let conta = f
                .rec_conta
                .ok_or("Escolha a conta do plano da recorrência.")?;
            let (periodicidade, passo) = match f.rec_periodo {
                PeriodoRec::Mensal => (
                    Periodicidade::Mensal,
                    f.rec_meses
                        .trim()
                        .parse::<u8>()
                        .ok()
                        .filter(|n| (1..=120).contains(n))
                        .map(i32::from)
                        .ok_or("A cada quantos meses: um número de 1 a 120.")?,
                ),
                PeriodoRec::Semanal => (Periodicidade::Semanal, 0),
                PeriodoRec::Anual => (Periodicidade::Anual, 12),
            };
            let fim = match f.rec_termino {
                Termino::Indeterminado => None,
                Termino::AteData => Some(
                    f.rec_fim
                        .parse::<Data>()
                        .map_err(|_| "Informe a data final (dd/mm/aaaa).".to_owned())?,
                ),
                Termino::Ocorrencias => {
                    let n = f
                        .rec_ocorrencias
                        .trim()
                        .parse::<i32>()
                        .ok()
                        .filter(|n| (1..=600).contains(n))
                        .ok_or("Ocorrências: um número de 1 a 600.")?;
                    Some(if passo == 0 {
                        vencimento.mais_dias(7 * (n - 1))
                    } else {
                        vencimento.mais_meses(passo * (n - 1))
                    })
                }
            };
            Ok(Plano::Recorrente {
                intervalo_meses: if periodicidade == Periodicidade::Mensal {
                    u8::try_from(passo).unwrap_or(1)
                } else {
                    1
                },
                periodicidade,
                fim,
                conta,
            })
        }
    }
}

/// Lança o que está no formulário. Cliente/fornecedor novo é cadastrado antes (e fica
/// escolhido no formulário: se o lançamento falhar, a correção não cadastra de novo).
/// `continuar` = limpa o formulário para o próximo lançamento, mantendo data e meio.
#[allow(clippy::too_many_lines)]
pub(super) fn lancar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    continuar: bool,
) {
    let Dlg::Lancar(f) = &estado.dlg else { return };
    let a_receber = f.a_receber;
    let aviso = |msg: &str| notificar(ctx, Notificacao::aviso(msg.to_owned()));
    let Some(valor) = total_do_lancamento(f) else {
        return aviso("Informe o valor (ex.: 150,00).");
    };
    let Ok(data) = f.data.parse::<Data>() else {
        return aviso("Informe a data da operação (dd/mm/aaaa).");
    };
    let Ok(vencimento) = f.vencimento.parse::<Data>() else {
        return aviso("Informe a data de vencimento (dd/mm/aaaa).");
    };
    if vencimento < data {
        return aviso("O vencimento não pode ser antes da data da operação.");
    }
    let Some(categoria) = f.categoria else {
        return aviso("Escolha a categoria.");
    };
    let plano = match planejar(f, valor, vencimento) {
        Ok(p) => p,
        Err(msg) => return aviso(&msg),
    };
    let descricao = (!f.descricao.trim().is_empty()).then(|| f.descricao.trim().to_owned());
    let centro = f.centro;
    let papel = if a_receber {
        Papel::Cliente
    } else {
        Papel::Fornecedor
    };

    let contraparte = if f.pessoa.cadastrando() {
        let cmd = match f.pessoa.para_criar(papel, None) {
            Ok(c) => c,
            Err(msg) => return aviso(msg),
        };
        match motor.executar(sessao, "clientes.criar_pessoa.v1", &cmd) {
            Ok(p) => {
                let p: PessoaCadastrada = p;
                estado.carregar_nomes(motor, sessao);
                if let Dlg::Lancar(f) = &mut estado.dlg {
                    f.pessoa.novo = false;
                    f.pessoa.selecionada = Some(p.pessoa);
                }
                Some(p.pessoa)
            }
            Err(e) => return notificar(ctx, Notificacao::erro(e.mensagem)),
        }
    } else {
        f.pessoa.escolhida()
    };

    let mut quitado_agora = false;
    let r: Result<String, String> = match plano {
        Plano::Recorrente {
            intervalo_meses,
            periodicidade,
            fim,
            conta,
        } => {
            let nome_categoria = estado
                .categorias
                .iter()
                .find(|c| c.id == categoria)
                .map_or_else(|| "Recorrência".to_owned(), |c| c.nome.clone());
            let dia = match periodicidade {
                Periodicidade::Semanal => vencimento.dia_da_semana() as u8,
                _ => u8::try_from(vencimento.dia()).unwrap_or(1),
            };
            motor
                .executar(
                    sessao,
                    "financeiro.criar_recorrencia.v1",
                    &CriarRecorrencia {
                        descricao: descricao.unwrap_or(nome_categoria),
                        especie: if a_receber {
                            EspecieTitulo::Receber
                        } else {
                            EspecieTitulo::Pagar
                        },
                        contraparte: contraparte.map(|id| {
                            if a_receber {
                                Contraparte::Cliente(id)
                            } else {
                                Contraparte::Fornecedor(id)
                            }
                        }),
                        tipo_valor: TipoValor::Fixo,
                        valor_fixo: Some(valor),
                        indice: None,
                        media_ultimos_n: None,
                        periodicidade,
                        dia_referencia: Some(dia),
                        expressao_cron: None,
                        inicio: vencimento,
                        fim,
                        conta_contrapartida: conta,
                        centro_custo: centro,
                        categoria: Some(categoria),
                        antecedencia_geracao_dias: 10,
                        intervalo_meses,
                    },
                )
                .map(|_: mod_financeiro::RecorrenciaCriada| {
                    format!("Recorrência de {} criada", valor.formatar_com_simbolo())
                })
                .map_err(|e| e.mensagem)
        }
        Plano::Unica(quitado) => {
            quitado_agora = quitado.is_some();
            lancar_titulo(
                motor,
                sessao,
                a_receber,
                contraparte,
                valor,
                data,
                (1, vencimento),
                None,
                descricao,
                categoria,
                centro,
                quitado,
            )
        }
        Plano::Parcelas(cronograma) => {
            let n = cronograma.len();
            let primeiro = cronograma.first().map_or(vencimento, |(d, _)| *d);
            lancar_titulo(
                motor,
                sessao,
                a_receber,
                contraparte,
                valor,
                data,
                (u16::try_from(n).unwrap_or(u16::MAX), primeiro),
                Some(cronograma),
                descricao,
                categoria,
                centro,
                None,
            )
        }
    };
    match r {
        Ok(msg) => {
            let msg = if quitado_agora {
                if a_receber {
                    format!("Recebimento de {} lançado", valor.formatar_com_simbolo())
                } else {
                    format!("Pagamento de {} lançado", valor.formatar_com_simbolo())
                }
            } else {
                msg
            };
            if continuar {
                if let Dlg::Lancar(f) = &mut estado.dlg {
                    let anterior = std::mem::replace(f, FormLancar::novo(a_receber));
                    f.data = anterior.data;
                    f.vencimento = anterior.vencimento;
                    f.pagamento = anterior.pagamento;
                }
            } else {
                estado.dlg = Dlg::Fechado;
            }
            // Recorrência nova já gera a primeira conta, se o vencimento estiver perto.
            estado.gerar_recorrencias_e_carregar(motor, sessao);
            notificar(ctx, Notificacao::sucesso(msg));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e)),
    }
}

/// Manda o título para o motor (a receber ou a pagar) e devolve a mensagem de sucesso.
#[allow(clippy::too_many_arguments)]
fn lancar_titulo(
    motor: &Motor,
    sessao: &Sessao,
    a_receber: bool,
    contraparte: Option<Id>,
    valor: Dinheiro,
    emissao: Data,
    (parcelas, primeiro_vencimento): (u16, Data),
    cronograma: Option<Vec<(Data, Dinheiro)>>,
    observacao: Option<String>,
    categoria: Id,
    centro_custo: Option<Id>,
    quitado_agora: Option<mod_financeiro::QuitadoAgora>,
) -> Result<String, String> {
    if a_receber {
        motor
            .executar(
                sessao,
                "financeiro.lancar_titulo_a_receber_completo.v1",
                &mod_financeiro::LancarTituloAReceberCompleto {
                    cliente: contraparte,
                    valor_total: valor,
                    emissao,
                    parcelas,
                    primeiro_vencimento,
                    intervalo_dias: 30,
                    cronograma,
                    observacao,
                    categoria: Some(categoria),
                    centro_custo,
                    quitado_agora,
                },
            )
            .map(|_: mod_financeiro::TituloAReceberLancado| {
                format!("{} a receber lançado", valor.formatar_com_simbolo())
            })
    } else {
        motor
            .executar(
                sessao,
                "financeiro.lancar_titulo_a_pagar_completo.v1",
                &mod_financeiro::LancarTituloAPagarCompleto {
                    fornecedor: contraparte,
                    valor_total: valor,
                    emissao,
                    parcelas,
                    primeiro_vencimento,
                    intervalo_dias: 30,
                    cronograma,
                    observacao,
                    categoria: Some(categoria),
                    centro_custo,
                    quitado_agora,
                },
            )
            .map(|_: mod_financeiro::TituloAPagarLancado| {
                format!("{} a pagar lançado", valor.formatar_com_simbolo())
            })
    }
    .map_err(|e| e.mensagem)
}

#[cfg(test)]
mod testes_do_total {
    use super::*;

    #[test]
    fn valor_de_cada_parcela_multiplica_pelo_numero_de_parcelas() {
        let mut f = FormLancar::novo(false);
        f.valor = "150,00".to_owned();
        assert_eq!(total_do_lancamento(&f), Some(Dinheiro::reais(150)));

        f.repetir = true;
        f.repetir_como = Repeticao::Parcelamento;
        f.parcelas = "4".to_owned();
        assert_eq!(total_do_lancamento(&f), Some(Dinheiro::reais(150)));

        f.valor_por_parcela = true;
        assert_eq!(total_do_lancamento(&f), Some(Dinheiro::reais(600)));

        // Sem parcelamento o "de cada parcela" não vale: o valor é o total.
        f.repetir = false;
        assert_eq!(total_do_lancamento(&f), Some(Dinheiro::reais(150)));

        f.valor = "0".to_owned();
        assert_eq!(total_do_lancamento(&f), None);
    }

    #[test]
    fn parcelas_levam_as_datas_editadas_e_fecham_o_total() {
        let mut f = FormLancar::novo(false);
        f.repetir = true;
        f.repetir_como = Repeticao::Parcelamento;
        f.parcelas = "3".to_owned();
        f.datas_parcelas = vec![
            "10/01/2027".to_owned(),
            "20/02/2027".to_owned(),
            "10/03/2027".to_owned(),
        ];
        let venc = "10/01/2027".parse::<Data>().unwrap();
        let Ok(Plano::Parcelas(p)) = planejar(&f, Dinheiro::reais(100), venc) else {
            panic!("devia planejar parcelas");
        };
        assert_eq!(p.len(), 3);
        assert_eq!(p[1].0, "20/02/2027".parse::<Data>().unwrap());
        let soma: Dinheiro = p.iter().map(|(_, v)| *v).sum();
        assert_eq!(soma, Dinheiro::reais(100));

        f.datas_parcelas[2] = "31/02/2027".to_owned();
        assert!(planejar(&f, Dinheiro::reais(100), venc).is_err());
    }

    #[test]
    fn recorrencia_por_ocorrencias_calcula_a_data_final() {
        let mut f = FormLancar::novo(false);
        f.repetir = true;
        f.repetir_como = Repeticao::Recorrencia;
        f.rec_conta = Some(Id::novo());
        f.rec_termino = Termino::Ocorrencias;
        f.rec_ocorrencias = "12".to_owned();
        let venc = "10/01/2027".parse::<Data>().unwrap();
        let Ok(Plano::Recorrente { fim, .. }) = planejar(&f, Dinheiro::reais(100), venc) else {
            panic!("devia planejar recorrência");
        };
        assert_eq!(fim, Some("10/12/2027".parse::<Data>().unwrap()));
        f.rec_conta = None;
        assert!(planejar(&f, Dinheiro::reais(100), venc).is_err());
    }
}
