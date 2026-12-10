//! Camada 3 (organisms) — `ColunasCartoes`: os cartões de uma tela de ajustes (Configurações)
//! em **duas colunas** quando a tela é larga e **empilhados** quando não é. Sem isto, o monitor
//! de mesa mostra uma coluna de cartões à esquerda e a metade direita vazia, com o último cartão
//! escondido abaixo da dobra; e o notebook, cartões espremidos lado a lado.
//!
//! A coluna da esquerda é a principal: fica com a largura inteira do cartão, e a da direita com o
//! que sobra (num notebook a 125%, um pouco mais estreita). Ponha à esquerda o cartão mais
//! largo (uma grade, o formulário que mais se usa) e à direita os formulários curtos. Cada coluna
//! desce por conta própria, e empilhado a da esquerda vem primeiro.

use egui::{pos2, vec2, Align, Layout, Rect, Ui, UiBuilder};

use crate::tokens::Espaco;

/// Vão entre as colunas — o mesmo entre cartões empilhados, para o ritmo não mudar.
const VAO: f32 = Espaco::E16;

/// Fração da largura do cartão abaixo da qual a coluna da direita já não vale a pena.
const FRACAO_MINIMA: f32 = 0.8;

/// Duas colunas de cartões que se empilham na tela estreita.
#[must_use]
pub struct ColunasCartoes {
    largura: f32,
}

impl ColunasCartoes {
    /// Colunas de até `largura` px cada (a largura de um cartão de formulário). Lado a lado só
    /// quando a da direita fica com pelo menos 80% disso; senão, uma coluna de até `largura`.
    pub const fn nova(largura: f32) -> Self {
        Self { largura }
    }

    /// Desenha `esquerda` e `direita`, lado a lado ou uma embaixo da outra.
    pub fn mostrar<T>(
        self,
        ui: &mut Ui,
        estado: &mut T,
        esquerda: impl FnOnce(&mut Ui, &mut T),
        direita: impl FnOnce(&mut Ui, &mut T),
    ) {
        let disponivel = ui.available_width();
        let topo = ui.cursor().min;
        // Colunas posicionadas por retângulo, sem mexer no espaçamento do `ui`: o estilo de um
        // `ui` passa para os filhos, e zerar o vão entre itens colaria o conteúdo dos cartões.
        let (fundo, direita_x) = if let Some((a, b)) = larguras(disponivel, self.largura) {
            let fundo_a = em_coluna(ui, topo.x, topo.y, a, |ui| esquerda(ui, estado));
            let fundo_b = em_coluna(ui, topo.x + a + VAO, topo.y, b, |ui| {
                direita(ui, estado);
            });
            (fundo_a.max(fundo_b), topo.x + a + VAO + b)
        } else {
            let coluna = self.largura.min(disponivel);
            let fundo = em_coluna(ui, topo.x, topo.y, coluna, |ui| {
                esquerda(ui, estado);
                ui.add_space(VAO);
                direita(ui, estado);
            });
            (fundo, topo.x + coluna)
        };
        ui.advance_cursor_after_rect(Rect::from_min_max(topo, pos2(direita_x, fundo)));
    }
}

/// As larguras da coluna da esquerda e da direita quando cabem as duas, ou `None` quando é
/// melhor empilhar.
fn larguras(disponivel: f32, largura: f32) -> Option<(f32, f32)> {
    let esquerda = largura.min(disponivel);
    let direita = (disponivel - esquerda - VAO).min(largura);
    (direita >= largura * FRACAO_MINIMA).then_some((esquerda, direita))
}

/// Desenha uma coluna a partir de (`x`, `y`) e devolve onde ela termina embaixo.
fn em_coluna(ui: &mut Ui, x: f32, y: f32, largura: f32, conteudo: impl FnOnce(&mut Ui)) -> f32 {
    let rect = Rect::from_min_size(pos2(x, y), vec2(largura, ui.available_height()));
    let mut filho = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    filho.set_width(largura);
    conteudo(&mut filho);
    filho.min_rect().bottom()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn a_esquerda_fica_inteira_e_a_direita_com_a_sobra() {
        // Monitor de mesa: cabem duas colunas inteiras.
        assert_eq!(larguras(1600.0, 680.0), Some((680.0, 680.0)));
        // Notebook a 125%: a da esquerda inteira, a da direita um pouco mais estreita.
        let (a, b) = larguras(1250.0, 680.0).expect("duas colunas");
        assert!((a - 680.0).abs() < f32::EPSILON);
        assert!((680.0 * FRACAO_MINIMA..680.0).contains(&b));
        // Notebook a 150%: empilha.
        assert_eq!(larguras(1000.0, 680.0), None);
    }
}
