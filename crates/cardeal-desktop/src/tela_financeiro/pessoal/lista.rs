//! Os lançamentos do mês em foco e o diálogo de um lançamento (pagar, excluir).

use super::*;
use cardeal_kernel::texto::{casa_por_palavras, sem_acentos};
use cardeal_ui::molecules::{dado, BarraFiltros, SeletorOpcao};
use cardeal_ui::organisms::{Dialogo, Direcao};
use std::cmp::Ordering;

/// O filtro de situação da lista.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Situacao {
    #[default]
    Todos,
    /// Ainda não pagos nem recebidos (atrasados e previstos).
    EmAberto,
    Atrasados,
    /// Pagos ou recebidos.
    Quitados,
}

/// Em que pé está o lançamento, na ordem da coluna Situação: o que pede ação primeiro.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Etapa {
    Atrasado,
    Previsto,
    Quitado,
}

fn etapa(l: &LancamentoPessoal, hoje: Data) -> Etapa {
    if l.pago() {
        Etapa::Quitado
    } else if l.vencimento < hoje {
        Etapa::Atrasado
    } else {
        Etapa::Previsto
    }
}

impl Situacao {
    fn aceita(self, etapa: Etapa) -> bool {
        match self {
            Self::Todos => true,
            Self::EmAberto => etapa != Etapa::Quitado,
            Self::Atrasados => etapa == Etapa::Atrasado,
            Self::Quitados => etapa == Etapa::Quitado,
        }
    }
}

fn sem_valor_no_fim<T: Ord>(a: Option<T>, b: Option<T>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.cmp(&b),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Os lançamentos do mês que a grade mostra: a situação, a busca (sem acento, por palavras, em
/// descrição, categoria e cartão) e a ordem do cabeçalho — Vencimento, Descrição, Categoria,
/// Parcela, Cartão (sem cartão no fim), Valor (com sinal) e Situação (atrasado primeiro).
/// Sem clique, a do mês: pelo vencimento.
fn visiveis(estado: &EstadoPessoal, hoje: Data) -> Vec<LancamentoPessoal> {
    let termo = estado.busca.trim();
    let mut itens: Vec<LancamentoPessoal> = estado
        .do_mes()
        .filter(|l| estado.situacao.aceita(etapa(l, hoje)))
        .filter(|l| {
            termo.is_empty()
                || casa_por_palavras(
                    &format!(
                        "{} {} {}",
                        l.descricao,
                        l.categoria,
                        l.cartao.as_deref().unwrap_or_default()
                    ),
                    termo,
                )
        })
        .cloned()
        .collect();
    let Some((coluna, direcao)) = estado.ordenacao.atual() else {
        return itens;
    };
    let chave = |s: &str| sem_acentos(s).to_lowercase();
    itens.sort_by(|a, b| {
        let ordem = match coluna {
            0 => a.vencimento.cmp(&b.vencimento),
            1 => chave(&a.descricao).cmp(&chave(&b.descricao)),
            2 => chave(&a.categoria).cmp(&chave(&b.categoria)),
            3 => sem_valor_no_fim(
                (a.parcelas > 1).then_some((a.parcela, a.parcelas)),
                (b.parcelas > 1).then_some((b.parcela, b.parcelas)),
            ),
            4 => sem_valor_no_fim(
                a.cartao.as_deref().map(chave),
                b.cartao.as_deref().map(chave),
            ),
            5 => valor_com_sinal(a).cmp(&valor_com_sinal(b)),
            6 => etapa(a, hoje).cmp(&etapa(b, hoje)),
            _ => Ordering::Equal,
        };
        match direcao {
            Direcao::Ascendente => ordem,
            Direcao::Descendente => ordem.reverse(),
        }
    });
    itens
}

pub(super) fn painel(ui: &mut egui::Ui, estado: &mut EstadoPessoal) {
    let hoje = Data::hoje(Fuso::BRASILIA);
    if estado.do_mes().next().is_none() {
        EstadoVazio::novo(Icone::Dinheiro, "Nada lançado neste mês.").mostrar(ui);
        return;
    }
    let mut situacao = Some(estado.situacao);
    BarraFiltros::nova(&mut estado.busca)
        .marcador("Buscar por descrição, categoria ou cartão")
        .filtro(|ui| {
            SeletorOpcao::novo("Situação", &mut situacao)
                .sem_rotulo()
                .opcao(Situacao::Todos, "Todos")
                .opcao(Situacao::EmAberto, "Em aberto")
                .opcao(Situacao::Atrasados, "Atrasados")
                .opcao(Situacao::Quitados, "Pagos e recebidos")
                .mostrar(ui);
        })
        .mostrar(ui);
    if let Some(s) = situacao {
        estado.situacao = s;
    }
    let itens = visiveis(estado, hoje);
    let (entra, sai) = itens
        .iter()
        .fold((Dinheiro::ZERO, Dinheiro::ZERO), |(e, s), l| match l.tipo {
            TipoPessoal::Receita => (e + l.valor, s),
            TipoPessoal::Despesa => (e, s + l.valor),
        });
    ui.add(Rotulo::campo(format!(
        "{} · entram {} · saem {}",
        cardeal_kernel::contagem(itens.len(), "lançamento", "lançamentos"),
        entra.formatar_com_simbolo(),
        sai.formatar_com_simbolo()
    )));
    ui.add_space(Espaco::E8);
    let resposta = Grade::nova(vec![
        ColunaGrade::nova("Vencimento").largura(110.0),
        ColunaGrade::nova("Descrição"),
        ColunaGrade::nova("Categoria").largura(150.0),
        ColunaGrade::nova("Parcela").largura(80.0),
        ColunaGrade::nova("Cartão").largura(120.0),
        ColunaGrade::nova("Valor").largura(140.0).numero(),
        ColunaGrade::nova("Situação").largura(110.0),
    ])
    .id_salt("pessoal-lancamentos")
    .selecionavel(None)
    .ordenacao(estado.ordenacao.atual())
    .vazio("Nenhum lançamento com essa busca ou situação.")
    .mostrar(ui, itens.len(), |i, row| {
        let l = &itens[i];
        row.col(|ui| {
            ui.add(Rotulo::interface(l.vencimento.to_string()));
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(l.descricao.clone()))
                .on_hover_text(l.descricao.clone());
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(l.categoria.clone()).cor(ui.cores().texto_medio));
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(l.rotulo_parcela().unwrap_or_default()));
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(l.cartao.clone().unwrap_or_default()));
        });
        row.col(|ui| {
            ui.add(ValorDinheiro::novo(valor_com_sinal(l)).por_sinal());
        });
        row.col(|ui| {
            ui.add(etiqueta_situacao(l, hoje));
        });
    });
    if let Some(i) = resposta.linha_clicada {
        estado.dlg = DlgPessoal::Ver(itens[i].id);
    }
    let _ = estado.ordenacao.clicar(&resposta);
}

pub(super) fn dialogo_ver(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoPessoal,
    id: Id,
) {
    let Some(l) = estado.lancamentos.iter().find(|l| l.id == id).cloned() else {
        estado.dlg = DlgPessoal::Fechado;
        return;
    };
    let receita = l.tipo == TipoPessoal::Receita;
    let fechar = Dialogo::nova(l.descricao.clone()).largura(520.0).mostrar(
        ctx,
        estado,
        |ui, _| {
            ui.columns(2, |c| {
                dado(&mut c[0], "Valor", &l.valor.formatar_com_simbolo());
                dado(&mut c[1], "Vencimento", &l.vencimento.to_string());
            });
            ui.columns(2, |c| {
                dado(&mut c[0], "Categoria", &l.categoria);
                dado(
                    &mut c[1],
                    "Parcela",
                    &l.rotulo_parcela().unwrap_or_else(|| "Única".to_owned()),
                );
            });
            if let Some(cartao) = &l.cartao {
                dado(ui, "Cartão", cartao);
            }
            ui.add_space(Espaco::E8);
            ui.add(etiqueta_situacao(&l, Data::hoje(Fuso::BRASILIA)));
        },
        |ui, estado| {
            let rot = match (l.pago(), receita) {
                (true, _) => "Voltar para previsto",
                (false, true) => "Marcar recebido",
                (false, false) => "Marcar pago",
            };
            if ui.add(Botao::primario(rot)).clicked() {
                estado.dlg = DlgPessoal::Fechado;
                estado.marcar(ui.ctx(), motor, sessao, vec![l.id], !l.pago());
            }
            if l.parcelas > 1
                && l.parcela < l.parcelas
                && ui
                    .add(Botao::secundario("Excluir este e os seguintes"))
                    .clicked()
            {
                excluir(ui.ctx(), motor, sessao, estado, l.id, true);
            }
            if ui.add(Botao::secundario("Excluir só este")).clicked() {
                excluir(ui.ctx(), motor, sessao, estado, l.id, false);
            }
        },
    );
    if fechar {
        estado.dlg = DlgPessoal::Fechado;
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn lancamento(
        descricao: &str,
        dia: u32,
        pago: bool,
        cartao: Option<&str>,
    ) -> LancamentoPessoal {
        let id = Id::novo();
        LancamentoPessoal {
            id,
            grupo: id,
            tipo: TipoPessoal::Despesa,
            descricao: descricao.to_owned(),
            categoria: "Casa".to_owned(),
            valor: Dinheiro::reais(100),
            vencimento: Data::de_ymd(2026, 12, dia).expect("data"),
            parcela: 1,
            parcelas: 1,
            cartao: cartao.map(str::to_owned),
            pago_em: pago.then(|| Data::de_ymd(2026, 12, 1).expect("data")),
        }
    }

    fn descricoes(itens: &[LancamentoPessoal]) -> Vec<&str> {
        itens.iter().map(|l| l.descricao.as_str()).collect()
    }

    #[test]
    fn a_lista_filtra_pela_situacao_busca_sem_acento_e_ordena_pelo_cabecalho() {
        let hoje = Data::de_ymd(2026, 12, 10).expect("data");
        let mut estado = EstadoPessoal {
            mes: Some(hoje.competencia()),
            lancamentos: vec![
                lancamento("Água", 5, false, None),
                lancamento("Mercado", 20, false, Some("Nubank")),
                lancamento("Energia", 3, true, Some("Inter")),
            ],
            ..EstadoPessoal::default()
        };
        assert_eq!(
            descricoes(&visiveis(&estado, hoje)),
            ["Água", "Mercado", "Energia"]
        );

        estado.busca = "agua".into();
        assert_eq!(descricoes(&visiveis(&estado, hoje)), ["Água"]);
        estado.busca.clear();

        estado.situacao = Situacao::EmAberto;
        assert_eq!(descricoes(&visiveis(&estado, hoje)), ["Água", "Mercado"]);
        estado.situacao = Situacao::Todos;

        let clicar = |o: &mut cardeal_ui::organisms::Ordenacao, coluna| {
            let _ = o.clicar(&cardeal_ui::organisms::RespostaGrade {
                linha_clicada: None,
                coluna_clicada: Some(coluna),
            });
        };
        clicar(&mut estado.ordenacao, 6);
        assert_eq!(
            descricoes(&visiveis(&estado, hoje)),
            ["Água", "Mercado", "Energia"],
            "atrasado, previsto, pago"
        );
        clicar(&mut estado.ordenacao, 4);
        assert_eq!(
            descricoes(&visiveis(&estado, hoje)),
            ["Energia", "Mercado", "Água"],
            "pelo cartão, sem cartão no fim"
        );
    }
}
