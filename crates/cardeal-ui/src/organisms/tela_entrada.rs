//! Camada 3 (organisms) — `TelaEntrada`: a tela de quem ainda não entrou (login, troca de
//! senha, escolha de empresa).
//!
//! É o único lugar do programa em que a marca fala alto: à esquerda, um painel noturno na escala
//! da marca com uma lua crescente grande, cortada pela borda; à direita, o formulário solto no
//! fundo, sem cartão. Dentro do programa a marca fica quieta (só o botão principal, o item ativo
//! e o foco), então a entrada é onde ela pode ocupar espaço sem atrapalhar trabalho nenhum.
//!
//! Abaixo de [`LIMIAR_PAINEL`] de largura o painel some e o nome vem em cima do formulário.

use egui::{Color32, Pos2, Rect, Ui, UiBuilder};

use crate::atoms::Rotulo;
use crate::tokens::{Espaco, Papel, Raio, Rubro};

/// Largura da janela abaixo da qual o painel da marca some.
const LIMIAR_PAINEL: f32 = 900.0;

/// Largura do formulário.
const LARGURA_FORMULARIO: f32 = 360.0;

/// A tela de entrada: painel da marca + formulário centrado.
#[must_use]
pub struct TelaEntrada<'a> {
    nome: &'a str,
    marca: Option<egui::ImageSource<'a>>,
}

impl<'a> TelaEntrada<'a> {
    /// Uma tela com o nome do produto.
    pub const fn nova(nome: &'a str) -> Self {
        Self { nome, marca: None }
    }

    /// O símbolo da marca (o ícone), desenhado ao lado do nome.
    pub fn marca(mut self, imagem: impl Into<egui::ImageSource<'a>>) -> Self {
        self.marca = Some(imagem.into());
        self
    }

    /// Desenha a tela; `corpo` monta o formulário. Devolve o que o corpo devolver.
    pub fn mostrar<R>(self, ui: &mut Ui, corpo: impl FnOnce(&mut Ui) -> R) -> R {
        let total = ui.available_rect_before_wrap();
        let com_painel = total.width() >= LIMIAR_PAINEL;
        let area_formulario = if com_painel {
            let largura = (total.width() * 0.42).clamp(360.0, 640.0);
            let painel = Rect::from_min_size(total.min, egui::vec2(largura, total.height()));
            self.painel(ui, painel);
            Rect::from_min_max(egui::pos2(painel.right(), total.top()), total.max)
        } else {
            total
        };

        // Centrado na vertical pela altura medida no quadro anterior (o egui só sabe a altura
        // depois de desenhar).
        let id_altura = ui.id().with("tela_entrada_altura");
        let altura_antes = ui.data(|d| d.get_temp::<f32>(id_altura)).unwrap_or(0.0);
        let largura = LARGURA_FORMULARIO.min(area_formulario.width() - Espaco::E32 * 2.0);
        let topo = (area_formulario.center().y - altura_antes / 2.0)
            .max(area_formulario.top() + Espaco::E48);
        let caixa = Rect::from_min_size(
            egui::pos2(area_formulario.center().x - largura / 2.0, topo),
            egui::vec2(largura.max(1.0), (area_formulario.bottom() - topo).max(1.0)),
        );
        let mut filho = ui.new_child(
            UiBuilder::new()
                .max_rect(caixa)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        filho.set_width(caixa.width());
        if !com_painel {
            self.nome_e_marca(&mut filho, None);
            filho.add_space(Espaco::E24);
        }
        let r = corpo(&mut filho);
        let altura = filho.min_rect().height();
        if (altura - altura_antes).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(id_altura, altura));
            ui.ctx().request_repaint();
        }
        ui.allocate_rect(total, egui::Sense::hover());
        r
    }

    /// O painel noturno: fundo `R900`, a lua crescente em `R800` saindo pelo canto, o nome em
    /// cima.
    fn painel(&self, ui: &mut Ui, painel: Rect) {
        let pintor = ui.painter_at(painel);
        pintor.rect_filled(painel, Raio::MODAL, Rubro::R900);

        // A lua: um disco menos um disco da cor do céu, deslocado para cima e para a direita —
        // sobra o crescente aberto para a direita, como o do símbolo. Fica na metade de baixo,
        // longe do nome, e num tom só um pouco acima do céu: presença sem gritar.
        let raio = painel.width() * 0.40;
        let centro = Pos2::new(
            painel.center().x - painel.width() * 0.02,
            painel.top() + painel.height() * 0.62,
        );
        pintor.circle_filled(centro, raio, Rubro::R800);
        pintor.circle_filled(
            centro + egui::vec2(raio * 0.36, -raio * 0.24),
            raio * 0.86,
            Rubro::R900,
        );

        let mut topo = ui.new_child(
            UiBuilder::new()
                .max_rect(painel.shrink(Espaco::E48))
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        self.nome_e_marca(&mut topo, Some(Color32::WHITE));
    }

    fn nome_e_marca(&self, ui: &mut Ui, cor: Option<Color32>) {
        ui.horizontal(|ui| {
            if let Some(marca) = self.marca.clone() {
                ui.add(
                    egui::Image::new(marca)
                        .max_height(36.0)
                        .fit_to_original_size(1.0),
                );
                ui.add_space(Espaco::E12);
            }
            let nome = Rotulo::novo(Papel::TituloTela, self.nome);
            ui.add(match cor {
                Some(c) => nome.cor(c),
                None => nome,
            });
        });
    }
}
