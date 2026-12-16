//! Ordens de serviço › OS faturada › **NFS-e**: emitir a nota da mão de obra, a situação dela
//! na fila e, rejeitada, o que corrigir (e emitir de novo, no mesmo número); autorizada, o número,
//! a chave e o cancelamento (motivo e justificativa), que vai pela fila.

use cardeal_cliente::{Motor, Sessao};
use cardeal_fiscal::MotivoCancelamentoNfse;
use cardeal_kernel::Id;
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo};
use cardeal_ui::molecules::{dado, Campo, SeletorOpcao};
use cardeal_ui::organisms::{notificar, Notificacao};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_fiscal::nfse::{
    CancelarNfse, EmitirNfseDaOs, EstadoNfse, NfseDaOs, NfseResumo, XmlDaNfse, JUSTIFICATIVA_MINIMA,
};

use crate::fiscal_fundo;

const MOTIVOS: [MotivoCancelamentoNfse; 4] = [
    MotivoCancelamentoNfse::ErroNaEmissao,
    MotivoCancelamentoNfse::ServicoNaoPrestado,
    MotivoCancelamentoNfse::Duplicidade,
    MotivoCancelamentoNfse::ErroDeProcessamento,
];

/// A NFS-e da OS aberta (relida quando a fila roda) e o formulário do cancelamento.
#[derive(Default)]
pub(super) struct NfseDaOsAberta {
    ordem: Option<Id>,
    geracao: u64,
    nfse: Option<NfseResumo>,
    cancelando: Option<(Option<usize>, String)>,
}

impl NfseDaOsAberta {
    fn atualizar(&mut self, motor: &Motor, sessao: &Sessao, ordem: Id) {
        let geracao = fiscal_fundo::geracao();
        if self.ordem == Some(ordem) && self.geracao == geracao {
            return;
        }
        self.ordem = Some(ordem);
        self.geracao = geracao;
        self.nfse = motor
            .consultar(sessao, "fiscal.nfse_da_os.v1", &NfseDaOs { ordem })
            .ok()
            .flatten();
    }
}

/// O diálogo de faturar oferece a NFS-e? Só com mão de obra cobrada, permissão de emitir e a
/// NFS-e já configurada.
pub(super) fn pode_emitir_ao_faturar(
    motor: &Motor,
    sessao: &Sessao,
    detalhe: &mod_os::DetalheOrdem,
) -> bool {
    sessao.concede("fiscal.emitir")
        && detalhe
            .itens_mao_de_obra
            .iter()
            .any(|i| i.valor.e_positivo())
        && motor
            .consultar(
                sessao,
                "fiscal.configuracao_nfse.v1",
                &mod_fiscal::nfse::ConfiguracaoDaNfse,
            )
            .is_ok_and(|c| c.is_some())
}

/// Emite a NFS-e de uma OS recém-faturada e põe a fila para rodar. Devolve a frase para a
/// notificação.
pub(super) fn emitir(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    ordem: Id,
) -> Result<String, String> {
    match motor.executar(
        sessao,
        "fiscal.emitir_nfse_da_os.v1",
        &EmitirNfseDaOs { ordem },
    ) {
        Ok(n) if n.estado == EstadoNfse::Rejeitada => Err(format!(
            "A NFS-e não saiu: {}",
            n.motivo.unwrap_or_else(|| "veja a OS".into())
        )),
        Ok(_) => {
            fiscal_fundo::disparar(ctx, motor, sessao);
            Ok("NFS-e na fila".to_owned())
        }
        Err(e) => Err(format!("A NFS-e não saiu: {}", e.mensagem)),
    }
}

/// Para quem vai o PDF da NFS-e.
pub(crate) struct Contato {
    /// O nome do cliente.
    pub nome: String,
    /// O telefone (para o WhatsApp).
    pub telefone: Option<String>,
    /// O número da OS (vai na mensagem).
    pub numero_os: u64,
}

/// Gera o `DANFSe` da NFS-e, salva onde o usuário escolher e abre. Com `contato` e telefone,
/// abre o WhatsApp do cliente com a mensagem e o link da consulta pública.
pub(crate) fn pdf_da_nfse(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    nfse: Id,
    whatsapp: Option<&Contato>,
) {
    let resultado = motor
        .consultar(sessao, "fiscal.xml_da_nfse.v1", &XmlDaNfse { nfse })
        .map_err(|e| e.mensagem)
        .and_then(|n| n.ok_or_else(|| "NFS-e não encontrada".to_owned()))
        .and_then(|n| {
            let xml = n.xml.ok_or_else(|| {
                "O XML desta NFS-e não está guardado — sem ele não há DANFSe".to_owned()
            })?;
            let d = crate::danfse::montar(&xml, n.resumo.estado == EstadoNfse::Cancelada)?;
            let pdf = cardeal_pdf::gerar_danfse(&d).map_err(|e| e.to_string())?;
            Ok((d, pdf))
        });
    let (d, pdf) = match resultado {
        Ok(r) => r,
        Err(e) => {
            notificar(
                ctx,
                Notificacao::erro("Não deu para gerar o PDF da NFS-e").detalhe(e),
            );
            return;
        }
    };
    if !super::pdf::salvar_e_abrir_pdf(ctx, &pdf, &crate::danfse::nome_do_arquivo(&d.numero)) {
        return;
    }
    let Some(c) = whatsapp else {
        return;
    };
    let Some(tel) = c.telefone.as_deref() else {
        notificar(
            ctx,
            Notificacao::aviso("O cliente não tem telefone cadastrado para o WhatsApp"),
        );
        return;
    };
    let primeiro_nome = c.nome.split_whitespace().next().unwrap_or("");
    let texto = format!(
        "Olá, {primeiro_nome}! Segue a nota fiscal de serviço (NFS-e nº {}) da OS #{}. \
         Você também pode conferir no portal nacional: {}",
        d.numero,
        c.numero_os,
        cardeal_pdf::url_consulta_publica(&d.chave)
    );
    match crate::telefone::link_whatsapp(tel, &texto) {
        Some(link) => match open::that_detached(&link) {
            Ok(()) => notificar(
                ctx,
                Notificacao::info("WhatsApp aberto — anexe o PDF que acabou de ser salvo."),
            ),
            Err(e) => notificar(
                ctx,
                Notificacao::erro("Não foi possível abrir o WhatsApp").detalhe(e.to_string()),
            ),
        },
        None => notificar(
            ctx,
            Notificacao::aviso("O telefone do cliente não parece um celular válido"),
        ),
    }
}

/// A seção da NFS-e na OS faturada.
pub(super) fn secao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut NfseDaOsAberta,
    ordem: Id,
    contato: &Contato,
) {
    if !sessao.concede("fiscal.ver") {
        return;
    }
    estado.atualizar(motor, sessao, ordem);
    ui.add(Rotulo::titulo_secao("NFS-e"));
    ui.add_space(Espaco::E8);
    let mut emitir = false;
    let mut abrir_cancelamento = false;
    let mut pdf: Option<(Id, bool)> = None;
    match estado.nfse.clone() {
        None => {
            ui.add(
                Rotulo::apoio(
                    "A NFS-e da mão de obra desta OS ainda não foi emitida (as peças ficam de \
                     fora: são mercadoria).",
                )
                .quebravel(),
            );
            ui.add_space(Espaco::E8);
            emitir = sessao.concede("fiscal.emitir")
                && ui.add(Botao::primario("Emitir NFS-e")).clicked();
        }
        Some(n) => {
            let texto = format!("DPS {}-{}: {}", n.serie, n.numero, n.estado.rotulo());
            ui.add(
                match n.estado {
                    EstadoNfse::Autorizada => Etiqueta::positiva(texto),
                    EstadoNfse::Rejeitada => Etiqueta::negativa(texto),
                    EstadoNfse::Cancelada => Etiqueta::neutra(texto),
                    _ => Etiqueta::atencao(texto),
                }
                .com_ponto(),
            );
            ui.add_space(Espaco::E8);
            if let Some(numero) = n.numero_nfse {
                dado(ui, "Número da NFS-e", &numero.to_string());
            }
            if let Some(chave) = &n.chave {
                dado(ui, "Chave de acesso", chave);
            }
            if let Some(m) = &n.motivo {
                ui.add(Rotulo::apoio(m.clone()).quebravel());
            }
            if n.cancelamento_pedido {
                ui.add(Etiqueta::atencao("Cancelamento na fila").com_ponto());
            }
            ui.add_space(Espaco::E8);
            ui.horizontal(|ui| {
                if matches!(n.estado, EstadoNfse::Rejeitada | EstadoNfse::Cancelada)
                    && sessao.concede("fiscal.emitir")
                    && ui.add(Botao::secundario("Emitir de novo")).clicked()
                {
                    emitir = true;
                }
                if matches!(n.estado, EstadoNfse::Autorizada | EstadoNfse::Cancelada)
                    && ui.add(Botao::secundario("PDF da NFS-e")).clicked()
                {
                    pdf = Some((n.id, false));
                }
                if n.estado == EstadoNfse::Autorizada
                    && ui.add(Botao::secundario("Enviar pelo WhatsApp")).clicked()
                {
                    pdf = Some((n.id, true));
                }
                if n.estado == EstadoNfse::Autorizada
                    && !n.cancelamento_pedido
                    && estado.cancelando.is_none()
                    && sessao.concede("fiscal.cancelar")
                    && ui.add(Botao::fantasma("Cancelar NFS-e")).clicked()
                {
                    abrir_cancelamento = true;
                }
            });
        }
    }
    if let Some((nfse, whatsapp)) = pdf {
        pdf_da_nfse(ui.ctx(), motor, sessao, nfse, whatsapp.then_some(contato));
    }
    if abrir_cancelamento {
        estado.cancelando = Some((None, String::new()));
    }
    let mut confirmar = None;
    let mut desistir = false;
    if let (Some((motivo, justificativa)), Some(n)) = (estado.cancelando.as_mut(), &estado.nfse) {
        ui.add_space(Espaco::E8);
        let opcoes: Vec<(usize, String)> = MOTIVOS
            .iter()
            .enumerate()
            .map(|(i, m)| (i, m.rotulo().to_owned()))
            .collect();
        SeletorOpcao::novo("Motivo", motivo)
            .opcoes(opcoes)
            .mostrar(ui);
        ui.add(Campo::novo("Justificativa (ao menos 15 caracteres)", justificativa).multilinha(2));
        let pode = motivo.is_some() && justificativa.trim().chars().count() >= JUSTIFICATIVA_MINIMA;
        ui.horizontal(|ui| {
            if ui
                .add(Botao::destrutivo("Confirmar cancelamento").habilitado(pode))
                .clicked()
            {
                confirmar = motivo.map(|i| CancelarNfse {
                    nfse: n.id,
                    motivo: MOTIVOS[i],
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
        match motor.executar(sessao, "fiscal.cancelar_nfse.v1", &cmd) {
            Ok(n) => {
                estado.nfse = Some(n);
                estado.cancelando = None;
                fiscal_fundo::disparar(ui.ctx(), motor, sessao);
                notificar(
                    ui.ctx(),
                    Notificacao::sucesso("Cancelamento da NFS-e na fila"),
                );
            }
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
    if emitir {
        match motor.executar(
            sessao,
            "fiscal.emitir_nfse_da_os.v1",
            &EmitirNfseDaOs { ordem },
        ) {
            Ok(n) if n.estado == EstadoNfse::Rejeitada => {
                notificar(
                    ui.ctx(),
                    Notificacao::aviso(
                        n.motivo
                            .clone()
                            .unwrap_or_else(|| "A NFS-e não saiu".into()),
                    ),
                );
                estado.nfse = Some(n);
            }
            Ok(n) => {
                fiscal_fundo::disparar(ui.ctx(), motor, sessao);
                notificar(
                    ui.ctx(),
                    Notificacao::sucesso("NFS-e na fila — vai ao município agora"),
                );
                estado.nfse = Some(n);
            }
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
}
