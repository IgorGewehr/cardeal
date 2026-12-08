//! Camada 3 (organisms) — `FaixaKpi`: os [`CartaoKpi`](crate::molecules::CartaoKpi) de uma
//! tela numa **régua só** — uma moldura, células de largura igual separadas por fios, como as
//! colunas de um livro-caixa. Quatro cartões soltos, cada um com borda e sombra, liam como
//! quatro coisas; a régua lê como um resumo.
//!
//! Fica acima da lista e mostra os agregados que a própria lista carregada já dá: OS em aberto,
//! valor parado, contagem de clientes.

use egui::Ui;

use crate::molecules::CartaoKpi;
use crate::tokens::{Espaco, Raio, TemaUi};

/// Uma fileira de cartões de indicador, todos com a mesma largura.
#[must_use]
pub struct FaixaKpi {
    cartoes: Vec<CartaoKpi>,
}

impl FaixaKpi {
    /// Uma fileira com os cartões dados (na ordem).
    pub const fn nova(cartoes: Vec<CartaoKpi>) -> Self {
        Self { cartoes }
    }

    /// Desenha a fileira; nada é desenhado se a lista de cartões estiver vazia (nunca uma
    /// fileira de colunas em branco).
    pub fn mostrar(self, ui: &mut Ui) {
        if self.cartoes.is_empty() {
            return;
        }
        let n = self.cartoes.len();
        // Todos na altura do mais alto (medida no quadro anterior): um cartão com a linha de
        // variação e outro sem não ficam desencontrados.
        let rotulos: Vec<&str> = self.cartoes.iter().map(CartaoKpi::rotulo).collect();
        let id = ui.id().with(("faixa_kpi_altura", rotulos));
        let antes = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0);
        let mut maior = 0.0_f32;
        let cores = ui.cores();
        egui::Frame::none()
            .fill(cores.superficie)
            .stroke(egui::Stroke::new(1.0_f32, cores.borda))
            .rounding(Raio::CARTAO)
            .show(ui, |ui| {
                ui.set_width(ui.available_width().max(0.0));
                ui.spacing_mut().item_spacing.x = 0.0;
                let mut esquerdas = Vec::with_capacity(n);
                let mut altura = 0.0_f32;
                ui.columns(n, |colunas| {
                    for (coluna, cartao) in colunas.iter_mut().zip(self.cartoes) {
                        esquerdas.push(coluna.max_rect().left());
                        let r = coluna.add(cartao.em_celula().altura_minima(antes)).rect;
                        maior = maior.max(r.height());
                        altura = altura.max(r.height());
                    }
                });
                // Os fios entre as células, com um respiro em cima e embaixo.
                let topo = ui.min_rect().top();
                for x in esquerdas.into_iter().skip(1) {
                    ui.painter().vline(
                        x,
                        (topo + Espaco::E12)..=(topo + altura - Espaco::E12),
                        egui::Stroke::new(1.0_f32, cores.borda),
                    );
                }
            });
        // Só cresce (a mínima fica um pouco abaixo da medida, então não oscila).
        if maior > antes + 0.5 {
            ui.data_mut(|d| d.insert_temp(id, maior));
            ui.ctx().request_repaint();
        }
        ui.add_space(Espaco::E12);
    }
}
