//! A aba "Preços": os parâmetros de formação de preço da empresa (regime, custo operacional,
//! comissão, taxas, margens) e, produto a produto, o preço sugerido pelo markup divisor — com
//! de onde veio cada percentual e o preço de empate abaixo do qual a venda dá prejuízo.

use super::precos_historico::abrir_historico;
use super::*;
use cardeal_kernel::{Dinheiro, Percentual};
use cardeal_ui::atoms::ValorDinheiro;
use cardeal_ui::molecules::Abas;
use mod_estoque::precificacao::{
    AnexoSimples, ArredondamentoDePreco, OrigemDaCarga, RegimeImposto,
};
use mod_estoque::{
    CustoDeReferencia, DefinirParametrosPreco, OrigemComissao, OrigemMargem, ParametrosDePreco,
    ParametrosPreco, PrecosSugeridosDoGrupo, SugestaoDePreco,
};
use mod_vendas::{
    AplicarPrecosSugeridos, PrecosAplicados, TabelaPreco, TabelasDePreco, TipoTabela,
};

/// Regime em edição (sem os dados que dependem dele).
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Regime {
    Mei,
    #[default]
    Simples,
    Manual,
}

/// O estado da aba.
#[derive(Default)]
pub(super) struct EstadoPrecos {
    parametros: Option<ParametrosPreco>,
    pub(super) sugestoes: Vec<SugestaoDePreco>,
    grupo: Option<Id>,
    busca: String,
    ordenacao: Ordenacao,
    // Diálogo "aplicar à tabela de preço".
    tabelas: Vec<TabelaPreco>,
    pub(super) tabela: Option<Id>,
    pub(super) arredondamento: ArredondamentoDePreco,
    // Formulário de parâmetros.
    regime: Regime,
    anexo: u8,
    imposto_manual: String,
    opex: String,
    opex_derivado: bool,
    pub(super) comissao: String,
    taxa: String,
    margem_padrao: String,
    margem_minima: String,
    obrigatorio: bool,
    pub(super) custo_ref: CustoDeReferencia,
    pub(super) def: super::precos_defasados::EstadoDefasados,
    /// Histórico de compras do produto aberto no diálogo (nome e dados).
    pub(super) historico: Option<(String, mod_estoque::historico_compras::ResumoDeCompras)>,
    /// A conta do preço sugerido do produto clicado (para onde vai cada real).
    pub(super) conta: Option<cardeal_tributos::PrecoResolvido>,
}

const ANEXOS: [AnexoSimples; 5] = [
    AnexoSimples::I,
    AnexoSimples::II,
    AnexoSimples::III,
    AnexoSimples::IV,
    AnexoSimples::V,
];

fn pct(p: Percentual) -> String {
    p.formatar(2)
}

impl EstadoPrecos {
    pub(super) fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        if let Ok(p) = motor.consultar(sessao, "estoque.parametros_de_preco.v1", &ParametrosDePreco)
        {
            self.preencher(&p);
            self.parametros = Some(p);
        }
        if let Ok(s) = motor.consultar(
            sessao,
            "estoque.precos_sugeridos_do_grupo.v1",
            &PrecosSugeridosDoGrupo { grupo: self.grupo },
        ) {
            self.sugestoes = s;
        }
        self.carregar_tabelas(motor, sessao);
        self.def.carregar(motor, sessao);
    }

    fn preencher(&mut self, p: &ParametrosPreco) {
        match p.regime {
            RegimeImposto::Mei => self.regime = Regime::Mei,
            RegimeImposto::Simples(a) => {
                self.regime = Regime::Simples;
                self.anexo = ANEXOS.iter().position(|x| *x == a).unwrap_or(0) as u8;
            }
            RegimeImposto::Manual(v) => {
                self.regime = Regime::Manual;
                self.imposto_manual = pct(v);
            }
        }
        self.opex = pct(p.custo_operacional);
        self.opex_derivado = p.custo_operacional_derivado;
        self.comissao = pct(p.comissao);
        self.taxa = pct(p.taxa_pagamento);
        self.margem_padrao = p.margem_padrao.map(pct).unwrap_or_default();
        self.margem_minima = pct(p.margem_minima);
        self.obrigatorio = p.preco_obrigatorio;
        self.custo_ref = p.custo_referencia;
    }

    /// Monta os parâmetros do formulário; erro com o nome do campo ruim.
    pub(super) fn montar(&self) -> Result<ParametrosPreco, String> {
        let le = |nome: &str, t: &str| -> Result<Percentual, String> {
            let t = t.trim();
            if t.is_empty() {
                return Ok(Percentual::ZERO);
            }
            Percentual::de_str(t).map_err(|_| format!("{nome}: digite um número, como 12,5"))
        };
        let regime = match self.regime {
            Regime::Mei => RegimeImposto::Mei,
            Regime::Simples => {
                RegimeImposto::Simples(ANEXOS[usize::from(self.anexo).min(ANEXOS.len() - 1)])
            }
            Regime::Manual => {
                RegimeImposto::Manual(le("Imposto sobre a venda", &self.imposto_manual)?)
            }
        };
        Ok(ParametrosPreco {
            regime,
            custo_operacional: le("Custo operacional", &self.opex)?,
            custo_operacional_derivado: self.opex_derivado,
            comissao: le("Comissão", &self.comissao)?,
            taxa_pagamento: le("Taxa de pagamento", &self.taxa)?,
            margem_padrao: if self.margem_padrao.trim().is_empty() {
                None
            } else {
                Some(le("Margem padrão", &self.margem_padrao)?)
            },
            margem_minima: le("Margem mínima", &self.margem_minima)?,
            preco_obrigatorio: self.obrigatorio,
            custo_referencia: self.custo_ref,
        })
    }

    /// As tabelas de venda/atacado (a promocional exige período e não recebe preço sugerido).
    fn carregar_tabelas(&mut self, motor: &Motor, sessao: &Sessao) {
        if let Ok(t) = motor.consultar(sessao, "vendas.tabelas_de_preco.v1", &TabelasDePreco) {
            self.tabelas = t
                .into_iter()
                .filter(|t| t.tipo != TipoTabela::Promocional)
                .collect();
        }
        if self
            .tabela
            .is_none_or(|id| !self.tabelas.iter().any(|t| t.id == id))
        {
            self.tabela = self.tabelas.first().map(|t| t.id);
        }
        self.def.tabelas = self
            .tabelas
            .iter()
            .map(|t| (t.id, t.nome.clone()))
            .collect();
    }

    pub(super) fn abrir_aplicar(&mut self, motor: &Motor, sessao: &Sessao) {
        self.carregar_tabelas(motor, sessao);
    }

    /// As sugestões que a lista mostra: a busca (sem acento, palavra por palavra) e a ordem do
    /// cabeçalho. O "Aplicar à tabela de preço" leva estas mesmas.
    fn filtradas(&self) -> Vec<&SugestaoDePreco> {
        let termo = self.busca.trim();
        let linhas = self.sugestoes.iter().filter(|s| {
            termo.is_empty() || cardeal_kernel::texto::casa_por_palavras(&s.nome, termo)
        });
        let Some((coluna, direcao)) = self.ordenacao.atual() else {
            return linhas.collect();
        };
        let mut com_chave: Vec<(ChaveDeOrdem, &SugestaoDePreco)> =
            linhas.map(|s| (ChaveDeOrdem::de(s), s)).collect();
        com_chave.sort_by(|(a, _), (b, _)| {
            let ordem = a.comparar(b, coluna);
            match direcao {
                Direcao::Ascendente => ordem,
                Direcao::Descendente => ordem.reverse(),
            }
        });
        com_chave.into_iter().map(|(_, s)| s).collect()
    }
}

/// O que a ordem do cabeçalho compara numa sugestão, coluna a coluna (Produto, Custo, Margem,
/// Imposto, Comissão, Preço mínimo, Preço sugerido, Situação).
struct ChaveDeOrdem {
    /// Sem acento e em minúsculas: "Óleo" não vai para o fim.
    nome: String,
    custo: Option<Dinheiro>,
    margem: Option<Percentual>,
    imposto: Percentual,
    comissao: Percentual,
    minimo: Option<Dinheiro>,
    sugerido: Option<Dinheiro>,
    falta_dado: bool,
}

impl ChaveDeOrdem {
    fn de(s: &SugestaoDePreco) -> Self {
        Self {
            nome: cardeal_kernel::texto::sem_acentos(&s.nome).to_lowercase(),
            custo: s.custo,
            margem: s.margem,
            imposto: s.imposto,
            comissao: s.comissao,
            minimo: s.minimo.map(|m| m.preco),
            sugerido: s.sugerido.map(|m| m.preco),
            falta_dado: s.problema.is_some(),
        }
    }

    fn comparar(&self, outra: &Self, coluna: usize) -> std::cmp::Ordering {
        match coluna {
            0 => self.nome.cmp(&outra.nome),
            1 => sem_valor_no_fim(self.custo, outra.custo),
            2 => sem_valor_no_fim(self.margem, outra.margem),
            3 => self.imposto.cmp(&outra.imposto),
            4 => self.comissao.cmp(&outra.comissao),
            5 => sem_valor_no_fim(self.minimo, outra.minimo),
            6 => sem_valor_no_fim(self.sugerido, outra.sugerido),
            // "falta dado" primeiro: é o que pede trabalho.
            7 => outra.falta_dado.cmp(&self.falta_dado),
            _ => std::cmp::Ordering::Equal,
        }
    }
}

/// Na ordem crescente, o que não tem valor ("—") vai para o fim.
fn sem_valor_no_fim<T: Ord>(a: Option<T>, b: Option<T>) -> std::cmp::Ordering {
    match (a, b) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

pub(super) fn aba(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    resumo(ui, &estado.prc);
    ui.add_space(Espaco::E16);
    super::a_conferir::secao(ui, motor, sessao, estado);
    ui.add_space(Espaco::E8);
    SecaoExpansivel::nova("Parâmetros de preço da empresa").mostrar(ui, |ui| {
        parametros(ui, motor, sessao, estado);
    });
    ui.add_space(Espaco::E16);
    tabela(ui, motor, sessao, estado);
    ui.add_space(Espaco::E24);
    super::precos_defasados::secao(ui, motor, sessao, estado);
}

fn resumo(ui: &mut egui::Ui, e: &EstadoPrecos) {
    let Some(s) = e.sugestoes.first() else {
        return;
    };
    let tom = if s.custo_operacional_derivado {
        Tom::Positivo
    } else {
        Tom::Neutro
    };
    FaixaKpi::nova(vec![
        CartaoKpi::novo("Faturamento (12 meses)", s.rbt12).tom(Tom::Neutro),
        CartaoKpi::contagem(
            "Custo operacional",
            format!("{}%", pct(s.custo_operacional)),
        )
        .tom(tom)
        .variacao(if s.custo_operacional_derivado {
            "calculado pelo financeiro"
        } else {
            "informado por você"
        }),
        CartaoKpi::contagem("Imposto sobre a venda", format!("{}%", pct(s.imposto)))
            .tom(Tom::Atencao)
            .variacao("do primeiro produto da lista"),
    ])
    .mostrar(ui);
}

fn parametros(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaEstoque) {
    let e = &mut estado.prc;
    ui.add(Rotulo::apoio(
        "O preço sugerido é: custo ÷ (100% − custo operacional − margem − imposto − comissão − taxas). \
         Alterar estes parâmetros exige permissão de perfil tributário.",
    ));
    ui.add_space(Espaco::E8);
    ui.add(Rotulo::campo("Regime tributário"));
    if let Some(r) = Abas::nova(&[
        (Regime::Mei, "MEI"),
        (Regime::Simples, "Simples Nacional"),
        (Regime::Manual, "Percentual informado"),
    ])
    .selecionada(e.regime)
    .id_salt("prc-regime")
    .mostrar(ui)
    {
        e.regime = r;
    }
    ui.add_space(Espaco::E8);
    match e.regime {
        Regime::Mei => {
            ui.add(Rotulo::apoio(
                "O MEI paga um valor fixo (DAS): nenhum percentual entra no preço. Lance o DAS \
                 como despesa para ele compor o custo operacional.",
            ));
        }
        Regime::Simples => {
            ui.add(Rotulo::campo("Anexo"));
            let ids: Vec<(u8, &str)> = vec![
                (0, "I · Comércio"),
                (1, "II · Indústria"),
                (2, "III · Serviços"),
                (3, "IV · Serviços"),
                (4, "V · Serviços"),
            ];
            if let Some(a) = Abas::nova(&ids)
                .selecionada(e.anexo)
                .id_salt("prc-anexo")
                .mostrar(ui)
            {
                e.anexo = a;
            }
            ui.add(Rotulo::apoio(
                "A alíquota efetiva sai do faturamento dos últimos 12 meses lido do financeiro. \
                 Acima de R$ 3,6 milhões o ICMS/ISS deixa o DAS: use \"Percentual informado\".",
            ));
        }
        Regime::Manual => {
            ui.add(
                Campo::novo("Imposto sobre a venda (%)", &mut e.imposto_manual)
                    .marcador("ICMS + PIS + COFINS (+ ISS), ex.: 18"),
            );
        }
    }
    ui.add_space(Espaco::E12);
    ui.columns(3, |c| {
        c[0].add(Campo::novo("Custo operacional (%)", &mut e.opex));
        c[1].add(Campo::novo("Comissão padrão (%)", &mut e.comissao));
        c[2].add(Campo::novo("Taxa de cartão/PIX (%)", &mut e.taxa));
    });
    ui.add_space(Espaco::E8);
    ui.add(cardeal_ui::atoms::Caixa::nova(
        &mut e.opex_derivado,
        "Calcular o custo operacional pelo financeiro (despesas ÷ faturamento dos últimos 12 meses)",
    ));
    ui.add_space(Espaco::E8);
    ui.columns(2, |c| {
        c[0].add(
            Campo::novo("Margem padrão (%)", &mut e.margem_padrao)
                .marcador("para o que não tem margem própria"),
        );
        c[1].add(Campo::novo("Margem mínima (%)", &mut e.margem_minima));
    });
    ui.add_space(Espaco::E8);
    ui.add(Rotulo::campo("Custo usado no preço"));
    if let Some(c) = Abas::nova(&[
        (CustoDeReferencia::CustoMedio, "Custo médio"),
        (CustoDeReferencia::UltimaCompra, "Última compra"),
        (CustoDeReferencia::MaiorDosDois, "O maior dos dois"),
    ])
    .selecionada(e.custo_ref)
    .id_salt("prc-custo-ref")
    .mostrar(ui)
    {
        e.custo_ref = c;
    }
    ui.add(Rotulo::apoio(
        "Sem compra registrada, o preço usa o custo médio. \"O maior dos dois\" protege a margem \
         quando o fornecedor reajusta.",
    ));
    ui.add_space(Espaco::E8);
    ui.add(cardeal_ui::atoms::Caixa::nova(
        &mut e.obrigatorio,
        "O preço sugerido é obrigatório no PDV (desligado, ele só orienta)",
    ));
    ui.add_space(Espaco::E12);
    if ui.add(Botao::primario("Salvar parâmetros")).clicked() {
        match e.montar() {
            Ok(p) => match motor.executar(
                sessao,
                "estoque.definir_parametros_preco.v1",
                &DefinirParametrosPreco { parametros: p },
            ) {
                Ok(()) => {
                    estado.prc.carregar(motor, sessao);
                    notificar(ui.ctx(), Notificacao::sucesso("Parâmetros salvos"));
                }
                Err(err) => notificar(ui.ctx(), Notificacao::erro(err.mensagem)),
            },
            Err(m) => notificar(ui.ctx(), Notificacao::erro(m)),
        }
    }
}

fn tabela(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaEstoque) {
    let mut recarregar = false;
    let mut abrir_aplicar = false;
    let nos = estado.est.nos_arvore();
    BarraFiltros::nova(&mut estado.prc.busca)
        .marcador("Buscar produto")
        .filtro(|ui| {
            let antes = estado.prc.grupo;
            SeletorEmArvore::novo(
                "Grupo",
                &mut estado.prc.grupo,
                &nos,
                &mut estado.est.sel_filtro_precos,
            )
            .marcador("Todos os grupos")
            .opcao_vazia("Todos os grupos")
            .sem_rotulo()
            .mostrar(ui);
            if antes != estado.prc.grupo {
                recarregar = true;
            }
        })
        .acao(|ui| {
            if ui
                .add(Botao::secundario("Aplicar à tabela de preço…"))
                .clicked()
            {
                abrir_aplicar = true;
            }
        })
        .mostrar(ui);
    if abrir_aplicar {
        estado.prc.abrir_aplicar(motor, sessao);
        estado.dlg = Dlg::AplicarPrecos;
    }
    if recarregar {
        estado.prc.carregar(motor, sessao);
    }
    ui.add_space(Espaco::E8);

    let linhas = estado.prc.filtradas();
    let resposta = Grade::nova(vec![
        // Produto leva o que sobra; as outras cabem em 1280 sem cortar (a origem de margem,
        // imposto e comissão e o motivo da situação vão para a dica do mouse).
        ColunaGrade::nova("Produto"),
        ColunaGrade::nova("Custo").largura(100.0).numero(),
        ColunaGrade::nova("Margem").largura(90.0),
        ColunaGrade::nova("Imposto").largura(90.0),
        ColunaGrade::nova("Comissão").largura(90.0),
        ColunaGrade::nova("Preço mínimo").largura(115.0).numero(),
        ColunaGrade::nova("Preço sugerido").largura(125.0).numero(),
        ColunaGrade::nova("Situação").largura(110.0),
    ])
    .id_salt("precos-sugeridos")
    .selecionavel(None)
    .ordenacao(estado.prc.ordenacao.atual())
    .vazio("Nenhum produto neste recorte.")
    .mostrar(ui, linhas.len(), |i, row| {
        let s = linhas[i];
        row.col(|ui| {
            ui.add(Rotulo::interface(s.nome.clone()));
        });
        row.col(|ui| celula(ui, s.custo));
        row.col(|ui| match (&s.margem, &s.origem_margem) {
            (Some(m), origem) => {
                let de = match origem {
                    OrigemMargem::Produto => "do produto".to_owned(),
                    OrigemMargem::Grupo(g) => format!("de {g}"),
                    OrigemMargem::Padrao => "padrão".to_owned(),
                    OrigemMargem::Nenhuma => String::new(),
                };
                ui.add(Rotulo::interface(format!("{}%", pct(*m))))
                    .on_hover_text(format!("Margem {de}"));
            }
            _ => {
                ui.add(Etiqueta::atencao("sem margem"));
            }
        });
        row.col(|ui| {
            let mut dica = String::from("Imposto sobre a venda");
            if let Some(r) = &s.resolvido {
                dica.push_str(&format!(
                    ": {} por unidade",
                    r.imposto.formatar_com_simbolo()
                ));
            }
            if s.imposto_origem == OrigemDaCarga::PerfilFiscalDoProduto {
                dica.push_str(" (do perfil fiscal do produto)");
            }
            ui.add(Rotulo::interface(format!("{}%", pct(s.imposto))))
                .on_hover_text(dica);
        });
        row.col(|ui| {
            let de = match &s.origem_comissao {
                OrigemComissao::Produto => "do produto".to_owned(),
                OrigemComissao::Grupo(g) => format!("de {g}"),
                OrigemComissao::Padrao => "padrão".to_owned(),
            };
            ui.add(Rotulo::interface(format!("{}%", pct(s.comissao))))
                .on_hover_text(format!("Comissão {de}"));
        });
        row.col(|ui| celula(ui, s.minimo.map(|m| m.preco)));
        row.col(|ui| celula(ui, s.sugerido.map(|m| m.preco)));
        row.col(|ui| match &s.problema {
            Some(p) => {
                ui.add(Etiqueta::atencao("falta dado"))
                    .on_hover_text(p.clone());
            }
            None => {
                ui.add(Etiqueta::positiva("pronto"));
            }
        });
    });
    ui.add(Rotulo::apoio(
        "Clique num produto para ver para onde vai cada real do preço e o histórico de compras.",
    ));
    if let Some(i) = resposta.linha_clicada {
        let (produto, nome) = (linhas[i].produto, linhas[i].nome.clone());
        estado.prc.conta = linhas[i].resolvido.clone();
        if abrir_historico(motor, sessao, &mut estado.prc, produto, nome) {
            estado.dlg = Dlg::HistoricoCompras;
        }
    }
    let _ = estado.prc.ordenacao.clicar(&resposta);
}

fn celula(ui: &mut egui::Ui, v: Option<Dinheiro>) {
    match v {
        Some(v) => {
            ui.add(ValorDinheiro::novo(v).neutro());
        }
        None => {
            ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
        }
    }
}

/// O diálogo que leva os preços sugeridos da lista (já filtrada) para uma tabela de preço.
pub(super) fn dialogo_aplicar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    let prontos: Vec<Id> = estado
        .prc
        .filtradas()
        .iter()
        .filter(|s| s.sugerido.is_some())
        .map(|s| s.produto)
        .collect();
    let sem_preco = estado.prc.filtradas().len() - prontos.len();

    let fechar = Dialogo::nova("Aplicar preços sugeridos")
        .largura(560.0)
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                ui.add(Rotulo::apoio(format!(
                    "{} produto(s) da lista atual receberão o preço sugerido{}. Quem já tem preço \
                     nesta tabela é atualizado; pedidos já feitos não mudam (o preço é \
                     congelado no item).",
                    prontos.len(),
                    if sem_preco > 0 {
                        format!(" ({sem_preco} ficam de fora por falta de custo ou margem)")
                    } else {
                        String::new()
                    }
                )));
                ui.add_space(Espaco::E12);
                if estado.prc.tabelas.is_empty() {
                    ui.add(Rotulo::interface(
                        "Não há tabela de preço de venda ou atacado. Crie uma em Vendas › Tabelas de preço.",
                    ));
                    return;
                }
                let ops: Vec<(Id, String)> = estado
                    .prc
                    .tabelas
                    .iter()
                    .map(|t| (t.id, t.nome.clone()))
                    .collect();
                SeletorOpcao::novo("Tabela de preço", &mut estado.prc.tabela)
                    .opcoes(ops)
                    .mostrar(ui);
                ui.add_space(Espaco::E12);
                ui.add(Rotulo::campo("Preço de prateleira"));
                if let Some(a) = Abas::nova(&[
                    (ArredondamentoDePreco::Nenhum, "Como calculado"),
                    (ArredondamentoDePreco::FinalNoventa, "Terminar em ,90"),
                    (ArredondamentoDePreco::InteiroAcima, "Real inteiro"),
                ])
                .selecionada(estado.prc.arredondamento)
                .id_salt("prc-arred")
                .mostrar(ui)
                {
                    estado.prc.arredondamento = a;
                }
                ui.add(Rotulo::apoio(
                    "O arredondamento sempre sobe, para a margem nunca ficar abaixo da calculada.",
                ));
            },
            |ui, estado| {
                if ui.add(Botao::secundario("Cancelar")).clicked() {
                    estado.dlg = Dlg::Fechado;
                }
                let pode = estado.prc.tabela.is_some() && !prontos.is_empty();
                if ui
                    .add_enabled(pode, Botao::primario("Aplicar preços"))
                    .clicked()
                {
                    aplicar(ui.ctx(), motor, sessao, estado, prontos.clone());
                }
            },
        );
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

pub(super) fn aplicar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
    produtos: Vec<Id>,
) {
    let Some(tabela) = estado.prc.tabela else {
        return;
    };
    aplicar_em(ctx, motor, sessao, estado, tabela, produtos);
}

/// Aplica o preço sugerido dos `produtos` à `tabela`, com o arredondamento escolhido.
pub(super) fn aplicar_em(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
    tabela: Id,
    produtos: Vec<Id>,
) {
    match motor.executar(
        sessao,
        "vendas.aplicar_precos_sugeridos.v1",
        &AplicarPrecosSugeridos {
            tabela_preco: tabela,
            produtos,
            arredondamento: estado.prc.arredondamento,
        },
    ) {
        Ok(r) => {
            let r: PrecosAplicados = r;
            estado.dlg = Dlg::Fechado;
            estado.prc.def.carregar(motor, sessao);
            let ignorados = if r.ignorados.is_empty() {
                String::new()
            } else {
                format!(", {} de fora", r.ignorados.len())
            };
            notificar(
                ctx,
                Notificacao::sucesso(format!(
                    "{}, {}{ignorados}",
                    cardeal_kernel::contagem(r.criadas, "preço criado", "preços criados"),
                    cardeal_kernel::contagem(r.atualizadas, "atualizado", "atualizados")
                )),
            );
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn chave(nome: &str, custo: Option<i64>, falta_dado: bool) -> ChaveDeOrdem {
        ChaveDeOrdem {
            nome: cardeal_kernel::texto::sem_acentos(nome).to_lowercase(),
            custo: custo.map(Dinheiro::centavos),
            margem: None,
            imposto: Percentual::default(),
            comissao: Percentual::default(),
            minimo: None,
            sugerido: None,
            falta_dado,
        }
    }

    #[test]
    fn a_ordem_do_cabecalho_ignora_acento_e_poe_o_sem_valor_no_fim() {
        let mut chaves = [
            chave("Óleo 1L", Some(900), false),
            chave("Arroz 5kg", None, true),
            chave("Feijão 1kg", Some(700), false),
        ];
        chaves.sort_by(|a, b| a.comparar(b, 0));
        let nomes: Vec<_> = chaves.iter().map(|c| c.nome.as_str()).collect();
        assert_eq!(nomes, ["arroz 5kg", "feijao 1kg", "oleo 1l"]);

        chaves.sort_by(|a, b| a.comparar(b, 1));
        let nomes: Vec<_> = chaves.iter().map(|c| c.nome.as_str()).collect();
        assert_eq!(
            nomes,
            ["feijao 1kg", "oleo 1l", "arroz 5kg"],
            "sem custo no fim"
        );

        chaves.sort_by(|a, b| a.comparar(b, 7));
        assert_eq!(chaves[0].nome, "arroz 5kg", "falta dado primeiro");
    }
}
