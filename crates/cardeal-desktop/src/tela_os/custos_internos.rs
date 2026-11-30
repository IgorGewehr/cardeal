//! Ordens de serviço › detalhe › **Custos internos**: o que a OS custou e o cliente não vê
//! (deslocamento, motoboy, serviço terceirizado, material de consumo, uma taxa), para o lucro
//! do mês sair certo — `mod_os::custo_interno`. Assim como o custo da peça, nada daqui vai
//! para o PDF da OS, o orçamento ou a nota: o painel só aparece para quem vê a margem
//! (`os.margem.ver`), e o "Resultado" logo abaixo já desconta o total.

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Dinheiro, Id};
use cardeal_ui::atoms::{Botao, Divisor, Etiqueta, Rotulo, ValorDinheiro};
use cardeal_ui::molecules::{Campo, SeletorOpcao};
use cardeal_ui::organisms::{notificar, Notificacao, Painel};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_os::{
    CategoriaCustoInterno, CustoInterno, CustoInternoRegistrado, CustosInternosDaOrdem,
    DetalheOrdem, EstadoOs, RegistrarCustoInterno, RemoverCustoInterno,
};

/// Os custos internos da OS aberta e o formulário.
#[derive(Default)]
pub(super) struct EstadoCustosInternos {
    /// A OS cujos custos estão carregados (`None` = reler).
    ordem: Option<Id>,
    lista: Vec<CustoInterno>,
    categoria: Option<CategoriaCustoInterno>,
    descricao: String,
    valor: String,
}

impl EstadoCustosInternos {
    fn atualizar(&mut self, motor: &Motor, sessao: &Sessao, ordem: Id) {
        if self.ordem == Some(ordem) {
            return;
        }
        if self.ordem.is_some() {
            self.descricao.clear();
            self.valor.clear();
            self.categoria = None;
        }
        self.ordem = Some(ordem);
        self.lista = motor
            .consultar(
                sessao,
                "os.custos_internos_da_ordem.v1",
                &CustosInternosDaOrdem {
                    ordem_servico: ordem,
                },
            )
            .unwrap_or_default();
    }

    /// Força reler na próxima vez (a garantia lançou ou tirou um custo).
    pub(super) fn invalidar(&mut self) {
        self.ordem = None;
    }

    /// A soma dos custos da OS `ordem` (zero se ainda não carregados para ela).
    pub(super) fn total(&self, ordem: Id) -> Dinheiro {
        if self.ordem != Some(ordem) {
            return Dinheiro::ZERO;
        }
        self.lista
            .iter()
            .fold(Dinheiro::ZERO, |acc, c| acc + c.valor)
    }
}

/// O bloco "Custos internos" (some para quem não vê a margem).
pub(super) fn secao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoCustosInternos,
    detalhe: &DetalheOrdem,
) {
    if !sessao.concede("os.margem.ver") {
        return;
    }
    let os = &detalhe.ordem;
    estado.atualizar(motor, sessao, os.id);
    let pode = sessao.concede("os.custo_interno.registrar") && os.estado != EstadoOs::Cancelada;
    let total = estado.total(os.id);
    let mut remover = None;
    let mut adicionar = false;
    Painel::novo()
        .plano()
        .titulo("Custos internos")
        .mostrar_com_acoes(
            ui,
            |ui| {
                ui.add(ValorDinheiro::novo(total));
                ui.add(Etiqueta::neutra("o cliente não vê"));
            },
            |ui| {
                ui.add(
                    Rotulo::apoio(
                        "O que esta OS custou além das peças e da mão de obra — deslocamento, \
                         motoboy, serviço de terceiro, material de consumo. Sai do lucro da OS \
                         e do Rendimento do mês; não aparece no PDF, no orçamento nem na nota.",
                    )
                    .quebravel(),
                );
                ui.add_space(Espaco::E8);
                if estado.lista.is_empty() {
                    ui.add(Rotulo::apoio("Nenhum custo interno lançado."));
                }
                for (i, c) in estado.lista.iter().enumerate() {
                    if i > 0 {
                        ui.add_space(Espaco::E4);
                        ui.add(Divisor::novo());
                        ui.add_space(Espaco::E4);
                    }
                    ui.horizontal(|ui| {
                        ui.add(Etiqueta::neutra(c.categoria.rotulo()));
                        if c.garantia.is_some() {
                            ui.add(Etiqueta::atencao("garantia"));
                        }
                        if !c.descricao.is_empty() {
                            ui.add(Rotulo::interface(c.descricao.clone()));
                        }
                        ui.add(Rotulo::apoio(c.data.formatar()));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if pode && ui.add(Botao::fantasma("Remover").pequeno()).clicked() {
                                remover = Some(c.id);
                            }
                            ui.add(ValorDinheiro::novo(c.valor));
                        });
                    });
                }
                if pode {
                    ui.add_space(Espaco::E12);
                    ui.add(Divisor::novo());
                    ui.add_space(Espaco::E12);
                    let ok = estado.categoria.is_some() && !estado.valor.trim().is_empty();
                    ui.columns(4, |c| {
                        SeletorOpcao::novo("Tipo de custo", &mut estado.categoria)
                            .placeholder("Escolha…")
                            .opcoes(CategoriaCustoInterno::TODAS.map(|k| (k, k.rotulo())))
                            .mostrar(&mut c[0]);
                        c[1].add(
                            Campo::novo("O que foi", &mut estado.descricao)
                                .marcador("Ex.: motoboy até o fornecedor"),
                        );
                        c[2].add(Campo::novo("Valor", &mut estado.valor).marcador("25,00"));
                        c[3].add_space(Espaco::E24);
                        adicionar = c[3]
                            .add(
                                Botao::secundario("+ Lançar custo")
                                    .preenche_largura()
                                    .habilitado(ok),
                            )
                            .clicked();
                    });
                }
            },
        );
    if adicionar {
        lancar(ui.ctx(), motor, sessao, estado, os.id);
    }
    if let Some(custo) = remover {
        match motor.executar(
            sessao,
            "os.remover_custo_interno.v1",
            &RemoverCustoInterno {
                ordem_servico: os.id,
                custo,
            },
        ) {
            Ok(()) => {
                estado.ordem = None;
                estado.atualizar(motor, sessao, os.id);
                notificar(ui.ctx(), Notificacao::sucesso("Custo removido"));
            }
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
}

fn lancar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoCustosInternos,
    ordem: Id,
) {
    let Some(categoria) = estado.categoria else {
        return;
    };
    let Ok(valor) = estado.valor.trim().parse::<Dinheiro>() else {
        notificar(
            ctx,
            Notificacao::aviso("Valor inválido — use, por exemplo, 25,00"),
        );
        return;
    };
    let r: Result<CustoInternoRegistrado, _> = motor.executar(
        sessao,
        "os.registrar_custo_interno.v1",
        &RegistrarCustoInterno {
            ordem_servico: ordem,
            categoria,
            descricao: estado.descricao.clone(),
            valor,
        },
    );
    match r {
        Ok(_) => {
            estado.ordem = None;
            estado.atualizar(motor, sessao, ordem);
            estado.descricao.clear();
            estado.valor.clear();
            notificar(ctx, Notificacao::sucesso("Custo interno lançado"));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}
