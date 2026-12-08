//! Ordens de serviço › **Rendimento**: quanto as OS faturadas no período deram — receita, custo
//! das peças (o de saída do estoque, que vem das notas de compra), custo da mão de obra,
//! encargos, lucro, margem e markup, com as somas prontas; a lista OS a OS e o resumo por peça
//! (com o custo da última nota, para ver se o preço acompanha o fornecedor) e por técnico (OS,
//! receita, lucro e o tempo médio da abertura ao faturamento). Exporta em PDF e Excel.

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Data, Dinheiro, Fuso, Id, Percentual, Periodo};
use cardeal_ui::atoms::{Etiqueta, Rotulo, Tom, ValorDinheiro};
use cardeal_ui::molecules::{Abas, CartaoKpi};
use cardeal_ui::organisms::{ColunaGrade, FaixaKpi, Grade, Painel};
use cardeal_ui::tokens::{Espaco, TemaUi};
use eframe::egui;
use mod_os::{RendimentoDasOrdens, RendimentoDoPeriodo};

use crate::tela_financeiro::exportar::{Coluna, Linha, Relatorio, Tabela, Valor};

/// A janela de tempo.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Janela {
    #[default]
    MesAtual,
    MesPassado,
    Ultimos90,
    Ano,
}

impl Janela {
    fn periodo(self, hoje: Data) -> Periodo {
        match self {
            Self::MesAtual => Periodo::novo(hoje.inicio_do_mes(), hoje),
            Self::MesPassado => {
                let fim = hoje.inicio_do_mes().mais_dias(-1);
                Periodo::novo(fim.inicio_do_mes(), fim)
            }
            Self::Ultimos90 => Periodo::ultimos_dias(hoje, 90),
            Self::Ano => Periodo::novo(
                Data::de_ymd(hoje.ano(), 1, 1).unwrap_or(hoje.inicio_do_mes()),
                hoje,
            ),
        }
    }

    const fn rotulo(self) -> &'static str {
        match self {
            Self::MesAtual => "Mês atual",
            Self::MesPassado => "Mês passado",
            Self::Ultimos90 => "Últimos 90 dias",
            Self::Ano => "Ano",
        }
    }
}

/// O estado da aba.
#[derive(Default)]
pub(super) struct EstadoRendimento {
    janela: Janela,
    carregado: bool,
    dados: RendimentoDoPeriodo,
    erro: Option<String>,
}

impl EstadoRendimento {
    #[cfg(test)]
    pub(super) fn erro(&self) -> Option<&String> {
        self.erro.as_ref()
    }

    #[cfg(test)]
    pub(super) fn totais(&self) -> &mod_os::TotaisDoRendimento {
        &self.dados.totais
    }

    pub(super) fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        let periodo = self.janela.periodo(Data::hoje(Fuso::BRASILIA));
        match motor.consultar(
            sessao,
            "os.rendimento_das_ordens.v1",
            &RendimentoDasOrdens { periodo },
        ) {
            Ok(d) => {
                self.dados = d;
                self.erro = None;
            }
            Err(e) => self.erro = Some(e.mensagem),
        }
        self.carregado = true;
    }
}

fn pct(p: Option<Percentual>) -> String {
    p.map_or_else(|| "—".to_owned(), |p| format!("{}%", p.formatar(1)))
}

/// O markup como multiplicador: 250% → "2,50×".
fn multiplicador(p: Option<Percentual>) -> String {
    p.map_or_else(
        || "—".to_owned(),
        |p| {
            // 1% = 1.000.000 internos; 250% = markup 2,50 (250 centésimos).
            let centesimos = p.unidades_internas() / 1_000_000;
            format!("{},{:02}×", centesimos / 100, (centesimos % 100).abs())
        },
    )
}

/// `parte` ÷ `todo`, como percentual.
fn fatia(parte: Dinheiro, todo: Dinheiro) -> Option<Percentual> {
    todo.e_positivo()
        .then(|| Percentual::da_razao(parte.em_centavos(), todo.em_centavos()))
}

/// Um técnico no período: as OS que faturou, a receita, o lucro e o tempo de atendimento.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DoTecnico {
    nome: String,
    ordens: u32,
    receita: Dinheiro,
    lucro: Dinheiro,
    dias: u32,
}

impl DoTecnico {
    fn margem(&self) -> Option<Percentual> {
        fatia(self.lucro, self.receita)
    }
}

/// "3,5 dias" — a média de `dias` em `ordens` (uma casa).
fn dias_em_media(dias: u32, ordens: u32) -> String {
    if ordens == 0 {
        return "—".to_owned();
    }
    let decimos = (u64::from(dias) * 10 + u64::from(ordens) / 2) / u64::from(ordens);
    let (inteiro, fracao) = (decimos / 10, decimos % 10);
    let n = if fracao == 0 {
        inteiro.to_string()
    } else {
        format!("{inteiro},{fracao}")
    };
    if decimos == 10 {
        "1 dia".to_owned()
    } else {
        format!("{n} dias")
    }
}

/// "em 3,5 dias" ou "no mesmo dia" — para o subtítulo do cartão.
fn atende_em(dias: u32, ordens: u32) -> String {
    if ordens > 0 && (u64::from(dias) * 10 + u64::from(ordens) / 2) / u64::from(ordens) == 0 {
        "no mesmo dia".to_owned()
    } else {
        format!("em {}", dias_em_media(dias, ordens))
    }
}

/// As OS do período agrupadas por técnico, do que mais faturou para o que menos.
fn por_tecnico(d: &RendimentoDoPeriodo, nomes: &dyn Fn(Id) -> String) -> Vec<DoTecnico> {
    let mut grupos: Vec<(Option<Id>, DoTecnico)> = Vec::new();
    for o in &d.ordens {
        let i = grupos
            .iter()
            .position(|(t, _)| *t == o.tecnico)
            .unwrap_or_else(|| {
                let nome = o
                    .tecnico
                    .map(nomes)
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "Sem técnico".to_owned());
                grupos.push((
                    o.tecnico,
                    DoTecnico {
                        nome,
                        ordens: 0,
                        receita: Dinheiro::ZERO,
                        lucro: Dinheiro::ZERO,
                        dias: 0,
                    },
                ));
                grupos.len() - 1
            });
        let g = &mut grupos[i].1;
        g.ordens += 1;
        g.receita += o.receita();
        g.lucro += o.lucro();
        g.dias += o.dias_de_atendimento;
    }
    let mut v: Vec<DoTecnico> = grupos.into_iter().map(|(_, g)| g).collect();
    v.sort_by(|a, b| b.receita.cmp(&a.receita).then_with(|| a.nome.cmp(&b.nome)));
    v
}

fn tom_da_margem(p: Option<Percentual>) -> Tom {
    match p {
        Some(p) if p < Percentual::ZERO => Tom::Negativo,
        Some(p) if p < Percentual::de_str("10").unwrap_or(Percentual::ZERO) => Tom::Atencao,
        Some(_) => Tom::Positivo,
        None => Tom::Neutro,
    }
}

/// A aba.
pub(super) fn aba(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    e: &mut EstadoRendimento,
    usuarios: &[cardeal_cliente::UsuarioResumo],
) {
    let nome = |id: Id| {
        usuarios
            .iter()
            .find(|u| u.id == id)
            .map(|u| u.nome.clone())
            .unwrap_or_default()
    };
    if !sessao.concede("os.margem.ver") {
        ui.add(Rotulo::campo(
            "Você não tem acesso ao rendimento das OS (permissão de ver a margem).",
        ));
        return;
    }
    if !e.carregado {
        e.carregar(motor, sessao);
    }
    ui.horizontal_wrapped(|ui| {
        ui.add(Rotulo::sobrelinha("Período"));
        ui.add_space(Espaco::E8);
        if let Some(j) = Abas::nova(&[
            (Janela::MesAtual, Janela::MesAtual.rotulo()),
            (Janela::MesPassado, Janela::MesPassado.rotulo()),
            (Janela::Ultimos90, Janela::Ultimos90.rotulo()),
            (Janela::Ano, Janela::Ano.rotulo()),
        ])
        .selecionada(e.janela)
        .id_salt("rendimento-os-janela")
        .mostrar(ui)
        {
            e.janela = j;
            e.carregar(motor, sessao);
        }
        ui.add_space(Espaco::E16);
        let dados = &e.dados;
        let janela = e.janela;
        crate::tela_financeiro::exportar::botoes(ui, motor, || relatorio(dados, janela, &nome));
    });
    ui.add_space(Espaco::E12);
    if let Some(erro) = &e.erro {
        ui.add(cardeal_ui::molecules::MensagemErro::nova(erro.clone()));
        return;
    }

    let t = &e.dados.totais;
    FaixaKpi::nova(vec![
        CartaoKpi::contagem("OS faturadas", t.ordens).variacao(format!(
            "ticket {} · atende {}",
            t.ticket_medio()
                .map_or_else(|| "—".to_owned(), Dinheiro::formatar_com_simbolo),
            atende_em(
                e.dados.ordens.iter().map(|o| o.dias_de_atendimento).sum(),
                u32::try_from(e.dados.ordens.len()).unwrap_or(u32::MAX)
            )
        )),
        CartaoKpi::novo("Receita", t.receita()).variacao(format!(
            "peças {} · mão de obra {}",
            t.receita_pecas.formatar_com_simbolo(),
            t.receita_mao_de_obra.formatar_com_simbolo()
        )),
        CartaoKpi::novo("Custo das peças", t.custo_pecas)
            .variacao(format!("markup {}", multiplicador(t.markup_pecas()))),
        CartaoKpi::novo("Custo da mão de obra", t.custo_mao_de_obra)
            .variacao("horas apontadas × custo-hora"),
        CartaoKpi::novo("Custos internos", t.custos_internos + t.custo_garantia).variacao(
            if t.custo_garantia.e_positivo() {
                format!(
                    "garantias {} (peças trocadas − recuperado)",
                    t.custo_garantia.formatar_com_simbolo()
                )
            } else {
                e.dados.custos_internos_por_categoria.first().map_or_else(
                    || "nenhum lançado nas OS".to_owned(),
                    |(c, v)| format!("maior: {} {}", c.rotulo(), v.formatar_com_simbolo()),
                )
            },
        ),
        CartaoKpi::novo("Encargos", t.encargos).variacao(format!(
            "{}% da receita (imposto, comissão, taxa, operação)",
            e.dados.encargos_pct.formatar(1)
        )),
        CartaoKpi::novo("Lucro líquido", t.lucro())
            .variacao(format!("margem {}", pct(t.margem())))
            .tom(tom_da_margem(t.margem())),
    ])
    .mostrar(ui);
    ui.add_space(Espaco::E8);
    let avisos: Vec<&str> = [
        e.dados
            .ordens
            .iter()
            .any(|o| o.mao_de_obra_sem_custo)
            .then_some("há tempo apontado de técnico sem custo-hora (fora do custo)"),
        e.dados
            .ordens
            .iter()
            .any(|o| o.peca_sem_custo)
            .then_some("há peça cobrada que saiu do estoque sem custo (entrada sem nota)"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !avisos.is_empty() {
        ui.add(Rotulo::apoio(format!("Atenção: {}.", avisos.join("; "))).quebravel());
        ui.add_space(Espaco::E12);
    }

    let ordens = &e.dados.ordens;
    Painel::novo().plano().mostrar(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(Rotulo::titulo_secao("OS a OS"));
            ui.add(cardeal_ui::atoms::Ajuda::nova(
                "O custo das peças é o de saída do estoque (custo médio das notas de compra, com \
                 ST, IPI, frete e desconto). Encargos são estimados sobre a receita com os \
                 percentuais do preço sugerido.",
            ));
        });
        ui.add_space(Espaco::E8);
        Grade::nova(vec![
            ColunaGrade::nova("OS").largura(60.0),
            ColunaGrade::nova("Faturada").largura(96.0),
            ColunaGrade::nova("Cliente / aparelho"),
            ColunaGrade::nova("Receita").largura(95.0).numero(),
            ColunaGrade::nova("Custo peças").largura(95.0).numero(),
            ColunaGrade::nova("Markup").largura(70.0).numero(),
            ColunaGrade::nova("Custo M.O.").largura(90.0).numero(),
            ColunaGrade::nova("Custos int.").largura(90.0).numero(),
            ColunaGrade::nova("Encargos").largura(90.0).numero(),
            ColunaGrade::nova("Lucro").largura(95.0).numero(),
            ColunaGrade::nova("Margem").largura(70.0).numero(),
        ])
        .id_salt("rendimento-os")
        .vazio("Nenhuma OS faturada neste período.")
        .mostrar(ui, ordens.len(), |i, row| {
            let o = &ordens[i];
            row.col(|ui| {
                ui.add(Rotulo::interface(format!("#{}", o.numero)));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(o.faturada_em.formatar()));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(format!(
                    "{} · {}",
                    o.cliente, o.equipamento
                )));
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(o.receita()).neutro());
            });
            row.col(|ui| {
                if o.peca_sem_custo {
                    ui.add(Etiqueta::atencao("sem custo"));
                } else {
                    ui.add(ValorDinheiro::novo(o.custo_pecas).neutro());
                }
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(multiplicador(o.markup_pecas())));
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(o.custo_mao_de_obra).neutro());
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(o.custos_internos + o.custo_garantia).neutro());
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(o.encargos).neutro());
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(o.lucro()).por_sinal());
            });
            row.col(|ui| {
                ui.add(Etiqueta::nova(pct(o.margem()), tom_da_margem(o.margem())));
            });
        });
    });
    ui.add_space(Espaco::E12);

    // Com mais de um técnico, quanto cada um fez e em quanto tempo.
    let tecnicos = por_tecnico(&e.dados, &nome);
    if tecnicos.len() > 1 {
        Painel::novo().plano().mostrar(ui, |ui| {
            ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
                "Por técnico",
                "As OS faturadas no período pelo técnico responsável. O tempo é da abertura ao \
                 faturamento, em dias corridos.",
            ));
            ui.add_space(Espaco::E8);
            Grade::nova(vec![
                ColunaGrade::nova("Técnico"),
                ColunaGrade::nova("OS").largura(60.0).numero(),
                ColunaGrade::nova("Receita").largura(110.0).numero(),
                ColunaGrade::nova("Lucro").largura(110.0).numero(),
                ColunaGrade::nova("Margem").largura(80.0).numero(),
                ColunaGrade::nova("Tempo médio").largura(110.0).numero(),
            ])
            .id_salt("rendimento-tecnicos")
            .mostrar(ui, tecnicos.len(), |i, row| {
                let t = &tecnicos[i];
                row.col(|ui| {
                    ui.add(Rotulo::interface(t.nome.clone()));
                });
                row.col(|ui| {
                    ui.add(Rotulo::interface(t.ordens.to_string()));
                });
                row.col(|ui| {
                    ui.add(ValorDinheiro::novo(t.receita).neutro());
                });
                row.col(|ui| {
                    ui.add(ValorDinheiro::novo(t.lucro).por_sinal());
                });
                row.col(|ui| {
                    ui.add(Etiqueta::nova(pct(t.margem()), tom_da_margem(t.margem())));
                });
                row.col(|ui| {
                    ui.add(Rotulo::interface(dias_em_media(t.dias, t.ordens)));
                });
            });
        });
        ui.add_space(Espaco::E12);
    }

    let categorias = &e.dados.custos_internos_por_categoria;
    if !categorias.is_empty() {
        Painel::novo().plano().mostrar(ui, |ui| {
            ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
                "Custos internos por tipo",
                "O que as OS do período custaram além das peças e da mão de obra (o cliente não vê).",
            ));
            ui.add_space(Espaco::E8);
            Grade::nova(vec![
                ColunaGrade::nova("Tipo").largura(220.0),
                ColunaGrade::nova("Total").largura(110.0).numero(),
                ColunaGrade::nova("% dos custos internos").largura(150.0).numero(),
            ])
            .id_salt("rendimento-custos-internos")
            .mostrar(ui, categorias.len(), |i, row| {
                let (c, v) = &categorias[i];
                row.col(|ui| {
                    ui.add(Rotulo::interface(c.rotulo()));
                });
                row.col(|ui| {
                    ui.add(ValorDinheiro::novo(*v).neutro());
                });
                row.col(|ui| {
                    ui.add(Rotulo::interface(pct(fatia(*v, t.custos_internos))));
                });
            });
        });
        ui.add_space(Espaco::E12);
    }

    let pecas = &e.dados.pecas;
    Painel::novo().plano().mostrar(ui, |ui| {
        ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
            "Peças",
            "Da que mais lucrou para a que menos. \"Última nota\" é o custo unitário da compra \
             mais recente — se subiu acima do custo médio, reveja o preço.",
        ));
        ui.add_space(Espaco::E8);
        Grade::nova(vec![
            ColunaGrade::nova("Peça"),
            ColunaGrade::nova("Qtd").largura(60.0).numero(),
            ColunaGrade::nova("Receita").largura(95.0).numero(),
            ColunaGrade::nova("Custo").largura(95.0).numero(),
            ColunaGrade::nova("Lucro").largura(95.0).numero(),
            ColunaGrade::nova("Markup").largura(70.0).numero(),
            ColunaGrade::nova("Última nota").largura(95.0).numero(),
        ])
        .id_salt("rendimento-pecas")
        .vazio("Nenhuma peça nas OS deste período.")
        .mostrar(ui, pecas.len(), |i, row| {
            let p = &pecas[i];
            row.col(|ui| {
                ui.add(Rotulo::interface(if p.nome.is_empty() {
                    "(produto fora do cadastro)".to_owned()
                } else {
                    p.nome.clone()
                }));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(p.quantidade.to_string()));
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(p.receita).neutro());
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(p.custo).neutro());
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(p.lucro()).por_sinal());
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(multiplicador(p.markup())));
            });
            row.col(|ui| match p.ultimo_custo_de_compra {
                Some(c) => {
                    ui.add(ValorDinheiro::novo(c).neutro());
                }
                None => {
                    ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
                }
            });
        });
    });
}

/// O relatório para exportar (as mesmas tabelas da tela, com a linha de totais).
fn relatorio(d: &RendimentoDoPeriodo, janela: Janela, nome: &dyn Fn(Id) -> String) -> Relatorio {
    let periodo = janela.periodo(Data::hoje(Fuso::BRASILIA));
    let t = &d.totais;
    let dinheiro = Valor::Dinheiro;
    let mut linhas: Vec<Linha> = d
        .ordens
        .iter()
        .map(|o| {
            Linha::nova(vec![
                Valor::texto(format!("#{}", o.numero)),
                Valor::Data(o.faturada_em),
                Valor::texto(format!("{} · {}", o.cliente, o.equipamento)),
                dinheiro(o.receita_pecas),
                dinheiro(o.custo_pecas),
                Valor::texto(multiplicador(o.markup_pecas())),
                dinheiro(o.receita_mao_de_obra),
                dinheiro(o.custo_mao_de_obra),
                dinheiro(o.custos_internos + o.custo_garantia),
                dinheiro(o.encargos),
                dinheiro(o.lucro()),
                Valor::texto(pct(o.margem())),
            ])
        })
        .collect();
    linhas.push(
        Linha::nova(vec![
            Valor::texto(format!("Total ({} OS)", t.ordens)),
            Valor::Vazio,
            Valor::texto(format!(
                "ticket médio {}",
                t.ticket_medio()
                    .map_or_else(|| "—".to_owned(), Dinheiro::formatar_com_simbolo)
            )),
            dinheiro(t.receita_pecas),
            dinheiro(t.custo_pecas),
            Valor::texto(multiplicador(t.markup_pecas())),
            dinheiro(t.receita_mao_de_obra),
            dinheiro(t.custo_mao_de_obra),
            dinheiro(t.custos_internos + t.custo_garantia),
            dinheiro(t.encargos),
            dinheiro(t.lucro()),
            Valor::texto(pct(t.margem())),
        ])
        .destaque(),
    );
    let pecas = d
        .pecas
        .iter()
        .map(|p| {
            Linha::nova(vec![
                Valor::texto(p.nome.clone()),
                Valor::texto(p.quantidade.to_string()),
                dinheiro(p.receita),
                dinheiro(p.custo),
                dinheiro(p.lucro()),
                Valor::texto(multiplicador(p.markup())),
                p.ultimo_custo_de_compra.map_or(Valor::Vazio, dinheiro),
            ])
        })
        .collect();
    let mut tabelas = vec![
        Tabela {
            titulo: "OS a OS".into(),
            nota: Some(format!(
                "Custo das peças: o de saída do estoque (custo médio das notas de compra). \
                     Encargos: {}% da receita.",
                d.encargos_pct.formatar(1)
            )),
            colunas: vec![
                Coluna::texto("OS", 6.0),
                Coluna::texto("Faturada", 9.0),
                Coluna::texto("Cliente / aparelho", 24.0),
                Coluna::numero("Receita peças", 11.0),
                Coluna::numero("Custo peças", 11.0),
                Coluna::numero("Markup", 7.0),
                Coluna::numero("Receita M.O.", 11.0),
                Coluna::numero("Custo M.O.", 10.0),
                Coluna::numero("Custos int.", 10.0),
                Coluna::numero("Encargos", 10.0),
                Coluna::numero("Lucro", 11.0),
                Coluna::numero("Margem", 8.0),
            ],
            linhas,
        },
        Tabela {
            titulo: "Peças".into(),
            nota: None,
            colunas: vec![
                Coluna::texto("Peça", 30.0),
                Coluna::numero("Qtd", 7.0),
                Coluna::numero("Receita", 11.0),
                Coluna::numero("Custo", 11.0),
                Coluna::numero("Lucro", 11.0),
                Coluna::numero("Markup", 8.0),
                Coluna::numero("Última nota", 11.0),
            ],
            linhas: pecas,
        },
    ];
    let tecnicos = por_tecnico(d, nome);
    if !tecnicos.is_empty() {
        tabelas.push(Tabela {
            titulo: "Por técnico".into(),
            nota: Some("Tempo médio: da abertura ao faturamento, em dias corridos.".into()),
            colunas: vec![
                Coluna::texto("Técnico", 30.0),
                Coluna::numero("OS", 6.0),
                Coluna::numero("Receita", 12.0),
                Coluna::numero("Lucro", 12.0),
                Coluna::numero("Margem", 8.0),
                Coluna::numero("Tempo médio", 10.0),
            ],
            linhas: tecnicos
                .iter()
                .map(|t| {
                    Linha::nova(vec![
                        Valor::texto(t.nome.clone()),
                        Valor::texto(t.ordens.to_string()),
                        dinheiro(t.receita),
                        dinheiro(t.lucro),
                        Valor::texto(pct(t.margem())),
                        Valor::texto(dias_em_media(t.dias, t.ordens)),
                    ])
                })
                .collect(),
        });
    }
    if !d.custos_internos_por_categoria.is_empty() {
        tabelas.push(Tabela {
            titulo: "Custos internos por tipo".into(),
            nota: Some("O que as OS custaram além das peças e da mão de obra.".into()),
            colunas: vec![
                Coluna::texto("Tipo", 30.0),
                Coluna::numero("Total", 12.0),
                Coluna::numero("%", 8.0),
            ],
            linhas: d
                .custos_internos_por_categoria
                .iter()
                .map(|(c, v)| {
                    Linha::nova(vec![
                        Valor::texto(c.rotulo()),
                        dinheiro(*v),
                        Valor::texto(pct(fatia(*v, t.custos_internos))),
                    ])
                })
                .collect(),
        });
    }
    Relatorio {
        titulo: "Rendimento das OS".into(),
        subtitulo: format!("{} a {}", periodo.de.formatar(), periodo.ate.formatar()),
        tabelas,
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn markup_vira_multiplicador_e_o_relatorio_tem_a_linha_de_total() {
        assert_eq!(multiplicador(Percentual::de_str("250").ok()), "2,50×");
        assert_eq!(multiplicador(None), "—");
        let r = relatorio(&RendimentoDoPeriodo::default(), Janela::MesAtual, &|_| {
            String::new()
        });
        assert_eq!(r.tabelas.len(), 2);
        assert!(r.tabelas[0].linhas[0].destaque, "a linha de total");
        assert!(r.xlsx().starts_with(b"PK"), "um .xlsx de verdade");
    }

    #[test]
    fn por_tecnico_soma_e_tira_o_tempo_medio() {
        let (ana, beto) = (Id::novo(), Id::novo());
        let os = |tecnico: Option<Id>, reais: i64, dias: u32| mod_os::RendimentoDaOs {
            id: Id::novo(),
            numero: 1,
            faturada_em: Data::de_dias(20_000),
            cliente: "C".into(),
            equipamento: "E".into(),
            tecnico,
            dias_de_atendimento: dias,
            receita_pecas: Dinheiro::ZERO,
            custo_pecas: Dinheiro::ZERO,
            receita_mao_de_obra: Dinheiro::reais(reais),
            custo_mao_de_obra: Dinheiro::ZERO,
            mao_de_obra_sem_custo: false,
            peca_sem_custo: false,
            encargos: Dinheiro::ZERO,
            custos_internos: Dinheiro::ZERO,
            custo_garantia: Dinheiro::ZERO,
        };
        let d = RendimentoDoPeriodo {
            ordens: vec![
                os(Some(ana), 100, 2),
                os(Some(beto), 500, 1),
                os(Some(ana), 100, 5),
                os(None, 50, 0),
            ],
            ..RendimentoDoPeriodo::default()
        };
        let nomes = |id: Id| {
            if id == ana {
                "Ana".into()
            } else {
                "Beto".into()
            }
        };
        let t = por_tecnico(&d, &nomes);
        assert_eq!(
            t.iter().map(|t| t.nome.as_str()).collect::<Vec<_>>(),
            ["Beto", "Ana", "Sem técnico"]
        );
        assert_eq!((t[1].ordens, t[1].receita), (2, Dinheiro::reais(200)));
        assert_eq!(dias_em_media(t[1].dias, t[1].ordens), "3,5 dias");
        assert_eq!(dias_em_media(1, 1), "1 dia");
        assert_eq!(dias_em_media(0, 0), "—");
        assert_eq!(atende_em(0, 3), "no mesmo dia");
        assert_eq!(atende_em(7, 2), "em 3,5 dias");
        let r = relatorio(&d, Janela::MesAtual, &nomes);
        assert!(r.tabelas.iter().any(|t| t.titulo == "Por técnico"));
    }
}
