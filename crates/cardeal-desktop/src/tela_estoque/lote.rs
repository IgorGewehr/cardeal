//! A aba "Alteração em lote": escolher produtos (por grupo e busca), dizer o que mudar
//! (margem, grupo, situação), **ver a prévia** do antes e depois e só então aplicar. O
//! histórico guarda cada alteração e deixa desfazer a última nas 24 horas seguintes.

use std::collections::HashSet;

use super::*;
use cardeal_kernel::Dinheiro;
use cardeal_kernel::Percentual;
use cardeal_ui::atoms::{Caixa, ValorDinheiro};
use cardeal_ui::molecules::Abas;
use mod_estoque::alteracao_em_lote::{
    Alteracao, FiltroDeLote, Mudanca, MudancaFiscal, ValoresProduto,
};
use mod_estoque::{
    AlteracaoAplicada, AlteracaoDesfeita, AlteracaoRegistrada, AplicarAlteracaoEmLote,
    DesfazerAlteracaoEmLote, HistoricoDeAlteracoesEmLote, LinhaDaPrevia, PreviaDaAlteracaoEmLote,
    ProdutoParaLote, ProdutosParaLote,
};

/// O estado da aba.
#[derive(Default)]
pub(super) struct EstadoLote {
    pub(super) grupo: Option<Id>,
    pub(super) busca: String,
    pub(super) produtos: Vec<ProdutoParaLote>,
    pub(super) marcados: HashSet<Id>,
    ordenacao: Ordenacao,
    /// 0 = manter, 1 = definir, 2 = voltar a herdar.
    pub(super) margem_modo: u8,
    pub(super) margem: String,
    /// 0 = manter, 1 = definir, 2 = voltar a herdar.
    pub(super) comissao_modo: u8,
    pub(super) comissao: String,
    grupo_destino: Option<Id>,
    /// 0 = manter, 1 = ativar, 2 = desativar.
    ativo_modo: u8,
    previa: Option<Vec<LinhaDaPrevia>>,
    pub(super) historico: Vec<AlteracaoRegistrada>,
    // Filtros além do grupo e do nome.
    pub(super) fabricante: String,
    pub(super) ncm_prefixo: String,
    /// 0 = todos, 1 = só ativos, 2 = só inativos.
    pub(super) situacao: u8,
    so_sem_margem: bool,
    pub(super) so_sem_fiscal: bool,
    so_sem_custo: bool,
    pub(super) custo_min: String,
    pub(super) custo_max: String,
    // Mudanças fiscais.
    pub(super) ncm_novo: String,
    /// 0 = manter, 1 = preencher os campos informados, 2 = apagar os campos próprios.
    pub(super) fiscal_modo: u8,
    pub(super) fisc: super::fiscal::FormFiscal,
}

impl EstadoLote {
    pub(super) fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        if let Ok(p) = motor.consultar(
            sessao,
            "estoque.produtos_para_lote.v1",
            &ProdutosParaLote {
                grupo: self.grupo,
                filtro: self.filtro().unwrap_or_default(),
            },
        ) {
            self.marcados
                .retain(|id| p.iter().any(|x| x.produto == *id));
            self.produtos = p;
        }
        if let Ok(h) = motor.consultar(
            sessao,
            "estoque.historico_de_alteracoes_em_lote.v1",
            &HistoricoDeAlteracoesEmLote,
        ) {
            self.historico = h;
        }
        self.previa = None;
    }

    /// Os critérios do formulário (grupo é tratado à parte).
    pub(super) fn filtro(&self) -> Result<FiltroDeLote, String> {
        let texto = |t: &str| {
            let t = t.trim();
            (!t.is_empty()).then(|| t.to_owned())
        };
        let centavos = |nome: &str, t: &str| -> Result<Option<i64>, String> {
            let t = t.trim();
            if t.is_empty() {
                return Ok(None);
            }
            Dinheiro::de_str(t)
                .map(|d| Some(d.em_centavos()))
                .map_err(|_| format!("{nome}: digite um valor, como 12,50"))
        };
        Ok(FiltroDeLote {
            grupos: None,
            busca: texto(&self.busca),
            fabricante: texto(&self.fabricante),
            ncm_prefixo: texto(&self.ncm_prefixo),
            ativo: match self.situacao {
                1 => Some(true),
                2 => Some(false),
                _ => None,
            },
            sem_margem_propria: self.so_sem_margem,
            sem_perfil_fiscal_proprio: self.so_sem_fiscal,
            custo_minimo: centavos("Custo mínimo", &self.custo_min)?,
            custo_maximo: centavos("Custo máximo", &self.custo_max)?,
            sem_custo: self.so_sem_custo,
        })
    }

    /// A alteração montada do formulário; erro com a mensagem para o usuário.
    pub(super) fn alteracao(&self) -> Result<Alteracao, String> {
        let margem = match self.margem_modo {
            1 => {
                let m = Percentual::de_str(self.margem.trim())
                    .map_err(|_| "Margem: digite um número, como 20 ou 12,5".to_owned())?;
                if !m.e_fracao_valida() || m == Percentual::CEM {
                    return Err("Margem: precisa estar entre 0% e 100%".to_owned());
                }
                Mudanca::Definir(Some(m))
            }
            2 => Mudanca::Definir(None),
            _ => Mudanca::Manter,
        };
        let comissao = match self.comissao_modo {
            1 => Mudanca::Definir(Some(
                Percentual::de_str(self.comissao.trim())
                    .map_err(|_| "Comissão: digite um número, como 3 ou 2,5".to_owned())?,
            )),
            2 => Mudanca::Definir(None),
            _ => Mudanca::Manter,
        };
        let ncm = match self.ncm_novo.trim() {
            "" => Mudanca::Manter,
            n => Mudanca::Definir(n.to_owned()),
        };
        let fiscal = match self.fiscal_modo {
            1 => MudancaFiscal::Mesclar(self.fisc.para()?),
            2 => MudancaFiscal::Limpar,
            _ => MudancaFiscal::Manter,
        };
        let a = Alteracao {
            margem,
            comissao,
            grupo: self.grupo_destino.map_or(Mudanca::Manter, Mudanca::Definir),
            ativo: match self.ativo_modo {
                1 => Mudanca::Definir(true),
                2 => Mudanca::Definir(false),
                _ => Mudanca::Manter,
            },
            ncm,
            fiscal,
        };
        if a.e_vazia() {
            Err(
                "Escolha o que mudar: margem, comissão, grupo, situação, NCM ou dados fiscais."
                    .to_owned(),
            )
        } else {
            a.validar()?;
            Ok(a)
        }
    }

    fn ids_marcados(&self) -> Vec<Id> {
        self.produtos
            .iter()
            .filter(|p| self.marcados.contains(&p.produto))
            .map(|p| p.produto)
            .collect()
    }

    fn descricao(&self, a: &Alteracao, n: usize, nomes: &[(Id, String)]) -> String {
        let nome = |id: Id| {
            nomes
                .iter()
                .find(|(i, _)| *i == id)
                .map_or_else(|| "grupo".to_owned(), |(_, n)| n.clone())
        };
        let mut partes = Vec::new();
        match a.margem {
            Mudanca::Definir(Some(m)) => partes.push(format!("margem {}%", m.formatar(1))),
            Mudanca::Definir(None) => partes.push("margem volta a ser herdada".to_owned()),
            Mudanca::Manter => {}
        }
        match a.comissao {
            Mudanca::Definir(Some(c)) => partes.push(format!("comissão {}%", c.formatar(1))),
            Mudanca::Definir(None) => partes.push("comissão volta a ser herdada".to_owned()),
            Mudanca::Manter => {}
        }
        if let Mudanca::Definir(g) = a.grupo {
            partes.push(format!("para o grupo {}", nome(g)));
        }
        if let Mudanca::Definir(ativo) = a.ativo {
            partes.push(if ativo { "ativar" } else { "desativar" }.to_owned());
        }
        if let Mudanca::Definir(n) = &a.ncm {
            partes.push(format!("NCM {n}"));
        }
        match a.fiscal {
            MudancaFiscal::Mesclar(_) => partes.push("campos fiscais".to_owned()),
            MudancaFiscal::Limpar => partes.push("campos fiscais voltam a herdar".to_owned()),
            MudancaFiscal::Manter => {}
        }
        format!(
            "{} em {}",
            partes.join(", "),
            cardeal_kernel::contagem(n, "produto", "produtos")
        )
    }
}

/// Os produtos que a grade mostra, na ordem do cabeçalho (índices em `produtos`): marcados,
/// Produto, Grupo, NCM, Fabricante, Custo, Margem, Comissão, Fiscal, Situação. Sem clique, a
/// ordem do servidor.
fn visiveis(l: &EstadoLote, grupos: &[(Id, String)]) -> Vec<usize> {
    let mut indices: Vec<usize> = (0..l.produtos.len()).collect();
    let Some((coluna, direcao)) = l.ordenacao.atual() else {
        return indices;
    };
    let p = &l.produtos;
    let texto = |t: &str| cardeal_kernel::texto::sem_acentos(t).to_lowercase();
    let nome_do_grupo = |g: Id| {
        grupos
            .iter()
            .find(|(id, _)| *id == g)
            .map_or("", |(_, n)| n.as_str())
    };
    // As chaves de texto, montadas uma vez (e não a cada comparação).
    let textos: Vec<Option<String>> = match coluna {
        1 => p.iter().map(|x| Some(texto(&x.nome))).collect(),
        2 => p
            .iter()
            .map(|x| Some(texto(nome_do_grupo(x.grupo))))
            .collect(),
        4 => p
            .iter()
            .map(|x| x.fabricante.as_deref().map(texto))
            .collect(),
        _ => Vec::new(),
    };
    indices.sort_by(|&i, &j| {
        let (a, b) = (&p[i], &p[j]);
        let ordem = match coluna {
            // Os marcados primeiro: conferir a seleção antes da prévia.
            0 => l
                .marcados
                .contains(&b.produto)
                .cmp(&l.marcados.contains(&a.produto)),
            1 | 2 | 4 => sem_valor_no_fim(textos[i].as_ref(), textos[j].as_ref()),
            3 => a.ncm.cmp(&b.ncm),
            5 => sem_valor_no_fim(a.custo, b.custo),
            6 => sem_valor_no_fim(a.margem, b.margem),
            7 => sem_valor_no_fim(a.comissao, b.comissao),
            // "próprio" antes de "herda"; ativos antes dos inativos.
            8 => b
                .tem_perfil_fiscal_proprio
                .cmp(&a.tem_perfil_fiscal_proprio),
            9 => b.ativo.cmp(&a.ativo),
            _ => std::cmp::Ordering::Equal,
        };
        match direcao {
            Direcao::Ascendente => ordem,
            Direcao::Descendente => ordem.reverse(),
        }
    });
    indices
}

/// A margem ou a comissão na grade: o "herda" fraco, como o do perfil fiscal ao lado.
fn celula_percentual(ui: &mut egui::Ui, m: Option<Percentual>) {
    let rotulo = Rotulo::interface(texto_margem(m));
    ui.add(if m.is_some() {
        rotulo
    } else {
        rotulo.cor(ui.cores().texto_fraco)
    });
}

fn texto_margem(m: Option<Percentual>) -> String {
    m.map_or_else(|| "herda".to_owned(), |m| format!("{}%", m.formatar(1)))
}

pub(super) fn aba(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    ui.add(Rotulo::apoio(
        "Mude a margem, o grupo ou a situação de vários produtos de uma vez. Nada é gravado antes \
         de você ver a prévia e confirmar, e a última alteração pode ser desfeita por 24 horas.",
    ));
    ui.add_space(Espaco::E12);
    escolha(ui, motor, sessao, estado);
    ui.add_space(Espaco::E16);
    mudanca(ui, motor, sessao, estado);
    ui.add_space(Espaco::E16);
    historico(ui, motor, sessao, estado);
}

fn escolha(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaEstoque) {
    ui.add(Rotulo::titulo_secao("1. Escolha os produtos"));
    ui.add_space(Espaco::E8);
    let nos = estado.est.nos_arvore();
    let mut recarregar = false;
    let antes = estado.lote.grupo;
    let busca_antes = estado.lote.busca.clone();
    BarraFiltros::nova(&mut estado.lote.busca)
        .marcador("Buscar produto")
        .filtro(|ui| {
            SeletorEmArvore::novo(
                "Grupo",
                &mut estado.lote.grupo,
                &nos,
                &mut estado.est.sel_filtro_lote,
            )
            .marcador("Todos os grupos")
            .opcao_vazia("Todos os grupos")
            .sem_rotulo()
            .mostrar(ui);
        })
        .mostrar(ui);
    if antes != estado.lote.grupo || busca_antes != estado.lote.busca {
        recarregar = true;
    }
    if recarregar {
        estado.lote.carregar(motor, sessao);
    }
    ui.add_space(Espaco::E4);
    SecaoExpansivel::nova("Mais filtros: fabricante, NCM, situação, custo…").mostrar(ui, |ui| {
        filtros_avancados(ui, motor, sessao, estado);
    });
    ui.add_space(Espaco::E8);
    ui.horizontal(|ui| {
        if ui
            .add(Botao::secundario("Marcar todos da lista").pequeno())
            .clicked()
        {
            let ids: Vec<Id> = estado.lote.produtos.iter().map(|p| p.produto).collect();
            estado.lote.marcados.extend(ids);
            estado.lote.previa = None;
        }
        if ui
            .add(Botao::fantasma("Limpar seleção").pequeno())
            .clicked()
        {
            estado.lote.marcados.clear();
            estado.lote.previa = None;
        }
        ui.add(Rotulo::apoio(format!(
            "{} de {}",
            cardeal_kernel::contagem(estado.lote.marcados.len(), "marcado", "marcados"),
            estado.lote.produtos.len()
        )));
    });
    ui.add_space(Espaco::E8);

    let nomes_grupo = estado.est.nos_para_seletor();
    let visiveis = visiveis(&estado.lote, &nomes_grupo);
    let mut alternado: Option<usize> = None;
    let resposta = Grade::nova(vec![
        ColunaGrade::nova("").largura(40.0),
        ColunaGrade::nova("Produto").largura(260.0),
        ColunaGrade::nova("Grupo").largura(180.0),
        ColunaGrade::nova("NCM").largura(100.0),
        ColunaGrade::nova("Fabricante").largura(140.0),
        ColunaGrade::nova("Custo").largura(100.0).numero(),
        ColunaGrade::nova("Margem").largura(90.0),
        ColunaGrade::nova("Comissão").largura(90.0),
        ColunaGrade::nova("Fiscal").largura(90.0),
        ColunaGrade::nova("Situação").largura(90.0),
    ])
    .id_salt("lote-produtos")
    .ordenacao(estado.lote.ordenacao.atual())
    .vazio("Nenhum produto neste recorte.")
    .mostrar(ui, visiveis.len(), |k, row| {
        let i = visiveis[k];
        let p = &estado.lote.produtos[i];
        row.col(|ui| {
            let mut marcado = estado.lote.marcados.contains(&p.produto);
            if ui.add(Caixa::nova(&mut marcado, "")).changed() {
                alternado = Some(i);
            }
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(p.nome.clone()));
        });
        row.col(|ui| {
            let g = nomes_grupo
                .iter()
                .find(|(id, _)| *id == p.grupo)
                .map_or_else(String::new, |(_, n)| n.clone());
            ui.add(Rotulo::interface(g));
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(p.ncm.clone()));
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(p.fabricante.clone().unwrap_or_default()));
        });
        row.col(|ui| match p.custo {
            Some(c) => {
                ui.add(ValorDinheiro::novo(c).neutro());
            }
            None => {
                ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
            }
        });
        row.col(|ui| celula_percentual(ui, p.margem));
        row.col(|ui| celula_percentual(ui, p.comissao));
        row.col(|ui| {
            if p.tem_perfil_fiscal_proprio {
                ui.add(Etiqueta::info("próprio"));
            } else {
                ui.add(Rotulo::interface("herda").cor(ui.cores().texto_fraco));
            }
        });
        row.col(|ui| {
            if p.ativo {
                ui.add(Etiqueta::positiva("ativo"));
            } else {
                ui.add(Etiqueta::neutra("inativo"));
            }
        });
    });
    if let Some(i) = alternado {
        let id = estado.lote.produtos[i].produto;
        if !estado.lote.marcados.remove(&id) {
            estado.lote.marcados.insert(id);
        }
        estado.lote.previa = None;
    }
    let _ = estado.lote.ordenacao.clicar(&resposta);
}

fn filtros_avancados(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    let l = &mut estado.lote;
    ui.columns(3, |c| {
        c[0].add(Campo::novo("Fabricante contém", &mut l.fabricante));
        c[1].add(Campo::novo("NCM começa com", &mut l.ncm_prefixo).marcador("2202"));
        c[2].add(Campo::novo("Custo entre (R$)", &mut l.custo_min).marcador("mínimo"));
    });
    ui.add_space(Espaco::E8);
    ui.columns(3, |c| {
        c[0].add(Campo::novo("…e", &mut l.custo_max).marcador("máximo"));
        c[1].add(Rotulo::campo("Situação"));
        if let Some(v) = Abas::nova(&[(0_u8, "Todos"), (1, "Ativos"), (2, "Inativos")])
            .selecionada(l.situacao)
            .id_salt("lote-filtro-situacao")
            .mostrar(&mut c[1])
        {
            l.situacao = v;
        }
    });
    ui.add_space(Espaco::E8);
    ui.horizontal_wrapped(|ui| {
        ui.add(Caixa::nova(&mut l.so_sem_margem, "Só sem margem própria"));
        ui.add(Caixa::nova(
            &mut l.so_sem_fiscal,
            "Só sem perfil fiscal próprio",
        ));
        ui.add(Caixa::nova(&mut l.so_sem_custo, "Só sem custo"));
    });
    ui.add_space(Espaco::E8);
    ui.horizontal(|ui| {
        if ui.add(Botao::secundario("Filtrar")).clicked() {
            match estado.lote.filtro() {
                Ok(_) => estado.lote.carregar(motor, sessao),
                Err(m) => notificar(ui.ctx(), Notificacao::aviso(m)),
            }
        }
        if ui.add(Botao::fantasma("Limpar filtros")).clicked() {
            let l = &mut estado.lote;
            l.fabricante.clear();
            l.ncm_prefixo.clear();
            l.custo_min.clear();
            l.custo_max.clear();
            l.situacao = 0;
            l.so_sem_margem = false;
            l.so_sem_fiscal = false;
            l.so_sem_custo = false;
            l.busca.clear();
            l.grupo = None;
            estado.lote.carregar(motor, sessao);
        }
    });
}

fn mudanca(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaEstoque) {
    ui.add(Rotulo::titulo_secao("2. O que mudar"));
    ui.add_space(Espaco::E8);
    let l = &mut estado.lote;
    ui.add(Rotulo::campo("Margem líquida desejada"));
    if let Some(m) = Abas::nova(&[
        (0_u8, "Manter"),
        (1, "Definir"),
        (2, "Voltar a herdar do grupo"),
    ])
    .selecionada(l.margem_modo)
    .id_salt("lote-margem")
    .mostrar(ui)
    {
        l.margem_modo = m;
        l.previa = None;
    }
    if l.margem_modo == 1 {
        ui.add_space(Espaco::E4);
        ui.add(Campo::novo("Nova margem (%)", &mut l.margem).marcador("ex.: 25"));
    }
    ui.add_space(Espaco::E8);
    ui.add(Rotulo::campo("Comissão de vendedor"));
    if let Some(m) = Abas::nova(&[
        (0_u8, "Manter"),
        (1, "Definir"),
        (2, "Voltar a herdar do grupo"),
    ])
    .selecionada(l.comissao_modo)
    .id_salt("lote-comissao")
    .mostrar(ui)
    {
        l.comissao_modo = m;
        l.previa = None;
    }
    if l.comissao_modo == 1 {
        ui.add_space(Espaco::E4);
        ui.add(Campo::novo("Nova comissão (%)", &mut l.comissao).marcador("ex.: 3"));
    }
    ui.add_space(Espaco::E8);
    ui.columns(2, |c| {
        let nos = estado.est.nos_arvore();
        SeletorEmArvore::novo(
            "Mover para o grupo",
            &mut estado.lote.grupo_destino,
            &nos,
            &mut estado.est.sel_destino_lote,
        )
        .marcador("Manter o grupo")
        .opcao_vazia("Manter o grupo")
        .mostrar(&mut c[0]);
        c[1].add(Rotulo::campo("Situação"));
        if let Some(a) = Abas::nova(&[(0_u8, "Manter"), (1, "Ativar"), (2, "Desativar")])
            .selecionada(estado.lote.ativo_modo)
            .id_salt("lote-ativo")
            .mostrar(&mut c[1])
        {
            estado.lote.ativo_modo = a;
            estado.lote.previa = None;
        }
    });
    ui.add_space(Espaco::E8);
    SecaoExpansivel::nova("Dados fiscais: NCM, CFOP, CST, alíquotas…").mostrar(ui, |ui| {
        let l = &mut estado.lote;
        ui.add(Rotulo::apoio(
            "Exigem a permissão de perfil tributário. Em \"Preencher\", só os campos que você \
             digitar mudam; os em branco ficam como estão.",
        ));
        ui.add_space(Espaco::E8);
        ui.add(Campo::novo("Novo NCM (8 dígitos)", &mut l.ncm_novo).marcador("22021000"));
        ui.add_space(Espaco::E8);
        ui.add(Rotulo::campo("Campos fiscais próprios do produto"));
        if let Some(m) = Abas::nova(&[
            (0_u8, "Manter"),
            (1, "Preencher"),
            (2, "Apagar (voltar a herdar do grupo)"),
        ])
        .selecionada(l.fiscal_modo)
        .id_salt("lote-fiscal")
        .mostrar(ui)
        {
            l.fiscal_modo = m;
            l.previa = None;
        }
        if l.fiscal_modo == 1 {
            ui.add_space(Espaco::E8);
            l.fisc.mostrar(ui);
        }
    });
    ui.add_space(Espaco::E12);
    if ui
        .add_enabled(
            !estado.lote.marcados.is_empty(),
            Botao::secundario("Ver a prévia"),
        )
        .clicked()
    {
        ver_previa(ui.ctx(), motor, sessao, estado);
    }
    if estado.lote.previa.is_some() {
        previa(ui, motor, sessao, estado);
    }
}

fn ver_previa(ctx: &egui::Context, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaEstoque) {
    let alteracao = match estado.lote.alteracao() {
        Ok(a) => a,
        Err(m) => {
            notificar(ctx, Notificacao::aviso(m));
            return;
        }
    };
    match motor.consultar(
        sessao,
        "estoque.previa_da_alteracao_em_lote.v1",
        &PreviaDaAlteracaoEmLote {
            produtos: estado.lote.ids_marcados(),
            alteracao,
        },
    ) {
        Ok(p) => estado.lote.previa = Some(p),
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

fn celula_valores(
    ui: &mut egui::Ui,
    antes: &ValoresProduto,
    depois: &ValoresProduto,
    grupos: &[(Id, String)],
) {
    let nome = |id: Id| {
        grupos
            .iter()
            .find(|(i, _)| *i == id)
            .map_or_else(|| "—".to_owned(), |(_, n)| n.clone())
    };
    let situacao = |a: bool| if a { "ativo" } else { "inativo" };
    let mut partes: Vec<String> = Vec::new();
    if antes.margem != depois.margem {
        partes.push(format!(
            "margem {} → {}",
            texto_margem(antes.margem),
            texto_margem(depois.margem)
        ));
    }
    if antes.comissao != depois.comissao {
        partes.push(format!(
            "comissão {} → {}",
            texto_margem(antes.comissao),
            texto_margem(depois.comissao)
        ));
    }
    if antes.grupo != depois.grupo {
        partes.push(format!(
            "grupo {} → {}",
            nome(antes.grupo),
            nome(depois.grupo)
        ));
    }
    if antes.ativo != depois.ativo {
        partes.push(format!(
            "{} → {}",
            situacao(antes.ativo),
            situacao(depois.ativo)
        ));
    }
    if partes.is_empty() {
        ui.add(Rotulo::interface("já está assim").cor(ui.cores().texto_fraco));
    } else {
        ui.add(Rotulo::interface(partes.join(" · ")));
    }
}

fn previa(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaEstoque) {
    let Some(linhas) = estado.lote.previa.clone() else {
        return;
    };
    let muda = linhas.iter().filter(|l| l.muda()).count();
    ui.add_space(Espaco::E12);
    ui.add(Rotulo::titulo_secao(format!(
        "Prévia: {muda} de {} {}",
        cardeal_kernel::contagem(linhas.len(), "produto", "produtos"),
        cardeal_kernel::pl(muda, "muda", "mudam")
    )));
    ui.add_space(Espaco::E8);
    let grupos = estado.est.nos_para_seletor();
    Grade::nova(vec![
        ColunaGrade::nova("Produto").largura(300.0),
        ColunaGrade::nova("Antes → depois").largura(520.0),
    ])
    .id_salt("lote-previa")
    .mostrar(ui, linhas.len(), |i, row| {
        let l = &linhas[i];
        row.col(|ui| {
            ui.add(Rotulo::interface(l.nome.clone()));
        });
        row.col(|ui| celula_valores(ui, &l.antes, &l.depois, &grupos));
    });
    ui.add_space(Espaco::E12);
    if ui
        .add_enabled(
            muda > 0,
            Botao::primario(format!(
                "Aplicar a {}",
                cardeal_kernel::contagem(muda, "produto", "produtos")
            )),
        )
        .clicked()
    {
        aplicar(ui.ctx(), motor, sessao, estado);
    }
}

pub(super) fn aplicar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    let alteracao = match estado.lote.alteracao() {
        Ok(a) => a,
        Err(m) => {
            notificar(ctx, Notificacao::aviso(m));
            return;
        }
    };
    let produtos = estado.lote.ids_marcados();
    let descricao =
        estado
            .lote
            .descricao(&alteracao, produtos.len(), &estado.est.nos_para_seletor());
    match motor.executar(
        sessao,
        "estoque.aplicar_alteracao_em_lote.v1",
        &AplicarAlteracaoEmLote {
            descricao,
            produtos,
            alteracao,
        },
    ) {
        Ok(r) => {
            let r: AlteracaoAplicada = r;
            estado.carregar(motor, sessao);
            estado.lote.carregar(motor, sessao);
            estado.lote.marcados.clear();
            notificar(
                ctx,
                Notificacao::sucesso(cardeal_kernel::contagem(
                    r.alterados,
                    "produto alterado",
                    "produtos alterados",
                )),
            );
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

fn historico(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaEstoque) {
    ui.add(Rotulo::titulo_secao("Alterações anteriores"));
    ui.add_space(Espaco::E8);
    if estado.lote.historico.is_empty() {
        ui.add(Rotulo::apoio("Nenhuma alteração em lote ainda."));
        return;
    }
    let mut desfazer: Option<Id> = None;
    let fuso = cardeal_kernel::Fuso::BRASILIA;
    Grade::nova(vec![
        ColunaGrade::nova("Quando").largura(160.0),
        ColunaGrade::nova("O que mudou").largura(420.0),
        ColunaGrade::nova("Campos").largura(160.0),
        ColunaGrade::nova("Situação").largura(130.0),
        ColunaGrade::nova("").largura(130.0),
    ])
    .com_acoes()
    .id_salt("lote-historico")
    .mostrar(ui, estado.lote.historico.len(), |i, row| {
        let h = &estado.lote.historico[i];
        row.col(|ui| {
            ui.add(Rotulo::interface(h.criado_em.formatar(fuso)));
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(h.descricao.clone()));
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(h.campos.clone()));
        });
        row.col(|ui| {
            if h.desfeita_em.is_some() {
                ui.add(Etiqueta::neutra("desfeita"));
            } else {
                ui.add(Etiqueta::positiva("aplicada"));
            }
        });
        row.col(|ui| {
            if h.pode_desfazer && ui.add(Botao::secundario("Desfazer").pequeno()).clicked() {
                desfazer = Some(h.lote);
            }
        });
    });
    if let Some(lote) = desfazer {
        match motor.executar(
            sessao,
            "estoque.desfazer_alteracao_em_lote.v1",
            &DesfazerAlteracaoEmLote { lote },
        ) {
            Ok(r) => {
                let r: AlteracaoDesfeita = r;
                estado.carregar(motor, sessao);
                estado.lote.carregar(motor, sessao);
                let ignorados = if r.ignorados > 0 {
                    format!(
                        " ({} depois {} como {})",
                        cardeal_kernel::contagem(r.ignorados, "editado", "editados"),
                        cardeal_kernel::pl(r.ignorados, "ficou", "ficaram"),
                        cardeal_kernel::pl(r.ignorados, "está", "estão")
                    )
                } else {
                    String::new()
                };
                notificar(
                    ui.ctx(),
                    Notificacao::sucesso(format!(
                        "{}{ignorados}",
                        cardeal_kernel::contagem(
                            r.restaurados,
                            "produto restaurado",
                            "produtos restaurados"
                        )
                    )),
                );
            }
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn produto(nome: &str, grupo: Id, custo: Option<i64>, ativo: bool) -> ProdutoParaLote {
        ProdutoParaLote {
            produto: Id::novo(),
            nome: nome.into(),
            grupo,
            margem: None,
            comissao: None,
            ativo,
            ncm: String::new(),
            fabricante: None,
            custo: custo.map(Dinheiro::centavos),
            tem_perfil_fiscal_proprio: false,
        }
    }

    #[test]
    fn a_grade_do_lote_ordena_pelo_cabecalho() {
        let (bebidas, alimentos) = (Id::novo(), Id::novo());
        let grupos = vec![
            (bebidas, "Bebidas".to_owned()),
            (alimentos, "Alimentos".to_owned()),
        ];
        let mut l = EstadoLote {
            produtos: vec![
                produto("Óleo de soja", alimentos, Some(900), true),
                produto("Coca 2L", bebidas, None, false),
                produto("Arroz 5kg", alimentos, Some(2500), true),
            ],
            ..EstadoLote::default()
        };
        let nomes = |l: &EstadoLote| {
            visiveis(l, &grupos)
                .iter()
                .map(|&i| l.produtos[i].nome.clone())
                .collect::<Vec<_>>()
        };
        let clicar = |l: &mut EstadoLote, coluna| {
            let _ = l.ordenacao.clicar(&cardeal_ui::organisms::RespostaGrade {
                linha_clicada: None,
                coluna_clicada: Some(coluna),
            });
        };
        assert_eq!(nomes(&l), ["Óleo de soja", "Coca 2L", "Arroz 5kg"]);
        clicar(&mut l, 1);
        assert_eq!(
            nomes(&l),
            ["Arroz 5kg", "Coca 2L", "Óleo de soja"],
            "o acento não joga para o fim"
        );
        clicar(&mut l, 5);
        assert_eq!(
            nomes(&l),
            ["Óleo de soja", "Arroz 5kg", "Coca 2L"],
            "sem custo no fim"
        );
        clicar(&mut l, 2);
        assert_eq!(nomes(&l)[2], "Coca 2L", "Alimentos antes de Bebidas");
        let coca = l.produtos[1].produto;
        l.marcados.insert(coca);
        clicar(&mut l, 0);
        assert_eq!(nomes(&l)[0], "Coca 2L", "os marcados primeiro");
    }
}
