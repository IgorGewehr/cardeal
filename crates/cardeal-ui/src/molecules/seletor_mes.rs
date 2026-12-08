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

    /// Desenha na linha atual; devolve o mês escolhido no quadro em que muda. Numa linha que
    /// cresce da direita para a esquerda (as ações de `BarraFiltros`), desenha de trás para a
    /// frente, para ler igual: "‹ Dezembro de 2026 ›".
    pub fn mostrar(self, ui: &mut Ui) -> Option<Competencia> {
        /// As peças, na ordem de leitura.
        enum Peca {
            Rotulo(&'static str),
            Anterior,
            Mes,
            Proximo,
            Atual(Competencia),
        }
        let mut pecas = Vec::with_capacity(5);
        if let Some(r) = self.rotulo {
            pecas.push(Peca::Rotulo(r));
        }
        pecas.extend([Peca::Anterior, Peca::Mes, Peca::Proximo]);
        if let Some(atual) = self.atual.filter(|a| *a != self.mes) {
            pecas.push(Peca::Atual(atual));
        }
        let mut novo = None;
        ui.horizontal(|ui| {
            if ui.layout().prefer_right_to_left() {
                pecas.reverse();
            }
            let largo = |p: &Peca| matches!(p, Peca::Rotulo(_) | Peca::Atual(_));
            let mut anterior_largo: Option<bool> = None;
            for peca in pecas {
                if let Some(a) = anterior_largo {
                    ui.add_space(if a || largo(&peca) {
                        Espaco::E8
                    } else {
                        Espaco::E4
                    });
                }
                anterior_largo = Some(largo(&peca));
                match peca {
                    Peca::Rotulo(r) => {
                        ui.add(Rotulo::sobrelinha(r));
                    }
                    Peca::Anterior => {
                        if ui.add(Botao::secundario("‹").pequeno()).clicked() {
                            novo = Some(self.mes.anterior());
                        }
                    }
                    Peca::Mes => {
                        ui.add(Rotulo::titulo_secao(capitalizar(
                            &self.mes.formatar_extenso(),
                        )));
                    }
                    Peca::Proximo => {
                        if ui.add(Botao::secundario("›").pequeno()).clicked() {
                            novo = Some(self.mes.proxima());
                        }
                    }
                    Peca::Atual(atual) => {
                        if ui.add(Botao::fantasma("Mês atual").pequeno()).clicked() {
                            novo = Some(atual);
                        }
                    }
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
