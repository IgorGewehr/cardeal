//! Camada 2 (molecules) — `MenuAcoes`: um botão secundário que abre uma lista de ações.
//! `docs/12-ui-ux.md` §7.
//!
//! Para o cabeçalho de uma tela com ações demais: as de todo dia ficam à mostra (primário e
//! secundário) e as de vez em quando (cadastros rápidos, configurações, importação) vão para
//! o "Mais…" — uma fileira de links coloridos compete com o botão principal.

use egui::{Id, PopupCloseBehavior, Ui};

use crate::atoms::Botao;
use crate::molecules::ItemDeLista;

/// Largura do painel aberto.
const LARGURA_PAINEL: f32 = 280.0;

/// Um botão "Mais…" com um menu de ações. [`MenuAcoes::mostrar`] devolve o índice do item
/// clicado (na ordem em que foram adicionados).
#[must_use]
pub struct MenuAcoes {
    rotulo: String,
    itens: Vec<(String, Option<String>)>,
    id_salt: Option<&'static str>,
}

impl MenuAcoes {
    /// Um menu cujo botão mostra `rotulo` ("Mais…", "Cadastros…").
    pub fn novo(rotulo: impl Into<String>) -> Self {
        Self {
            rotulo: rotulo.into(),
            itens: Vec::new(),
            id_salt: None,
        }
    }

    /// Acrescenta uma ação.
    pub fn item(mut self, titulo: impl Into<String>) -> Self {
        self.itens.push((titulo.into(), None));
        self
    }

    /// Acrescenta uma ação com uma linha explicando o que ela faz.
    pub fn item_explicado(
        mut self,
        titulo: impl Into<String>,
        explicacao: impl Into<String>,
    ) -> Self {
        self.itens.push((titulo.into(), Some(explicacao.into())));
        self
    }

    /// Separa dois menus de mesmo rótulo na mesma tela.
    pub const fn id_salt(mut self, s: &'static str) -> Self {
        self.id_salt = Some(s);
        self
    }

    /// Desenha o botão e, aberto, o painel. Devolve o índice do item clicado.
    pub fn mostrar(self, ui: &mut Ui) -> Option<usize> {
        let id = Id::new((
            "menu-acoes",
            self.id_salt.unwrap_or(""),
            self.rotulo.as_str(),
        ));
        let resp = ui.add(Botao::secundario(self.rotulo));
        if resp.clicked() {
            ui.memory_mut(|m| m.toggle_popup(id));
        }
        let mut escolhido = None;
        egui::popup::popup_below_widget(
            ui,
            id,
            &resp,
            PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_width(LARGURA_PAINEL);
                for (i, (titulo, explicacao)) in self.itens.into_iter().enumerate() {
                    let mut item = ItemDeLista::novo(titulo);
                    if let Some(e) = explicacao {
                        item = item.subtitulo(e);
                    }
                    if item.mostrar(ui, |_| {}).clicked() {
                        escolhido = Some(i);
                    }
                }
            },
        );
        if escolhido.is_some() {
            ui.memory_mut(egui::Memory::close_popup);
        }
        escolhido
    }
}
