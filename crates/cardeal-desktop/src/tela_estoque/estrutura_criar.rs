//! Criar e duplicar grupos sem formulário: uma barra no topo da árvore ("digite o nome, Enter"),
//! "colar uma lista" com o recuo dizendo o nível e "duplicar" com tudo que há dentro. Nenhum
//! código para inventar — ele é gerado a partir do nome.

use super::*;
use cardeal_ui::organisms::{Dialogo, Painel};
use mod_estoque::hierarquia::{nome_do_nivel, NIVEL_MAXIMO};
use mod_estoque::{AdicionarGrupos, DuplicarGrupo, GruposCriados};

/// O estado da criação rápida.
#[derive(Default)]
pub(super) struct EstadoCriar {
    nome: String,
    lista_aberta: bool,
    lista: String,
    duplicando: Option<Id>,
    nome_da_copia: String,
    /// Devolve o foco ao campo depois de criar, para digitar o próximo sem pegar no mouse.
    foco: bool,
}

/// "Bebidas › Refrigerantes" do grupo selecionado.
fn caminho(estado: &EstadoTelaEstoque, id: Id) -> String {
    estado
        .est
        .nos_para_seletor()
        .into_iter()
        .find(|(i, _)| *i == id)
        .map_or_else(String::new, |(_, c)| c)
}

/// Cria os grupos de `texto` dentro de `pai`; devolve se deu certo.
fn adicionar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
    pai: Option<Id>,
    texto: String,
) -> bool {
    let r: Result<GruposCriados, _> = motor.executar(
        sessao,
        "estoque.adicionar_grupos.v1",
        &AdicionarGrupos { pai, texto },
    );
    match r {
        Ok(g) => {
            if let Some(p) = pai {
                estado.est.recolhidos.remove(&p);
            }
            estado.carregar(motor, sessao);
            let msg = match g.criados {
                0 => "Já existia — nada novo foi criado".to_owned(),
                n => cardeal_kernel::contagem(n, "grupo criado", "grupos criados"),
            };
            notificar(ctx, Notificacao::sucesso(msg));
            true
        }
        Err(e) => {
            notificar(ctx, Notificacao::erro(e.mensagem));
            false
        }
    }
}

/// A barra de criação rápida, no alto da árvore.
pub(super) fn barra(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    let selecionado = estado
        .est
        .selecionado
        .and_then(|s| estado.est.no(s).cloned());
    let onde = selecionado.as_ref().map_or_else(
        || "no primeiro nível".to_owned(),
        |n| format!("dentro de {}", caminho(estado, n.id)),
    );
    Painel::novo().plano().mostrar(ui, |ui| {
        ui.add(Rotulo::sobrelinha(format!("Adicionar {onde}")));
        ui.add_space(Espaco::E4);
        let r = ui.add(
            Campo::novo("", &mut estado.est.criar.nome)
                .marcador("Digite o nome e tecle Enter — ex.: Bebidas"),
        );
        if std::mem::take(&mut estado.est.criar.foco) {
            r.request_focus();
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(Espaco::E8);

        let nivel_novo = selecionado.as_ref().map_or(1, |n| n.nivel + 1);
        let cabe = nivel_novo <= NIVEL_MAXIMO;
        let pronto = !estado.est.criar.nome.trim().is_empty();
        let mut acao: Option<Option<Id>> = None;
        ui.horizontal_wrapped(|ui| {
            let rotulo = format!("+ {}", nome_do_nivel(nivel_novo));
            let dentro = ui.add(Botao::primario(rotulo).habilitado(pronto && cabe));
            if dentro.clicked() || (enter && pronto && cabe) {
                acao = Some(selecionado.as_ref().map(|n| n.id));
            }
            if let Some(n) = &selecionado {
                let ao_lado = format!("+ {} ao lado", nome_do_nivel(n.nivel));
                if ui
                    .add(Botao::secundario(ao_lado).habilitado(pronto))
                    .clicked()
                {
                    acao = Some(n.pai);
                }
                if ui.add(Botao::secundario("Duplicar")).clicked() {
                    estado.est.criar.duplicando = Some(n.id);
                    estado.est.criar.nome_da_copia = format!("{} (cópia)", n.nome);
                }
            }
            if ui.add(Botao::fantasma("Colar uma lista…")).clicked() {
                estado.est.criar.lista_aberta = true;
            }
        });
        if !cabe {
            ui.add(Rotulo::apoio(format!(
                "{} é o último nível: não dá para criar nada dentro dele.",
                nome_do_nivel(NIVEL_MAXIMO)
            )));
        }
        if let Some(pai) = acao {
            let texto = std::mem::take(&mut estado.est.criar.nome);
            if adicionar(ui.ctx(), motor, sessao, estado, pai, texto.clone()) {
                estado.est.criar.foco = true;
            } else {
                estado.est.criar.nome = texto;
            }
        }
    });
}

/// "Colar uma lista" e "Duplicar", quando abertos.
pub(super) fn dialogos(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    if estado.est.criar.lista_aberta {
        dialogo_lista(ctx, motor, sessao, estado);
    }
    if estado.est.criar.duplicando.is_some() {
        dialogo_duplicar(ctx, motor, sessao, estado);
    }
}

fn dialogo_lista(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    let pai = estado.est.selecionado;
    let onde = pai.map_or_else(
        || "no primeiro nível".to_owned(),
        |p| format!("dentro de {}", caminho(estado, p)),
    );
    let fechar = Dialogo::nova("Colar uma lista").largura(620.0).mostrar(
        ctx,
        estado,
        |ui, estado| {
            ui.add(Rotulo::apoio(format!(
                "Um nome por linha, criados {onde}. Para criar o nível de baixo, comece a linha \
                 com espaços (dois, por exemplo). Dá para colar direto do Excel ou do Word."
            )));
            ui.add_space(Espaco::E12);
            ui.add(
                Campo::novo("Nomes", &mut estado.est.criar.lista)
                    .multilinha(12)
                    .marcador("BEBIDAS\n  Refrigerantes\n    Lata\n  Sucos\nPADARIA"),
            );
        },
        |ui, estado| {
            let pronto = !estado.est.criar.lista.trim().is_empty();
            if ui
                .add(Botao::primario("Criar tudo").habilitado(pronto))
                .clicked()
            {
                let texto = estado.est.criar.lista.clone();
                if adicionar(ui.ctx(), motor, sessao, estado, pai, texto) {
                    estado.est.criar.lista.clear();
                    estado.est.criar.lista_aberta = false;
                }
            }
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                estado.est.criar.lista_aberta = false;
            }
        },
    );
    if fechar {
        estado.est.criar.lista_aberta = false;
    }
}

fn dialogo_duplicar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    let Some(origem) = estado.est.criar.duplicando else {
        return;
    };
    let quem = estado
        .est
        .no(origem)
        .map(|n| n.nome.clone())
        .unwrap_or_default();
    let fechar = Dialogo::nova("Duplicar grupo").largura(520.0).mostrar(
        ctx,
        estado,
        |ui, estado| {
            ui.add(Rotulo::apoio(format!(
                "A cópia de {quem} nasce no mesmo lugar, com tudo que há dentro dele e com a \
                 mesma margem, comissão e perfil fiscal. Os produtos não são copiados."
            )));
            ui.add_space(Espaco::E12);
            ui.add(Campo::novo(
                "Nome da cópia",
                &mut estado.est.criar.nome_da_copia,
            ));
        },
        |ui, estado| {
            let nome = estado.est.criar.nome_da_copia.trim().to_owned();
            if ui
                .add(Botao::primario("Duplicar").habilitado(!nome.is_empty()))
                .clicked()
            {
                let r: Result<GruposCriados, _> = motor.executar(
                    sessao,
                    "estoque.duplicar_grupo.v1",
                    &DuplicarGrupo { origem, nome },
                );
                match r {
                    Ok(g) => {
                        estado.carregar(motor, sessao);
                        if let Some(novo) = g.primeiro {
                            estado.est.selecionar(novo);
                        }
                        estado.est.criar.duplicando = None;
                        notificar(
                            ui.ctx(),
                            Notificacao::sucesso(cardeal_kernel::contagem(
                                g.criados,
                                "grupo criado",
                                "grupos criados",
                            )),
                        );
                    }
                    Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
                }
            }
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                estado.est.criar.duplicando = None;
            }
        },
    );
    if fechar {
        estado.est.criar.duplicando = None;
    }
}
