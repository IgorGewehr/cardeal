//! Camada 3 (organisms) — `GraficoBarras`: barras verticais agrupadas para as telas de
//! análise (`docs/modulos/financeiro.md` §11.9). Sem biblioteca externa — `egui::Painter`
//! puro, tokens do tema, grade leve e rótulo no hover.
//!
//! Genérico sobre o domínio: recebe rótulos do eixo X e uma ou mais [`SerieBarras`]
//! (rótulo + cor + um valor por categoria) e devolve nada — é leitura.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use cardeal_kernel::Dinheiro;
use egui::{Color32, Rect, Sense, Ui};

use crate::atoms::{Rotulo, Tom, ValorDinheiro};
use crate::tokens::{suave, Papel, Raio, TemaUi};

/// Uma série de valores — uma barra por categoria do eixo X.
pub struct SerieBarras {
    /// O nome exibido na legenda.
    pub rotulo: String,
    /// A cor de preenchimento das barras desta série.
    pub cor: Color32,
    /// Um valor por categoria, na mesma ordem do eixo X. Valores faltando contam como zero.
    pub valores: Vec<f64>,
}

/// Barras verticais agrupadas por categoria.
#[must_use]
pub struct GraficoBarras<'a> {
    eixo_x: &'a [String],
    series: &'a [SerieBarras],
    altura: f32,
    /// Formata os rótulos do eixo Y e do hover como dinheiro (milhares com `k`).
    moeda: bool,
    /// Uma série desenhada como linha por cima das barras (o saldo do mês sobre recebido ×
    /// pago). Pode ser negativa: o eixo desce abaixo de zero para caber.
    linha: Option<&'a SerieBarras>,
}

impl<'a> GraficoBarras<'a> {
    /// Um gráfico com as categorias e séries dadas, 240px de altura.
    pub const fn novo(eixo_x: &'a [String], series: &'a [SerieBarras]) -> Self {
        Self {
            eixo_x,
            series,
            altura: 240.0,
            moeda: true,
            linha: None,
        }
    }

    /// Sobrepõe uma série como linha com pontos (ex.: o saldo líquido de cada mês).
    pub const fn linha(mut self, serie: &'a SerieBarras) -> Self {
        self.linha = Some(serie);
        self
    }

    /// Ajusta a altura total (inclui eixo e legenda).
    pub const fn altura(mut self, px: f32) -> Self {
        self.altura = px;
        self
    }

    /// Rótulos numéricos crus em vez de dinheiro.
    pub const fn numerico(mut self) -> Self {
        self.moeda = false;
        self
    }

    /// Desenha o gráfico ocupando toda a largura disponível.
    #[allow(clippy::too_many_lines)]
    pub fn mostrar(self, ui: &mut Ui) {
        let cores = ui.cores();
        // As barras crescem da linha de base ao aparecer pela primeira vez (Pilar I: anima
        // uma vez e dorme — `animate_bool` com alvo fixo `true` não re-anima em revisitas).
        let crescer = suave(ui.ctx().animate_bool_with_time(
            ui.id().with("grafico-crescer"),
            true,
            0.5_f32,
        ));
        let largura = ui.available_width().max(1.0);
        let n_legenda = self.series.len() + usize::from(self.linha.is_some());
        let altura_legenda = if n_legenda > 1 { 22.0 } else { 4.0 };
        let (rect, _) = ui.allocate_exact_size(egui::vec2(largura, self.altura), Sense::hover());
        let p = ui.painter_at(rect);

        let gutter_e = 56.0_f32;
        let pad_topo = 8.0_f32;
        let pad_base = 22.0_f32;
        let plot = Rect::from_min_max(
            egui::pos2(rect.left() + gutter_e, rect.top() + pad_topo),
            egui::pos2(
                rect.right() - 8.0,
                rect.bottom() - pad_base - altura_legenda,
            ),
        );
        if plot.width() < 1.0 || plot.height() < 1.0 {
            return;
        }

        // Máximo "bonito" para o topo do eixo; o piso desce abaixo de zero só se a linha
        // tiver valor negativo (as barras são sempre de zero para cima).
        let valores_linha = self.linha.map_or(&[][..], |l| l.valores.as_slice());
        let bruto = self
            .series
            .iter()
            .flat_map(|s| s.valores.iter().copied())
            .chain(valores_linha.iter().copied())
            .fold(0.0_f64, f64::max)
            .max(1.0);
        let teto = teto_bonito(bruto);
        let minimo = valores_linha.iter().copied().fold(0.0_f64, f64::min);
        let piso = if minimo < 0.0 {
            -teto_bonito(-minimo)
        } else {
            0.0
        };
        let faixa = (teto - piso).max(1.0);
        let y_de = |v: f64| plot.bottom() - (((v - piso) / faixa) as f32) * plot.height();
        let base = y_de(0.0);

        // Grade + rótulos do eixo Y (4 divisões).
        for i in 0..=4 {
            let f = f64::from(i) / 4.0;
            let y = plot.bottom() - (f as f32) * plot.height();
            p.hline(
                plot.left()..=plot.right(),
                y,
                egui::Stroke::new(1.0_f32, mistura_local(cores.borda, cores.superficie, 0.4)),
            );
            let valor = piso + faixa * f;
            p.text(
                egui::pos2(plot.left() - 8.0, y),
                egui::Align2::RIGHT_CENTER,
                if self.moeda {
                    rotulo_moeda(valor)
                } else {
                    format!("{valor:.0}")
                },
                Papel::Apoio.font_id(),
                cores.texto_fraco,
            );
        }

        // Barras.
        let n_cat = self.eixo_x.len().max(1);
        let larg_slot = plot.width() / n_cat as f32;
        let n_series = self.series.len().max(1) as f32;
        let larg_grupo = (larg_slot * 0.62).max(6.0);
        let larg_barra = (larg_grupo / n_series - 3.0).max(3.0);

        // Rótulos do eixo X que não cabem no espaço de cada grupo (12 meses numa coluna
        // estreita) se atropelavam: mostra um a cada `passo`, sempre incluindo o último.
        let maior_rotulo = self
            .eixo_x
            .iter()
            .map(|r| {
                p.layout_no_wrap(r.clone(), Papel::Apoio.font_id(), cores.texto_medio)
                    .size()
                    .x
            })
            .fold(0.0_f32, f32::max);
        let passo = ((maior_rotulo + 8.0) / larg_slot).ceil().max(1.0) as usize;
        let ultimo = self.eixo_x.len().saturating_sub(1);
        for (ci, rotulo_x) in self.eixo_x.iter().enumerate() {
            let cx = plot.left() + larg_slot * (ci as f32 + 0.5);
            let grupo_esq = cx - larg_grupo / 2.0;
            for (si, serie) in self.series.iter().enumerate() {
                let v = serie.valores.get(ci).copied().unwrap_or(0.0).max(0.0);
                let h = (base - y_de(v)).max(0.0) * crescer;
                let x0 = grupo_esq + si as f32 * (larg_barra + 3.0);
                let barra =
                    Rect::from_min_max(egui::pos2(x0, base - h), egui::pos2(x0 + larg_barra, base));
                let arred = egui::Rounding {
                    nw: 3.0,
                    ne: 3.0,
                    sw: 0.0,
                    se: 0.0,
                };
                p.rect_filled(barra, arred, serie.cor);
                let alvo = barra.expand2(egui::vec2(1.5, 0.0));
                let resp = ui.interact(
                    alvo,
                    ui.id().with(("grafico-barra", ci, si)),
                    Sense::hover(),
                );
                if resp.hovered() {
                    p.rect_filled(barra, arred, serie.cor.gamma_multiply(1.2));
                    let dica = if self.moeda {
                        rotulo_moeda_exato(v)
                    } else {
                        format!("{v:.0}")
                    };
                    resp.on_hover_text(format!("{} · {dica}", serie.rotulo));
                }
            }
            if (ultimo - ci) % passo == 0 {
                p.text(
                    egui::pos2(cx, plot.bottom() + 6.0),
                    egui::Align2::CENTER_TOP,
                    rotulo_x,
                    Papel::Apoio.font_id(),
                    cores.texto_medio,
                );
            }
        }

        // Linha de base (o zero).
        p.hline(
            plot.left()..=plot.right(),
            base,
            egui::Stroke::new(1.0_f32, cores.borda),
        );

        // A linha sobreposta: um ponto por categoria, no centro do grupo de barras.
        if let Some(linha) = self.linha {
            let pontos: Vec<egui::Pos2> = (0..self.eixo_x.len())
                .map(|ci| {
                    let v = linha.valores.get(ci).copied().unwrap_or(0.0);
                    let cx = plot.left() + larg_slot * (ci as f32 + 0.5);
                    egui::pos2(cx, base + (y_de(v) - base) * crescer)
                })
                .collect();
            p.add(egui::Shape::line(
                pontos.clone(),
                egui::Stroke::new(2.0_f32, linha.cor),
            ));
            for (ci, ponto) in pontos.iter().enumerate() {
                p.circle(
                    *ponto,
                    3.5,
                    cores.superficie,
                    egui::Stroke::new(2.0_f32, linha.cor),
                );
                let resp = ui.interact(
                    Rect::from_center_size(*ponto, egui::vec2(14.0, 14.0)),
                    ui.id().with(("grafico-linha", ci)),
                    Sense::hover(),
                );
                if resp.hovered() {
                    let v = linha.valores.get(ci).copied().unwrap_or(0.0);
                    let dica = if self.moeda {
                        rotulo_moeda_exato(v)
                    } else {
                        format!("{v:.0}")
                    };
                    resp.on_hover_text(format!("{} · {dica}", linha.rotulo));
                }
            }
        }

        // Legenda.
        if n_legenda > 1 {
            let mut x = plot.left();
            let y = rect.bottom() - altura_legenda / 2.0;
            if let Some(linha) = self.linha {
                p.line_segment(
                    [egui::pos2(x, y), egui::pos2(x + 12.0, y)],
                    egui::Stroke::new(2.0_f32, linha.cor),
                );
                let galley = p.layout_no_wrap(
                    linha.rotulo.clone(),
                    Papel::Apoio.font_id(),
                    cores.texto_medio,
                );
                let largura_txt = galley.size().x;
                p.galley(
                    egui::pos2(x + 16.0, y - galley.size().y / 2.0),
                    galley,
                    cores.texto_medio,
                );
                x += 16.0 + largura_txt + 18.0;
            }
            for serie in self.series {
                let quad = Rect::from_center_size(egui::pos2(x + 6.0, y), egui::vec2(10.0, 10.0));
                p.rect_filled(quad, Raio::CAMPO, serie.cor);
                let galley = p.layout_no_wrap(
                    serie.rotulo.clone(),
                    Papel::Apoio.font_id(),
                    cores.texto_medio,
                );
                let largura_txt = galley.size().x;
                p.galley(
                    egui::pos2(x + 16.0, y - galley.size().y / 2.0),
                    galley,
                    cores.texto_medio,
                );
                x += 16.0 + largura_txt + 18.0;
            }
        }
    }
}

/// Uma linha de [`GraficoBarrasHorizontais`] — um rótulo (ex.: categoria) e um valor, que
/// pode ser negativo (a cor segue o sinal: positivo/negativo do tema, mesma leitura que o
/// resto do app já usa para dinheiro).
pub struct ItemBarraHorizontal {
    /// O rótulo da linha (ex.: nome da categoria).
    pub rotulo: String,
    /// O valor — negativo pinta a barra na cor negativa do tema.
    pub valor: f64,
    /// O tom da barra. `None`: pelo sinal (verde ▲ entra, vermelho ▼ sai). Com tom, o valor sai
    /// na cor do texto e sem seta — para magnitudes, em que "subiu/desceu" não quer dizer nada
    /// (ex.: o dinheiro por tempo de atraso, que esquenta de cor conforme envelhece).
    pub tom: Option<Tom>,
}

/// O texto do valor de uma linha, como o `ValorDinheiro` o escreve (com ou sem a seta).
fn texto_do_valor(item: &ItemBarraHorizontal) -> (Dinheiro, String) {
    #[allow(clippy::cast_possible_truncation)]
    let valor = Dinheiro::centavos((item.valor * 100.0).round() as i64);
    let seta = match (item.tom, valor.sinal()) {
        (None, cardeal_kernel::Sinal::Positivo) => "\u{25B2} ",
        (None, cardeal_kernel::Sinal::Negativo) => "\u{25BC} ",
        _ => "",
    };
    (valor, format!("{seta}{}", valor.formatar_com_simbolo()))
}

/// Barras horizontais rankeadas — a forma certa para comparar magnitude entre poucas
/// categorias nomeadas (`docs/12-ui-ux.md`; evita rosca/pizza, ruim para comparar valores).
/// Sem biblioteca externa, mesmo estilo pintado à mão de [`GraficoBarras`].
#[must_use]
pub struct GraficoBarrasHorizontais<'a> {
    itens: &'a [ItemBarraHorizontal],
    altura_linha: f32,
}

impl<'a> GraficoBarrasHorizontais<'a> {
    /// Um gráfico com as linhas dadas, na ordem recebida (o chamador decide o ranking).
    pub const fn novo(itens: &'a [ItemBarraHorizontal]) -> Self {
        Self {
            itens,
            altura_linha: 28.0,
        }
    }

    /// Desenha o gráfico ocupando toda a largura disponível.
    pub fn mostrar(self, ui: &mut Ui) {
        let cores = ui.cores();
        if self.itens.is_empty() {
            return;
        }
        let crescer = suave(ui.ctx().animate_bool_with_time(
            ui.id().with("grafico-h-crescer"),
            true,
            0.5_f32,
        ));
        let teto = self
            .itens
            .iter()
            .map(|i| i.valor.abs())
            .fold(0.0_f64, f64::max)
            .max(1.0);

        // A coluna do rótulo é a do maior rótulo (até 30% da largura; passou disso, quebra a
        // linha), e toda barra começa nela. Antes, cada barra começava onde o seu rótulo
        // acabava e "Mais de 90 dias" empurrava a sua para a direita.
        let largura_rotulo = self
            .itens
            .iter()
            .map(|i| {
                ui.painter()
                    .layout_no_wrap(i.rotulo.clone(), Papel::Interface.font_id(), cores.texto)
                    .size()
                    .x
            })
            .fold(0.0_f32, f32::max)
            .min(ui.available_width() * 0.3);
        // A coluna do valor cabe o maior valor: com 96 px fixos, "▲ R$ 92.125,00" invadia a
        // barra cheia.
        let largura_valor = self
            .itens
            .iter()
            .map(|i| {
                ui.painter()
                    .layout_no_wrap(texto_do_valor(i).1, Papel::Numero.font_id(), cores.texto)
                    .size()
                    .x
            })
            .fold(96.0_f32, f32::max);
        for item in self.itens {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(largura_rotulo, self.altura_linha),
                    egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                    |ui| {
                        ui.set_min_width(largura_rotulo);
                        ui.add(Rotulo::interface(item.rotulo.clone()).quebravel());
                    },
                );
                let cor = match item.tom {
                    // Neutro é o que não pede nada: o cinza do texto médio pesava como a barra
                    // mais importante.
                    Some(Tom::Neutro) => cores.texto_fraco,
                    Some(tom) => tom.cores(&cores).0,
                    None if item.valor < 0.0 => cores.negativo,
                    None => cores.positivo,
                };
                let largura_barra = ui.available_width() - largura_valor - 8.0;
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(largura_barra.max(1.0), self.altura_linha),
                    Sense::hover(),
                );
                let p = ui.painter_at(rect);
                p.rect_filled(
                    Rect::from_min_size(rect.min, egui::vec2(rect.width(), rect.height())),
                    Raio::ITEM,
                    mistura_local(cores.borda, cores.superficie, 0.5),
                );
                let frac = ((item.valor.abs() / teto) as f32 * crescer).clamp(0.0, 1.0);
                let preenchido =
                    Rect::from_min_size(rect.min, egui::vec2(rect.width() * frac, rect.height()));
                p.rect_filled(preenchido, Raio::ITEM, cor);
                let (valor, _) = texto_do_valor(item);
                ui.allocate_ui_with_layout(
                    egui::vec2(largura_valor, self.altura_linha),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        ui.add(if item.tom.is_some() {
                            ValorDinheiro::novo(valor)
                        } else {
                            ValorDinheiro::novo(valor).com_sinal()
                        });
                    },
                );
            });
            ui.add_space(4.0_f32);
        }
    }
}

pub(super) fn mistura_local(a: Color32, b: Color32, t: f32) -> Color32 {
    let a = egui::Rgba::from(a);
    let b = egui::Rgba::from(b);
    Color32::from(a * (1.0 - t) + b * t)
}

/// Arredonda `v` para cima até 1/2/5 × 10ⁿ — um topo de eixo legível.
pub(super) fn teto_bonito(v: f64) -> f64 {
    if v <= 0.0 {
        return 1.0;
    }
    let exp = v.log10().floor();
    let base = 10.0_f64.powf(exp_ou_zero(exp));
    let norm = v / base;
    let passo = if norm <= 1.0 {
        1.0
    } else if norm <= 2.0 {
        2.0
    } else if norm <= 5.0 {
        5.0
    } else {
        10.0
    };
    passo * base
}

fn exp_ou_zero(e: f64) -> f64 {
    if e.is_finite() {
        e
    } else {
        0.0
    }
}

/// Rótulo de eixo — `v` em reais. Milhares viram `k`.
pub(super) fn rotulo_moeda(v: f64) -> String {
    if v.abs() >= 10_000.0 {
        format!("{:.0}k", v / 1000.0)
    } else if v.abs() >= 1000.0 {
        format!("{:.1}k", v / 1000.0)
    } else {
        format!("{v:.0}")
    }
}

/// Rótulo de hover — `v` em reais, com símbolo e centavos.
pub(super) fn rotulo_moeda_exato(v: f64) -> String {
    format!("R$ {v:.2}")
}
