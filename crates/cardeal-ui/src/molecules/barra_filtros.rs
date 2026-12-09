//! Camada 2 (molecules) — `BarraFiltros`: a barra que fica entre os indicadores e a
//! [`Grade`](crate::organisms::Grade) de toda listagem — busca por texto (com "×" para
//! limpar) e, opcionalmente, um ou mais filtros (`SeletorOpcao`) ao lado.
//!
//! Existe porque cada tela de lista montava isto à mão (`ui.horizontal`, `set_max_width(360)` e
//! um `Campo`), e o resultado divergia: só a de clientes tinha o "×", e na de OS o limite de
//! 360px valia para a linha **inteira**, espremendo o filtro de status contra o campo. Aqui a
//! largura da busca e a do filtro são separadas, e o comportamento é um só.
//!
//! Ações da lista que não são "criar" (ex.: "Receber várias", "Exportar") vão em
//! [`BarraFiltros::acao`], alinhadas à direita na mesma linha — antes ficavam sozinhas numa
//! linha própria entre a barra e a grade.

use egui::Ui;

use crate::atoms::Botao;
use crate::molecules::Campo;
use crate::tokens::{Espaco, TemaUi};

/// Largura do campo de busca — o suficiente para "Buscar por nº, aparelho ou cliente".
const LARGURA_BUSCA: f32 = 360.0;

/// Largura de cada filtro ao lado da busca.
const LARGURA_FILTRO: f32 = 220.0;

type Filtro<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;

/// A barra de busca + filtros de uma listagem.
#[must_use]
pub struct BarraFiltros<'a> {
    busca: &'a mut String,
    marcador: String,
    filtros: Vec<Filtro<'a>>,
    acoes: Vec<Filtro<'a>>,
}

impl<'a> BarraFiltros<'a> {
    /// Uma barra ligada ao texto de busca da tela.
    pub fn nova(busca: &'a mut String) -> Self {
        Self {
            busca,
            marcador: String::new(),
            filtros: Vec::new(),
            acoes: Vec::new(),
        }
    }

    /// O texto de exemplo do campo ("Buscar por nome ou NCM").
    pub fn marcador(mut self, marcador: impl Into<String>) -> Self {
        self.marcador = marcador.into();
        self
    }

    /// Acrescenta um filtro à direita da busca — tipicamente um
    /// `SeletorOpcao::novo(..).sem_rotulo().mostrar(ui)`. Cada filtro recebe a sua própria coluna de
    /// [`LARGURA_FILTRO`] pixels; chame várias vezes para vários filtros.
    pub fn filtro(mut self, desenhar: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.filtros.push(Box::new(desenhar));
        self
    }

    /// Acrescenta uma ação à direita da barra (tipicamente um `Botao::secundario(..).pequeno()`).
    /// Várias ações ficam na ordem em que foram dadas, da esquerda para a direita.
    pub fn acao(mut self, desenhar: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.acoes.push(Box::new(desenhar));
        self
    }

    /// Desenha a barra e deixa um respiro embaixo. Devolve `true` no quadro em que o texto de
    /// busca mudou (digitado ou limpo) — para a tela que refaz a consulta no servidor.
    pub fn mostrar(self, ui: &mut Ui) -> bool {
        let Self {
            busca,
            marcador,
            filtros,
            acoes,
        } = self;
        let mut mudou = false;
        ui.horizontal(|ui| {
            ui.scope(|ui| {
                ui.set_max_width(LARGURA_BUSCA);
                mudou |= ui.add(Campo::novo("", busca).marcador(marcador)).changed();
            });
            // "×" (U+00D7) neutro, como no fechar do diálogo: o "✕" (U+2715) não está na fonte do
            // app e saía como um quadradinho violeta.
            let limpar = Botao::fantasma("\u{00D7}")
                .pequeno()
                .cor(ui.cores().texto_medio);
            if !busca.is_empty() && ui.add(limpar).clicked() {
                busca.clear();
                mudou = true;
            }
            for filtro in filtros {
                ui.add_space(Espaco::E12);
                ui.scope(|ui| {
                    ui.set_max_width(LARGURA_FILTRO);
                    filtro(ui);
                });
            }
            if !acoes.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for acao in acoes.into_iter().rev() {
                        acao(ui);
                    }
                });
            }
        });
        ui.add_space(Espaco::E12);
        mudou
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::atoms::Botao;
    use crate::molecules::SeletorOpcao;

    /// A largura que a barra (busca + filtro + ação à direita) ocupa num painel de `largura`.
    fn ocupada(largura: f32) -> (f32, f32) {
        let ctx = egui::Context::default();
        crate::tokens::instalar_fontes(&ctx);
        let mut r = (0.0, 0.0);
        for _ in 0..2 {
            let entrada = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(largura, 600.0),
                )),
                ..Default::default()
            };
            let _ = ctx.run(entrada, |ctx| {
                crate::tokens::instalar_estilo(ctx, crate::tokens::Tema::default());
                egui::CentralPanel::default().show(ctx, |ui| {
                    let cabe = ui.available_width();
                    let mut busca = String::new();
                    let mut escolha = Some(0_u8);
                    let usada = ui
                        .scope(|ui| {
                            BarraFiltros::nova(&mut busca)
                                .marcador("Buscar por nome, descrição, categoria ou origem")
                                .filtro(|ui| {
                                    SeletorOpcao::novo("Categoria", &mut escolha)
                                        .sem_rotulo()
                                        .opcoes(vec![(0, "Todas as categorias")])
                                        .mostrar(ui);
                                })
                                .acao(|ui| {
                                    let _ = ui.add(Botao::secundario("Receber várias").pequeno());
                                })
                                .mostrar(ui);
                        })
                        .response
                        .rect
                        .width();
                    r = (usada, cabe);
                });
            });
        }
        r
    }

    #[test]
    fn a_barra_com_filtro_e_acao_nao_passa_da_largura() {
        for largura in [1000.0, 1300.0] {
            let (usada, cabe) = ocupada(largura);
            assert!(usada <= cabe + 0.5, "{largura}: usou {usada} de {cabe}");
        }
    }
}
