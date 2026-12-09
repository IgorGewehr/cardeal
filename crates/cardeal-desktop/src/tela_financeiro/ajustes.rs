//! Corrigir uma conta no diálogo da parcela: **editar** (vencimento e descrição em qualquer
//! origem; valor e categoria só na conta lançada pelo financeiro e sem baixa), **cancelar** a
//! conta lançada errado (sem baixa) e **excluir** a que já tem baixa (estorna e cancela) —
//! `financeiro.editar_titulo.v1`, `financeiro.cancelar_titulo.v1` e
//! `financeiro.excluir_titulo.v1`. Nada some do histórico: o Razão estorna.

use super::*;

/// As origens que o financeiro cancela (as outras se desfazem pela origem).
const ORIGENS_DO_FINANCEIRO: &[&str] = &["avulso", "financeiro_recorrencia"];

/// Os campos, como o usuário digita.
#[derive(Debug, Clone, Default)]
pub(super) struct FormAjuste {
    /// `true` depois de copiar os valores da parcela para o formulário.
    pub(super) carregado: bool,
    pub(super) vencimento: String,
    pub(super) valor: String,
    pub(super) descricao: String,
    pub(super) categoria: Option<Id>,
    pub(super) motivo: String,
    /// `true` = a confirmação da edição está aberta.
    pub(super) confirmar_edicao: bool,
    /// `true` = a confirmação do cancelamento está aberta.
    pub(super) confirmar_cancelamento: bool,
    /// `true` = a confirmação da exclusão está aberta.
    pub(super) confirmar_exclusao: bool,
    /// `true` = a confirmação do desfaturamento da OS (a exclusão da conta da OS) está aberta.
    pub(super) confirmar_desfaturar: bool,
    /// A seção a abrir no primeiro quadro — quem veio pelo "Editar"/"Excluir" da linha da
    /// lista cai direto nela. Consumido ao desenhar: depois, o usuário abre e fecha.
    pub(super) abrir: Option<SecaoAjuste>,
    /// Aberto pelo "Editar" da linha: o diálogo mostra só editar e excluir (sem a baixa).
    pub(super) so_ajuste: bool,
}

/// As seções do diálogo da parcela que a lista abre direto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SecaoAjuste {
    /// "Editar esta conta".
    Editar,
    /// "Cancelar esta conta" (onde também fica o excluir).
    Cancelar,
}

/// A linha da lista mostra "Editar": a seção de edição existe para esta parcela.
pub(super) fn aceita_edicao(sessao: &Sessao, p: &ItemTituloEmAberto) -> bool {
    p.estado.aceita_baixa() && sessao.concede("financeiro.titulo.editar")
}

/// A conta veio do financeiro e o usuário pode cancelá-la (sem baixa) ou excluí-la (com
/// baixa). As que vêm de outro módulo se desfazem na origem. (A lista não mostra mais
/// "Excluir" na linha — fica no diálogo —, a regra segue coberta pelos testes.)
#[cfg(test)]
pub(super) fn aceita_exclusao(sessao: &Sessao, p: &ItemTituloEmAberto) -> bool {
    if !ORIGENS_DO_FINANCEIRO.contains(&p.origem_modulo.as_str())
        || !sessao.concede("financeiro.titulo.cancelar")
    {
        return false;
    }
    match p.estado {
        EstadoParcela::Aberta if !p.valor_baixado.e_positivo() => true,
        EstadoParcela::Aberta | EstadoParcela::Parcial | EstadoParcela::Quitada => {
            sessao.concede("financeiro.titulo.excluir")
        }
        _ => false,
    }
}

impl FormAjuste {
    fn carregar(&mut self, p: &ItemTituloEmAberto) {
        if self.carregado {
            return;
        }
        self.carregado = true;
        self.vencimento = p.vencimento.to_string();
        self.valor = p.valor_original.formatar();
        self.descricao = p.descricao.clone().unwrap_or_default();
        self.categoria = p.categoria;
    }
}

/// O valor e a categoria mexem no Razão: só na conta do financeiro, sem nenhuma baixa.
fn edita_valores(p: &ItemTituloEmAberto) -> bool {
    do_financeiro(p) && p.estado == EstadoParcela::Aberta && !p.valor_baixado.e_positivo()
}

/// A conta lançada pelo próprio financeiro (as outras se desfazem pela origem).
fn do_financeiro(p: &ItemTituloEmAberto) -> bool {
    ORIGENS_DO_FINANCEIRO.contains(&p.origem_modulo.as_str())
}

/// A conta de outra origem (OS, venda, compra) só diminui de valor: a diferença vira desconto.
fn abate_valor(p: &ItemTituloEmAberto) -> bool {
    !do_financeiro(p) && p.estado.aceita_baixa()
}

/// De onde veio a conta, para dizer onde desfazê-la.
fn origem_por_extenso(origem: &str) -> &'static str {
    match origem {
        "compras" => "de uma nota de compra (desfaça pela entrada da nota)",
        "vendas" => "de uma venda (desfaça pela devolução da venda)",
        "pdv" => "do PDV (desfaça pelo estorno da venda, F11)",
        "os" | "os_peca" => "de uma ordem de serviço (desfaça pelo desfaturamento da OS)",
        "financeiro" => "de uma renegociação",
        _ => "de outro módulo",
    }
}

/// De onde veio a conta, sem o "desfaça por…".
fn origem_curta(origem: &str) -> &'static str {
    match origem {
        "compras" => "de uma nota de compra",
        "vendas" => "de uma venda",
        "pdv" => "do PDV",
        "os" | "os_peca" => "de uma ordem de serviço",
        "financeiro" => "de uma renegociação",
        _ => "de outro módulo",
    }
}

/// As seções recolhidas "Alterar vencimento" e "Cancelar esta conta".
pub(super) fn secoes_ajuste(
    ui: &mut egui::Ui,
    sessao: &Sessao,
    form: &mut FormAjuste,
    categorias: &[CategoriaFinanceira],
    p: &ItemTituloEmAberto,
) {
    form.carregar(p);
    let abrir = form.abrir.take();
    if aceita_edicao(sessao, p) {
        ui.add_space(Espaco::E16);
        SecaoExpansivel::nova("Editar esta conta")
            .forcar_aberta(abrir == Some(SecaoAjuste::Editar))
            .mostrar(ui, |ui| {
                let valores = edita_valores(p);
                ui.columns(2, |c| {
                    c[0].add(
                        Campo::novo("Vencimento", &mut form.vencimento).mascara(Mascara::Data),
                    );
                    if valores || abate_valor(p) {
                        c[1].add(Campo::novo("Valor desta parcela", &mut form.valor));
                    } else {
                        cardeal_ui::molecules::Dado::novo(
                            "Valor desta parcela",
                            p.valor_original.formatar_com_simbolo(),
                        )
                        .mostrar(&mut c[1]);
                    }
                });
                ui.add_space(Espaco::E8);
                ui.columns(2, |c| {
                    c[0].add(Campo::novo("Descrição", &mut form.descricao));
                    if valores {
                        let a_receber = p.especie == EspecieTitulo::Receber;
                        let cats: Vec<(Id, String)> = categorias
                            .iter()
                            .filter(|c| {
                                c.especie
                                    .is_none_or(|e| (e == EspecieTitulo::Receber) == a_receber)
                            })
                            .map(|c| (c.id, c.nome.clone()))
                            .collect();
                        SeletorOpcao::novo("Categoria", &mut form.categoria)
                            .opcoes(cats)
                            .placeholder("Sem categoria")
                            .mostrar(&mut c[1]);
                    }
                });
                if !valores {
                    ui.add_space(Espaco::E8);
                    ui.add(
                    Rotulo::apoio(
                        if abate_valor(p) {
                            format!(
                                "Esta conta veio {}. O valor aqui só diminui (o que foi combinado): \
                                 a diferença entra como desconto concedido e aparece no histórico \
                                 abaixo, onde também se estorna.",
                                origem_curta(&p.origem_modulo)
                            )
                        } else if do_financeiro(p) {
                            "O valor e a categoria só mudam enquanto a conta não tem pagamento nem \
                         recebimento — estorne a baixa no histórico abaixo para mudá-los."
                                .to_owned()
                        } else {
                            format!(
                                "Esta conta veio {}: aqui mudam o vencimento e a descrição.",
                                origem_por_extenso(&p.origem_modulo)
                            )
                        },
                    )
                    .quebravel(),
                );
                }
                ui.add_space(Espaco::E8);
                if ui.add(Botao::secundario("Salvar alterações")).clicked() {
                    form.confirmar_edicao = true;
                }
            });
    }
    if !sessao.concede("financeiro.titulo.cancelar")
        || matches!(
            p.estado,
            EstadoParcela::Cancelada | EstadoParcela::Renegociada
        )
    {
        return;
    }
    ui.add_space(Espaco::E16);
    SecaoExpansivel::nova("Excluir esta conta")
        .forcar_aberta(abrir == Some(SecaoAjuste::Cancelar))
        .mostrar(ui, |ui| {
            if p.origem_modulo == "os" && p.origem_id.is_some() {
                ui.add(
                    Rotulo::interface(
                        "Esta conta veio de uma ordem de serviço. Excluí-la é desfaturar a OS: \
                         os recebimentos são estornados, a receita e o custo das peças voltam e \
                         a OS fica como Concluída, pronta para faturar de novo.",
                    )
                    .quebravel(),
                );
                ui.add_space(Espaco::E8);
                if ui.add(Botao::destrutivo("Desfaturar a OS")).clicked() {
                    form.confirmar_desfaturar = true;
                }
                return;
            }
            if !ORIGENS_DO_FINANCEIRO.contains(&p.origem_modulo.as_str()) {
                ui.add(
                    Rotulo::interface(format!(
                        "Esta conta veio {}: cancelá-la só no financeiro deixaria o estoque e a \
                     contabilidade desencontrados.",
                        origem_por_extenso(&p.origem_modulo)
                    ))
                    .quebravel()
                    .cor(ui.cores().texto_medio),
                );
                return;
            }
            if p.estado != EstadoParcela::Aberta || p.valor_baixado.e_positivo() {
                if !sessao.concede("financeiro.titulo.excluir") {
                    ui.add(
                    Rotulo::interface(
                        "Esta conta já tem baixa. Estorne as baixas no histórico abaixo antes de \
                         cancelar — um recebimento ou pagamento de verdade não se desfaz sozinho.",
                    )
                    .quebravel()
                    .cor(ui.cores().texto_medio),
                );
                    return;
                }
                ui.add(
                    Rotulo::interface(
                        "Esta conta já tem pagamento ou recebimento. Excluir estorna as baixas (o \
                     dinheiro volta para a conta de onde saiu ou sai da que entrou) e cancela a \
                     conta inteira. Nada é apagado: fica no histórico como cancelada.",
                    )
                    .quebravel(),
                );
                ui.add_space(Espaco::E8);
                if ui.add(Botao::destrutivo("Excluir conta")).clicked() {
                    form.confirmar_exclusao = true;
                }
                return;
            }
            ui.add(
            Rotulo::interface(
                "Cancela a conta inteira (todas as parcelas): o lançamento é estornado e nada é \
                 apagado — fica no histórico como cancelada.",
            )
            .quebravel(),
        );
            ui.add_space(Espaco::E8);
            ui.add(Campo::novo("Motivo", &mut form.motivo).marcador("Lançada em duplicidade"));
            ui.add_space(Espaco::E8);
            if ui.add(Botao::destrutivo("Cancelar conta")).clicked() {
                form.confirmar_cancelamento = true;
            }
        });
}

/// As confirmações e a execução — chamada depois do diálogo da parcela, para desenhar por cima.
pub(super) fn confirmar_ajustes(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    p: &ItemTituloEmAberto,
) {
    let Dlg::Baixar { ajuste, .. } = &mut estado.dlg else {
        return;
    };
    if ajuste.confirmar_edicao {
        confirmar_edicao(ctx, motor, sessao, estado, p);
        return;
    }
    if ajuste.confirmar_exclusao {
        confirmar_exclusao(ctx, motor, sessao, estado, p);
        return;
    }
    if ajuste.confirmar_desfaturar {
        confirmar_desfaturar(ctx, motor, sessao, estado, p);
        return;
    }
    if !ajuste.confirmar_cancelamento {
        return;
    }
    let motivo = ajuste.motivo.trim().to_owned();
    if motivo.chars().count() < 10 {
        notificar(
            ctx,
            Notificacao::aviso("Explique o motivo do cancelamento (ao menos 10 caracteres)."),
        );
        ajuste.confirmar_cancelamento = false;
        return;
    }
    let resposta = cardeal_ui::organisms::dialogo_confirmacao(
        ctx,
        "Cancelar conta",
        "A conta inteira (todas as parcelas) é cancelada e o lançamento estornado. Não dá para \
         desfazer: se precisar, lance de novo.",
        "Cancelar conta",
    );
    if resposta.confirmado {
        let r: Result<mod_financeiro::TituloFoiCancelado, _> = motor.executar(
            sessao,
            "financeiro.cancelar_titulo.v1",
            &mod_financeiro::CancelarTitulo {
                titulo: p.titulo,
                motivo,
            },
        );
        match r {
            Ok(c) => {
                estado.dlg = Dlg::Fechado;
                estado.carregar(motor, sessao);
                notificar(
                    ctx,
                    Notificacao::sucesso(format!(
                        "Conta de {} cancelada ({})",
                        c.valor.formatar_com_simbolo(),
                        cardeal_kernel::contagem(c.parcelas, "parcela", "parcelas")
                    )),
                );
                return;
            }
            Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
        }
    }
    if resposta.fechar || resposta.confirmado {
        if let Dlg::Baixar { ajuste, .. } = &mut estado.dlg {
            ajuste.confirmar_cancelamento = false;
        }
    }
}

/// Confere o que foi digitado e manda a edição.
fn confirmar_edicao(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    p: &ItemTituloEmAberto,
) {
    let Dlg::Baixar { ajuste, .. } = &mut estado.dlg else {
        return;
    };
    ajuste.confirmar_edicao = false;
    let Ok(vencimento) = ajuste.vencimento.parse::<Data>() else {
        notificar(
            ctx,
            Notificacao::aviso("Informe o vencimento (dd/mm/aaaa)."),
        );
        return;
    };
    let (valor, categoria) = if edita_valores(p) || abate_valor(p) {
        let Ok(valor) = ajuste.valor.trim().parse::<Dinheiro>() else {
            notificar(
                ctx,
                Notificacao::aviso("Valor inválido — use o formato 150,00"),
            );
            return;
        };
        if abate_valor(p) {
            (valor, p.categoria)
        } else {
            (valor, ajuste.categoria)
        }
    } else {
        (p.valor_original, p.categoria)
    };
    let r: Result<(), _> = motor.executar(
        sessao,
        "financeiro.editar_titulo.v1",
        &mod_financeiro::EditarTitulo {
            parcela: p.parcela,
            vencimento,
            valor,
            contraparte: p.contraparte,
            categoria,
            observacao: Some(ajuste.descricao.clone()),
        },
    );
    match r {
        Ok(()) => {
            estado.dlg = Dlg::Fechado;
            estado.carregar(motor, sessao);
            let texto = if abate_valor(p) && valor < p.valor_original {
                format!(
                    "Conta atualizada: {} de desconto, ficam {} em aberto",
                    (p.valor_original - valor).formatar_com_simbolo(),
                    (valor - p.valor_baixado).formatar_com_simbolo()
                )
            } else {
                "Conta atualizada".to_owned()
            };
            notificar(ctx, Notificacao::sucesso(texto));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

/// Pede confirmação e exclui a conta (estorna as baixas e cancela).
fn confirmar_exclusao(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    p: &ItemTituloEmAberto,
) {
    let resposta = cardeal_ui::organisms::dialogo_confirmacao(
        ctx,
        "Excluir conta",
        "Os pagamentos e recebimentos desta conta são estornados e a conta inteira (todas as \
         parcelas) é cancelada. Não dá para desfazer: se precisar, lance de novo.",
        "Excluir conta",
    );
    if resposta.confirmado {
        let r: Result<mod_financeiro::TituloExcluido, _> = motor.executar(
            sessao,
            "financeiro.excluir_titulo.v1",
            &mod_financeiro::ExcluirTitulo { titulo: p.titulo },
        );
        match r {
            Ok(x) => {
                estado.dlg = Dlg::Fechado;
                estado.carregar(motor, sessao);
                notificar(
                    ctx,
                    Notificacao::sucesso(format!(
                        "Conta excluída ({}, {})",
                        cardeal_kernel::contagem(
                            x.baixas_estornadas,
                            "baixa estornada",
                            "baixas estornadas"
                        ),
                        x.valor_estornado.formatar_com_simbolo()
                    )),
                );
                return;
            }
            Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
        }
    }
    if resposta.fechar || resposta.confirmado {
        if let Dlg::Baixar { ajuste, .. } = &mut estado.dlg {
            ajuste.confirmar_exclusao = false;
        }
    }
}

/// Pede confirmação e desfatura a OS de onde a conta veio (a exclusão da conta da OS).
fn confirmar_desfaturar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    p: &ItemTituloEmAberto,
) {
    let resposta = cardeal_ui::organisms::dialogo_confirmacao(
        ctx,
        "Desfaturar a OS",
        "Os recebimentos desta conta são estornados, a conta é cancelada e a OS volta para \
         Concluída. Para cobrar de novo, fature a OS outra vez.",
        "Desfaturar",
    );
    if resposta.confirmado {
        if let Some(os) = p.origem_id {
            let r: Result<mod_os::OrdemServicoDesfaturada, _> = motor.executar(
                sessao,
                "os.desfaturar_ordem_servico.v1",
                &mod_os::DesfaturarOrdemServico { ordem_servico: os },
            );
            match r {
                Ok(_) => {
                    estado.dlg = Dlg::Fechado;
                    estado.carregar(motor, sessao);
                    notificar(ctx, Notificacao::sucesso("OS desfaturada e conta excluída"));
                    return;
                }
                Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
            }
        }
    }
    if resposta.fechar || resposta.confirmado {
        if let Dlg::Baixar { ajuste, .. } = &mut estado.dlg {
            ajuste.confirmar_desfaturar = false;
        }
    }
}
