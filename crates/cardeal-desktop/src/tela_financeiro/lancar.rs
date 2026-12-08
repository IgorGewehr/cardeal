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
        .map(|c| (c.id, c.nome.clone()))
        .collect();
    let dica = if a_receber {
        "À vista: com \"Já recebido\" marcado, entra no caixa/banco agora; desmarcado, fica a \
         receber. A prazo: parcelas e vencimentos."
    } else {
        "À vista: com \"Já pago\" marcado, sai do caixa/banco agora; desmarcado, fica a pagar. \
         A prazo: parcelas e vencimentos."
    };
    let fechar = Dialogo::nova(titulo)
        .descricao(dica)
        .largura(720.0)
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                let Dlg::Lancar(f) = &mut estado.dlg else {
                    return;
                };
                let mut nova_categoria = false;
                ui.columns(2, |c| {
                    c[0].add(
                        Campo::novo(
                            if a_receber {
                                "Do que é"
                            } else {
                                "O que é esta despesa"
                            },
                            &mut f.descricao,
                        )
                        .marcador(if a_receber {
                            "ex.: conserto do notebook, sinal da OS"
                        } else {
                            "ex.: aluguel de outubro, pró-labore, conta de luz"
                        }),
                    );
                    SeletorOpcao::novo(
                        if a_receber {
                            "Categoria"
                        } else {
                            "Categoria — para onde vai o dinheiro"
                        },
                        &mut f.categoria,
                    )
                    .opcoes(cats.clone())
                    .placeholder("Escolha (aluguel, pró-labore, peças…)")
                    .mostrar(&mut c[1]);
                    nova_categoria = c[1]
                        .add(botao_cadastro_rapido("+ Nova categoria"))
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
                let Dlg::Lancar(f) = &mut estado.dlg else {
                    return;
                };
                ui.columns(2, |c| {
                    c[0].add(Campo::novo("Valor", &mut f.valor).marcador("0,00"));
                    c[1].add(Campo::novo("Data", &mut f.data).mascara(Mascara::Data));
                });
                ui.add_space(Espaco::E16);
                let (catalogo, papel) = if a_receber {
                    (&estado.clientes, Papel::Cliente)
                } else {
                    (&estado.fornecedores, Papel::Fornecedor)
                };
                f.pessoa.mostrar(ui, catalogo, papel, true, false);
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
                f.pagamento.mostrar_com(
                    ui,
                    motor,
                    sessao,
                    "lancar",
                    crate::pagamento::Prazo::Parcelado,
                    Some(if a_receber {
                        "Já recebido"
                    } else {
                        "Já pago"
                    }),
                );
                previa_das_parcelas(ui, f);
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

/// Quantas parcelas a prévia lista antes de resumir o resto.
const PREVIA_MAXIMA: usize = 3;

/// A prazo com mais de uma parcela: se o valor digitado é o total ou o de cada parcela, e as
/// parcelas que vão nascer (vencimento e valor), calculadas como o motor calcula (o rateio que
/// conserva o total ao centavo; o vencimento a cada intervalo).
fn previa_das_parcelas(ui: &mut egui::Ui, f: &mut FormLancar) {
    if !f.pagamento.condicao.a_prazo {
        return;
    }
    let Ok((n, primeiro, intervalo)) = f.pagamento.prazo_validado() else {
        return;
    };
    if n < 2 {
        return;
    }
    ui.add_space(Espaco::E12);
    ui.horizontal(|ui| {
        ui.add(Rotulo::campo("O valor digitado é"));
        ui.add_space(Espaco::E8);
        if let Some(v) = Abas::nova(&[(false, "O total"), (true, "De cada parcela")])
            .selecionada(f.valor_por_parcela)
            .id_salt("lancar-valor-por-parcela")
            .mostrar(ui)
        {
            f.valor_por_parcela = v;
        }
    });
    let Some(total) = total_do_lancamento(f) else {
        return;
    };
    let parcelas = total.ratear(usize::from(n));
    ui.add_space(Espaco::E8);
    ui.add(Rotulo::apoio(format!(
        "{n} parcelas, {} no total",
        total.formatar_com_simbolo()
    )));
    ui.add_space(Espaco::E4);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = Espaco::E16;
        for (i, v) in parcelas.iter().enumerate().take(PREVIA_MAXIMA) {
            let k = i32::try_from(i).unwrap_or(i32::MAX);
            ui.add(Rotulo::interface(format!(
                "{}ª {} · {}",
                i + 1,
                primeiro.mais_dias(k * intervalo).formatar_curta(),
                v.formatar_com_simbolo()
            )));
        }
        if parcelas.len() > PREVIA_MAXIMA {
            let ultima = primeiro.mais_dias(i32::from(n - 1) * intervalo);
            ui.add(Rotulo::apoio(format!(
                "e mais {} até {}",
                parcelas.len() - PREVIA_MAXIMA,
                ultima.formatar_curta()
            )));
        }
    });
}

/// O total do título: o valor digitado, ou ele vezes as parcelas quando é o de cada uma.
fn total_do_lancamento(f: &FormLancar) -> Option<Dinheiro> {
    let valor = f
        .valor
        .parse::<Dinheiro>()
        .ok()
        .filter(|v| v.e_positivo())?;
    if f.valor_por_parcela && f.pagamento.condicao.a_prazo {
        let (n, _, _) = f.pagamento.prazo_validado().ok()?;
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

/// Lança o que está no formulário. Cliente/fornecedor novo é cadastrado antes (e fica
/// escolhido no formulário: se o lançamento falhar, a correção não cadastra de novo).
/// `continuar` = limpa o formulário para o próximo lançamento, mantendo data e meio.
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
        return aviso("Informe a data (dd/mm/aaaa).");
    };
    let (parcelas, vencimento, intervalo, quitado) = if f.pagamento.condicao.a_prazo {
        match f.pagamento.prazo_validado() {
            Ok((p, v, i)) => (p, v, i, None),
            Err(msg) => return aviso(msg),
        }
    } else if !f.pagamento.condicao.pago {
        // À vista ainda não pago: uma parcela em aberto vencendo na data do lançamento.
        (1, data, 0, None)
    } else {
        match f.pagamento.meio_validado() {
            Ok(meio) => (
                1,
                data,
                0,
                Some(mod_financeiro::QuitadoAgora {
                    meio_pagamento: meio,
                    conta: f.pagamento.conta_destino(),
                }),
            ),
            Err(msg) => return aviso(msg),
        }
    };
    let descricao = (!f.descricao.trim().is_empty()).then(|| f.descricao.trim().to_owned());
    let categoria = f.categoria;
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

    let r = if a_receber {
        motor
            .executar(
                sessao,
                "financeiro.lancar_titulo_a_receber.v1",
                &LancarTituloAReceber {
                    cliente: contraparte,
                    valor_total: valor,
                    emissao: data,
                    parcelas,
                    primeiro_vencimento: vencimento,
                    intervalo_dias: intervalo,
                    observacao: descricao,
                    categoria,
                    quitado_agora: quitado,
                },
            )
            .map(|_: mod_financeiro::TituloAReceberLancado| ())
    } else {
        motor
            .executar(
                sessao,
                "financeiro.lancar_titulo_a_pagar.v1",
                &LancarTituloAPagar {
                    fornecedor: contraparte,
                    valor_total: valor,
                    emissao: data,
                    parcelas,
                    primeiro_vencimento: vencimento,
                    intervalo_dias: intervalo,
                    observacao: descricao,
                    categoria,
                    quitado_agora: quitado,
                },
            )
            .map(|_: mod_financeiro::TituloAPagarLancado| ())
    };
    match r {
        Ok(()) => {
            let msg = match (quitado.is_some(), a_receber) {
                (true, true) => format!("Recebimento de {} lançado", valor.formatar_com_simbolo()),
                (true, false) => format!("Pagamento de {} lançado", valor.formatar_com_simbolo()),
                (false, true) => format!("{} a receber lançado", valor.formatar_com_simbolo()),
                (false, false) => format!("{} a pagar lançado", valor.formatar_com_simbolo()),
            };
            if continuar {
                if let Dlg::Lancar(f) = &mut estado.dlg {
                    let anterior = std::mem::replace(f, FormLancar::novo(a_receber));
                    f.data = anterior.data;
                    f.pagamento = anterior.pagamento;
                }
            } else {
                estado.dlg = Dlg::Fechado;
            }
            estado.carregar(motor, sessao);
            notificar(ctx, Notificacao::sucesso(msg));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

#[cfg(test)]
mod testes_do_total {
    use super::*;

    #[test]
    fn valor_de_cada_parcela_multiplica_pelo_numero_de_parcelas() {
        let mut f = FormLancar::novo(false);
        f.valor = "150,00".to_owned();
        assert_eq!(total_do_lancamento(&f), Some(Dinheiro::reais(150)));

        f.pagamento.condicao.a_prazo = true;
        f.pagamento.condicao.parcelas = "4".to_owned();
        f.pagamento.condicao.primeiro_vencimento = "10/01/2027".to_owned();
        assert_eq!(total_do_lancamento(&f), Some(Dinheiro::reais(150)));

        f.valor_por_parcela = true;
        assert_eq!(total_do_lancamento(&f), Some(Dinheiro::reais(600)));

        // À vista o "de cada parcela" não vale: o valor é o total.
        f.pagamento.condicao.a_prazo = false;
        assert_eq!(total_do_lancamento(&f), Some(Dinheiro::reais(150)));

        f.valor = "0".to_owned();
        assert_eq!(total_do_lancamento(&f), None);
    }
}
