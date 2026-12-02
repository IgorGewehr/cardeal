//! Camada 2 (molecules) — `MensagemErro`: a frase de erro de uma tela ou seção (a consulta que
//! falhou, o comando recusado), em `negativo`, quebrando linha.
//!
//! Substitui o `Rotulo::interface(erro).quebravel().cor(ui.cores().negativo)` que 30 telas
//! copiavam: um lugar só para mudar como o erro aparece.

use egui::{Response, Ui, Widget};

use crate::atoms::Rotulo;
use crate::tokens::TemaUi;

/// A mensagem de erro.
#[must_use]
pub struct MensagemErro {
    texto: String,
}

impl MensagemErro {
    /// O erro `texto`.
    pub fn nova(texto: impl Into<String>) -> Self {
        Self {
            texto: texto.into(),
        }
    }
}

impl Widget for MensagemErro {
    fn ui(self, ui: &mut Ui) -> Response {
        let cor = ui.cores().negativo;
        ui.add(Rotulo::interface(self.texto).quebravel().cor(cor))
    }
}
