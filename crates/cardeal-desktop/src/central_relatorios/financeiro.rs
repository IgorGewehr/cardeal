//! Relatórios do Financeiro: o que entrou e saiu no período, o resultado por categoria do plano de
//! contas (a ordem de serviço entra em "Serviços", a venda em "Vendas"…) e as contas em aberto.

use std::collections::{BTreeMap, HashMap};

use cardeal_kernel::{Dinheiro, Id};
use cardeal_ledger::Contraparte;
use mod_clientes::{Papel, PessoasPorPapel};
use mod_financeiro::relatorios::{
    por_faixa, FaixaDeVencimento, ItemBaixaNoPeriodo, PagamentosNoPeriodo, RecebimentosNoPeriodo,
};
use mod_financeiro::{
    Categorias, ItemTituloEmAberto, TitulosAPagarEmAberto, TitulosAReceberEmAberto,
};

use super::{consulta, dinheiro, texto, Contexto, Def};
use crate::relatorio::{Coluna, Linha, Relatorio, Valor};

pub(super) fn catalogo() -> Vec<Def> {
    vec![
        Def {
            id: "fin-categoria",
            titulo: "Resultado por categoria",
            pergunta: "O que entrou e saiu em cada categoria do plano de contas (serviços, vendas, compras, aluguel…)?",
            permissao: "financeiro.receber.ver",
            classe: false,
            categoria: true,
            periodo: true,
            montar: por_categoria,
        },
        Def {
            id: "fin-recebimentos",
            titulo: "Recebimentos",
            pergunta: "O que recebi no período, de quem, e em que categoria entrou?",
            permissao: "financeiro.receber.ver",
            classe: false,
            categoria: true,
            periodo: true,
            montar: recebimentos,
        },
        Def {
            id: "fin-pagamentos",
            titulo: "Pagamentos",
            pergunta: "O que paguei no período, a quem, e em que categoria saiu?",
            permissao: "financeiro.pagar.ver",
            classe: false,
            categoria: true,
            periodo: true,
            montar: pagamentos,
        },
        Def {
            id: "fin-abertos",
            titulo: "Contas em aberto",
            pergunta: "Quanto tenho a receber e a pagar, por faixa de vencimento?",
            permissao: "financeiro.receber.ver",
            classe: false,
            categoria: false,
            periodo: false,
            montar: em_aberto,
        },
    ]
}

fn nomes(ctx: &Contexto<'_>) -> HashMap<Id, String> {
    let mut m = HashMap::new();
    for papel in [Papel::Cliente, Papel::Fornecedor] {
        if let Ok(v) = ctx.motor.consultar(
            ctx.sessao,
            "clientes.pessoas_por_papel.v1",
            &PessoasPorPapel { papel, busca: None },
        ) {
            m.extend(v.into_iter().map(|p| (p.pessoa, p.nome)));
        }
    }
    m
}

fn nome_da(c: &Option<Contraparte>, nomes: &HashMap<Id, String>) -> String {
    let Some(c) = c else { return "—".to_owned() };
    let id = match c {
        Contraparte::Cliente(i)
        | Contraparte::Fornecedor(i)
        | Contraparte::Funcionario(i)
        | Contraparte::Socio(i)
        | Contraparte::Outro(i) => *i,
    };
    nomes.get(&id).cloned().unwrap_or_else(|| "—".to_owned())
}

fn categorias(ctx: &Contexto<'_>) -> HashMap<Id, String> {
    ctx.motor
        .consultar(ctx.sessao, "financeiro.categorias.v1", &Categorias)
        .unwrap_or_default()
        .into_iter()
        .map(|c| (c.id, c.nome))
        .collect()
}

fn nome_categoria(c: Option<Id>, cats: &HashMap<Id, String>) -> String {
    c.and_then(|i| cats.get(&i).cloned())
        .unwrap_or_else(|| "Sem categoria".to_owned())
}

fn baixas(ctx: &Contexto<'_>, receber: bool) -> Result<Vec<ItemBaixaNoPeriodo>, String> {
    let v: Vec<ItemBaixaNoPeriodo> = if receber {
        consulta(
            ctx,
            "financeiro.recebimentos_no_periodo.v1",
            &RecebimentosNoPeriodo {
                periodo: ctx.periodo,
            },
        )?
    } else {
        consulta(
            ctx,
            "financeiro.pagamentos_no_periodo.v1",
            &PagamentosNoPeriodo {
                periodo: ctx.periodo,
            },
        )?
    };
    Ok(v.into_iter()
        .filter(|b| ctx.categoria.is_none_or(|c| b.categoria == Some(c)))
        .collect())
}

fn lista(ctx: &Contexto<'_>, receber: bool) -> Result<Relatorio, String> {
    let mut v = baixas(ctx, receber)?;
    v.sort_by_key(|b| std::cmp::Reverse(b.data));
    let nomes = nomes(ctx);
    let cats = categorias(ctx);
    let total: Dinheiro = v.iter().map(|b| b.valor).sum();
    let mut linhas: Vec<Linha> = v
        .iter()
        .map(|b| {
            Linha::nova(vec![
                Valor::Data(b.data),
                texto(nome_da(&b.contraparte, &nomes)),
                texto(b.descricao.clone().unwrap_or_default()),
                texto(origem(&b.origem_modulo)),
                texto(nome_categoria(b.categoria, &cats)),
                dinheiro(b.valor),
            ])
        })
        .collect();
    if !linhas.is_empty() {
        linhas.push(
            Linha::nova(vec![
                texto("Total"),
                Valor::Vazio,
                Valor::Vazio,
                Valor::Vazio,
                Valor::Vazio,
                dinheiro(total),
            ])
            .destaque(),
        );
    }
    let (titulo, quem) = if receber {
        ("Recebimentos do período", "Cliente")
    } else {
        ("Pagamentos do período", "Fornecedor")
    };
    Ok(ctx.relatorio(
        titulo,
        true,
        None,
        vec![
            Coluna::texto("Data", 1.0),
            Coluna::texto(quem, 2.2),
            Coluna::texto("Descrição", 2.6),
            Coluna::texto("Origem", 1.2),
            Coluna::texto("Categoria", 1.8),
            Coluna::numero("Valor", 1.2),
        ],
        linhas,
    ))
}

fn recebimentos(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    lista(ctx, true)
}

fn pagamentos(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    lista(ctx, false)
}

/// O módulo de origem do título, em português.
fn origem(modulo: &str) -> &str {
    match modulo {
        "os" => "Ordem de serviço",
        "vendas" => "Venda",
        "pdv" => "Caixa",
        "compras" => "Compra",
        "financeiro" => "Lançamento",
        "alugueis" => "Aluguel",
        outro => outro,
    }
}

fn por_categoria(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let cats = categorias(ctx);
    let mut por: BTreeMap<String, (Dinheiro, Dinheiro)> = BTreeMap::new();
    if ctx.sessao.concede("financeiro.receber.ver") {
        for b in baixas(ctx, true)? {
            por.entry(nome_categoria(b.categoria, &cats)).or_default().0 += b.valor;
        }
    }
    if ctx.sessao.concede("financeiro.pagar.ver") {
        for b in baixas(ctx, false)? {
            por.entry(nome_categoria(b.categoria, &cats)).or_default().1 += b.valor;
        }
    }
    let entradas: Dinheiro = por.values().map(|v| v.0).sum();
    let saidas: Dinheiro = por.values().map(|v| v.1).sum();
    let mut linhas: Vec<Linha> = por
        .iter()
        .map(|(n, (e, s))| {
            Linha::nova(vec![
                texto(n.clone()),
                dinheiro(*e),
                dinheiro(*s),
                dinheiro(*e - *s),
            ])
        })
        .collect();
    if !linhas.is_empty() {
        linhas.push(
            Linha::nova(vec![
                texto("Total"),
                dinheiro(entradas),
                dinheiro(saidas),
                dinheiro(entradas - saidas),
            ])
            .destaque(),
        );
    }
    Ok(ctx.relatorio(
        "Resultado por categoria",
        true,
        Some("Regime de caixa: o que de fato entrou e saiu no período.".to_owned()),
        vec![
            Coluna::texto("Categoria", 3.2),
            Coluna::numero("Entradas", 1.4),
            Coluna::numero("Saídas", 1.4),
            Coluna::numero("Saldo", 1.4),
        ],
        linhas,
    ))
}

fn em_aberto(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let receber: Vec<ItemTituloEmAberto> = if ctx.sessao.concede("financeiro.receber.ver") {
        consulta(
            ctx,
            "financeiro.titulos_a_receber_em_aberto.v1",
            &TitulosAReceberEmAberto,
        )?
    } else {
        Vec::new()
    };
    let pagar: Vec<ItemTituloEmAberto> = if ctx.sessao.concede("financeiro.pagar.ver") {
        consulta(
            ctx,
            "financeiro.titulos_a_pagar_em_aberto.v1",
            &TitulosAPagarEmAberto,
        )?
    } else {
        Vec::new()
    };
    let fr = por_faixa(&receber, ctx.hoje);
    let fp = por_faixa(&pagar, ctx.hoje);
    let mut linhas = Vec::new();
    let mut tr = Dinheiro::ZERO;
    let mut tp = Dinheiro::ZERO;
    for f in FaixaDeVencimento::TODAS {
        let r = fr
            .iter()
            .find(|x| x.faixa == f)
            .map_or(Dinheiro::ZERO, |x| x.total);
        let p = fp
            .iter()
            .find(|x| x.faixa == f)
            .map_or(Dinheiro::ZERO, |x| x.total);
        tr += r;
        tp += p;
        linhas.push(Linha::nova(vec![
            texto(f.rotulo()),
            dinheiro(r),
            dinheiro(p),
            dinheiro(r - p),
        ]));
    }
    linhas.push(
        Linha::nova(vec![
            texto("Total em aberto"),
            dinheiro(tr),
            dinheiro(tp),
            dinheiro(tr - tp),
        ])
        .destaque(),
    );
    Ok(ctx.relatorio(
        "Contas em aberto",
        false,
        Some("Saldo em aberto de cada parcela, agrupado pela situação do vencimento.".to_owned()),
        vec![
            Coluna::texto("Vencimento", 2.4),
            Coluna::numero("A receber", 1.4),
            Coluna::numero("A pagar", 1.4),
            Coluna::numero("Diferença", 1.4),
        ],
        linhas,
    ))
}
