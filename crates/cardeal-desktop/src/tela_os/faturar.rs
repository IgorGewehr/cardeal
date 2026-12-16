//! Faturar a OS: à vista (já recebido) ou a prazo, pelo `EstadoPagamento` compartilhado.

use super::*;

/// Faturar uma OS — disponível desde a abertura (`Dlg::faturar`, botão no rodapé de
/// `dialogo_detalhe`). Quando há cobrança, pergunta a condição pelo
/// [`crate::pagamento::EstadoPagamento`]: à vista (meio + conta, já baixado) ou a prazo
/// (parcelas em aberto no financeiro).
pub(super) fn dialogo_faturar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaOs,
) {
    let Some(detalhe) = estado.detalhe.clone() else {
        estado.dlg = Dlg::Fechado;
        return;
    };
    let os = detalhe.ordem.clone();
    let enter =
        ctx.input(|i| i.key_pressed(egui::Key::Enter)) && !ctx.memory(|m| m.any_popup_open());
    let titulo = format!("Faturar OS #{} · {}", os.numero, equipamento_label(&os));
    let com_pecas =
        super::nfce_pecas::tem_peca_cobrada(&detalhe) && sessao.concede("fiscal.emitir");
    if estado.faturar_nfce.is_none() {
        estado.faturar_nfse = false;
        estado.faturar_oferece_nfse = super::nfse::pode_emitir_ao_faturar(motor, sessao, &detalhe);
        estado.faturar_nfce =
            Some(com_pecas && super::nfce_pecas::emitir_ao_faturar(motor, sessao));
        estado.faturar_debito = false;
    }

    let fechar = Dialogo::nova(titulo).largura(520.0).mostrar(
        ctx,
        estado,
        |ui, estado| {
            ui.horizontal(|ui| {
                ui.add(Rotulo::campo("Total a faturar"));
                ui.add(ValorDinheiro::novo(os.valor_total));
            });
            ui.add_space(Espaco::E12);
            if !os.valor_total.e_positivo() {
                ui.add(
                    Rotulo::interface(
                        "Serviço sem cobrança (garantia/cortesia) — faturar só fecha o \
                         ciclo, sem gerar título.",
                    )
                    .quebravel(),
                );
                return;
            }
            if let Dlg::Faturar(pagamento) = &mut estado.dlg {
                pagamento.mostrar(
                    ui,
                    motor,
                    sessao,
                    "faturar-os",
                    crate::pagamento::Prazo::Parcelado,
                );
            }
            if estado.faturar_oferece_nfse {
                ui.add_space(Espaco::E12);
                ui.add(Caixa::nova(
                    &mut estado.faturar_nfse,
                    "Emitir a NFS-e da mão de obra",
                ));
            }
            if com_pecas {
                ui.add_space(Espaco::E12);
                let mut nfce = estado.faturar_nfce.unwrap_or(false);
                ui.add(Caixa::nova(&mut nfce, "Emitir a NFC-e das peças cobradas"));
                estado.faturar_nfce = Some(nfce);
                let cartao = matches!(
                    &estado.dlg,
                    Dlg::Faturar(p) if !p.condicao.a_prazo
                        && p.condicao.meio == Some(MeioPagamento::Cartao)
                );
                if nfce && cartao {
                    ui.add_space(Espaco::E4);
                    if let Some(d) = Abas::nova(&[(false, "Crédito"), (true, "Débito")])
                        .selecionada(estado.faturar_debito)
                        .id_salt("faturar-cartao")
                        .mostrar(ui)
                    {
                        estado.faturar_debito = d;
                    }
                }
            }
        },
        |ui, estado| {
            if ui.add(Botao::primario("Faturar")).clicked() || enter {
                faturar_os(ui.ctx(), motor, sessao, estado, &os);
            }
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                estado.dlg = Dlg::Detalhe;
            }
        },
    );
    if fechar {
        estado.dlg = Dlg::Detalhe;
    }
    if !matches!(estado.dlg, Dlg::Faturar(_)) {
        estado.faturar_nfce = None;
    }
}

/// Executa `FaturarOrdemServico` com a condição escolhida em `Dlg::Faturar`.
pub(super) fn faturar_os(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaOs,
    os: &OrdemServico,
) {
    let hoje = Data::hoje(Fuso::BRASILIA);
    let (parcelas, primeiro_vencimento, intervalo_dias, pago_no_ato) =
        match (&estado.dlg, os.valor_total.e_positivo()) {
            (_, false) => (1, hoje, 0, None),
            (Dlg::Faturar(p), true) if p.condicao.a_prazo => match p.prazo_validado() {
                Ok((n, venc, intervalo)) => (n, venc, intervalo, None),
                Err(msg) => {
                    notificar(ctx, Notificacao::aviso(msg));
                    return;
                }
            },
            (Dlg::Faturar(p), true) => match p.meio_validado() {
                Ok(meio_pagamento) => (
                    1,
                    hoje,
                    0,
                    Some(PagamentoNoAto {
                        meio_pagamento,
                        conta_destino: p.conta_destino(),
                    }),
                ),
                Err(msg) => {
                    notificar(ctx, Notificacao::aviso(msg));
                    return;
                }
            },
            _ => return,
        };

    match motor.executar(
        sessao,
        "os.faturar_ordem_servico.v1",
        &FaturarOrdemServico {
            ordem_servico: os.id,
            parcelas,
            primeiro_vencimento,
            intervalo_dias,
            pago_no_ato,
        },
    ) {
        Ok(f) => {
            let f: OrdemServicoFaturada = f;
            // A OS sai da fila ativa ao faturar: leva a lista para "Faturadas" para ela não
            // parecer ter sumido (e o comprovante em PDF fica a um clique).
            estado.filtro_status = Some(FiltroStatusOs::Um(EstadoOs::Faturada));
            estado.recarregar_lista(motor, sessao);
            estado.abrir_detalhe(motor, sessao, os.id);
            estado.dlg = Dlg::Detalhe;
            let mut msg = if f.titulo_pago {
                "OS faturada e recebida".to_owned()
            } else if f.titulo.is_some() {
                format!(
                    "OS faturada — {} a receber no Financeiro",
                    cardeal_kernel::contagem(parcelas, "parcela", "parcelas")
                )
            } else {
                "OS faturada (sem cobrança)".to_owned()
            };
            let mut aviso = None;
            if estado.faturar_nfce == Some(true) {
                let meio = super::nfce_pecas::meio_do_faturamento(
                    pago_no_ato.map(|p| p.meio_pagamento),
                    estado.faturar_debito,
                );
                match super::nfce_pecas::emitir(ctx, motor, sessao, os.id, meio) {
                    Ok(m) => msg = format!("{msg} · {m}"),
                    Err(m) => aviso = Some(m),
                }
                estado.nfce_pecas.esquecer();
            }
            let mut aviso_nfse = None;
            if std::mem::take(&mut estado.faturar_nfse) {
                match super::nfse::emitir(ctx, motor, sessao, os.id) {
                    Ok(m) => msg = format!("{msg} · {m}"),
                    Err(m) => aviso_nfse = Some(m),
                }
                // Relê a NFS-e: o detalhe não pode continuar oferecendo "Emitir NFS-e".
                estado.nfse = Default::default();
            }
            estado.faturar_nfce = None;
            notificar(ctx, Notificacao::sucesso(msg));
            for m in aviso.into_iter().chain(aviso_nfse) {
                notificar(ctx, Notificacao::aviso(m));
            }
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}
