//! Compras › nota de entrada › **Manifestação na SEFAZ**: dizer à SEFAZ o que aconteceu com a
//! NF-e emitida contra o CNPJ da empresa (`mod_compras::manifestacao`) — confirmar que a
//! mercadoria chegou, desconhecer a nota (compra que a empresa não fez) ou registrar que a
//! operação não se realizou. O pedido grava na hora e vai à SEFAZ em segundo plano
//! (`compras_fundo::enviar_manifestacoes`); a situação aparece aqui quando ela responde.

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Data, Fuso};
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo, Tom};
use cardeal_ui::molecules::Campo;
use cardeal_ui::organisms::{notificar, Notificacao, Painel};
use cardeal_ui::tokens::{Espaco, TemaUi};
use eframe::egui;
use mod_compras::{
    EstadoManifestacao, ManifestacaoConclusiva, ManifestacoesDaNota, ManifestarNota,
    SituacaoDaManifestacao, PRAZO_DA_MANIFESTACAO_DIAS,
};

/// A manifestação da nota aberta.
#[derive(Default)]
pub(super) struct EstadoManifestacaoDaNota {
    /// A chave carregada e a rodada de envio em que foi lida.
    lida: Option<(String, u64)>,
    lista: Vec<SituacaoDaManifestacao>,
    /// O tipo escolhido, esperando o "sim" (desconhecer e não realizada não se desfazem).
    confirmar: Option<ManifestacaoConclusiva>,
    justificativa: String,
}

impl EstadoManifestacaoDaNota {
    fn atualizar(&mut self, motor: &Motor, sessao: &Sessao, chave: &str) {
        let geracao = crate::compras_fundo::geracao_das_manifestacoes();
        if self
            .lida
            .as_ref()
            .is_some_and(|(c, g)| c == chave && *g == geracao)
        {
            return;
        }
        if self.lida.as_ref().is_none_or(|(c, _)| c != chave) {
            self.confirmar = None;
            self.justificativa.clear();
        }
        self.lida = Some((chave.to_owned(), geracao));
        self.lista = motor
            .consultar(
                sessao,
                "compras.manifestacoes_da_nota.v1",
                &ManifestacoesDaNota {
                    chave: chave.to_owned(),
                },
            )
            .unwrap_or_default();
    }
}

/// Pede a manifestação e dispara o envio. `true` se o pedido foi gravado.
pub(super) fn pedir(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    chave: &str,
    tipo: ManifestacaoConclusiva,
    justificativa: Option<String>,
) -> bool {
    match motor.executar(
        sessao,
        "compras.manifestar_nota.v1",
        &ManifestarNota {
            chave: chave.to_owned(),
            tipo,
            justificativa,
        },
    ) {
        Ok(()) => {
            crate::compras_fundo::enviar_manifestacoes(ctx, motor, sessao);
            notificar(
                ctx,
                Notificacao::sucesso(format!("{} enviada à SEFAZ", tipo.rotulo()))
                    .detalhe("A resposta aparece na nota em instantes."),
            );
            true
        }
        Err(e) => {
            notificar(ctx, Notificacao::erro(e.mensagem));
            false
        }
    }
}

fn etiqueta(s: &SituacaoDaManifestacao) -> Etiqueta {
    match s.estado {
        EstadoManifestacao::Pendente => Etiqueta::atencao("enviando à SEFAZ"),
        EstadoManifestacao::Registrada => Etiqueta::positiva("registrada"),
        EstadoManifestacao::Recusada => Etiqueta::negativa("recusada"),
    }
}

/// O bloco na nota (só NF-e: a chave com modelo 55).
pub(super) fn secao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoManifestacaoDaNota,
    chave: &str,
    emissao: Data,
) {
    if chave.len() != 44 || &chave[20..22] != "55" {
        return;
    }
    estado.atualizar(motor, sessao, chave);
    let pode = sessao.concede("compras.nota.manifestar");
    let registrada = |t| {
        estado
            .lista
            .iter()
            .any(|s| s.tipo == t && s.estado == EstadoManifestacao::Registrada)
    };
    let conclusiva = estado
        .lista
        .iter()
        .find(|s| s.estado == EstadoManifestacao::Registrada);
    let prazo = emissao.mais_dias(PRAZO_DA_MANIFESTACAO_DIAS);
    let hoje = Data::hoje(Fuso::BRASILIA);
    ui.add(Rotulo::titulo_secao("Manifestação na SEFAZ"));
    ui.add_space(Espaco::E4);
    ui.add(
        Rotulo::apoio(match conclusiva {
            Some(_) => "A empresa já disse à SEFAZ o que houve com esta nota.".to_owned(),
            None if hoje > prazo => format!(
                "O prazo da SEFAZ (180 dias da emissão) terminou em {}.",
                prazo.formatar()
            ),
            None => format!(
                "Diga à SEFAZ o que aconteceu com esta nota: a confirmação encerra a compra; o \
                 desconhecimento protege a empresa de nota emitida contra o CNPJ sem compra. \
                 Prazo: até {}.",
                prazo.formatar()
            ),
        })
        .quebravel(),
    );
    ui.add_space(Espaco::E8);
    for s in &estado.lista {
        ui.horizontal_wrapped(|ui| {
            ui.add(Rotulo::interface(s.tipo.rotulo()));
            ui.add(etiqueta(s));
            let quando = s.registrada_em.unwrap_or(s.pedida_em);
            ui.add(Rotulo::apoio(quando.formatar(Fuso::BRASILIA)));
            if let Some(p) = &s.protocolo {
                ui.add(Rotulo::apoio(format!("protocolo {p}")));
            }
        });
        if let Some(m) = &s.motivo {
            ui.add(Rotulo::campo(m.clone()).quebravel().cor(
                if s.estado == EstadoManifestacao::Recusada {
                    ui.cores().negativo
                } else {
                    ui.cores().texto_medio
                },
            ));
        }
        ui.add_space(Espaco::E4);
    }
    if !pode || conclusiva.is_some() {
        return;
    }
    let pendente = estado
        .lista
        .iter()
        .any(|s| s.estado == EstadoManifestacao::Pendente);
    if pendente {
        ui.add(Rotulo::apoio(
            if crate::compras_fundo::enviando_manifestacoes() {
                "Enviando à SEFAZ…"
            } else {
                "Na fila: vai à SEFAZ assim que ela responder."
            },
        ));
        return;
    }
    let mut pedido: Option<(ManifestacaoConclusiva, Option<String>)> = None;
    match estado.confirmar {
        None => {
            ui.horizontal_wrapped(|ui| {
                if !registrada(ManifestacaoConclusiva::Confirmacao)
                    && ui
                        .add(Botao::primario("Confirmar: a mercadoria chegou").pequeno())
                        .clicked()
                {
                    pedido = Some((ManifestacaoConclusiva::Confirmacao, None));
                }
                if ui
                    .add(Botao::secundario("Não reconheço esta nota…").pequeno())
                    .clicked()
                {
                    estado.confirmar = Some(ManifestacaoConclusiva::Desconhecimento);
                }
                if ui
                    .add(Botao::fantasma("A operação não se realizou…").pequeno())
                    .clicked()
                {
                    estado.confirmar = Some(ManifestacaoConclusiva::NaoRealizada);
                }
            });
        }
        Some(tipo) => {
            let mut cancelar = false;
            Painel::novo()
                .realce(Tom::Atencao)
                .titulo(tipo.rotulo())
                .mostrar(ui, |ui| {
                    ui.add(
                        Rotulo::interface(match tipo {
                            ManifestacaoConclusiva::Desconhecimento => {
                                "A empresa diz à SEFAZ que não fez esta compra. Use quando a \
                                 nota foi emitida contra o CNPJ sem pedido — não dá para \
                                 voltar atrás."
                            }
                            _ => {
                                "A compra existiu mas não se concretizou (mercadoria recusada na \
                                 entrega, devolvida sem entrar). Diga o porquê — não dá para \
                                 voltar atrás."
                            }
                        })
                        .quebravel(),
                    );
                    if tipo == ManifestacaoConclusiva::NaoRealizada {
                        ui.add_space(Espaco::E8);
                        ui.add(
                            Campo::novo("Por quê (15 a 255 caracteres)", &mut estado.justificativa)
                                .marcador("Ex.: mercadoria recusada na entrega por avaria"),
                        );
                    }
                    ui.add_space(Espaco::E8);
                    ui.horizontal(|ui| {
                        let n = estado.justificativa.trim().chars().count();
                        let ok =
                            tipo != ManifestacaoConclusiva::NaoRealizada || (15..=255).contains(&n);
                        if ui
                            .add(Botao::destrutivo("Enviar à SEFAZ").habilitado(ok))
                            .clicked()
                        {
                            pedido = Some((
                                tipo,
                                (tipo == ManifestacaoConclusiva::NaoRealizada)
                                    .then(|| estado.justificativa.trim().to_owned()),
                            ));
                        }
                        if ui.add(Botao::secundario("Cancelar")).clicked() {
                            cancelar = true;
                        }
                    });
                });
            if cancelar {
                estado.confirmar = None;
            }
        }
    }
    if let Some((tipo, j)) = pedido {
        if pedir(ui.ctx(), motor, sessao, chave, tipo, j) {
            estado.confirmar = None;
            estado.justificativa.clear();
            estado.lida = None;
        }
    }
}
