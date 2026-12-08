//! Camada 2 (molecules) — `CartaoAtalho`. Um cartão inteiro clicável que leva a outra parte da
//! tela: o título do destino e uma linha dizendo o que tem lá. É a peça das centrais (a central
//! de relatórios do financeiro), onde a pessoa escolhe pelo que quer saber, não pelo nome da aba.
//!
//! Em repouso é um painel quieto; sob o ponteiro, o filete fica da cor da marca e o título
//! também — o cartão todo é o alvo do clique (nada de botão "Abrir" pequeno no canto).

use egui::{Sense, Stroke, Ui};

use crate::atoms::Rotulo;
use crate::tokens::{Espaco, Raio, TemaUi};

/// Um cartão clicável: título + descrição.
#[must_use]
pub struct CartaoAtalho {
    titulo: String,
    descricao: String,
    altura: f32,
}

impl CartaoAtalho {
    /// Um cartão com o título do destino e o que ele mostra.
    pub fn novo(titulo: impl Into<String>, descricao: impl Into<String>) -> Self {
        Self {
            titulo: titulo.into(),
            descricao: descricao.into(),
            altura: 96.0,
        }
    }

    /// A altura mínima (cartões lado a lado ficam do mesmo tamanho).
    pub const fn altura(mut self, px: f32) -> Self {
        self.altura = px;
        self
    }

    /// Desenha o cartão na largura disponível; `true` no quadro em que é clicado.
    pub fn mostrar(self, ui: &mut Ui) -> bool {
        let cores = ui.cores();
        // O filete (1 px de cada lado) fica fora da margem interna: desconta para o cartão não
        // passar da coluna.
        let largura = (ui.available_width() - 2.0).max(120.0);
        let id = ui.next_auto_id();
        // O hover do quadro anterior decide a cor (o cartão é desenhado antes do `interact`).
        let sob_ponteiro = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
        let moldura = egui::Frame::none()
            .fill(if sob_ponteiro {
                cores.superficie_hover
            } else {
                cores.superficie
            })
            .stroke(Stroke::new(
                1.0_f32,
                if sob_ponteiro {
                    cores.rubro
                } else {
                    cores.borda
                },
            ))
            .rounding(Raio::CARTAO)
            .inner_margin(Espaco::E16);
        let resposta = moldura
            .show(ui, |ui| {
                ui.set_width(largura - 2.0 * Espaco::E16);
                ui.set_min_height(self.altura - 2.0 * Espaco::E16);
                // Num layout justificado (`ui.columns`), o egui justifica também o texto
                // quebrado — palavras espalhadas. O conteúdo do cartão vai sempre à esquerda.
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    let cor_titulo = if sob_ponteiro {
                        cores.rubro
                    } else {
                        cores.texto_forte
                    };
                    ui.add(Rotulo::interface(self.titulo).cor(cor_titulo));
                    ui.add_space(Espaco::E4);
                    ui.add(Rotulo::apoio(self.descricao).quebravel());
                });
            })
            .response;
        let clique = ui.interact(resposta.rect, id, Sense::click());
        clique
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    }
}
