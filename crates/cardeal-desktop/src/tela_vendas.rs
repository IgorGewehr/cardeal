//! Tela de Vendas — pedidos + tabelas de preço. `docs/modulos/vendas.md`.
//!
//! Fluxo completo: criar rascunho (cliente + tabela + local) → adicionar itens (preço
//! resolvido da tabela) → confirmar → faturar. As tabelas de preço e suas regras são
//! geridas num dialog à parte, já que `AdicionarItemPedido` exige uma regra que cubra o
//! produto. As comissões do mês (apurar e pagar) ficam na aba "Comissões".

mod comissoes;
mod devolucao;
mod nfe;

use std::collections::HashMap;

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Data, Dinheiro, Fuso, Id, Percentual};
use cardeal_modkit::Icone;
use cardeal_ui::atoms::{Botao, Divisor, Etiqueta, Rotulo, Tom, ValorDinheiro, ATALHO_NOVO};
use cardeal_ui::molecules::{
    dado, Abas, AcaoRegistro, AcoesRegistro, BarraFiltros, Campo, CartaoKpi, EstadoVazio,
    SeletorOpcao,
};
use cardeal_ui::organisms::{
    notificar, ColunaGrade, Dialogo, Direcao, FaixaKpi, Grade, LayoutTela, Notificacao, Ordenacao,
    Painel, PainelMargem,
};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_clientes::{ItemPessoa, Papel, PessoasPorPapel};
use mod_estoque::{ItemLocal, ItemProdutoComSaldo, Locais, ProdutosComSaldo};
use mod_vendas::{
    AdicionarItemPedido, CancelarPedido, ConfirmarPedido, CriarPedido, CriarRegraPreco,
    CriarTabelaPreco, EstadoPedido, FaturarPedido, ItemPedido, ItemVenda, ItensDoPedido,
    MargemDoPedido, MargemDoPedidoCalculada, PedidoCriado, PedidosRecentes, RegraPreco,
    RegrasDaTabela, TabelaPreco, TabelasDePreco, TipoTabela,
};

#[derive(Default, PartialEq)]
enum Dlg {
    #[default]
    Fechado,
    Ver(usize),
    Novo,
}

/// As abas de primeiro nível da tela (na linha das ações, como OS e Estoque).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum AbaVendas {
    #[default]
    Pedidos,
    Comissoes,
    Tabelas,
}

/// As visões da lista (as abas de cima), como na OS.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum VisaoPedidos {
    /// Rascunho e confirmado: o que ainda anda.
    #[default]
    EmAberto,
    /// Faturado, em entrega e concluído.
    Faturados,
    Cancelados,
    Todos,
}

impl VisaoPedidos {
    const fn mostra(self, e: EstadoPedido) -> bool {
        match self {
            Self::EmAberto => matches!(e, EstadoPedido::Rascunho | EstadoPedido::Confirmado),
            Self::Faturados => matches!(
                e,
                EstadoPedido::Faturado | EstadoPedido::EmEntrega | EstadoPedido::Concluido
            ),
            Self::Cancelados => matches!(e, EstadoPedido::Cancelado),
            Self::Todos => true,
        }
    }
}

/// O rótulo e a cor do estado do pedido (a mesma linguagem da OS: o que pede ação em âmbar).
pub(crate) const fn estado_etiqueta(e: EstadoPedido) -> (&'static str, Tom) {
    match e {
        EstadoPedido::Rascunho => ("Rascunho", Tom::Neutro),
        EstadoPedido::Confirmado => ("A faturar", Tom::Atencao),
        EstadoPedido::Faturado => ("Faturado", Tom::Positivo),
        EstadoPedido::EmEntrega => ("Em entrega", Tom::Info),
        EstadoPedido::Concluido => ("Concluído", Tom::Positivo),
        EstadoPedido::Cancelado => ("Cancelado", Tom::Negativo),
    }
}

/// Estado local da tela.
#[derive(Default)]
pub struct EstadoTelaVendas {
    pedidos: Vec<ItemPedido>,
    /// A aba (em aberto, faturados…), a busca por cliente e a ordenação da grade.
    visao: VisaoPedidos,
    busca: String,
    ordenacao: Ordenacao,
    nomes: HashMap<Id, String>,
    clientes: Vec<ItemPessoa>,
    produtos: Vec<ItemProdutoComSaldo>,
    tabelas: Vec<TabelaPreco>,
    locais: Vec<ItemLocal>,
    itens_ped: Vec<ItemVenda>,
    /// O painel de margem do pedido aberto; `None` sem permissão ou sem itens.
    margem: Option<MargemDoPedidoCalculada>,
    regras: Vec<RegraPreco>,
    erro: Option<String>,
    dlg: Dlg,
    aba: AbaVendas,
    /// O pedido que o usuário pediu para cancelar e ainda não confirmou.
    confirmar_cancelar: Option<Id>,

    // rascunhos de formulário
    novo_cliente: Option<Id>,
    novo_tabela: Option<Id>,
    novo_local: Option<Id>,
    item_produto: Option<Id>,
    item_qtd: String,
    /// Os itens da venda que está sendo montada na janela "Nova venda".
    novo_itens: Vec<LinhaNova>,
    tab_nome: String,
    tab_sel: Option<Id>,
    regra_produto: Option<Id>,
    regra_preco: String,
    comissoes: comissoes::EstadoComissoes,
    /// A NF-e do pedido aberto.
    nfe: nfe::NfeDoPedido,
    /// As devoluções do pedido aberto.
    devolucoes: devolucao::DevolucoesDoPedidoAberto,
}

impl EstadoTelaVendas {
    /// Recarrega pedidos + catálogos (clientes, produtos, tabelas, locais).
    pub fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        match motor.consultar(sessao, "vendas.pedidos_recentes.v1", &PedidosRecentes) {
            Ok(p) => {
                self.pedidos = p;
                self.erro = None;
            }
            Err(e) => self.erro = Some(e.mensagem),
        }
        if let Ok(c) = motor.consultar(
            sessao,
            "clientes.pessoas_por_papel.v1",
            &PessoasPorPapel {
                papel: Papel::Cliente,
                busca: None,
            },
        ) {
            self.nomes = c.iter().map(|p| (p.pessoa, p.nome.clone())).collect();
            self.clientes = c;
        }
        if let Ok(p) = motor.consultar(sessao, "estoque.produtos_com_saldo.v1", &ProdutosComSaldo) {
            self.produtos = p;
        }
        if let Ok(t) = motor.consultar(sessao, "vendas.tabelas_de_preco.v1", &TabelasDePreco) {
            self.tabelas = t;
        }
        // Toda empresa tem a "Tabela padrão": ninguém precisa criar uma para vender.
        if self.tabelas.is_empty() && sessao.concede("vendas.tabela_preco.criar") {
            let ontem = cardeal_kernel::Data::hoje(cardeal_kernel::Fuso::BRASILIA).mais_dias(-1);
            let criada = motor.executar(
                sessao,
                "vendas.criar_tabela_preco.v1",
                &CriarTabelaPreco {
                    nome: "Tabela padrão".into(),
                    tipo: TipoTabela::Venda,
                    vigente_de: ontem,
                    vigente_ate: None,
                },
            );
            if criada.is_ok() {
                if let Ok(t) =
                    motor.consultar(sessao, "vendas.tabelas_de_preco.v1", &TabelasDePreco)
                {
                    self.tabelas = t;
                }
            }
        }
        if let Ok(l) = motor.consultar(sessao, "estoque.locais.v1", &Locais) {
            self.locais = l;
        }
    }

    fn abrir_pedido(&mut self, motor: &Motor, sessao: &Sessao, i: usize) {
        let Some(p) = self.pedidos.get(i) else { return };
        let id = p.pedido;
        self.itens_ped = motor
            .consultar(
                sessao,
                "vendas.itens_do_pedido.v1",
                &ItensDoPedido { pedido: id },
            )
            .unwrap_or_default();
        self.carregar_margem(motor, sessao, id);
        self.dlg = Dlg::Ver(i);
    }

    /// A margem do pedido. Quem não tem `vendas.margem.ver` simplesmente não vê o painel.
    fn carregar_margem(&mut self, motor: &Motor, sessao: &Sessao, pedido: Id) {
        self.margem = motor
            .consultar(
                sessao,
                "vendas.margem_do_pedido.v1",
                &MargemDoPedido { pedido },
            )
            .ok()
            .filter(|m| !m.painel.itens.is_empty());
    }

    fn recarregar_itens(&mut self, motor: &Motor, sessao: &Sessao, pedido: Id) {
        self.itens_ped = motor
            .consultar(
                sessao,
                "vendas.itens_do_pedido.v1",
                &ItensDoPedido { pedido },
            )
            .unwrap_or_default();
        self.carregar_margem(motor, sessao, pedido);
    }

    fn carregar_regras(&mut self, motor: &Motor, sessao: &Sessao, tabela: Id) {
        self.regras = motor
            .consultar(
                sessao,
                "vendas.regras_da_tabela.v1",
                &RegrasDaTabela { tabela },
            )
            .unwrap_or_default();
    }

    fn nome(&self, cliente: Id) -> String {
        self.nomes
            .get(&cliente)
            .cloned()
            .unwrap_or_else(|| "—".to_owned())
    }

    fn nome_produto(&self, produto: Id) -> String {
        self.produtos
            .iter()
            .find(|p| p.produto == produto)
            .map_or_else(|| "produto".to_owned(), |p| p.nome.clone())
    }
}

/// Desenha a tela inteira.
pub fn mostrar(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaVendas) {
    // Comissões e tabelas de preço eram botões que abriam diálogos; nas outras telas (OS,
    // Estoque, Compras) o que é parte do módulo é aba.
    LayoutTela::nova("Vendas").mostrar_com_abas(
        ui,
        estado,
        |ui, estado| {
            if let Some(nova) = Abas::nova(&[
                (AbaVendas::Pedidos, "Pedidos"),
                (AbaVendas::Comissoes, "Comissões"),
                (AbaVendas::Tabelas, "Tabelas de preço"),
            ])
            .navegacao()
            .selecionada(estado.aba)
            .mostrar(ui)
            {
                estado.aba = nova;
                if nova == AbaVendas::Comissoes {
                    estado.comissoes.carregar(motor, sessao);
                }
            }
        },
        |ui, estado| {
            if estado.aba == AbaVendas::Pedidos
                && ui
                    .add(Botao::primario("+ Nova venda").tecla(ATALHO_NOVO))
                    .clicked()
            {
                abrir_novo(estado);
            }
        },
        |ui, estado| match estado.aba {
            AbaVendas::Pedidos => {
                if let Some(erro) = &estado.erro {
                    ui.add(cardeal_ui::molecules::MensagemErro::nova(erro.clone()));
                    ui.add_space(Espaco::E12);
                }
                lista(ui, motor, sessao, estado);
            }
            AbaVendas::Comissoes => comissoes::corpo(ui, motor, sessao, &mut estado.comissoes),
            AbaVendas::Tabelas => corpo_tabelas(ui, motor, sessao, estado),
        },
    );

    // Cancelar é irreversível: confirma antes, sem desenhar o diálogo de baixo (o Esc fecharia
    // os dois).
    if let Some(pedido) = estado.confirmar_cancelar {
        let r = cardeal_ui::organisms::dialogo_confirmacao(
            ui.ctx(),
            "Cancelar pedido",
            "Tem certeza que quer cancelar este pedido? Depois de cancelado ele não volta a andar.",
            "Cancelar pedido",
        );
        if r.confirmado {
            estado.confirmar_cancelar = None;
            aplicar(
                ui.ctx(),
                motor,
                sessao,
                estado,
                "vendas.cancelar_pedido.v1",
                &CancelarPedido { pedido },
                "Pedido cancelado",
            );
        } else if r.fechar {
            estado.confirmar_cancelar = None;
        }
        return;
    }

    match estado.dlg {
        Dlg::Fechado => {}
        Dlg::Ver(i) => dialogo_ver(ui.ctx(), motor, sessao, estado, i),
        Dlg::Novo => dialogo_novo(ui.ctx(), motor, sessao, estado),
    }
}

/// A listagem no padrão da OS: abas de visão, indicadores, busca e a grade com o estado em cor
/// e as ações da linha.
fn lista(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaVendas) {
    if let Some(v) = Abas::nova(&[
        (VisaoPedidos::EmAberto, "Em aberto"),
        (VisaoPedidos::Faturados, "Faturados"),
        (VisaoPedidos::Cancelados, "Cancelados"),
        (VisaoPedidos::Todos, "Todos"),
    ])
    .selecionada(estado.visao)
    .id_salt("vendas-visao")
    .mostrar(ui)
    {
        estado.visao = v;
    }
    ui.add_space(Espaco::E8);

    if estado.pedidos.is_empty() {
        if estado.erro.is_none()
            && EstadoVazio::novo(Icone::Carrinho, "Nenhum pedido ainda.")
                .acao("Criar o primeiro pedido")
                .mostrar(ui)
        {
            abrir_novo(estado);
        }
        return;
    }

    // Os indicadores olham todos os pedidos, não só a aba.
    let hoje = Data::hoje(Fuso::BRASILIA);
    let somar = |f: &dyn Fn(&ItemPedido) -> bool| {
        estado
            .pedidos
            .iter()
            .filter(|p| f(p))
            .fold((0usize, Dinheiro::ZERO), |(n, t), p| (n + 1, t + p.total))
    };
    let (abertos, valor_aberto) = somar(&|p| VisaoPedidos::EmAberto.mostra(p.estado));
    let (a_faturar, valor_a_faturar) = somar(&|p| p.estado == EstadoPedido::Confirmado);
    let (_, faturado_mes) = somar(&|p| {
        VisaoPedidos::Faturados.mostra(p.estado) && p.data.competencia() == hoje.competencia()
    });
    FaixaKpi::nova(vec![
        CartaoKpi::contagem("Pedidos em aberto", abertos)
            .variacao(valor_aberto.formatar_com_simbolo()),
        CartaoKpi::contagem("A faturar", a_faturar).variacao(format!(
            "{} confirmados",
            valor_a_faturar.formatar_com_simbolo()
        )),
        CartaoKpi::novo("Faturado no mês", faturado_mes),
    ])
    .mostrar(ui);

    BarraFiltros::nova(&mut estado.busca)
        .marcador("Buscar pelo cliente")
        .mostrar(ui);
    let termo = cardeal_kernel::texto::chave_busca(&estado.busca);
    let indices: Vec<usize> = (0..estado.pedidos.len())
        .filter(|&i| {
            let p = &estado.pedidos[i];
            estado.visao.mostra(p.estado)
                && (termo.is_empty()
                    || cardeal_kernel::texto::chave_busca(&estado.nome(p.cliente)).contains(&termo))
        })
        .collect();

    let colunas = vec![
        ColunaGrade::nova("Cliente"),
        ColunaGrade::nova("Data").largura(110.0),
        ColunaGrade::nova("Itens").largura(70.0).numero(),
        ColunaGrade::nova("Total").largura(130.0).numero(),
        ColunaGrade::nova("Estado").largura(140.0),
        ColunaGrade::nova("Ações").largura(AcoesRegistro::LARGURA_COLUNA),
    ];
    let mut acao = None;
    let resposta = Grade::nova(colunas)
        .com_acoes()
        .ordenacao(estado.ordenacao.atual())
        .vazio("Nenhum pedido nesta aba para essa busca.")
        .mostrar(ui, indices.len(), |i, row| {
            let p = &estado.pedidos[indices[i]];
            row.col(|ui| {
                ui.add(Rotulo::interface(estado.nome(p.cliente)));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(p.data.formatar()));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(p.itens.to_string()));
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(p.total));
            });
            row.col(|ui| {
                let (rotulo, tom) = estado_etiqueta(p.estado);
                ui.add(Etiqueta::nova(rotulo, tom));
            });
            row.col(|ui| {
                let cancelavel =
                    matches!(p.estado, EstadoPedido::Rascunho | EstadoPedido::Confirmado);
                if let Some(a) = AcoesRegistro::novo().excluir(cancelavel).mostrar(ui) {
                    acao = Some((a, indices[i], p.pedido));
                }
            });
        });
    if let Some((coluna, direcao)) = estado.ordenacao.clicar(&resposta) {
        ordenar_pedidos(estado, coluna, direcao);
        return;
    }
    match acao {
        Some((AcaoRegistro::Editar, i, _)) => estado.abrir_pedido(motor, sessao, i),
        Some((AcaoRegistro::Excluir, _, id)) => estado.confirmar_cancelar = Some(id),
        None => {
            if let Some(i) = resposta.linha_clicada {
                estado.abrir_pedido(motor, sessao, indices[i]);
            }
        }
    }
}

/// Ordena os pedidos pela coluna clicada (cliente, data, itens, total, estado).
fn ordenar_pedidos(estado: &mut EstadoTelaVendas, coluna: usize, direcao: Direcao) {
    let nomes = estado.nomes.clone();
    let nome = |id: &Id| nomes.get(id).cloned().unwrap_or_default();
    estado.pedidos.sort_by(|a, b| {
        let ordem = match coluna {
            0 => nome(&a.cliente).cmp(&nome(&b.cliente)),
            1 => a.data.cmp(&b.data),
            2 => a.itens.cmp(&b.itens),
            3 => a.total.cmp(&b.total),
            4 => estado_etiqueta(a.estado).0.cmp(estado_etiqueta(b.estado).0),
            _ => std::cmp::Ordering::Equal,
        };
        match direcao {
            Direcao::Ascendente => ordem,
            Direcao::Descendente => ordem.reverse(),
        }
    });
}

/// Abre o diálogo de pedido novo com a primeira tabela e o primeiro local já escolhidos.
fn abrir_novo(estado: &mut EstadoTelaVendas) {
    estado.novo_cliente = None;
    estado.novo_tabela = estado
        .tabelas
        .iter()
        .find(|t| t.nome == "Tabela padrão")
        .or_else(|| estado.tabelas.first())
        .map(|t| t.id);
    estado.novo_local = estado.locais.first().map(|l| l.id);
    estado.novo_itens.clear();
    estado.item_produto = None;
    estado.dlg = Dlg::Novo;
}

/// Uma linha da venda que ainda não foi criada: produto, quantidade e desconto digitados.
#[derive(Debug, Clone)]
struct LinhaNova {
    produto: Id,
    quantidade: String,
    desconto: String,
}

/// A venda numa janela só (como no Aevo): cliente é opcional ("consumidor final"), os itens
/// entram ao escolher o produto, tabela e local seguem o padrão e só aparecem se há mais de
/// um. Dois caminhos: salvar como rascunho ou já faturar à vista.
#[allow(clippy::too_many_lines)]
fn dialogo_novo(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaVendas,
) {
    let ops_cli: Vec<(Id, String)> = estado
        .clientes
        .iter()
        .map(|c| (c.pessoa, c.nome.clone()))
        .collect();
    let ops_prod: Vec<(Id, String)> = estado
        .produtos
        .iter()
        .map(|p| (p.produto, p.nome.clone()))
        .collect();
    let ops_tab: Vec<(Id, String)> = estado
        .tabelas
        .iter()
        .map(|t| (t.id, t.nome.clone()))
        .collect();
    let ops_loc: Vec<(Id, String)> = estado
        .locais
        .iter()
        .map(|l| (l.id, l.nome.clone()))
        .collect();
    let mut faturar: Option<bool> = None;

    let fechar = Dialogo::nova("Nova venda").largura(680.0).mostrar(
        ctx,
        estado,
        |ui, estado| {
            ui.horizontal(|ui| {
                SeletorOpcao::novo("Cliente (opcional)", &mut estado.novo_cliente)
                    .opcoes(ops_cli.clone())
                    .placeholder("Consumidor final — ou busque um cliente…")
                    .mostrar(ui);
                if estado.novo_cliente.is_some()
                    && ui
                        .add(Botao::fantasma("Consumidor final").pequeno())
                        .clicked()
                {
                    estado.novo_cliente = None;
                }
            });
            ui.add_space(Espaco::E12);

            ui.add(Rotulo::titulo_secao("Itens"));
            ui.add_space(Espaco::E4);
            // Escolher o produto já o põe na venda (a quantidade ajusta-se na linha).
            SeletorOpcao::novo("Adicionar produto", &mut estado.item_produto)
                .opcoes(ops_prod.clone())
                .placeholder("Buscar produto pelo nome ou código…")
                .mostrar(ui);
            if let Some(prod) = estado.item_produto.take() {
                if let Some(l) = estado.novo_itens.iter_mut().find(|l| l.produto == prod) {
                    let q: i64 = l.quantidade.trim().parse().unwrap_or(1);
                    l.quantidade = (q + 1).to_string();
                } else {
                    estado.novo_itens.push(LinhaNova {
                        produto: prod,
                        quantidade: "1".to_owned(),
                        desconto: String::new(),
                    });
                }
            }
            ui.add_space(Espaco::E8);
            if estado.novo_itens.is_empty() {
                ui.add(Rotulo::apoio(
                    "Nenhum item ainda. Escolha um produto acima — o preço vem da tabela.",
                ));
            }
            let mut tirar: Option<usize> = None;
            for i in 0..estado.novo_itens.len() {
                let nome = estado.nome_produto(estado.novo_itens[i].produto);
                Painel::novo().plano().compacto().mostrar(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(Rotulo::interface(nome).quebravel());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(Botao::fantasma("Tirar").pequeno()).clicked() {
                                tirar = Some(i);
                            }
                        });
                    });
                    let l = &mut estado.novo_itens[i];
                    ui.columns(2, |c| {
                        c[0].add(Campo::novo("Quantidade", &mut l.quantidade).marcador("1"));
                        c[1].add(Campo::novo("Desconto %", &mut l.desconto).marcador("0"));
                    });
                });
                ui.add_space(Espaco::E4);
            }
            if let Some(i) = tirar {
                estado.novo_itens.remove(i);
            }

            if ops_tab.len() > 1 || ops_loc.len() > 1 {
                ui.add_space(Espaco::E12);
                ui.columns(2, |c| {
                    if ops_tab.len() > 1 {
                        SeletorOpcao::novo("Tabela de preço", &mut estado.novo_tabela)
                            .opcoes(ops_tab.clone())
                            .mostrar(&mut c[0]);
                    }
                    if ops_loc.len() > 1 {
                        SeletorOpcao::novo("Sair de qual local", &mut estado.novo_local)
                            .opcoes(ops_loc.clone())
                            .mostrar(&mut c[1]);
                    }
                });
            }
        },
        |ui, estado| {
            let tem_item = !estado.novo_itens.is_empty();
            if ui
                .add(Botao::primario("Criar e faturar à vista").habilitado(tem_item))
                .clicked()
                && tem_item
            {
                faturar = Some(true);
            }
            if ui.add(Botao::secundario("Salvar rascunho")).clicked() {
                faturar = Some(false);
            }
            if ui.add(Botao::fantasma("Cancelar")).clicked() {
                estado.dlg = Dlg::Fechado;
            }
        },
    );
    if let Some(a_vista) = faturar {
        criar_venda(ctx, motor, sessao, estado, a_vista);
    } else if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

/// Cria o pedido com os itens digitados e, se pedido, confirma e fatura à vista — tudo pelos
/// comandos de sempre, na ordem do domínio. Se algo no meio falhar, o pedido que já existe
/// abre na ficha para o usuário ver o que faltou (nada se perde).
fn criar_venda(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaVendas,
    a_vista: bool,
) {
    let Some(tabela) = estado.novo_tabela else {
        notificar(
            ctx,
            Notificacao::erro("Não há tabela de preço. Crie uma na aba \"Tabelas de preço\"."),
        );
        return;
    };
    // Valida tudo o que se digitou antes de gravar qualquer coisa.
    let mut itens = Vec::new();
    for l in &estado.novo_itens {
        let nome = estado.nome_produto(l.produto);
        let qtd = if l.quantidade.trim().is_empty() {
            "1"
        } else {
            l.quantidade.trim()
        };
        let Ok(quantidade) = qtd.parse() else {
            notificar(
                ctx,
                Notificacao::aviso(format!("Quantidade inválida em {nome}.")),
            );
            return;
        };
        let desc = if l.desconto.trim().is_empty() {
            Ok(Percentual::ZERO)
        } else {
            l.desconto.trim().parse::<Percentual>()
        };
        let Ok(desconto_percentual) = desc else {
            notificar(
                ctx,
                Notificacao::aviso(format!("Desconto inválido em {nome}.")),
            );
            return;
        };
        itens.push((l.produto, quantidade, desconto_percentual));
    }
    let r: PedidoCriado = match motor.executar(
        sessao,
        "vendas.criar_pedido.v1",
        &CriarPedido {
            // Sem cliente cadastrado é venda de balcão: o pedido não exige a pessoa.
            cliente: estado.novo_cliente.unwrap_or(Id::NULO),
            vendedor: sessao.usuario(),
            condicao_pagamento: Id::NULO,
            tabela_preco: tabela,
            local_expedicao: estado.novo_local.unwrap_or(Id::NULO),
        },
    ) {
        Ok(r) => r,
        Err(e) => {
            notificar(ctx, Notificacao::erro(e.mensagem));
            return;
        }
    };
    let mut aviso: Option<String> = None;
    for (produto, quantidade, desconto_percentual) in itens {
        if let Err(e) = motor.executar(
            sessao,
            "vendas.adicionar_item_pedido.v1",
            &AdicionarItemPedido {
                pedido: r.pedido,
                produto,
                variacao: None,
                quantidade,
                desconto_percentual,
            },
        ) {
            aviso = Some(format!("{}: {}", estado.nome_produto(produto), e.mensagem));
            break;
        }
    }
    if a_vista && aviso.is_none() {
        let passo = motor
            .executar(
                sessao,
                "vendas.confirmar_pedido.v1",
                &ConfirmarPedido { pedido: r.pedido },
            )
            .and_then(|_| {
                motor.executar(
                    sessao,
                    "vendas.faturar_pedido.v1",
                    &FaturarPedido {
                        pedido: r.pedido,
                        a_vista: true,
                    },
                )
            });
        if let Err(e) = passo {
            aviso = Some(e.mensagem);
        }
    }
    estado.novo_itens.clear();
    estado.carregar(motor, sessao);
    if let Some(i) = estado.pedidos.iter().position(|p| p.pedido == r.pedido) {
        estado.abrir_pedido(motor, sessao, i);
    } else {
        estado.dlg = Dlg::Fechado;
    }
    match aviso {
        Some(m) => notificar(
            ctx,
            Notificacao::aviso(format!("Pedido salvo como rascunho, mas parou aqui — {m}")),
        ),
        None if a_vista => notificar(ctx, Notificacao::sucesso("Venda faturada à vista")),
        None => notificar(ctx, Notificacao::sucesso("Rascunho salvo")),
    }
}

fn dialogo_ver(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaVendas,
    i: usize,
) {
    let Some(p) = estado.pedidos.get(i).cloned() else {
        estado.dlg = Dlg::Fechado;
        return;
    };
    let nome = estado.nome(p.cliente);

    let fechar = Dialogo::nova(format!("Pedido · {nome}"))
        .largura(680.0)
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                ui.columns(2, |c| {
                    dado(&mut c[0], "Data", &p.data.to_string());
                    dado(&mut c[1], "Estado", p.estado.rotulo());
                });
                ui.add_space(Espaco::E8);

                ui.add(Rotulo::titulo_secao("Itens"));
                ui.add_space(Espaco::E4);
                if estado.itens_ped.is_empty() {
                    ui.add(Rotulo::campo("Nenhum item ainda."));
                }
                for (n, it) in estado.itens_ped.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add(Rotulo::interface(format!(
                            "{} × {}",
                            it.quantidade,
                            estado.nome_produto(it.produto)
                        )));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add(ValorDinheiro::novo(it.total_item));
                            if let Some(m) = estado.margem.as_ref() {
                                if m.itens_abaixo_do_minimo.contains(&n) {
                                    ui.add(Etiqueta::atencao("margem baixa"));
                                }
                            }
                        });
                    });
                }
                if let Some(m) = &estado.margem {
                    ui.add_space(Espaco::E12);
                    let p = &m.painel;
                    PainelMargem::novo(
                        p.receita,
                        p.custo,
                        p.margem_bruta,
                        p.margem_liquida,
                        p.margem_liquida_pct,
                    )
                    .minimo(m.margem_minima)
                    .itens_sem_custo(p.itens_sem_custo)
                    .mostrar(ui);
                }

                if matches!(p.estado, EstadoPedido::Rascunho) {
                    ui.add_space(Espaco::E12);
                    let ops: Vec<(Id, String)> = estado
                        .produtos
                        .iter()
                        .map(|pr| (pr.produto, pr.nome.clone()))
                        .collect();
                    ui.columns(2, |c| {
                        SeletorOpcao::novo("Produto", &mut estado.item_produto)
                            .opcoes(ops.clone())
                            .placeholder("Buscar produto…")
                            .mostrar(&mut c[0]);
                        c[1].add(Campo::novo("Quantidade", &mut estado.item_qtd).marcador("1"));
                    });
                    ui.add_space(Espaco::E4);
                    if ui.add(Botao::secundario("+ Adicionar item")).clicked() {
                        adicionar_item(ui.ctx(), motor, sessao, estado, p.pedido);
                    }
                }

                ui.add_space(Espaco::E12);
                ui.add(Divisor::novo());
                ui.add_space(Espaco::E12);
                acoes(ui, motor, sessao, estado, &p);
            },
            |ui, estado| {
                if matches!(
                    p.estado,
                    EstadoPedido::Faturado | EstadoPedido::EmEntrega | EstadoPedido::Concluido
                ) {
                    nfe::botao_emitir(ui, motor, sessao, &mut estado.nfe, p.pedido);
                }
                if ui.add(Botao::secundario("Fechar")).clicked() {
                    estado.dlg = Dlg::Fechado;
                }
            },
        );
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

fn adicionar_item(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaVendas,
    pedido: Id,
) {
    let Some(produto) = estado.item_produto else {
        notificar(ctx, Notificacao::aviso("Escolha o produto."));
        return;
    };
    let Ok(quantidade) = estado.item_qtd.parse() else {
        notificar(ctx, Notificacao::aviso("Quantidade inválida."));
        return;
    };
    match motor.executar(
        sessao,
        "vendas.adicionar_item_pedido.v1",
        &AdicionarItemPedido {
            pedido,
            produto,
            variacao: None,
            quantidade,
            desconto_percentual: Percentual::ZERO,
        },
    ) {
        Ok(_) => {
            estado.item_produto = None;
            estado.item_qtd.clear();
            estado.recarregar_itens(motor, sessao, pedido);
            estado.carregar(motor, sessao);
            notificar(ctx, Notificacao::sucesso("Item adicionado"));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

fn acoes(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaVendas,
    p: &ItemPedido,
) {
    match p.estado {
        EstadoPedido::Rascunho => {
            ui.horizontal(|ui| {
                let tem_item = !estado.itens_ped.is_empty();
                if ui
                    .add(Botao::primario("Confirmar pedido").habilitado(tem_item))
                    .clicked()
                    && tem_item
                {
                    aplicar(
                        ui.ctx(),
                        motor,
                        sessao,
                        estado,
                        "vendas.confirmar_pedido.v1",
                        &ConfirmarPedido { pedido: p.pedido },
                        "Pedido confirmado",
                    );
                }
                if ui
                    .add(Botao::secundario("Confirmar e faturar à vista").habilitado(tem_item))
                    .clicked()
                    && tem_item
                {
                    let r = motor
                        .executar(
                            sessao,
                            "vendas.confirmar_pedido.v1",
                            &ConfirmarPedido { pedido: p.pedido },
                        )
                        .and_then(|_| {
                            motor.executar(
                                sessao,
                                "vendas.faturar_pedido.v1",
                                &FaturarPedido {
                                    pedido: p.pedido,
                                    a_vista: true,
                                },
                            )
                        });
                    match r {
                        Ok(_) => {
                            estado.dlg = Dlg::Fechado;
                            estado.carregar(motor, sessao);
                            notificar(ui.ctx(), Notificacao::sucesso("Venda faturada à vista"));
                        }
                        Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
                    }
                }
                if ui.add(Botao::destrutivo("Cancelar pedido")).clicked() {
                    estado.confirmar_cancelar = Some(p.pedido);
                }
            });
        }
        EstadoPedido::Confirmado => {
            ui.horizontal(|ui| {
                if ui.add(Botao::primario("Faturar à vista")).clicked() {
                    aplicar(
                        ui.ctx(),
                        motor,
                        sessao,
                        estado,
                        "vendas.faturar_pedido.v1",
                        &FaturarPedido {
                            pedido: p.pedido,
                            a_vista: true,
                        },
                        "Pedido faturado",
                    );
                }
                if ui.add(Botao::secundario("Faturar a prazo")).clicked() {
                    aplicar(
                        ui.ctx(),
                        motor,
                        sessao,
                        estado,
                        "vendas.faturar_pedido.v1",
                        &FaturarPedido {
                            pedido: p.pedido,
                            a_vista: false,
                        },
                        "Pedido faturado a prazo",
                    );
                }
                if ui.add(Botao::destrutivo("Cancelar")).clicked() {
                    aplicar(
                        ui.ctx(),
                        motor,
                        sessao,
                        estado,
                        "vendas.cancelar_pedido.v1",
                        &CancelarPedido { pedido: p.pedido },
                        "Pedido cancelado",
                    );
                }
            });
        }
        EstadoPedido::Faturado | EstadoPedido::EmEntrega | EstadoPedido::Concluido => {
            nfe::secao(ui, motor, sessao, &mut estado.nfe, p.pedido);
            ui.add_space(Espaco::E12);
            let itens = estado.itens_ped.clone();
            let nomes: std::collections::HashMap<Id, String> = itens
                .iter()
                .map(|i| (i.produto, estado.nome_produto(i.produto)))
                .collect();
            let nome = |id: Id| nomes.get(&id).cloned().unwrap_or_default();
            if devolucao::secao(
                ui,
                motor,
                sessao,
                &mut estado.devolucoes,
                p.pedido,
                &itens,
                &nome,
            ) {
                estado.carregar(motor, sessao);
            }
        }
        EstadoPedido::Cancelado => {
            ui.add(Rotulo::campo("Sem ações disponíveis neste estado."));
        }
    }
}

/// A aba das tabelas de preço: à esquerda as tabelas (e criar uma), à direita as regras da
/// escolhida — o mesmo mestre-detalhe das outras telas, em painéis.
fn corpo_tabelas(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaVendas) {
    let ops_prod: Vec<(Id, String)> = estado
        .produtos
        .iter()
        .map(|p| (p.produto, p.nome.clone()))
        .collect();
    ui.columns(2, |c| {
        Painel::novo()
            .titulo("Tabelas de preço")
            .ajuda("O preço de cada produto num pedido vem da tabela escolhida nele.")
            .mostrar(&mut c[0], |ui| {
                if estado.tabelas.is_empty() {
                    ui.add(Rotulo::apoio("Nenhuma tabela ainda."));
                }
                for t in estado.tabelas.clone() {
                    let sel = estado.tab_sel == Some(t.id);
                    if cardeal_ui::atoms::superficie_clicavel(
                        ui,
                        sel,
                        cardeal_ui::atoms::altura_navegacao(),
                        |ui| {
                            ui.add(Rotulo::interface(t.nome.clone()));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.add(Etiqueta::neutra(match t.tipo {
                                        TipoTabela::Venda => "venda",
                                        TipoTabela::Atacado => "atacado",
                                        TipoTabela::Promocional => "promocional",
                                    }));
                                },
                            );
                        },
                    )
                    .clicked()
                    {
                        estado.tab_sel = Some(t.id);
                        estado.carregar_regras(motor, sessao, t.id);
                    }
                }
                ui.add_space(Espaco::E12);
                ui.add(Campo::novo("Nova tabela", &mut estado.tab_nome).marcador("ex.: Balcão"));
                ui.add_space(Espaco::E8);
                if ui.add(Botao::secundario("Criar tabela")).clicked() {
                    criar_tabela(ui.ctx(), motor, sessao, estado);
                }
            });
        Painel::novo()
            .titulo("Regras de preço")
            .mostrar(&mut c[1], |ui| {
                let Some(tab) = estado.tab_sel else {
                    ui.add(Rotulo::apoio(
                        "Escolha uma tabela à esquerda para ver e criar as regras.",
                    ));
                    return;
                };
                let regras = estado.regras.clone();
                Grade::nova(vec![
                    ColunaGrade::nova("Produto"),
                    ColunaGrade::nova("Preço").largura(110.0).numero(),
                ])
                .id_salt("vendas-regras")
                .vazio("Nenhuma regra: os itens não terão preço sem isto.")
                .mostrar(ui, regras.len(), |i, row| {
                    let r = &regras[i];
                    let alvo = match r.alvo {
                        mod_vendas::AlvoRegra::Produto(p) => estado.nome_produto(p),
                        mod_vendas::AlvoRegra::Grupo(_) => "grupo".to_owned(),
                    };
                    row.col(|ui| {
                        ui.add(Rotulo::interface(alvo));
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::interface(r.preco.formatar_com_simbolo()));
                    });
                });
                ui.add_space(Espaco::E12);
                ui.columns(2, |c| {
                    SeletorOpcao::novo("Produto", &mut estado.regra_produto)
                        .opcoes(ops_prod.clone())
                        .mostrar(&mut c[0]);
                    c[1].add(Campo::novo("Preço", &mut estado.regra_preco).marcador("0,00"));
                });
                ui.add_space(Espaco::E8);
                if ui.add(Botao::secundario("+ Adicionar regra")).clicked() {
                    criar_regra(ui.ctx(), motor, sessao, estado, tab);
                }
            });
    });
}

fn criar_tabela(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaVendas,
) {
    if estado.tab_nome.trim().is_empty() {
        notificar(ctx, Notificacao::aviso("Dê um nome à tabela."));
        return;
    }
    let hoje = cardeal_kernel::Data::hoje(cardeal_kernel::Fuso::BRASILIA);
    match motor.executar(
        sessao,
        "vendas.criar_tabela_preco.v1",
        &CriarTabelaPreco {
            nome: estado.tab_nome.clone(),
            tipo: TipoTabela::Venda,
            vigente_de: hoje,
            vigente_ate: None,
        },
    ) {
        Ok(_) => {
            estado.tab_nome.clear();
            estado.carregar(motor, sessao);
            notificar(ctx, Notificacao::sucesso("Tabela de preço criada"));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

fn criar_regra(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaVendas,
    tabela: Id,
) {
    let Some(alvo_produto) = estado.regra_produto else {
        notificar(ctx, Notificacao::aviso("Escolha o produto da regra."));
        return;
    };
    let Ok(preco) = estado.regra_preco.parse() else {
        notificar(ctx, Notificacao::aviso("Preço inválido — use 0,00."));
        return;
    };
    match motor.executar(
        sessao,
        "vendas.criar_regra_preco.v1",
        &CriarRegraPreco {
            tabela_preco: tabela,
            alvo_produto: Some(alvo_produto),
            alvo_grupo: None,
            quantidade_minima: None,
            preco,
            periodo_de: None,
            periodo_ate: None,
        },
    ) {
        Ok(_) => {
            estado.regra_produto = None;
            estado.regra_preco.clear();
            estado.carregar_regras(motor, sessao, tabela);
            notificar(ctx, Notificacao::sucesso("Regra de preço adicionada"));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

fn aplicar<C: cardeal_modkit::Comando + serde::Serialize>(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaVendas,
    nome: &str,
    comando: &C,
    sucesso: &str,
) where
    C::Saida: serde::de::DeserializeOwned,
{
    match motor.executar(sessao, nome, comando) {
        Ok(_) => {
            estado.dlg = Dlg::Fechado;
            estado.carregar(motor, sessao);
            notificar(ctx, Notificacao::sucesso(sucesso.to_owned()));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

impl EstadoTelaVendas {
    /// A janela "Nova venda" já com dois produtos, para a captura da demonstração.
    #[cfg(feature = "demo")]
    pub(crate) fn preparar_demo_nova(&mut self, motor: &Motor, sessao: &Sessao) {
        self.carregar(motor, sessao);
        abrir_novo(self);
        for p in self.produtos.iter().take(2) {
            self.novo_itens.push(LinhaNova {
                produto: p.produto,
                quantidade: "2".to_owned(),
                desconto: String::new(),
            });
        }
    }
}

/// O pedido de exemplo dos testes e da demonstração (`CARDEAL_DEMO=vendas-nfe`).
#[cfg(any(test, feature = "demo"))]
pub(crate) mod exemplo {
    use super::*;
    use cardeal_kernel::{Preco, Quantidade};
    use mod_clientes::{CriarPessoa, PessoaCadastrada, TipoPessoa};
    use mod_estoque::{
        CriarGrupoProduto, CriarLocal, CriarProduto, CriarUnidade, GrupoProdutoCriado, LocalCriado,
        ProdutoCriado, RegistrarEntrada, TipoLocal, UnidadeCriada,
    };
    use mod_vendas::TabelaPrecoCriada;

    /// Um pedido do administrador com 2 cabos a R$ 100 (custo R$ 30), em rascunho. Devolve
    /// o pedido e o produto.
    pub(crate) fn pedido_com_item(m: &Motor, s: &Sessao) -> (Id, Id) {
        let cliente: PessoaCadastrada = m
            .executar(
                s,
                "clientes.criar_pessoa.v1",
                &CriarPessoa {
                    tipo: TipoPessoa::Fisica,
                    nome: "Cliente".into(),
                    nome_fantasia: None,
                    papel_inicial: Papel::Cliente,
                    documento_tipo: None,
                    documento_numero: None,
                    data_nascimento: None,
                    endereco: None,
                    contato: None,
                },
            )
            .expect("cliente");
        let g: GrupoProdutoCriado = m
            .executar(
                s,
                "estoque.criar_grupo_produto.v1",
                &CriarGrupoProduto {
                    codigo: "G".into(),
                    nome: "Geral".into(),
                    pai: None,
                },
            )
            .expect("grupo");
        let u: UnidadeCriada = m
            .executar(
                s,
                "estoque.criar_unidade.v1",
                &CriarUnidade {
                    sigla: "PC".into(),
                    nome: "Peça".into(),
                    fracionavel: false,
                },
            )
            .expect("unidade");
        let p: ProdutoCriado = m
            .executar(
                s,
                "estoque.criar_produto.v1",
                &CriarProduto {
                    grupo_produto: g.grupo_produto,
                    nome: "Cabo".into(),
                    ncm: "85444200".into(),
                    unidade_padrao: u.unidade,
                    codigo_barras: None,
                    detalhes_tecnicos: None,
                },
            )
            .expect("produto");
        let l: LocalCriado = m
            .executar(
                s,
                "estoque.criar_local.v1",
                &CriarLocal {
                    nome: "Loja".into(),
                    tipo: TipoLocal::Deposito,
                },
            )
            .expect("local");
        let _: mod_estoque::EntradaRegistrada = m
            .executar(
                s,
                "estoque.registrar_entrada.v1",
                &RegistrarEntrada {
                    produto: p.produto,
                    local: l.local,
                    quantidade: Quantidade::unidades(10),
                    custo_unitario: Preco::reais(30),
                },
            )
            .expect("entrada");
        let tabela: TabelaPrecoCriada = m
            .executar(
                s,
                "vendas.criar_tabela_preco.v1",
                &CriarTabelaPreco {
                    nome: "Balcão".into(),
                    tipo: TipoTabela::Venda,
                    vigente_de: cardeal_kernel::Data::hoje(Fuso::BRASILIA).mais_dias(-1),
                    vigente_ate: None,
                },
            )
            .expect("tabela");
        let _: mod_vendas::RegraPrecoCriada = m
            .executar(
                s,
                "vendas.criar_regra_preco.v1",
                &CriarRegraPreco {
                    tabela_preco: tabela.tabela_preco,
                    alvo_produto: Some(p.produto),
                    alvo_grupo: None,
                    quantidade_minima: None,
                    preco: Preco::reais(100),
                    periodo_de: None,
                    periodo_ate: None,
                },
            )
            .expect("regra");
        let ped: PedidoCriado = m
            .executar(
                s,
                "vendas.criar_pedido.v1",
                &CriarPedido {
                    cliente: cliente.pessoa,
                    vendedor: s.usuario(),
                    condicao_pagamento: Id::novo(),
                    tabela_preco: tabela.tabela_preco,
                    local_expedicao: l.local,
                },
            )
            .expect("pedido");
        let _: mod_vendas::ItemFoiAdicionado = m
            .executar(
                s,
                "vendas.adicionar_item_pedido.v1",
                &AdicionarItemPedido {
                    pedido: ped.pedido,
                    produto: p.produto,
                    variacao: None,
                    quantidade: Quantidade::unidades(2),
                    desconto_percentual: Percentual::ZERO,
                },
            )
            .expect("item");

        (ped.pedido, p.produto)
    }

    /// Um pedido faturado, uma transportadora no cadastro e o pedido aberto na seção NF-e.
    #[cfg(feature = "demo")]
    pub(crate) fn preparar_demo_nfe(estado: &mut EstadoTelaVendas, m: &Motor, s: &Sessao) {
        let (pedido, _) = pedido_com_item(m, s);
        let tr: Result<PessoaCadastrada, _> = m.executar(
            s,
            "clientes.criar_pessoa.v1",
            &CriarPessoa {
                tipo: TipoPessoa::Juridica,
                nome: "Transportes Exemplo Ltda".into(),
                nome_fantasia: None,
                papel_inicial: Papel::Transportadora,
                documento_tipo: Some(mod_clientes::TipoDocumento::Cnpj),
                documento_numero: Some("11.444.777/0001-61".into()),
                data_nascimento: None,
                endereco: None,
                contato: None,
            },
        );
        let _ = m.executar(s, "vendas.confirmar_pedido.v1", &ConfirmarPedido { pedido });
        let _: Result<mod_vendas::PedidoFoiFaturado, _> = m.executar(
            s,
            "vendas.faturar_pedido.v1",
            &FaturarPedido {
                pedido,
                a_vista: true,
            },
        );
        // FOB com a transportadora e os volumes, como a Ecora preenche.
        let _ = m.executar(
            s,
            "fiscal.definir_transporte_do_pedido.v1",
            &mod_fiscal::DefinirTransporteDoPedido {
                pedido,
                transporte: mod_fiscal::TransporteDaNota {
                    modalidade: cardeal_fiscal::ModalidadeFrete::PorContaDoDestinatario,
                    transportadora: tr.ok().map(|t| t.pessoa),
                    volumes: vec![cardeal_fiscal::Volume {
                        quantidade: 12,
                        especie: "CAIXA".into(),
                        marca: Some("ECORA".into()),
                        numeracao: Some("1 a 12".into()),
                        peso_liquido: Quantidade::de_str("48,5").ok(),
                        peso_bruto: Quantidade::de_str("52,75").ok(),
                    }],
                },
            },
        );
        estado.carregar(m, s);
        if let Some(i) = estado.pedidos.iter().position(|p| p.pedido == pedido) {
            estado.abrir_pedido(m, s, i);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::exemplo::pedido_com_item;
    use super::*;
    use crate::testes_comum::motor_de_teste;
    use cardeal_kernel::{Dinheiro, Quantidade};

    fn desenhar(m: &Motor, s: &Sessao, estado: &mut EstadoTelaVendas) {
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| mostrar(ui, m, s, estado));
            });
        }
    }

    /// A lista no padrão da OS: o rascunho aparece em "Em aberto" e não em "Faturados"; a busca
    /// filtra pelo cliente; cada aba desenha.
    #[test]
    fn lista_de_pedidos_separa_por_aba_e_busca_pelo_cliente() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let mut estado = EstadoTelaVendas::default();
        estado.carregar(m, s);
        desenhar(m, s, &mut estado);
        pedido_com_item(m, s);
        estado.carregar(m, s);
        let p = estado.pedidos[0].clone();
        assert!(VisaoPedidos::EmAberto.mostra(p.estado));
        assert!(!VisaoPedidos::Faturados.mostra(p.estado));
        assert_eq!(estado_etiqueta(EstadoPedido::Confirmado).1, Tom::Atencao);
        for visao in [
            VisaoPedidos::EmAberto,
            VisaoPedidos::Faturados,
            VisaoPedidos::Cancelados,
            VisaoPedidos::Todos,
        ] {
            estado.visao = visao;
            desenhar(m, s, &mut estado);
        }
        estado.visao = VisaoPedidos::EmAberto;
        estado.busca = "client".into();
        desenhar(m, s, &mut estado);
        estado.busca = "ninguem".into();
        desenhar(m, s, &mut estado);
        assert!(matches!(estado.dlg, Dlg::Fechado));
    }

    #[test]
    fn venda_de_balcao_sem_cliente_nasce_e_fatura_a_vista_numa_janela_so() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let (_pedido, produto) = pedido_com_item(m, s);

        let mut estado = EstadoTelaVendas::default();
        estado.carregar(m, s);
        abrir_novo(&mut estado);
        // Sem cliente: é consumidor final.
        assert!(estado.novo_cliente.is_none());
        estado.novo_itens.push(LinhaNova {
            produto,
            quantidade: "3".to_owned(),
            desconto: String::new(),
        });
        criar_venda(&egui::Context::default(), m, s, &mut estado, true);

        let nova = estado
            .pedidos
            .iter()
            .find(|p| p.cliente == Id::NULO)
            .expect("o pedido sem cliente existe");
        assert_eq!(nova.estado, EstadoPedido::Faturado);
        assert_eq!(nova.total, Dinheiro::reais(300));
        assert!(estado.novo_itens.is_empty());
    }

    #[test]
    fn venda_com_quantidade_invalida_nao_grava_nada() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let (_pedido, produto) = pedido_com_item(m, s);
        let mut estado = EstadoTelaVendas::default();
        estado.carregar(m, s);
        let antes = estado.pedidos.len();
        abrir_novo(&mut estado);
        estado.novo_itens.push(LinhaNova {
            produto,
            quantidade: "abc".to_owned(),
            desconto: String::new(),
        });
        criar_venda(&egui::Context::default(), m, s, &mut estado, false);
        estado.carregar(m, s);
        assert_eq!(estado.pedidos.len(), antes);
    }

    #[test]
    fn abrir_pedido_traz_o_painel_de_margem_com_custo_e_lucro() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        pedido_com_item(m, s);

        let mut estado = EstadoTelaVendas::default();
        estado.carregar(m, s);
        estado.abrir_pedido(m, s, 0);
        let margem = estado.margem.expect("o administrador vê a margem");
        assert_eq!(margem.painel.receita, Dinheiro::reais(200));
        assert_eq!(margem.painel.custo, Dinheiro::reais(60));
        assert!(margem.painel.margem_liquida.e_positivo());
    }

    #[test]
    fn comissoes_do_mes_previa_apura_e_paga_o_vendedor() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let (pedido, produto) = pedido_com_item(m, s);
        let (): () = m
            .executar(
                s,
                "estoque.definir_comissao_do_produto.v1",
                &mod_estoque::DefinirComissaoDoProduto {
                    produto,
                    comissao: Some(Percentual::pontos(5)),
                },
            )
            .expect("comissão do produto");
        let (): () = m
            .executar(s, "vendas.confirmar_pedido.v1", &ConfirmarPedido { pedido })
            .expect("confirmar");
        let _: mod_vendas::PedidoFoiFaturado = m
            .executar(
                s,
                "vendas.faturar_pedido.v1",
                &FaturarPedido {
                    pedido,
                    a_vista: true,
                },
            )
            .expect("faturar");

        let mut estado = EstadoTelaVendas::default();
        estado.comissoes.carregar(m, s);
        let r = estado.comissoes.resumo[0];
        assert_eq!(r.vendedor, s.usuario());
        assert_eq!(r.a_apurar, Dinheiro::reais(10)); // 200 × 5%

        let apuradas = comissoes::apurar(m, s, &mut estado.comissoes).expect("apurar");
        assert_eq!((apuradas.pedidos, apuradas.valor), (1, Dinheiro::reais(10)));
        assert_eq!(estado.comissoes.resumo[0].a_pagar, Dinheiro::reais(10));

        // Pagar sugere o caixa e hoje.
        estado.comissoes.abrir_pagamento(s.usuario());
        assert!(estado.comissoes.conta.is_some());
        let pago = comissoes::pagar(m, s, &mut estado.comissoes).expect("pagar");
        assert_eq!(pago.valor, Dinheiro::reais(10));
        assert_eq!(estado.comissoes.resumo[0].pago, Dinheiro::reais(10));
        assert!(estado.comissoes.pagar.is_none());

        // A aba desenha (com o formulário de pagamento aberto também).
        estado.comissoes.abrir_pagamento(s.usuario());
        estado.aba = AbaVendas::Comissoes;
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| mostrar(ui, m, s, &mut estado));
            });
        }
    }

    #[test]
    fn pedido_faturado_volta_pela_devolucao_e_desenha_a_secao() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let (pedido, _) = pedido_com_item(m, s);
        let (): () = m
            .executar(s, "vendas.confirmar_pedido.v1", &ConfirmarPedido { pedido })
            .expect("confirmar");
        let _: mod_vendas::PedidoFoiFaturado = m
            .executar(
                s,
                "vendas.faturar_pedido.v1",
                &FaturarPedido {
                    pedido,
                    a_vista: true,
                },
            )
            .expect("faturar");
        let mut estado = EstadoTelaVendas::default();
        estado.carregar(m, s);
        estado.abrir_pedido(m, s, 0);
        let item = estado.itens_ped[0].id;
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        let quadro = |estado: &mut EstadoTelaVendas| {
            for _ in 0..2 {
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| mostrar(ui, m, s, estado));
                });
            }
        };
        quadro(&mut estado);

        // Pedida, aprovada e concluída: à vista, o dinheiro volta pelo caixa.
        let d: mod_vendas::Devolucao = m
            .executar(
                s,
                "vendas.solicitar_devolucao.v1",
                &mod_vendas::SolicitarDevolucao {
                    pedido,
                    itens: vec![(item, Quantidade::unidades(1))],
                    motivo: "Cliente desistiu da compra".into(),
                },
            )
            .expect("pedir");
        quadro(&mut estado);
        let _: mod_vendas::Devolucao = m
            .executar(
                s,
                "vendas.aprovar_devolucao.v1",
                &mod_vendas::AprovarDevolucao { devolucao: d.id },
            )
            .expect("aprovar");
        let feita: mod_vendas::DevolucaoFoiConcluida = m
            .executar(
                s,
                "vendas.concluir_devolucao.v1",
                &mod_vendas::ConcluirDevolucao { devolucao: d.id },
            )
            .expect("concluir");
        assert_eq!(feita.reembolsado, Dinheiro::reais(100));
        assert!(devolucao::resultado(&feita).contains("pelo caixa"));
        // Sem NF-e de venda, a de entrada nasce rejeitada, com o porquê.
        let doc: mod_fiscal::DocumentoResumo = m
            .executar(
                s,
                "fiscal.emitir_nfe_da_devolucao_de_venda.v1",
                &mod_fiscal::devolucao_venda::EmitirNfeDaDevolucaoDeVenda { devolucao: d.id },
            )
            .expect("cria a NF-e");
        assert_eq!(doc.estado, mod_fiscal::EstadoDocumento::Rejeitada);
        assert!(doc.motivo.unwrap().contains("não saiu em NF-e autorizada"));
        estado.carregar(m, s);
        estado.abrir_pedido(m, s, 0);
        quadro(&mut estado);
    }
}
