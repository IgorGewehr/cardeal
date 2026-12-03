//! Ordens de serviço › detalhe › **Garantia** — `mod_os::garantia` (pedido do usuário,
//! 2026-11-30). A OS faturada que volta ganha um bloco só, que aparece quando a garantia é
//! acionada: a lista do que entrou (peça trocada, devolução ao fornecedor, custo extra), um
//! "Adicionar" com três opções e o "Encerrar". O faturamento original não muda.
//!
//! Para não virar cockpit: na coluna da esquerda, um botão ("Acionar garantia") e o vencimento;
//! à direita, nada até a garantia existir. Cada linha tem no máximo duas ações pequenas, e a
//! devolução só pede a resposta do fornecedor (aceitou / recusou) quando ela chega.

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Data, Dinheiro, Fuso, Id, Quantidade};
use cardeal_ui::atoms::{Botao, Divisor, Etiqueta, Rotulo, ValorDinheiro};
use cardeal_ui::molecules::{Campo, Dado, Mascara, OpcaoBusca, SeletorBusca, SeletorOpcao};
use cardeal_ui::organisms::{colunas_com_pesos, notificar, Notificacao, Painel};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_clientes::{ItemPessoa, Papel, PessoasPorPapel};
use mod_estoque::{ItemLocal, ItemProdutoComSaldo};
use mod_os::{
    AcionarGarantia, AjustarGarantia, AtendimentoDeGarantia, CategoriaCustoInterno,
    DesfazerRespostaDaDevolucao, DetalheOrdem, DevolucaoDaGarantia, EncerrarGarantia,
    EstadoGarantia, EstadoOs, EstornarPecaDaGarantia, FormaRecuperacao, GarantiaAcionada,
    GarantiaDaOrdem, GarantiaDaOrdemServico, LancarCustoNaGarantia, ReabrirGarantia,
    RegistrarDevolucaoNaGarantia, RemoverCustoInterno, RemoverDevolucao, ResponderDevolucao,
    RespostaDoFornecedor, SituacaoDevolucao, TrocarPecaNaGarantia,
};

/// O que o "Adicionar" do atendimento lança.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lancamento {
    Peca,
    Devolucao,
    Custo,
}

/// Prazos de garantia renovada no encerramento.
const RENOVAR: [(u16, &str); 4] = [
    (0, "Manter o prazo que já valia"),
    (30, "Nova garantia de 30 dias"),
    (90, "Nova garantia de 90 dias"),
    (180, "Nova garantia de 180 dias"),
];

/// O estado do bloco de garantia da OS aberta.
#[derive(Default)]
pub(super) struct EstadoPainelGarantia {
    /// A OS cujos dados estão carregados (`None` = reler).
    ordem: Option<Id>,
    dados: GarantiaDaOrdem,
    fornecedores: Option<Vec<ItemPessoa>>,
    /// O formulário de acionar está aberto.
    acionando: bool,
    motivo: String,
    previsao: String,
    ajustando: bool,
    lancar: Option<Lancamento>,
    peca_busca: String,
    peca_produto: Option<Id>,
    quantidade: String,
    local: Option<Id>,
    dev_busca: String,
    dev_produto: Option<Id>,
    fornecedor: Option<Id>,
    valor: String,
    observacao: String,
    categoria: Option<CategoriaCustoInterno>,
    /// A devolução cuja resposta "aceita" está sendo preenchida.
    respondendo: Option<Id>,
    forma: Option<FormaRecuperacao>,
    valor_aceito: String,
    renovar: Option<u16>,
}

impl EstadoPainelGarantia {
    fn atualizar(&mut self, motor: &Motor, sessao: &Sessao, ordem: Id) {
        if self.ordem == Some(ordem) {
            return;
        }
        if self.ordem.is_some() {
            *self = Self {
                fornecedores: self.fornecedores.take(),
                ..Self::default()
            };
        }
        self.ordem = Some(ordem);
        self.dados = motor
            .consultar(
                sessao,
                "os.garantia_da_ordem.v1",
                &GarantiaDaOrdemServico {
                    ordem_servico: ordem,
                },
            )
            .unwrap_or_default();
    }

    fn reler(&mut self, motor: &Motor, sessao: &Sessao, ordem: Id) {
        self.ordem = None;
        self.atualizar(motor, sessao, ordem);
        self.ordem = Some(ordem);
    }

    fn carregar_fornecedores(&mut self, motor: &Motor, sessao: &Sessao) -> &[ItemPessoa] {
        if self.fornecedores.is_none() {
            self.fornecedores = Some(
                motor
                    .consultar(
                        sessao,
                        "clientes.pessoas_por_papel.v1",
                        &PessoasPorPapel {
                            papel: Papel::Fornecedor,
                            busca: None,
                        },
                    )
                    .unwrap_or_default(),
            );
        }
        self.fornecedores.as_deref().unwrap_or_default()
    }

    /// O custo líquido das peças da garantia da OS `ordem` (trocadas − recuperado), para o
    /// "Resultado" descontar junto dos custos internos. Zero se ainda não carregado para ela.
    pub(super) fn custo_pecas(&self, ordem: Id) -> Dinheiro {
        if self.ordem != Some(ordem) {
            return Dinheiro::ZERO;
        }
        self.dados.totais.pecas - self.dados.totais.recuperado
    }

    /// Força reler na próxima vez (depois de uma ação fora do bloco).
    pub(super) fn invalidar(&mut self) {
        self.ordem = None;
    }

    fn limpar_formulario(&mut self) {
        self.lancar = None;
        self.peca_busca.clear();
        self.peca_produto = None;
        self.quantidade.clear();
        self.dev_busca.clear();
        self.dev_produto = None;
        self.fornecedor = None;
        self.valor.clear();
        self.observacao.clear();
        self.categoria = None;
    }
}

fn pode_acionar(sessao: &Sessao, detalhe: &DetalheOrdem) -> bool {
    sessao.concede("os.garantia.acionar") && detalhe.ordem.estado == EstadoOs::Faturada
}

/// Na coluna da esquerda, dentro do painel "Garantia": o vencimento e o botão de acionar.
pub(super) fn resumo_e_acionar(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoPainelGarantia,
    detalhe: &DetalheOrdem,
) {
    let os = &detalhe.ordem;
    if os.estado != EstadoOs::Faturada {
        return;
    }
    estado.atualizar(motor, sessao, os.id);
    let hoje = Data::hoje(Fuso::BRASILIA);
    if let Some(vence) = estado.dados.vence_em {
        ui.add_space(Espaco::E8);
        ui.horizontal(|ui| {
            ui.add(Rotulo::apoio(format!("Vale até {}", vence.formatar())));
            if hoje > vence {
                ui.add(Etiqueta::neutra("vencida"));
            }
        });
    }
    if let Some(a) = estado.dados.em_andamento() {
        ui.add_space(Espaco::E4);
        ui.add(Etiqueta::atencao(format!(
            "em garantia desde {}",
            a.garantia.acionada_em.formatar_curta()
        )));
    } else if pode_acionar(sessao, detalhe) && !estado.acionando {
        ui.add_space(Espaco::E8);
        if ui
            .add(Botao::secundario("Acionar garantia").preenche_largura())
            .clicked()
        {
            estado.acionando = true;
            estado.motivo.clear();
            estado.previsao.clear();
        }
    }
}

/// O bloco "Garantia" da coluna do trabalho: o formulário de acionar ou o atendimento.
#[allow(clippy::too_many_lines)]
pub(super) fn secao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoPainelGarantia,
    detalhe: &DetalheOrdem,
    produtos: &[ItemProdutoComSaldo],
    locais: &[ItemLocal],
) -> bool {
    let os = &detalhe.ordem;
    if os.estado != EstadoOs::Faturada {
        return false;
    }
    estado.atualizar(motor, sessao, os.id);
    let mut mudou = false;
    if estado.acionando && estado.dados.em_andamento().is_none() {
        mudou |= formulario_acionar(ui, motor, sessao, estado, os.id);
        ui.add_space(Espaco::E16);
    }
    let pode = sessao.concede("os.garantia.acionar");
    let atendimentos = estado.dados.atendimentos.clone();
    for (i, a) in atendimentos.iter().enumerate() {
        let aberto = a.garantia.estado == EstadoGarantia::EmAndamento;
        // Os encerrados só aparecem enquanto houver devolução aguardando o fornecedor — ou o
        // mais recente, para dar para reabrir. O resto é histórico, resumido numa linha.
        let pendente = a
            .devolucoes
            .iter()
            .any(|d| d.situacao == SituacaoDevolucao::Aguardando);
        if !aberto && !pendente && i > 0 {
            continue;
        }
        mudou |= atendimento(ui, motor, sessao, estado, a, i == 0, pode, produtos, locais);
        ui.add_space(Espaco::E16);
    }
    if mudou {
        estado.reler(motor, sessao, os.id);
    }
    mudou
}

fn formulario_acionar(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoPainelGarantia,
    ordem: Id,
) -> bool {
    let hoje = Data::hoje(Fuso::BRASILIA);
    let fora = estado.dados.vence_em.is_none_or(|v| hoje > v);
    let mut confirmar = false;
    let mut cancelar = false;
    Painel::novo()
        .plano()
        .titulo("Acionar garantia")
        .mostrar(ui, |ui| {
            let aviso = match estado.dados.vence_em {
                Some(v) if hoje <= v => format!("Dentro do prazo (vale até {}).", v.formatar()),
                Some(v) => format!(
                    "Fora do prazo: venceu em {}. Dá para acionar mesmo assim — fica \
                     registrada como cortesia.",
                    v.formatar()
                ),
                None => {
                    "Esta OS não tem prazo de garantia: fica registrada como cortesia.".to_owned()
                }
            };
            ui.add(Rotulo::apoio(aviso).quebravel());
            ui.add_space(Espaco::E8);
            ui.add(
                Campo::novo("O que o cliente relatou na volta", &mut estado.motivo)
                    .marcador("ex.: a tela voltou a piscar"),
            );
            ui.add_space(Espaco::E8);
            campo_previsao(ui, &mut estado.previsao);
            ui.add_space(Espaco::E12);
            ui.horizontal(|ui| {
                confirmar = ui
                    .add(
                        Botao::primario(if fora {
                            "Acionar como cortesia"
                        } else {
                            "Acionar garantia"
                        })
                        .habilitado(!estado.motivo.trim().is_empty()),
                    )
                    .clicked();
                cancelar = ui.add(Botao::fantasma("Cancelar")).clicked();
            });
        });
    if cancelar {
        estado.acionando = false;
    }
    if !confirmar {
        return false;
    }
    let Ok(previsao) = ler_previsao(&estado.previsao) else {
        notificar(
            ui.ctx(),
            Notificacao::aviso("Previsão de entrega: use dd/mm/aaaa."),
        );
        return false;
    };
    let r: Result<GarantiaAcionada, _> = motor.executar(
        sessao,
        "os.acionar_garantia.v1",
        &AcionarGarantia {
            ordem_servico: ordem,
            motivo: estado.motivo.clone(),
            previsao_entrega: previsao,
        },
    );
    match r {
        Ok(g) => {
            estado.acionando = false;
            notificar(
                ui.ctx(),
                Notificacao::sucesso(if g.dentro_do_prazo {
                    "Garantia acionada"
                } else {
                    "Garantia acionada como cortesia (fora do prazo)"
                }),
            );
            true
        }
        Err(e) => {
            notificar(ui.ctx(), Notificacao::erro(e.mensagem));
            false
        }
    }
}

fn campo_previsao(ui: &mut egui::Ui, previsao: &mut String) {
    ui.add(Campo::novo("Nova previsão de entrega (opcional)", previsao).mascara(Mascara::Data));
    ui.horizontal(|ui| {
        ui.add(Rotulo::apoio("Prazo rápido:"));
        let hoje = Data::hoje(Fuso::BRASILIA);
        for (rotulo, dias) in [("Amanhã", 1), ("+3 dias", 3), ("+1 semana", 7)] {
            if ui.add(Botao::secundario(rotulo).pequeno()).clicked() {
                *previsao = hoje.mais_dias(dias).to_string();
            }
        }
    });
}

fn ler_previsao(texto: &str) -> Result<Option<Data>, ()> {
    match texto.trim() {
        "" => Ok(None),
        t => t.parse::<Data>().map(Some).map_err(|_| ()),
    }
}

/// Um atendimento: cabeçalho, linhas, totais, "Adicionar" e "Encerrar".
#[allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::fn_params_excessive_bools
)]
fn atendimento(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoPainelGarantia,
    a: &AtendimentoDeGarantia,
    mais_recente: bool,
    pode: bool,
    produtos: &[ItemProdutoComSaldo],
    locais: &[ItemLocal],
) -> bool {
    let g = &a.garantia;
    let aberto = g.estado == EstadoGarantia::EmAndamento;
    let totais = mod_os::TotaisDaGarantia {
        pecas: a
            .pecas
            .iter()
            .filter(|p| !p.estornada)
            .fold(Dinheiro::ZERO, |s, p| s + p.custo),
        custos_extras: a.custos.iter().fold(Dinheiro::ZERO, |s, c| s + c.valor),
        recuperado: a
            .devolucoes
            .iter()
            .fold(Dinheiro::ZERO, |s, d| match d.situacao {
                SituacaoDevolucao::Aceita { valor, .. } => s + valor,
                _ => s,
            }),
        a_recuperar: a
            .devolucoes
            .iter()
            .filter(|d| d.situacao == SituacaoDevolucao::Aguardando)
            .fold(Dinheiro::ZERO, |s, d| s + d.valor_peca),
        recusado: Dinheiro::ZERO,
    };
    let titulo = if aberto {
        "Em garantia".to_owned()
    } else {
        format!("Garantia nº {} (encerrada)", g.sequencia)
    };
    let mut acao: Option<Acao<'_>> = None;
    let motor_ref = motor;
    Painel::novo().plano().titulo(titulo).mostrar_com_acoes(
        ui,
        |ui| {
            ui.add(ValorDinheiro::novo(totais.custo_liquido()));
            ui.add(Etiqueta::neutra("custo da garantia"));
            if !g.dentro_do_prazo {
                ui.add(Etiqueta::atencao("cortesia"));
            }
        },
        |ui| {
            // Cabeçalho: quando voltou, o que houve, a entrega prometida.
            if aberto && estado.ajustando {
                ui.add(Campo::novo(
                    "O que o cliente relatou na volta",
                    &mut estado.motivo,
                ));
                ui.add_space(Espaco::E8);
                campo_previsao(ui, &mut estado.previsao);
                ui.horizontal(|ui| {
                    if ui.add(Botao::secundario("Salvar").pequeno()).clicked() {
                        let id = g.id;
                        acao = Some(Box::new(move |e: &mut EstadoPainelGarantia| {
                            let Ok(previsao) = ler_previsao(&e.previsao) else {
                                return Some(Err("Previsão de entrega: use dd/mm/aaaa.".into()));
                            };
                            e.ajustando = false;
                            Some(executar(
                                motor_ref,
                                sessao,
                                "os.ajustar_garantia.v1",
                                &AjustarGarantia {
                                    garantia: id,
                                    motivo: e.motivo.clone(),
                                    previsao_entrega: previsao,
                                },
                            ))
                        }));
                    }
                    if ui.add(Botao::fantasma("Cancelar").pequeno()).clicked() {
                        estado.ajustando = false;
                    }
                });
            } else {
                ui.add(
                    Rotulo::interface(format!(
                        "Voltou em {}: {}",
                        g.acionada_em.formatar(),
                        g.motivo
                    ))
                    .quebravel(),
                );
                ui.horizontal(|ui| {
                    match (aberto, g.previsao_entrega, g.encerrada_em) {
                        (true, Some(p), _) => {
                            ui.add(Rotulo::apoio(format!("Entrega prevista {}", p.formatar())));
                        }
                        (true, None, _) => {
                            ui.add(Rotulo::apoio("Sem previsão de entrega"));
                        }
                        (false, _, Some(e)) => {
                            ui.add(Rotulo::apoio(format!(
                                "Devolvida ao cliente em {}",
                                e.formatar()
                            )));
                        }
                        _ => {}
                    }
                    if aberto && pode && ui.add(Botao::fantasma("Ajustar").pequeno()).clicked() {
                        estado.ajustando = true;
                        estado.motivo.clone_from(&g.motivo);
                        estado.previsao = g
                            .previsao_entrega
                            .map(|d| d.to_string())
                            .unwrap_or_default();
                    }
                });
            }
            ui.add_space(Espaco::E8);

            let vazio = a.pecas.is_empty() && a.devolucoes.is_empty() && a.custos.is_empty();
            if vazio {
                ui.add(
                    Rotulo::apoio(
                        "Nada lançado ainda. Use \"Adicionar\" para a peça trocada, a devolução \
                         ao fornecedor ou um custo extra.",
                    )
                    .quebravel(),
                );
            }
            for p in &a.pecas {
                linha(
                    ui,
                    |ui| {
                        ui.add(Etiqueta::neutra("peça trocada"));
                        ui.add(Rotulo::interface(format!(
                            "{} × {}",
                            p.quantidade, p.descricao
                        )));
                        if p.estornada {
                            ui.add(Etiqueta::neutra("desfeita"));
                        }
                    },
                    |ui| {
                        if aberto
                            && pode
                            && !p.estornada
                            && ui.add(Botao::fantasma("Desfazer").pequeno()).clicked()
                        {
                            let (garantia, peca) = (g.id, p.id);
                            acao = Some(Box::new(move |_| {
                                Some(executar(
                                    motor_ref,
                                    sessao,
                                    "os.estornar_peca_da_garantia.v1",
                                    &EstornarPecaDaGarantia { garantia, peca },
                                ))
                            }));
                        }
                        if !p.estornada {
                            ui.add(ValorDinheiro::novo(p.custo));
                        }
                    },
                );
            }
            for d in &a.devolucoes {
                if let Some(f) = linha_devolucao(ui, motor_ref, sessao, estado, d, pode, locais) {
                    acao = Some(f);
                }
            }
            for c in &a.custos {
                linha(
                    ui,
                    |ui| {
                        ui.add(Etiqueta::neutra(c.categoria.rotulo()));
                        if !c.descricao.is_empty() {
                            ui.add(Rotulo::interface(c.descricao.clone()));
                        }
                    },
                    |ui| {
                        if aberto
                            && sessao.concede("os.custo_interno.registrar")
                            && ui.add(Botao::fantasma("Remover").pequeno()).clicked()
                        {
                            let (ordem_servico, custo) = (g.ordem_servico, c.id);
                            acao = Some(Box::new(move |_| {
                                Some(executar(
                                    motor_ref,
                                    sessao,
                                    "os.remover_custo_interno.v1",
                                    &RemoverCustoInterno {
                                        ordem_servico,
                                        custo,
                                    },
                                ))
                            }));
                        }
                        ui.add(ValorDinheiro::novo(c.valor));
                    },
                );
            }

            if totais.recuperado.e_positivo() || totais.a_recuperar.e_positivo() {
                ui.add_space(Espaco::E8);
                ui.columns(3, |c| {
                    Dado::novo(
                        "Peças e extras",
                        (totais.pecas + totais.custos_extras).formatar_com_simbolo(),
                    )
                    .mostrar(&mut c[0]);
                    Dado::novo(
                        "Recuperado do fornecedor",
                        totais.recuperado.formatar_com_simbolo(),
                    )
                    .mostrar(&mut c[1]);
                    Dado::novo(
                        "Aguardando o fornecedor",
                        totais.a_recuperar.formatar_com_simbolo(),
                    )
                    .mostrar(&mut c[2]);
                });
            }

            if aberto && pode {
                ui.add_space(Espaco::E12);
                ui.add(Divisor::novo());
                ui.add_space(Espaco::E12);
                if let Some(f) = adicionar(ui, motor_ref, sessao, estado, g.id, produtos, locais) {
                    acao = Some(f);
                }
                ui.add_space(Espaco::E12);
                ui.add(Divisor::novo());
                ui.add_space(Espaco::E12);
                ui.columns(2, |c| {
                    SeletorOpcao::novo("Ao devolver o aparelho", &mut estado.renovar)
                        .placeholder("Manter o prazo que já valia")
                        .opcoes(RENOVAR)
                        .mostrar(&mut c[0]);
                    c[1].add_space(Espaco::E24);
                    if c[1]
                        .add(Botao::primario("Encerrar garantia").preenche_largura())
                        .clicked()
                    {
                        let garantia = g.id;
                        acao = Some(Box::new(move |e: &mut EstadoPainelGarantia| {
                            let dias = e.renovar.unwrap_or(0);
                            e.renovar = None;
                            Some(executar(
                                motor_ref,
                                sessao,
                                "os.encerrar_garantia.v1",
                                &EncerrarGarantia {
                                    garantia,
                                    nova_garantia_dias: dias,
                                },
                            ))
                        }));
                    }
                });
            } else if !aberto && mais_recente && pode && estado.dados.em_andamento().is_none() {
                ui.add_space(Espaco::E8);
                if ui
                    .add(Botao::fantasma("Reabrir este atendimento").pequeno())
                    .clicked()
                {
                    let garantia = g.id;
                    acao = Some(Box::new(move |_| {
                        Some(executar(
                            motor_ref,
                            sessao,
                            "os.reabrir_garantia.v1",
                            &ReabrirGarantia { garantia },
                        ))
                    }));
                }
            }
        },
    );
    match acao.and_then(|f| f(estado)) {
        Some(Ok(())) => {
            notificar(ui.ctx(), Notificacao::sucesso("Garantia atualizada"));
            true
        }
        Some(Err(m)) => {
            notificar(ui.ctx(), Notificacao::erro(m));
            false
        }
        None => false,
    }
}

type Acao<'a> = Box<dyn FnOnce(&mut EstadoPainelGarantia) -> Option<Result<(), String>> + 'a>;

fn executar<C>(motor: &Motor, sessao: &Sessao, nome: &str, comando: &C) -> Result<(), String>
where
    C: cardeal_modkit::Comando + serde::Serialize,
    C::Saida: serde::de::DeserializeOwned,
{
    motor
        .executar(sessao, nome, comando)
        .map(|_| ())
        .map_err(|e| e.mensagem)
}

fn linha(
    ui: &mut egui::Ui,
    esquerda: impl FnOnce(&mut egui::Ui),
    direita: impl FnOnce(&mut egui::Ui),
) {
    ui.add_space(Espaco::E4);
    ui.horizontal(|ui| {
        esquerda(ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), direita);
    });
}

/// Uma devolução: aguardando (Aceitou / Recusou), o formulário de aceite, ou a resposta.
fn linha_devolucao<'a>(
    ui: &mut egui::Ui,
    motor: &'a Motor,
    sessao: &'a Sessao,
    estado: &mut EstadoPainelGarantia,
    d: &DevolucaoDaGarantia,
    pode: bool,
    locais: &[ItemLocal],
) -> Option<Acao<'a>> {
    let mut acao: Option<Acao<'a>> = None;
    let fornecedor = d
        .fornecedor
        .and_then(|f| {
            estado
                .fornecedores
                .as_deref()
                .and_then(|l| l.iter().find(|p| p.pessoa == f))
                .map(|p| p.nome.clone())
        })
        .unwrap_or_else(|| "fornecedor".to_owned());
    linha(
        ui,
        |ui| {
            ui.add(Etiqueta::neutra("devolução"));
            ui.add(Rotulo::interface(format!("{} → {fornecedor}", d.descricao)));
            match d.situacao {
                SituacaoDevolucao::Aguardando => {
                    ui.add(Etiqueta::atencao(format!(
                        "aguardando desde {}",
                        d.enviada_em.formatar_curta()
                    )));
                }
                SituacaoDevolucao::Aceita { forma, valor } => {
                    ui.add(Etiqueta::positiva(format!(
                        "aceita · {} {}",
                        forma.rotulo().to_lowercase(),
                        valor.formatar_com_simbolo()
                    )));
                }
                SituacaoDevolucao::Recusada => {
                    ui.add(Etiqueta::negativa("recusada: fica como perda"));
                }
            }
        },
        |ui| {
            if !pode {
                return;
            }
            let id = d.id;
            if d.situacao == SituacaoDevolucao::Aguardando {
                if ui.add(Botao::fantasma("Recusou").pequeno()).clicked() {
                    acao = Some(Box::new(move |_| {
                        Some(executar(
                            motor,
                            sessao,
                            "os.responder_devolucao.v1",
                            &ResponderDevolucao {
                                devolucao: id,
                                resposta: RespostaDoFornecedor::Recusada,
                                observacao: String::new(),
                            },
                        ))
                    }));
                }
                if ui.add(Botao::secundario("Aceitou").pequeno()).clicked() {
                    estado.respondendo = Some(id);
                    estado.forma = Some(FormaRecuperacao::Credito);
                    estado.valor_aceito = d.valor_peca.formatar();
                }
            } else if ui
                .add(Botao::fantasma("Desfazer resposta").pequeno())
                .clicked()
            {
                acao = Some(Box::new(move |_| {
                    Some(executar(
                        motor,
                        sessao,
                        "os.desfazer_resposta_da_devolucao.v1",
                        &DesfazerRespostaDaDevolucao { devolucao: id },
                    ))
                }));
            }
            if d.situacao == SituacaoDevolucao::Aguardando
                && estado.respondendo != Some(id)
                && ui.add(Botao::fantasma("Remover").pequeno()).clicked()
            {
                acao = Some(Box::new(move |_| {
                    Some(executar(
                        motor,
                        sessao,
                        "os.remover_devolucao.v1",
                        &RemoverDevolucao { devolucao: id },
                    ))
                }));
            }
            ui.add(ValorDinheiro::novo(d.valor_peca));
        },
    );
    if !d.observacao.is_empty() {
        ui.add(Rotulo::apoio(d.observacao.clone()).quebravel());
    }
    if estado.respondendo == Some(d.id) {
        ui.add_space(Espaco::E8);
        let peca_nova = estado.forma == Some(FormaRecuperacao::PecaNova);
        if peca_nova && estado.local.is_none() {
            estado.local = locais.first().map(|l| l.id);
        }
        ui.columns(if peca_nova { 4 } else { 3 }, |c| {
            SeletorOpcao::novo("Como o fornecedor devolveu", &mut estado.forma)
                .opcoes(FormaRecuperacao::TODAS.map(|f| (f, f.rotulo())))
                .mostrar(&mut c[0]);
            c[1].add(Campo::novo("Valor", &mut estado.valor_aceito).marcador("90,00"));
            let mut col = 2;
            if peca_nova {
                SeletorOpcao::novo("Entra no estoque em", &mut estado.local)
                    .opcoes(locais.iter().map(|l| (l.id, l.nome.clone())))
                    .mostrar(&mut c[2]);
                col = 3;
            }
            c[col].add_space(Espaco::E24);
            c[col].horizontal(|ui| {
                if ui.add(Botao::primario("Confirmar").pequeno()).clicked() {
                    let id = d.id;
                    acao = Some(Box::new(move |e: &mut EstadoPainelGarantia| {
                        let Ok(valor) = e.valor_aceito.trim().parse::<Dinheiro>() else {
                            return Some(Err("Valor inválido — use, por exemplo, 90,00".into()));
                        };
                        let forma = e.forma.unwrap_or(FormaRecuperacao::Credito);
                        let r = executar(
                            motor,
                            sessao,
                            "os.responder_devolucao.v1",
                            &ResponderDevolucao {
                                devolucao: id,
                                resposta: RespostaDoFornecedor::Aceita {
                                    forma,
                                    valor,
                                    local: e.local,
                                },
                                observacao: String::new(),
                            },
                        );
                        if r.is_ok() {
                            e.respondendo = None;
                        }
                        Some(r)
                    }));
                }
                if ui.add(Botao::fantasma("Cancelar").pequeno()).clicked() {
                    estado.respondendo = None;
                }
            });
        });
        let texto = match estado.forma {
            Some(FormaRecuperacao::PecaNova) => {
                "A peça nova entra no estoque com esse valor de custo, e ele sai do custo da garantia."
            }
            _ => "Fica a receber do fornecedor no Financeiro (baixe quando o crédito for usado ou o \
                  dinheiro cair), e sai do custo da garantia.",
        };
        ui.add(Rotulo::apoio(texto).quebravel());
    }
    acao
}

/// O "Adicionar": escolhe o que lançar e mostra só aquele formulário.
#[allow(clippy::too_many_lines)]
fn adicionar<'a>(
    ui: &mut egui::Ui,
    motor: &'a Motor,
    sessao: &'a Sessao,
    estado: &mut EstadoPainelGarantia,
    garantia: Id,
    produtos: &[ItemProdutoComSaldo],
    locais: &[ItemLocal],
) -> Option<Acao<'a>> {
    let antes = estado.lancar;
    SeletorOpcao::novo("Adicionar", &mut estado.lancar)
        .placeholder("Peça trocada, devolução ao fornecedor ou custo extra…")
        .opcao(
            Lancamento::Peca,
            "Peça trocada (sai do estoque, sem cobrar)",
        )
        .opcao(Lancamento::Devolucao, "Devolução ao fornecedor")
        .opcao(Lancamento::Custo, "Custo extra (motoboy, frete, terceiro…)")
        .mostrar(ui);
    if estado.lancar != antes && estado.lancar == Some(Lancamento::Devolucao) {
        estado.carregar_fornecedores(motor, sessao);
    }
    let opcoes_produto = || -> Vec<OpcaoBusca<Id>> {
        produtos
            .iter()
            .map(|p| {
                OpcaoBusca::nova(p.produto, p.nome.clone())
                    .subtitulo(format!("{} disponível(is)", p.disponivel))
            })
            .collect()
    };
    let nome_produto = |id: Option<Id>, busca: &str| -> String {
        id.and_then(|id| produtos.iter().find(|p| p.produto == id))
            .map_or_else(|| busca.trim().to_owned(), |p| p.nome.clone())
    };
    let mut acao: Option<Acao<'a>> = None;
    ui.add_space(Espaco::E8);
    match estado.lancar {
        None => {}
        Some(Lancamento::Peca) => {
            if estado.local.is_none() {
                estado.local = locais.first().map(|l| l.id);
            }
            let mut ok = false;
            colunas_com_pesos(ui, &[2.0, 1.0, 1.0, 1.0], |c| {
                SeletorBusca::novo("Peça", &mut estado.peca_busca, &mut estado.peca_produto)
                    .opcoes(opcoes_produto())
                    .marcador("Buscar no estoque…")
                    .mostrar(&mut c[0]);
                c[1].add(Campo::novo("Quantidade", &mut estado.quantidade).marcador("1"));
                SeletorOpcao::novo("Sai do local", &mut estado.local)
                    .opcoes(locais.iter().map(|l| (l.id, l.nome.clone())))
                    .mostrar(&mut c[2]);
                c[3].add_space(Espaco::E24);
                ok = c[3]
                    .add(
                        Botao::secundario("+ Trocar peça")
                            .preenche_largura()
                            .habilitado(estado.peca_produto.is_some() && estado.local.is_some()),
                    )
                    .clicked();
            });
            if ok {
                let descricao = nome_produto(estado.peca_produto, &estado.peca_busca);
                acao = Some(Box::new(move |e: &mut EstadoPainelGarantia| {
                    let (Some(produto), Some(local)) = (e.peca_produto, e.local) else {
                        return None;
                    };
                    let Ok(quantidade) = quantidade(&e.quantidade) else {
                        return Some(Err("Quantidade inválida.".into()));
                    };
                    let r = executar(
                        motor,
                        sessao,
                        "os.trocar_peca_na_garantia.v1",
                        &TrocarPecaNaGarantia {
                            garantia,
                            produto,
                            descricao,
                            quantidade,
                            local,
                        },
                    );
                    if r.is_ok() {
                        e.limpar_formulario();
                    }
                    Some(r)
                }));
            }
        }
        Some(Lancamento::Devolucao) => {
            let fornecedores: Vec<(Id, String)> = estado
                .carregar_fornecedores(motor, sessao)
                .iter()
                .map(|f| (f.pessoa, f.nome.clone()))
                .collect();
            let mut ok = false;
            ui.columns(4, |c| {
                SeletorBusca::novo(
                    "Peça devolvida",
                    &mut estado.dev_busca,
                    &mut estado.dev_produto,
                )
                .opcoes(opcoes_produto())
                .marcador("Buscar ou digitar…")
                .mostrar(&mut c[0]);
                SeletorOpcao::novo("Fornecedor", &mut estado.fornecedor)
                    .placeholder("Escolha…")
                    .opcoes(fornecedores)
                    .mostrar(&mut c[1]);
                c[2].add(
                    Campo::novo("Valor a recuperar", &mut estado.valor).marcador("custo da peça"),
                );
                c[3].add_space(Espaco::E24);
                ok = c[3]
                    .add(
                        Botao::secundario("+ Registrar envio")
                            .preenche_largura()
                            .habilitado(
                                estado.dev_produto.is_some() || !estado.dev_busca.trim().is_empty(),
                            ),
                    )
                    .clicked();
            });
            ui.add(
                Campo::novo("Observação (opcional)", &mut estado.observacao)
                    .marcador("nº da RMA, rastreio, combinado com o vendedor"),
            );
            if ok {
                let descricao = nome_produto(estado.dev_produto, &estado.dev_busca);
                acao = Some(Box::new(move |e: &mut EstadoPainelGarantia| {
                    let valor = match e.valor.trim() {
                        "" => Dinheiro::ZERO,
                        t => match t.parse::<Dinheiro>() {
                            Ok(v) => v,
                            Err(_) => {
                                return Some(Err("Valor inválido — use, por exemplo, 90,00".into()))
                            }
                        },
                    };
                    let r = executar(
                        motor,
                        sessao,
                        "os.registrar_devolucao_na_garantia.v1",
                        &RegistrarDevolucaoNaGarantia {
                            garantia,
                            descricao,
                            produto: e.dev_produto,
                            quantidade: Quantidade::unidades(1),
                            fornecedor: e.fornecedor,
                            valor_peca: valor,
                            observacao: e.observacao.clone(),
                        },
                    );
                    if r.is_ok() {
                        e.limpar_formulario();
                    }
                    Some(r)
                }));
            }
        }
        Some(Lancamento::Custo) => {
            let mut ok = false;
            ui.columns(4, |c| {
                SeletorOpcao::novo("Tipo de custo", &mut estado.categoria)
                    .placeholder("Escolha…")
                    .opcoes(CategoriaCustoInterno::TODAS.map(|k| (k, k.rotulo())))
                    .mostrar(&mut c[0]);
                c[1].add(
                    Campo::novo("O que foi", &mut estado.observacao)
                        .marcador("ex.: motoboy até o fornecedor"),
                );
                c[2].add(Campo::novo("Valor", &mut estado.valor).marcador("15,00"));
                c[3].add_space(Espaco::E24);
                ok = c[3]
                    .add(
                        Botao::secundario("+ Lançar custo")
                            .preenche_largura()
                            .habilitado(
                                estado.categoria.is_some() && !estado.valor.trim().is_empty(),
                            ),
                    )
                    .clicked();
            });
            if ok {
                acao = Some(Box::new(move |e: &mut EstadoPainelGarantia| {
                    let categoria = e.categoria?;
                    let Ok(valor) = e.valor.trim().parse::<Dinheiro>() else {
                        return Some(Err("Valor inválido — use, por exemplo, 15,00".into()));
                    };
                    let r = executar(
                        motor,
                        sessao,
                        "os.lancar_custo_na_garantia.v1",
                        &LancarCustoNaGarantia {
                            garantia,
                            categoria,
                            descricao: e.observacao.clone(),
                            valor,
                        },
                    );
                    if r.is_ok() {
                        e.limpar_formulario();
                    }
                    Some(r)
                }));
            }
        }
    }
    acao
}

fn quantidade(texto: &str) -> Result<Quantidade, ()> {
    match texto.trim() {
        "" => Ok(Quantidade::unidades(1)),
        t => t.parse::<Quantidade>().map_err(|_| ()),
    }
}
