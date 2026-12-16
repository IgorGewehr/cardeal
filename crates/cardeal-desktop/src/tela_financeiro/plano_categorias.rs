//! O modo padrão da aba Plano de contas: o **plano financeiro 01–06**, o mesmo desenho do DFC.
//! As agrupadoras são fixas; dentro delas a pessoa cria, renomeia, move e desativa categorias.

use super::plano_contas::EstadoPlano;
use super::*;
use cardeal_ui::organisms::{ArvoreHierarquia, NoArvore};
use mod_financeiro::plano_financeiro::{
    CategoriaNoPlanoCriada, CriarCategoriaNoPlano, ItemDoPlanoFinanceiro, MoverCategoriaNoPlano,
    PlanoFinanceiro, GRUPOS,
};

/// O código do nó que junta as categorias que ainda não têm lugar no plano.
const SEM_GRUPO: &str = "sem";

/// O identificador de uma agrupadora na árvore: derivado do código, estável entre recargas.
pub(super) fn id_do_grupo(codigo: &str) -> Id {
    let mut bytes = [0xC0; 16];
    for (b, c) in bytes[1..].iter_mut().zip(codigo.bytes()) {
        *b = c;
    }
    Id::de_bytes(bytes)
}

impl EstadoPlano {
    pub(super) fn carregar_financeiro(&mut self, motor: &Motor, sessao: &Sessao) {
        if let Ok(v) = motor.consultar(sessao, "financeiro.plano_financeiro.v1", &PlanoFinanceiro) {
            self.financeiro = v;
        }
    }

    /// O código de uma categoria no plano (vazio se ela não tem grupo ou não foi carregada).
    pub(super) fn codigo_da_categoria(&self, categoria: Id) -> &str {
        self.financeiro
            .iter()
            .find(|i| i.categoria == Some(categoria))
            .map_or("", |i| i.codigo.as_str())
    }

    /// Como a categoria aparece num seletor: `03.01.01 · Aluguel`.
    pub(super) fn rotulo_da_categoria(&self, categoria: Id, nome: &str) -> String {
        match self.codigo_da_categoria(categoria) {
            "" => nome.to_owned(),
            codigo => format!("{codigo} · {nome}"),
        }
    }
}

/// Os nós da árvore, na ordem do plano, com o item de cada um.
pub(super) fn nos_do_plano(p: &EstadoPlano) -> Vec<(NoArvore, ItemDoPlanoFinanceiro)> {
    let mut saida = Vec::new();
    let mut sem_grupo_posto = false;
    for i in &p.financeiro {
        let sem = i.codigo.is_empty();
        if sem && !sem_grupo_posto {
            sem_grupo_posto = true;
            saida.push((
                NoArvore {
                    id: id_do_grupo(SEM_GRUPO),
                    nivel: 1,
                    rotulo: "Sem grupo — escolha onde entram no DFC".to_owned(),
                    apoio: None,
                    tem_filhos: true,
                },
                ItemDoPlanoFinanceiro {
                    codigo: SEM_GRUPO.to_owned(),
                    nome: "Sem grupo".to_owned(),
                    categoria: None,
                    especie: None,
                },
            ));
        }
        let nivel = if sem {
            2
        } else {
            u8::try_from(i.codigo.matches('.').count() + 1).unwrap_or(1)
        };
        saida.push((
            NoArvore {
                id: i.categoria.unwrap_or_else(|| id_do_grupo(&i.codigo)),
                nivel,
                rotulo: if sem {
                    i.nome.clone()
                } else {
                    format!("{} · {}", i.codigo, i.nome)
                },
                apoio: None,
                tem_filhos: i.categoria.is_none(),
            },
            i.clone(),
        ));
    }
    saida
}

pub(super) fn painel_categorias(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    ui.add(
        Rotulo::apoio(
            "O plano de contas já é o seu DFC: o que você lança numa categoria aparece na linha \
             dela. Clique num subgrupo para criar uma categoria, ou numa categoria para renomear \
             ou mudar de grupo.",
        )
        .quebravel(),
    );
    ui.add_space(Espaco::E12);
    ui.columns(2, |c| {
        arvore_categorias(&mut c[0], estado);
        detalhe_categoria(&mut c[1], motor, sessao, estado);
    });
    confirmar_desativacao(ui.ctx(), motor, sessao, estado);
}

fn arvore_categorias(ui: &mut egui::Ui, estado: &mut EstadoTelaFinanceiro) {
    let (nos, itens): (Vec<_>, Vec<_>) = nos_do_plano(&estado.plano).into_iter().unzip();
    if itens.is_empty() {
        EstadoVazio::novo(Icone::Dinheiro, "Nenhuma categoria ainda.").mostrar(ui);
        return;
    }
    let p = &mut estado.plano;
    // Na primeira vista os subgrupos começam recolhidos: cabe na tela e a pessoa vê a forma do
    // plano antes dos detalhes.
    if !p.grupos_recolhidos {
        p.grupos_recolhidos = true;
        for (n, i) in nos.iter().zip(&itens) {
            if i.categoria.is_none() && n.nivel > 1 {
                p.recolhidos.insert(n.id);
            }
        }
    }
    let resposta = ArvoreHierarquia::nova(&nos, &mut p.recolhidos)
        .selecionado(p.selecionada)
        .mostrar(ui, |_, _| {});
    if let Some(id) = resposta.clicado {
        p.selecionada = Some(id);
        p.nome_novo.clear();
        p.nome_edicao.clear();
        p.grupo_destino = None;
        p.confirmar_desativar = false;
    }
}

fn selecionado(p: &EstadoPlano) -> Option<ItemDoPlanoFinanceiro> {
    let s = p.selecionada?;
    nos_do_plano(p)
        .into_iter()
        .find(|(n, _)| n.id == s)
        .map(|(_, i)| i)
}

fn detalhe_categoria(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let Some(item) = selecionado(&estado.plano) else {
        Painel::novo().plano().mostrar(ui, |ui| {
            ui.add(Rotulo::apoio(
                "Escolha um subgrupo para criar uma categoria dentro dele, ou uma categoria para \
                 renomear, mudar de grupo ou desativar.",
            ));
        });
        return;
    };
    let pode = sessao.concede("financeiro.plano.editar");
    Painel::novo()
        .plano()
        .mostrar(ui, |ui| match item.categoria {
            None => detalhe_do_grupo(ui, motor, sessao, estado, &item, pode),
            Some(cat) => detalhe_da_categoria(ui, motor, sessao, estado, &item, cat, pode),
        });
}

fn detalhe_do_grupo(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    item: &ItemDoPlanoFinanceiro,
    pode: bool,
) {
    let sem = item.codigo == SEM_GRUPO;
    ui.add(Rotulo::sobrelinha(if sem {
        "Fora do plano"
    } else {
        "Grupo do plano de contas"
    }));
    ui.add(Rotulo::titulo_secao(if sem {
        item.nome.clone()
    } else {
        format!("{} · {}", item.codigo, item.nome)
    }));
    let dentro = estado
        .plano
        .financeiro
        .iter()
        .filter(|i| {
            i.categoria.is_some()
                && if sem {
                    i.codigo.is_empty()
                } else {
                    i.codigo.starts_with(&format!("{}.", item.codigo))
                }
        })
        .count();
    ui.add(Rotulo::apoio(match dentro {
        1 => "1 categoria dentro dele".to_owned(),
        n => format!("{n} categorias dentro dele"),
    }));
    if sem {
        ui.add_space(Espaco::E8);
        ui.add(
            Rotulo::apoio(
                "São categorias que já existiam e o sistema não soube classificar. Clique em cada \
                 uma e escolha o grupo: os lançamentos antigos acompanham no DFC.",
            )
            .quebravel(),
        );
        return;
    }
    let recebe = GRUPOS
        .iter()
        .any(|g| g.codigo == item.codigo && (g.pai_no_razao.is_some() || g.conta_fixa.is_some()));
    if !recebe {
        ui.add_space(Espaco::E8);
        ui.add(Rotulo::apoio("Para criar uma categoria, escolha um dos subgrupos.").quebravel());
        return;
    }
    if !pode {
        return;
    }
    ui.add_space(Espaco::E16);
    ui.add(
        Campo::novo("Nova categoria neste grupo", &mut estado.plano.nome_novo)
            .marcador("ex.: Limpeza e conservação"),
    );
    // Só o investimento tem, no mesmo grupo, o que entra (venda de bem) e o que sai (compra).
    if item.codigo == "06" {
        ui.add_space(Espaco::E8);
        if let Some(e) = Abas::nova(&[(false, "Saída"), (true, "Entrada")])
            .selecionada(estado.plano.entrada_nova)
            .id_salt("plano-especie")
            .mostrar(ui)
        {
            estado.plano.entrada_nova = e;
        }
    }
    ui.add_space(Espaco::E8);
    let ok = !estado.plano.nome_novo.trim().is_empty();
    if ui
        .add(Botao::primario("Criar categoria").habilitado(ok))
        .clicked()
    {
        criar_categoria(ui.ctx(), motor, sessao, estado, &item.codigo);
    }
}

fn detalhe_da_categoria(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    item: &ItemDoPlanoFinanceiro,
    cat: Id,
    pode: bool,
) {
    ui.add(Rotulo::sobrelinha(match item.especie {
        Some(EspecieTitulo::Receber) => "Categoria de entrada",
        Some(EspecieTitulo::Pagar) => "Categoria de saída",
        None => "Categoria",
    }));
    ui.add(Rotulo::titulo_secao(item.nome.clone()));
    let grupo = GRUPOS
        .iter()
        .rfind(|g| item.codigo.starts_with(&format!("{}.", g.codigo)));
    ui.add(Rotulo::apoio(match grupo {
        Some(g) => format!("{} · em {} {}", item.codigo, g.codigo, g.nome),
        None => "Ainda sem grupo no plano de contas".to_owned(),
    }));
    if !pode {
        return;
    }
    if estado.plano.nome_edicao.is_empty() {
        estado.plano.nome_edicao.clone_from(&item.nome);
    }
    ui.add_space(Espaco::E16);
    ui.add(Campo::novo("Nome", &mut estado.plano.nome_edicao));
    ui.add_space(Espaco::E8);
    ui.horizontal(|ui| {
        if ui.add(Botao::secundario("Salvar nome")).clicked() {
            renomear_categoria(ui.ctx(), motor, sessao, estado, cat);
        }
        if ui.add(Botao::destrutivo("Desativar")).clicked() {
            estado.plano.confirmar_desativar = true;
        }
    });
    ui.add_space(Espaco::E16);
    let destinos: Vec<(usize, String)> = GRUPOS
        .iter()
        .enumerate()
        .filter(|(_, g)| g.pai_no_razao.is_some() || g.conta_fixa.is_some())
        .filter(|(_, g)| grupo.is_none_or(|atual| atual.codigo != g.codigo))
        .map(|(i, g)| (i, format!("{} · {}", g.codigo, g.nome)))
        .collect();
    SeletorOpcao::novo(
        if grupo.is_some() {
            "Mudar para outro grupo"
        } else {
            "Colocar no grupo"
        },
        &mut estado.plano.grupo_destino,
    )
    .opcoes(destinos)
    .placeholder("Escolha o grupo")
    .mostrar(ui);
    ui.add_space(Espaco::E8);
    if ui
        .add(Botao::secundario("Mover").habilitado(estado.plano.grupo_destino.is_some()))
        .clicked()
    {
        if let Some(g) = estado.plano.grupo_destino.and_then(|i| GRUPOS.get(i)) {
            mover_categoria(ui.ctx(), motor, sessao, estado, cat, g.codigo);
        }
    }
    ui.add_space(Espaco::E8);
    ui.add(
        Rotulo::apoio(
            "Mudar de grupo leva junto, no DFC, o que já foi lançado. Desativar tira a categoria \
             das listas e mantém o histórico.",
        )
        .quebravel(),
    );
}

pub(super) fn criar_categoria(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    grupo: &str,
) {
    let r: Result<CategoriaNoPlanoCriada, _> = motor.executar(
        sessao,
        "financeiro.criar_categoria_no_plano.v1",
        &CriarCategoriaNoPlano {
            grupo: grupo.to_owned(),
            nome: estado.plano.nome_novo.clone(),
            especie: if estado.plano.entrada_nova {
                EspecieTitulo::Receber
            } else {
                EspecieTitulo::Pagar
            },
        },
    );
    match r {
        Ok(c) => {
            let nome = estado.plano.nome_novo.trim().to_owned();
            estado.plano.nome_novo.clear();
            estado.plano.recolhidos.remove(&id_do_grupo(grupo));
            estado.carregar_categorias(motor, sessao);
            estado.plano.carregar(motor, sessao);
            estado.plano.selecionada = Some(c.categoria);
            estado.plano.nome_edicao.clear();
            notificar(
                ctx,
                Notificacao::sucesso(format!("Categoria {} {nome} criada", c.codigo)),
            );
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

fn mover_categoria(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    categoria: Id,
    grupo: &str,
) {
    let r: Result<CategoriaNoPlanoCriada, _> = motor.executar(
        sessao,
        "financeiro.mover_categoria_no_plano.v1",
        &MoverCategoriaNoPlano {
            categoria,
            grupo: grupo.to_owned(),
        },
    );
    match r {
        Ok(c) => {
            estado.plano.grupo_destino = None;
            estado.plano.recolhidos.remove(&id_do_grupo(grupo));
            estado.carregar_categorias(motor, sessao);
            estado.plano.carregar(motor, sessao);
            notificar(
                ctx,
                Notificacao::sucesso(format!("Categoria movida para {}", c.codigo)),
            );
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

fn renomear_categoria(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    categoria: Id,
) {
    let r: Result<(), _> = motor.executar(
        sessao,
        "financeiro.renomear_categoria.v1",
        &mod_financeiro::RenomearCategoria {
            categoria,
            nome: estado.plano.nome_edicao.clone(),
        },
    );
    match r {
        Ok(()) => {
            estado.carregar_categorias(motor, sessao);
            estado.plano.carregar(motor, sessao);
            estado.plano.nome_edicao.clear();
            notificar(ctx, Notificacao::sucesso("Nome atualizado"));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

fn confirmar_desativacao(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    if !estado.plano.confirmar_desativar {
        return;
    }
    let Some(cat) = selecionado(&estado.plano).and_then(|i| i.categoria) else {
        estado.plano.confirmar_desativar = false;
        return;
    };
    let resposta = cardeal_ui::organisms::dialogo_confirmacao(
        ctx,
        "Desativar categoria",
        &format!(
            "\"{}\" sai das listas de lançamento. O que já foi lançado nela continua nos \
             relatórios.",
            estado.nome_categoria(Some(cat))
        ),
        "Desativar",
    );
    if resposta.confirmado {
        let r: Result<(), _> = motor.executar(
            sessao,
            "financeiro.desativar_categoria.v1",
            &mod_financeiro::DesativarCategoria { categoria: cat },
        );
        match r {
            Ok(()) => {
                estado.carregar_categorias(motor, sessao);
                estado.plano.carregar(motor, sessao);
                estado.plano.selecionada = None;
                notificar(ctx, Notificacao::sucesso("Categoria desativada"));
            }
            Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
        }
    }
    if resposta.fechar || resposta.confirmado {
        estado.plano.confirmar_desativar = false;
    }
}
