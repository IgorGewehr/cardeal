//! Camada 3 (organisms) — `Sidebar`. `docs/12-ui-ux.md` §5.
//!
//! Navegação **agrupada** (referência: `develop/gestao-raiz`): o primeiro grupo sem título,
//! os demais com um título discreto. Cada entrada é uma
//! [`superficie_clicavel`](crate::atoms::superficie_clicavel) — a linha inteira responde ao
//! clique. Item ativo: fundo `rubro_ativo` (tint 10%) + barra `rubro` à esquerda + ícone e
//! texto na cor da marca.
//!
//! As entradas vêm de fora (do `Registro`/`Manifesto` dos módulos, nunca escritas à mão numa
//! tela — `docs/12-ui-ux.md` §5); este organismo só desenha e devolve o que foi clicado.

use cardeal_modkit::Icone;
use egui::Ui;

use crate::atoms::{altura_navegacao, desenhar_icone, superficie_pilula, Rotulo};
use crate::tokens::{lerp_cor, Espaco, Mov, Papel, Raio, TemaUi};

/// Uma entrada da sidebar.
pub struct ItemSidebar {
    /// Identidade estável da entrada (id do módulo/submódulo).
    pub id: &'static str,
    /// O ícone do módulo.
    pub icone: Icone,
    /// O rótulo mostrado quando a sidebar está expandida.
    pub rotulo: &'static str,
    /// Contagem de pendências — nunca decorativo (`docs/12-ui-ux.md` §5).
    pub badge: Option<u32>,
}

/// Um grupo de entradas — `titulo: None` para o primeiro grupo (sem cabeçalho).
pub struct GrupoSidebar<'a> {
    /// Cabeçalho do grupo (`None` = sem cabeçalho).
    pub titulo: Option<&'a str>,
    /// As entradas do grupo.
    pub itens: &'a [ItemSidebar],
}

/// A sidebar retrátil. `expandida = false` mostra só os ícones.
pub struct Sidebar<'a> {
    grupos: &'a [GrupoSidebar<'a>],
    ativo: &'a str,
    expandida: bool,
}

impl<'a> Sidebar<'a> {
    /// Uma sidebar com os grupos dados, destacando o item `ativo`.
    pub const fn nova(grupos: &'a [GrupoSidebar<'a>], ativo: &'a str, expandida: bool) -> Self {
        Self {
            grupos,
            ativo,
            expandida,
        }
    }

    /// Desenha a sidebar; devolve o id do item clicado, se algum foi.
    ///
    /// O item ativo é uma pílula cheia na cor da marca que **desliza** de um item ao outro
    /// (mola amortecida, só repinta enquanto anda), o clique solta uma onda e os títulos dos
    /// grupos são letras de caixa-alta na cor da marca seguidas de uma linha que se apaga.
    #[allow(clippy::too_many_lines)]
    pub fn mostrar(self, ui: &mut Ui) -> Option<&'static str> {
        let cores = ui.cores();
        let mut clicado = None;
        let ctx = ui.ctx().clone();
        let topo_conteudo = ui.cursor().top();
        // O lugar da pílula na pilha de desenho: antes de qualquer item, para ficar por baixo.
        let vaga_da_pilula = ui.painter().add(egui::Shape::Noop);
        let mut rect_ativo: Option<egui::Rect> = None;

        ui.vertical(|ui| {
            // O espaço entre itens é o daqui, não o `item_spacing` do tema (8 px a mais por
            // item): com ele os nove itens não cabiam numa tela de 720 px lógicos.
            ui.spacing_mut().item_spacing.y = 0.0;
            for (gi, grupo) in self.grupos.iter().enumerate() {
                if let Some(titulo) = grupo.titulo {
                    if self.expandida {
                        ui.add_space(if gi == 0 { Espaco::E8 } else { Espaco::E16 });
                        titulo_do_grupo(ui, titulo, cores.rubro);
                        ui.add_space(Espaco::E4);
                    } else if gi > 0 {
                        ui.add_space(Espaco::E8);
                        let sep = ui.available_rect_before_wrap();
                        let x = sep.center().x;
                        ui.painter().hline(
                            (x - 10.0)..=(x + 10.0),
                            sep.top(),
                            egui::Stroke::new(1.0_f32, cores.rubro.gamma_multiply(0.3)),
                        );
                        ui.add_space(Espaco::E8);
                    }
                }

                for item in grupo.itens {
                    let sel = item.id == self.ativo;
                    let resp = superficie_pilula(
                        ui,
                        ("sidebar-item", item.id),
                        sel,
                        altura_navegacao(),
                        false,
                        |ui, t| {
                            let cor = lerp_cor(cores.texto_medio, egui::Color32::WHITE, t);
                            desenhar_icone(ui, item.icone, 18.0, cor);
                            if self.expandida {
                                ui.add_space(Espaco::E12);
                                ui.add(Rotulo::interface(item.rotulo).cor(cor));
                                if let Some(n) = item.badge {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            badge(ui, n, cores.negativo);
                                        },
                                    );
                                }
                            }
                        },
                    );
                    if sel {
                        rect_ativo = Some(resp.rect);
                    }
                    let resp = if self.expandida {
                        resp
                    } else {
                        resp.on_hover_text(item.rotulo)
                    };
                    if resp.clicked() {
                        clicado = Some(item.id);
                    }
                    ui.add_space(2.0);
                }
            }
        });

        // A pílula: a posição é guardada relativa ao topo do conteúdo (rolar a lista não a
        // arrasta) e persegue o item ativo com uma mola amortecida.
        let id_y = egui::Id::new("sidebar-pilula-y");
        let alpha = ctx.animate_bool_with_time_and_easing(
            egui::Id::new("sidebar-pilula-alpha"),
            rect_ativo.is_some(),
            Mov::CALMA,
            egui::emath::easing::cubic_out,
        );
        let alvo = rect_ativo.map(|r| (r.top() - topo_conteudo, r));
        let guardado: Option<f32> = ctx.data(|d| d.get_temp(id_y));
        if let Some((alvo_y, r)) = alvo {
            let y = match guardado {
                Some(y) => {
                    let dt = ctx.input(|i| i.stable_dt).min(0.05);
                    let novo = y + (alvo_y - y) * (1.0 - (-dt * 18.0).exp());
                    if (alvo_y - novo).abs() > 0.4 {
                        ctx.request_repaint();
                        novo
                    } else {
                        alvo_y
                    }
                }
                None => alvo_y,
            };
            ctx.data_mut(|d| d.insert_temp(id_y, y));
            let pilula =
                egui::Rect::from_min_size(egui::pos2(r.left(), topo_conteudo + y), r.size());
            ui.painter().set(
                vaga_da_pilula,
                egui::Shape::rect_filled(pilula, Raio::ITEM, cores.rubro.gamma_multiply(alpha)),
            );
        } else if let Some(y) = guardado {
            // Sem item ativo aqui (Configurações, por exemplo): a pílula some no lugar.
            if alpha > 0.001_f32 {
                let largura = ui.min_rect().width();
                let pilula = egui::Rect::from_min_size(
                    egui::pos2(ui.min_rect().left(), topo_conteudo + y),
                    egui::vec2(largura, altura_navegacao()),
                );
                ui.painter().set(
                    vaga_da_pilula,
                    egui::Shape::rect_filled(pilula, Raio::ITEM, cores.rubro.gamma_multiply(alpha)),
                );
            }
        }

        clicado
    }
}

/// O título de um grupo: caixa-alta pequena na cor da marca e uma linha que se apaga à direita.
fn titulo_do_grupo(ui: &mut Ui, titulo: &str, cor: egui::Color32) {
    ui.horizontal(|ui| {
        ui.add_space(Espaco::E12);
        ui.label(
            Papel::Sobrelinha
                .texto(titulo.to_uppercase(), &ui.cores())
                .color(cor.gamma_multiply(0.9)),
        );
        let resto = ui.available_rect_before_wrap();
        let y = resto.center().y;
        let (x0, x1) = (resto.left() + Espaco::E8, resto.right() - Espaco::E8);
        if x1 - x0 > 8.0 {
            const PASSOS: u32 = 24;
            #[allow(clippy::cast_precision_loss)]
            for i in 0..PASSOS {
                let (a, b) = (i as f32 / PASSOS as f32, (i + 1) as f32 / PASSOS as f32);
                let alfa = 0.38_f32 * (1.0 - a).powi(2);
                ui.painter().hline(
                    (x0 + (x1 - x0) * a)..=(x0 + (x1 - x0) * b),
                    y,
                    egui::Stroke::new(1.0_f32, cor.gamma_multiply(alfa)),
                );
            }
        }
    });
}

fn badge(ui: &mut Ui, n: u32, cor: egui::Color32) {
    let texto = if n > 99 {
        "99+".to_owned()
    } else {
        n.to_string()
    };
    let galley =
        ui.painter()
            .layout_no_wrap(texto, Papel::RotuloCampo.font_id(), egui::Color32::WHITE);
    let w = galley.size().x.max(10.0) + 10.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, 18.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 9.0, cor);
    ui.painter().galley(
        rect.center() - galley.size() / 2.0,
        galley,
        egui::Color32::WHITE,
    );
}
