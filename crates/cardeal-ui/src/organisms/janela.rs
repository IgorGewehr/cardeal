//! Camada 3 (organisms) — `Janela`: o desenho do **shell** da janela sem decoração nativa
//! (`with_decorations(false)`): a barra de título com arrastar, duplo-clique e os três botões,
//! e as molduras dos painéis, cujos cantos externos acompanham o raio da janela.
//!
//! Vive no design system porque é aparência (cor, raio, altura), não lógica de tela — e o ADR-0015
//! não abre exceção para o `main.rs`.
//!
//! Os cantos: a barra de título arredonda os de cima; a sidebar, o canto inferior esquerdo; o
//! painel central, o inferior direito (e o esquerdo quando não há sidebar).
//!
//! A barra aceita uma [`AcaoDaBarra`] à esquerda dos botões da janela — o aviso de versão nova.
//! Fica ali porque vale para o app todo (não para a tela aberta) e porque ali ela não some
//! como uma notificação que passa.

use cardeal_modkit::Icone;
use egui::{Context, CursorIcon, Frame, Margin, Rounding, Sense, Ui};

use crate::atoms::{desenhar_icone, BotaoJanela, Rotulo, Spinner, TipoBotaoJanela};
use crate::tokens::{ativar, lerp_cor, Espaco, Mov, Papel, Raio, Tema, TemaUi};

/// Altura da pílula de ação: cabe na barra de 40px com folga dos dois lados, sem encostar.
const ALTURA_ACAO: f32 = 28.0;

/// Lado do ícone (ou do spinner) dentro da pílula.
const LADO_ICONE_ACAO: f32 = 14.0;

/// Vão entre o ícone e o rótulo da pílula.
const VAO_ICONE_ACAO: f32 = 6.0;

/// Uma ação na barra de título, à esquerda dos botões da janela: a pílula "Atualizar para
/// v0.3.0". No tint da marca — chama o olho sem competir com o botão primário da tela, que é
/// o único preenchido.
#[derive(Debug, Clone, Copy)]
#[must_use]
pub struct AcaoDaBarra<'a> {
    rotulo: &'a str,
    dica: Option<&'a str>,
    ocupada: bool,
}

impl<'a> AcaoDaBarra<'a> {
    /// Uma ação com o rótulo dado (verbo + objeto: "Atualizar para v0.3.0").
    pub const fn nova(rotulo: &'a str) -> Self {
        Self {
            rotulo,
            dica: None,
            ocupada: false,
        }
    }

    /// O que acontece ao clicar, mostrado ao parar o mouse em cima.
    pub const fn dica(mut self, dica: &'a str) -> Self {
        self.dica = Some(dica);
        self
    }

    /// Em andamento ("Baixando v0.3.0…"): um spinner no lugar do ícone e sem clique.
    pub const fn ocupada(mut self, ocupada: bool) -> Self {
        self.ocupada = ocupada;
        self
    }

    /// Desenha a pílula; devolve se foi clicada.
    fn mostrar(self, ui: &mut Ui) -> bool {
        let cores = ui.cores();
        let galley = ui.painter().layout_no_wrap(
            self.rotulo.to_owned(),
            Papel::RotuloCampo.font_id(),
            cores.rubro,
        );
        let largura =
            Espaco::E12 + LADO_ICONE_ACAO + VAO_ICONE_ACAO + galley.size().x + Espaco::E12;
        let sentido = if self.ocupada {
            Sense::hover()
        } else {
            Sense::click()
        };
        let (rect, mut resp) = ui.allocate_exact_size(egui::vec2(largura, ALTURA_ACAO), sentido);
        // O ícone e o spinner também são widgets; o realce vem do ponteiro sobre a pílula, não
        // do `hovered()` dela, para não piscar quando o mouse passa por cima do ícone.
        let sobre = !self.ocupada && ui.rect_contains_pointer(rect);
        let realce = ativar(ui, resp.id.with("realce"), sobre, Mov::RAPIDO);
        let pressao = ativar(
            ui,
            resp.id.with("pressao"),
            sobre && resp.is_pointer_button_down_on(),
            Mov::RAPIDO,
        );
        if ui.is_rect_visible(rect) {
            let fundo = lerp_cor(
                cores.rubro_ativo,
                cores.rubro,
                0.10_f32 * realce + 0.08_f32 * pressao,
            );
            ui.painter().rect_filled(rect, Raio::PILULA, fundo);
            let topo_icone = rect.center().y - LADO_ICONE_ACAO / 2.0;
            let caixa_icone = egui::Rect::from_min_size(
                egui::pos2(rect.left() + Espaco::E12, topo_icone),
                egui::Vec2::splat(LADO_ICONE_ACAO),
            );
            let mut icone = ui.new_child(egui::UiBuilder::new().max_rect(caixa_icone));
            if self.ocupada {
                icone.add(Spinner::novo().pequeno().cor(cores.rubro));
            } else {
                desenhar_icone(&mut icone, Icone::Baixar, LADO_ICONE_ACAO, cores.rubro);
            }
            let x_texto = caixa_icone.right() + VAO_ICONE_ACAO;
            let y_texto = rect.center().y - galley.size().y / 2.0;
            ui.painter()
                .galley(egui::pos2(x_texto, y_texto), galley, cores.rubro);
        }
        if !self.ocupada {
            resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        }
        if let Some(dica) = self.dica {
            resp = resp.on_hover_text(dica);
        }
        resp.clicked()
    }
}

/// O shell de uma janela sem decoração nativa.
#[derive(Debug, Clone, Copy)]
#[must_use]
pub struct Janela {
    raio: f32,
    altura_barra: f32,
}

impl Janela {
    /// Um shell com o raio dos cantos da janela e a altura da barra de título, em pixels.
    pub const fn nova(raio: f32, altura_barra: f32) -> Self {
        Self { raio, altura_barra }
    }

    /// A barra de título: logo, nome, o contexto (a empresa aberta, quando há uma), a ação
    /// (quando há uma) e minimizar/maximizar/fechar. Arrasta a janela, e o duplo-clique
    /// maximiza ou restaura. Sempre visível — inclusive antes do login.
    ///
    /// Devolve se a ação foi clicada neste quadro.
    pub fn barra_titulo(
        self,
        ctx: &Context,
        tema: Tema,
        logo: (&'static str, &'static [u8]),
        titulo: &str,
        contexto: Option<&str>,
        acao: Option<AcaoDaBarra<'_>>,
    ) -> bool {
        let cores = tema.cores();
        let mut acao_clicada = false;
        let raio = self.raio;
        egui::TopBottomPanel::top("barra_titulo")
            .exact_height(self.altura_barra)
            .frame(Frame::none().fill(cores.superficie_2).rounding(Rounding {
                nw: raio,
                ne: raio,
                sw: 0.0,
                se: 0.0,
            }))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                let resp = ui.interact(
                    rect,
                    egui::Id::new("arrastar-janela"),
                    egui::Sense::click_and_drag(),
                );
                let maximizada = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                if resp.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximizada));
                } else if resp.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.add_space(Espaco::E12);
                        ui.add(
                            egui::Image::from_bytes(logo.0, logo.1)
                                .max_height(20.0)
                                .fit_to_original_size(1.0),
                        );
                        ui.add_space(Espaco::E8);
                        ui.add(Rotulo::titulo_secao(titulo));
                        if let Some(contexto) = contexto.filter(|c| !c.trim().is_empty()) {
                            ui.add_space(Espaco::E8);
                            ui.add(Rotulo::apoio("/").cor(cores.borda_forte));
                            ui.add_space(Espaco::E8);
                            ui.add(Rotulo::apoio(contexto));
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            self.botoes(ui, ctx, maximizada);
                            if let Some(acao) = acao {
                                ui.add_space(Espaco::E12);
                                acao_clicada = acao.mostrar(ui);
                            }
                        });
                    });
                });
            });
        acao_clicada
    }

    /// Fechar, maximizar/restaurar e minimizar — da direita para a esquerda.
    fn botoes(self, ui: &mut egui::Ui, ctx: &Context, maximizada: bool) {
        let botao = |tipo| BotaoJanela::novo(tipo).altura(self.altura_barra);
        if ui.add(botao(TipoBotaoJanela::Fechar)).clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let tipo = if maximizada {
            TipoBotaoJanela::Restaurar
        } else {
            TipoBotaoJanela::Maximizar
        };
        if ui.add(botao(tipo)).clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximizada));
        }
        if ui.add(botao(TipoBotaoJanela::Minimizar)).clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    /// A moldura da sidebar: `superficie_2`, com o canto inferior esquerdo da janela (a sidebar
    /// é o rodapé esquerdo).
    pub fn moldura_sidebar(self, tema: Tema) -> Frame {
        Frame::none()
            .fill(tema.cores().superficie_2)
            .inner_margin(Margin::same(Espaco::E8))
            .rounding(Rounding {
                nw: 0.0,
                ne: 0.0,
                sw: self.raio,
                se: 0.0,
            })
    }

    /// A moldura do painel central: `fundo`, com o canto inferior direito da janela — e o
    /// esquerdo também, quando não há sidebar (`tem_sidebar == false`).
    pub fn moldura_conteudo(self, tema: Tema, tem_sidebar: bool) -> Frame {
        Frame::none()
            .fill(tema.cores().fundo)
            .inner_margin(Margin::same(Espaco::E24))
            .rounding(Rounding {
                nw: 0.0,
                ne: 0.0,
                sw: if tem_sidebar { 0.0 } else { self.raio },
                se: self.raio,
            })
    }
}
