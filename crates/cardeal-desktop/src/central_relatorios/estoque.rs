//! Relatórios de Estoque: a posição valorizada, o estoque por classe, a curva ABC e a reposição.

use cardeal_kernel::{Arredondamento, Dinheiro};
use mod_estoque::analise::{ClasseAbc, ItemDeAnalise};
use mod_estoque::{
    AnaliseDeEstoque, ItemAbaixoDoPontoPedido, ItemProdutoComSaldo, ProdutosAbaixoDoPontoPedido,
    ProdutosComSaldo,
};

use super::{consulta, dinheiro, participacao, texto, Contexto, Def};
use crate::relatorio::{Coluna, Linha, Relatorio, Valor};

pub(super) fn catalogo() -> Vec<Def> {
    vec![
        Def {
            id: "estoque-posicao",
            titulo: "Posição do estoque",
            pergunta: "O que tenho em estoque agora, quanto custou e quanto isso vale?",
            permissao: "estoque.produto.ver",
            classe: true,
            categoria: false,
            periodo: false,
            montar: posicao,
        },
        Def {
            id: "estoque-por-classe",
            titulo: "Estoque por classe",
            pergunta: "Quanto dinheiro está parado em cada grupo, subgrupo e categoria?",
            permissao: "estoque.produto.ver",
            classe: true,
            categoria: false,
            periodo: false,
            montar: por_classe,
        },
        Def {
            id: "estoque-abc",
            titulo: "Curva ABC",
            pergunta: "Quais produtos concentram a saída do período (A = 80% do valor) e quanto de cobertura tenho?",
            permissao: "estoque.abc.ver",
            classe: true,
            categoria: false,
            periodo: true,
            montar: curva_abc,
        },
        Def {
            id: "estoque-reposicao",
            titulo: "Reposição",
            pergunta: "O que está abaixo do ponto de pedido e precisa ser comprado?",
            permissao: "estoque.compra_sugerida.ver",
            classe: true,
            categoria: false,
            periodo: false,
            montar: reposicao,
        },
    ]
}

fn saldos(ctx: &Contexto<'_>) -> Result<Vec<(ItemProdutoComSaldo, Dinheiro)>, String> {
    let v: Vec<ItemProdutoComSaldo> =
        consulta(ctx, "estoque.produtos_com_saldo.v1", &ProdutosComSaldo)?;
    Ok(v.into_iter()
        .filter(|p| ctx.passa_na_classe(p.produto))
        .map(|p| {
            let valor = Dinheiro::de_total(p.disponivel, p.custo_medio, Arredondamento::MeioAcima);
            (p, valor)
        })
        .collect())
}

fn posicao(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let mut v = saldos(ctx)?;
    v.retain(|(p, _)| !p.disponivel.e_zero() || !p.reservado.e_zero());
    v.sort_by_key(|(_, valor)| std::cmp::Reverse(*valor));
    let total: Dinheiro = v.iter().map(|(_, x)| *x).sum();
    let mut linhas: Vec<Linha> = v
        .iter()
        .map(|(p, valor)| {
            Linha::nova(vec![
                texto(p.nome.clone()),
                texto(ctx.classe_do_produto(p.produto)),
                texto(p.disponivel.to_string()),
                texto(p.reservado.to_string()),
                texto(p.custo_medio.to_string()),
                dinheiro(*valor),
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
    Ok(ctx.relatorio(
        "Posição do estoque",
        false,
        Some("Valor = disponível × custo médio.".to_owned()),
        vec![
            Coluna::texto("Produto", 3.2),
            Coluna::texto("Classe", 2.4),
            Coluna::numero("Disponível", 1.1),
            Coluna::numero("Reservado", 1.0),
            Coluna::numero("Custo médio", 1.2),
            Coluna::numero("Valor", 1.3),
        ],
        linhas,
    ))
}

fn por_classe(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let v = saldos(ctx)?;
    let soma = ctx
        .recorte
        .recorte()
        .somar(v.iter().map(|(p, valor)| (p.produto, *valor)));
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
        "Estoque por classe",
        false,
        Some("O valor de cada nível já inclui tudo o que está abaixo dele.".to_owned()),
        vec![
            Coluna::texto("Classe", 3.4),
            Coluna::texto("Nível", 1.4),
            Coluna::numero("Valor em estoque", 1.6),
            Coluna::numero("%", 0.8),
        ],
        linhas,
    ))
}

fn curva_abc(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let dias = u32::try_from(ctx.periodo.dias().max(7)).unwrap_or(7);
    let v: Vec<ItemDeAnalise> = consulta(
        ctx,
        "estoque.analise_de_estoque.v1",
        &AnaliseDeEstoque { dias },
    )?;
    let mut itens: Vec<&ItemDeAnalise> = v
        .iter()
        .filter(|i| ctx.passa_na_classe(i.produto))
        .collect();
    itens.sort_by_key(|i| std::cmp::Reverse(i.valor_saidas));
    let linhas: Vec<Linha> = itens
        .iter()
        .filter(|i| !i.valor_saidas.e_zero() || !i.saldo.e_zero())
        .map(|i| {
            Linha::nova(vec![
                texto(i.nome.clone()),
                texto(ctx.classe_do_produto(i.produto)),
                texto(match i.classe {
                    ClasseAbc::A => "A",
                    ClasseAbc::B => "B",
                    ClasseAbc::C => "C",
                    _ => "Sem giro",
                }),
                texto(i.saidas.to_string()),
                dinheiro(i.valor_saidas),
                texto(i.acumulada.formatar_com_simbolo()),
                texto(i.saldo.to_string()),
                texto(
                    i.cobertura_dias
                        .map_or_else(|| "—".to_owned(), |d| format!("{d} dias")),
                ),
            ])
        })
        .collect();
    Ok(ctx.relatorio(
        "Curva ABC do estoque",
        true,
        Some(format!(
            "Saídas dos últimos {dias} dias (a janela mínima é de 7). A = os poucos itens que respondem por 80% do valor; B, até 95%; C, o resto."
        )),
        vec![
            Coluna::texto("Produto", 3.0),
            Coluna::texto("Classe", 2.2),
            Coluna::texto("ABC", 0.6),
            Coluna::numero("Saídas", 0.9),
            Coluna::numero("Valor das saídas", 1.4),
            Coluna::numero("% acumulado", 1.1),
            Coluna::numero("Saldo", 0.9),
            Coluna::numero("Cobertura", 1.0),
        ],
        linhas,
    ))
}

fn reposicao(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let v: Vec<ItemAbaixoDoPontoPedido> = consulta(
        ctx,
        "estoque.produtos_abaixo_do_ponto_pedido.v1",
        &ProdutosAbaixoDoPontoPedido,
    )?;
    let linhas: Vec<Linha> = v
        .iter()
        .filter(|i| ctx.passa_na_classe(i.produto))
        .map(|i| {
            Linha::nova(vec![
                texto(i.nome.clone()),
                texto(ctx.classe_do_produto(i.produto)),
                texto(i.disponivel.to_string()),
                texto(i.ponto_pedido.to_string()),
                texto(
                    i.estoque_minimo
                        .map_or_else(|| "—".to_owned(), |m| m.to_string()),
                ),
            ])
        })
        .collect();
    Ok(ctx.relatorio(
        "Reposição de estoque",
        false,
        None,
        vec![
            Coluna::texto("Produto", 3.2),
            Coluna::texto("Classe", 2.6),
            Coluna::numero("Disponível", 1.1),
            Coluna::numero("Ponto de pedido", 1.3),
            Coluna::numero("Mínimo", 1.0),
        ],
        linhas,
    ))
}
