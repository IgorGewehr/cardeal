//! Camada 3 (organisms) — `FaixaKpi`: uma fileira de [`CartaoKpi`](crate::molecules::CartaoKpi)
//! em largura igual, com o espaçamento padrão entre eles.
//!
//! Nasce da revisão de UI/UX de 2026-09-11: várias telas de listagem já calculam (ou podiam
//! calcular de graça, a partir da própria lista carregada) um agregado que hoje só aparece
//! perdido numa tabela — total de OS em aberto, valor parado, contagem de clientes. Isso
//! também usa a largura da tela que as capturas de tela mostraram sobrando em branco acima
//! da lista.

use egui::Ui;

use crate::molecules::CartaoKpi;
use crate::tokens::Espaco;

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
        ui.columns(n, |colunas| {
            for (coluna, cartao) in colunas.iter_mut().zip(self.cartoes) {
                let h = coluna.add(cartao.altura_minima(antes)).rect.height();
                maior = maior.max(h);
            }
        });
        // Só cresce (a mínima fica um pouco abaixo da medida, então não oscila).
        if maior > antes + 0.5 {
            ui.data_mut(|d| d.insert_temp(id, maior));
            ui.ctx().request_repaint();
        }
        ui.add_space(Espaco::E8);
    }
}
