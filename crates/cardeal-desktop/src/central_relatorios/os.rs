//! Relatórios de Ordens de serviço: a receita das peças por produto e classe, o resultado de
//! cada ordem faturada, as peças aplicadas e o resumo do período.

use cardeal_analytics::ReceitaDoProduto;
use cardeal_kernel::Dinheiro;
use mod_os::{RendimentoDasOrdens, RendimentoDoPeriodo};

use super::{consulta, dinheiro, texto, vendas, Contexto, Def};
use crate::relatorio::{Coluna, Linha, Relatorio, Valor};

pub(super) fn catalogo() -> Vec<Def> {
    vec![
        Def {
            id: "os-resultado",
            titulo: "Resultado das ordens",
            pergunta: "Quanto cada ordem faturada rendeu: receita, custo, lucro e margem?",
            permissao: "os.margem.ver",
            classe: false,
            categoria: false,
            periodo: true,
            montar: resultado,
        },
        Def {
            id: "os-pecas",
            titulo: "Peças aplicadas",
            pergunta: "Que peças foram aplicadas nas ordens, com a classe de cada uma, a receita, o custo e o markup?",
            permissao: "os.margem.ver",
            classe: true,
            categoria: false,
            periodo: true,
            montar: pecas,
        },
        Def {
            id: "os-receita-produto",
            titulo: "Receita por produto",
            pergunta: "Quanto cada produto vendido em ordens de serviço trouxe de receita?",
            permissao: "os.margem.ver",
            classe: true,
            categoria: false,
            periodo: true,
            montar: receita_por_produto,
        },
        Def {
            id: "os-resumo",
            titulo: "Resumo do período",
            pergunta: "Como foi o período nas ordens: receita de peças e de mão de obra, custos, lucro e ticket médio?",
            permissao: "os.margem.ver",
            classe: false,
            categoria: false,
            periodo: true,
            montar: resumo,
        },
    ]
}

fn rendimento(ctx: &Contexto<'_>) -> Result<RendimentoDoPeriodo, String> {
    consulta(
        ctx,
        "os.rendimento_das_ordens.v1",
        &RendimentoDasOrdens {
            periodo: ctx.periodo,
        },
    )
}

fn resultado(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let r = rendimento(ctx)?;
    let mut ordens = r.ordens.clone();
    ordens.sort_by_key(|o| std::cmp::Reverse((o.faturada_em, o.numero)));
    let mut linhas: Vec<Linha> = ordens
        .iter()
        .map(|o| {
            Linha::nova(vec![
                texto(format!("#{}", o.numero)),
                Valor::Data(o.faturada_em),
                texto(o.cliente.clone()),
                texto(o.equipamento.clone()),
                dinheiro(o.receita()),
                dinheiro(o.custo()),
                dinheiro(o.lucro()),
                texto(
                    o.margem()
                        .map_or_else(|| "—".to_owned(), |m| m.formatar_com_simbolo()),
                ),
            ])
        })
        .collect();
    if !linhas.is_empty() {
        let t = &r.totais;
        linhas.push(
            Linha::nova(vec![
                texto("Total"),
                Valor::Vazio,
                Valor::Vazio,
                Valor::Vazio,
                dinheiro(t.receita()),
                dinheiro(t.receita() - t.lucro()),
                dinheiro(t.lucro()),
                texto(
                    t.margem()
                        .map_or_else(|| "—".to_owned(), |m| m.formatar_com_simbolo()),
                ),
            ])
            .destaque(),
        );
    }
    Ok(ctx.relatorio(
        "Resultado das ordens de serviço",
        true,
        Some("Custo = peças + mão de obra + custos internos + garantia + encargos sobre a venda. Lucro = receita − custo.".to_owned()),
        vec![
            Coluna::texto("Ordem", 0.8),
            Coluna::texto("Faturada", 1.1),
            Coluna::texto("Cliente", 2.2),
            Coluna::texto("Equipamento", 2.0),
            Coluna::numero("Receita", 1.2),
            Coluna::numero("Custo", 1.2),
            Coluna::numero("Lucro", 1.2),
            Coluna::numero("Margem", 0.9),
        ],
        linhas,
    ))
}

fn pecas(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let r = rendimento(ctx)?;
    let mut v: Vec<_> = r
        .pecas
        .iter()
        .filter(|p| ctx.passa_na_classe(p.produto))
        .collect();
    v.sort_by_key(|p| std::cmp::Reverse(p.receita));
    let receita: Dinheiro = v.iter().map(|p| p.receita).sum();
    let custo: Dinheiro = v.iter().map(|p| p.custo).sum();
    let mut linhas: Vec<Linha> = v
        .iter()
        .map(|p| {
            let markup = if p.custo.e_zero() {
                "—".to_owned()
            } else {
                cardeal_kernel::Percentual::da_razao(
                    (p.receita - p.custo).em_centavos(),
                    p.custo.em_centavos(),
                )
                .formatar_com_simbolo()
            };
            Linha::nova(vec![
                texto(p.nome.clone()),
                texto(ctx.classe_do_produto(p.produto)),
                texto(p.quantidade.to_string()),
                dinheiro(p.receita),
                dinheiro(p.custo),
                texto(markup),
            ])
        })
        .collect();
    if !linhas.is_empty() {
        linhas.push(
            Linha::nova(vec![
                texto("Total"),
                Valor::Vazio,
                Valor::Vazio,
                dinheiro(receita),
                dinheiro(custo),
                Valor::Vazio,
            ])
            .destaque(),
        );
    }
    Ok(ctx.relatorio(
        "Peças aplicadas nas ordens",
        true,
        None,
        vec![
            Coluna::texto("Peça", 3.0),
            Coluna::texto("Classe", 2.4),
            Coluna::numero("Qtd.", 0.9),
            Coluna::numero("Receita", 1.3),
            Coluna::numero("Custo", 1.3),
            Coluna::numero("Markup", 1.0),
        ],
        linhas,
    ))
}

fn receita_por_produto(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let itens: Vec<ReceitaDoProduto> = consulta(
        ctx,
        "os.receita_por_produto.v1",
        &mod_os::ReceitaPorProduto {
            periodo: ctx.periodo,
        },
    )?;
    Ok(vendas::tabela_por_produto(
        ctx,
        "Receita por produto nas ordens de serviço",
        itens,
    ))
}

fn resumo(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let r = rendimento(ctx)?;
    let t = &r.totais;
    let linha = |nome: &str, v: Dinheiro| Linha::nova(vec![texto(nome), dinheiro(v)]);
    let mut linhas = vec![
        Linha::nova(vec![texto("Ordens faturadas"), texto(t.ordens.to_string())]),
        linha("Receita de peças", t.receita_pecas),
        linha("Receita de mão de obra", t.receita_mao_de_obra),
        linha("Receita total", t.receita()).destaque(),
        linha("Custo das peças", t.custo_pecas),
        linha("Custo da mão de obra", t.custo_mao_de_obra),
        linha("Custos internos", t.custos_internos),
        linha("Custo de garantia", t.custo_garantia),
        linha("Lucro bruto", t.lucro_bruto()).destaque(),
        linha("Encargos sobre a venda", t.encargos),
        linha("Lucro", t.lucro()).destaque(),
        Linha::nova(vec![
            texto("Margem"),
            texto(
                t.margem()
                    .map_or_else(|| "—".to_owned(), |m| m.formatar_com_simbolo()),
            ),
        ]),
        Linha::nova(vec![
            texto("Ticket médio"),
            t.ticket_medio().map_or(Valor::Vazio, dinheiro),
        ]),
    ];
    if t.ordens == 0 {
        linhas.clear();
    }
    Ok(ctx.relatorio(
        "Resumo das ordens de serviço",
        true,
        None,
        vec![
            Coluna::texto("Indicador", 3.0),
            Coluna::numero("Valor", 1.6),
        ],
        linhas,
    ))
}
