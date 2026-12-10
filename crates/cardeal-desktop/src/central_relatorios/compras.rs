//! Relatórios de Compras e devoluções: os pedidos, o que se compra de cada fornecedor e as
//! devoluções ao fornecedor.

use std::collections::BTreeMap;

use cardeal_kernel::Dinheiro;
use mod_compras::pedido::ResumoPedido;
use mod_compras::{DevolucaoNaLista, DevolucoesDoPeriodo, PedidosDeCompra};

use super::{consulta, dinheiro, texto, Contexto, Def};
use crate::relatorio::{Coluna, Linha, Relatorio, Valor};

pub(super) fn catalogo() -> Vec<Def> {
    vec![
        Def {
            id: "compras-pedidos",
            titulo: "Pedidos de compra",
            pergunta: "Que pedidos fiz no período, em que situação estão e quanto já chegou?",
            permissao: "compras.pedido.ver",
            classe: false,
            categoria: false,
            periodo: true,
            montar: pedidos,
        },
        Def {
            id: "compras-fornecedor",
            titulo: "Compras por fornecedor",
            pergunta: "Quanto comprei de cada fornecedor no período?",
            permissao: "compras.pedido.ver",
            classe: false,
            categoria: false,
            periodo: true,
            montar: por_fornecedor,
        },
        Def {
            id: "compras-devolucoes",
            titulo: "Devoluções ao fornecedor",
            pergunta:
                "O que devolvi aos fornecedores no período, por qual motivo e quanto foi abatido?",
            permissao: "compras.entrada.ver",
            classe: false,
            categoria: false,
            periodo: true,
            montar: devolucoes,
        },
        Def {
            id: "compras-devolucoes-fornecedor",
            titulo: "Devoluções por fornecedor",
            pergunta: "Que fornecedores mais devolvem e quanto isso representa?",
            permissao: "compras.entrada.ver",
            classe: false,
            categoria: false,
            periodo: true,
            montar: devolucoes_por_fornecedor,
        },
    ]
}

fn pedidos_do_periodo(ctx: &Contexto<'_>) -> Result<Vec<ResumoPedido>, String> {
    let v: Vec<ResumoPedido> = consulta(
        ctx,
        "compras.pedidos.v1",
        &PedidosDeCompra {
            so_em_andamento: false,
            fornecedor: None,
        },
    )?;
    Ok(v.into_iter()
        .filter(|p| ctx.periodo.contem(p.data))
        .collect())
}

fn pedidos(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let mut v = pedidos_do_periodo(ctx)?;
    v.sort_by_key(|p| std::cmp::Reverse((p.data, p.numero)));
    let total: Dinheiro = v.iter().map(|p| p.total).sum();
    let recebido: Dinheiro = v.iter().map(|p| p.recebido).sum();
    let mut linhas: Vec<Linha> = v
        .iter()
        .map(|p| {
            Linha::nova(vec![
                texto(format!("#{}", p.numero)),
                Valor::Data(p.data),
                texto(p.fornecedor_nome.clone()),
                texto(format!("{:?}", p.estado)),
                p.previsao_entrega.map_or(Valor::Vazio, Valor::Data),
                dinheiro(p.total),
                dinheiro(p.recebido),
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
                dinheiro(recebido),
            ])
            .destaque(),
        );
    }
    Ok(ctx.relatorio(
        "Pedidos de compra",
        true,
        None,
        vec![
            Coluna::texto("Pedido", 0.9),
            Coluna::texto("Data", 1.1),
            Coluna::texto("Fornecedor", 2.6),
            Coluna::texto("Situação", 1.5),
            Coluna::texto("Previsão", 1.1),
            Coluna::numero("Total", 1.2),
            Coluna::numero("Recebido", 1.2),
        ],
        linhas,
    ))
}

fn por_fornecedor(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let v = pedidos_do_periodo(ctx)?;
    let mut por: BTreeMap<String, (u32, Dinheiro, Dinheiro)> = BTreeMap::new();
    for p in v.iter().filter(|p| {
        !matches!(
            p.estado,
            mod_compras::EstadoPedido::Rascunho | mod_compras::EstadoPedido::Cancelado
        )
    }) {
        let e = por.entry(p.fornecedor_nome.clone()).or_default();
        e.0 += 1;
        e.1 += p.total;
        e.2 += p.recebido;
    }
    let mut ordem: Vec<_> = por.into_iter().collect();
    ordem.sort_by_key(|(_, (_, t, _))| std::cmp::Reverse(*t));
    let total: Dinheiro = ordem.iter().map(|(_, (_, t, _))| *t).sum();
    let n: u32 = ordem.iter().map(|(_, (q, _, _))| *q).sum();
    let mut linhas: Vec<Linha> = ordem
        .iter()
        .map(|(nome, (q, t, r))| {
            Linha::nova(vec![
                texto(nome.clone()),
                texto(q.to_string()),
                dinheiro(*t),
                dinheiro(*r),
                super::participacao(*t, total),
            ])
        })
        .collect();
    if !linhas.is_empty() {
        linhas.push(
            Linha::nova(vec![
                texto("Total"),
                texto(n.to_string()),
                dinheiro(total),
                Valor::Vazio,
                Valor::Vazio,
            ])
            .destaque(),
        );
    }
    Ok(ctx.relatorio(
        "Compras por fornecedor",
        true,
        Some(
            "Pedidos enviados, recebidos ou encerrados (rascunhos e cancelados ficam de fora)."
                .to_owned(),
        ),
        vec![
            Coluna::texto("Fornecedor", 3.0),
            Coluna::numero("Pedidos", 0.9),
            Coluna::numero("Total", 1.4),
            Coluna::numero("Recebido", 1.4),
            Coluna::numero("%", 0.8),
        ],
        linhas,
    ))
}

fn devolucoes_do_periodo(ctx: &Contexto<'_>) -> Result<Vec<DevolucaoNaLista>, String> {
    consulta(
        ctx,
        "compras.devolucoes_do_periodo.v1",
        &DevolucoesDoPeriodo {
            de: ctx.periodo.de,
            ate: ctx.periodo.ate,
        },
    )
}

fn devolucoes(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let v = devolucoes_do_periodo(ctx)?;
    let total: Dinheiro = v.iter().map(|d| d.devolucao.valor_total).sum();
    let abatido: Dinheiro = v.iter().map(|d| d.devolucao.abatido).sum();
    let mut linhas: Vec<Linha> = v
        .iter()
        .map(|d| {
            Linha::nova(vec![
                Valor::Data(d.devolucao.data),
                texto(d.fornecedor_nome.clone()),
                texto(d.numero_nota.clone()),
                texto(d.devolucao.motivo.clone()),
                dinheiro(d.devolucao.valor_total),
                dinheiro(d.devolucao.abatido),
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
                dinheiro(abatido),
            ])
            .destaque(),
        );
    }
    Ok(ctx.relatorio(
        "Devoluções ao fornecedor",
        true,
        None,
        vec![
            Coluna::texto("Data", 1.1),
            Coluna::texto("Fornecedor", 2.4),
            Coluna::texto("Nota", 1.0),
            Coluna::texto("Motivo", 2.6),
            Coluna::numero("Valor", 1.2),
            Coluna::numero("Abatido", 1.2),
        ],
        linhas,
    ))
}

fn devolucoes_por_fornecedor(ctx: &Contexto<'_>) -> Result<Relatorio, String> {
    let v = devolucoes_do_periodo(ctx)?;
    let mut por: BTreeMap<String, (u32, Dinheiro)> = BTreeMap::new();
    for d in &v {
        let e = por.entry(d.fornecedor_nome.clone()).or_default();
        e.0 += 1;
        e.1 += d.devolucao.valor_total;
    }
    let mut ordem: Vec<_> = por.into_iter().collect();
    ordem.sort_by_key(|(_, (_, t))| std::cmp::Reverse(*t));
    let total: Dinheiro = ordem.iter().map(|(_, (_, t))| *t).sum();
    let mut linhas: Vec<Linha> = ordem
        .iter()
        .map(|(nome, (q, t))| {
            Linha::nova(vec![
                texto(nome.clone()),
                texto(q.to_string()),
                dinheiro(*t),
                super::participacao(*t, total),
            ])
        })
        .collect();
    if !linhas.is_empty() {
        linhas.push(
            Linha::nova(vec![
                texto("Total"),
                Valor::Vazio,
                dinheiro(total),
                Valor::Vazio,
            ])
            .destaque(),
        );
    }
    Ok(ctx.relatorio(
        "Devoluções por fornecedor",
        true,
        None,
        vec![
            Coluna::texto("Fornecedor", 3.2),
            Coluna::numero("Devoluções", 1.0),
            Coluna::numero("Valor", 1.4),
            Coluna::numero("%", 0.8),
        ],
        linhas,
    ))
}
