//! A pagar › "Aprovações": o limite acima do qual uma conta a pagar precisa ser aprovada antes
//! de paga, e as contas que passam dele (`mod_financeiro::aprovacao`).
//!
//! Quem aprova (`financeiro.pagar.autorizar` — dono e gerente) define o limite, aprova e
//! rejeita aqui; quem lança e paga vê o que está pendente e por que algo foi rejeitado.

use super::*;
use mod_financeiro::aprovacao::{
    AprovacoesDePagamento, DecidirPagamento, DefinirLimiteDeAprovacao, EstadoAprovacao,
    PainelAprovacoes, PERMISSAO_APROVAR,
};

/// O estado da aba.
#[derive(Default)]
pub(super) struct EstadoAprovacoes {
    pub(super) painel: PainelAprovacoes,
    /// O limite como digitado.
    limite: String,
    /// A rejeição aberta: o título, o que é e o motivo digitado.
    rejeitar: Option<(Id, String, String)>,
}

impl EstadoAprovacoes {
    pub(super) fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        if !sessao.concede("financeiro.pagar.ver") {
            return;
        }
        self.painel = motor
            .consultar(
                sessao,
                "financeiro.aprovacoes_de_pagamento.v1",
                &AprovacoesDePagamento,
            )
            .unwrap_or_default();
        self.limite = self.painel.limite.map(|l| l.formatar()).unwrap_or_default();
    }

    /// Quantas esperam decisão (o número ao lado do nome da aba).
    pub(super) fn pendentes(&self) -> usize {
        self.painel
            .itens
            .iter()
            .filter(|i| i.estado == EstadoAprovacao::Pendente)
            .count()
    }

    /// A situação de aprovação de um título, se ele passa do limite.
    pub(super) fn estado_do_titulo(&self, titulo: Id) -> Option<EstadoAprovacao> {
        self.painel
            .itens
            .iter()
            .find(|i| i.titulo == titulo)
            .map(|i| i.estado)
    }
}

pub(super) fn painel(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let aprova = sessao.concede(PERMISSAO_APROVAR);
    let mut recarregar = false;

    // O limite.
    Painel::novo().compacto().mostrar(ui, |ui| {
        ui.add(Rotulo::titulo_secao("Limite de aprovação"));
        ui.add_space(Espaco::E4);
        ui.add(Rotulo::apoio(
            "Conta a pagar acima deste valor só é paga depois de aprovada pelo dono ou pelo \
             gerente. Quem aprova também pode pagar direto — a aprovação fica registrada.",
        ));
        ui.add_space(Espaco::E12);
        let a = &mut estado.aprovacoes;
        if aprova {
            ui.horizontal(|ui| {
                ui.allocate_ui(egui::vec2(200.0, 0.0), |ui| {
                    ui.add(Campo::novo("Acima de (R$)", &mut a.limite).marcador("Sem limite"));
                });
                ui.add_space(Espaco::E8);
                ui.vertical(|ui| {
                    // Na altura da caixa do campo, abaixo do rótulo dele.
                    ui.add_space(Espaco::E24 + Espaco::E24 + Espaco::E4);
                    ui.horizontal(|ui| {
                        if ui.add(Botao::primario("Salvar").pequeno()).clicked() {
                            let limite = match a.limite.trim() {
                                "" => Ok(None),
                                t => super::bancos::valor_de(t)
                                    .map(Some)
                                    .ok_or("Limite: um valor como 5.000,00."),
                            };
                            match limite {
                                Ok(limite) => {
                                    let r: Result<(), _> = motor.executar(
                                        sessao,
                                        "financeiro.definir_limite_de_aprovacao.v1",
                                        &DefinirLimiteDeAprovacao { limite },
                                    );
                                    match r {
                                        Ok(()) => {
                                            notificar(
                                                ui.ctx(),
                                                Notificacao::sucesso(if limite.is_some() {
                                                    "Limite de aprovação salvo"
                                                } else {
                                                    "Pagamentos sem aprovação"
                                                }),
                                            );
                                            recarregar = true;
                                        }
                                        Err(e) => {
                                            notificar(ui.ctx(), Notificacao::erro(e.mensagem))
                                        }
                                    }
                                }
                                Err(m) => notificar(ui.ctx(), Notificacao::aviso(m)),
                            }
                        }
                        if a.painel.limite.is_some()
                            && ui
                                .add(Botao::fantasma("Tirar o limite").pequeno())
                                .clicked()
                        {
                            a.limite.clear();
                            let r: Result<(), _> = motor.executar(
                                sessao,
                                "financeiro.definir_limite_de_aprovacao.v1",
                                &DefinirLimiteDeAprovacao { limite: None },
                            );
                            if let Err(e) = r {
                                notificar(ui.ctx(), Notificacao::erro(e.mensagem));
                            }
                            recarregar = true;
                        }
                    });
                });
            });
        } else {
            ui.add(Rotulo::interface(match a.painel.limite {
                Some(l) => format!("Acima de {}", l.formatar_com_simbolo()),
                None => "Sem limite: toda conta se paga sem aprovação.".to_owned(),
            }));
        }
    });
    ui.add_space(Espaco::E16);

    if estado.aprovacoes.painel.limite.is_none() {
        EstadoVazio::novo(
            Icone::Chave,
            "Nenhum limite definido. Com um limite, as contas a pagar acima dele aparecem aqui \
             para aprovar antes de pagar.",
        )
        .mostrar(ui);
        if recarregar {
            estado.aprovacoes.carregar(motor, sessao);
        }
        return;
    }
    if estado.aprovacoes.painel.itens.is_empty() {
        EstadoVazio::novo(Icone::Chave, "Nenhuma conta em aberto acima do limite.").mostrar(ui);
        if recarregar {
            estado.aprovacoes.carregar(motor, sessao);
        }
        return;
    }

    let nomes: Vec<String> = estado
        .aprovacoes
        .painel
        .itens
        .iter()
        .map(|i| estado.nome_contraparte(&Some(i.contraparte)))
        .collect();
    // Favorecido só se alguma conta tem um: sem nenhum, era uma coluna inteira de "—".
    let com_favorecido = nomes.iter().any(|n| n != "—");
    let mut colunas = Vec::with_capacity(6);
    if com_favorecido {
        colunas.push(ColunaGrade::nova("Pessoa/Empresa").largura(180.0));
    }
    colunas.extend([
        ColunaGrade::nova("Referente a"),
        ColunaGrade::nova("Vencimento").largura(110.0),
        ColunaGrade::nova("Valor").largura(130.0).numero(),
        ColunaGrade::nova("Situação").largura(200.0),
    ]);
    if aprova {
        colunas.push(ColunaGrade::nova("").largura(190.0));
    }
    let hoje = Data::hoje(Fuso::BRASILIA);
    let mut decisao: Option<(Id, bool, String)> = None;
    let itens = &estado.aprovacoes.painel.itens;
    Grade::nova(colunas)
        .id_salt("financeiro-aprovacoes")
        .com_acoes()
        .mostrar(ui, itens.len(), |i, row| {
            let it = &itens[i];
            if com_favorecido {
                row.col(|ui| {
                    ui.add(Rotulo::interface(nomes[i].clone()));
                });
            }
            row.col(|ui| {
                ui.add(Rotulo::campo(if it.descricao.is_empty() {
                    "—".to_owned()
                } else {
                    it.descricao.clone()
                }));
            });
            row.col(|ui| {
                let r = Rotulo::campo(it.vencimento.formatar());
                ui.add(if it.vencimento < hoje {
                    r.cor(ui.cores().negativo)
                } else {
                    r
                });
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(it.valor));
            });
            row.col(|ui| {
                let etiqueta = match it.estado {
                    EstadoAprovacao::Pendente => Etiqueta::atencao("Aguardando aprovação"),
                    EstadoAprovacao::Aprovada => Etiqueta::positiva("Aprovada"),
                    EstadoAprovacao::Rejeitada => Etiqueta::negativa("Rejeitada"),
                };
                let r = ui.add(etiqueta);
                if !it.decidido_por.is_empty() {
                    let quem = if it.comentario.is_empty() {
                        format!("Por {}", it.decidido_por)
                    } else {
                        format!("Por {}: {}", it.decidido_por, it.comentario)
                    };
                    r.on_hover_text(quem);
                }
            });
            if aprova {
                row.col(|ui| {
                    let acoes: &[&str] = match it.estado {
                        EstadoAprovacao::Aprovada => &["Rejeitar"],
                        EstadoAprovacao::Rejeitada => &["Aprovar"],
                        EstadoAprovacao::Pendente => &["Aprovar", "Rejeitar"],
                    };
                    let perigosa = acoes.iter().position(|a| *a == "Rejeitar").unwrap_or(9);
                    if let Some(k) = cardeal_ui::molecules::AcoesLinha::novas(acoes)
                        .perigosa(perigosa)
                        .mostrar(ui)
                    {
                        decisao = Some((it.titulo, acoes[k] == "Aprovar", nomes[i].clone()));
                    }
                });
            }
        });

    match decisao {
        Some((titulo, true, _)) => {
            let r: Result<(), _> = motor.executar(
                sessao,
                "financeiro.decidir_pagamento.v1",
                &DecidirPagamento {
                    titulo,
                    aprovar: true,
                    comentario: String::new(),
                },
            );
            match r {
                Ok(()) => {
                    notificar(ui.ctx(), Notificacao::sucesso("Pagamento aprovado"));
                    recarregar = true;
                }
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
        Some((titulo, false, nome)) => {
            estado.aprovacoes.rejeitar = Some((titulo, nome, String::new()));
        }
        None => {}
    }

    // O motivo da rejeição.
    if estado.aprovacoes.rejeitar.is_some() {
        let mut confirmar = false;
        let fechar = Dialogo::nova("Rejeitar pagamento").largura(460.0).mostrar(
            ui.ctx(),
            &mut estado.aprovacoes,
            |ui, a| {
                if let Some((_, nome, motivo)) = &mut a.rejeitar {
                    ui.add(Rotulo::interface(format!(
                        "A conta de {nome} não será paga."
                    )));
                    ui.add_space(Espaco::E8);
                    ui.add(
                        Campo::novo("Por quê?", motivo)
                            .marcador("Fornecedor errado, valor a conferir…"),
                    );
                }
            },
            |ui, a| {
                confirmar = ui.add(Botao::destrutivo("Rejeitar")).clicked();
                if ui.add(Botao::secundario("Cancelar")).clicked() {
                    a.rejeitar = None;
                }
            },
        );
        if fechar {
            estado.aprovacoes.rejeitar = None;
        }
        if confirmar {
            if let Some((titulo, _, motivo)) = estado.aprovacoes.rejeitar.clone() {
                let r: Result<(), _> = motor.executar(
                    sessao,
                    "financeiro.decidir_pagamento.v1",
                    &DecidirPagamento {
                        titulo,
                        aprovar: false,
                        comentario: motivo,
                    },
                );
                match r {
                    Ok(()) => {
                        estado.aprovacoes.rejeitar = None;
                        notificar(ui.ctx(), Notificacao::sucesso("Pagamento rejeitado"));
                        recarregar = true;
                    }
                    Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
                }
            }
        }
    }

    if recarregar {
        estado.aprovacoes.carregar(motor, sessao);
    }
}
