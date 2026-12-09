//! Camada 2 (molecules) — `IndicadorPassos`: em que passo de um fluxo de várias etapas a pessoa
//! está (a configuração inicial; depois abertura de caixa, inventário). Uma fileira de marcas
//! numeradas ligadas por um traço, nas cores da `LinhaDoTempo`: as feitas com um visto na cor
//! positiva, a atual na cor da marca, as que faltam vazadas.
//!
//! **Nunca quebra em duas linhas.** Se os nomes não cabem, só o passo atual mostra o nome; os
//! outros ficam no número, e o nome aparece ao passar o ponteiro. Uma fileira de etiquetas que
//! quebrava deixava o último passo ("9 Pronto") sozinho na segunda linha numa tela de 1280.

use egui::{Rect, Response, Sense, Stroke, Ui, Vec2, Widget, WidgetInfo, WidgetType};

use crate::tokens::{Espaco, Papel, Rubro, TemaUi};

/// O diâmetro da marca de cada passo.
const LADO_MARCA: f32 = 20.0;
/// O traço entre dois passos: o comprimento com os nomes e o mínimo quando aperta.
const TRACO_CHEIO: f32 = Espaco::E16;
const TRACO_MINIMO: f32 = Espaco::E4;
/// O vão de cada lado do traço, e entre a marca e o nome.
const VAO: f32 = Espaco::E8;
const ESPESSURA: f32 = 1.5;

/// A fileira de passos.
#[must_use]
pub struct IndicadorPassos<'a> {
    nomes: &'a [&'a str],
    atual: usize,
}

impl<'a> IndicadorPassos<'a> {
    /// Os passos, na ordem, e o índice (a partir de 0) do atual. Os anteriores contam como
    /// feitos; um `atual` além do último marca todos como feitos.
    pub const fn novo(nomes: &'a [&'a str], atual: usize) -> Self {
        Self { nomes, atual }
    }
}

/// Como a fileira cabe em `disponivel`: se todos os passos mostram o nome e o comprimento do
/// traço. `larguras` são as dos nomes, já medidos.
fn arranjo(larguras: &[f32], atual: usize, disponivel: f32) -> (bool, f32) {
    let n = larguras.len();
    if n < 2 {
        return (true, TRACO_CHEIO);
    }
    #[allow(clippy::cast_precision_loss)]
    let (passos, tracos) = (n as f32, (n - 1) as f32);
    let fixo = passos * LADO_MARCA + tracos * 2.0 * VAO;
    let nomes: f32 = larguras.iter().map(|w| w + VAO).sum();
    if fixo + nomes + tracos * TRACO_CHEIO <= disponivel {
        return (true, TRACO_CHEIO);
    }
    let so_o_atual = larguras.get(atual).map_or(0.0, |w| w + VAO);
    let sobra = (disponivel - fixo - so_o_atual) / tracos;
    (false, sobra.clamp(TRACO_MINIMO, TRACO_CHEIO))
}

impl Widget for IndicadorPassos<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let cores = ui.cores();
        let total = self.nomes.len();
        let galerias: Vec<_> = self
            .nomes
            .iter()
            .enumerate()
            .map(|(i, nome)| {
                let cor = match i.cmp(&self.atual) {
                    std::cmp::Ordering::Less => cores.texto_medio,
                    std::cmp::Ordering::Equal => cores.texto_forte,
                    std::cmp::Ordering::Greater => cores.texto_fraco,
                };
                ui.painter()
                    .layout_no_wrap((*nome).to_owned(), Papel::RotuloCampo.font_id(), cor)
            })
            .collect();
        let larguras: Vec<f32> = galerias.iter().map(|g| g.size().x).collect();
        let (com_nomes, traco) = arranjo(&larguras, self.atual, ui.available_width());

        let mostra_nome = |i: usize| com_nomes || i == self.atual;
        #[allow(clippy::cast_precision_loss)]
        let largura = total as f32 * LADO_MARCA
            + (0..total)
                .filter(|&i| mostra_nome(i))
                .map(|i| larguras[i] + VAO)
                .sum::<f32>()
            + total.saturating_sub(1) as f32 * (2.0 * VAO + traco);
        let (rect, resposta) =
            ui.allocate_exact_size(Vec2::new(largura, LADO_MARCA), Sense::hover());
        let atual_nome = self.nomes.get(self.atual).copied().unwrap_or_default();
        resposta.widget_info(|| {
            WidgetInfo::labeled(
                WidgetType::Label,
                true,
                format!(
                    "Passo {} de {total}: {atual_nome}",
                    self.atual.min(total) + 1
                ),
            )
        });
        if !ui.is_rect_visible(rect) {
            return resposta;
        }

        let pintor = ui.painter_at(rect.expand(ESPESSURA));
        let meio = rect.center().y;
        let mut cursor = rect.left();
        for (i, galeria) in galerias.into_iter().enumerate() {
            let centro = egui::pos2(cursor + LADO_MARCA / 2.0, meio);
            pintar_marca(&pintor, &cores, centro, i + 1, i.cmp(&self.atual));
            let nome = self.nomes[i];
            if !mostra_nome(i) {
                // Sem o nome na fileira, ele aparece sob o ponteiro.
                let marca = Rect::from_center_size(centro, Vec2::splat(LADO_MARCA));
                let _ = ui
                    .interact(marca, resposta.id.with(i), Sense::hover())
                    .on_hover_text(nome);
            }
            cursor += LADO_MARCA;
            if mostra_nome(i) {
                cursor += VAO;
                let topo = meio - galeria.size().y / 2.0;
                pintor.galley(egui::pos2(cursor, topo), galeria, cores.texto);
                cursor += larguras[i];
            }
            if i + 1 < total {
                cursor += VAO;
                let cor = if i < self.atual {
                    cores.positivo
                } else {
                    cores.borda_forte
                };
                pintor.line_segment(
                    [egui::pos2(cursor, meio), egui::pos2(cursor + traco, meio)],
                    Stroke::new(ESPESSURA, cor),
                );
                cursor += traco + VAO;
            }
        }
        resposta
    }
}

/// A marca de um passo: feito (visto na cor positiva), atual (número na cor da marca) ou
/// pendente (número num círculo vazado).
fn pintar_marca(
    pintor: &egui::Painter,
    cores: &crate::tokens::Cores,
    centro: egui::Pos2,
    numero: usize,
    situacao: std::cmp::Ordering,
) {
    let raio = LADO_MARCA / 2.0;
    let fonte = Papel::Sobrelinha.font_id();
    let meio = egui::Align2::CENTER_CENTER;
    match situacao {
        std::cmp::Ordering::Less => {
            pintor.circle_filled(centro, raio, cores.positivo);
            let inicio = centro + Vec2::new(-4.0, 0.5);
            let dobra = centro + Vec2::new(-1.0, 3.5);
            let ponta = centro + Vec2::new(4.5, -3.0);
            let visto = Stroke::new(1.8_f32, Rubro::CONTRASTE);
            pintor.line_segment([inicio, dobra], visto);
            pintor.line_segment([dobra, ponta], visto);
        }
        std::cmp::Ordering::Equal => {
            pintor.circle_filled(centro, raio, cores.rubro);
            pintor.text(centro, meio, numero.to_string(), fonte, Rubro::CONTRASTE);
        }
        std::cmp::Ordering::Greater => {
            let traco = Stroke::new(ESPESSURA, cores.borda_forte);
            pintor.circle_stroke(centro, raio - ESPESSURA / 2.0, traco);
            pintor.text(centro, meio, numero.to_string(), fonte, cores.texto_fraco);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const NOVE: [f32; 9] = [60.0, 90.0, 80.0, 140.0, 120.0, 45.0, 40.0, 55.0, 50.0];

    /// A largura que a fileira ocupa com o arranjo escolhido.
    fn ocupada(larguras: &[f32], atual: usize, disponivel: f32) -> f32 {
        let (com_nomes, traco) = arranjo(larguras, atual, disponivel);
        let n = larguras.len();
        #[allow(clippy::cast_precision_loss)]
        let base = n as f32 * LADO_MARCA + (n - 1) as f32 * (2.0 * VAO + traco);
        let nomes: f32 = larguras
            .iter()
            .enumerate()
            .filter(|&(i, _)| com_nomes || i == atual)
            .map(|(_, w)| w + VAO)
            .sum();
        base + nomes
    }

    #[test]
    fn com_espaco_todos_os_passos_mostram_o_nome() {
        assert_eq!(arranjo(&NOVE, 2, 2000.0), (true, TRACO_CHEIO));
    }

    #[test]
    fn sem_espaco_so_o_atual_mostra_o_nome_e_a_fileira_cabe() {
        for disponivel in [500.0, 700.0, 900.0] {
            let (com_nomes, _) = arranjo(&NOVE, 3, disponivel);
            assert!(!com_nomes, "{disponivel}");
            let usada = ocupada(&NOVE, 3, disponivel);
            assert!(usada <= disponivel + 0.5, "{disponivel}: usou {usada}");
        }
    }

    #[test]
    fn um_passo_so_nao_divide_por_zero() {
        assert_eq!(arranjo(&[80.0], 0, 10.0), (true, TRACO_CHEIO));
    }
}
