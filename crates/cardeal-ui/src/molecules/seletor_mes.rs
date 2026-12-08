//! Camada 2 (molecules) — `SeletorMes`. "Mês  ‹ Dezembro de 2026 ›  Mês atual": o mês em foco
//! de uma tela (DRE, comissões, SPED, finanças pessoais), sempre do mesmo jeito — antes cada
//! tela tinha o seu ("‹ Anterior · Próximo ›", "‹ dez/26 ›").

use cardeal_kernel::Competencia;
use egui::Ui;

use crate::atoms::{Botao, Rotulo};
use crate::tokens::Espaco;

/// O seletor de mês.
#[must_use]
pub struct SeletorMes {
    mes: Competencia,
    rotulo: Option<&'static str>,
    atual: Option<Competencia>,
}

impl SeletorMes {
    /// O seletor no mês `mes`.
    pub const fn novo(mes: Competencia) -> Self {
        Self {
            mes,
            rotulo: Some("Mês"),
            atual: None,
        }
    }

    /// Sem a sobrelinha "Mês" (quando um título acima já diz).
    pub const fn sem_rotulo(mut self) -> Self {
        self.rotulo = None;
        self
    }

    /// Mostra "Mês atual" quando o mês em foco é outro que `atual`.
    pub const fn com_atual(mut self, atual: Competencia) -> Self {
        self.atual = Some(atual);
        self
    }

    /// Desenha na linha atual; devolve o mês escolhido no quadro em que muda.
    pub fn mostrar(self, ui: &mut Ui) -> Option<Competencia> {
        let mut novo = None;
        ui.horizontal(|ui| {
            if let Some(r) = self.rotulo {
                ui.add(Rotulo::sobrelinha(r));
                ui.add_space(Espaco::E8);
            }
            if ui.add(Botao::secundario("‹").pequeno()).clicked() {
                novo = Some(self.mes.anterior());
            }
            ui.add_space(Espaco::E4);
            ui.add(Rotulo::titulo_secao(capitalizar(
                &self.mes.formatar_extenso(),
            )));
            ui.add_space(Espaco::E4);
            if ui.add(Botao::secundario("›").pequeno()).clicked() {
                novo = Some(self.mes.proxima());
            }
            if let Some(atual) = self.atual.filter(|a| *a != self.mes) {
                ui.add_space(Espaco::E8);
                if ui.add(Botao::fantasma("Mês atual").pequeno()).clicked() {
                    novo = Some(atual);
                }
            }
        });
        novo
    }
}

fn capitalizar(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |p| p.to_uppercase().chain(c).collect())
}
