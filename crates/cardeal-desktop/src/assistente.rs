//! **Configuração inicial** — o assistente que abre logo depois de a empresa ser criada (o
//! primeiro acesso), ou pelos Primeiros passos. É uma faixa por cima das próprias telas de
//! Configurações: cada passo abre a tela certa (Empresa, cada parte do Fiscal, Usuários), e o
//! que a pessoa preenche é gravado pelos botões de sempre — nada de formulário em dobro.
//!
//! Tudo se pula: só a pergunta "vai emitir notas?" decide se os passos do fiscal aparecem, e
//! "Agora não" leva direto à equipe. "Sair do assistente" fecha; os Primeiros passos continuam
//! mostrando o que falta.

use cardeal_ui::atoms::{Botao, Rotulo};
use cardeal_ui::molecules::IndicadorPassos;
use cardeal_ui::organisms::Painel;
use cardeal_ui::tokens::Espaco;
use eframe::egui;

use crate::tela_fiscal::SecaoFiscal;

/// Um passo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Passo {
    Empresa,
    Notas,
    Certificado,
    Dados,
    Conexao,
    Nfce,
    Nfe,
    PlanoDeContas,
    Produtos,
    Equipe,
    Pronto,
}

/// Onde o passo abre nas Configurações.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tela {
    Empresa,
    Fiscal(Option<SecaoFiscal>),
    Acesso,
}

impl Passo {
    const FISCAIS: [Self; 5] = [
        Self::Certificado,
        Self::Dados,
        Self::Conexao,
        Self::Nfce,
        Self::Nfe,
    ];

    const fn nome(self) -> &'static str {
        match self {
            Self::Empresa => "Empresa",
            Self::Notas => "Notas fiscais",
            Self::Certificado => "Certificado",
            Self::Dados => "Inscrição e endereço",
            Self::Conexao => "Teste ou produção",
            Self::Nfce => "NFC-e",
            Self::Nfe => "NF-e",
            Self::PlanoDeContas => "Plano de contas",
            Self::Produtos => "Produtos",
            Self::Equipe => "Equipe",
            Self::Pronto => "Pronto",
        }
    }

    const fn titulo(self) -> &'static str {
        match self {
            Self::Empresa => "Os dados da empresa",
            Self::Notas => "Vai emitir notas fiscais pelo Lunno?",
            Self::Certificado => "O certificado digital A1",
            Self::Dados => "Inscrição estadual e endereço",
            Self::Conexao => "Comece em teste",
            Self::Nfce => "NFC-e — o cupom do caixa",
            Self::Nfe => "NF-e — a nota para empresas e devoluções",
            Self::PlanoDeContas => "O plano de contas já está montado",
            Self::Produtos => "Como você organiza o que vende?",
            Self::Equipe => "Quem mais vai usar o Lunno",
            Self::Pronto => "A empresa está configurada",
        }
    }

    const fn explicacao(self) -> &'static str {
        match self {
            Self::Empresa => {
                "Confira a razão social, o nome fantasia e o regime tributário (entra no preço \
                 sugerido e nos impostos); o telefone e o e-mail saem nos orçamentos e pedidos. \
                 Grave cada cartão com o botão dele."
            }
            Self::Notas => {
                "NFC-e no caixa, NF-e para empresas e devoluções. Se ainda não tem o certificado, \
                 tudo bem: configure depois em Configurações › Fiscal — o resto do sistema \
                 funciona sem notas."
            }
            Self::Certificado => {
                "O arquivo .pfx e a senha que a certificadora ou a contabilidade entregou. Sem \
                 ele nenhuma nota sai."
            }
            Self::Dados => {
                "Como estão no cadastro da SEFAZ: a inscrição estadual e o endereço com o código \
                 IBGE do município."
            }
            Self::Conexao => {
                "Em teste (homologação) as notas vão à SEFAZ sem valor fiscal: emita uma de \
                 prova e passe para produção quando ela sair autorizada."
            }
            Self::Nfce => {
                "Para vender ao consumidor no PDV: ligue a NFC-e e informe a série, o último \
                 número usado e o CSC (o código que a SEFAZ dá no portal). Pule se só emite NF-e."
            }
            Self::Nfe => {
                "A série e o último número usado. Os CFOPs saem das operações fiscais, mais \
                 abaixo nesta mesma tela — a biblioteca padrão já vem pronta."
            }
            Self::PlanoDeContas => {
                "O Lunno montou agora o plano de contas padrão e as categorias (serviços, vendas, \
                 compras, impostos, folha…): toda ordem de serviço, venda e PDV já entra no \
                 Financeiro como receita da categoria certa, sem você cadastrar nada. Ajuste \
                 depois em Financeiro › Plano de contas — o que você criar é respeitado."
            }
            Self::Produtos => {
                "Escolha o modelo mais parecido com o seu negócio e o Lunno monta a estrutura de \
                 produtos (departamentos, categorias e subcategorias). Cada nível pode ter margem \
                 e imposto próprios — é daí que saem os relatórios por categoria e o preço \
                 sugerido. Você ajusta depois em Estoque › Estrutura."
            }
            Self::Equipe => {
                "Cadastre cada pessoa com o seu login e o seu papel (o caixa não vê custo, o \
                 vendedor tem teto de desconto). Pode ser depois."
            }
            Self::Pronto => {
                "O que ainda falta para operar (produtos, contas, clientes…) fica nos Primeiros \
                 passos — Ctrl+K os reabre a qualquer hora."
            }
        }
    }

    /// Onde abre.
    #[must_use]
    pub const fn tela(self) -> Tela {
        match self {
            Self::Empresa | Self::PlanoDeContas | Self::Produtos | Self::Pronto => Tela::Empresa,
            Self::Notas => Tela::Fiscal(None),
            Self::Certificado => Tela::Fiscal(Some(SecaoFiscal::Certificado)),
            Self::Dados => Tela::Fiscal(Some(SecaoFiscal::Dados)),
            Self::Conexao => Tela::Fiscal(Some(SecaoFiscal::Conexao)),
            Self::Nfce => Tela::Fiscal(Some(SecaoFiscal::Nfce)),
            Self::Nfe => Tela::Fiscal(Some(SecaoFiscal::Nfe)),
            Self::Equipe => Tela::Acesso,
        }
    }
}

/// O que a faixa pediu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pedido {
    /// Abrir a tela do passo.
    Ir(Passo),
    /// Fechar o assistente.
    Sair,
    /// Fechar e mostrar os Primeiros passos.
    PrimeirosPassos,
    /// Montar a estrutura de produtos de um modelo (`mod_estoque::modelos_estrutura`) e seguir.
    Modelo(&'static str),
}

/// O estado do assistente.
#[derive(Debug, Clone)]
pub struct EstadoAssistente {
    pub passo: Passo,
    /// A resposta de "vai emitir notas?" (`None` antes de responder).
    pub emitir: Option<bool>,
}

impl Default for EstadoAssistente {
    fn default() -> Self {
        Self {
            passo: Passo::Empresa,
            emitir: None,
        }
    }
}

impl EstadoAssistente {
    /// Os passos, na ordem — sem os do fiscal se a pessoa disse que não emite agora.
    #[must_use]
    pub fn sequencia(&self) -> Vec<Passo> {
        let mut v = vec![Passo::Empresa, Passo::Notas];
        if self.emitir != Some(false) {
            v.extend(Passo::FISCAIS);
        }
        v.extend([
            Passo::PlanoDeContas,
            Passo::Produtos,
            Passo::Equipe,
            Passo::Pronto,
        ]);
        v
    }

    fn indice(&self) -> usize {
        self.sequencia()
            .iter()
            .position(|p| *p == self.passo)
            .unwrap_or(0)
    }

    /// Vai ao próximo passo (o último fica).
    pub fn avancar(&mut self) -> Passo {
        let seq = self.sequencia();
        let i = self.indice();
        self.passo = seq[(i + 1).min(seq.len() - 1)];
        self.passo
    }

    /// Volta um passo.
    pub fn voltar(&mut self) -> Passo {
        let seq = self.sequencia();
        self.passo = seq[self.indice().saturating_sub(1)];
        self.passo
    }

    /// A resposta da pergunta das notas, e o passo seguinte.
    pub fn responder_notas(&mut self, emitir: bool) -> Passo {
        self.emitir = Some(emitir);
        self.passo = Passo::Notas;
        self.avancar()
    }
}

/// A faixa do assistente, no alto das Configurações. Compacta de propósito: a faixa divide a
/// tela com o formulário do passo, e numa janela baixa (notebook com zoom) cada linha que ela
/// toma é uma linha a menos do formulário. Nos passos comuns os botões ficam na linha do título.
pub fn faixa(ui: &mut egui::Ui, e: &mut EstadoAssistente) -> Option<Pedido> {
    let seq = e.sequencia();
    let i = e.indice();
    let comum = !matches!(e.passo, Passo::Notas | Passo::Produtos | Passo::Pronto);
    let mut pedido = None;
    Painel::novo().amplo().mostrar(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(Rotulo::titulo_secao(e.passo.titulo()));
            ui.add(Rotulo::apoio(format!("· passo {} de {}", i + 1, seq.len())));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(Botao::fantasma("Sair do assistente").pequeno())
                    .clicked()
                {
                    pedido = Some(Pedido::Sair);
                }
                if comum {
                    // Da direita para a esquerda: o primeiro desenhado fica mais à direita.
                    if ui.add(Botao::primario("Continuar")).clicked() {
                        pedido = Some(Pedido::Ir(e.avancar()));
                    }
                    if i + 2 < seq.len() && ui.add(Botao::secundario("Pular")).clicked() {
                        pedido = Some(Pedido::Ir(e.avancar()));
                    }
                    if i > 0 && ui.add(Botao::fantasma("Voltar")).clicked() {
                        pedido = Some(Pedido::Ir(e.voltar()));
                    }
                }
            });
        });
        ui.add_space(Espaco::E8);
        let nomes: Vec<&str> = seq.iter().map(|p| p.nome()).collect();
        ui.add(IndicadorPassos::novo(&nomes, i));
        ui.add_space(Espaco::E8);
        ui.add(Rotulo::apoio(e.passo.explicacao()).quebravel());
        if comum {
            return;
        }
        ui.add_space(Espaco::E12);
        ui.horizontal(|ui| {
            match e.passo {
                Passo::Notas => {
                    if ui.add(Botao::primario("Sim, configurar agora")).clicked() {
                        pedido = Some(Pedido::Ir(e.responder_notas(true)));
                    }
                    if ui.add(Botao::secundario("Agora não")).clicked() {
                        pedido = Some(Pedido::Ir(e.responder_notas(false)));
                    }
                }
                Passo::Produtos => {
                    for (i, m) in mod_estoque::modelos_estrutura::MODELOS.iter().enumerate() {
                        let b = if i == 0 {
                            Botao::primario(m.nome)
                        } else {
                            Botao::secundario(m.nome)
                        };
                        if ui.add(b).clicked() {
                            pedido = Some(Pedido::Modelo(m.id));
                        }
                    }
                    if ui.add(Botao::fantasma("Deixar para depois")).clicked() {
                        pedido = Some(Pedido::Ir(e.avancar()));
                    }
                }
                _ => {
                    if ui.add(Botao::primario("Ver os primeiros passos")).clicked() {
                        pedido = Some(Pedido::PrimeirosPassos);
                    }
                    if ui.add(Botao::secundario("Concluir")).clicked() {
                        pedido = Some(Pedido::Sair);
                    }
                }
            }
            if i > 0 && ui.add(Botao::fantasma("Voltar")).clicked() {
                pedido = Some(Pedido::Ir(e.voltar()));
            }
        });
    });
    ui.add_space(Espaco::E12);
    pedido
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sem_notas_o_assistente_pula_o_fiscal_e_com_notas_passa_por_tudo() {
        let mut e = EstadoAssistente::default();
        assert_eq!(e.sequencia().len(), 11);
        assert_eq!(e.avancar(), Passo::Notas);
        assert_eq!(e.responder_notas(false), Passo::PlanoDeContas);
        assert_eq!(e.sequencia().len(), 6);
        assert_eq!(e.voltar(), Passo::Notas);
        assert_eq!(e.responder_notas(true), Passo::Certificado);
        assert_eq!(e.passo.tela(), Tela::Fiscal(Some(SecaoFiscal::Certificado)));
        for esperado in [
            Passo::Dados,
            Passo::Conexao,
            Passo::Nfce,
            Passo::Nfe,
            Passo::PlanoDeContas,
            Passo::Produtos,
            Passo::Equipe,
        ] {
            assert_eq!(e.avancar(), esperado);
        }
        assert_eq!(e.passo.tela(), Tela::Acesso);
        assert_eq!(e.avancar(), Passo::Pronto);
        assert_eq!(e.avancar(), Passo::Pronto, "o último fica");

        // A faixa desenha cada passo.
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        for p in e.sequencia() {
            e.passo = p;
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| faixa(ui, &mut e));
            });
        }
    }
}
