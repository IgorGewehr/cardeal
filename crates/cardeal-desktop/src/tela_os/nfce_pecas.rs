//! Ordens de serviço › OS faturada › **Nota das peças**: as peças cobradas são mercadoria e saem
//! numa NFC-e — ou, para cliente empresa que pede nota com destinatário, numa NF-e (modelo 55,
//! 2026-11-30). A mão de obra vai na NFS-e, ao lado. Uma exclui a outra. Emitir, a situação na
//! fila, o DANFCE/DANFE, o reenvio da rejeitada e o cancelamento da autorizada.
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
use mod_fiscal::nfce_os::{
    EmitirNfceDasPecasDaOs, EmitirNfeDasPecasDaOs, NfceDasPecasDaOs, NfeDasPecasDaOs,
};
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
    /// A forma de pagamento escolhida para emitir (NFC-e).
    meio: Option<usize>,
    /// O tipo de nota escolhido para emitir (`true` = NF-e).
    nfe: Option<bool>,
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
            self.nfe = None;
            self.cancelando = None;
        }
        self.ordem = Some(ordem);
        self.geracao = geracao;
        // A NF-e, se há e não foi anulada; senão a NFC-e (uma exclui a outra).
        let nfe: Option<DocumentoResumo> = motor
            .consultar(
                sessao,
                "fiscal.nfe_das_pecas_da_os.v1",
                &NfeDasPecasDaOs { ordem },
            )
            .ok()
            .flatten()
            .filter(|d: &DocumentoResumo| !d.anulada);
        self.doc = nfe.or_else(|| {
            motor
                .consultar(
                    sessao,
                    "fiscal.nfce_das_pecas_da_os.v1",
                    &NfceDasPecasDaOs { ordem },
                )
                .ok()
                .flatten()
        });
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

/// Emite a NF-e das peças (cliente empresa) e põe a fila para rodar.
fn emitir_nfe(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    ordem: Id,
) -> Result<String, String> {
    match motor.executar(
        sessao,
        "fiscal.emitir_nfe_das_pecas_da_os.v1",
        &EmitirNfeDasPecasDaOs { ordem },
    ) {
        Ok(d) => {
            let d: DocumentoResumo = d;
            if d.estado == EstadoDocumento::Rejeitada {
                Err(format!(
                    "A NF-e das peças não saiu: {} — corrija o cadastro e use \"Emitir de novo\"",
                    d.motivo.unwrap_or_else(|| "veja a OS".into())
                ))
            } else {
                fiscal_fundo::disparar(ctx, motor, sessao);
                Ok("NF-e das peças na fila".to_owned())
            }
        }
        Err(e) => Err(format!("A NF-e das peças não saiu: {}", e.mensagem)),
    }
}

const fn nome_do_modelo(d: &DocumentoResumo) -> &'static str {
    match d.modelo {
        mod_fiscal::ModeloFiscal::Nfe => "NF-e",
        _ => "NFC-e",
    }
}

/// A seção da nota das peças na OS faturada.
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
    ui.add(Rotulo::titulo_secao("Nota das peças"));
    ui.add_space(Espaco::E8);
    let mut emitir_agora = false;
    let mut reenviar = None;
    let mut imprimir = None;
    let mut abrir_cancelamento = false;
    match estado.doc.clone() {
        None => {
            ui.add(
                Rotulo::apoio(
                    "As peças cobradas desta OS ainda não saíram em nota. Para consumidor, NFC-e \
                     (escolha como pagou); para empresa que pede nota com endereço, NF-e.",
                )
                .quebravel(),
            );
            ui.add_space(Espaco::E8);
            if sessao.concede("fiscal.emitir") {
                if estado.nfe.is_none() {
                    estado.nfe = Some(false);
                }
                let nfe = estado.nfe == Some(true);
                ui.columns(2, |c| {
                    SeletorOpcao::novo("Tipo de nota", &mut estado.nfe)
                        .opcao(false, "NFC-e (consumidor)")
                        .opcao(true, "NF-e (empresa, com endereço)")
                        .mostrar(&mut c[0]);
                    if !nfe {
                        SeletorOpcao::novo("Forma de pagamento", &mut estado.meio)
                            .opcoes(
                                MEIOS
                                    .iter()
                                    .enumerate()
                                    .map(|(i, (_, r))| (i, (*r).to_owned())),
                            )
                            .mostrar(&mut c[1]);
                    }
                });
                ui.add_space(Espaco::E8);
                emitir_agora = ui
                    .add(
                        Botao::primario(if nfe {
                            "Emitir NF-e das peças"
                        } else {
                            "Emitir NFC-e das peças"
                        })
                        .habilitado(nfe || estado.meio.is_some()),
                    )
                    .clicked();
            }
        }
        Some(d) => {
            let texto = format!(
                "{} {}-{}: {}",
                nome_do_modelo(&d),
                d.serie,
                d.numero,
                d.estado.rotulo()
            );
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
                ) && ui
                    .add(Botao::secundario(
                        if d.modelo == mod_fiscal::ModeloFiscal::Nfe {
                            "Imprimir DANFE"
                        } else {
                            "Imprimir DANFCE"
                        },
                    ))
                    .clicked()
                {
                    imprimir = Some((d.id, d.modelo));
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
                    && ui
                        .add(Botao::fantasma(format!("Cancelar {}", nome_do_modelo(&d))))
                        .clicked()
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
                notificar(ui.ctx(), Notificacao::sucesso("Cancelamento na fila"));
            }
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
    if let Some((documento, modelo)) = imprimir {
        let r = if modelo == mod_fiscal::ModeloFiscal::Nfe {
            crate::danfe::imprimir(motor, sessao, documento).map(|_| ())
        } else {
            crate::danfce::imprimir(motor, sessao, documento).map(|_| ())
        };
        if let Err(e) = r {
            notificar(
                ui.ctx(),
                Notificacao::erro("Não deu para imprimir a nota").detalhe(e),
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
                    notificar(ui.ctx(), Notificacao::sucesso("Nota das peças na fila"));
                }
                estado.doc = Some(d);
            }
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
    if emitir_agora {
        let meio = estado.meio.map(|i| MEIOS[i].0);
        let r = if estado.nfe == Some(true) {
            emitir_nfe(ui.ctx(), motor, sessao, ordem)
        } else {
            emitir(ui.ctx(), motor, sessao, ordem, meio)
        };
        match r {
            Ok(m) => notificar(ui.ctx(), Notificacao::sucesso(m)),
            Err(m) => notificar(ui.ctx(), Notificacao::aviso(m)),
        }
        estado.esquecer();
    }
}
