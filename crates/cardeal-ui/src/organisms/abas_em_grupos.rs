//! Camada 3 (organisms) — `AbasEmGrupos`: muitas telas de um módulo organizadas por assunto. No
//! primeiro nível, os grupos ([`Abas::navegacao`]); embaixo, as subabas do grupo ativo
//! (segmentos) — só quando ele tem mais de uma. Clicar num grupo abre a primeira tela dele.
//!
//! Serve a qualquer módulo que passe de umas 6 abas (o Financeiro tem 6 grupos): quem não é do ramo
//! acha "onde está" pelo assunto, não lendo a lista
//! inteira. O tipo da aba não muda: quem leva a uma tela específica continua levando.
//!
//! ```ignore
//! let grupos = [
//!     Grupo::novo("Visão geral", vec![(Aba::Visao, "Visão geral")]),
//!     Grupo::novo("Caixa e bancos", vec![(Aba::Fluxo, "Movimento"), (Aba::Bancos, "Contas")]),
//! ];
//! if let Some(nova) = AbasEmGrupos::novas(&grupos, estado.aba).id_salt("fin").mostrar(ui) {
//!     estado.aba = nova;
//! }
//! ```

use egui::Ui;

use crate::molecules::Abas;
use crate::tokens::Espaco;

/// Um grupo: o rótulo no primeiro nível e as telas dele, na ordem.
pub struct Grupo<'a, T> {
    rotulo: &'a str,
    abas: Vec<(T, &'a str)>,
}

impl<'a, T> Grupo<'a, T> {
    /// Um grupo com as suas telas. Um grupo vazio não aparece.
    pub const fn novo(rotulo: &'a str, abas: Vec<(T, &'a str)>) -> Self {
        Self { rotulo, abas }
    }
}

/// Os grupos e as subabas do grupo da aba selecionada.
#[must_use]
pub struct AbasEmGrupos<'a, T> {
    grupos: &'a [Grupo<'a, T>],
    selecionada: T,
    id_salt: &'a str,
}

impl<'a, T: PartialEq + Copy> AbasEmGrupos<'a, T> {
    /// Os grupos e a aba aberta agora.
    pub const fn novas(grupos: &'a [Grupo<'a, T>], selecionada: T) -> Self {
        Self {
            grupos,
            selecionada,
            id_salt: "abas-em-grupos",
        }
    }

    /// Distingue duas instâncias na mesma tela (o indicador deslizante guarda a posição).
    pub const fn id_salt(mut self, id: &'a str) -> Self {
        self.id_salt = id;
        self
    }

    /// O grupo (índice) que contém a aba aberta.
    fn grupo_atual(&self) -> Option<usize> {
        self.grupos
            .iter()
            .position(|g| g.abas.iter().any(|(a, _)| *a == self.selecionada))
    }

    /// Desenha; devolve a aba nova quando o usuário trocou (grupo ou subaba).
    pub fn mostrar(self, ui: &mut Ui) -> Option<T> {
        let grupo = self.desenhar_grupos(ui);
        let sub = self.desenhar_subabas(ui, true);
        grupo.or(sub).filter(|a| *a != self.selecionada)
    }

    /// Só o primeiro nível (os grupos) — para o cabeçalho da tela
    /// ([`LayoutTela::mostrar_com_abas`](crate::organisms::LayoutTela::mostrar_com_abas)).
    /// As subabas vão no corpo, com [`AbasEmGrupos::mostrar_subabas`].
    pub fn mostrar_grupos(self, ui: &mut Ui) -> Option<T> {
        self.desenhar_grupos(ui).filter(|a| *a != self.selecionada)
    }

    /// Só as subabas do grupo ativo (nada quando ele tem uma tela só), com o espaço que as
    /// separa do conteúdo.
    pub fn mostrar_subabas(self, ui: &mut Ui) -> Option<T> {
        let nova = self.desenhar_subabas(ui, false);
        if self
            .grupo_atual()
            .is_some_and(|g| self.grupos[g].abas.len() > 1)
        {
            ui.add_space(Espaco::E16);
        }
        nova.filter(|a| *a != self.selecionada)
    }

    fn desenhar_grupos(&self, ui: &mut Ui) -> Option<T> {
        let visiveis: Vec<(usize, &str)> = self
            .grupos
            .iter()
            .enumerate()
            .filter(|(_, g)| !g.abas.is_empty())
            .map(|(i, g)| (i, g.rotulo))
            .collect();
        let atual = self.grupo_atual();
        let mut nova = None;
        let mut barra = Abas::nova(&visiveis).navegacao().id_salt(self.id_salt);
        if let Some(g) = atual {
            barra = barra.selecionada(g);
        }
        if let Some(g) = barra.mostrar(ui) {
            nova = self.grupos[g].abas.first().map(|(a, _)| *a);
        }
        nova
    }

    fn desenhar_subabas(&self, ui: &mut Ui, depois_dos_grupos: bool) -> Option<T> {
        let mut nova = None;
        if let Some(g) = self.grupo_atual() {
            let subs = &self.grupos[g].abas;
            if subs.len() > 1 {
                if depois_dos_grupos {
                    ui.add_space(Espaco::E12);
                }
                let sub = format!("{}-sub", self.id_salt);
                if let Some(a) = Abas::nova(subs)
                    .selecionada(self.selecionada)
                    .id_salt(&sub)
                    .mostrar(ui)
                {
                    nova = Some(a);
                }
            }
        }
        nova
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Aba {
        A,
        B,
        C,
    }

    #[test]
    fn acha_o_grupo_da_aba_e_desenha() {
        let grupos = [
            Grupo::novo("Um", vec![(Aba::A, "A")]),
            Grupo::novo("Dois", vec![(Aba::B, "B"), (Aba::C, "C")]),
            Grupo::novo("Vazio", vec![]),
        ];
        assert_eq!(AbasEmGrupos::novas(&grupos, Aba::C).grupo_atual(), Some(1));
        assert_eq!(AbasEmGrupos::novas(&grupos, Aba::A).grupo_atual(), Some(0));
        let ctx = egui::Context::default();
        crate::tokens::instalar_fontes(&ctx);
        crate::tokens::instalar_estilo(&ctx, crate::tokens::Tema::Claro);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert_eq!(AbasEmGrupos::novas(&grupos, Aba::B).mostrar(ui), None);
            });
        });
    }
}
