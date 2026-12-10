//! Relatórios de Vendas: o que vendeu por produto e por classe mercadológica, os pedidos por dia e
//! as devoluções pendentes.

use std::collections::{BTreeMap, HashMap};

use cardeal_analytics::ReceitaDoProduto;
use cardeal_kernel::{Dinheiro, Id, Quantidade};
use mod_vendas::{Devolucao, EstadoPedido, ItemPedido, PedidosRecentes};

use super::{consulta, dinheiro, participacao, texto, Contexto, Def};
use crate::relatorio::{Coluna, Linha, Relatorio, Valor};

pub(super) fn catalogo() -> Vec<Def> {
    vec![
        Def {
            id: "vendas-por-produto",
            titulo: "Vendas por produto",
            pergunta: "O que mais vendeu no período (balcão, pedidos e ordens de serviço), com a classe de cada produto?",
            permissao: "vendas.margem.ver",
            classe: true,
            categoria: false,
            periodo: true,
            montar: por_produto,
        },
        Def {
            id: "vendas-por-classe",
            titulo: "Vendas por classe",
            pergunta: "Quanto cada grupo, subgrupo e categoria da estrutura mercadológica vendeu?",
            permissao: "vendas.margem.ver",
            classe: true,
            categoria: false,
            periodo: true,
            montar: por_classe,
        },
        Def {
            id: "vendas-por-dia",
            titulo: "Pedidos por dia",
            pergunta: "Quantos pedidos e quanto vendi em cada dia do período?",
            permissao: "vendas.pedido.ver",
            classe: false,
            categoria: false,
            periodo: true,
            montar: pedidos_por_dia,
        },
        Def {
            id: "vendas-devolucoes",
            titulo: "Devoluções de venda",
            pergunta: "Que devoluções de clientes estão pendentes e quanto valem?",
            permissao: "vendas.devolucao.ver",
            classe: false,
            categoria: false,
            periodo: false,
            montar: devolucoes_pendentes,
        },
    ]
}

/// A receita dos módulos que vendem (pedidos, caixa e ordens de serviço), por produto.
/// Falhar em uma fonte não derruba as outras; só se todas falharem vira erro.
pub(super) fn receita_geral(ctx: &Contexto<'_>) -> Result<Vec<ReceitaDoProduto>, String> {
    let periodo = ctx.periodo;
    let fontes: [Option<Result<Vec<ReceitaDoProduto>, String>>; 3] = [
        ctx.sessao.concede("vendas.margem.ver").then(|| {
            consulta(
                ctx,
                "vendas.receita_por_produto.v1",
                &mod_vendas::ReceitaPorProduto { periodo },
            )
        }),
        ctx.sessao.concede("pdv.margem.ver").then(|| {
            consulta(
                ctx,
                "pdv.receita_por_produto.v1",
                &mod_pdv::ReceitaPorProduto { periodo },
            )
        }),
        ctx.sessao.concede("os.margem.ver").then(|| {
            consulta(
                ctx,
                "os.receita_por_produto.v1",
                &mod_os::ReceitaPorProduto { periodo },
            )
        }),
    ];
    let mut todos: Vec<ReceitaDoProduto> = Vec::new();
    let mut ultimo_erro = None;
    let mut ok = false;
    for f in fontes.into_iter().flatten() {
        match f {
            Ok(v) => {
                ok = true;
                todos.extend(v);
            }
            Err(e) => ultimo_erro = Some(e),
        }
    }
    match (ok, ultimo_erro) {
        (false, Some(e)) => Err(e),
        (false, None) => Err("sem permissão para ver as vendas".to_owned()),
        _ => Ok(juntar(todos)),
    }
}

/// Soma as linhas do mesmo produto.
pub(super) fn juntar(itens: Vec<ReceitaDoProduto>) -> Vec<ReceitaDoProduto> {
    let mut por: HashMap<Id, (Quantidade, Dinheiro)> = HashMap::new();
    for i in itens {
        let e = por.entry(i.produto).or_default();
        e.0 += i.quantidade;
        e.1 += i.receita;
    }
    por.into_iter()
        .map(|(produto, (quantidade, receita))| ReceitaDoProduto {
            produto,
            quantidade,
            receita,
        })
        .collect()
}

fn por_produto(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let itens = receita_geral(ctx)?;
    Ok(tabela_por_produto(ctx, "Vendas por produto", itens))
}

pub(super) fn tabela_por_produto(
    ctx: &Contexto<'_>,
    titulo: &str,
    itens: Vec<ReceitaDoProduto>,
) -> Relatorio {
    let mut linhas: Vec<ReceitaDoProduto> = itens
        .into_iter()
        .filter(|i| ctx.passa_na_classe(i.produto))
        .collect();
    linhas.sort_by_key(|i| std::cmp::Reverse(i.receita));
    let total: Dinheiro = linhas.iter().map(|i| i.receita).sum();
    let mut saida: Vec<Linha> = linhas
        .iter()
        .map(|i| {
            Linha::nova(vec![
                texto(ctx.nome_do_produto(i.produto)),
                texto(ctx.classe_do_produto(i.produto)),
                texto(i.quantidade.to_string()),
                dinheiro(i.receita),
                participacao(i.receita, total),
            ])
        })
        .collect();
    if !saida.is_empty() {
        saida.push(
            Linha::nova(vec![
                texto("Total"),
                Valor::Vazio,
                Valor::Vazio,
                dinheiro(total),
                Valor::Vazio,
            ])
            .destaque(),
        );
    }
    ctx.relatorio(
        titulo,
        true,
        None,
        vec![
            Coluna::texto("Produto", 3.2),
            Coluna::texto("Classe", 2.6),
            Coluna::numero("Qtd.", 1.0),
            Coluna::numero("Receita", 1.4),
            Coluna::numero("%", 0.8),
        ],
        saida,
    )
}

fn por_classe(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let itens = receita_geral(ctx)?;
    let soma = ctx
        .recorte
        .recorte()
        .somar(itens.iter().map(|i| (i.produto, i.receita)));
    let filtro = ctx.recorte.filtro;
    let mut linhas: Vec<Linha> = soma
        .nos
        .iter()
        .filter(|n| {
            !n.subarvore.e_zero()
                && filtro.is_none_or(|f| ctx.recorte.recorte().ancestrais(n.no.id).contains(&f))
        })
        .map(|n| {
            Linha::nova(vec![
                texto(n.no.nome.clone()),
                texto(mod_estoque::hierarquia::nome_do_nivel(n.no.nivel)),
                dinheiro(n.subarvore),
                participacao(n.subarvore, soma.total),
            ])
            .recuo(n.no.nivel.saturating_sub(1))
        })
        .collect();
    if filtro.is_none() && !soma.sem_estrutura.e_zero() {
        linhas.push(Linha::nova(vec![
            texto("Produtos sem classe"),
            Valor::Vazio,
            dinheiro(soma.sem_estrutura),
            participacao(soma.sem_estrutura, soma.total),
        ]));
    }
    if !linhas.is_empty() {
        linhas.push(
            Linha::nova(vec![
                texto("Total"),
                Valor::Vazio,
                dinheiro(soma.total),
                Valor::Vazio,
            ])
            .destaque(),
        );
    }
    Ok(ctx.relatorio(
        "Vendas por classe",
        true,
        Some("O valor de cada nível já inclui tudo o que está abaixo dele.".to_owned()),
        vec![
            Coluna::texto("Classe", 3.4),
            Coluna::texto("Nível", 1.4),
            Coluna::numero("Receita", 1.5),
            Coluna::numero("%", 0.8),
        ],
        linhas,
    ))
}

fn pedidos_por_dia(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let pedidos: Vec<ItemPedido> = consulta(ctx, "vendas.pedidos_recentes.v1", &PedidosRecentes)?;
    let mut por_dia: BTreeMap<cardeal_kernel::Data, (u32, Dinheiro)> = BTreeMap::new();
    for p in pedidos.iter().filter(|p| {
        ctx.periodo.contem(p.data)
            && matches!(
                p.estado,
                EstadoPedido::Faturado | EstadoPedido::EmEntrega | EstadoPedido::Concluido
            )
    }) {
        let e = por_dia.entry(p.data).or_default();
        e.0 += 1;
        e.1 += p.total;
    }
    let total: Dinheiro = por_dia.values().map(|v| v.1).sum();
    let n: u32 = por_dia.values().map(|v| v.0).sum();
    let mut linhas: Vec<Linha> = por_dia
        .iter()
        .rev()
        .map(|(d, (q, t))| {
            Linha::nova(vec![
                Valor::Data(*d),
                texto(q.to_string()),
                dinheiro(*t),
                dinheiro(Dinheiro::centavos(t.em_centavos() / i64::from((*q).max(1)))),
            ])
        })
        .collect();
    if !linhas.is_empty() {
        linhas.push(
            Linha::nova(vec![
                texto("Total"),
                texto(n.to_string()),
                dinheiro(total),
                dinheiro(Dinheiro::centavos(
                    total.em_centavos() / i64::from(n.max(1)),
                )),
            ])
            .destaque(),
        );
    }
    Ok(ctx.relatorio(
        "Pedidos por dia",
        true,
        Some("Pedidos faturados, em entrega e concluídos.".to_owned()),
        vec![
            Coluna::texto("Dia", 1.6),
            Coluna::numero("Pedidos", 1.0),
            Coluna::numero("Total", 1.5),
            Coluna::numero("Ticket médio", 1.5),
        ],
        linhas,
    ))
}

fn devolucoes_pendentes(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let v: Vec<Devolucao> = consulta(
        ctx,
        "vendas.devolucoes_pendentes.v1",
        &mod_vendas::DevolucoesPendentes,
    )?;
    let total: Dinheiro = v.iter().map(|d| d.valor_total).sum();
    let mut linhas: Vec<Linha> = v
        .iter()
        .map(|d| {
            Linha::nova(vec![
                Valor::Data(d.data),
                texto(format!("{:?}", d.estado)),
                texto(format!("{:?}", d.tipo)),
                texto(d.motivo.clone()),
                dinheiro(d.valor_total),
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
                dinheiro(total),
            ])
            .destaque(),
        );
    }
    Ok(ctx.relatorio(
        "Devoluções de venda pendentes",
        false,
        None,
        vec![
            Coluna::texto("Data", 1.2),
            Coluna::texto("Situação", 1.3),
            Coluna::texto("Tipo", 1.0),
            Coluna::texto("Motivo", 3.0),
            Coluna::numero("Valor", 1.3),
        ],
        linhas,
    ))
}
