//! Camada 3 (organisms) — `GraficoLinha`: uma linha ao longo do tempo com área sob a curva, em
//! duas partes — o que já aconteceu (linha cheia) e o que é projeção (tracejada, área mais
//! clara). É o "fluxo de caixa" do dashboard do Financeiro: 30 dias atrás e 60 à frente.
//! `egui::Painter` puro, tokens do tema, rótulo no hover (valor e data do ponto).
//!
//! Genérico sobre o domínio: um valor por ponto do eixo X, os rótulos do eixo e o índice
//! onde a projeção começa.

#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use egui::{Color32, Rect, Sense, Ui};

use super::grafico::{mistura_local, rotulo_moeda, rotulo_moeda_exato, teto_bonito};
use crate::tokens::{Papel, TemaUi};

/// Uma linha no tempo: realizado até `inicio_projecao`, projetado dali em diante.
#[must_use]
pub struct GraficoLinha<'a> {
    rotulos: &'a [String],
    valores: &'a [f64],
    inicio_projecao: usize,
    cor: Color32,
    altura: f32,
}

impl<'a> GraficoLinha<'a> {
    /// Um gráfico com um valor por rótulo. `inicio_projecao` é o índice do primeiro ponto
    /// projetado (igual ao tamanho de `valores` = nada projetado).
    pub const fn novo(
        rotulos: &'a [String],
        valores: &'a [f64],
        inicio_projecao: usize,
        cor: Color32,
    ) -> Self {
        Self {
            rotulos,
            valores,
            inicio_projecao,
            cor,
            altura: 220.0,
        }
    }

    /// Altura total (inclui o eixo X).
    pub const fn altura(mut self, px: f32) -> Self {
        self.altura = px;
        self
    }

    /// Desenha o gráfico ocupando toda a largura disponível.
    #[allow(clippy::too_many_lines)]
    pub fn mostrar(self, ui: &mut Ui) {
        let cores = ui.cores();
        let largura = ui.available_width().max(1.0);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(largura, self.altura), Sense::hover());
        let p = ui.painter_at(rect);
        let n = self.valores.len();
        let plot = Rect::from_min_max(
            egui::pos2(rect.left() + 56.0, rect.top() + 8.0),
            egui::pos2(rect.right() - 8.0, rect.bottom() - 22.0),
        );
        if n < 2 || plot.width() < 1.0 || plot.height() < 1.0 {
            return;
        }

        let maximo = self.valores.iter().copied().fold(f64::MIN, f64::max);
        let minimo = self.valores.iter().copied().fold(f64::MAX, f64::min);
        let teto = if maximo > 0.0 {
            teto_bonito(maximo)
        } else {
            0.0
        };
        let piso = if minimo < 0.0 {
            -teto_bonito(-minimo)
        } else {
            0.0
        };
        // Faixa sem folga nenhuma (tudo zero): dá um respiro para a linha não colar no eixo.
        let (piso, teto) = if (teto - piso) < 1.0 {
            (piso - 1.0, teto + 1.0)
        } else {
            (piso, teto)
        };
        let faixa = teto - piso;
        let y_de = |v: f64| plot.bottom() - (((v - piso) / faixa) as f32) * plot.height();
        let x_de = |i: usize| plot.left() + plot.width() * (i as f32) / ((n - 1) as f32);

        for i in 0..=4 {
            let f = f64::from(i) / 4.0;
            let y = plot.bottom() - (f as f32) * plot.height();
            p.hline(
                plot.left()..=plot.right(),
                y,
                egui::Stroke::new(1.0_f32, mistura_local(cores.borda, cores.superficie, 0.4)),
            );
            p.text(
                egui::pos2(plot.left() - 8.0, y),
                egui::Align2::RIGHT_CENTER,
                rotulo_moeda(piso + faixa * f),
                Papel::Apoio.font_id(),
                cores.texto_fraco,
            );
        }
        if piso < 0.0 {
            p.hline(
                plot.left()..=plot.right(),
                y_de(0.0),
                egui::Stroke::new(1.0_f32, cores.borda),
            );
        }

        let corte = self.inicio_projecao.min(n);
        let pontos: Vec<egui::Pos2> = (0..n)
            .map(|i| egui::pos2(x_de(i), y_de(self.valores[i])))
            .collect();
        // Realizado: do primeiro ponto até o último realizado; projeção parte do último
        // realizado, para a linha não ter vão no "hoje".
        let ate_hoje = corte.max(1).min(n);
        let real = &pontos[..ate_hoje];
        let proj = &pontos[ate_hoje.saturating_sub(1)..];

        let area = |trecho: &[egui::Pos2], cor: Color32| {
            if trecho.len() < 2 {
                return;
            }
            let base = plot.bottom();
            let mut malha = egui::epaint::Mesh::default();
            for par in trecho.windows(2) {
                let [a, b] = [par[0], par[1]];
                let i0 = malha.vertices.len() as u32;
                for pos in [a, b, egui::pos2(b.x, base), egui::pos2(a.x, base)] {
                    malha.colored_vertex(pos, cor);
                }
                malha.add_triangle(i0, i0 + 1, i0 + 2);
                malha.add_triangle(i0, i0 + 2, i0 + 3);
            }
            p.add(egui::Shape::mesh(malha));
        };
        area(real, self.cor.gamma_multiply(0.16));
        area(proj, self.cor.gamma_multiply(0.07));
        p.add(egui::Shape::line(
            real.to_vec(),
            egui::Stroke::new(2.0_f32, self.cor),
        ));
        for trecho in egui::Shape::dashed_line(proj, egui::Stroke::new(2.0_f32, self.cor), 6.0, 4.0)
        {
            p.add(trecho);
        }

        // "Hoje": uma marca vertical onde a projeção começa.
        if corte > 0 && corte < n {
            let x = x_de(corte - 1);
            p.vline(
                x,
                plot.top()..=plot.bottom(),
                egui::Stroke::new(1.0_f32, cores.texto_fraco.gamma_multiply(0.6)),
            );
            p.text(
                egui::pos2(x + 4.0, plot.top() + 2.0),
                egui::Align2::LEFT_TOP,
                "hoje",
                Papel::Apoio.font_id(),
                cores.texto_fraco,
            );
        }

        // Eixo X: sobe de rótulo em rótulo sem atropelar (um a cada `passo`).
        let maior = self
            .rotulos
            .iter()
            .map(|r| {
                p.layout_no_wrap(r.clone(), Papel::Apoio.font_id(), cores.texto_medio)
                    .size()
                    .x
            })
            .fold(0.0_f32, f32::max);
        let por_ponto = plot.width() / ((n - 1) as f32);
        let passo = (((maior + 14.0) / por_ponto).ceil().max(1.0)) as usize;
        for (i, r) in self.rotulos.iter().enumerate().take(n) {
            if i % passo == 0 {
                p.text(
                    egui::pos2(x_de(i), plot.bottom() + 6.0),
                    egui::Align2::CENTER_TOP,
                    r,
                    Papel::Apoio.font_id(),
                    cores.texto_medio,
                );
            }
        }

        // Hover: o ponto mais perto do mouse, com data e valor.
        if let Some(mouse) = resp.hover_pos().filter(|m| plot.contains(*m)) {
            let i = (((mouse.x - plot.left()) / por_ponto).round() as usize).min(n - 1);
            let ponto = pontos[i];
            p.circle(
                ponto,
                4.0,
                cores.superficie,
                egui::Stroke::new(2.0_f32, self.cor),
            );
            let rotulo = self.rotulos.get(i).map_or("", String::as_str);
            let tipo = if i >= corte { " (previsto)" } else { "" };
            resp.on_hover_text(format!(
                "{rotulo}{tipo} · {}",
                rotulo_moeda_exato(self.valores[i])
            ));
        }
    }
}
