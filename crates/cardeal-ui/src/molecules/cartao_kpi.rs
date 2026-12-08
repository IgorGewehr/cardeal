//! Camada 2 (molecules) — `CartaoKpi`. Os cartões de topo do Pulso (`docs/12-ui-ux.md` §6):
//! rótulo, valor em destaque, variação opcional. Largura flexível — pensado para viver
//! dentro de um layout de colunas responsivo (ver `organisms::FaixaKpi`).

use cardeal_kernel::Dinheiro;
use cardeal_modkit::Icone;
use egui::{Ui, Widget};

use crate::atoms::{desenhar_icone, Rotulo, Tom};
use crate::tokens::{perseguir, Cores, Espaco, Mov, Papel, Raio, TemaUi};

/// O que um [`CartaoKpi`] mostra em destaque — dinheiro (formatado e colorido pelo sinal) ou
/// uma contagem/texto livre (uma contagem de itens não é dinheiro; forçá-la pelo formatador
/// monetário imprimiria "R$ 3,00" para "3 ordens").
enum ConteudoKpi {
    Dinheiro(Dinheiro),
    Texto(String),
}

/// Um cartão de indicador do Pulso — ex.: "SALDO HOJE".
#[must_use]
pub struct CartaoKpi {
    rotulo: String,
    conteudo: ConteudoKpi,
    variacao: Option<String>,
    tom: Option<Tom>,
    icone: Option<Icone>,
    compacto: bool,
    altura_minima: f32,
    celula: bool,
}

impl CartaoKpi {
    /// Um cartão de valor monetário, sem variação.
    pub fn novo(rotulo: impl Into<String>, valor: Dinheiro) -> Self {
        Self {
            rotulo: rotulo.into(),
            conteudo: ConteudoKpi::Dinheiro(valor),
            variacao: None,
            tom: None,
            icone: None,
            compacto: false,
            altura_minima: 0.0,
            celula: false,
        }
    }

    /// Um cartão de contagem/texto livre (não dinheiro) — ex.: "3" ordens em aberto.
    pub fn contagem(rotulo: impl Into<String>, valor: impl std::fmt::Display) -> Self {
        Self {
            rotulo: rotulo.into(),
            conteudo: ConteudoKpi::Texto(valor.to_string()),
            variacao: None,
            tom: None,
            icone: None,
            compacto: false,
            altura_minima: 0.0,
            celula: false,
        }
    }

    /// Acento de cor: uma faixa fina no topo do cartão no tom dado (positivo, atenção…).
    /// Comunica o "clima" do indicador antes de o olho ler o número.
    pub const fn tom(mut self, tom: Tom) -> Self {
        self.tom = Some(tom);
        self
    }

    /// Valor num tamanho menor (23px em vez dos 36px do Pulso) — telas com 3–4 cartões lado a
    /// lado em janelas médias, onde "R$ 1.234.567,89" não cabe em destaque.
    pub const fn compacto(mut self) -> Self {
        self.compacto = true;
        self
    }

    /// O rótulo (a faixa usa para identificar a fileira).
    pub(crate) fn rotulo(&self) -> &str {
        &self.rotulo
    }

    /// Altura mínima do cartão inteiro — a [`FaixaKpi`](crate::organisms::FaixaKpi) iguala os
    /// cartões da fileira (um com variação e outro sem não ficam em alturas diferentes).
    pub const fn altura_minima(mut self, altura: f32) -> Self {
        self.altura_minima = altura;
        self
    }

    /// Desenha como célula de uma [`FaixaKpi`](crate::organisms::FaixaKpi): sem moldura
    /// própria — a faixa é uma régua só, com fios entre as células.
    pub(crate) const fn em_celula(mut self) -> Self {
        self.celula = true;
        self
    }

    /// Um ícone num chip tingido, no canto direito. Usa o tom do cartão (neutro se não houver).
    pub const fn icone(mut self, icone: Icone) -> Self {
        self.icone = Some(icone);
        self
    }

    /// Texto de variação mostrado abaixo do valor (ex.: "7 títulos", "▲ 4,2% vs ontem").
    pub fn variacao(mut self, texto: impl Into<String>) -> Self {
        self.variacao = Some(texto.into());
        self
    }
}

/// O valor em destaque, colorido pelo tom do cartão (sem tom ou neutro = texto forte). Dinheiro **sobe contando** até o número novo (420 ms, só
/// enquanto anima — `perseguir` não repinta parado): entrar na tela com os mesmos números não
/// re-anima, e mudar de verdade se percebe sem piscar.
fn desenhar_valor(
    ui: &mut Ui,
    conteudo: ConteudoKpi,
    tom: Option<Tom>,
    papel: Papel,
    id: egui::Id,
    cores: &Cores,
) {
    match conteudo {
        ConteudoKpi::Dinheiro(valor) => {
            #[allow(clippy::cast_precision_loss)]
            let alvo = valor.em_centavos() as f32;
            let mostrado = perseguir(ui, id, alvo, Mov::CONTAGEM);
            #[allow(clippy::cast_possible_truncation)]
            let exibido = Dinheiro::centavos(mostrado.round() as i64);
            // Sem tom, o texto forte: "Serviços no mês" é uma medida, não uma entrada. Quem
            // quer verde/vermelho diz o tom.
            let cor = tom.map_or(cores.texto_forte, |t| cor_do_tom(t, cores));
            ui.add(Rotulo::novo(papel, exibido.formatar_com_simbolo()).cor(cor));
        }
        ConteudoKpi::Texto(texto) => {
            let cor = tom.map_or(cores.texto_forte, |t| cor_do_tom(t, cores));
            ui.add(Rotulo::novo(papel, texto).cor(cor));
        }
    }
}

/// A cor do valor para um tom: o neutro é o texto forte, não o cinza da etiqueta.
fn cor_do_tom(tom: Tom, cores: &Cores) -> egui::Color32 {
    if tom == Tom::Neutro {
        cores.texto_forte
    } else {
        tom.cores(cores).0
    }
}

impl Widget for CartaoKpi {
    fn ui(self, ui: &mut Ui) -> egui::Response {
        let cores = ui.cores();
        let id = ui.id().with(("kpi", self.rotulo.clone()));
        // Sozinho, um cartão com borda (sem sombra: borda e sombra juntas pesavam). Na faixa, só
        // o miolo — a moldura é da faixa.
        let moldura = if self.celula {
            egui::Frame::none().inner_margin(egui::Margin::symmetric(Espaco::E16, Espaco::E12))
        } else {
            egui::Frame::none()
                .fill(cores.superficie)
                .stroke(egui::Stroke::new(1.0_f32, cores.borda))
                .rounding(Raio::CARTAO)
                .inner_margin(Espaco::E16)
        };
        let margem_vertical = moldura.inner_margin.top + moldura.inner_margin.bottom;
        moldura
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width().max(0.0));
                ui.set_min_height((self.altura_minima - margem_vertical).max(0.0));
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        rotulo_com_acento(ui, self.rotulo, self.tom, &cores);
                        ui.add_space(Espaco::E4);
                        let papel = if self.compacto {
                            Papel::TituloTela
                        } else {
                            Papel::ValorDestaque
                        };
                        desenhar_valor(ui, self.conteudo, self.tom, papel, id, &cores);
                        if let Some(variacao) = self.variacao {
                            ui.add_space(Espaco::E4);
                            ui.add(Rotulo::apoio(variacao));
                        }
                    });
                    if let Some(icone) = self.icone {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                            let (fg, bg) = self.tom.unwrap_or(Tom::Neutro).cores(&cores);
                            egui::Frame::none()
                                .fill(bg)
                                .rounding(Raio::ITEM)
                                .inner_margin(Espaco::E8)
                                .show(ui, |ui| desenhar_icone(ui, icone, 20.0, fg));
                        });
                    }
                });
            })
            .response
    }
}

/// O rótulo do cartão; com tom (positivo, atenção…), um ponto da cor antes — o "clima" do
/// indicador antes de o olho ler o número. O neutro fica sem ponto (cinza não diz nada).
fn rotulo_com_acento(ui: &mut Ui, rotulo: String, tom: Option<Tom>, cores: &Cores) {
    ui.horizontal(|ui| {
        if let Some(t) = tom.filter(|t| *t != Tom::Neutro) {
            let (fg, _) = t.cores(cores);
            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
            ui.painter().circle_filled(r.center(), 3.5, fg);
            ui.add_space(Espaco::E4);
        }
        ui.add(Rotulo::sobrelinha(rotulo));
    });
}
