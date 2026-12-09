//! Recorrências: a lista e o cadastro de uma nova.

use cardeal_ui::molecules::{AcaoRegistro, AcoesRegistro};

use super::*;

/// Uma linha da lista de recorrências, já formatada.
struct LinhaRecorrencia {
    id: Id,
    descricao: String,
    especie: &'static str,
    periodo: &'static str,
    valor: String,
    proximo: String,
    ativa: bool,
}

/// O próximo vencimento de uma regra ativa (até um ano e pouco adiante).
fn proximo_vencimento(r: &Recorrencia, hoje: Data) -> Option<Data> {
    if !r.ativa {
        return None;
    }
    r.ocorrencias(Periodo::novo(hoje, hoje.mais_dias(400)))
        .ok()
        .and_then(|v| v.into_iter().next())
}

pub(super) fn dialogo_recorrencias(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let hoje = Data::hoje(Fuso::BRASILIA);
    let linhas: Vec<LinhaRecorrencia> = estado
        .recorrencias
        .iter()
        .map(|r| LinhaRecorrencia {
            id: r.id,
            descricao: r.descricao.clone(),
            especie: if matches!(r.especie, EspecieTitulo::Receber) {
                "A receber"
            } else {
                "A pagar"
            },
            periodo: match r.periodicidade {
                Periodicidade::Mensal => "Mensal",
                Periodicidade::Semanal => "Semanal",
                Periodicidade::Anual => "Anual",
                Periodicidade::Personalizada => "Personalizada",
            },
            valor: r
                .valor_fixo
                .map_or_else(|| "variável".to_owned(), |v| v.formatar_com_simbolo()),
            proximo: if r.ativa {
                proximo_vencimento(r, hoje).map_or_else(|| "—".to_owned(), |d| d.to_string())
            } else {
                "encerrada".to_owned()
            },
            ativa: r.ativa,
        })
        .collect();

    let mut acao: Option<(AcaoRegistro, Id)> = None;
    let fechar = Dialogo::nova("Recorrências").largura(900.0).mostrar(
        ctx,
        estado,
        |ui, _estado| {
            ui.add(Rotulo::apoio(
                "Regras que geram contas sozinhas: aluguel, internet, assinaturas. Cada \
                 ocorrência vira conta de verdade alguns dias antes do vencimento. Editar muda \
                 o que ainda vai nascer; encerrar para a regra.",
            ));
            ui.add_space(Espaco::E12);
            if linhas.is_empty() {
                ui.add(Rotulo::campo("Nenhuma recorrência cadastrada."));
                return;
            }
            let colunas = vec![
                ColunaGrade::nova("Descrição"),
                ColunaGrade::nova("Espécie").largura(100.0),
                ColunaGrade::nova("Periodicidade").largura(110.0),
                ColunaGrade::nova("Valor").largura(120.0).numero(),
                ColunaGrade::nova("Próximo vencimento").largura(150.0),
                ColunaGrade::nova("Ações").largura(AcoesRegistro::LARGURA_COLUNA),
            ];
            Grade::nova(colunas)
                .com_acoes()
                .mostrar(ui, linhas.len(), |i, row| {
                    let l = &linhas[i];
                    row.col(|ui| {
                        let r = Rotulo::interface(l.descricao.clone());
                        ui.add(if l.ativa {
                            r
                        } else {
                            r.cor(ui.cores().texto_fraco)
                        });
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::interface(l.especie));
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::interface(l.periodo));
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::interface(l.valor.clone()));
                    });
                    row.col(|ui| {
                        if l.ativa {
                            ui.add(Rotulo::interface(l.proximo.clone()));
                        } else {
                            ui.add(Etiqueta::nova(l.proximo.clone(), Tom::Neutro));
                        }
                    });
                    row.col(|ui| {
                        if l.ativa {
                            if let Some(a) =
                                AcoesRegistro::novo().rotulo_excluir("Encerrar").mostrar(ui)
                            {
                                acao = Some((a, l.id));
                            }
                        }
                    });
                });
        },
        |ui, estado| {
            if ui.add(Botao::primario("+ Nova recorrência")).clicked() {
                estado.carregar_contas(motor, sessao, false);
                estado.dlg = Dlg::NovaRecorrencia(FormRecorrencia::default());
            }
            if ui.add(Botao::secundario("Fechar")).clicked() {
                estado.dlg = Dlg::Fechado;
            }
        },
    );
    if fechar {
        estado.dlg = Dlg::Fechado;
        return;
    }
    let Some((acao, id)) = acao else {
        return;
    };
    let Some(r) = estado.recorrencias.iter().find(|r| r.id == id) else {
        return;
    };
    estado.dlg = match acao {
        AcaoRegistro::Editar => Dlg::EditarRecorrencia(FormEditarRecorrencia::de(r)),
        AcaoRegistro::Excluir => Dlg::EncerrarRecorrencia {
            id,
            descricao: r.descricao.clone(),
            cancelar_futuras: true,
        },
    };
}

/// Os campos editáveis de uma regra: o resto (espécie, pessoa, conta, periodicidade, início)
/// define o que a regra é — para mudar isso, encerra-se e cria-se outra.
pub(super) struct FormEditarRecorrencia {
    id: Id,
    semanal: bool,
    descricao: String,
    valor: String,
    valor_fixo: bool,
    dia_referencia: String,
    fim: String,
    categoria: Option<Id>,
}

impl FormEditarRecorrencia {
    /// O formulário preenchido com a regra como está.
    pub(super) fn de(r: &Recorrencia) -> Self {
        Self {
            id: r.id,
            semanal: r.periodicidade == Periodicidade::Semanal,
            descricao: r.descricao.clone(),
            valor: r.valor_fixo.map(|v| v.to_string()).unwrap_or_default(),
            valor_fixo: r.tipo_valor == TipoValor::Fixo,
            dia_referencia: r.dia_referencia.map(|d| d.to_string()).unwrap_or_default(),
            fim: r.fim.map(|d| d.to_string()).unwrap_or_default(),
            categoria: r.categoria,
        }
    }
}

pub(super) fn dialogo_editar_recorrencia(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let cats: Vec<(Id, String)> = estado
        .categorias
        .iter()
        .map(|c| (c.id, c.nome.clone()))
        .collect();
    let mut salvar = false;
    let mut voltar = false;
    let fechar = Dialogo::nova("Editar recorrência")
        .descricao("Vale para as contas que ainda vão nascer. As já geradas se corrigem uma a uma.")
        .medio()
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                let Dlg::EditarRecorrencia(f) = &mut estado.dlg else {
                    return;
                };
                ui.add(Campo::novo("Descrição", &mut f.descricao));
                ui.add_space(Espaco::E12);
                ui.columns(2, |c| {
                    if f.valor_fixo {
                        c[0].add(Campo::novo("Valor", &mut f.valor).marcador("0,00"));
                    }
                    let rot = if f.semanal {
                        "Dia da semana (0=dom)"
                    } else {
                        "Dia do mês"
                    };
                    c[1].add(Campo::novo(rot, &mut f.dia_referencia));
                });
                ui.add_space(Espaco::E12);
                ui.columns(2, |c| {
                    c[0].add(Campo::novo("Fim (opcional)", &mut f.fim).mascara(Mascara::Data));
                    SeletorOpcao::novo("Categoria (opcional)", &mut f.categoria)
                        .opcoes(cats.clone())
                        .placeholder("Sem categoria")
                        .mostrar(&mut c[1]);
                });
            },
            |ui, _estado| {
                if ui.add(Botao::primario("Salvar")).clicked() {
                    salvar = true;
                }
                if ui.add(Botao::secundario("Cancelar")).clicked() {
                    voltar = true;
                }
            },
        );
    if fechar || voltar {
        estado.dlg = Dlg::Recorrencias;
        return;
    }
    if salvar {
        salvar_edicao(ctx, motor, sessao, estado);
    }
}

fn salvar_edicao(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let Dlg::EditarRecorrencia(f) = &estado.dlg else {
        return;
    };
    if f.descricao.trim().is_empty() {
        notificar(ctx, Notificacao::aviso("Informe a descrição."));
        return;
    }
    let valor_fixo = if f.valor_fixo {
        match f.valor.parse::<Dinheiro>() {
            Ok(v) => Some(v),
            Err(_) => {
                notificar(ctx, Notificacao::aviso("Confira o valor (0,00)."));
                return;
            }
        }
    } else {
        None
    };
    let Ok(dia) = f.dia_referencia.trim().parse::<u8>() else {
        notificar(ctx, Notificacao::aviso("Confira o dia."));
        return;
    };
    let fim = if f.fim.trim().is_empty() {
        None
    } else if let Ok(d) = f.fim.parse::<Data>() {
        Some(d)
    } else {
        notificar(ctx, Notificacao::aviso("Fim inválido (dd/mm/aaaa)."));
        return;
    };
    let cmd = mod_financeiro::EditarRecorrencia {
        recorrencia: f.id,
        descricao: f.descricao.trim().to_owned(),
        valor_fixo,
        dia_referencia: Some(dia),
        fim,
        categoria: f.categoria,
    };
    match motor.executar(sessao, "financeiro.editar_recorrencia.v1", &cmd) {
        Ok(()) => {
            estado.carregar_recorrencias(motor, sessao);
            estado.dlg = Dlg::Recorrencias;
            notificar(ctx, Notificacao::sucesso("Recorrência atualizada"));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

pub(super) fn dialogo_encerrar_recorrencia(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let mut confirmar = false;
    let mut voltar = false;
    let titulo = match &estado.dlg {
        Dlg::EncerrarRecorrencia { descricao, .. } => {
            format!("Encerrar \u{201c}{descricao}\u{201d}")
        }
        _ => return,
    };
    let fechar = Dialogo::nova(titulo)
        .descricao("A regra para de gerar contas. Não dá para reativar: se precisar, crie outra.")
        .medio()
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                let Dlg::EncerrarRecorrencia {
                    cancelar_futuras, ..
                } = &mut estado.dlg
                else {
                    return;
                };
                ui.add(Rotulo::campo("E as contas que ela já gerou?"));
                ui.add_space(Espaco::E8);
                if let Some(v) = Abas::nova(&[
                    (true, "Cancelar as que ainda vão vencer"),
                    (false, "Manter todas"),
                ])
                .selecionada(*cancelar_futuras)
                .id_salt("encerrar-recorrencia")
                .mostrar(ui)
                {
                    *cancelar_futuras = v;
                }
                ui.add_space(Espaco::E8);
                ui.add(Rotulo::apoio(if *cancelar_futuras {
                    "As contas que vencem de hoje em diante e não têm pagamento são canceladas. \
                     As pagas e as vencidas ficam."
                } else {
                    "As contas já geradas continuam em aberto, para pagar ou receber normalmente."
                }));
            },
            |ui, _estado| {
                if ui.add(Botao::destrutivo("Encerrar recorrência")).clicked() {
                    confirmar = true;
                }
                if ui.add(Botao::secundario("Voltar")).clicked() {
                    voltar = true;
                }
            },
        );
    if fechar || voltar {
        estado.dlg = Dlg::Recorrencias;
        return;
    }
    if !confirmar {
        return;
    }
    let Dlg::EncerrarRecorrencia {
        id,
        cancelar_futuras,
        ..
    } = estado.dlg
    else {
        return;
    };
    let r: Result<mod_financeiro::RecorrenciaEncerrada, _> = motor.executar(
        sessao,
        "financeiro.encerrar_recorrencia.v1",
        &mod_financeiro::EncerrarRecorrencia {
            recorrencia: id,
            cancelar_futuras,
        },
    );
    match r {
        Ok(e) => {
            estado.carregar_recorrencias(motor, sessao);
            estado.carregar(motor, sessao);
            estado.dlg = Dlg::Recorrencias;
            let msg = if e.contas_canceladas > 0 {
                format!(
                    "Recorrência encerrada; {}, {}",
                    cardeal_kernel::contagem(
                        e.contas_canceladas,
                        "conta futura cancelada",
                        "contas futuras canceladas"
                    ),
                    e.valor_cancelado.formatar_com_simbolo()
                )
            } else {
                "Recorrência encerrada".to_owned()
            };
            notificar(ctx, Notificacao::sucesso(msg));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

pub(super) fn dialogo_nova_recorrencia(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let a_receber = match &estado.dlg {
        Dlg::NovaRecorrencia(f) => f.a_receber,
        _ => return,
    };
    if estado.contas_receber != a_receber {
        estado.carregar_contas(motor, sessao, a_receber);
    }
    let pessoas: Vec<(Id, String)> = if a_receber {
        estado.clientes.iter()
    } else {
        estado.fornecedores.iter()
    }
    .map(|p| (p.pessoa, p.nome.clone()))
    .collect();
    let contas: Vec<(Id, String)> = estado
        .contas
        .iter()
        .map(|c| (c.conta, format!("{} · {}", c.codigo, c.nome)))
        .collect();
    let cats: Vec<(Id, String)> = estado
        .categorias
        .iter()
        .map(|c| (c.id, c.nome.clone()))
        .collect();

    let fechar = Dialogo::nova("Nova recorrência").largura(720.0).mostrar(
        ctx,
        estado,
        |ui, estado| {
            let Dlg::NovaRecorrencia(f) = &mut estado.dlg else {
                return;
            };
            if let Some(receber) = Abas::nova(&[(false, "A pagar"), (true, "A receber")])
                .selecionada(f.a_receber)
                .id_salt("recorrencia-especie")
                .mostrar(ui)
            {
                f.a_receber = receber;
                f.contraparte = None;
                f.conta = None;
            }
            ui.add_space(Espaco::E12);
            ui.add(Campo::novo("Descrição", &mut f.descricao).marcador("Aluguel da loja"));
            ui.add_space(Espaco::E12);
            SeletorOpcao::novo(
                if a_receber {
                    "Cliente (opcional)"
                } else {
                    "Favorecido (opcional)"
                },
                &mut f.contraparte,
            )
            .opcoes(pessoas.clone())
            .placeholder(if a_receber {
                "Sem cliente informado"
            } else {
                "Sem favorecido informado"
            })
            .mostrar(ui);
            if ui
                .add(botao_cadastro_rapido(if a_receber {
                    "+ Cadastrar cliente"
                } else {
                    "+ Cadastrar favorecido"
                }))
                .clicked()
            {
                estado.dlg_rapido = Some(DlgRapido::Pessoa {
                    alvo: AlvoRapido::Recorrencia,
                    papel: if a_receber {
                        Papel::Cliente
                    } else {
                        Papel::Fornecedor
                    },
                    pessoa: crate::pessoa::EstadoPessoa::cadastro(),
                });
            }
            ui.add_space(Espaco::E12);
            SeletorOpcao::novo(
                if a_receber {
                    "Conta de receita"
                } else {
                    "Conta de despesa"
                },
                &mut f.conta,
            )
            .opcoes(contas.clone())
            .placeholder("Escolha a conta do plano")
            .mostrar(ui);
            ui.add_space(Espaco::E12);
            ui.columns(2, |c| {
                c[0].add(Campo::novo("Valor mensal", &mut f.valor).marcador("0,00"));
                SeletorOpcao::novo("Categoria (opcional)", &mut f.categoria)
                    .opcoes(cats.clone())
                    .placeholder("Sem categoria")
                    .mostrar(&mut c[1]);
                if c[1]
                    .add(botao_cadastro_rapido("+ Nova categoria"))
                    .clicked()
                {
                    estado.dlg_rapido = Some(DlgRapido::Categoria {
                        alvo: AlvoRapido::Recorrencia,
                        nome: String::new(),
                        especie: None,
                    });
                }
            });
            ui.add_space(Espaco::E12);
            ui.horizontal(|ui| {
                ui.add(Rotulo::campo("Periodicidade"));
                ui.add_space(Espaco::E8);
                if let Some(p) = Abas::nova(&[
                    (PeriodoRec::Mensal, "Mensal"),
                    (PeriodoRec::Semanal, "Semanal"),
                    (PeriodoRec::Anual, "Anual"),
                ])
                .selecionada(f.periodicidade)
                .id_salt("recorrencia-periodo")
                .mostrar(ui)
                {
                    f.periodicidade = p;
                }
            });
            ui.add_space(Espaco::E12);
            ui.columns(3, |c| {
                let rot_dia = match f.periodicidade {
                    PeriodoRec::Semanal => "Dia da semana (0=dom)",
                    _ => "Dia do mês",
                };
                c[0].add(Campo::novo(rot_dia, &mut f.dia_referencia));
                c[1].add(Campo::novo("Início", &mut f.inicio).mascara(Mascara::Data));
                c[2].add(Campo::novo("Gerar com (dias)", &mut f.antecedencia));
            });
            ui.add_space(Espaco::E12);
            ui.add(Campo::novo("Fim (opcional)", &mut f.fim).mascara(Mascara::Data));
        },
        |ui, estado| {
            if ui.add(Botao::primario("Criar recorrência")).clicked() {
                criar_recorrencia(ui.ctx(), motor, sessao, estado);
            }
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                estado.carregar_recorrencias(motor, sessao);
                estado.dlg = Dlg::Recorrencias;
            }
        },
    );
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

pub(super) fn criar_recorrencia(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let Dlg::NovaRecorrencia(f) = &estado.dlg else {
        return;
    };
    if f.descricao.trim().is_empty() {
        notificar(ctx, Notificacao::aviso("Informe a descrição."));
        return;
    }
    // Cliente/fornecedor é opcional (pedido explícito do usuário) — uma recorrência avulsa
    // não precisa de uma pessoa cadastrada.
    let contraparte_id = f.contraparte;
    let Some(conta) = f.conta else {
        notificar(ctx, Notificacao::aviso("Selecione a conta do plano."));
        return;
    };
    let (Ok(valor), Ok(inicio), Ok(dia), Ok(antecedencia)) = (
        f.valor.parse::<Dinheiro>(),
        f.inicio.parse::<Data>(),
        f.dia_referencia.parse::<u8>(),
        f.antecedencia.parse::<u16>(),
    ) else {
        notificar(
            ctx,
            Notificacao::aviso("Confira valor (0,00), início (dd/mm/aaaa), dia e antecedência."),
        );
        return;
    };
    let fim = if f.fim.trim().is_empty() {
        None
    } else {
        match f.fim.parse::<Data>() {
            Ok(d) => Some(d),
            Err(_) => {
                notificar(ctx, Notificacao::aviso("Fim inválido (dd/mm/aaaa)."));
                return;
            }
        }
    };
    let especie = if f.a_receber {
        EspecieTitulo::Receber
    } else {
        EspecieTitulo::Pagar
    };
    let contraparte = contraparte_id.map(|id| {
        if f.a_receber {
            Contraparte::Cliente(id)
        } else {
            Contraparte::Fornecedor(id)
        }
    });
    let cmd = CriarRecorrencia {
        descricao: f.descricao.trim().to_owned(),
        especie,
        contraparte,
        tipo_valor: TipoValor::Fixo,
        valor_fixo: Some(valor),
        indice: None,
        media_ultimos_n: None,
        periodicidade: f.periodicidade.dominio(),
        dia_referencia: Some(dia),
        expressao_cron: None,
        inicio,
        fim,
        conta_contrapartida: conta,
        centro_custo: None,
        categoria: f.categoria,
        antecedencia_geracao_dias: antecedencia,
    };
    match motor
        .executar(sessao, "financeiro.criar_recorrencia.v1", &cmd)
        .map(|_: mod_financeiro::RecorrenciaCriada| ())
    {
        Ok(()) => {
            estado.erro = None;
            estado.carregar_recorrencias(motor, sessao);
            estado.dlg = Dlg::Recorrencias;
            notificar(ctx, Notificacao::sucesso("Recorrência criada"));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}
