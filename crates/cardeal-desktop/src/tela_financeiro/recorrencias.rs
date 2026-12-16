//! Recorrências: a lista e o cadastro de uma nova.

use cardeal_ui::molecules::{AcaoRegistro, AcoesRegistro};

use super::*;

/// Uma linha da lista de recorrências, já formatada.
struct LinhaRecorrencia {
    id: Id,
    descricao: String,
    /// A descrição sem acento e em minúsculas, para ordenar.
    chave: String,
    especie: &'static str,
    periodo: String,
    /// `None` = valor variável.
    valor: Option<Dinheiro>,
    /// `None` = encerrada (ou sem próxima ocorrência no horizonte).
    proximo: Option<Data>,
    ativa: bool,
}

/// A ordem da lista: sem clique, as ativas pelo próximo vencimento e as encerradas no fim (o
/// que vence primeiro é o que se confere primeiro); com clique, pela coluna — Descrição,
/// Espécie, Periodicidade, Valor (variável no fim) e Próximo vencimento (encerradas no fim).
fn ordenar_recorrencias(linhas: &mut [LinhaRecorrencia], ordenacao: Ordenacao) {
    use std::cmp::Ordering;
    let sem_valor_no_fim = |a: Option<Data>, b: Option<Data>| match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    };
    let Some((coluna, direcao)) = ordenacao.atual() else {
        linhas.sort_by(|a, b| {
            b.ativa
                .cmp(&a.ativa)
                .then_with(|| sem_valor_no_fim(a.proximo, b.proximo))
                .then_with(|| a.chave.cmp(&b.chave))
        });
        return;
    };
    linhas.sort_by(|a, b| {
        let ordem = match coluna {
            0 => a.chave.cmp(&b.chave),
            1 => a.especie.cmp(b.especie),
            2 => a.periodo.cmp(&b.periodo),
            3 => match (a.valor, b.valor) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => Ordering::Equal,
            },
            4 => sem_valor_no_fim(a.proximo, b.proximo),
            _ => Ordering::Equal,
        };
        match direcao {
            Direcao::Ascendente => ordem,
            Direcao::Descendente => ordem.reverse(),
        }
    });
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

/// As linhas da lista, já formatadas e na ordem escolhida.
fn montar_linhas(estado: &EstadoTelaFinanceiro) -> Vec<LinhaRecorrencia> {
    let hoje = Data::hoje(Fuso::BRASILIA);
    let mut linhas: Vec<LinhaRecorrencia> = estado
        .recorrencias
        .iter()
        .map(|r| LinhaRecorrencia {
            id: r.id,
            descricao: r.descricao.clone(),
            chave: cardeal_kernel::texto::sem_acentos(&r.descricao).to_lowercase(),
            especie: if matches!(r.especie, EspecieTitulo::Receber) {
                "A receber"
            } else {
                "A pagar"
            },
            periodo: match r.periodicidade {
                Periodicidade::Mensal if r.intervalo_meses > 1 => {
                    format!("A cada {} meses", r.intervalo_meses)
                }
                Periodicidade::Mensal => "Mensal".to_owned(),
                Periodicidade::Semanal => "Semanal".to_owned(),
                Periodicidade::Anual => "Anual".to_owned(),
                Periodicidade::Personalizada => "Personalizada".to_owned(),
            },
            valor: r.valor_fixo,
            proximo: proximo_vencimento(r, hoje),
            ativa: r.ativa,
        })
        .collect();
    ordenar_recorrencias(&mut linhas, estado.ordenacao_recorrencias);
    linhas
}

/// O texto de apoio e a grade das recorrências (a do diálogo e a da aba). Devolve a ação
/// pedida numa linha.
fn corpo_recorrencias(
    ui: &mut egui::Ui,
    estado: &mut EstadoTelaFinanceiro,
    linhas: &[LinhaRecorrencia],
) -> Option<(AcaoRegistro, Id)> {
    let mut acao: Option<(AcaoRegistro, Id)> = None;
    ui.add(Rotulo::apoio(
        "Regras que geram contas sozinhas: aluguel, internet, assinaturas. Cada \
         ocorrência vira conta de verdade alguns dias antes do vencimento. Editar muda \
         o que ainda vai nascer; encerrar para a regra.",
    ));
    ui.add_space(Espaco::E12);
    if linhas.is_empty() {
        ui.add(Rotulo::campo("Nenhuma recorrência cadastrada."));
        return None;
    }
    let colunas = vec![
        ColunaGrade::nova("Descrição"),
        ColunaGrade::nova("Espécie").largura(100.0),
        ColunaGrade::nova("Periodicidade").largura(110.0),
        ColunaGrade::nova("Valor").largura(120.0).numero(),
        ColunaGrade::nova("Próximo vencimento").largura(150.0),
        ColunaGrade::nova("Ações").largura(AcoesRegistro::LARGURA_COLUNA),
    ];
    let resposta = Grade::nova(colunas)
        .com_acoes()
        .ordenacao(estado.ordenacao_recorrencias.atual())
        .mostrar(ui, linhas.len(), |i, row| {
            let l = &linhas[i];
            row.col(|ui| {
                let r = Rotulo::interface(l.descricao.clone());
                ui.add(if l.ativa {
                    r
                } else {
                    r.cor(ui.cores().texto_fraco)
                })
                .on_hover_text(l.descricao.clone());
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(l.especie));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(l.periodo.clone()));
            });
            row.col(|ui| match l.valor {
                Some(v) if l.ativa => {
                    ui.add(ValorDinheiro::novo(v));
                }
                Some(v) => {
                    ui.add(ValorDinheiro::novo(v).esmaecido());
                }
                None => {
                    ui.add(Rotulo::interface("variável").cor(ui.cores().texto_fraco));
                }
            });
            row.col(|ui| match (l.ativa, l.proximo) {
                (false, _) => {
                    ui.add(Etiqueta::nova("encerrada", Tom::Neutro));
                }
                (true, Some(d)) => {
                    ui.add(Rotulo::interface(d.to_string()));
                }
                (true, None) => {
                    ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
                }
            });
            row.col(|ui| {
                if l.ativa {
                    if let Some(a) = AcoesRegistro::novo().rotulo_excluir("Encerrar").mostrar(ui) {
                        acao = Some((a, l.id));
                    }
                }
            });
        });
    let _ = estado.ordenacao_recorrencias.clicar(&resposta);
    acao
}

/// Abre a edição ou o encerramento da regra da linha.
fn aplicar_acao(estado: &mut EstadoTelaFinanceiro, acao: AcaoRegistro, id: Id) {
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

pub(super) fn dialogo_recorrencias(
    ctx: &egui::Context,
    _motor: &Motor,
    _sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let linhas = montar_linhas(estado);
    let mut acao: Option<(AcaoRegistro, Id)> = None;
    let fechar = Dialogo::nova("Recorrências").largura(900.0).mostrar(
        ctx,
        estado,
        |ui, estado| {
            acao = corpo_recorrencias(ui, estado, &linhas);
        },
        |ui, estado| {
            if ui.add(Botao::primario("+ Nova recorrência")).clicked() {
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
    if let Some((acao, id)) = acao {
        aplicar_acao(estado, acao, id);
    }
}

/// A aba Recorrências: a mesma lista, na própria tela.
pub(super) fn painel_recorrencias(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    if sessao.concede("financeiro.recorrencia.criar")
        && ui.add(Botao::primario("+ Nova recorrência")).clicked()
    {
        estado.carregar_contas(motor, sessao, false);
        estado.dlg = Dlg::NovaRecorrencia(FormRecorrencia::default());
    }
    ui.add_space(Espaco::E12);
    let linhas = montar_linhas(estado);
    if let Some((acao, id)) = corpo_recorrencias(ui, estado, &linhas) {
        aplicar_acao(estado, acao, id);
    }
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
        estado.voltar_as_recorrencias();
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
            estado.voltar_as_recorrencias();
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
        estado.voltar_as_recorrencias();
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
            estado.voltar_as_recorrencias();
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
                estado.voltar_as_recorrencias();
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
        intervalo_meses: 1,
    };
    match motor
        .executar(sessao, "financeiro.criar_recorrencia.v1", &cmd)
        .map(|_: mod_financeiro::RecorrenciaCriada| ())
    {
        Ok(()) => {
            estado.erro = None;
            estado.carregar_recorrencias(motor, sessao);
            estado.voltar_as_recorrencias();
            notificar(ctx, Notificacao::sucesso("Recorrência criada"));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

#[cfg(test)]
mod testes_lista {
    use super::*;

    fn linha(
        descricao: &str,
        valor: Option<i64>,
        proximo: Option<u8>,
        ativa: bool,
    ) -> LinhaRecorrencia {
        LinhaRecorrencia {
            id: Id::novo(),
            descricao: descricao.to_owned(),
            chave: cardeal_kernel::texto::sem_acentos(descricao).to_lowercase(),
            especie: "A pagar",
            periodo: "Mensal".to_owned(),
            valor: valor.map(Dinheiro::reais),
            proximo: proximo.map(|d| Data::de_ymd(2027, 1, d.into()).expect("data")),
            ativa,
        }
    }

    fn descricoes(linhas: &[LinhaRecorrencia]) -> Vec<&str> {
        linhas.iter().map(|l| l.descricao.as_str()).collect()
    }

    #[test]
    fn sem_clique_vem_o_que_vence_primeiro_e_as_encerradas_no_fim() {
        let mut linhas = vec![
            linha("Software antigo", Some(89), None, false),
            linha("Aluguel", Some(2200), Some(10), true),
            linha("Seguro", Some(1800), Some(1), true),
            linha("Energia", None, Some(20), true),
        ];
        ordenar_recorrencias(&mut linhas, Ordenacao::default());
        assert_eq!(
            descricoes(&linhas),
            ["Seguro", "Aluguel", "Energia", "Software antigo"]
        );
        let mut ordenacao = Ordenacao::default();
        let _ = ordenacao.clicar(&cardeal_ui::organisms::RespostaGrade {
            linha_clicada: None,
            coluna_clicada: Some(3),
        });
        ordenar_recorrencias(&mut linhas, ordenacao);
        assert_eq!(
            descricoes(&linhas),
            ["Software antigo", "Seguro", "Aluguel", "Energia"],
            "pelo valor, o variável no fim"
        );
    }
}
