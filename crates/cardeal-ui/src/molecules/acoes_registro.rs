//! Camada 2 (molecules) — `AcoesRegistro`: o par "Editar · Excluir" que fecha a linha de uma
//! listagem de cadastro (produtos, clientes, ordens de serviço).
//!
//! Existe para que a coluna "Ações" seja **igual em toda tela**: mesmos rótulos, mesma cor,
//! mesma ordem. Antes cada tela repetia os dois botões e a divergência era só questão de
//! tempo. Use dentro de `row.col(|ui| …)` de uma [`Grade`](crate::organisms::Grade) marcada
//! com [`Grade::com_acoes`](crate::organisms::Grade::com_acoes), que dá a altura de linha
//! que estes botões pedem.

use egui::Ui;

use crate::atoms::{Botao, Tom};
use crate::tokens::TemaUi;

/// O que o usuário pediu para o registro da linha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcaoRegistro {
    /// Abrir o registro para edição.
    Editar,
    /// Excluir (a tela confirma antes — ver `dialogo_confirmacao`).
    Excluir,
}

/// Os botões de ação de uma linha.
#[must_use]
pub struct AcoesRegistro {
    pode_editar: bool,
    pode_excluir: bool,
    rotulo_excluir: &'static str,
}

impl Default for AcoesRegistro {
    fn default() -> Self {
        Self::novo()
    }
}

impl AcoesRegistro {
    /// A largura da coluna "Ações" que recebe estes botões. Era 190 em cada tela, e numa tela de
    /// notebook (1280 px lógicos) o "Excluir" saía cortado na borda da grade.
    pub const LARGURA_COLUNA: f32 = 150.0;

    /// A largura da coluna quando a linha só tem "Editar" (`.excluir(false)`): os 150 de duas
    /// ações sobravam e empurravam a grade estreita (operações fiscais, a 1280) para a rolagem.
    pub const LARGURA_COLUNA_SO_EDITAR: f32 = 90.0;

    /// Editar e Excluir.
    pub const fn novo() -> Self {
        Self {
            pode_editar: true,
            pode_excluir: true,
            rotulo_excluir: "Excluir",
        }
    }

    /// Troca o nome da ação que destrói quando "Excluir" não diz o que acontece (uma
    /// recorrência se "Encerra": a regra para, o histórico fica). Mesma posição e cor.
    pub const fn rotulo_excluir(mut self, rotulo: &'static str) -> Self {
        self.rotulo_excluir = rotulo;
        self
    }

    /// Esconde "Editar" quando o registro não aceita mais mudança (ex.: uma conta já paga).
    pub const fn editar(mut self, pode: bool) -> Self {
        self.pode_editar = pode;
        self
    }

    /// Esconde "Excluir" quando o registro não aceita exclusão no estado atual (ex.: uma OS
    /// já faturada) — o botão some em vez de aparecer para falhar depois.
    pub const fn excluir(mut self, pode: bool) -> Self {
        self.pode_excluir = pode;
        self
    }

    /// Desenha os botões; devolve o que foi clicado neste quadro.
    ///
    /// Em repouso os dois ficam no cinza fraco; com o ponteiro na linha, "Editar" ganha a cor da
    /// marca e "Excluir" o vermelho. Uma lista de vinte linhas com vinte "Excluir" vermelhos
    /// gritava perigo o tempo todo; assim a cor aparece só na linha em que se vai agir.
    pub fn mostrar(self, ui: &mut Ui) -> Option<AcaoRegistro> {
        let cores = ui.cores();
        let faixa = ui.max_rect().y_range();
        let na_linha = ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| faixa.contains(p.y) && ui.clip_rect().x_range().contains(p.x));
        let mut acao = None;
        ui.horizontal(|ui| {
            let editar = Botao::fantasma("Editar").pequeno();
            let editar = if na_linha {
                editar.cor(cores.rubro)
            } else {
                editar.cor(cores.texto_medio)
            };
            if self.pode_editar && ui.add(editar).clicked() {
                acao = Some(AcaoRegistro::Editar);
            }
            let excluir = Botao::fantasma(self.rotulo_excluir).pequeno();
            let excluir = if na_linha {
                excluir.tom(Tom::Negativo)
            } else {
                excluir.cor(cores.texto_fraco)
            };
            if self.pode_excluir && ui.add(excluir).clicked() {
                acao = Some(AcaoRegistro::Excluir);
            }
        });
        acao
    }
}

/// Ações de uma linha que não são o par Editar · Excluir ("Extrato · Saldo inicial ·
/// Desativar" de uma conta bancária). Mesmo comportamento de [`AcoesRegistro`]: cinza em
/// repouso, a cor da marca na linha sob o ponteiro; a marcada com [`AcoesLinha::perigosa`]
/// acende em vermelho.
#[must_use]
pub struct AcoesLinha<'a> {
    rotulos: &'a [&'a str],
    perigosa: Option<usize>,
}

impl<'a> AcoesLinha<'a> {
    /// A largura da coluna para duas ações de até sete letras ("Receber · Editar"): os 150 de
    /// [`AcoesRegistro::LARGURA_COLUNA`] cortavam o segundo rótulo na borda da grade.
    pub const LARGURA_COLUNA_DUAS: f32 = 180.0;

    /// As ações, na ordem em que aparecem.
    pub const fn novas(rotulos: &'a [&'a str]) -> Self {
        Self {
            rotulos,
            perigosa: None,
        }
    }

    /// A ação (pelo índice) que desfaz ou desativa algo: vermelha sob o ponteiro.
    pub const fn perigosa(mut self, indice: usize) -> Self {
        self.perigosa = Some(indice);
        self
    }

    /// Desenha os botões; devolve o índice do clicado neste quadro.
    pub fn mostrar(self, ui: &mut Ui) -> Option<usize> {
        let cores = ui.cores();
        let faixa = ui.max_rect().y_range();
        let na_linha = ui
            .ctx()
            .pointer_hover_pos()
            .is_some_and(|p| faixa.contains(p.y) && ui.clip_rect().x_range().contains(p.x));
        let mut clicada = None;
        ui.horizontal(|ui| {
            for (i, rotulo) in self.rotulos.iter().enumerate() {
                let b = Botao::fantasma(*rotulo).pequeno();
                let b = match (na_linha, self.perigosa == Some(i)) {
                    (true, true) => b.tom(Tom::Negativo),
                    (true, false) => b.cor(cores.rubro),
                    (false, true) => b.cor(cores.texto_fraco),
                    (false, false) => b.cor(cores.texto_medio),
                };
                if ui.add(b).clicked() {
                    clicada = Some(i);
                }
            }
        });
        clicada
    }
}
