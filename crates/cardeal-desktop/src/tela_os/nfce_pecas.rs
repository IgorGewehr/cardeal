//! Ordens de serviço › OS faturada › **NFC-e das peças**: as peças cobradas são mercadoria e saem
//! numa NFC-e (a mão de obra vai na NFS-e, ao lado). Emitir (com a forma de pagamento), a
//! situação na fila, o DANFCE, o reenvio da rejeitada e o cancelamento da autorizada.
//!
//! Faturar a OS já emite, quando a empresa ligou isso em Configurações › Fiscal
//! ([`emitir_ao_faturar`]); este painel é o "emitir depois" e o acompanhamento.

use cardeal_cliente::{Motor, Sessao};
use cardeal_fiscal::MeioPagamento as MeioFiscal;
use cardeal_kernel::Id;
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo};
use cardeal_ui::molecules::{dado, Campo, SeletorOpcao};
use cardeal_ui::organisms::{notificar, Notificacao};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_fiscal::nfce_os::{EmitirNfceDasPecasDaOs, NfceDasPecasDaOs};
use mod_fiscal::{CancelarNfce, DocumentoResumo, EstadoDocumento, ReenviarDocumento};
use mod_os::DetalheOrdem;

use crate::fiscal_fundo;

/// As formas de pagamento que a NFC-e aceita, na ordem do seletor.
const MEIOS: [(MeioFiscal, &str); 5] = [
    (MeioFiscal::Dinheiro, "Dinheiro"),
    (MeioFiscal::Pix, "Pix"),
    (MeioFiscal::CartaoCredito, "Cartão de crédito"),
    (MeioFiscal::CartaoDebito, "Cartão de débito"),
    (MeioFiscal::CreditoLoja, "A prazo (crediário)"),
];

/// A NFC-e das peças da OS aberta (relida quando a fila roda) e os formulários.
#[derive(Default)]
pub(super) struct NfceDasPecasAberta {
    ordem: Option<Id>,
    geracao: u64,
    doc: Option<DocumentoResumo>,
    /// A forma de pagamento escolhida para emitir.
    meio: Option<usize>,
    /// O formulário do cancelamento (a justificativa).
    cancelando: Option<String>,
}

impl NfceDasPecasAberta {
    fn atualizar(&mut self, motor: &Motor, sessao: &Sessao, ordem: Id) {
        let geracao = fiscal_fundo::geracao();
        if self.ordem == Some(ordem) && self.geracao == geracao {
            return;
        }
        if self.ordem != Some(ordem) {
            self.meio = None;
            self.cancelando = None;
        }
        self.ordem = Some(ordem);
        self.geracao = geracao;
        self.doc = motor
            .consultar(
                sessao,
                "fiscal.nfce_das_pecas_da_os.v1",
                &NfceDasPecasDaOs { ordem },
            )
            .ok()
            .flatten();
    }

    /// Força reler na próxima vez (depois de emitir pelo faturamento).
    pub(super) fn esquecer(&mut self) {
        self.ordem = None;
    }
}

/// A OS tem peça cobrada (a única coisa que vira NFC-e)?
pub(super) fn tem_peca_cobrada(detalhe: &DetalheOrdem) -> bool {
    detalhe
        .itens_peca
        .iter()
        .any(|i| !i.estornada && i.total_cobrado().e_positivo())
}

/// A empresa pediu a NFC-e das peças ao faturar a OS (Configurações › Fiscal)?
pub(super) fn emitir_ao_faturar(motor: &Motor, sessao: &Sessao) -> bool {
    sessao.concede("fiscal.emitir")
        && motor
            .consultar(
                sessao,
                "fiscal.configuracao_nfce.v1",
                &mod_fiscal::ConfiguracaoDaNfce,
            )
            .is_ok_and(|c| c.emitir_nas_os)
}

/// A forma de pagamento da NFC-e a partir do faturamento: o meio do "já recebido" (o cartão,
/// crédito ou débito conforme `debito`), ou crédito loja (`None`) quando ficou a prazo.
pub(super) fn meio_do_faturamento(
    pago: Option<mod_financeiro::MeioPagamento>,
    debito: bool,
) -> Option<MeioFiscal> {
    pago.map(|m| match m {
        mod_financeiro::MeioPagamento::Dinheiro => MeioFiscal::Dinheiro,
        mod_financeiro::MeioPagamento::Pix => MeioFiscal::Pix,
        mod_financeiro::MeioPagamento::Cartao if debito => MeioFiscal::CartaoDebito,
        mod_financeiro::MeioPagamento::Cartao => MeioFiscal::CartaoCredito,
    })
}

/// Emite a NFC-e das peças e põe a fila para rodar. Devolve a frase para a notificação.
pub(super) fn emitir(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    ordem: Id,
    meio: Option<MeioFiscal>,
) -> Result<String, String> {
    match motor.executar(
        sessao,
        "fiscal.emitir_nfce_das_pecas_da_os.v1",
        &EmitirNfceDasPecasDaOs { ordem, meio },
    ) {
        Ok(d) => {
            let d: DocumentoResumo = d;
            if d.estado == EstadoDocumento::Rejeitada {
                Err(format!(
                    "A NFC-e das peças não saiu: {}",
                    d.motivo.unwrap_or_else(|| "veja a OS".into())
                ))
            } else {
                fiscal_fundo::disparar(ctx, motor, sessao);
                Ok("NFC-e das peças na fila".to_owned())
            }
        }
        Err(e) => Err(format!("A NFC-e das peças não saiu: {}", e.mensagem)),
    }
}

/// A seção da NFC-e das peças na OS faturada.
pub(super) fn secao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut NfceDasPecasAberta,
    detalhe: &DetalheOrdem,
) {
    if !sessao.concede("fiscal.ver") || !tem_peca_cobrada(detalhe) {
        return;
    }
    let ordem = detalhe.ordem.id;
    estado.atualizar(motor, sessao, ordem);
    ui.add(Rotulo::titulo_secao("NFC-e das peças"));
    ui.add_space(Espaco::E8);
    let mut emitir_agora = false;
    let mut reenviar = None;
    let mut imprimir = None;
    let mut abrir_cancelamento = false;
    match estado.doc.clone() {
        None => {
            ui.add(
                Rotulo::apoio(
                    "As peças cobradas desta OS ainda não saíram em NFC-e. Escolha como o cliente \
                     pagou e emita.",
                )
                .quebravel(),
            );
            ui.add_space(Espaco::E8);
            if sessao.concede("fiscal.emitir") {
                SeletorOpcao::novo("Forma de pagamento", &mut estado.meio)
                    .opcoes(
                        MEIOS
                            .iter()
                            .enumerate()
                            .map(|(i, (_, r))| (i, (*r).to_owned())),
                    )
                    .mostrar(ui);
                ui.add_space(Espaco::E8);
                emitir_agora = ui
                    .add(
                        Botao::primario("Emitir NFC-e das peças").habilitado(estado.meio.is_some()),
                    )
                    .clicked();
            }
        }
        Some(d) => {
            let texto = format!("NFC-e {}-{}: {}", d.serie, d.numero, d.estado.rotulo());
            ui.add(
                match d.estado {
                    EstadoDocumento::Autorizada => Etiqueta::positiva(texto),
                    EstadoDocumento::Rejeitada | EstadoDocumento::Denegada => {
                        Etiqueta::negativa(texto)
                    }
                    EstadoDocumento::Cancelada | EstadoDocumento::Inutilizada => {
                        Etiqueta::neutra(texto)
                    }
                    _ => Etiqueta::atencao(texto),
                }
                .com_ponto(),
            );
            ui.add_space(Espaco::E8);
            if let Some(chave) = &d.chave {
                dado(ui, "Chave de acesso", chave);
            }
            if let Some(m) = &d.motivo {
                ui.add(Rotulo::apoio(m.clone()).quebravel());
            }
            if d.pedido.is_some() {
                ui.add(Etiqueta::atencao("Pedido na fila (cancelar/inutilizar)").com_ponto());
            }
            ui.add_space(Espaco::E8);
            ui.horizontal(|ui| {
                if matches!(
                    d.estado,
                    EstadoDocumento::Autorizada | EstadoDocumento::Contingencia
                ) && ui.add(Botao::secundario("Imprimir DANFCE")).clicked()
                {
                    imprimir = Some(d.id);
                }
                if d.estado == EstadoDocumento::Rejeitada
                    && !d.anulada
                    && sessao.concede("fiscal.emitir")
                    && ui.add(Botao::secundario("Emitir de novo")).clicked()
                {
                    reenviar = Some(d.id);
                }
                if d.estado == EstadoDocumento::Autorizada
                    && d.pedido.is_none()
                    && estado.cancelando.is_none()
                    && sessao.concede("fiscal.cancelar")
                    && ui.add(Botao::fantasma("Cancelar NFC-e")).clicked()
                {
                    abrir_cancelamento = true;
                }
            });
        }
    }
    if abrir_cancelamento {
        estado.cancelando = Some(String::new());
    }
    let mut confirmar = None;
    let mut desistir = false;
    if let (Some(justificativa), Some(d)) = (estado.cancelando.as_mut(), &estado.doc) {
        ui.add_space(Espaco::E8);
        ui.add(Campo::novo("Justificativa (de 15 a 255 caracteres)", justificativa).multilinha(2));
        let n = justificativa.trim().chars().count();
        ui.horizontal(|ui| {
            if ui
                .add(
                    Botao::destrutivo("Confirmar cancelamento").habilitado((15..=255).contains(&n)),
                )
                .clicked()
            {
                confirmar = Some(CancelarNfce {
                    documento: d.id,
                    justificativa: justificativa.trim().to_owned(),
                });
            }
            desistir = ui.add(Botao::fantasma("Desistir")).clicked();
        });
    }
    if desistir {
        estado.cancelando = None;
    }
    if let Some(cmd) = confirmar {
        match motor.executar(sessao, "fiscal.cancelar_nfce.v1", &cmd) {
            Ok(d) => {
                estado.doc = Some(d);
                estado.cancelando = None;
                fiscal_fundo::disparar(ui.ctx(), motor, sessao);
                notificar(
                    ui.ctx(),
                    Notificacao::sucesso("Cancelamento da NFC-e na fila"),
                );
            }
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
    if let Some(documento) = imprimir {
        if let Err(e) = crate::danfce::imprimir(motor, sessao, documento) {
            notificar(
                ui.ctx(),
                Notificacao::erro("Não deu para imprimir o DANFCE").detalhe(e),
            );
        }
    }
    if let Some(documento) = reenviar {
        match motor.executar(
            sessao,
            "fiscal.reenviar_documento.v1",
            &ReenviarDocumento { documento },
        ) {
            Ok(d) => {
                let d: DocumentoResumo = d;
                if d.estado == EstadoDocumento::Rejeitada {
                    notificar(
                        ui.ctx(),
                        Notificacao::aviso(d.motivo.clone().unwrap_or_else(|| "Não saiu".into())),
                    );
                } else {
                    fiscal_fundo::disparar(ui.ctx(), motor, sessao);
                    notificar(ui.ctx(), Notificacao::sucesso("NFC-e das peças na fila"));
                }
                estado.doc = Some(d);
            }
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
    if emitir_agora {
        let meio = estado.meio.map(|i| MEIOS[i].0);
        match emitir(ui.ctx(), motor, sessao, ordem, meio) {
            Ok(m) => notificar(ui.ctx(), Notificacao::sucesso(m)),
            Err(m) => notificar(ui.ctx(), Notificacao::aviso(m)),
        }
        estado.esquecer();
    }
}
