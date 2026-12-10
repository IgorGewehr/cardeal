//! Camada 3 (organisms) — `PreviaRelatorio`: a tabela de um relatório **como vai sair no PDF**,
//! mostrada no próprio sistema antes de gerar o arquivo.
//!
//! É uma tabela de leitura: colunas com peso (as de número ficam à direita), linhas em destaque
//! (cabeçalho de grupo, total) e recuo na primeira coluna. Diferente da [`Grade`](super::Grade),
//! que é a listagem de registros (ordenável, com ações), aqui os títulos são do relatório — texto
//! que muda com o filtro — e não há seleção nem clique.

use egui::{Align, Layout, Stroke, Ui};
use egui_extras::{Column, TableBuilder};

use crate::atoms::Rotulo;
use crate::tokens::{Espaco, Raio, TemaUi};

/// Uma coluna da prévia: o título, o peso na largura e se é número (à direita).
#[derive(Debug, Clone)]
pub struct ColunaPrevia {
    /// O título.
    pub titulo: String,
    /// O peso na repartição da largura.
    pub peso: f32,
    /// Número: o conteúdo vai à direita.
    pub numero: bool,
}

/// Uma linha da prévia.
#[derive(Debug, Clone)]
pub struct LinhaPrevia {
    /// O texto de cada célula, já formatado.
    pub celulas: Vec<String>,
    /// Em negrito (cabeçalho de grupo, total).
    pub destaque: bool,
    /// O recuo da primeira coluna, em níveis.
    pub recuo: u8,
}

/// A tabela de um relatório, de leitura.
#[must_use]
pub struct PreviaRelatorio<'a> {
    colunas: &'a [ColunaPrevia],
    linhas: &'a [LinhaPrevia],
    id_salt: &'a str,
    vazio: String,
    altura: f32,
}

impl<'a> PreviaRelatorio<'a> {
    /// Uma prévia das colunas e linhas dadas. `id_salt` distingue prévias na mesma tela.
    pub fn nova(colunas: &'a [ColunaPrevia], linhas: &'a [LinhaPrevia], id_salt: &'a str) -> Self {
        Self {
            colunas,
            linhas,
            id_salt,
            vazio: "Nada no período e nos filtros escolhidos.".to_owned(),
            altura: 360.0,
        }
    }

    /// O texto quando não há linhas.
    pub fn vazio(mut self, texto: impl Into<String>) -> Self {
        self.vazio = texto.into();
        self
    }

    /// A altura da área da tabela (ela rola por dentro).
    pub const fn altura(mut self, px: f32) -> Self {
        self.altura = px;
        self
    }

    /// Desenha a tabela.
    pub fn mostrar(self, ui: &mut Ui) {
        let cores = ui.cores();
        if self.linhas.is_empty() || self.colunas.is_empty() {
            ui.add_space(Espaco::E24);
            ui.vertical_centered(|ui| ui.add(Rotulo::apoio(self.vazio.clone())));
            ui.add_space(Espaco::E24);
            return;
        }
        let total: f32 = self.colunas.iter().map(|c| c.peso.max(0.1)).sum();
        // A moldura tem margem de cada lado, a rolagem uma barra e cada coluna um vão.
        #[allow(clippy::cast_precision_loss)]
        let vaos = ui.spacing().item_spacing.x * self.colunas.len().saturating_sub(1) as f32;
        let util = (ui.available_width() - Espaco::E8 * 2.0 - 16.0 - vaos).max(200.0);
        egui::Frame::none()
            .fill(cores.superficie)
            .stroke(Stroke::new(1.0_f32, cores.borda))
            .rounding(Raio::CARTAO)
            .inner_margin(egui::Margin::symmetric(Espaco::E8, 0.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut tabela = TableBuilder::new(ui)
                    .id_salt(("previa-relatorio", self.id_salt))
                    .striped(true)
                    .vscroll(true)
                    .max_scroll_height(self.altura)
                    .cell_layout(Layout::left_to_right(Align::Center));
                for c in self.colunas {
                    tabela = tabela.column(Column::exact(util * c.peso.max(0.1) / total));
                }
                tabela
                    .header(Espaco::E32, |mut cab| {
                        for c in self.colunas {
                            cab.col(|ui| {
                                let t = Rotulo::campo(c.titulo.clone());
                                if c.numero {
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.add(t);
                                    });
                                } else {
                                    ui.add(t);
                                }
                            });
                        }
                    })
                    .body(|corpo| {
                        corpo.rows(Espaco::E32, self.linhas.len(), |mut linha| {
                            let l = &self.linhas[linha.index()];
                            for (i, c) in self.colunas.iter().enumerate() {
                                let texto = l.celulas.get(i).cloned().unwrap_or_default();
                                linha.col(|ui| {
                                    let recuo = if i == 0 {
                                        Espaco::E16 * f32::from(l.recuo)
                                    } else {
                                        0.0
                                    };
                                    ui.add_space(recuo);
                                    let r = if l.destaque {
                                        Rotulo::campo(texto)
                                    } else {
                                        Rotulo::interface(texto)
                                    };
                                    if c.numero {
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.add(r);
                                            },
                                        );
                                    } else {
                                        ui.add(r);
                                    }
                                });
                            }
                        });
                    });
            });
    }
}
