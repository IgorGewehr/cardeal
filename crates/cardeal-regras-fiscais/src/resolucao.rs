//! A escolha da regra: das vigentes e aprovadas cujas condições batem, a mais específica; a
//! prioridade desempata; empate total é falta.

use std::collections::HashSet;

use crate::modelo::{
    Condicoes, Contexto, Decisao, Destino, EstadoRegra, Falta, ItemDoContexto, Regra, Tributo,
};

/// Interna, interestadual ou exterior. Sem UF do destinatário (o consumidor da NFC-e), interna.
#[must_use]
pub fn destino(c: &Contexto) -> Destino {
    if c.exterior {
        Destino::Exterior
    } else if c
        .uf_destinatario
        .as_deref()
        .is_none_or(|uf| uf.eq_ignore_ascii_case(&c.uf_emitente))
    {
        Destino::Interna
    } else {
        Destino::Interestadual
    }
}

/// Quantas condições a regra tem preenchidas — o produto conta 4 e o grupo 2, para a exceção
/// de um produto sempre vencer a do grupo, e a do grupo vencer a geral.
#[must_use]
pub fn especificidade(c: &Condicoes) -> u32 {
    let um = |b: bool| u32::from(b);
    4 * um(c.produto.is_some())
        + 2 * um(c.grupo_produto.is_some())
        + um(c.operacao.is_some())
        + um(c.ncm_prefixo.is_some())
        + um(c.origem.is_some())
        + um(c.uf_origem.is_some())
        + um(c.uf_destino.is_some())
        + um(c.destino.is_some())
        + um(c.destinatario.is_some())
        + um(c.regime_emitente.is_some())
        + um(c.regime_destinatario.is_some())
        + um(c.com_st.is_some())
}

/// O CST ou CSOSN é de substituição tributária (CSOSN 201, 202, 203 e 500; CST 10, 30, 60 e 70).
#[must_use]
pub fn com_st(cst_ou_csosn: Option<&str>) -> bool {
    matches!(
        cst_ou_csosn.map(str::trim),
        Some("201" | "202" | "203" | "500" | "10" | "30" | "60" | "70")
    )
}

/// As condições em português ("interestadual, com ST, para contribuinte"); "Sempre" sem
/// nenhuma. A operação, o produto e o grupo ficam de fora: quem mostra sabe os nomes.
#[must_use]
pub fn descrever(c: &Condicoes) -> String {
    let mut partes: Vec<String> = Vec::new();
    if let Some(d) = c.destino {
        partes.push(d.nome().into());
    }
    if let Some(st) = c.com_st {
        partes.push(if st { "com ST" } else { "sem ST" }.into());
    }
    if let Some(d) = c.destinatario {
        partes.push(format!("para {}", d.nome()));
    }
    if let Some(n) = &c.ncm_prefixo {
        partes.push(format!("NCM {n}…"));
    }
    if let Some(o) = c.origem {
        partes.push(format!("origem {o}"));
    }
    if let Some(uf) = &c.uf_origem {
        partes.push(format!("saindo de {uf}"));
    }
    if let Some(uf) = &c.uf_destino {
        partes.push(format!("indo para {uf}"));
    }
    let regime = |r: crate::Regime| match r {
        crate::Regime::Simples => "Simples",
        crate::Regime::Normal => "regime normal",
    };
    if let Some(r) = c.regime_emitente {
        partes.push(format!("emitente no {}", regime(r)));
    }
    if let Some(r) = c.regime_destinatario {
        partes.push(format!("destinatário no {}", regime(r)));
    }
    if partes.is_empty() {
        "Sempre".into()
    } else {
        partes.join(", ")
    }
}

fn bate(c: &Condicoes, ctx: &Contexto, item: &ItemDoContexto) -> bool {
    let igual = |cond: Option<&str>, valor: Option<&str>| {
        cond.is_none_or(|c| valor.is_some_and(|v| v.eq_ignore_ascii_case(c)))
    };
    c.operacao.is_none_or(|o| o == ctx.operacao)
        && c.produto.is_none_or(|p| p == item.produto)
        && c.grupo_produto.is_none_or(|g| item.grupos.contains(&g))
        && c.ncm_prefixo
            .as_deref()
            .is_none_or(|n| item.ncm.starts_with(n))
        && c.origem.is_none_or(|o| o == item.origem)
        && igual(c.uf_origem.as_deref(), Some(&ctx.uf_emitente))
        && igual(c.uf_destino.as_deref(), ctx.uf_destinatario.as_deref())
        && c.destino.is_none_or(|d| d == destino(ctx))
        && c.destinatario.is_none_or(|d| d == ctx.destinatario)
        && c.regime_emitente.is_none_or(|r| r == ctx.regime_emitente)
        && c.regime_destinatario
            .is_none_or(|r| ctx.regime_destinatario == Some(r))
        && c.com_st.is_none_or(|s| s == item.com_st)
}

/// As regras que participam: as que nenhuma outra substitui.
fn participantes(regras: &[Regra]) -> impl Iterator<Item = &Regra> {
    let substituidas: HashSet<&str> = regras
        .iter()
        .filter_map(|r| r.substitui.as_deref())
        .collect();
    regras
        .iter()
        .filter(move |r| !substituidas.contains(r.id.as_str()))
}

/// A regra do `tributo` para o item.
///
/// # Errors
/// [`Falta::SemRegra`] (com a frase, que cita `nome_operacao`) ou [`Falta::Empate`].
pub fn resolver(
    regras: &[Regra],
    tributo: Tributo,
    ctx: &Contexto,
    item: &ItemDoContexto,
    nome_operacao: &str,
) -> Result<Decisao, Falta> {
    let candidatas: Vec<&Regra> = participantes(regras)
        .filter(|r| {
            r.tributo() == tributo
                && r.estado == EstadoRegra::Aprovada
                && r.vigente_em(ctx.data)
                && bate(&r.condicoes, ctx, item)
        })
        .collect();
    let chave = |r: &Regra| (especificidade(&r.condicoes), r.prioridade);
    let Some(melhor) = candidatas.iter().map(|r| chave(r)).max() else {
        return Err(Falta::SemRegra {
            frase: format!(
                "Não há regra de {} para {nome_operacao} + {} + {}",
                tributo.nome(),
                destino(ctx).nome(),
                if item.com_st { "com ST" } else { "sem ST" }
            ),
        });
    };
    let vencedoras: Vec<&Regra> = candidatas
        .into_iter()
        .filter(|r| chave(r) == melhor)
        .collect();
    if let [r] = vencedoras.as_slice() {
        Ok(Decisao {
            regra: r.id.clone(),
            versao: r.versao,
            resultado: r.resultado.clone(),
            fonte: r.fonte.clone(),
        })
    } else {
        let mut ids: Vec<String> = vencedoras.iter().map(|r| r.id.clone()).collect();
        ids.sort();
        ids.dedup();
        Err(Falta::Empate { regras: ids })
    }
}

fn cruzam(a: &Regra, b: &Regra) -> bool {
    let comeca_antes_do_fim =
        |x: &Regra, y: &Regra| y.vigencia.1.is_none_or(|fim| x.vigencia.0 < fim);
    comeca_antes_do_fim(a, b) && comeca_antes_do_fim(b, a)
}

/// A regra com que `nova` empataria (mesmo tributo, mesmas condições, mesma prioridade,
/// vigências que se cruzam, as duas aprovadas). Versões da mesma regra, a regra que `nova`
/// substitui e as que já foram substituídas não contam.
#[must_use]
pub fn conflita(nova: &Regra, existentes: &[Regra]) -> Option<String> {
    if nova.estado != EstadoRegra::Aprovada {
        return None;
    }
    participantes(existentes)
        .find(|r| {
            r.id != nova.id
                && nova.substitui.as_deref() != Some(r.id.as_str())
                && r.estado == EstadoRegra::Aprovada
                && r.tributo() == nova.tributo()
                && r.condicoes == nova.condicoes
                && r.prioridade == nova.prioridade
                && cruzam(r, nova)
        })
        .map(|r| r.id.clone())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::modelo::{FonteRegra, Regime, Resultado, TipoDestinatario};
    use cardeal_kernel::{Data, Id};
    use proptest::prelude::*;

    fn d(a: i32, m: u32, dia: u32) -> Data {
        Data::de_ymd(a, m, dia).unwrap()
    }

    fn op() -> Id {
        Id::de_bytes([7; 16])
    }

    fn regra(id: &str, cfop: &str, condicoes: Condicoes) -> Regra {
        Regra {
            id: id.into(),
            versao: 1,
            condicoes,
            resultado: Resultado::Cfop(cfop.into()),
            prioridade: 0,
            vigencia: (d(2026, 1, 1), None),
            estado: EstadoRegra::Aprovada,
            substitui: None,
            fonte: FonteRegra::Biblioteca,
        }
    }

    fn da_op() -> Condicoes {
        Condicoes {
            operacao: Some(op()),
            ..Condicoes::default()
        }
    }

    fn ctx(uf_dest: &str) -> Contexto {
        Contexto {
            operacao: op(),
            data: d(2026, 12, 8),
            uf_emitente: "SC".into(),
            regime_emitente: Regime::Simples,
            uf_destinatario: Some(uf_dest.into()),
            exterior: false,
            destinatario: TipoDestinatario::Contribuinte,
            regime_destinatario: None,
        }
    }

    fn item() -> ItemDoContexto {
        ItemDoContexto {
            produto: Id::de_bytes([1; 16]),
            grupos: vec![Id::de_bytes([3; 16]), Id::de_bytes([2; 16])],
            ncm: "22030000".into(),
            origem: 0,
            com_st: false,
        }
    }

    fn cfop(r: Result<Decisao, Falta>) -> String {
        r.unwrap().resultado.valor().to_string()
    }

    #[test]
    fn a_mais_especifica_vence() {
        let regras = [
            regra("geral", "5102", da_op()),
            regra(
                "inter",
                "6102",
                Condicoes {
                    destino: Some(Destino::Interestadual),
                    ..da_op()
                },
            ),
        ];
        let r = |uf| resolver(&regras, Tributo::Cfop, &ctx(uf), &item(), "Venda");
        assert_eq!(cfop(r("PR")), "6102");
        assert_eq!(cfop(r("SC")), "5102");
    }

    #[test]
    fn prioridade_desempata() {
        let mut a = regra(
            "a",
            "5102",
            Condicoes {
                destino: Some(Destino::Interna),
                ..da_op()
            },
        );
        let b = regra(
            "b",
            "5405",
            Condicoes {
                regime_emitente: Some(Regime::Simples),
                ..da_op()
            },
        );
        let r = resolver(
            &[a.clone(), b.clone()],
            Tributo::Cfop,
            &ctx("SC"),
            &item(),
            "Venda",
        );
        assert!(matches!(r, Err(Falta::Empate { .. })));
        a.prioridade = 1;
        assert_eq!(
            cfop(resolver(
                &[a, b],
                Tributo::Cfop,
                &ctx("SC"),
                &item(),
                "Venda"
            )),
            "5102"
        );
    }

    #[test]
    fn empate_total_e_falta() {
        let regras = [regra("a", "5102", da_op()), regra("b", "5405", da_op())];
        let r = resolver(&regras, Tributo::Cfop, &ctx("SC"), &item(), "Venda");
        let Err(Falta::Empate { mut regras }) = r else {
            panic!("{r:?}")
        };
        regras.sort();
        assert_eq!(regras, ["a", "b"]);
    }

    #[test]
    fn vigencia() {
        let mut r = regra("a", "5102", da_op());
        r.vigencia = (d(2026, 1, 1), Some(d(2027, 1, 1)));
        let mut c = ctx("SC");
        assert!(resolver(&[r.clone()], Tributo::Cfop, &c, &item(), "Venda").is_ok());
        c.data = d(2027, 1, 1);
        assert!(resolver(&[r.clone()], Tributo::Cfop, &c, &item(), "Venda").is_err());
        c.data = d(2025, 12, 31);
        assert!(resolver(&[r.clone()], Tributo::Cfop, &c, &item(), "Venda").is_err());
        r.vigencia.1 = None;
        c.data = d(2040, 1, 1);
        assert!(resolver(&[r], Tributo::Cfop, &c, &item(), "Venda").is_ok());
    }

    #[test]
    fn rascunho_e_inativa_nao_valem() {
        for estado in [EstadoRegra::Rascunho, EstadoRegra::Inativa] {
            let mut r = regra("a", "5102", da_op());
            r.estado = estado;
            assert!(resolver(&[r], Tributo::Cfop, &ctx("SC"), &item(), "Venda").is_err());
        }
    }

    #[test]
    fn substituida_sai_do_conjunto() {
        let original = regra("bib:x", "5102", da_op());
        let mut nova = regra("emp:1", "5949", da_op());
        nova.substitui = Some("bib:x".into());
        assert_eq!(
            cfop(resolver(
                &[original.clone(), nova.clone()],
                Tributo::Cfop,
                &ctx("SC"),
                &item(),
                "Venda"
            )),
            "5949"
        );
        nova.estado = EstadoRegra::Inativa;
        assert!(matches!(
            resolver(
                &[original, nova],
                Tributo::Cfop,
                &ctx("SC"),
                &item(),
                "Venda"
            ),
            Err(Falta::SemRegra { .. })
        ));
    }

    #[test]
    fn sem_regra_diz_o_que_falta() {
        let mut i = item();
        i.com_st = true;
        let r = resolver(&[], Tributo::Cfop, &ctx("PR"), &i, "Devolução de compra");
        assert_eq!(
            r,
            Err(Falta::SemRegra {
                frase: "Não há regra de CFOP para Devolução de compra + interestadual + com ST"
                    .into()
            })
        );
    }

    #[test]
    fn produto_vence_grupo() {
        assert_eq!(especificidade(&Condicoes::default()), 0);
        assert_eq!(
            especificidade(&Condicoes {
                produto: Some(op()),
                ..Condicoes::default()
            }),
            4
        );
        assert_eq!(
            especificidade(&Condicoes {
                grupo_produto: Some(op()),
                ..Condicoes::default()
            }),
            2
        );
        let todas = Condicoes {
            operacao: Some(op()),
            grupo_produto: Some(op()),
            produto: Some(op()),
            ncm_prefixo: Some("22".into()),
            origem: Some(0),
            uf_origem: Some("SC".into()),
            uf_destino: Some("PR".into()),
            destino: Some(Destino::Interna),
            destinatario: Some(TipoDestinatario::Contribuinte),
            regime_emitente: Some(Regime::Simples),
            regime_destinatario: Some(Regime::Normal),
            com_st: Some(true),
        };
        assert_eq!(especificidade(&todas), 16);
    }

    #[test]
    fn grupo_vale_para_descendentes() {
        for g in [[3; 16], [2; 16]] {
            let r = regra(
                "g",
                "5405",
                Condicoes {
                    grupo_produto: Some(Id::de_bytes(g)),
                    ..da_op()
                },
            );
            assert_eq!(
                cfop(resolver(&[r], Tributo::Cfop, &ctx("SC"), &item(), "Venda")),
                "5405"
            );
        }
        let fora = regra(
            "g",
            "5405",
            Condicoes {
                grupo_produto: Some(Id::de_bytes([9; 16])),
                ..da_op()
            },
        );
        assert!(resolver(&[fora], Tributo::Cfop, &ctx("SC"), &item(), "Venda").is_err());
    }

    #[test]
    fn ncm_por_prefixo() {
        let r = regra(
            "n",
            "5405",
            Condicoes {
                ncm_prefixo: Some("2203".into()),
                ..da_op()
            },
        );
        assert!(resolver(
            std::slice::from_ref(&r),
            Tributo::Cfop,
            &ctx("SC"),
            &item(),
            "Venda"
        )
        .is_ok());
        let mut i = item();
        i.ncm = "22040000".into();
        assert!(resolver(&[r], Tributo::Cfop, &ctx("SC"), &i, "Venda").is_err());
    }

    #[test]
    fn com_st_pelos_codigos() {
        for c in ["201", "202", "203", "500", "10", "30", "60", "70"] {
            assert!(com_st(Some(c)), "{c}");
        }
        for c in [Some("102"), Some("00"), Some("400"), None] {
            assert!(!com_st(c), "{c:?}");
        }
    }

    #[test]
    fn destino_do_contexto() {
        assert_eq!(destino(&ctx("SC")), Destino::Interna);
        assert_eq!(destino(&ctx("PR")), Destino::Interestadual);
        let mut c = ctx("PR");
        c.exterior = true;
        assert_eq!(destino(&c), Destino::Exterior);
        c.exterior = false;
        c.uf_destinatario = None;
        assert_eq!(destino(&c), Destino::Interna);
    }

    #[test]
    fn descrever_em_portugues() {
        assert_eq!(descrever(&Condicoes::default()), "Sempre");
        let c = Condicoes {
            destino: Some(Destino::Interestadual),
            com_st: Some(true),
            destinatario: Some(TipoDestinatario::Contribuinte),
            ..Condicoes::default()
        };
        assert_eq!(descrever(&c), "interestadual, com ST, para contribuinte");
    }

    #[test]
    fn conflito_no_cadastro() {
        let a = regra("a", "5102", da_op());
        let b = regra("b", "5405", da_op());
        assert_eq!(conflita(&b, std::slice::from_ref(&a)), Some("a".into()));
        let mut v2 = a.clone();
        v2.versao = 2;
        assert_eq!(
            conflita(&v2, std::slice::from_ref(&a)),
            None,
            "versão da mesma regra"
        );
        let mut sub = b.clone();
        sub.substitui = Some("a".into());
        assert_eq!(
            conflita(&sub, std::slice::from_ref(&a)),
            None,
            "a substituída"
        );
        let mut depois = b.clone();
        let mut antes = a.clone();
        antes.vigencia = (d(2026, 1, 1), Some(d(2026, 6, 1)));
        depois.vigencia = (d(2026, 6, 1), None);
        assert_eq!(
            conflita(&depois, &[antes]),
            None,
            "vigências que não se cruzam"
        );
        let mut outra_prio = b;
        outra_prio.prioridade = 1;
        assert_eq!(conflita(&outra_prio, &[a]), None);
    }

    proptest! {
        #[test]
        fn a_ordem_nao_importa(sementes in proptest::collection::vec((0u8..4, any::<bool>(), 0i32..2), 1..8), giro in 0usize..8) {
            let regras: Vec<Regra> = sementes.iter().enumerate().map(|(n, (dest, st, prio))| {
                let mut r = regra(&format!("r{n}"), &format!("5{n:03}"), Condicoes {
                    destino: match dest { 0 => None, 1 => Some(Destino::Interna), 2 => Some(Destino::Interestadual), _ => Some(Destino::Exterior) },
                    com_st: if *st { Some(false) } else { None },
                    ..da_op()
                });
                r.prioridade = *prio;
                r
            }).collect();
            let mut giradas = regras.clone();
            giradas.rotate_left(giro % regras.len());
            giradas.reverse();
            let a = resolver(&regras, Tributo::Cfop, &ctx("SC"), &item(), "Venda");
            let b = resolver(&giradas, Tributo::Cfop, &ctx("SC"), &item(), "Venda");
            let norm = |r: Result<Decisao, Falta>| match r {
                Err(Falta::Empate { mut regras }) => { regras.sort(); Err(Falta::Empate { regras }) }
                outro => outro,
            };
            prop_assert_eq!(norm(a), norm(b));
        }
    }
}
