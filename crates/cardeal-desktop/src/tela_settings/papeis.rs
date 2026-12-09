//! Configurações › Usuários e acesso › **Papéis**: os de fábrica (fixos) e os que a empresa cria
//! — "Novo papel" começa de um de fábrica (as permissões e o teto de desconto) e a pessoa marca
//! o que entra, módulo a módulo. Só aparecem as permissões que a própria sessão tem: ninguém dá
//! o que não tem (o motor confere de novo).

use std::collections::BTreeSet;

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::Id;
use cardeal_ui::atoms::{Botao, Caixa, Etiqueta, Rotulo};
use cardeal_ui::molecules::{AcaoRegistro, AcoesRegistro, Campo, SecaoExpansivel, SeletorOpcao};
use cardeal_ui::organisms::{
    dialogo_confirmacao, notificar, ColunaGrade, Dialogo, Grade, Notificacao,
};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_empresa::{
    CriarPapel, EditarPapel, ExcluirPapel, PapeisComPermissoes, PapelDaEmpresa, PapelDeFabrica,
};

use super::usuarios::PapelPersonalizado;

/// Uma permissão do catálogo: chave e o que ela deixa fazer.
#[derive(Debug, Clone)]
pub struct PermissaoDoCatalogo {
    pub chave: &'static str,
    pub descricao: &'static str,
}

/// As permissões dos módulos, por módulo (o nome do módulo e as dele), só as que a sessão tem.
pub fn catalogo(sessao: &Sessao) -> Vec<(&'static str, Vec<PermissaoDoCatalogo>)> {
    cardeal_distribuicao::modulos()
        .into_iter()
        .map(|m| {
            let manifesto = m.manifesto();
            let lista: Vec<PermissaoDoCatalogo> = manifesto
                .permissoes
                .iter()
                .filter(|p| sessao.concede(p.chave))
                .map(|p| PermissaoDoCatalogo {
                    chave: p.chave,
                    descricao: p.descricao,
                })
                .collect();
            (manifesto.nome, lista)
        })
        .filter(|(_, l)| !l.is_empty())
        .collect()
}

/// O formulário de um papel (novo ou editado).
pub struct FormPapel {
    /// `None` = novo.
    pub papel: Option<Id>,
    pub nome: String,
    pub descricao: String,
    /// De qual papel de fábrica começa (só no novo).
    pub base: Option<PapelDeFabrica>,
    base_aplicada: Option<PapelDeFabrica>,
    pub permissoes: BTreeSet<String>,
}

impl FormPapel {
    fn novo() -> Self {
        Self {
            papel: None,
            nome: String::new(),
            descricao: String::new(),
            base: Some(PapelDeFabrica::Vendedor),
            base_aplicada: None,
            permissoes: BTreeSet::new(),
        }
    }

    fn de(p: &PapelDaEmpresa) -> Self {
        Self {
            papel: Some(p.id),
            nome: p.nome.clone(),
            descricao: p.descricao.clone(),
            base: None,
            base_aplicada: None,
            permissoes: p.permissoes.iter().cloned().collect(),
        }
    }
}

/// O estado da seção.
#[derive(Default)]
pub struct EstadoPapeis {
    pub papeis: Vec<PapelDaEmpresa>,
    pub dialogo: Option<FormPapel>,
    excluir: Option<PapelDaEmpresa>,
}

impl EstadoPapeis {
    /// Lê os papéis.
    pub fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        self.papeis = motor
            .consultar(
                sessao,
                "empresa.papeis_com_permissoes.v1",
                &PapeisComPermissoes,
            )
            .unwrap_or_default();
    }

    /// Os criados pela empresa, para o seletor de papel dos usuários.
    pub fn personalizados(&self) -> Vec<PapelPersonalizado> {
        self.papeis
            .iter()
            .filter(|p| p.personalizado)
            .map(|p| (p.id, p.nome.clone(), p.descricao.clone()))
            .collect()
    }

    /// Abre o diálogo de papel novo (testes e demonstração).
    #[cfg_attr(not(any(test, feature = "demo")), allow(dead_code))]
    pub fn abrir_novo(&mut self) {
        self.dialogo = Some(FormPapel::novo());
    }
}

/// As permissões do papel de fábrica, como a empresa o tem (o da lista com o mesmo nome).
fn permissoes_de(papeis: &[PapelDaEmpresa], f: PapelDeFabrica) -> BTreeSet<String> {
    papeis
        .iter()
        .find(|p| !p.personalizado && p.nome == f.nome())
        .map(|p| p.permissoes.iter().cloned().collect())
        .unwrap_or_default()
}

/// Grava o diálogo.
///
/// # Errors
/// A recusa do motor (nome repetido, permissão que a sessão não tem…).
pub fn gravar(motor: &Motor, sessao: &Sessao, f: &FormPapel) -> Result<(), cardeal_kernel::Erro> {
    let permissoes: Vec<String> = f.permissoes.iter().cloned().collect();
    match f.papel {
        None => motor
            .executar(
                sessao,
                "empresa.criar_papel.v1",
                &CriarPapel {
                    nome: f.nome.clone(),
                    descricao: f.descricao.clone(),
                    base: f.base.unwrap_or(PapelDeFabrica::Vendedor),
                    permissoes,
                },
            )
            .map(|_| ()),
        Some(papel) => motor.executar(
            sessao,
            "empresa.editar_papel.v1",
            &EditarPapel {
                papel,
                nome: f.nome.clone(),
                descricao: f.descricao.clone(),
                permissoes,
            },
        ),
    }
}

/// O cartão dos papéis. Devolve `true` quando algo mudou (a lista dos usuários recarrega).
pub fn secao(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, e: &mut EstadoPapeis) -> bool {
    let gerencia = sessao.concede("empresa.usuarios.gerenciar");
    let mut mudou = false;
    ui.horizontal(|ui| {
        ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
            "Papéis",
            "Os papéis de fábrica não mudam. Para ajustar um (tirar o desconto do caixa, dar \
             compras ao vendedor…), crie um papel a partir dele e marque o que entra. A mudança \
             vale no próximo login de quem tem o papel.",
        ));
        if gerencia {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(Botao::secundario("+ Novo papel").pequeno())
                    .clicked()
                {
                    e.dialogo = Some(FormPapel::novo());
                }
            });
        }
    });
    ui.add_space(Espaco::E8);
    let mut colunas = vec![
        ColunaGrade::nova("Papel"),
        ColunaGrade::nova("Permissões").largura(96.0),
        ColunaGrade::nova("Usuários").largura(80.0),
    ];
    if gerencia {
        colunas.push(ColunaGrade::nova("").largura(AcoesRegistro::LARGURA_COLUNA));
    }
    let grade = if gerencia {
        Grade::nova(colunas).com_acoes()
    } else {
        Grade::nova(colunas)
    };
    let mut editar = None;
    let mut excluir = None;
    // A grade com a altura das linhas que tem (dentro da página que rola, ela não acha a
    // própria altura sozinha — o mesmo das regras fiscais).
    let altura = 52.0 + 62.0 * (e.papeis.len().clamp(1, 14) as f32);
    ui.allocate_ui(egui::vec2(ui.available_width(), altura), |ui| {
        grade
            .id_salt("papeis")
            .mostrar(ui, e.papeis.len(), |i, row| {
                let p = &e.papeis[i];
                row.col(|ui| {
                    ui.horizontal(|ui| {
                        ui.add(Rotulo::interface(p.nome.clone()))
                            .on_hover_text(p.descricao.clone());
                        if p.personalizado {
                            ui.add(Etiqueta::info("da empresa"));
                        }
                    });
                });
                row.col(|ui| {
                    ui.add(Rotulo::campo(p.permissoes.len().to_string()));
                });
                row.col(|ui| {
                    ui.add(Rotulo::campo(p.usuarios.to_string()));
                });
                if gerencia {
                    row.col(|ui| {
                        if p.personalizado {
                            match AcoesRegistro::novo().excluir(p.usuarios == 0).mostrar(ui) {
                                Some(AcaoRegistro::Editar) => editar = Some(i),
                                Some(AcaoRegistro::Excluir) => excluir = Some(i),
                                None => {}
                            }
                        }
                    });
                }
            });
    });
    if let Some(i) = editar {
        e.dialogo = Some(FormPapel::de(&e.papeis[i]));
    }
    if let Some(i) = excluir {
        e.excluir = Some(e.papeis[i].clone());
    }
    if dialogo(ui.ctx(), motor, sessao, e) {
        mudou = true;
    }
    if let Some(p) = e.excluir.clone() {
        let r = dialogo_confirmacao(
            ui.ctx(),
            "Excluir papel",
            &format!("Excluir o papel \"{}\"? Ninguém o usa.", p.nome),
            "Excluir",
        );
        if r.confirmado {
            match motor.executar(
                sessao,
                "empresa.excluir_papel.v1",
                &ExcluirPapel { papel: p.id },
            ) {
                Ok(()) => {
                    notificar(
                        ui.ctx(),
                        Notificacao::sucesso(format!("{} excluído", p.nome)),
                    );
                    mudou = true;
                }
                Err(erro) => notificar(ui.ctx(), Notificacao::erro(erro.mensagem)),
            }
        }
        if r.fechar {
            e.excluir = None;
        }
    }
    if mudou {
        e.carregar(motor, sessao);
    }
    mudou
}

fn dialogo(ctx: &egui::Context, motor: &Motor, sessao: &Sessao, e: &mut EstadoPapeis) -> bool {
    let Some(f) = e.dialogo.as_mut() else {
        return false;
    };
    // Trocou o "começar de": as permissões passam a ser as do papel de fábrica.
    if f.papel.is_none() && f.base != f.base_aplicada {
        if let Some(b) = f.base {
            let base = permissoes_de(&e.papeis, b);
            f.permissoes = base.into_iter().filter(|p| sessao.concede(p)).collect();
        }
        f.base_aplicada = f.base;
    }
    let titulo = if f.papel.is_some() {
        format!("Papel · {}", f.nome)
    } else {
        "Novo papel".to_owned()
    };
    let grupos = catalogo(sessao);
    let mut salvar = false;
    let mut cancelar = false;
    let fechar =
        Dialogo::nova(titulo).medio().mostrar(
            ctx,
            f,
            |ui, f| {
                ui.columns(2, |c| {
                    c[0].add(Campo::novo("Nome", &mut f.nome).marcador("Caixa da noite"));
                    c[1].add(Campo::novo("Para quem é", &mut f.descricao).marcador("opcional"));
                });
                if f.papel.is_none() {
                    ui.add_space(Espaco::E8);
                    SeletorOpcao::novo("Começar de", &mut f.base)
                        .opcoes(
                            PapelDeFabrica::TODOS
                                .into_iter()
                                .filter(|p| *p != PapelDeFabrica::Administrador)
                                .map(|p| (p, format!("{} — {}", p.nome(), p.descricao())))
                                .collect::<Vec<_>>(),
                        )
                        .mostrar(ui);
                }
                ui.add_space(Espaco::E12);
                ui.add(Rotulo::apoio(format!(
                    "{} permissões marcadas",
                    f.permissoes.len()
                )));
                ui.add_space(Espaco::E4);
                for (modulo, lista) in &grupos {
                    let marcadas = lista
                        .iter()
                        .filter(|p| f.permissoes.contains(p.chave))
                        .count();
                    SecaoExpansivel::nova(format!("{modulo} ({marcadas} de {})", lista.len()))
                        .mostrar(ui, |ui| {
                            for p in lista {
                                let mut marcada = f.permissoes.contains(p.chave);
                                if ui
                                    .add(Caixa::nova(&mut marcada, p.descricao))
                                    .on_hover_text(p.chave)
                                    .changed()
                                {
                                    if marcada {
                                        f.permissoes.insert(p.chave.to_owned());
                                    } else {
                                        f.permissoes.remove(p.chave);
                                    }
                                }
                            }
                        });
                }
            },
            |ui, _| {
                salvar = ui.add(Botao::primario("Gravar papel")).clicked();
                cancelar = ui.add(Botao::secundario("Cancelar")).clicked();
            },
        );
    if fechar || cancelar {
        e.dialogo = None;
        return false;
    }
    if !salvar {
        return false;
    }
    let Some(f) = e.dialogo.as_ref() else {
        return false;
    };
    match gravar(motor, sessao, f) {
        Ok(()) => {
            notificar(
                ctx,
                Notificacao::sucesso(format!("Papel {} gravado", f.nome.trim())),
            );
            e.dialogo = None;
            true
        }
        Err(erro) => {
            notificar(ctx, Notificacao::erro(erro.mensagem));
            false
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes_comum::motor_de_teste;
    use mod_empresa::AtribuirPapelPersonalizado;

    #[test]
    fn papel_da_empresa_criado_atribuido_editado_e_excluido() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let mut e = EstadoPapeis::default();
        e.carregar(m, s);
        assert!(e
            .papeis
            .iter()
            .any(|p| p.nome == "Vendedor" && !p.personalizado));
        assert!(e.personalizados().is_empty());

        // Começa do Vendedor e tira o desconto: as permissões vêm do de fábrica.
        e.abrir_novo();
        let vendedor = permissoes_de(&e.papeis, PapelDeFabrica::Vendedor);
        assert!(!vendedor.is_empty());
        let mut f = e.dialogo.take().unwrap();
        f.permissoes = vendedor.clone();
        f.base_aplicada = f.base;
        let tirar = vendedor.iter().next().unwrap().clone();
        f.permissoes.remove(&tirar);
        // Nome de fábrica é recusado.
        f.nome = "gerente".into();
        assert!(gravar(m, s, &f).unwrap_err().mensagem.contains("fábrica"));
        f.nome = "Balcão sem desconto".into();
        gravar(m, s, &f).unwrap();
        // Repetido também.
        assert!(gravar(m, s, &f).unwrap_err().mensagem.contains("já existe"));
        e.carregar(m, s);
        let p = e.papeis.iter().find(|p| p.personalizado).unwrap().clone();
        assert_eq!(p.permissoes.len(), vendedor.len() - 1);
        assert_eq!(e.personalizados().len(), 1);

        // Maria recebe o papel e entra só com o que ele dá.
        let maria = m
            .cadastrar_usuario(
                s,
                "maria",
                "Maria",
                PapelDeFabrica::Contador,
                "senha-maria-1",
            )
            .unwrap();
        m.executar(
            s,
            "empresa.atribuir_papel_personalizado.v1",
            &AtribuirPapelPersonalizado {
                usuario: maria,
                papel: p.id,
            },
        )
        .unwrap();
        let lista = m.usuarios().unwrap();
        let u = lista.iter().find(|u| u.id == maria).unwrap();
        assert_eq!(u.papel.as_deref(), Some("Balcão sem desconto"));
        let sm = m.entrar("maria", "senha-maria-1", None).unwrap();
        assert!(!sm.concede(&tirar));
        assert!(p.permissoes.iter().all(|k| sm.concede(k)));
        assert!(!sm.concede("empresa.usuarios.gerenciar"));

        // Em uso não se exclui.
        let excluir = |papel| m.executar(s, "empresa.excluir_papel.v1", &ExcluirPapel { papel });
        assert!(excluir(p.id).unwrap_err().mensagem.contains("usuários"));

        // Editar: devolve a permissão; o de fábrica não se edita.
        let mut f = FormPapel::de(&p);
        f.permissoes.insert(tirar.clone());
        gravar(m, s, &f).unwrap();
        // Maria nasceu Contador: o papel de fábrica existe na empresa e não se edita.
        e.carregar(m, s);
        let vend = e
            .papeis
            .iter()
            .find(|p| p.nome == "Contador")
            .unwrap()
            .clone();
        let mut fv = FormPapel::de(&vend);
        fv.nome = "Contador externo".into();
        assert!(gravar(m, s, &fv).unwrap_err().mensagem.contains("fábrica"));
        let sm = m.entrar("maria", "senha-maria-1", None).unwrap();
        assert!(sm.concede(&tirar), "vale no próximo login");

        // De volta a um de fábrica, o papel sai.
        m.definir_papel_de(s, maria, PapelDeFabrica::Vendedor)
            .unwrap();
        excluir(p.id).unwrap();
        e.carregar(m, s);
        assert!(e.personalizados().is_empty());

        // A tela desenha a lista e o diálogo.
        e.abrir_novo();
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| secao(ui, m, s, &mut e));
        });
        assert!(!e.dialogo.as_ref().unwrap().permissoes.is_empty());
    }

    #[test]
    fn quem_nao_tem_a_permissao_nao_a_poe_num_papel() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let gerente = m
            .cadastrar_usuario(s, "gerente", "Gê", PapelDeFabrica::Gerente, "senha-gere-1")
            .unwrap();
        let _ = gerente;
        let sg = m.entrar("gerente", "senha-gere-1", None).unwrap();
        // Uma permissão que o administrador tem e o gerente não.
        let falta = catalogo(s)
            .into_iter()
            .flat_map(|(_, l)| l)
            .find(|p| !sg.concede(p.chave))
            .expect("o gerente não tem tudo")
            .chave;
        let r = m.executar(
            &sg,
            "empresa.criar_papel.v1",
            &CriarPapel {
                nome: "Quase dono".into(),
                descricao: String::new(),
                base: PapelDeFabrica::Gerente,
                permissoes: vec![falta.to_owned()],
            },
        );
        assert_eq!(
            r.unwrap_err().codigo,
            cardeal_kernel::CodigoErro::SEM_PERMISSAO
        );
        // E o catálogo do gerente nem mostra a que ele não tem.
        assert!(catalogo(&sg)
            .iter()
            .all(|(_, l)| l.iter().all(|p| p.chave != falta)));
    }
}
