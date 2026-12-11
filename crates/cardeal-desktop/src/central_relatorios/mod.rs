//! **Central de relatórios**: o botão "Relatórios" do cabeçalho de cada tela abre aqui um diálogo
//! com os relatórios da área — a pessoa escolhe o relatório, o período (já pré-carregado: "Este
//! mês", "Mês passado"…) e, onde faz sentido, a **classe mercadológica** (Grupo › Subgrupo ›
//! Categoria › Subcategoria; vale a subárvore) ou a categoria do plano de contas. A prévia aparece
//! no próprio sistema, do jeito que vai sair; "Gerar PDF" e "Exportar Excel" gravam o arquivo.
//!
//! Cada relatório é uma função `fn(&Contexto) -> Result<Relatorio, String>`: pega os dados nas
//! consultas dos módulos (as mesmas das telas, na mesma permissão) e monta a tabela. Nada é
//! gravado; o modelo `Relatorio` é o mesmo que já gera PDF e planilha no Financeiro.

mod compras;
mod estoque;
mod financeiro;
mod os;
mod periodo;
mod vendas;

use std::collections::HashMap;

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Data, Dinheiro, Fuso, Id, Periodo};
use cardeal_ui::atoms::{Botao, Rotulo};
use cardeal_ui::molecules::{Abas, Campo, SeletorOpcao};
use cardeal_ui::organisms::{ColunaPrevia, Dialogo, LinhaPrevia, PreviaRelatorio};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_estoque::{ProdutoParaLote, ProdutosParaLote};

pub use periodo::PeriodoRapido;

use crate::recorte_estrutura::EstadoRecorte;
use crate::relatorio::{Relatorio, Valor};

/// A área do app a que o relatório pertence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AreaRelatorio {
    Vendas,
    Estoque,
    Compras,
    Os,
    Financeiro,
}

impl AreaRelatorio {
    const fn nome(self) -> &'static str {
        match self {
            Self::Vendas => "Vendas",
            Self::Estoque => "Estoque",
            Self::Compras => "Compras e devoluções",
            Self::Os => "Ordens de serviço",
            Self::Financeiro => "Financeiro",
        }
    }
}

/// O que um relatório sabe responder e como se monta.
pub(crate) struct Def {
    pub id: &'static str,
    pub titulo: &'static str,
    /// A pergunta que ele responde, em uma linha.
    pub pergunta: &'static str,
    /// A permissão mínima para ver.
    pub permissao: &'static str,
    /// Aceita o filtro de classe mercadológica.
    pub classe: bool,
    /// Aceita o filtro de categoria do plano de contas.
    pub categoria: bool,
    /// Usa o período (a posição do estoque, por exemplo, é de hoje).
    pub periodo: bool,
    pub montar: fn(&Contexto<'_>) -> Result<Relatorio, String>,
}

/// O que o relatório recebe para se montar.
pub(crate) struct Contexto<'a> {
    pub motor: &'a Motor,
    pub sessao: &'a Sessao,
    pub periodo: Periodo,
    pub hoje: Data,
    pub recorte: &'a EstadoRecorte,
    /// A categoria do plano de contas escolhida (Financeiro).
    pub categoria: Option<Id>,
    pub produtos: HashMap<Id, ProdutoParaLote>,
}

impl Contexto<'_> {
    /// O nome do produto (o id curto se não for achado).
    pub fn nome_do_produto(&self, id: Id) -> String {
        self.produtos
            .get(&id)
            .map_or_else(|| "Produto removido".to_owned(), |p| p.nome.clone())
    }

    /// "Grupo › Subgrupo › …" do produto, ou "Sem classe".
    pub fn classe_do_produto(&self, id: Id) -> String {
        let c = self.recorte.recorte().caminho(id);
        if c.is_empty() {
            "Sem classe".to_owned()
        } else {
            c
        }
    }

    /// O produto passa no filtro de classe?
    pub fn passa_na_classe(&self, id: Id) -> bool {
        self.recorte.contem(id)
    }

    /// A frase do filtro para o subtítulo: "01/12/2026 a 10/12/2026".
    pub fn rotulo_do_periodo(&self) -> String {
        self.periodo.formatar()
    }
}

/// Os relatórios da área que a pessoa pode ver.
pub(crate) fn catalogo(area: AreaRelatorio, sessao: &Sessao) -> Vec<Def> {
    let todos = match area {
        AreaRelatorio::Vendas => vendas::catalogo(),
        AreaRelatorio::Estoque => estoque::catalogo(),
        AreaRelatorio::Compras => compras::catalogo(),
        AreaRelatorio::Os => os::catalogo(),
        AreaRelatorio::Financeiro => financeiro::catalogo(),
    };
    todos
        .into_iter()
        .filter(|d| sessao.concede(d.permissao))
        .collect()
}

/// O estado do diálogo.
pub struct CentralRelatorios {
    area: AreaRelatorio,
    qual: usize,
    periodo: Option<PeriodoRapido>,
    de: String,
    ate: String,
    recorte: EstadoRecorte,
    categoria: Option<Id>,
    categorias: Vec<(Id, String)>,
    /// O que gerou `resultado` — recalcula quando muda.
    chave: Option<String>,
    resultado: Option<Result<Relatorio, String>>,
    colunas: Vec<ColunaPrevia>,
    linhas: Vec<LinhaPrevia>,
}

impl CentralRelatorios {
    /// Abre para a área: carrega a estrutura mercadológica e as categorias.
    pub fn abrir(area: AreaRelatorio, motor: &Motor, sessao: &Sessao) -> Self {
        let mut recorte = EstadoRecorte::default();
        recorte.carregar(motor, sessao);
        let categorias = if area == AreaRelatorio::Financeiro {
            motor
                .consultar(
                    sessao,
                    "financeiro.categorias.v1",
                    &mod_financeiro::Categorias,
                )
                .unwrap_or_default()
                .into_iter()
                .filter(|c| c.ativa)
                .map(|c| (c.id, c.nome))
                .collect()
        } else {
            Vec::new()
        };
        Self {
            area,
            qual: 0,
            periodo: Some(PeriodoRapido::default()),
            de: String::new(),
            ate: String::new(),
            recorte,
            categoria: None,
            categorias,
            chave: None,
            resultado: None,
            colunas: Vec::new(),
            linhas: Vec::new(),
        }
    }

    /// Escolhe o relatório pela posição na lista (cenas de demonstração e testes).
    #[cfg(any(test, feature = "demo"))]
    pub fn escolher(&mut self, i: usize) {
        self.qual = i;
    }

    fn periodo_resolvido(&self, hoje: Data) -> Periodo {
        let preset = self.periodo.unwrap_or_default();
        let manual = (preset == PeriodoRapido::Personalizado)
            .then(|| {
                let de = self.de.parse::<Data>().ok()?;
                let ate = self.ate.parse::<Data>().ok()?;
                Some((de, ate))
            })
            .flatten();
        preset.resolver(hoje, manual)
    }

    /// Recalcula a prévia quando algo do filtro mudou.
    fn atualizar(&mut self, motor: &Motor, sessao: &Sessao, def: &Def) {
        let hoje = Data::hoje(Fuso::BRASILIA);
        let periodo = self.periodo_resolvido(hoje);
        let chave = format!(
            "{}|{}|{}|{:?}|{:?}",
            def.id,
            periodo.formatar(),
            u8::from(def.periodo),
            self.recorte.filtro,
            self.categoria
        );
        if self.chave.as_deref() == Some(chave.as_str()) {
            return;
        }
        let produtos = motor
            .consultar(
                sessao,
                "estoque.produtos_para_lote.v1",
                &ProdutosParaLote::default(),
            )
            .unwrap_or_default()
            .into_iter()
            .map(|p| (p.produto, p))
            .collect();
        let ctx = Contexto {
            motor,
            sessao,
            periodo,
            hoje,
            recorte: &self.recorte,
            categoria: self.categoria,
            produtos,
        };
        let r = (def.montar)(&ctx);
        if let Ok(rel) = &r {
            let t = rel.tabelas.first();
            self.colunas = t
                .map(|t| {
                    t.colunas
                        .iter()
                        .map(|c| ColunaPrevia {
                            titulo: c.titulo.clone(),
                            peso: c.peso,
                            numero: c.numero,
                        })
                        .collect()
                })
                .unwrap_or_default();
            self.linhas = rel.linhas_em_texto();
        } else {
            self.colunas.clear();
            self.linhas.clear();
        }
        self.resultado = Some(r);
        self.chave = Some(chave);
    }

    /// Desenha o diálogo. Devolve `true` quando deve fechar.
    pub fn mostrar(&mut self, ctx: &egui::Context, motor: &Motor, sessao: &Sessao) -> bool {
        let defs = catalogo(self.area, sessao);
        if defs.is_empty() {
            let mut fechar_pelo_botao = false;
            let fechar = Dialogo::nova(format!("Relatórios · {}", self.area.nome()))
                .medio()
                .mostrar(
                    ctx,
                    &mut (),
                    |ui, ()| {
                        ui.add(Rotulo::apoio(
                            "Seu perfil não tem permissão para ver relatórios desta área.",
                        ));
                    },
                    |ui, ()| {
                        if ui.add(Botao::secundario("Fechar")).clicked() {
                            fechar_pelo_botao = true;
                        }
                    },
                );
            return fechar || fechar_pelo_botao;
        }
        self.qual = self.qual.min(defs.len() - 1);
        self.atualizar(motor, sessao, &defs[self.qual]);

        let titulo = format!("Relatórios · {}", self.area.nome());
        let mut gerar: Option<bool> = None;
        let mut fechar_pelo_botao = false;
        let fechar = Dialogo::nova(titulo)
            .descricao("Escolha o relatório e o período; a prévia é a que sai no PDF.")
            .largura(1080.0)
            .mostrar(
                ctx,
                self,
                |ui, e| e.corpo(ui, &defs),
                |ui, e| {
                    let pronto = matches!(e.resultado, Some(Ok(_))) && !e.linhas.is_empty();
                    ui.add_enabled_ui(pronto, |ui| {
                        if ui.add(Botao::primario("Gerar PDF")).clicked() {
                            gerar = Some(true);
                        }
                        if ui.add(Botao::secundario("Exportar Excel")).clicked() {
                            gerar = Some(false);
                        }
                    });
                    if ui.add(Botao::fantasma("Fechar")).clicked() {
                        fechar_pelo_botao = true;
                    }
                },
            );
        if let (Some(pdf), Some(Ok(rel))) = (gerar, &self.resultado) {
            crate::relatorio::salvar(ctx, motor, rel, pdf);
        }
        fechar || fechar_pelo_botao
    }

    fn corpo(&mut self, ui: &mut egui::Ui, defs: &[Def]) {
        let abas: Vec<(usize, &str)> = defs
            .iter()
            .enumerate()
            .map(|(i, d)| (i, d.titulo))
            .collect();
        if let Some(i) = Abas::nova(&abas)
            .selecionada(self.qual)
            .id_salt("central-relatorios")
            .mostrar(ui)
        {
            self.qual = i;
        }
        let def = &defs[self.qual.min(defs.len() - 1)];
        ui.add_space(Espaco::E8);
        ui.add(Rotulo::apoio(def.pergunta).quebravel());
        ui.add_space(Espaco::E12);
        ui.horizontal_wrapped(|ui| {
            if def.periodo {
                SeletorOpcao::novo("Período", &mut self.periodo)
                    .opcoes(PeriodoRapido::TODOS.iter().map(|p| (*p, p.rotulo())))
                    .sem_rotulo()
                    .largura(190.0)
                    .mostrar(ui);
                if self.periodo == Some(PeriodoRapido::Personalizado) {
                    ui.add(Campo::novo("De", &mut self.de).marcador("dd/mm/aaaa"));
                    ui.add(Campo::novo("Até", &mut self.ate).marcador("dd/mm/aaaa"));
                }
            }
            if def.classe && self.recorte.tem_arvore() {
                self.recorte.mostrar_filtro(ui, "central-relatorios-classe");
            }
            if def.categoria && !self.categorias.is_empty() {
                let opcoes: Vec<(Option<Id>, String)> =
                    std::iter::once((None, "Todas as categorias".to_owned()))
                        .chain(self.categorias.iter().map(|(i, n)| (Some(*i), n.clone())))
                        .collect();
                let mut escolha = Some(self.categoria);
                SeletorOpcao::novo("Categoria", &mut escolha)
                    .opcoes(opcoes)
                    .sem_rotulo()
                    .largura(240.0)
                    .mostrar(ui);
                if let Some(c) = escolha {
                    self.categoria = c;
                }
            }
        });
        ui.add_space(Espaco::E12);
        match &self.resultado {
            Some(Err(e)) => {
                ui.add(Rotulo::apoio(format!(
                    "Não consegui montar o relatório: {e}"
                )));
            }
            _ => {
                PreviaRelatorio::nova(&self.colunas, &self.linhas, def.id).mostrar(ui);
            }
        }
    }
}

/// Uma trilha de números para os relatórios: "R$ 1.234,56" já virou texto.
pub(crate) fn dinheiro(d: Dinheiro) -> Valor {
    Valor::Dinheiro(d)
}

/// Um texto.
pub(crate) fn texto(t: impl Into<String>) -> Valor {
    Valor::texto(t)
}

/// A participação de `parte` no `todo`, "12,3%" (vazio se o todo é zero).
pub(crate) fn participacao(parte: Dinheiro, todo: Dinheiro) -> Valor {
    if todo.e_zero() {
        return Valor::Vazio;
    }
    let p = cardeal_kernel::Percentual::da_razao(parte.em_centavos(), todo.em_centavos());
    Valor::texto(p.formatar_com_simbolo())
}

impl Contexto<'_> {
    /// O nome da classe escolhida no filtro, se houver.
    pub fn classe_filtrada(&self) -> Option<String> {
        let f = self.recorte.filtro?;
        self.recorte
            .recorte()
            .nos()
            .iter()
            .find(|n| n.id == f)
            .map(|n| n.nome.clone())
    }

    /// O subtítulo do relatório: o período e os filtros ligados.
    pub fn subtitulo(&self, usa_periodo: bool) -> String {
        let mut partes = Vec::new();
        if usa_periodo {
            partes.push(self.rotulo_do_periodo());
        } else {
            partes.push(format!("posição em {}", self.hoje.formatar()));
        }
        if let Some(c) = self.classe_filtrada() {
            partes.push(format!("classe {c}"));
        }
        partes.join(" · ")
    }

    /// Monta o relatório de uma tabela só.
    pub fn relatorio(
        &self,
        titulo: &str,
        usa_periodo: bool,
        nota: Option<String>,
        colunas: Vec<crate::relatorio::Coluna>,
        linhas: Vec<crate::relatorio::Linha>,
    ) -> Relatorio {
        Relatorio {
            titulo: titulo.to_owned(),
            subtitulo: self.subtitulo(usa_periodo),
            tabelas: vec![crate::relatorio::Tabela {
                titulo: titulo.to_owned(),
                nota,
                colunas,
                linhas,
            }],
        }
    }
}

/// O resultado de uma consulta, com a mensagem do erro.
pub(crate) fn consulta<Q>(ctx: &Contexto<'_>, nome: &str, entrada: &Q) -> Result<Q::Saida, String>
where
    Q: cardeal_modkit::Consulta + serde::Serialize,
    Q::Saida: serde::de::DeserializeOwned,
{
    ctx.motor
        .consultar(ctx.sessao, nome, entrada)
        .map_err(|e| e.mensagem)
}

/// Os relatórios que alimentam o consultor de IA: cada um já cruza a estrutura mercadológica ou o
/// plano de contas. Texto compacto (no máximo 12 linhas por tabela), do mês corrente.
const PARA_A_IA: [&str; 5] = [
    "fin-categoria",
    "fin-abertos",
    "vendas-por-classe",
    "estoque-por-classe",
    "estoque-reposicao",
];

/// Resume, em texto, os relatórios que a pessoa pode ver — a base de leitura do consultor.
pub(crate) fn resumo_para_a_ia(motor: &Motor, sessao: &Sessao) -> String {
    let hoje = Data::hoje(Fuso::BRASILIA);
    let periodo = PeriodoRapido::EsteMes.resolver(hoje, None);
    let mut recorte = EstadoRecorte::default();
    recorte.carregar(motor, sessao);
    let produtos = motor
        .consultar(
            sessao,
            "estoque.produtos_para_lote.v1",
            &ProdutosParaLote::default(),
        )
        .unwrap_or_default()
        .into_iter()
        .map(|p| (p.produto, p))
        .collect();
    let ctx = Contexto {
        motor,
        sessao,
        periodo,
        hoje,
        recorte: &recorte,
        categoria: None,
        produtos,
    };
    let mut saida = String::new();
    for area in [
        AreaRelatorio::Financeiro,
        AreaRelatorio::Vendas,
        AreaRelatorio::Estoque,
    ] {
        for def in catalogo(area, sessao) {
            if !PARA_A_IA.contains(&def.id) {
                continue;
            }
            let Ok(rel) = (def.montar)(&ctx) else {
                continue;
            };
            let Some(t) = rel.tabelas.first() else {
                continue;
            };
            saida.push_str(&format!("\n## {} ({})\n", rel.titulo, rel.subtitulo));
            saida.push_str(
                &t.colunas
                    .iter()
                    .map(|c| c.titulo.as_str())
                    .collect::<Vec<_>>()
                    .join(" | "),
            );
            saida.push('\n');
            // Só os dois primeiros níveis da árvore (o resto é detalhe) e sempre o fecho/total.
            let mut linhas: Vec<_> = rel
                .linhas_em_texto()
                .into_iter()
                .filter(|l| l.recuo <= 1 || l.destaque)
                .collect();
            if linhas.len() > 30 {
                let fecho = linhas.pop();
                linhas.truncate(29);
                linhas.extend(fecho);
            }
            for l in linhas {
                saida.push_str(&l.celulas.join(" | "));
                saida.push('\n');
            }
        }
    }
    saida
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes_comum::motor_de_teste;

    const AREAS: [AreaRelatorio; 5] = [
        AreaRelatorio::Vendas,
        AreaRelatorio::Estoque,
        AreaRelatorio::Compras,
        AreaRelatorio::Os,
        AreaRelatorio::Financeiro,
    ];

    /// Cada área tem pelo menos 3 relatórios e todos se montam (numa base vazia também), com PDF e
    /// planilha gerando de verdade.
    #[test]
    fn toda_area_tem_ao_menos_tres_relatorios_que_se_montam_e_viram_pdf() {
        let t = motor_de_teste();
        for area in AREAS {
            let defs = catalogo(area, &t.sessao);
            assert!(defs.len() >= 3, "{area:?} tem só {} relatórios", defs.len());
            let mut central = CentralRelatorios::abrir(area, &t.motor, &t.sessao);
            for (i, def) in defs.iter().enumerate() {
                central.escolher(i);
                central.chave = None;
                central.atualizar(&t.motor, &t.sessao, def);
                let r = central
                    .resultado
                    .as_ref()
                    .expect("resultado")
                    .as_ref()
                    .unwrap_or_else(|e| panic!("{area:?}/{}: {e}", def.id));
                assert!(!r.tabelas[0].colunas.is_empty(), "{}", def.id);
                assert!(r.pdf(&t.motor).unwrap().starts_with(b"%PDF"), "{}", def.id);
                assert!(r.xlsx().starts_with(b"PK"), "{}", def.id);
            }
        }
    }

    /// O filtro de classe e a categoria entram na chave: mudar um recalcula a prévia.
    #[test]
    fn mudar_o_periodo_recalcula_a_previa() {
        let t = motor_de_teste();
        let defs = catalogo(AreaRelatorio::Financeiro, &t.sessao);
        let mut c = CentralRelatorios::abrir(AreaRelatorio::Financeiro, &t.motor, &t.sessao);
        c.atualizar(&t.motor, &t.sessao, &defs[0]);
        let antes = c.chave.clone();
        c.periodo = Some(PeriodoRapido::Ultimos90);
        c.atualizar(&t.motor, &t.sessao, &defs[0]);
        assert_ne!(antes, c.chave);
    }
}
