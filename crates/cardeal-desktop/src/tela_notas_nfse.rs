//! Notas fiscais › **NFS-e (serviços)**: todas as NFS-e das OS num lugar só — a situação, a OS e
//! o cliente, o PDF (`DANFSe`) para reenviar ao cliente e o XML para o contador. A emissão e o
//! cancelamento continuam na OS (`tela_os::nfse`), onde está o contexto do serviço.

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Data, Dinheiro, Fuso};
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo, Tom, ValorDinheiro};
use cardeal_ui::molecules::{Abas, CartaoKpi};
use cardeal_ui::organisms::{notificar, ColunaGrade, FaixaKpi, Grade, Notificacao};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_fiscal::nfse::{EstadoNfse, NfseNaLista, XmlDaNfse};
use mod_fiscal::AmbienteFiscal;

use crate::tela_notas::EstadoNotas;

const FUSO: Fuso = Fuso::BRASILIA;

fn etiqueta(e: EstadoNfse) -> Etiqueta {
    match e {
        EstadoNfse::Autorizada => Etiqueta::positiva(e.rotulo()),
        EstadoNfse::Pendente | EstadoNfse::Incerta => Etiqueta::info(e.rotulo()),
        EstadoNfse::Rejeitada => Etiqueta::negativa(e.rotulo()),
        EstadoNfse::Cancelada => Etiqueta::neutra(e.rotulo()),
    }
}

const fn pede_atencao(e: EstadoNfse) -> bool {
    matches!(
        e,
        EstadoNfse::Pendente | EstadoNfse::Incerta | EstadoNfse::Rejeitada
    )
}

/// Salva o XML autorizado da NFS-e onde o usuário escolher.
fn salvar_xml(ctx: &egui::Context, motor: &Motor, sessao: &Sessao, n: &NfseNaLista) {
    let xml = motor
        .consultar(
            sessao,
            "fiscal.xml_da_nfse.v1",
            &XmlDaNfse { nfse: n.resumo.id },
        )
        .ok()
        .flatten()
        .and_then(|c| c.xml);
    let Some(xml) = xml else {
        notificar(
            ctx,
            Notificacao::aviso(
                "O XML desta NFS-e não está guardado (ela ainda não foi autorizada?)",
            ),
        );
        return;
    };
    let nome = format!(
        "{}-nfse.xml",
        n.resumo
            .chave
            .clone()
            .unwrap_or_else(|| n.resumo.numero.to_string())
    );
    let Some(caminho) = rfd::FileDialog::new()
        .set_file_name(&nome)
        .add_filter("XML", &["xml"])
        .save_file()
    else {
        return;
    };
    match std::fs::write(&caminho, xml.as_bytes()) {
        Ok(()) => notificar(
            ctx,
            Notificacao::sucesso(format!("XML salvo em {}", caminho.display())),
        ),
        Err(e) => notificar(
            ctx,
            Notificacao::erro(format!("Não foi possível salvar: {e}")),
        ),
    }
}

/// A aba.
pub(crate) fn corpo(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoNotas) {
    let hoje = Data::hoje(FUSO);
    let do_mes = |n: &&NfseNaLista| {
        n.resumo.estado == EstadoNfse::Autorizada
            && n.resumo
                .autorizado_em
                .is_some_and(|a| a.data(FUSO) >= hoje.inicio_do_mes())
    };
    let autorizadas_mes: Vec<&NfseNaLista> = estado.nfses.iter().filter(do_mes).collect();
    let total_mes = autorizadas_mes
        .iter()
        .fold(Dinheiro::ZERO, |acc, n| acc + n.resumo.total);
    let na_fila = estado
        .nfses
        .iter()
        .filter(|n| matches!(n.resumo.estado, EstadoNfse::Pendente | EstadoNfse::Incerta))
        .count();
    let rejeitadas = estado
        .nfses
        .iter()
        .filter(|n| n.resumo.estado == EstadoNfse::Rejeitada)
        .count();
    let tom_se = |n: usize, tom: Tom| if n == 0 { Tom::Neutro } else { tom };
    FaixaKpi::nova(vec![
        CartaoKpi::novo("Serviços no mês", total_mes).variacao(cardeal_kernel::contagem(
            autorizadas_mes.len(),
            "NFS-e autorizada",
            "NFS-e autorizadas",
        )),
        CartaoKpi::contagem(
            "Na fila / conferindo",
            u32::try_from(na_fila).unwrap_or(u32::MAX),
        )
        .tom(tom_se(na_fila, Tom::Atencao)),
        CartaoKpi::contagem("Rejeitadas", u32::try_from(rejeitadas).unwrap_or(u32::MAX))
            .tom(tom_se(rejeitadas, Tom::Negativo)),
    ])
    .mostrar(ui);
    ui.add_space(Espaco::E12);
    // O filtro e, ao lado, onde se emite: a NFS-e nasce na OS faturada.
    ui.horizontal(|ui| {
        if let Some(f) = Abas::nova(&[(false, "Todas"), (true, "Precisam de atenção")])
            .selecionada(estado.nfse_so_atencao)
            .id_salt("notas-nfse-filtro")
            .mostrar(ui)
        {
            estado.nfse_so_atencao = f;
        }
        ui.add_space(Espaco::E12);
        ui.add(Rotulo::apoio(
            "Emitir, reenviar ou cancelar: na própria OS (Ordens de serviço › a OS faturada › \
             NFS-e).",
        ));
    });
    ui.add_space(Espaco::E8);
    let linhas: Vec<&NfseNaLista> = estado
        .nfses
        .iter()
        .filter(|n| !estado.nfse_so_atencao || pede_atencao(n.resumo.estado))
        .collect();
    let mut pdf = None;
    let mut xml = None;
    Grade::nova(vec![
        ColunaGrade::nova("NFS-e").largura(80.0),
        ColunaGrade::nova("DPS").largura(80.0),
        ColunaGrade::nova("OS").largura(70.0),
        ColunaGrade::nova("Cliente"),
        ColunaGrade::nova("Valor").largura(110.0).numero(),
        ColunaGrade::nova("Situação").largura(130.0),
        ColunaGrade::nova("Data").largura(100.0),
        ColunaGrade::nova("").largura(130.0),
    ])
    .com_acoes()
    .id_salt("notas-nfse")
    .vazio(if estado.nfse_so_atencao {
        "Nenhuma NFS-e precisa de atenção."
    } else {
        "Nenhuma NFS-e emitida ainda — ela sai da OS faturada."
    })
    .mostrar(ui, linhas.len(), |i, row| {
        let n = linhas[i];
        let r = &n.resumo;
        row.col(|ui| {
            ui.add(Rotulo::interface(
                r.numero_nfse
                    .map_or_else(|| "—".to_owned(), |x| x.to_string()),
            ));
        });
        row.col(|ui| {
            ui.add(Rotulo::campo(format!("{}-{}", r.serie, r.numero)));
        });
        row.col(|ui| {
            ui.add(Rotulo::campo(
                n.numero_os
                    .map_or_else(|| "—".to_owned(), |x| format!("#{x}")),
            ));
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(n.tomador.clone()));
            if let Some(m) = r.motivo.as_ref().filter(|_| pede_atencao(r.estado)) {
                ui.add(Rotulo::apoio(m.clone()).quebravel());
            }
        });
        row.col(|ui| {
            ui.add(ValorDinheiro::novo(r.total).neutro());
        });
        row.col(|ui| {
            ui.horizontal(|ui| {
                ui.add(etiqueta(r.estado));
                if r.cancelamento_pedido {
                    ui.add(Etiqueta::atencao("cancelando"));
                }
                if r.ambiente == AmbienteFiscal::Homologacao {
                    ui.add(Etiqueta::neutra("teste"));
                }
            });
        });
        row.col(|ui| {
            ui.add(Rotulo::campo(
                r.autorizado_em.unwrap_or(r.criado_em).data(FUSO).formatar(),
            ));
        });
        row.col(|ui| {
            if matches!(r.estado, EstadoNfse::Autorizada | EstadoNfse::Cancelada) {
                ui.horizontal(|ui| {
                    if ui.add(Botao::secundario("PDF").pequeno()).clicked() {
                        pdf = Some(r.id);
                    }
                    if ui.add(Botao::secundario("XML").pequeno()).clicked() {
                        xml = Some(i);
                    }
                });
            }
        });
    });
    if let Some(id) = pdf {
        crate::tela_os::pdf_da_nfse(ui.ctx(), motor, sessao, id, None);
    }
    if let Some(i) = xml {
        let n = linhas[i].clone();
        salvar_xml(ui.ctx(), motor, sessao, &n);
    }
}
