//! O "como vai ser pago" compartilhado entre faturar OS e dar baixa no Financeiro: monta o
//! organismo [`SeletorPagamento`] com os meios de `mod-financeiro`, carrega as contas
//! bancárias candidatas e cria uma conta nova no meio do fluxo, sem sair do diálogo.

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Data, Dinheiro, Id};
use cardeal_ui::atoms::Botao;
use cardeal_ui::molecules::Campo;
use cardeal_ui::organisms::{notificar, CondicaoPagamento, Notificacao, SeletorPagamento};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_financeiro::{
    ContaBancariaCriada, ContasDisponiveis, CriarContaBancaria, ItemContaDisponivel, MeioPagamento,
};

/// Se o bloco oferece "A prazo", e como.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prazo {
    /// Só à vista (dar baixa numa parcela).
    Nenhum,
    /// À vista ou parcelado (faturar OS).
    Parcelado,
    /// À vista ou um vencimento só (a peça que chegou).
    Unico,
    /// À vista ou a prazo, sem campo nenhum no "a prazo": a tela pergunta o vencimento e as
    /// parcelas por conta própria (o lançamento do Financeiro).
    Externo,
}

/// A condição de pagamento com os tipos do financeiro.
pub type Condicao = CondicaoPagamento<MeioPagamento, Id>;

/// Estado completo do bloco de pagamento de um diálogo: a condição escolhida, as contas
/// bancárias (carregadas uma vez) e o miniformulário de conta nova.
#[derive(Debug, Clone)]
pub struct EstadoPagamento {
    /// O que foi escolhido.
    pub condicao: Condicao,
    contas: Vec<ItemContaDisponivel>,
    contas_carregadas: bool,
    criando_conta: bool,
    nova_conta_nome: String,
    /// Financeiro: toda conta (caixas e bancos) serve a qualquer meio — mesmo "Dinheiro" pede
    /// a conta, porque a empresa pode ter vários caixas.
    todas_as_contas: bool,
    meio_anterior: Option<MeioPagamento>,
}

impl EstadoPagamento {
    /// À vista, começando pelo meio dado.
    pub fn novo(meio: MeioPagamento) -> Self {
        Self {
            condicao: Condicao::com_meio(meio),
            contas: Vec::new(),
            contas_carregadas: false,
            criando_conta: false,
            nova_conta_nome: String::new(),
            todas_as_contas: false,
            meio_anterior: None,
        }
    }

    /// Todo meio — também Dinheiro — pede a conta, entre caixas e bancos.
    #[must_use]
    pub fn com_todas_as_contas(mut self) -> Self {
        self.todas_as_contas = true;
        self
    }

    /// A conta de destino a mandar para o backend: só quando o meio cai no banco (Dinheiro vai
    /// sempre para o Caixa, pelo papel do meio).
    pub fn conta_destino(&self) -> Option<Id> {
        if self.todas_as_contas {
            return self.condicao.conta;
        }
        match self.condicao.meio {
            Some(MeioPagamento::Pix | MeioPagamento::Cartao) => self.condicao.conta,
            _ => None,
        }
    }

    /// O meio escolhido, ou um aviso para a tela mostrar.
    ///
    /// # Errors
    /// Mensagem pronta para o usuário quando falta o meio, ou a conta de um meio bancário
    /// com mais de uma conta cadastrada.
    pub fn meio_validado(&self) -> Result<MeioPagamento, &'static str> {
        let meio = self.condicao.meio.ok_or("Escolha o meio de pagamento.")?;
        let pede_conta =
            self.todas_as_contas || matches!(meio, MeioPagamento::Pix | MeioPagamento::Cartao);
        if pede_conta && self.contas.len() > 1 && self.condicao.conta.is_none() {
            return Err(if self.todas_as_contas {
                "Escolha a conta ou o caixa."
            } else {
                "Escolha em qual conta bancária o valor caiu."
            });
        }
        Ok(meio)
    }

    /// O vencimento de uma condição a prazo de pagamento único.
    ///
    /// # Errors
    /// Mensagem para o usuário quando a data não é válida.
    pub fn vencimento_validado(&self) -> Result<Data, &'static str> {
        self.condicao
            .primeiro_vencimento
            .parse::<Data>()
            .map_err(|_| "Informe o vencimento (dd/mm/aaaa).")
    }

    /// Parcelas, 1º vencimento e intervalo de uma condição a prazo.
    ///
    /// # Errors
    /// Mensagem pronta para o usuário quando algum campo não é válido.
    pub fn prazo_validado(&self) -> Result<(u16, Data, i32), &'static str> {
        let c = &self.condicao;
        let parcelas = c
            .parcelas
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|n| (1..=60).contains(n))
            .ok_or("Parcelas: um número de 1 a 60.")?;
        let vencimento = c
            .primeiro_vencimento
            .parse::<Data>()
            .map_err(|_| "Informe o 1º vencimento (dd/mm/aaaa).")?;
        let intervalo = if parcelas == 1 {
            0
        } else {
            c.intervalo_dias
                .trim()
                .parse::<i32>()
                .ok()
                .filter(|d| (1..=365).contains(d))
                .ok_or("Intervalo: de 1 a 365 dias.")?
        };
        Ok((parcelas, vencimento, intervalo))
    }

    /// Desenha o bloco. `com_prazo` diz se (e como) oferece "A prazo".
    pub fn mostrar(
        &mut self,
        ui: &mut egui::Ui,
        motor: &Motor,
        sessao: &Sessao,
        id: &str,
        com_prazo: Prazo,
    ) {
        self.mostrar_com(ui, motor, sessao, id, com_prazo, None);
    }

    /// Como [`Self::mostrar`], e à vista pergunta "já pago?" com a caixa `pendente`
    /// (ver `SeletorPagamento::com_pendente`).
    pub fn mostrar_com(
        &mut self,
        ui: &mut egui::Ui,
        motor: &Motor,
        sessao: &Sessao,
        id: &str,
        com_prazo: Prazo,
        pendente: Option<&str>,
    ) {
        if !self.contas_carregadas {
            self.contas_carregadas = true;
            match motor.consultar(
                sessao,
                "financeiro.contas_disponiveis.v1",
                &ContasDisponiveis,
            ) {
                Ok(todas) => {
                    let todas: Vec<ItemContaDisponivel> = todas;
                    let com_caixas = self.todas_as_contas;
                    self.contas = todas
                        .into_iter()
                        .filter(|c| com_caixas || !c.e_caixa)
                        .collect();
                }
                Err(e) => notificar(
                    ui.ctx(),
                    Notificacao::erro("Não foi possível carregar as contas bancárias")
                        .detalhe(e.mensagem),
                ),
            }
        }
        if self.condicao.primeiro_vencimento.is_empty() {
            self.condicao.primeiro_vencimento = Data::hoje(cardeal_kernel::Fuso::BRASILIA)
                .mais_dias(30)
                .to_string();
        }

        if self.todas_as_contas {
            self.ajustar_conta_ao_meio();
        }
        let mut seletor = SeletorPagamento::novo(id, &mut self.condicao)
            .meio(MeioPagamento::Dinheiro, "Dinheiro", self.todas_as_contas)
            .meio(MeioPagamento::Pix, "Pix", true)
            .meio(MeioPagamento::Cartao, "Cartão", true)
            .contas(
                self.contas
                    .iter()
                    .map(|c| (c.conta, format!("{} ({})", c.nome, c.codigo))),
            );
        match com_prazo {
            Prazo::Nenhum => {}
            Prazo::Parcelado => seletor = seletor.com_prazo(),
            Prazo::Unico => seletor = seletor.com_prazo_unico(),
            Prazo::Externo => seletor = seletor.com_prazo_externo(),
        }
        if let Some(rotulo) = pendente {
            seletor = seletor.com_pendente(rotulo);
        }
        if seletor.mostrar(ui).pediu_nova_conta {
            self.criando_conta = true;
        }

        if self.criando_conta {
            ui.add_space(Espaco::E8);
            ui.horizontal(|ui| {
                ui.add(
                    Campo::novo("Nova conta bancária", &mut self.nova_conta_nome)
                        .marcador("ex.: Nubank, Banco do Brasil"),
                );
                if ui.add(Botao::primario("Criar")).clicked() {
                    self.criar_conta(ui.ctx(), motor, sessao);
                }
                if ui.add(Botao::secundario("Cancelar")).clicked() {
                    self.criando_conta = false;
                }
            });
        }
    }

    /// Trocou o meio: Dinheiro já vem no Caixa (a pessoa pode trocar por outro caixa); Pix e
    /// cartão pedem a conta (sozinha, se só houver uma entre os bancos).
    fn ajustar_conta_ao_meio(&mut self) {
        if self.meio_anterior == self.condicao.meio {
            return;
        }
        self.meio_anterior = self.condicao.meio;
        self.condicao.conta = match self.condicao.meio {
            Some(MeioPagamento::Dinheiro) => {
                self.contas.iter().find(|c| c.e_caixa).map(|c| c.conta)
            }
            _ => {
                let mut bancos = self.contas.iter().filter(|c| !c.e_caixa);
                match (bancos.next(), bancos.next()) {
                    (Some(unico), None) => Some(unico.conta),
                    _ => None,
                }
            }
        };
    }

    fn criar_conta(&mut self, ctx: &egui::Context, motor: &Motor, sessao: &Sessao) {
        let nome = self.nova_conta_nome.trim().to_owned();
        if nome.is_empty() {
            notificar(ctx, Notificacao::aviso("Informe o nome da conta."));
            return;
        }
        match motor.executar(
            sessao,
            "financeiro.criar_conta_bancaria.v1",
            &CriarContaBancaria { nome: nome.clone() },
        ) {
            Ok(c) => {
                let c: ContaBancariaCriada = c;
                self.contas.push(ItemContaDisponivel {
                    conta: c.conta,
                    codigo: c.codigo,
                    nome,
                    saldo: Dinheiro::ZERO,
                    e_caixa: false,
                });
                self.condicao.conta = Some(c.conta);
                self.criando_conta = false;
                self.nova_conta_nome.clear();
                notificar(ctx, Notificacao::sucesso("Conta criada"));
            }
            Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
        }
    }
}
