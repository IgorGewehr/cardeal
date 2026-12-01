//! Camada 2 (molecules) — `TituloComAjuda`: o título de uma seção com o "?" ([`Ajuda`]) ao lado.
//!
//! Substitui o par "título + parágrafo explicativo fixo": a explicação fica na dica do "?" e
//! a seção começa direto no conteúdo. Para o título de um [`crate::organisms::Painel`], use
//! `Painel::titulo(..).ajuda(..)`.

use egui::{Response, Ui, Widget};

use crate::atoms::{Ajuda, Rotulo};

/// Título de seção com a explicação na dica do "?".
#[must_use]
pub struct TituloComAjuda {
    titulo: String,
    ajuda: String,
}

impl TituloComAjuda {
    /// O título `titulo`, com `ajuda` no "?".
    pub fn novo(titulo: impl Into<String>, ajuda: impl Into<String>) -> Self {
        Self {
            titulo: titulo.into(),
            ajuda: ajuda.into(),
        }
    }
}

impl Widget for TituloComAjuda {
    fn ui(self, ui: &mut Ui) -> Response {
        ui.horizontal(|ui| {
            ui.add(Rotulo::titulo_secao(self.titulo));
            ui.add(Ajuda::nova(self.ajuda));
        })
        .response
    }
}
