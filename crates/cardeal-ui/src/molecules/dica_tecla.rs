//! Camada 2 (molecules) — `DicaTecla`: uma [`Tecla`] com o que ela faz ("F3 volta ao bipe").
//!
//! Numa fileira de dicas que quebra linha (`ui.horizontal_wrapped`), tecla e legenda
//! soltas quebravam separadas — a 1280 o PDV mostrava "Esc" no fim de uma linha e "limpa"
//! sozinho na de baixo. A `DicaTecla` reserva o par como um bloco só: quebra inteira.
//! Como na [`Tecla`], é só a dica visual — quem trata a tecla é a tela.

use egui::{Response, Ui, Widget};

use crate::atoms::{Rotulo, Tecla};
use crate::tokens::{Papel, TemaUi};

/// Tecla e legenda que não se separam na quebra de linha.
#[must_use]
pub struct DicaTecla {
    tecla: String,
    legenda: String,
}

impl DicaTecla {
    /// A tecla (`"F3"`, `"Esc"`, `"↑↓"`) e o que ela faz (`"volta ao bipe"`).
    pub fn nova(tecla: impl Into<String>, legenda: impl Into<String>) -> Self {
        Self {
            tecla: tecla.into(),
            legenda: legenda.into(),
        }
    }
}

impl Widget for DicaTecla {
    fn ui(self, ui: &mut Ui) -> Response {
        let cores = ui.cores();
        let largura_texto = |texto: &str, papel: Papel| {
            ui.painter()
                .layout_no_wrap(texto.to_owned(), papel.font_id(), cores.texto)
                .size()
        };
        let tecla = largura_texto(&self.tecla, Papel::Codigo);
        let legenda = largura_texto(&self.legenda, Papel::RotuloCampo);
        let vao = ui.spacing().item_spacing.x;
        let tamanho = egui::vec2(
            Tecla::largura_para(tecla.x) + vao + legenda.x,
            Tecla::ALTURA.max(legenda.y),
        );
        ui.allocate_ui_with_layout(
            tamanho,
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add(Tecla::nova(self.tecla));
                ui.add(Rotulo::campo(self.legenda));
            },
        )
        .response
    }
}
