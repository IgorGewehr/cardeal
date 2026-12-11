//! Edição da árvore em massa: arrastar e soltar, marcar vários grupos e agir sobre todos
//! (mover, margem, comissão, excluir) e a exclusão de grupo com o destino dos produtos.

use super::*;
use cardeal_kernel::Percentual;
use cardeal_ui::molecules::SeletorOpcao;
use cardeal_ui::organisms::{Dialogo, Painel};
use mod_estoque::NoArvoreGrupo;
use mod_estoque::{
    DefinirComissaoDoGrupo, DefinirMargemDoGrupo, ExcluirGrupoProduto, MoverGrupoProduto,
};

/// Uma exclusão esperando a confirmação.
pub(super) struct Exclusao {
    ids: Vec<Id>,
    destino: Option<Id>,
}

/// Os grupos que o gesto alcança: todos os marcados, se o arrastado é um deles; senão, só ele.
fn alvos(e: &super::estrutura::EstadoEstrutura, origem: Id) -> Vec<Id> {
    if e.marcados.contains(&origem) {
        e.nos
            .iter()
            .filter(|n| e.marcados.contains(&n.id))
            .map(|n| n.id)
            .collect()
    } else {
        vec![origem]
    }
}

/// Soltou `origem` sobre `destino` (`None` = primeiro nível).
pub(super) fn soltar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
    origem: Id,
    destino: Option<Id>,
) {
    let ids = alvos(&estado.est, origem);
    mover(ctx, motor, sessao, estado, &ids, destino);
}

fn mover(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
    ids: &[Id],
    destino: Option<Id>,
) {
    let (mut feitos, mut erro) = (0_usize, None);
    // O filho de um grupo marcado acompanha o pai: mover os dois achataria a árvore.
    let tem_ancestral_marcado = |id: Id| {
        let mut atual = estado.est.no(id).and_then(|n| n.pai);
        while let Some(p) = atual {
            if ids.contains(&p) {
                return true;
            }
            atual = estado.est.no(p).and_then(|n| n.pai);
        }
        false
    };
    let ids: Vec<Id> = ids
        .iter()
        .copied()
        .filter(|id| !tem_ancestral_marcado(*id))
        .collect();
    for id in &ids {
        let ja_la = estado.est.no(*id).is_some_and(|n| n.pai == destino);
        if Some(*id) == destino || ja_la {
            continue;
        }
        match motor.executar(
            sessao,
            "estoque.mover_grupo_produto.v1",
            &MoverGrupoProduto {
                grupo: *id,
                novo_pai: destino,
            },
        ) {
            Ok(()) => {
                feitos += 1;
                // O destino aberto mostra o que acabou de chegar.
                if let Some(d) = destino {
                    estado.est.recolhidos.remove(&d);
                }
                // A árvore em memória acompanha, para o próximo item validar contra o novo lugar.
                if let Some(n) = estado.est.nos.iter_mut().find(|n| n.id == *id) {
                    n.pai = destino;
                }
            }
            Err(e) => {
                erro = Some(e.mensagem);
                break;
            }
        }
    }
    estado.carregar(motor, sessao);
    match (erro, feitos) {
        (Some(m), _) => notificar(ctx, Notificacao::erro(m)),
        (None, 0) => {}
        (None, n) => notificar(
            ctx,
            Notificacao::sucesso(format!(
                "{} {}",
                cardeal_kernel::contagem(n as u64, "grupo movido", "grupos movidos"),
                destino
                    .and_then(|d| estado.est.no(d).map(|x| format!("para \"{}\"", x.nome)))
                    .unwrap_or_else(|| "para o primeiro nível".to_owned())
            )),
        ),
    }
}

fn destinos_comuns(e: &super::estrutura::EstadoEstrutura) -> Vec<(Id, String)> {
    let mut it = e.marcados.iter();
    let Some(primeiro) = it.next() else {
        return Vec::new();
    };
    let mut comuns = e.destinos_validos(*primeiro);
    for outro in it {
        let v = e.destinos_validos(*outro);
        comuns.retain(|(id, _)| v.iter().any(|(o, _)| o == id));
    }
    comuns.retain(|(id, _)| !e.marcados.contains(id));
    comuns
}

fn percentual(ctx: &egui::Context, texto: &str, rotulo: &str) -> Option<Percentual> {
    if let Ok(p) = Percentual::de_str(texto.trim()) {
        Some(p)
    } else {
        notificar(
            ctx,
            Notificacao::erro(format!("Informe {rotulo} como número, ex.: 20")),
        );
        None
    }
}

/// A barra das ações em lote — só aparece com grupos marcados.
pub(super) fn barra(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    if estado.est.marcados.is_empty() {
        return;
    }
    let n = estado.est.marcados.len();
    let destinos = destinos_comuns(&estado.est);
    let mut pedido_mover = false;
    let mut pedido_margem = None;
    let mut pedido_comissao = None;
    let mut pedido_excluir = false;
    let mut limpar = false;
    Painel::novo().compacto().mostrar(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(Etiqueta::info(cardeal_kernel::contagem(
                n as u64, "marcado", "marcados",
            )));
            ui.add(Rotulo::apoio(
                "As ações abaixo valem para todos. Arrastar um marcado leva todos juntos.",
            ));
        });
        ui.add_space(Espaco::E8);
        if destinos.is_empty() {
            ui.add(Rotulo::apoio(
                "Não há destino em comum que caiba na estrutura (limite de quatro níveis).",
            ));
        } else {
            ui.horizontal(|ui| {
                SeletorOpcao::novo("Mover para", &mut estado.est.lote_para)
                    .opcoes(destinos)
                    .mostrar(ui);
                if ui
                    .add_enabled(estado.est.lote_para.is_some(), Botao::secundario("Mover"))
                    .clicked()
                {
                    pedido_mover = true;
                }
            });
        }
        ui.add_space(Espaco::E8);
        ui.columns(2, |c| {
            c[0].add(Campo::novo("Margem (%)", &mut estado.est.lote_margem).marcador("ex.: 20"));
            if c[0].add(Botao::secundario("Aplicar margem")).clicked() {
                pedido_margem = percentual(c[0].ctx(), &estado.est.lote_margem, "a margem");
            }
            c[1].add(Campo::novo("Comissão (%)", &mut estado.est.lote_comissao).marcador("ex.: 3"));
            if c[1].add(Botao::secundario("Aplicar comissão")).clicked() {
                pedido_comissao = percentual(c[1].ctx(), &estado.est.lote_comissao, "a comissão");
            }
        });
        ui.add_space(Espaco::E8);
        ui.horizontal(|ui| {
            if ui.add(Botao::destrutivo("Excluir marcados…")).clicked() {
                pedido_excluir = true;
            }
            if ui.add(Botao::fantasma("Limpar seleção")).clicked() {
                limpar = true;
            }
        });
    });
    ui.add_space(Espaco::E8);
    let ids: Vec<Id> = estado
        .est
        .nos
        .iter()
        .filter(|g| estado.est.marcados.contains(&g.id))
        .map(|g| g.id)
        .collect();
    if pedido_mover {
        let destino = estado.est.lote_para.filter(|d| *d != Id::NULO);
        mover(ui.ctx(), motor, sessao, estado, &ids, destino);
        estado.est.lote_para = None;
    }
    if let Some(m) = pedido_margem {
        aplicar_percentual(ui.ctx(), motor, sessao, estado, &ids, |g| {
            motor.executar(
                sessao,
                "estoque.definir_margem_do_grupo.v1",
                &DefinirMargemDoGrupo {
                    grupo: g,
                    margem: Some(m),
                },
            )
        });
    }
    if let Some(c) = pedido_comissao {
        aplicar_percentual(ui.ctx(), motor, sessao, estado, &ids, |g| {
            motor.executar(
                sessao,
                "estoque.definir_comissao_do_grupo.v1",
                &DefinirComissaoDoGrupo {
                    grupo: g,
                    comissao: Some(c),
                },
            )
        });
    }
    if pedido_excluir {
        estado.est.exclusao = Some(Exclusao { ids, destino: None });
    }
    if limpar {
        estado.est.marcados.clear();
    }
}

fn aplicar_percentual(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
    ids: &[Id],
    mut f: impl FnMut(Id) -> Result<(), cardeal_kernel::Erro>,
) {
    let mut erro = None;
    for id in ids {
        if let Err(e) = f(*id) {
            erro = Some(e.mensagem);
            break;
        }
    }
    estado.carregar(motor, sessao);
    match erro {
        Some(m) => notificar(ctx, Notificacao::erro(m)),
        None => notificar(
            ctx,
            Notificacao::sucesso(format!(
                "Aplicado a {}",
                cardeal_kernel::contagem(ids.len() as u64, "grupo", "grupos")
            )),
        ),
    }
}

/// O botão de excluir do grupo aberto.
pub(super) fn bloco_excluir(ui: &mut egui::Ui, estado: &mut EstadoTelaEstoque, no: &NoArvoreGrupo) {
    if ui.add(Botao::destrutivo("Excluir este grupo…")).clicked() {
        estado.est.exclusao = Some(Exclusao {
            ids: vec![no.id],
            destino: None,
        });
    }
    ui.add_space(Espaco::E8);
}

/// O diálogo de exclusão: diz o que sai e pergunta para onde vão os produtos.
pub(super) fn dialogo_exclusao(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    let Some(mut ex) = estado.est.exclusao.take() else {
        return;
    };
    let produtos: u64 = estado
        .est
        .nos
        .iter()
        .filter(|n| ex.ids.contains(&n.id))
        .map(|n| u64::from(n.produtos_diretos))
        .sum();
    let nomes: Vec<String> = estado
        .est
        .nos
        .iter()
        .filter(|n| ex.ids.contains(&n.id))
        .map(|n| n.nome.clone())
        .collect();
    let destinos: Vec<(Id, String)> = estado
        .est
        .nos_para_seletor()
        .into_iter()
        .filter(|(id, _)| !ex.ids.contains(id))
        .collect();
    let pronto = produtos == 0 || ex.destino.is_some();
    let (mut confirmar, mut fechar) = (false, false);
    let titulo = if ex.ids.len() == 1 {
        "Excluir grupo".to_owned()
    } else {
        format!("Excluir {} grupos", ex.ids.len())
    };
    let fechou = Dialogo::nova(titulo).largura(560.0).mostrar(
        ctx,
        &mut ex,
        |ui, ex| {
            ui.add(Rotulo::campo(format!("Sai da estrutura: {}.", nomes.join(", "))).quebravel());
            ui.add(
                Rotulo::apoio(
                    "Só sai quem não tem subgrupos que ficariam de fora; marque os de baixo \
                     junto, ou mova-os antes.",
                )
                .quebravel(),
            );
            if produtos > 0 {
                ui.add_space(Espaco::E12);
                ui.add(
                    Rotulo::campo(format!(
                        "{} ficam sem grupo se nada for feito. Para onde eles vão?",
                        cardeal_kernel::contagem(produtos, "produto", "produtos")
                    ))
                    .quebravel(),
                );
                SeletorOpcao::novo("Os produtos vão para", &mut ex.destino)
                    .opcoes(destinos.clone())
                    .mostrar(ui);
            }
        },
        |ui, _| {
            if ui
                .add(Botao::destrutivo("Excluir agora").habilitado(pronto))
                .clicked()
            {
                confirmar = true;
            }
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                fechar = true;
            }
        },
    );
    if confirmar {
        executar_exclusao(ctx, motor, sessao, estado, &ex);
        return;
    }
    if !(fechar || fechou) {
        estado.est.exclusao = Some(ex);
    }
}

fn executar_exclusao(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
    ex: &Exclusao,
) {
    // Os de baixo primeiro: um pai só sai depois dos filhos marcados.
    let mut ordem: Vec<(u8, Id)> = ex
        .ids
        .iter()
        .filter_map(|id| estado.est.no(*id).map(|n| (n.nivel, *id)))
        .collect();
    ordem.sort_by_key(|(nivel, _)| std::cmp::Reverse(*nivel));
    let (mut feitos, mut erro) = (0_usize, None);
    for (_, id) in ordem {
        match motor.executar(
            sessao,
            "estoque.excluir_grupo_produto.v1",
            &ExcluirGrupoProduto {
                grupo: id,
                destino_dos_produtos: ex.destino,
            },
        ) {
            Ok(_) => feitos += 1,
            Err(e) => {
                erro = Some(e.mensagem);
                break;
            }
        }
    }
    estado.est.marcados.clear();
    estado.est.selecionado = None;
    estado.carregar(motor, sessao);
    match erro {
        Some(m) => notificar(ctx, Notificacao::erro(m)),
        None => notificar(
            ctx,
            Notificacao::sucesso(format!(
                "{} excluídos",
                cardeal_kernel::contagem(feitos as u64, "grupo", "grupos")
            )),
        ),
    }
}
