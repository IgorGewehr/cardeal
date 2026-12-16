//! O calendário dos campos de data: um ícone dentro do [`Campo`](super::Campo) com
//! `Mascara::Data` que abre o mês para escolher o dia. Digitar continua valendo.

use std::str::FromStr;

use cardeal_kernel::{Data, Fuso};
use egui::{Id, PopupCloseBehavior, Rect, Response, Sense, Ui, UiBuilder};

use crate::atoms::{desenhar_icone as desenhar, Botao, Rotulo};
use crate::tokens::{Espaco, Raio, TemaUi};
use cardeal_modkit::Icone;

/// A largura reservada ao ícone, à direita do campo.
pub(crate) const LARGURA_ICONE: f32 = 32.0;
const CELULA: f32 = 34.0;
const TAMANHO_ICONE: f32 = 17.0;

const MESES: [&str; 12] = [
    "Janeiro",
    "Fevereiro",
    "Março",
    "Abril",
    "Maio",
    "Junho",
    "Julho",
    "Agosto",
    "Setembro",
    "Outubro",
    "Novembro",
    "Dezembro",
];

/// As semanas (domingo a sábado) do mês de `mes`, com `None` nas casas de fora dele.
fn semanas(mes: Data) -> Vec<[Option<Data>; 7]> {
    let primeiro = mes.inicio_do_mes();
    let ultimo = mes.fim_do_mes();
    let mut dia = primeiro.mais_dias(-(primeiro.dia_da_semana() as i32));
    let mut saida = Vec::new();
    while dia <= ultimo {
        let mut semana = [None; 7];
        for casa in &mut semana {
            if dia >= primeiro && dia <= ultimo {
                *casa = Some(dia);
            }
            dia = dia.mais_dias(1);
        }
        saida.push(semana);
    }
    saida
}

/// Desenha o ícone dentro de `campo` e, aberto, o calendário. Devolve `true` se um dia foi
/// escolhido (e escrito em `valor`).
pub(crate) fn calendario_do_campo(ui: &mut Ui, campo: &Response, valor: &mut String) -> bool {
    let id = campo.id.with("calendario");
    // `campo.rect` é a área do texto; o ícone ocupa a margem direita.
    let area = Rect::from_min_size(
        campo.rect.right_top(),
        egui::vec2(LARGURA_ICONE, campo.rect.height()),
    );
    // Fora da ordem do Tab: quem digita passa de um campo para o outro sem parar no ícone.
    let icone = ui
        .interact(
            area,
            id.with("icone"),
            Sense {
                click: true,
                drag: false,
                focusable: false,
            },
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Escolher no calendário");
    let aberto = ui.memory(|m| m.is_popup_open(id));
    let cores = ui.cores();
    let cor = if icone.hovered() || aberto {
        cores.texto
    } else {
        cores.texto_fraco
    };
    let mut pincel = ui.new_child(UiBuilder::new().max_rect(Rect::from_center_size(
        area.center(),
        egui::Vec2::splat(TAMANHO_ICONE),
    )));
    desenhar(&mut pincel, Icone::Agenda, TAMANHO_ICONE, cor);

    let id_mes = id.with("mes");
    let escolhido = Data::from_str(valor.trim()).ok();
    if icone.clicked() {
        let inicial = escolhido.unwrap_or_else(|| Data::hoje(Fuso::BRASILIA));
        ui.data_mut(|d| d.insert_temp(id_mes, inicial.inicio_do_mes().em_dias()));
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    let mut novo = None;
    egui::popup::popup_below_widget(
        ui,
        id,
        campo,
        PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_width(CELULA * 7.0);
            novo = painel(ui, id_mes, escolhido);
        },
    );
    if let Some(d) = novo {
        *valor = d.to_string();
        ui.memory_mut(egui::Memory::close_popup);
    }
    novo.is_some()
}

fn painel(ui: &mut Ui, id_mes: Id, escolhido: Option<Data>) -> Option<Data> {
    let hoje = Data::hoje(Fuso::BRASILIA);
    let mes = ui
        .data(|d| d.get_temp::<i32>(id_mes))
        .map_or_else(|| hoje.inicio_do_mes(), Data::de_dias);
    let mut andar = 0;
    let mut novo = None;
    ui.horizontal(|ui| {
        if ui.add(Botao::fantasma("‹").pequeno()).clicked() {
            andar = -1;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(Botao::fantasma("›").pequeno()).clicked() {
                andar = 1;
            }
            ui.centered_and_justified(|ui| {
                ui.add(Rotulo::interface(format!(
                    "{} de {}",
                    MESES[mes.mes() as usize - 1],
                    mes.ano()
                )));
            });
        });
    });
    ui.add_space(Espaco::E4);
    let cores = ui.cores();
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    let casa = egui::vec2(ui.available_width() / 7.0, CELULA);
    let fonte = crate::tokens::Papel::Interface.font_id();
    ui.horizontal(|ui| {
        for nome in ["D", "S", "T", "Q", "Q", "S", "S"] {
            let (r, _) = ui.allocate_exact_size(casa, Sense::hover());
            ui.painter().text(
                r.center(),
                egui::Align2::CENTER_CENTER,
                nome,
                fonte.clone(),
                cores.texto_fraco,
            );
        }
    });
    for semana in semanas(mes) {
        ui.horizontal(|ui| {
            for dia in semana {
                let (r, resp) = ui.allocate_exact_size(
                    casa,
                    Sense {
                        click: dia.is_some(),
                        drag: false,
                        focusable: false,
                    },
                );
                let Some(dia) = dia else {
                    continue;
                };
                let selecionado = Some(dia) == escolhido;
                let fundo = Rect::from_center_size(r.center(), egui::Vec2::splat(CELULA - 4.0));
                if selecionado {
                    ui.painter().rect_filled(fundo, Raio::CAMPO, cores.rubro);
                } else if resp.hovered() {
                    ui.painter()
                        .rect_filled(fundo, Raio::CAMPO, cores.superficie_2);
                }
                if dia == hoje && !selecionado {
                    ui.painter().rect_stroke(
                        fundo,
                        Raio::CAMPO,
                        egui::Stroke::new(1.0_f32, cores.rubro),
                    );
                }
                ui.painter().text(
                    r.center(),
                    egui::Align2::CENTER_CENTER,
                    dia.dia().to_string(),
                    fonte.clone(),
                    if selecionado {
                        cores.superficie
                    } else {
                        cores.texto
                    },
                );
                if resp.clicked() {
                    novo = Some(dia);
                }
            }
        });
    }
    if andar != 0 {
        ui.data_mut(|d| d.insert_temp(id_mes, mes.mais_meses(andar).em_dias()));
    }
    novo
}

#[cfg(test)]
mod testes {
    use super::*;

    fn d(ano: i32, mes: u32, dia: u32) -> Data {
        Data::de_ymd(ano, mes, dia).unwrap()
    }

    #[test]
    fn dezembro_de_2026_comeca_numa_terca() {
        let s = semanas(d(2026, 12, 16));
        assert_eq!(s.len(), 5);
        assert_eq!(s[0][..3], [None, None, Some(d(2026, 12, 1))]);
        assert_eq!(s[4][4], Some(d(2026, 12, 31)));
        assert_eq!(s[4][5], None);
    }

    #[test]
    fn todo_dia_do_mes_aparece_uma_vez() {
        for m in 1..=12 {
            let dias: Vec<Data> = semanas(d(2028, m, 1))
                .into_iter()
                .flatten()
                .flatten()
                .collect();
            assert_eq!(dias.len(), d(2028, m, 1).fim_do_mes().dia() as usize);
        }
    }
}
