//! Camada 1 (atoms) — `Ajuda`: um "?" pequeno e discreto que, com o mouse por cima, mostra a
//! explicação de uma seção ou de um campo.
//!
//! Existe porque parágrafos explicativos fixos na tela cansam quem já sabe o que a seção faz
//! (o dono da loja, todo dia) e empurram o conteúdo para baixo. A explicação continua a um
//! gesto de distância para quem precisa, sem ocupar espaço para quem não precisa. Aviso que
//! depende do estado (falta custo-hora, nota rejeitada) **não** vai aqui: esse precisa ser
//! visto sem procurar.

use egui::{Align2, FontId, Response, Sense, Stroke, Ui, Vec2, Widget};

use crate::tokens::{Papel, TemaUi};

/// O lado do círculo, em pixels.
const LADO: f32 = 16.0;
/// A largura máxima da dica, para ela quebrar em linhas legíveis.
const LARGURA_DICA: f32 = 340.0;

/// O "?" com a explicação na dica.
#[must_use]
pub struct Ajuda {
    texto: String,
}

impl Ajuda {
    /// O "?" que mostra `texto` ao passar o mouse.
    pub fn nova(texto: impl Into<String>) -> Self {
        Self {
            texto: texto.into(),
        }
    }
}

impl Widget for Ajuda {
    fn ui(self, ui: &mut Ui) -> Response {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(LADO), Sense::hover());
        if ui.is_rect_visible(rect) {
            let cores = ui.cores();
            let (traco, fundo, letra) = if resp.hovered() {
                (cores.borda_forte, cores.superficie_hover, cores.texto)
            } else {
                (cores.borda, cores.superficie, cores.texto_medio)
            };
            let painter = ui.painter();
            let raio = LADO / 2.0 - 0.5;
            painter.circle(rect.center(), raio, fundo, Stroke::new(1.0_f32, traco));
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "?",
                FontId::proportional(11.0),
                letra,
            );
        }
        let texto = self.texto;
        resp.on_hover_ui(|ui| {
            ui.set_max_width(LARGURA_DICA);
            let cores = ui.cores();
            ui.add(egui::Label::new(Papel::Apoio.texto(texto, &cores)).wrap());
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn com_o_mouse_por_cima_o_interrogacao_fica_em_foco() {
        let ctx = egui::Context::default();
        let mut alvo = egui::Rect::NOTHING;
        let mut em_cima = false;
        for quadro in 0..4 {
            let mut entrada = egui::RawInput::default();
            if quadro > 0 {
                entrada
                    .events
                    .push(egui::Event::PointerMoved(alvo.center()));
            }
            let _ = ctx.run(entrada, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let r = ui.add(Ajuda::nova("explicação"));
                    alvo = r.rect;
                    em_cima = r.hovered();
                });
            });
        }
        assert!(em_cima);
    }
}
