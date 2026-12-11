//! O **Consultor**: lê o mês do negócio (DRE, saúde financeira, categorias do plano de contas,
//! classes da estrutura mercadológica, vencimentos e reposição) e devolve, em linguagem simples,
//! um resumo e até quatro ações. A conta é do sistema; a IA só narra e prioriza. Roda em thread
//! de fundo (a tela nunca trava) e só com a chave da máquina — sem ela, o diálogo pede a chave.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cardeal_cliente::{Motor, Sessao};
use cardeal_ia::{Config, Leitura};
use cardeal_kernel::{Data, Fuso};
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo, Spinner, Tom};
use cardeal_ui::molecules::Campo;
use cardeal_ui::organisms::Dialogo;
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_financeiro::{DreComparativa, SaudeFinanceira};

type Retorno = Arc<Mutex<Option<Result<Leitura, String>>>>;

/// O estado do diálogo.
pub struct Consultor {
    pasta: PathBuf,
    config: Option<Config>,
    chave_nova: String,
    pergunta: String,
    leitura: Option<Leitura>,
    erro: Option<String>,
    retorno: Retorno,
    pensando: bool,
}

impl Consultor {
    /// Abre; já dispara a leitura do mês se houver chave.
    pub fn abrir(ctx: &egui::Context, motor: &Motor, sessao: &Sessao, pasta: PathBuf) -> Self {
        let config = cardeal_ia::carregar(&pasta);
        let mut c = Self {
            pasta,
            config,
            chave_nova: String::new(),
            pergunta: String::new(),
            leitura: None,
            erro: None,
            retorno: Arc::default(),
            pensando: false,
        };
        c.perguntar(ctx, motor, sessao, None);
        c
    }

    /// A leitura dentro de um cartão (sem diálogo): spinner enquanto pensa, o erro, ou o resumo
    /// com os pontos. `true` se há chave (senão não há o que mostrar aqui).
    pub fn mostrar_leitura(&mut self, ui: &mut egui::Ui) -> bool {
        if let Some(r) = self.retorno.lock().ok().and_then(|mut g| g.take()) {
            self.pensando = false;
            match r {
                Ok(l) => self.leitura = Some(l),
                Err(e) => self.erro = Some(e),
            }
        }
        if self.config.is_none() {
            return false;
        }
        if self.pensando {
            ui.ctx().request_repaint();
            ui.horizontal(|ui| {
                ui.add(Spinner::novo());
                ui.add(Rotulo::apoio("Lendo o mês e pensando…"));
            });
        }
        if let Some(m) = &self.erro {
            ui.add(Etiqueta::nova("Não foi possível", Tom::Negativo));
            ui.add(Rotulo::campo(m.clone()).quebravel());
        }
        if let Some(l) = &self.leitura {
            ui.add(Rotulo::campo(l.resumo.clone()).quebravel());
            ui.add_space(Espaco::E8);
            for p in &l.pontos {
                ui.add(Rotulo::sobrelinha(p.titulo.clone()));
                ui.add(Rotulo::campo(p.acao.clone()).quebravel());
                ui.add_space(Espaco::E4);
            }
        }
        true
    }

    fn perguntar(
        &mut self,
        ctx: &egui::Context,
        motor: &Motor,
        sessao: &Sessao,
        pergunta: Option<String>,
    ) {
        let Some(cfg) = self.config.clone() else {
            return;
        };
        if self.pensando {
            return;
        }
        // Os números saem do sistema, aqui, na thread da tela (rápido); só a rede vai ao fundo.
        let resumo = resumo_do_negocio(motor, sessao);
        let usuario = match pergunta {
            Some(p) => format!("{resumo}\n\nPergunta do dono: {p}"),
            None => format!("{resumo}\n\nFaça a leitura geral do mês."),
        };
        self.pensando = true;
        self.erro = None;
        let retorno = Arc::clone(&self.retorno);
        let ctx = ctx.clone();
        let _ = std::thread::Builder::new()
            .name("consultor-ia".into())
            .spawn(move || {
                let r = cardeal_ia::perguntar(&cfg, cardeal_ia::PAPEL, &usuario)
                    .map(|t| cardeal_ia::ler(&t));
                if let Ok(mut g) = retorno.lock() {
                    *g = Some(r);
                }
                ctx.request_repaint();
            });
    }

    /// Desenha. Devolve `true` para fechar.
    pub fn mostrar(&mut self, ctx: &egui::Context, motor: &Motor, sessao: &Sessao) -> bool {
        if let Some(r) = self.retorno.lock().ok().and_then(|mut g| g.take()) {
            self.pensando = false;
            match r {
                Ok(l) => self.leitura = Some(l),
                Err(e) => self.erro = Some(e),
            }
        }
        if self.pensando {
            ctx.request_repaint();
        }
        let mut fechar = false;
        let mut refazer: Option<Option<String>> = None;
        let mut gravar = false;
        let mut esquecer = false;
        let sem_chave = self.config.is_none();
        let fechou = Dialogo::nova("Consultor do Lunno")
            .largura(680.0)
            .descricao("Uma leitura do seu mês, em português simples. Os números são do sistema; a IA só explica e sugere.")
            .mostrar(
                ctx,
                self,
                |ui, e| {
                    if sem_chave {
                        ui.add(Rotulo::campo(
                            "Para ligar o Consultor, cole a chave da OpenAI desta máquina. Ela fica só neste computador.",
                        ).quebravel());
                        ui.add_space(Espaco::E8);
                        ui.add(Campo::novo("Chave da OpenAI", &mut e.chave_nova).marcador("sk-…"));
                        return;
                    }
                    if e.pensando {
                        ui.horizontal(|ui| {
                            ui.add(Spinner::novo());
                            ui.add(Rotulo::apoio("Lendo o mês e pensando…"));
                        });
                    }
                    if let Some(m) = &e.erro {
                        ui.add(Etiqueta::nova("Não foi possível", Tom::Negativo));
                        ui.add(Rotulo::campo(m.clone()).quebravel());
                    }
                    if let Some(l) = &e.leitura {
                        ui.add(Rotulo::campo(l.resumo.clone()).quebravel());
                        ui.add_space(Espaco::E12);
                        for p in &l.pontos {
                            ui.add(Rotulo::sobrelinha(p.titulo.clone()));
                            ui.add(Rotulo::campo(p.acao.clone()).quebravel());
                            ui.add_space(Espaco::E8);
                        }
                    }
                    ui.add_space(Espaco::E8);
                    ui.add(Campo::novo("Pergunte ao Lunno", &mut e.pergunta)
                        .marcador("Ex.: onde estou perdendo margem?"));
                    ui.add(Rotulo::apoio(
                        "Para responder, o Lunno envia à OpenAI um resumo do mês (totais por categoria e classe, sem nomes de clientes).",
                    ).quebravel());
                },
                |ui, e| {
                    if sem_chave {
                        if ui
                            .add(Botao::primario("Ligar").habilitado(!e.chave_nova.trim().is_empty()))
                            .clicked()
                        {
                            gravar = true;
                        }
                    } else {
                        let livre = !e.pensando;
                        let tem = !e.pergunta.trim().is_empty();
                        if ui.add(Botao::primario("Perguntar").habilitado(livre && tem)).clicked() {
                            refazer = Some(Some(e.pergunta.trim().to_owned()));
                        }
                        if ui.add(Botao::secundario("Reler o mês").habilitado(livre)).clicked() {
                            refazer = Some(None);
                        }
                        if ui.add(Botao::fantasma("Esquecer a chave").pequeno()).clicked() {
                            esquecer = true;
                        }
                    }
                    if ui.add(Botao::secundario("Fechar")).clicked() {
                        fechar = true;
                    }
                },
            );
        if gravar {
            match cardeal_ia::salvar(&self.pasta, &self.chave_nova) {
                Ok(()) => {
                    self.chave_nova.clear();
                    self.config = cardeal_ia::carregar(&self.pasta);
                    self.perguntar(ctx, motor, sessao, None);
                }
                Err(m) => self.erro = Some(m),
            }
        }
        if esquecer {
            cardeal_ia::remover(&self.pasta);
            self.config = None;
            self.leitura = None;
        }
        if let Some(p) = refazer {
            self.perguntar(ctx, motor, sessao, p);
        }
        fechar || fechou
    }
}

/// O resumo do negócio para o consultor: DRE do mês contra o anterior, saúde financeira e os
/// relatórios por categoria do plano de contas e por classe mercadológica.
fn resumo_do_negocio(motor: &Motor, sessao: &Sessao) -> String {
    let mes = Data::hoje(Fuso::BRASILIA).competencia();
    let mut t = format!("Resumo do negócio — competência {}\n", mes.formatar());
    if let Ok(c) = motor.consultar(
        sessao,
        "financeiro.dre_comparativa.v1",
        &DreComparativa { mes },
    ) {
        let (a, p) = (&c.atual, &c.mes_anterior);
        t.push_str("\n## DRE (mês atual | mês anterior)\n");
        for (nome, x, y) in [
            ("Receita bruta", a.receita_bruta, p.receita_bruta),
            ("Receita líquida", a.receita_liquida, p.receita_liquida),
            ("Lucro bruto", a.lucro_bruto, p.lucro_bruto),
            ("Resultado operacional", a.ebitda, p.ebitda),
            ("Lucro líquido", a.lucro_liquido, p.lucro_liquido),
        ] {
            t.push_str(&format!(
                "{nome}: {} | {}\n",
                x.formatar_com_simbolo(),
                y.formatar_com_simbolo()
            ));
        }
    }
    if let Ok(s) = motor.consultar(
        sessao,
        "financeiro.saude.v1",
        &SaudeFinanceira { giro_mensal: None },
    ) {
        t.push_str(&format!("\n## Saúde financeira: {} de 100\n", s.score));
        for x in &s.sinais {
            t.push_str(&format!("{}: {} — {}\n", x.nome, x.medida, x.dica));
        }
    }
    t.push_str(&crate::central_relatorios::resumo_para_a_ia(motor, sessao));
    t
}
