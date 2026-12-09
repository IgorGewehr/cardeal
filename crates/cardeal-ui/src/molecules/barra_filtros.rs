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

/// Até onde a busca encolhe quando os filtros não cabem ao lado dela (o texto de exemplo
/// termina em "…").
const LARGURA_BUSCA_MINIMA: f32 = 200.0;

/// Largura de cada filtro ao lado da busca.
const LARGURA_FILTRO: f32 = 220.0;

/// Até onde cada filtro encolhe, depois da busca, numa tela estreita.
const LARGURA_FILTRO_MINIMA: f32 = 160.0;

/// O lugar do "×" de limpar a busca (botão pequeno e o vão antes dele).
const LARGURA_LIMPAR: f32 = 36.0;

/// As larguras da busca e de cada filtro para `filtros` filtros em `largura` pixels: a busca
/// cede primeiro (até [`LARGURA_BUSCA_MINIMA`]), depois os filtros (até
/// [`LARGURA_FILTRO_MINIMA`]). Com três filtros, numa tela de 1280 a barra passava da borda.
fn larguras(largura: f32, filtros: usize) -> (f32, f32) {
    #[allow(clippy::cast_precision_loss)]
    let n = filtros as f32;
    let espaco = largura - LARGURA_LIMPAR;
    let busca =
        (espaco - n * (LARGURA_FILTRO + Espaco::E12)).clamp(LARGURA_BUSCA_MINIMA, LARGURA_BUSCA);
    let filtro = if filtros == 0 {
        LARGURA_FILTRO
    } else {
        ((espaco - busca) / n - Espaco::E12).clamp(LARGURA_FILTRO_MINIMA, LARGURA_FILTRO)
    };
    (busca, filtro)
}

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
        // As ações primeiro, encostadas à direita; a busca e os filtros dividem o que sobra.
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for acao in acoes.into_iter().rev() {
                    acao(ui);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    mudou = busca_e_filtros(ui, busca, &marcador, filtros);
                });
            });
        });
        ui.add_space(Espaco::E12);
        mudou
    }
}

/// A busca, o "×" de limpar e os filtros, da esquerda para a direita, na largura que sobrou.
fn busca_e_filtros(
    ui: &mut Ui,
    busca: &mut String,
    marcador: &str,
    filtros: Vec<Filtro<'_>>,
) -> bool {
    let (largura_busca, largura_filtro) = larguras(ui.available_width(), filtros.len());
    let mut mudou = false;
    ui.scope(|ui| {
        ui.set_max_width(largura_busca);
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
            ui.set_max_width(largura_filtro);
            filtro(ui);
        });
    }
    mudou
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::atoms::Botao;
    use crate::molecules::SeletorOpcao;

    /// A largura que a barra (busca + `filtros` filtros + ação à direita) ocupa num painel de
    /// `largura`, e a largura que cabia.
    fn ocupada(largura: f32, filtros: usize) -> (f32, f32) {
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
                    let mut escolhas = vec![Some(0_u8); filtros];
                    let usada = ui
                        .scope(|ui| {
                            let mut barra = BarraFiltros::nova(&mut busca)
                                .marcador("Buscar por nome, descrição, categoria ou origem");
                            for (i, escolha) in escolhas.iter_mut().enumerate() {
                                barra = barra.filtro(move |ui| {
                                    SeletorOpcao::novo(format!("Filtro {i}"), escolha)
                                        .sem_rotulo()
                                        .opcoes(vec![(0, "Todas as categorias")])
                                        .mostrar(ui);
                                });
                            }
                            barra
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
            let (usada, cabe) = ocupada(largura, 1);
            assert!(usada <= cabe + 0.5, "{largura}: usou {usada} de {cabe}");
        }
    }

    #[test]
    fn a_busca_cede_antes_dos_filtros() {
        // Folga: tudo no tamanho cheio.
        assert_eq!(larguras(1500.0, 3), (LARGURA_BUSCA, LARGURA_FILTRO));
        assert_eq!(larguras(800.0, 1), (LARGURA_BUSCA, LARGURA_FILTRO));
        // Três filtros em ~990: a busca encolhe e os filtros ficam inteiros.
        let (busca, filtro) = larguras(990.0, 3);
        assert!(
            (LARGURA_BUSCA_MINIMA..LARGURA_BUSCA).contains(&busca),
            "{busca}"
        );
        assert!((filtro - LARGURA_FILTRO).abs() < 0.01, "{filtro}");
        // Mais apertado: a busca no mínimo e os filtros cedendo, nunca abaixo do mínimo.
        let (busca, filtro) = larguras(850.0, 3);
        assert!((busca - LARGURA_BUSCA_MINIMA).abs() < 0.01, "{busca}");
        assert!(
            (LARGURA_FILTRO_MINIMA..LARGURA_FILTRO).contains(&filtro),
            "{filtro}"
        );
        assert!((larguras(300.0, 3).1 - LARGURA_FILTRO_MINIMA).abs() < 0.01);
    }

    #[test]
    fn tres_filtros_cabem_na_lista_de_uma_tela_de_1280() {
        // ~990 px é o que sobra para a lista numa tela de 1280 com o menu aberto.
        for largura in [1000.0, 1300.0] {
            let (usada, cabe) = ocupada(largura, 3);
            assert!(usada <= cabe + 0.5, "{largura}: usou {usada} de {cabe}");
        }
    }
}
