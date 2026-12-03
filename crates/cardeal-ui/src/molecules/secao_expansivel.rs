//! Camada 2 (molecules) — `SecaoExpansivel`: um bloco de campos opcionais/secundários que
//! começa recolhido. `docs/12-ui-ux.md` §7 e a revisão de UI/UX de 2026-09-13: um formulário
//! de cadastro rápido (abrir OS, cadastrar produto) não deveria expor de cara os campos que
//! só importam às vezes (endereço do cliente, detalhes técnicos de uma peça) — eles ficam
//! aqui, a um clique de distância, sem competir visualmente com os poucos campos que de fato
//! bloqueiam o salvamento.
//!
//! Fino sobre `egui::CollapsingHeader`: só amarra a tipografia do título ao papel
//! `RotuloCampo` do design system (o padrão do egui usa o texto de corpo cru, fora da escala
//! do resto do formulário).

use egui::Ui;

use crate::tokens::{Papel, TemaUi};

/// Uma seção de formulário recolhível, com o título tipografado pelo design system.
#[must_use]
pub struct SecaoExpansivel {
    titulo: String,
    aberta_por_padrao: bool,
    forcar_aberta: bool,
}

impl SecaoExpansivel {
    /// Uma seção com o título dado, recolhida por padrão.
    pub fn nova(titulo: impl Into<String>) -> Self {
        Self {
            titulo: titulo.into(),
            aberta_por_padrao: false,
            forcar_aberta: false,
        }
    }

    /// Começa aberta — para a seção opcional que ainda assim é preenchida com frequência.
    pub const fn aberta_por_padrao(mut self, v: bool) -> Self {
        self.aberta_por_padrao = v;
        self
    }

    /// Abre a seção neste quadro (e rola até ela), mesmo que o usuário a tenha fechado antes — para quem chega
    /// por um atalho que leva direto a ela (o "Editar" da linha de uma lista abre o diálogo com
    /// "Editar esta conta" já aberta). Passe `true` só no primeiro quadro: depois, o usuário
    /// volta a mandar.
    pub const fn forcar_aberta(mut self, v: bool) -> Self {
        self.forcar_aberta = v;
        self
    }

    /// Desenha a seção; `conteudo` monta os campos de dentro.
    pub fn mostrar(self, ui: &mut Ui, conteudo: impl FnOnce(&mut Ui)) {
        let cores = ui.cores();
        let forcar = self.forcar_aberta;
        // Rola até a seção enquanto ela abre (a animação cresce em alguns quadros: rolar só no
        // primeiro para antes, com o corpo ainda fechado). Num diálogo comprido ela pode estar
        // fora da vista, e quem pediu para abri-la precisa vê-la.
        let rolar_id = ui.make_persistent_id(("secao-expansivel-rolar", &self.titulo));
        if forcar {
            ui.data_mut(|d| d.insert_temp(rolar_id, true));
        }
        let r = egui::CollapsingHeader::new(
            egui::RichText::new(self.titulo.clone())
                .font(Papel::RotuloCampo.font_id())
                .color(cores.texto),
        )
        .icon(chevron)
        .id_salt(("secao-expansivel", self.titulo))
        .default_open(self.aberta_por_padrao)
        .open(forcar.then_some(true))
        .show(ui, conteudo);
        if ui.data(|d| d.get_temp::<bool>(rolar_id)).unwrap_or(false) {
            r.header_response.scroll_to_me(Some(egui::Align::TOP));
            if r.openness >= 1.0 {
                ui.data_mut(|d| d.remove::<bool>(rolar_id));
            } else {
                ui.ctx().request_repaint();
            }
        }
    }
}

/// A seta da seção: um chevron de traço (o mesmo desenho do `BotaoChevron`) que gira de `›`
/// para `⌄` ao abrir — no lugar do triângulo cheio do egui, que destoava do resto.
fn chevron(ui: &mut Ui, abertura: f32, resposta: &egui::Response) {
    let cor = if resposta.hovered() {
        ui.cores().rubro
    } else {
        ui.cores().texto_medio
    };
    let c = resposta.rect.center();
    let angulo = abertura * std::f32::consts::FRAC_PI_2;
    let (sen, cos) = angulo.sin_cos();
    let girar = |x: f32, y: f32| egui::pos2(c.x + x * cos - y * sen, c.y + x * sen + y * cos);
    // Um `›` de 3,5 × 7 px, girado 90° quando aberta.
    let pontos = vec![girar(-1.75, -3.5), girar(1.75, 0.0), girar(-1.75, 3.5)];
    ui.painter()
        .add(egui::Shape::line(pontos, egui::Stroke::new(1.75_f32, cor)));
}
