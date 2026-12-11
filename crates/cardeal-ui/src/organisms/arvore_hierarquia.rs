//! Camada 3 (organisms) — `ArvoreHierarquia`: uma árvore de registros (estrutura mercadológica,
//! plano de contas) em linhas selecionáveis, com recuo por nível e nós que recolhem.
//! `docs/12-ui-ux.md` §7.
//!
//! Os nós chegam **já em pré-ordem** (cada pai antes dos filhos) com o `nivel` de cada um
//! (1 = raiz); o componente só decide o que está visível e desenha. Quem guarda o estado de
//! recolhido é a tela (`&mut HashSet<Id>`), para sobreviver a recargas dos dados.

use std::collections::HashSet;

use cardeal_kernel::Id;
use egui::Ui;

use crate::atoms::{BotaoChevron, Caixa, Rotulo};
use crate::molecules::ItemDeLista;
use crate::tokens::Espaco;

/// Um nó da árvore.
#[derive(Debug, Clone)]
pub struct NoArvore {
    /// Identidade do registro.
    pub id: Id,
    /// A profundidade: 1 = raiz.
    pub nivel: u8,
    /// O texto principal.
    pub rotulo: String,
    /// Texto secundário sob o rótulo (código, contagem…).
    pub apoio: Option<String>,
    /// Tem filhos (mostra o chevron).
    pub tem_filhos: bool,
}

/// O que aconteceu no quadro.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RespostaArvore {
    /// O nó em que se clicou (seleção).
    pub clicado: Option<Id>,
    /// Soltou um nó sobre outro: (o arrastado, o novo pai); `None` no destino = primeiro nível.
    pub soltou: Option<(Id, Option<Id>)>,
}

/// Uma árvore de linhas selecionáveis.
#[must_use]
pub struct ArvoreHierarquia<'a> {
    nos: &'a [NoArvore],
    recolhidos: &'a mut HashSet<Id>,
    selecionado: Option<Id>,
    arrastavel: bool,
    marcados: Option<&'a mut HashSet<Id>>,
}

impl<'a> ArvoreHierarquia<'a> {
    /// A árvore dos `nos` (pré-ordem), guardando em `recolhidos` o que está fechado.
    pub fn nova(nos: &'a [NoArvore], recolhidos: &'a mut HashSet<Id>) -> Self {
        Self {
            nos,
            recolhidos,
            selecionado: None,
            arrastavel: false,
            marcados: None,
        }
    }

    /// Liga o arrastar e soltar: uma linha solta sobre outra vira filha dela; solta na faixa
    /// "primeiro nível" que aparece durante o arrasto, vira raiz. Quem recebe o pedido valida.
    pub const fn arrastavel(mut self, sim: bool) -> Self {
        self.arrastavel = sim;
        self
    }

    /// Mostra uma caixa em cada linha para marcar vários nós (edição em lote).
    pub fn marcaveis(mut self, marcados: &'a mut HashSet<Id>) -> Self {
        self.marcados = Some(marcados);
        self
    }

    /// O nó destacado.
    pub const fn selecionado(mut self, id: Option<Id>) -> Self {
        self.selecionado = id;
        self
    }

    /// Desenha. `traco` monta o conteúdo à direita de cada linha (valores, etiquetas).
    #[allow(clippy::too_many_lines)]
    pub fn mostrar(
        mut self,
        ui: &mut Ui,
        mut traco: impl FnMut(&mut Ui, &NoArvore),
    ) -> RespostaArvore {
        let mut resposta = RespostaArvore::default();
        let arrastando = self.arrastavel && egui::DragAndDrop::has_payload_of_type::<Id>(ui.ctx());
        if arrastando {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        // Enquanto `Some(n)`, os nós de nível > n estão escondidos por um ancestral fechado.
        let mut escondendo_abaixo_de: Option<u8> = None;
        for no in self.nos {
            if let Some(n) = escondendo_abaixo_de {
                if no.nivel > n {
                    continue;
                }
                escondendo_abaixo_de = None;
            }
            let fechado = no.tem_filhos && self.recolhidos.contains(&no.id);
            if fechado {
                escondendo_abaixo_de = Some(no.nivel);
            }

            let mut item = ItemDeLista::novo(no.rotulo.clone())
                .recuo(no.nivel)
                .selecionado(self.selecionado == Some(no.id));
            if let Some(a) = &no.apoio {
                item = item.subtitulo(a.clone());
            }
            let mut alternar = false;
            let marcados = &mut self.marcados;
            let linha = ui
                .horizontal(|ui| {
                    if let Some(m) = marcados.as_deref_mut() {
                        let mut marcado = m.contains(&no.id);
                        if ui.add(Caixa::nova(&mut marcado, "")).changed() {
                            if marcado {
                                m.insert(no.id);
                            } else {
                                m.remove(&no.id);
                            }
                        }
                    }
                    item.mostrar(ui, |ui| traco(ui, no))
                })
                .inner;
            // A linha inteira também é a alça do arrasto e o alvo da soltura.
            let linha = if self.arrastavel {
                let r = ui.interact(
                    linha.rect,
                    linha.id.with("arrasto"),
                    egui::Sense::click_and_drag(),
                );
                r.dnd_set_drag_payload(no.id);
                if let Some(origem) = r.dnd_hover_payload::<Id>() {
                    if *origem != no.id {
                        let cor = ui.visuals().selection.stroke.color;
                        ui.painter()
                            .rect_stroke(linha.rect, 4.0, egui::Stroke::new(2.0_f32, cor));
                    }
                }
                if let Some(origem) = r.dnd_release_payload::<Id>() {
                    if *origem != no.id {
                        resposta.soltou = Some((*origem, Some(no.id)));
                    }
                }
                r
            } else {
                linha
            };
            // O chevron ocupa o degrau reservado pelo `recuo` (um a mais que a profundidade).
            if no.tem_filhos {
                let rect = linha.rect;
                let lado = 28.0;
                let x =
                    rect.left() + Espaco::E4 + f32::from(no.nivel.saturating_sub(1)) * Espaco::E24;
                let area = egui::Rect::from_min_size(
                    egui::pos2(x - 2.0, rect.center().y - lado / 2.0),
                    egui::vec2(lado, lado),
                );
                let mut filho = ui.new_child(egui::UiBuilder::new().max_rect(area));
                let chevron = BotaoChevron::novo(false);
                let r = filho.add(if fechado {
                    chevron
                } else {
                    chevron.para_baixo()
                });
                alternar = r.clicked();
            }
            if alternar {
                if fechado {
                    self.recolhidos.remove(&no.id);
                } else {
                    self.recolhidos.insert(no.id);
                }
            } else if linha.clicked() {
                resposta.clicado = Some(no.id);
            }
        }
        if self.nos.is_empty() {
            ui.add(Rotulo::apoio("Nada cadastrado ainda."));
        }
        if arrastando {
            self.faixa_de_raiz_e_fantasma(ui, &mut resposta);
        }
        resposta
    }

    /// Durante o arrasto: a faixa "primeiro nível" e o nome do que se carrega junto do ponteiro.
    fn faixa_de_raiz_e_fantasma(&self, ui: &mut Ui, resposta: &mut RespostaArvore) {
        let (rect, r) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(1.0), 34.0),
            egui::Sense::click(),
        );
        let cor = ui.visuals().selection.stroke.color;
        let por_cima = r.dnd_hover_payload::<Id>().is_some();
        ui.painter().rect_stroke(
            rect,
            6.0,
            egui::Stroke::new(
                if por_cima { 2.0_f32 } else { 1.0_f32 },
                cor.gamma_multiply(0.6_f32),
            ),
        );
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Solte aqui para virar um grupo de primeiro nível",
            crate::tokens::Papel::RotuloCampo.font_id(),
            cor,
        );
        if let Some(origem) = r.dnd_release_payload::<Id>() {
            resposta.soltou = Some((*origem, None));
        }
        if let (Some(p), Some(id)) = (
            ui.ctx().pointer_latest_pos(),
            egui::DragAndDrop::payload::<Id>(ui.ctx()),
        ) {
            if let Some(no) = self.nos.iter().find(|n| n.id == *id) {
                egui::Area::new(egui::Id::new("arvore-fantasma"))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(p + egui::vec2(14.0, 10.0))
                    .interactable(false)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.add(Rotulo::interface(no.rotulo.clone()));
                        });
                    });
            }
        }
    }
}
