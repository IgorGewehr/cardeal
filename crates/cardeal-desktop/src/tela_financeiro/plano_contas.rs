//! A aba "Plano de contas", em dois modos:
//!
//! - **Categorias** (o padrão, para quem não é contador): só as entradas e saídas, pelos nomes
//!   do dia a dia ("Aluguel" dentro de "Despesas administrativas de estrutura"). Criar, renomear e
//!   desativar uma categoria mexe junto na conta do plano onde ela lança — o usuário nunca vê
//!   código, "agrupadora" nem "conta analítica".
//! - **Plano completo (contador)**: a árvore inteira (até 5 níveis), contas novas, os modelos por
//!   segmento e o vínculo de cada categoria à conta — o que faz a DRE separar aluguel de energia.

use std::collections::HashSet;

use super::*;
use cardeal_ledger::ModeloDePlano;
use cardeal_ui::organisms::{ArvoreHierarquia, NoArvore};
use mod_financeiro::{
    AplicarModeloDePlano, CategoriasPorConta, CriarContaDoPlano, ModeloAplicado, NoPlano,
    PlanoDeContas, VincularCategoriaAConta, NIVEL_MAXIMO_DO_PLANO,
};

/// O estado da aba.
#[derive(Default)]
pub(super) struct EstadoPlano {
    pub(super) nos: Vec<NoPlano>,
    recolhidos: HashSet<Id>,
    pub(super) selecionada: Option<Id>,
    /// Pares (conta, categoria).
    pub(super) vinculos: Vec<(Id, Id)>,
    pub(super) nome_novo: String,
    agrupadora: bool,
    categoria_a_vincular: Option<Id>,
    modelo: Option<ModeloDePlano>,
    /// `true` = o plano completo, do contador; `false` (padrão) = as categorias.
    completo: bool,
    /// O nome da categoria selecionada, como está sendo editado.
    nome_edicao: String,
    /// `true` = a confirmação de desativar a categoria está aberta.
    confirmar_desativar: bool,
    /// `true` depois de recolher os grupos na primeira vista do modo Categorias.
    grupos_recolhidos: bool,
}

fn natureza_rotulo(n: &str) -> &'static str {
    match n {
        "Ativo" => "Ativo",
        "Passivo" => "Passivo",
        "PatrimonioLiquido" => "Patrimônio líquido",
        "Receita" => "Receita",
        _ => "Despesa",
    }
}

impl EstadoPlano {
    pub(super) fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        if let Ok(n) = motor.consultar(sessao, "financeiro.plano_de_contas.v1", &PlanoDeContas) {
            self.nos = n;
        }
        if let Ok(v) = motor.consultar(
            sessao,
            "financeiro.categorias_por_conta.v1",
            &CategoriasPorConta,
        ) {
            self.vinculos = v;
        }
        if self
            .selecionada
            .is_some_and(|s| !self.nos.iter().any(|n| n.id == s))
        {
            self.selecionada = None;
        }
    }

    fn selecionado(&self) -> Option<&NoPlano> {
        self.selecionada
            .and_then(|s| self.nos.iter().find(|n| n.id == s))
    }

    fn recebe_categoria(n: &NoPlano) -> bool {
        !n.sintetica && matches!(n.natureza.as_str(), "Receita" | "Despesa")
    }
}

pub(super) fn painel_plano(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    if let Some(completo) =
        Abas::nova(&[(false, "Categorias"), (true, "Plano completo (contador)")])
            .selecionada(estado.plano.completo)
            .id_salt("plano-modo")
            .mostrar(ui)
    {
        estado.plano.completo = completo;
        estado.plano.selecionada = None;
    }
    ui.add_space(Espaco::E8);
    if !estado.plano.completo {
        ui.add(Rotulo::apoio(
            "As categorias em que você lança o que entra e o que sai. A DRE, os custos por \
             categoria e os relatórios se organizam por elas. Clique num grupo para criar uma \
             categoria dentro dele, ou numa categoria para mudar o nome.",
        ));
        ui.add_space(Espaco::E12);
        ui.columns(2, |c| {
            arvore_categorias(&mut c[0], estado);
            detalhe_categoria(&mut c[1], motor, sessao, estado);
        });
        confirmar_desativacao(ui.ctx(), motor, sessao, estado);
        return;
    }
    modelos(ui, motor, sessao, estado);
    ui.add_space(Espaco::E16);
    ui.columns(2, |c| {
        arvore(&mut c[0], estado);
        detalhe(&mut c[1], motor, sessao, estado);
    });
}

/// As contas de receita/despesa que aparecem no modo Categorias: as que têm categoria ativa e
/// os grupos acima delas (mais as raízes de entradas e saídas). Na ordem do plano.
pub(super) fn nos_de_categorias(estado: &EstadoTelaFinanceiro) -> Vec<(NoPlano, Option<Id>)> {
    let p = &estado.plano;
    let ativa = |cat: &Id| estado.categorias.iter().any(|c| c.id == *cat);
    let categoria_da = |conta: Id| {
        p.vinculos
            .iter()
            .find(|(c, cat)| *c == conta && ativa(cat))
            .map(|(_, cat)| *cat)
    };
    let de_resultado =
        |n: &NoPlano| n.ativa && matches!(n.natureza.as_str(), "Receita" | "Despesa");
    let folhas: Vec<&NoPlano> = p
        .nos
        .iter()
        .filter(|n| de_resultado(n) && !n.sintetica && categoria_da(n.id).is_some())
        .collect();
    // Um grupo fica se é raiz ou se alguma folha mantida está debaixo dele.
    let debaixo = |grupo: Id, folha: &NoPlano| {
        let mut pai = folha.pai;
        while let Some(id) = pai {
            if id == grupo {
                return true;
            }
            pai = p.nos.iter().find(|n| n.id == id).and_then(|n| n.pai);
        }
        false
    };
    p.nos
        .iter()
        .filter(|n| de_resultado(n))
        .filter_map(|n| {
            if n.sintetica {
                (n.pai.is_none() || folhas.iter().any(|f| debaixo(n.id, f)))
                    .then(|| (n.clone(), None))
            } else {
                categoria_da(n.id).map(|cat| (n.clone(), Some(cat)))
            }
        })
        .collect()
}

fn rotulo_do_grupo(n: &NoPlano) -> String {
    match (n.pai.is_none(), n.natureza.as_str()) {
        (true, "Receita") => "Entradas (receitas)".to_owned(),
        (true, _) => "Saídas (custos e despesas)".to_owned(),
        _ => n.nome.clone(),
    }
}

fn arvore_categorias(ui: &mut egui::Ui, estado: &mut EstadoTelaFinanceiro) {
    let nos = nos_de_categorias(estado);
    // Na primeira vista, os grupos abaixo das raízes começam recolhidos: cabe na tela e o
    // usuário vê a forma do plano antes dos detalhes.
    if !estado.plano.grupos_recolhidos && !nos.is_empty() {
        estado.plano.grupos_recolhidos = true;
        for (n, cat) in &nos {
            if cat.is_none() && n.pai.is_some() {
                estado.plano.recolhidos.insert(n.id);
            }
        }
    }
    let itens: Vec<NoArvore> = nos
        .iter()
        .map(|(n, cat)| {
            let filhas = nos.iter().filter(|(f, _)| f.pai == Some(n.id)).count();
            NoArvore {
                id: n.id,
                nivel: n.nivel,
                rotulo: match cat {
                    Some(c) => estado.nome_categoria(Some(*c)),
                    None if n.pai.is_some() => format!("{} ({filhas})", rotulo_do_grupo(n)),
                    None => rotulo_do_grupo(n),
                },
                apoio: None,
                tem_filhos: filhas > 0,
            }
        })
        .collect();
    if itens.is_empty() {
        EstadoVazio::novo(Icone::Dinheiro, "Nenhuma categoria ainda.").mostrar(ui);
        return;
    }
    let p = &mut estado.plano;
    let resposta = ArvoreHierarquia::nova(&itens, &mut p.recolhidos)
        .selecionado(p.selecionada)
        .mostrar(ui, |_, _| {});
    if let Some(id) = resposta.clicado {
        p.selecionada = Some(id);
        p.nome_novo.clear();
        p.nome_edicao.clear();
        p.confirmar_desativar = false;
    }
}

fn detalhe_categoria(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let nos = nos_de_categorias(estado);
    let Some((no, categoria)) = estado
        .plano
        .selecionada
        .and_then(|s| nos.iter().find(|(n, _)| n.id == s))
        .cloned()
    else {
        Painel::novo().plano().mostrar(ui, |ui| {
            ui.add(Rotulo::apoio(
                "Escolha um grupo para criar uma categoria dentro dele, ou uma categoria para \
                 mudar o nome ou desativar.",
            ));
        });
        return;
    };
    let pode = sessao.concede("financeiro.plano.editar");
    let entrada = no.natureza == "Receita";
    Painel::novo().plano().mostrar(ui, |ui| match categoria {
        None => {
            let filhas = nos.iter().filter(|(f, _)| f.pai == Some(no.id)).count();
            ui.add(Rotulo::sobrelinha(if entrada {
                "Grupo de entradas"
            } else {
                "Grupo de saídas"
            }));
            ui.add(Rotulo::titulo_secao(rotulo_do_grupo(&no)));
            ui.add(Rotulo::apoio(format!("{filhas} item(ns) dentro dele")));
            if !pode {
                return;
            }
            ui.add_space(Espaco::E16);
            ui.add(
                Campo::novo("Nova categoria neste grupo", &mut estado.plano.nome_novo).marcador(
                    if entrada {
                        "ex.: Venda de acessórios"
                    } else {
                        "ex.: Limpeza e conservação"
                    },
                ),
            );
            ui.add_space(Espaco::E8);
            let ok = !estado.plano.nome_novo.trim().is_empty();
            if ui
                .add(Botao::primario("Criar categoria").habilitado(ok))
                .clicked()
            {
                criar_categoria(ui.ctx(), motor, sessao, estado, no.id);
            }
        }
        Some(cat) => {
            let nome = estado.nome_categoria(Some(cat));
            let grupo = no
                .pai
                .and_then(|p| nos.iter().find(|(n, _)| n.id == p))
                .map(|(n, _)| rotulo_do_grupo(n))
                .unwrap_or_default();
            ui.add(Rotulo::sobrelinha(if entrada {
                "Categoria de entrada"
            } else {
                "Categoria de saída"
            }));
            ui.add(Rotulo::titulo_secao(nome.clone()));
            ui.add(Rotulo::apoio(format!("Em {grupo}")));
            if !pode {
                return;
            }
            if estado.plano.nome_edicao.is_empty() {
                estado.plano.nome_edicao = nome;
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
            ui.add_space(Espaco::E8);
            ui.add(
                Rotulo::apoio(
                    "Desativar tira a categoria das listas. O que já foi lançado nela continua \
                     nos relatórios.",
                )
                .quebravel(),
            );
        }
    });
}

pub(super) fn criar_categoria(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    grupo: Id,
) {
    let r: Result<mod_financeiro::CategoriaNoGrupoCriada, _> = motor.executar(
        sessao,
        "financeiro.criar_categoria_no_grupo.v1",
        &mod_financeiro::CriarCategoriaNoGrupo {
            grupo,
            nome: estado.plano.nome_novo.clone(),
        },
    );
    match r {
        Ok(c) => {
            let nome = estado.plano.nome_novo.trim().to_owned();
            estado.plano.nome_novo.clear();
            estado.plano.recolhidos.remove(&grupo);
            estado.carregar_categorias(motor, sessao);
            estado.plano.carregar(motor, sessao);
            estado.plano.selecionada = Some(c.conta);
            estado.plano.nome_edicao.clear();
            notificar(
                ctx,
                Notificacao::sucesso(format!("Categoria \"{nome}\" criada")),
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
    let nos = nos_de_categorias(estado);
    let Some(cat) = estado
        .plano
        .selecionada
        .and_then(|s| nos.iter().find(|(n, _)| n.id == s))
        .and_then(|(_, c)| *c)
    else {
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

fn modelos(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaFinanceiro) {
    SecaoExpansivel::nova("Modelos de plano por segmento").mostrar(ui, |ui| {
        ui.add(Rotulo::apoio(
            "O plano padrão já vem pronto. Um modelo acrescenta as contas do seu tipo de negócio \
             (aluguel, energia, pró-labore, serviços de bancada…) sem mexer no que existe, e liga \
             às contas as categorias de mesmo nome. Pode aplicar mais de um.",
        ));
        ui.add_space(Espaco::E8);
        if ui
            .add(Botao::primario("Completar com o plano padrão"))
            .on_hover_text(
                "Acrescenta o que falta do plano padrão, liga suas categorias à conta certa e \
                 classifica as contas a receber de OS e vendas sem categoria. Não tira nada.",
            )
            .clicked()
        {
            match motor.executar::<mod_financeiro::GarantirPlanoPadrao>(
                sessao,
                "financeiro.garantir_plano_padrao.v1",
                &mod_financeiro::GarantirPlanoPadrao,
            ) {
                Ok(r) => {
                    estado.plano.carregar(motor, sessao);
                    estado.carregar_categorias(motor, sessao);
                    let texto = if r.nada() {
                        "O plano já está completo: nada a acrescentar".to_owned()
                    } else {
                        super::carga::texto_do_padrao(&r)
                    };
                    notificar(ui.ctx(), Notificacao::sucesso(texto));
                }
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
        ui.add_space(Espaco::E8);
        let itens: Vec<(ModeloDePlano, &str)> = ModeloDePlano::TODOS
            .iter()
            .map(|m| (*m, m.nome()))
            .collect();
        if let Some(m) = Abas::nova(&itens)
            .selecionada(
                estado
                    .plano
                    .modelo
                    .unwrap_or(ModeloDePlano::GestaoFinanceira),
            )
            .id_salt("plano-modelo")
            .mostrar(ui)
        {
            estado.plano.modelo = Some(m);
        }
        let modelo = estado
            .plano
            .modelo
            .unwrap_or(ModeloDePlano::GestaoFinanceira);
        ui.add_space(Espaco::E4);
        ui.add(Rotulo::apoio(modelo.descricao()));
        ui.add_space(Espaco::E8);
        if ui
            .add(Botao::secundario(format!(
                "Aplicar modelo: {}",
                modelo.nome()
            )))
            .clicked()
        {
            match motor.executar(
                sessao,
                "financeiro.aplicar_modelo_de_plano.v1",
                &AplicarModeloDePlano { modelo },
            ) {
                Ok(r) => {
                    let r: ModeloAplicado = r;
                    estado.plano.carregar(motor, sessao);
                    estado.carregar_categorias(motor, sessao);
                    let texto = if r.criadas.is_empty() {
                        "Nada a acrescentar: o plano já tem todas as contas deste modelo".to_owned()
                    } else {
                        format!(
                            "{} conta(s) acrescentada(s); {} categoria(s) criada(s); {} \
                             categoria(s) ligada(s) a contas",
                            r.criadas.len(),
                            r.categorias_criadas,
                            r.categorias_vinculadas
                        )
                    };
                    notificar(ui.ctx(), Notificacao::sucesso(texto));
                }
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
    });
}

fn arvore(ui: &mut egui::Ui, estado: &mut EstadoTelaFinanceiro) {
    let p = &mut estado.plano;
    let nos: Vec<NoArvore> = p
        .nos
        .iter()
        .map(|n| NoArvore {
            id: n.id,
            nivel: n.nivel,
            rotulo: format!("{} · {}", n.codigo, n.nome),
            apoio: None,
            tem_filhos: p.nos.iter().any(|f| f.pai == Some(n.id)),
        })
        .collect();
    if nos.is_empty() {
        EstadoVazio::novo(Icone::Dinheiro, "Plano de contas não carregado.").mostrar(ui);
        return;
    }
    let copia = p.nos.clone();
    let resposta = ArvoreHierarquia::nova(&nos, &mut p.recolhidos)
        .selecionado(p.selecionada)
        .mostrar(ui, |ui, no| {
            let Some(n) = copia.iter().find(|n| n.id == no.id) else {
                return;
            };
            if !n.ativa {
                ui.add(Etiqueta::neutra("inativa"));
            }
            ui.add(if n.sintetica {
                Etiqueta::neutra("agrupadora")
            } else {
                Etiqueta::info("recebe lançamento")
            });
        });
    if let Some(id) = resposta.clicado {
        p.selecionada = Some(id);
        p.categoria_a_vincular = None;
        p.nome_novo.clear();
    }
}

fn detalhe(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaFinanceiro) {
    let Some(no) = estado.plano.selecionado().cloned() else {
        Painel::novo().plano().mostrar(ui, |ui| {
            ui.add(Rotulo::apoio(
                "Escolha uma conta na árvore para ver os detalhes, criar contas dentro dela ou \
                 ligar categorias.",
            ));
        });
        return;
    };
    Painel::novo().plano().mostrar(ui, |ui| {
        ui.add(Rotulo::sobrelinha(natureza_rotulo(&no.natureza)));
        ui.add(Rotulo::titulo_secao(format!("{} · {}", no.codigo, no.nome)));
        ui.add(Rotulo::apoio(format!(
            "Nível {} · {}{}",
            no.nivel,
            if no.sintetica {
                "agrupadora (recebe contas filhas)"
            } else {
                "recebe lançamento"
            },
            no.papel
                .as_deref()
                .map_or_else(String::new, |p| format!(" · papel {p}"))
        )));
        ui.add_space(Espaco::E12);
        if no.sintetica && no.nivel < NIVEL_MAXIMO_DO_PLANO {
            nova_conta(ui, motor, sessao, estado, &no);
        } else if no.sintetica {
            ui.add(Rotulo::apoio(format!(
                "O plano tem no máximo {NIVEL_MAXIMO_DO_PLANO} níveis: não dá para criar abaixo desta conta."
            )));
        }
        if EstadoPlano::recebe_categoria(&no) {
            categorias_da_conta(ui, motor, sessao, estado, &no);
        }
    });
}

fn nova_conta(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    no: &NoPlano,
) {
    ui.add(Rotulo::titulo_secao(format!(
        "Nova conta dentro de {}",
        no.nome
    )));
    ui.add_space(Espaco::E8);
    ui.add(Campo::novo("Nome da conta", &mut estado.plano.nome_novo));
    ui.add_space(Espaco::E8);
    if let Some(a) = Abas::nova(&[(false, "Recebe lançamentos"), (true, "Agrupadora")])
        .selecionada(estado.plano.agrupadora)
        .id_salt("plano-tipo")
        .mostrar(ui)
    {
        estado.plano.agrupadora = a;
    }
    ui.add_space(Espaco::E8);
    if ui.add(Botao::primario("Criar conta")).clicked() {
        match motor.executar(
            sessao,
            "financeiro.criar_conta_do_plano.v1",
            &CriarContaDoPlano {
                pai: no.id,
                nome: estado.plano.nome_novo.clone(),
                agrupadora: estado.plano.agrupadora,
            },
        ) {
            Ok(c) => {
                let c: mod_financeiro::ContaDoPlanoCriada = c;
                estado.plano.nome_novo.clear();
                estado.plano.recolhidos.remove(&no.id);
                estado.plano.carregar(motor, sessao);
                estado.plano.selecionada = Some(c.conta);
                notificar(
                    ui.ctx(),
                    Notificacao::sucesso(format!("Conta {} criada", c.codigo)),
                );
            }
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
}

fn categorias_da_conta(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    no: &NoPlano,
) {
    ui.add_space(Espaco::E12);
    ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
        "Categorias que lançam nesta conta",
        "Um título lançado com a categoria vinculada vai para esta conta; sem vínculo, vai para a \
         conta genérica de despesas ou receitas.",
    ));
    ui.add_space(Espaco::E8);
    let aqui: Vec<Id> = estado
        .plano
        .vinculos
        .iter()
        .filter(|(c, _)| *c == no.id)
        .map(|(_, cat)| *cat)
        .collect();
    let mut desvincular: Option<Id> = None;
    for cat in &aqui {
        ui.horizontal(|ui| {
            ui.add(Rotulo::interface(estado.nome_categoria(Some(*cat))));
            if ui.add(Botao::fantasma("Desvincular").pequeno()).clicked() {
                desvincular = Some(*cat);
            }
        });
    }
    if aqui.is_empty() {
        ui.add(Rotulo::apoio("Nenhuma categoria vinculada."));
    }
    let especie_ok = |c: &CategoriaFinanceira| match c.especie {
        Some(EspecieTitulo::Pagar) => no.natureza == "Despesa",
        Some(EspecieTitulo::Receber) => no.natureza == "Receita",
        None => true,
    };
    let candidatas: Vec<(Id, String)> = estado
        .categorias
        .iter()
        .filter(|c| especie_ok(c) && !aqui.contains(&c.id))
        .map(|c| (c.id, c.nome.clone()))
        .collect();
    ui.add_space(Espaco::E8);
    if !candidatas.is_empty() {
        SeletorOpcao::novo("Vincular categoria", &mut estado.plano.categoria_a_vincular)
            .opcoes(candidatas)
            .placeholder("Escolha uma categoria")
            .mostrar(ui);
        ui.add_space(Espaco::E4);
        if ui
            .add_enabled(
                estado.plano.categoria_a_vincular.is_some(),
                Botao::secundario("Vincular"),
            )
            .clicked()
        {
            if let Some(cat) = estado.plano.categoria_a_vincular {
                vincular(ui.ctx(), motor, sessao, estado, cat, Some(no.id));
                estado.plano.categoria_a_vincular = None;
            }
        }
    }
    if let Some(cat) = desvincular {
        vincular(ui.ctx(), motor, sessao, estado, cat, None);
    }
}

fn vincular(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    categoria: Id,
    conta: Option<Id>,
) {
    match motor.executar(
        sessao,
        "financeiro.vincular_categoria_a_conta.v1",
        &VincularCategoriaAConta { categoria, conta },
    ) {
        Ok(()) => {
            estado.plano.carregar(motor, sessao);
            notificar(
                ctx,
                Notificacao::sucesso(if conta.is_some() {
                    "Categoria vinculada à conta"
                } else {
                    "Vínculo desfeito"
                }),
            );
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}
