//! Peça sob encomenda na tela: a situação de cada peça do orçamento (aplicada, em estoque,
//! encomendada, a comprar), os diálogos "Encomendar" e "Chegou" e a aba "Peças a comprar"
//! (a lista de compras de todas as OS, `os.pecas_aguardando_estoque.v1`).

use super::*;
use mod_os::{
    ChegadaRegistrada, Encomenda, EncomendarPeca, ItemAguardandoEstoque, ItemPeca, PagamentoDaPeca,
    RegistrarChegadaDaPeca,
};

/// O formulário "Encomendar peça".
#[derive(Debug, Clone)]
pub(super) struct FormEncomenda {
    pub(super) ordem: Id,
    pub(super) item: Id,
    pub(super) rotulo: String,
    pub(super) fornecedor: String,
    pub(super) custo: String,
    pub(super) previsao: String,
    /// Voltar para a gaveta da OS depois (aberto de lá) ou ficar na lista de compras.
    pub(super) volta_ao_detalhe: bool,
}

/// O formulário "A peça chegou".
#[derive(Debug, Clone)]
pub(super) struct FormChegada {
    pub(super) ordem: Id,
    pub(super) item: Id,
    pub(super) rotulo: String,
    pub(super) custo: String,
    pub(super) fornecedor: String,
    pub(super) pagamento: crate::pagamento::EstadoPagamento,
    pub(super) volta_ao_detalhe: bool,
}

/// O nome do produto no catálogo carregado.
pub(super) fn nome_do_produto(produtos: &[ItemProdutoComSaldo], produto: Id) -> String {
    produtos
        .iter()
        .find(|p| p.produto == produto)
        .map_or_else(|| "Peça".to_owned(), |p| p.nome.clone())
}

/// A etiqueta de situação de uma peça do orçamento. `reservado` = o que chegou pela nota do
/// pedido e o estoque guarda para ela.
pub(super) fn etiqueta_da_peca(
    item: &ItemPeca,
    produtos: &[ItemProdutoComSaldo],
    reservado: Quantidade,
) -> Etiqueta {
    if item.aplicada {
        return Etiqueta::positiva("aplicada");
    }
    if reservado >= item.quantidade {
        return Etiqueta::positiva("chegou · guardada para esta OS");
    }
    if let Some(e) = &item.encomenda {
        let quando = e
            .previsao_chegada
            .map(|d| format!(" · chega {}", d.formatar_curta()))
            .unwrap_or_default();
        return Etiqueta::nova(format!("encomendada{quando}"), Tom::Info);
    }
    let disponivel = produtos
        .iter()
        .find(|p| p.produto == item.produto)
        .map_or(Quantidade::ZERO, |p| p.disponivel);
    if disponivel >= item.quantidade {
        Etiqueta::neutra("em estoque")
    } else {
        Etiqueta::atencao("a comprar")
    }
}

/// Se a peça ainda não tem saldo suficiente (o "Encomendar" faz sentido). Conta o que o estoque
/// já guarda para ela (`reservado`), que não aparece no disponível.
pub(super) fn falta_no_estoque(
    item: &ItemPeca,
    produtos: &[ItemProdutoComSaldo],
    reservado: Quantidade,
) -> bool {
    let disponivel = produtos
        .iter()
        .find(|p| p.produto == item.produto)
        .map_or(Quantidade::ZERO, |p| p.disponivel);
    disponivel + reservado < item.quantidade
}

/// A peça vem por um pedido de compra: chega pela nota dele, não pelo "Chegou".
pub(super) fn vem_pelo_pedido(e: Option<&Encomenda>) -> bool {
    e.is_some_and(|e| e.pedido.is_some())
}

impl FormEncomenda {
    pub(super) fn novo(
        ordem: Id,
        item: Id,
        e: Option<&Encomenda>,
        rotulo: String,
        volta: bool,
    ) -> Self {
        Self {
            ordem,
            item,
            rotulo,
            fornecedor: e.map(|e| e.fornecedor.clone()).unwrap_or_default(),
            custo: e
                .and_then(|e| e.custo_previsto)
                .map(|c| c.formatar())
                .unwrap_or_default(),
            previsao: e
                .and_then(|e| e.previsao_chegada)
                .map(|d| d.to_string())
                .unwrap_or_default(),
            volta_ao_detalhe: volta,
        }
    }
}

impl FormChegada {
    pub(super) fn novo(
        ordem: Id,
        item: Id,
        e: Option<&Encomenda>,
        rotulo: String,
        volta: bool,
    ) -> Self {
        Self {
            ordem,
            item,
            rotulo,
            custo: e
                .and_then(|e| e.custo_previsto)
                .map(|c| c.formatar())
                .unwrap_or_default(),
            fornecedor: e.map(|e| e.fornecedor.clone()).unwrap_or_default(),
            pagamento: crate::pagamento::EstadoPagamento::novo(MeioPagamento::Pix),
            volta_ao_detalhe: volta,
        }
    }
}

/// Depois de encomendar ou registrar a chegada: volta à gaveta da OS ou fica na lista.
fn depois_de_salvar(
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaOs,
    ordem: Id,
    volta: bool,
) {
    estado.carregar_produtos(motor, sessao);
    estado.recarregar_lista(motor, sessao);
    if volta {
        estado.abrir_detalhe(motor, sessao, ordem);
    } else {
        estado.dlg = Dlg::Fechado;
    }
}

pub(super) fn dialogo_encomendar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaOs,
) {
    let Dlg::Encomendar(f) = &estado.dlg else {
        return;
    };
    let titulo = format!("Encomendar · {}", f.rotulo);
    let volta = f.volta_ao_detalhe;
    let ordem = f.ordem;
    let fechar = Dialogo::nova(titulo)
        .descricao("Fica na lista \"Peças a comprar\" até você registrar a chegada.")
        .medio()
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                let Dlg::Encomendar(f) = &mut estado.dlg else {
                    return;
                };
                ui.add(
                    Campo::novo("Fornecedor", &mut f.fornecedor)
                        .marcador("loja, site, representante"),
                );
                ui.add_space(Espaco::E8);
                ui.columns(2, |c| {
                    c[0].add(
                        Campo::novo("Custo combinado (opcional)", &mut f.custo).marcador("0,00"),
                    );
                    c[1].add(
                        Campo::novo("Previsão de chegada (opcional)", &mut f.previsao)
                            .mascara(Mascara::Data),
                    );
                });
            },
            |ui, estado| {
                if ui.add(Botao::primario("Encomendar")).clicked() {
                    encomendar(ui.ctx(), motor, sessao, estado);
                }
                if ui.add(Botao::secundario("Cancelar")).clicked() {
                    voltar(motor, sessao, estado, ordem, volta);
                }
            },
        );
    if fechar {
        voltar(motor, sessao, estado, ordem, volta);
    }
}

fn voltar(motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaOs, ordem: Id, volta: bool) {
    if volta {
        estado.abrir_detalhe(motor, sessao, ordem);
    } else {
        estado.dlg = Dlg::Fechado;
    }
}

fn encomendar(ctx: &egui::Context, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaOs) {
    let Dlg::Encomendar(f) = &estado.dlg else {
        return;
    };
    let custo_previsto = match f.custo.trim() {
        "" => None,
        t => match t.parse::<Preco>() {
            Ok(p) => Some(p),
            Err(_) => {
                notificar(ctx, Notificacao::aviso("Custo: use o formato 0,00."));
                return;
            }
        },
    };
    let previsao_chegada = match f.previsao.trim() {
        "" => None,
        t => match t.parse::<Data>() {
            Ok(d) => Some(d),
            Err(_) => {
                notificar(ctx, Notificacao::aviso("Previsão: use dd/mm/aaaa."));
                return;
            }
        },
    };
    let (ordem, volta) = (f.ordem, f.volta_ao_detalhe);
    match motor.executar(
        sessao,
        "os.encomendar_peca.v1",
        &EncomendarPeca {
            ordem_servico: f.ordem,
            item_peca: f.item,
            fornecedor: f.fornecedor.clone(),
            custo_previsto,
            previsao_chegada,
        },
    ) {
        Ok(()) => {
            depois_de_salvar(motor, sessao, estado, ordem, volta);
            notificar(ctx, Notificacao::sucesso("Peça encomendada"));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

pub(super) fn dialogo_chegada(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaOs,
) {
    let Dlg::Chegou(f) = &estado.dlg else {
        return;
    };
    let titulo = format!("Chegou · {}", f.rotulo);
    let volta = f.volta_ao_detalhe;
    let ordem = f.ordem;
    let fechar = Dialogo::nova(titulo)
        .descricao(
            "Entra no estoque com o custo real, sai para esta OS e vira conta a pagar (ou já \
             paga) — tudo de uma vez, sem nota de compra.",
        )
        .medio()
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                let Dlg::Chegou(f) = &mut estado.dlg else {
                    return;
                };
                ui.columns(2, |c| {
                    c[0].add(Campo::novo("Custo por unidade", &mut f.custo).marcador("0,00"));
                    c[1].add(
                        Campo::novo("Fornecedor (opcional)", &mut f.fornecedor)
                            .marcador("de quem veio"),
                    );
                });
                ui.add_space(Espaco::E12);
                f.pagamento.mostrar(
                    ui,
                    motor,
                    sessao,
                    "chegada-peca",
                    crate::pagamento::Prazo::Unico,
                );
            },
            |ui, estado| {
                if ui.add(Botao::primario("Registrar chegada")).clicked() {
                    registrar_chegada(ui.ctx(), motor, sessao, estado);
                }
                if ui.add(Botao::secundario("Cancelar")).clicked() {
                    voltar(motor, sessao, estado, ordem, volta);
                }
            },
        );
    if fechar {
        voltar(motor, sessao, estado, ordem, volta);
    }
}

pub(super) fn registrar_chegada(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaOs,
) {
    let Dlg::Chegou(f) = &estado.dlg else {
        return;
    };
    let Ok(custo_unitario) = f.custo.parse::<Preco>() else {
        notificar(
            ctx,
            Notificacao::aviso("Informe o custo por unidade (0,00)."),
        );
        return;
    };
    let pagamento = if f.pagamento.condicao.a_prazo {
        match f.pagamento.vencimento_validado() {
            Ok(vencimento) => PagamentoDaPeca::APrazo { vencimento },
            Err(msg) => {
                notificar(ctx, Notificacao::aviso(msg));
                return;
            }
        }
    } else {
        match f.pagamento.meio_validado() {
            Ok(meio_pagamento) => PagamentoDaPeca::PagoAgora {
                meio_pagamento,
                conta_origem: f.pagamento.conta_destino(),
            },
            Err(msg) => {
                notificar(ctx, Notificacao::aviso(msg));
                return;
            }
        }
    };
    let (ordem, volta) = (f.ordem, f.volta_ao_detalhe);
    match motor.executar(
        sessao,
        "os.registrar_chegada_da_peca.v1",
        &RegistrarChegadaDaPeca {
            ordem_servico: f.ordem,
            item_peca: f.item,
            custo_unitario,
            fornecedor: f.fornecedor.clone(),
            pagamento,
        },
    ) {
        Ok(r) => {
            let r: ChegadaRegistrada = r;
            depois_de_salvar(motor, sessao, estado, ordem, volta);
            notificar(
                ctx,
                Notificacao::sucesso(format!(
                    "Peça aplicada na OS — {} {}",
                    r.custo_total.formatar_com_simbolo(),
                    if r.pago { "pagos" } else { "em Contas a Pagar" }
                )),
            );
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

/// A aba "Peças a comprar": o que falta comprar ou está a caminho, de todas as OS.
/// Em que pé está a peça, na ordem do trabalho: a encomendar, a caminho (pela previsão de
/// chegada; sem previsão, depois) e já chegou.
fn etapa(p: &ItemAguardandoEstoque) -> (u8, Option<cardeal_kernel::Data>) {
    match &p.encomenda {
        _ if p.reservado >= p.quantidade_necessaria => (2, None),
        Some(e) => (1, e.previsao_chegada),
        None => (0, None),
    }
}

/// A ordem do cabeçalho das peças a comprar: Peça (sem acento), OS, Qtd e Situação.
fn ordenar_pecas(
    linhas: &mut Vec<&ItemAguardandoEstoque>,
    produtos: &[ItemProdutoComSaldo],
    ordenacao: Ordenacao,
) {
    let Some((coluna, direcao)) = ordenacao.atual() else {
        return;
    };
    let nome = |p: &ItemAguardandoEstoque| {
        cardeal_kernel::texto::sem_acentos(&nome_do_produto(produtos, p.produto)).to_lowercase()
    };
    let mut com_chave: Vec<(String, &ItemAguardandoEstoque)> = linhas
        .drain(..)
        .map(|p| (if coluna == 0 { nome(p) } else { String::new() }, p))
        .collect();
    com_chave.sort_by(|(na, a), (nb, b)| {
        let ordem = match coluna {
            0 => na.cmp(nb),
            1 => a.numero.cmp(&b.numero),
            2 => a.quantidade_necessaria.cmp(&b.quantidade_necessaria),
            3 => {
                let ((ea, pa), (eb, pb)) = (etapa(a), etapa(b));
                ea.cmp(&eb).then(match (pa, pb) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                })
            }
            _ => std::cmp::Ordering::Equal,
        };
        match direcao {
            Direcao::Ascendente => ordem,
            Direcao::Descendente => ordem.reverse(),
        }
    });
    linhas.extend(com_chave.into_iter().map(|(_, p)| p));
}

pub(super) fn aba_compras(ui: &mut egui::Ui, estado: &mut EstadoTelaOs) {
    let pecas = estado.pecas_a_comprar.clone();
    let a_encomendar = pecas.iter().filter(|p| p.encomenda.is_none()).count();
    let a_caminho = pecas.len() - a_encomendar;
    let os_paradas = {
        let mut ids: Vec<Id> = pecas.iter().map(|p| p.ordem_servico).collect();
        ids.sort_unstable();
        ids.dedup();
        ids.len()
    };
    FaixaKpi::nova(vec![
        CartaoKpi::contagem("A encomendar", a_encomendar).variacao("sem saldo e sem pedido"),
        CartaoKpi::contagem("A caminho", a_caminho).variacao("encomendadas"),
        CartaoKpi::contagem("OS esperando peça", os_paradas),
    ])
    .mostrar(ui);

    if pecas.is_empty() {
        EstadoVazio::novo(Icone::Ferramenta, "Nenhuma peça para comprar agora.").mostrar(ui);
        return;
    }
    let estrutura = &mut estado.estrutura_compras;
    BarraFiltros::nova(&mut estado.busca_compras)
        .marcador("Buscar por peça, fornecedor, OS ou cliente")
        .filtro(|ui| {
            estrutura.mostrar_filtro(ui, "Estrutura das peças");
        })
        .mostrar(ui);
    let termo = estado.busca_compras.trim().to_owned();
    let mut linhas: Vec<&ItemAguardandoEstoque> = pecas
        .iter()
        .filter(|p| estado.estrutura_compras.contem(p.produto))
        .filter(|p| {
            termo.is_empty()
                || cardeal_kernel::texto::casa_por_palavras(
                    &format!(
                        "{} {} {} {} {}",
                        nome_do_produto(&estado.produtos, p.produto),
                        p.encomenda.as_ref().map_or("", |e| e.fornecedor.as_str()),
                        p.numero,
                        p.equipamento,
                        nome_cliente(&estado.clientes, p.cliente)
                    ),
                    &termo,
                )
        })
        .collect();
    ordenar_pecas(&mut linhas, &estado.produtos, estado.ordenacao_compras);
    let colunas = vec![
        // Peça e OS (número · aparelho · cliente) dividem a sobra: com a OS fixa, a tela grande
        // deixava a peça com espaço de sobra e cortava o cliente.
        ColunaGrade::nova("Peça"),
        ColunaGrade::nova("OS"),
        ColunaGrade::nova("Qtd").largura(60.0).numero(),
        ColunaGrade::nova("Situação").largura(260.0),
        ColunaGrade::nova("Ações").largura(200.0),
    ];
    let mut acao: Option<(bool, usize)> = None;
    let resposta = Grade::nova(colunas)
        .com_acoes()
        .ordenacao(estado.ordenacao_compras.atual())
        .vazio("Nenhuma peça para essa busca.")
        .mostrar(ui, linhas.len(), |i, row| {
            let p = linhas[i];
            row.col(|ui| {
                ui.add(Rotulo::interface(nome_do_produto(
                    &estado.produtos,
                    p.produto,
                )));
            });
            row.col(|ui| {
                let os = format!(
                    "#{} · {} · {}",
                    p.numero,
                    p.equipamento,
                    nome_cliente(&estado.clientes, p.cliente)
                );
                ui.add(Rotulo::interface(os.clone())).on_hover_text(os);
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(p.quantidade_necessaria.to_string()));
            });
            row.col(|ui| match &p.encomenda {
                _ if p.reservado >= p.quantidade_necessaria => {
                    ui.add(Etiqueta::positiva("chegou · guardada para a OS"));
                }
                Some(e) => {
                    let quando = e
                        .previsao_chegada
                        .map(|d| format!(" · chega {}", d.formatar_curta()))
                        .unwrap_or_default();
                    let pelo = if e.pedido.is_some() {
                        " · no pedido"
                    } else {
                        ""
                    };
                    ui.add(Etiqueta::nova(
                        format!("{}{pelo}{quando}", e.fornecedor),
                        Tom::Info,
                    ));
                }
                None => {
                    ui.add(Etiqueta::atencao(format!(
                        "a encomendar · saldo {}",
                        p.saldo_disponivel
                    )));
                }
            });
            row.col(|ui| {
                // A que vem pelo pedido chega pela nota dele: aplica-se na OS.
                if vem_pelo_pedido(p.encomenda.as_ref()) {
                    ui.add(Rotulo::apoio("aplique na OS quando chegar"));
                    return;
                }
                ui.horizontal(|ui| {
                    // Secundário: um botão violeta em cada linha deixava a grade colorida e
                    // nenhum se destacava.
                    if ui.add(Botao::secundario("Chegou").pequeno()).clicked() {
                        acao = Some((true, i));
                    }
                    let rotulo = if p.encomenda.is_some() {
                        "Editar pedido"
                    } else {
                        "Encomendar"
                    };
                    if ui.add(Botao::fantasma(rotulo).pequeno()).clicked() {
                        acao = Some((false, i));
                    }
                });
            });
        });
    let _ = estado.ordenacao_compras.clicar(&resposta);
    if let Some((chegou, i)) = acao {
        let p = linhas[i];
        let rotulo = format!(
            "{} (OS #{})",
            nome_do_produto(&estado.produtos, p.produto),
            p.numero
        );
        estado.dlg = if chegou {
            Dlg::Chegou(Box::new(FormChegada::novo(
                p.ordem_servico,
                p.item_peca,
                p.encomenda.as_ref(),
                rotulo,
                false,
            )))
        } else {
            Dlg::Encomendar(Box::new(FormEncomenda::novo(
                p.ordem_servico,
                p.item_peca,
                p.encomenda.as_ref(),
                rotulo,
                false,
            )))
        };
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use cardeal_kernel::{Data, Quantidade};

    fn peca(numero: u64, falta: i64, encomenda: Option<Option<i32>>) -> ItemAguardandoEstoque {
        ItemAguardandoEstoque {
            ordem_servico: Id::novo(),
            numero,
            item_peca: Id::novo(),
            produto: Id::novo(),
            quantidade_necessaria: Quantidade::unidades(falta),
            saldo_disponivel: Quantidade::unidades(0),
            equipamento: String::new(),
            cliente: Id::novo(),
            encomenda: encomenda.map(|previsao| mod_os::Encomenda {
                fornecedor: "Peças Cell".into(),
                custo_previsto: None,
                previsao_chegada: previsao.map(Data::de_dias),
                encomendada_em: Data::de_dias(0),
                pedido: None,
            }),
            reservado: Quantidade::unidades(0),
        }
    }

    #[test]
    fn situacao_ordena_pelo_trabalho_que_falta() {
        let pecas = [
            peca(1, 1, Some(None)),
            peca(2, 1, Some(Some(20))),
            peca(3, 1, None),
            peca(4, 1, Some(Some(10))),
        ];
        let mut ordenacao = Ordenacao::default();
        let _ = ordenacao.clicar(&cardeal_ui::organisms::RespostaGrade {
            linha_clicada: None,
            coluna_clicada: Some(3),
        });
        let mut linhas: Vec<&ItemAguardandoEstoque> = pecas.iter().collect();
        ordenar_pecas(&mut linhas, &[], ordenacao);
        let numeros: Vec<u64> = linhas.iter().map(|p| p.numero).collect();
        assert_eq!(
            numeros,
            [3, 4, 2, 1],
            "a encomendar; a caminho pela previsão, sem previsão por último"
        );
    }
}
