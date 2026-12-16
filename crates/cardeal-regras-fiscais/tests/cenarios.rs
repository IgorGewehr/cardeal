//! Os casos de teste da biblioteca: operação + destino + destinatário + ST → CFOP esperado.
//! Roda a cada mudança na biblioteca, para um ajuste não quebrar outro caso
//! (especificação, "Casos de teste das regras"). Os CFOPs são os do §4.3 do desenho.

use cardeal_kernel::{Data, Id};
use cardeal_regras_fiscais::biblioteca::{
    chave, id_da_operacao, operacoes_padrao, regras_padrao, BIBLIOTECA_VERSAO,
};
use cardeal_regras_fiscais::{
    conflita, resolver, Contexto, Destino, FonteRegra, ItemDoContexto, Regime, TipoDestinatario,
    Tributo,
};

use Destino::{Exterior, Interestadual, Interna};
use TipoDestinatario::{ConsumidorFinal, Contribuinte, NaoContribuinte};

fn cfop(op: &str, destino: Destino, dest: TipoDestinatario, st: bool) -> Option<String> {
    let operacoes = operacoes_padrao();
    let operacao = operacoes
        .iter()
        .find(|o| o.chave.as_deref() == Some(op))
        .unwrap_or_else(|| panic!("operação {op}"));
    let ctx = Contexto {
        operacao: operacao.id,
        data: Data::de_ymd(2026, 12, 8).unwrap(),
        uf_emitente: "SC".into(),
        regime_emitente: Regime::Simples,
        uf_destinatario: Some(if destino == Interna { "SC" } else { "PR" }.into()),
        exterior: destino == Exterior,
        destinatario: dest,
        regime_destinatario: None,
    };
    let item = ItemDoContexto {
        produto: Id::de_bytes([1; 16]),
        grupos: vec![],
        ncm: "22030000".into(),
        origem: 0,
        com_st: st,
    };
    resolver(&regras_padrao(), Tributo::Cfop, &ctx, &item, &operacao.nome)
        .ok()
        .map(|d| d.resultado.valor().to_string())
}

/// (operação, interna, interna ST, inter. contribuinte, inter. não contribuinte, inter. ST)
const TABELA: &[(&str, &str, &str, &str, &str, &str)] = &[
    (chave::VENDA, "5102", "5405", "6102", "6108", "6404"),
    (
        chave::VENDA_USO_CONSUMO,
        "5102",
        "5405",
        "6102",
        "6108",
        "6404",
    ),
    (
        chave::VENDA_PRODUCAO,
        "5101",
        "5401",
        "6101",
        "6107",
        "6401",
    ),
    (chave::BONIFICACAO, "5910", "5910", "6910", "6910", "6910"),
    (
        chave::DEVOLUCAO_COMPRA,
        "5202",
        "5411",
        "6202",
        "6202",
        "6411",
    ),
    (chave::TRANSFERENCIA, "5152", "5409", "6152", "6152", "6409"),
    (
        chave::REMESSA_CONSERTO,
        "5915",
        "5915",
        "6915",
        "6915",
        "6915",
    ),
    (
        chave::REMESSA_DEMONSTRACAO,
        "5912",
        "5912",
        "6912",
        "6912",
        "6912",
    ),
    (
        chave::REMESSA_CONSIGNACAO,
        "5917",
        "5917",
        "6917",
        "6917",
        "6917",
    ),
    (chave::VENDA_ATIVO, "5551", "5551", "6551", "6551", "6551"),
    (
        chave::COMPRA_REVENDA,
        "1102",
        "1403",
        "2102",
        "2102",
        "2403",
    ),
    (
        chave::COMPRA_INDUSTRIALIZACAO,
        "1101",
        "1401",
        "2101",
        "2101",
        "2401",
    ),
    (
        chave::COMPRA_USO_CONSUMO,
        "1556",
        "1407",
        "2556",
        "2556",
        "2407",
    ),
    (chave::COMPRA_ATIVO, "1551", "1406", "2551", "2551", "2406"),
    (
        chave::DEVOLUCAO_VENDA,
        "1202",
        "1411",
        "2202",
        "2202",
        "2411",
    ),
    (
        chave::BONIFICACAO_RECEBIDA,
        "1910",
        "1910",
        "2910",
        "2910",
        "2910",
    ),
    (
        chave::TRANSFERENCIA_RECEBIDA,
        "1152",
        "1409",
        "2152",
        "2152",
        "2409",
    ),
    (
        chave::RETORNO_CONSERTO,
        "1916",
        "1916",
        "2916",
        "2916",
        "2916",
    ),
    (
        chave::RETORNO_DEMONSTRACAO,
        "1913",
        "1913",
        "2913",
        "2913",
        "2913",
    ),
];

#[test]
fn cada_celula_da_tabela() {
    for &(op, interna, interna_st, contrib, nao_contrib, inter_st) in TABELA {
        let casos = [
            (Interna, Contribuinte, false, interna),
            (Interna, NaoContribuinte, false, interna),
            (Interna, Contribuinte, true, interna_st),
            (Interestadual, Contribuinte, false, contrib),
            (Interestadual, NaoContribuinte, false, nao_contrib),
            (Interestadual, Contribuinte, true, inter_st),
            (Interestadual, NaoContribuinte, true, inter_st),
        ];
        for (destino, dest, st, esperado) in casos {
            assert_eq!(
                cfop(op, destino, dest, st).as_deref(),
                Some(esperado),
                "{op} {destino:?} {dest:?} st={st}"
            );
        }
        assert_eq!(
            cfop(op, Exterior, Contribuinte, false),
            None,
            "{op} exterior"
        );
    }
}

#[test]
fn nfce_so_interna() {
    assert_eq!(
        cfop(chave::VENDA_CONSUMIDOR, Interna, ConsumidorFinal, false).as_deref(),
        Some("5102")
    );
    assert_eq!(
        cfop(chave::VENDA_CONSUMIDOR, Interna, ConsumidorFinal, true).as_deref(),
        Some("5405")
    );
    assert_eq!(
        cfop(
            chave::VENDA_CONSUMIDOR,
            Interestadual,
            ConsumidorFinal,
            false
        ),
        None
    );
}

#[test]
fn internas_sem_documento() {
    for op in [
        chave::AJUSTE_INVENTARIO,
        chave::PERDA,
        chave::CONSUMO_INTERNO,
    ] {
        let o = operacoes_padrao()
            .into_iter()
            .find(|o| o.chave.as_deref() == Some(op))
            .unwrap();
        assert!(!o.emite_documento, "{op}");
        assert_eq!(cfop(op, Interna, Contribuinte, false), None);
    }
}

#[test]
fn as_23_operacoes_com_os_codigos() {
    let ops = operacoes_padrao();
    assert_eq!(ops.len(), 23);
    let codigo = |c: &str| {
        ops.iter()
            .find(|o| o.chave.as_deref() == Some(c))
            .unwrap()
            .codigo
    };
    assert_eq!(codigo(chave::VENDA), 100);
    assert_eq!(codigo(chave::VENDA_CONSUMIDOR), 102);
    assert_eq!(codigo(chave::DEVOLUCAO_COMPRA), 120);
    assert_eq!(codigo(chave::TRANSFERENCIA), 130);
    assert_eq!(codigo(chave::DEVOLUCAO_VENDA), 210);
    assert_eq!(codigo(chave::CONSUMO_INTERNO), 302);
    let mut codigos: Vec<u32> = ops.iter().map(|o| o.codigo).collect();
    codigos.dedup();
    assert_eq!(codigos.len(), 23, "códigos únicos e em ordem");
    let devolucao = ops
        .iter()
        .find(|o| o.chave.as_deref() == Some(chave::DEVOLUCAO_COMPRA))
        .unwrap();
    assert!(devolucao.exige_referencia);
    assert_eq!(devolucao.natureza, "Devolução de compra");
}

#[test]
fn biblioteca_sem_empate() {
    let regras = regras_padrao();
    for r in &regras {
        assert_eq!(conflita(r, &regras), None, "{}", r.id);
        assert_eq!(r.fonte, FonteRegra::Biblioteca);
        assert_eq!(r.versao, BIBLIOTECA_VERSAO);
        // As de CFOP valem sem data final; as de IBS/CBS, cada uma no seu ano.
        let ano = |a| Data::de_ymd(a, 1, 1).unwrap();
        let esperada = match r.id.as_str() {
            "bib:ibs_cbs:2026" => (ano(2026), Some(ano(2027))),
            "bib:ibs_cbs:2027" => (ano(2027), Some(ano(2028))),
            _ => (ano(2026), None),
        };
        assert_eq!(r.vigencia, esperada, "{}", r.id);
        assert!(r.id.starts_with("bib:"), "{}", r.id);
    }
    let mut ids: Vec<&str> = regras.iter().map(|r| r.id.as_str()).collect();
    ids.sort_unstable();
    let n = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), n, "ids únicos");
}

#[test]
fn ids_estaveis() {
    assert_eq!(
        id_da_operacao(chave::DEVOLUCAO_COMPRA),
        id_da_operacao(chave::DEVOLUCAO_COMPRA)
    );
    assert_ne!(
        id_da_operacao(chave::DEVOLUCAO_COMPRA),
        id_da_operacao(chave::VENDA)
    );
    let venda = operacoes_padrao()
        .into_iter()
        .find(|o| o.chave.as_deref() == Some(chave::VENDA))
        .unwrap();
    assert_eq!(venda.id, id_da_operacao(chave::VENDA));
}
