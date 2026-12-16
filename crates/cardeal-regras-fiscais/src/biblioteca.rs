//! A **biblioteca padrão**: as operações e as regras de CFOP com que toda empresa já nasce.
//!
//! Vive no código, com versão ([`BIBLIOTECA_VERSAO`]): a empresa que já existe ganha a
//! biblioteca sem migração, e a versão nova do app traz a biblioteca nova. A empresa guarda só o
//! que é dela; para trocar uma regra daqui, grava uma regra que a `substitui`.
//!
//! Os códigos são os da especificação dos parceiros, que os marca como **ilustrativos, a
//! validar com o contador**.

use cardeal_kernel::{Id, Percentual};

use crate::modelo::{Operacao, Regra};

/// A versão da biblioteca (sobe a cada mudança de regra; vai na trilha das notas).
pub const BIBLIOTECA_VERSAO: u32 = 2;

/// As chaves estáveis das operações da biblioteca.
#[allow(missing_docs)]
pub mod chave {
    pub const VENDA: &str = "venda";
    pub const VENDA_USO_CONSUMO: &str = "venda_uso_consumo";
    pub const VENDA_CONSUMIDOR: &str = "venda_consumidor";
    pub const VENDA_PRODUCAO: &str = "venda_producao";
    pub const BONIFICACAO: &str = "bonificacao";
    pub const DEVOLUCAO_COMPRA: &str = "devolucao_compra";
    pub const TRANSFERENCIA: &str = "transferencia";
    pub const REMESSA_CONSERTO: &str = "remessa_conserto";
    pub const REMESSA_DEMONSTRACAO: &str = "remessa_demonstracao";
    pub const REMESSA_CONSIGNACAO: &str = "remessa_consignacao";
    pub const VENDA_ATIVO: &str = "venda_ativo";
    pub const COMPRA_REVENDA: &str = "compra_revenda";
    pub const COMPRA_INDUSTRIALIZACAO: &str = "compra_industrializacao";
    pub const COMPRA_USO_CONSUMO: &str = "compra_uso_consumo";
    pub const COMPRA_ATIVO: &str = "compra_ativo";
    pub const DEVOLUCAO_VENDA: &str = "devolucao_venda";
    pub const BONIFICACAO_RECEBIDA: &str = "bonificacao_recebida";
    pub const TRANSFERENCIA_RECEBIDA: &str = "transferencia_recebida";
    pub const RETORNO_CONSERTO: &str = "retorno_conserto";
    pub const RETORNO_DEMONSTRACAO: &str = "retorno_demonstracao";
    pub const AJUSTE_INVENTARIO: &str = "ajuste_inventario";
    pub const PERDA: &str = "perda";
    pub const CONSUMO_INTERNO: &str = "consumo_interno";
}

/// O id da operação da biblioteca com a `chave` — o mesmo em toda versão e em toda empresa.
#[must_use]
pub fn id_da_operacao(chave: &str) -> Id {
    let hash = blake3::hash(format!("lunno:operacao:{chave}").as_bytes());
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&hash.as_bytes()[..16]);
    Id::de_bytes(bytes)
}

use crate::modelo::{
    Condicoes, Destino, EfeitoEstoque as E, EfeitoFinanceiro as F, EstadoRegra, Finalidade,
    FonteRegra, Resultado, TipoDestinatario, TipoOperacao as T,
};

/// Os CFOPs de uma operação: interna, interna com ST e, se sai para outra UF, (contribuinte,
/// não contribuinte, com ST).
type Cfops = Option<(
    &'static str,
    &'static str,
    Option<(&'static str, &'static str, &'static str)>,
)>;

/// Uma linha da tabela de operações.
struct Linha {
    codigo: u32,
    chave: &'static str,
    nome: &'static str,
    tipo: T,
    finalidade: Finalidade,
    estoque: E,
    financeiro: F,
    atualiza_custo: bool,
    exige_referencia: bool,
    retorno: Option<&'static str>,
    /// Os CFOPs: interna, interna com ST, interestadual para contribuinte, para não
    /// contribuinte, interestadual com ST. `None` no interestadual: a operação não sai para
    /// outra UF (NFC-e). Tudo `None`: sem documento.
    cfops: Cfops,
}

#[allow(clippy::too_many_arguments)]
const fn linha(
    codigo: u32,
    chave: &'static str,
    nome: &'static str,
    tipo: T,
    finalidade: Finalidade,
    estoque: E,
    financeiro: F,
    atualiza_custo: bool,
    exige_referencia: bool,
    retorno: Option<&'static str>,
    cfops: Cfops,
) -> Linha {
    Linha {
        codigo,
        chave,
        nome,
        tipo,
        finalidade,
        estoque,
        financeiro,
        atualiza_custo,
        exige_referencia,
        retorno,
        cfops,
    }
}

use Finalidade::{Devolucao as Dev, Normal as Nor};

/// A tabela do §4.3 do desenho (`docs/superpowers/specs/2026-12-08-…-design.md`).
const TABELA: &[Linha] = &[
    linha(
        100,
        chave::VENDA,
        "Venda de mercadoria",
        T::Saida,
        Nor,
        E::Baixa,
        F::AReceber,
        false,
        false,
        None,
        Some(("5102", "5405", Some(("6102", "6108", "6404")))),
    ),
    linha(
        101,
        chave::VENDA_USO_CONSUMO,
        "Venda para uso e consumo",
        T::Saida,
        Nor,
        E::Baixa,
        F::AReceber,
        false,
        false,
        None,
        Some(("5102", "5405", Some(("6102", "6108", "6404")))),
    ),
    linha(
        102,
        chave::VENDA_CONSUMIDOR,
        "Venda a consumidor (NFC-e)",
        T::Saida,
        Nor,
        E::Baixa,
        F::AReceber,
        false,
        false,
        None,
        Some(("5102", "5405", None)),
    ),
    linha(
        103,
        chave::VENDA_PRODUCAO,
        "Venda de produção própria",
        T::Saida,
        Nor,
        E::Baixa,
        F::AReceber,
        false,
        false,
        None,
        Some(("5101", "5401", Some(("6101", "6107", "6401")))),
    ),
    linha(
        110,
        chave::BONIFICACAO,
        "Bonificação ou brinde",
        T::Saida,
        Nor,
        E::Baixa,
        F::NaoGera,
        false,
        false,
        None,
        Some(("5910", "5910", Some(("6910", "6910", "6910")))),
    ),
    linha(
        120,
        chave::DEVOLUCAO_COMPRA,
        "Devolução de compra",
        T::Saida,
        Dev,
        E::Baixa,
        F::NaoGera,
        false,
        true,
        None,
        Some(("5202", "5411", Some(("6202", "6202", "6411")))),
    ),
    linha(
        130,
        chave::TRANSFERENCIA,
        "Transferência entre filiais",
        T::Saida,
        Nor,
        E::Baixa,
        F::NaoGera,
        false,
        false,
        Some(chave::TRANSFERENCIA_RECEBIDA),
        Some(("5152", "5409", Some(("6152", "6152", "6409")))),
    ),
    linha(
        140,
        chave::REMESSA_CONSERTO,
        "Remessa para conserto",
        T::Saida,
        Nor,
        E::Baixa,
        F::NaoGera,
        false,
        false,
        Some(chave::RETORNO_CONSERTO),
        Some(("5915", "5915", Some(("6915", "6915", "6915")))),
    ),
    linha(
        141,
        chave::REMESSA_DEMONSTRACAO,
        "Remessa em demonstração",
        T::Saida,
        Nor,
        E::Baixa,
        F::NaoGera,
        false,
        false,
        Some(chave::RETORNO_DEMONSTRACAO),
        Some(("5912", "5912", Some(("6912", "6912", "6912")))),
    ),
    linha(
        142,
        chave::REMESSA_CONSIGNACAO,
        "Remessa em consignação",
        T::Saida,
        Nor,
        E::Baixa,
        F::NaoGera,
        false,
        false,
        None,
        Some(("5917", "5917", Some(("6917", "6917", "6917")))),
    ),
    linha(
        150,
        chave::VENDA_ATIVO,
        "Venda de ativo imobilizado",
        T::Saida,
        Nor,
        E::NaoMovimenta,
        F::AReceber,
        false,
        false,
        None,
        Some(("5551", "5551", Some(("6551", "6551", "6551")))),
    ),
    linha(
        200,
        chave::COMPRA_REVENDA,
        "Compra para revenda",
        T::Entrada,
        Nor,
        E::Soma,
        F::APagar,
        true,
        false,
        None,
        Some(("1102", "1403", Some(("2102", "2102", "2403")))),
    ),
    linha(
        201,
        chave::COMPRA_INDUSTRIALIZACAO,
        "Compra para industrialização",
        T::Entrada,
        Nor,
        E::Soma,
        F::APagar,
        true,
        false,
        None,
        Some(("1101", "1401", Some(("2101", "2101", "2401")))),
    ),
    linha(
        202,
        chave::COMPRA_USO_CONSUMO,
        "Compra para uso e consumo",
        T::Entrada,
        Nor,
        E::NaoMovimenta,
        F::APagar,
        false,
        false,
        None,
        Some(("1556", "1407", Some(("2556", "2556", "2407")))),
    ),
    linha(
        203,
        chave::COMPRA_ATIVO,
        "Compra de ativo imobilizado",
        T::Entrada,
        Nor,
        E::NaoMovimenta,
        F::APagar,
        false,
        false,
        None,
        Some(("1551", "1406", Some(("2551", "2551", "2406")))),
    ),
    linha(
        210,
        chave::DEVOLUCAO_VENDA,
        "Devolução de venda",
        T::Entrada,
        Dev,
        E::Soma,
        F::NaoGera,
        false,
        true,
        None,
        Some(("1202", "1411", Some(("2202", "2202", "2411")))),
    ),
    linha(
        211,
        chave::BONIFICACAO_RECEBIDA,
        "Bonificação recebida",
        T::Entrada,
        Nor,
        E::Soma,
        F::NaoGera,
        false,
        false,
        None,
        Some(("1910", "1910", Some(("2910", "2910", "2910")))),
    ),
    linha(
        212,
        chave::TRANSFERENCIA_RECEBIDA,
        "Transferência recebida",
        T::Entrada,
        Nor,
        E::Soma,
        F::NaoGera,
        true,
        false,
        None,
        Some(("1152", "1409", Some(("2152", "2152", "2409")))),
    ),
    linha(
        213,
        chave::RETORNO_CONSERTO,
        "Retorno de conserto",
        T::Entrada,
        Nor,
        E::Soma,
        F::NaoGera,
        false,
        true,
        None,
        Some(("1916", "1916", Some(("2916", "2916", "2916")))),
    ),
    linha(
        214,
        chave::RETORNO_DEMONSTRACAO,
        "Retorno de demonstração",
        T::Entrada,
        Nor,
        E::Soma,
        F::NaoGera,
        false,
        true,
        None,
        Some(("1913", "1913", Some(("2913", "2913", "2913")))),
    ),
    linha(
        300,
        chave::AJUSTE_INVENTARIO,
        "Ajuste de inventário",
        T::Interna,
        Nor,
        E::NaoMovimenta,
        F::NaoGera,
        true,
        false,
        None,
        None,
    ),
    linha(
        301,
        chave::PERDA,
        "Perda ou quebra",
        T::Interna,
        Nor,
        E::Baixa,
        F::NaoGera,
        false,
        false,
        None,
        None,
    ),
    linha(
        302,
        chave::CONSUMO_INTERNO,
        "Consumo interno",
        T::Interna,
        Nor,
        E::Baixa,
        F::NaoGera,
        false,
        false,
        None,
        None,
    ),
];

/// As operações da biblioteca, pelo código.
#[must_use]
pub fn operacoes_padrao() -> Vec<Operacao> {
    TABELA
        .iter()
        .map(|l| Operacao {
            id: id_da_operacao(l.chave),
            codigo: l.codigo,
            chave: Some(l.chave.into()),
            nome: l.nome.into(),
            tipo: l.tipo,
            finalidade: l.finalidade,
            natureza: l.nome.trim_end_matches(" (NFC-e)").into(),
            estoque: l.estoque,
            financeiro: l.financeiro,
            atualiza_custo: l.atualiza_custo,
            exige_referencia: l.exige_referencia,
            retorno: l.retorno.map(id_da_operacao),
            emite_documento: l.cfops.is_some(),
            ativa: true,
        })
        .collect()
}

/// As regras de CFOP da biblioteca (aprovadas, vigentes desde 1º/jan/2026).
#[must_use]
pub fn regras_padrao() -> Vec<Regra> {
    // 1º/jan/2026 (dias desde 1970-01-01).
    let inicio = cardeal_kernel::Data::de_dias(20_454);
    let mut regras = Vec::new();
    for l in TABELA {
        let Some((interna, interna_st, inter)) = l.cfops else {
            continue;
        };
        let op = id_da_operacao(l.chave);
        let mut regra =
            |caso: &str, cfop: &str, destino: Destino, st: bool, dest: Option<TipoDestinatario>| {
                regras.push(Regra {
                    id: format!("bib:{}:{caso}", l.chave),
                    versao: BIBLIOTECA_VERSAO,
                    condicoes: Condicoes {
                        operacao: Some(op),
                        destino: Some(destino),
                        com_st: Some(st),
                        destinatario: dest,
                        ..Condicoes::default()
                    },
                    resultado: Resultado::Cfop(cfop.into()),
                    prioridade: 0,
                    vigencia: (inicio, None),
                    estado: EstadoRegra::Aprovada,
                    substitui: None,
                    fonte: FonteRegra::Biblioteca,
                });
            };
        regra("interna", interna, Destino::Interna, false, None);
        regra("interna_st", interna_st, Destino::Interna, true, None);
        if let Some((contrib, nao_contrib, st)) = inter {
            if contrib == nao_contrib {
                regra("inter", contrib, Destino::Interestadual, false, None);
            } else {
                regra(
                    "inter_contrib",
                    contrib,
                    Destino::Interestadual,
                    false,
                    Some(TipoDestinatario::Contribuinte),
                );
                regra(
                    "inter_nao_contrib",
                    nao_contrib,
                    Destino::Interestadual,
                    false,
                    Some(TipoDestinatario::NaoContribuinte),
                );
            }
            regra("inter_st", st, Destino::Interestadual, true, None);
        }
    }
    regras.push(regra_ibs_cbs_2026());
    regras.push(regra_ibs_cbs_2027());
    regras
}

/// A regra de IBS/CBS de 2027 do regime normal: IBS de 0,05% da UF e 0,05% do município (LC
/// 214/2025, art. 344) e CBS de 10,4% — a referência de 10,5% da Resolução do Senado 61/2026
/// menos o 0,1 ponto do art. 347. Vale **só em 2027**: a resolução fixa a referência desse ano.
///
/// **A validar pelo contador**, como a de 2026: CST e `cClassTrib` são o caso comum.
#[must_use]
pub fn regra_ibs_cbs_2027() -> Regra {
    Regra {
        id: "bib:ibs_cbs:2027".into(),
        resultado: Resultado::IbsCbs(crate::IbsCbs {
            cst: "000".into(),
            cclass_trib: "000001".into(),
            aliquota_ibs_uf: Percentual::milesimos(50),
            aliquota_ibs_mun: Percentual::milesimos(50),
            aliquota_cbs: Percentual::milesimos(10_400),
        }),
        // 1º/jan/2027 até 1º/jan/2028 (exclusive).
        vigencia: (
            cardeal_kernel::Data::de_dias(20_819),
            Some(cardeal_kernel::Data::de_dias(21_184)),
        ),
        ..regra_ibs_cbs_2026()
    }
}

/// A regra de IBS/CBS de 2026 do regime normal: tributação integral (CST 000 e
/// `cClassTrib` 000001) com as alíquotas de **teste** da LC 214/2025 (CBS 0,9% e IBS 0,1%, o do município
/// 0%), para qualquer operação de saída. Vale até 31/dez/2026; a de 2027 é [`regra_ibs_cbs_2027`].
///
/// **A validar pelo contador** (spec do motor, "cuidados"): o CST e o `cClassTrib` são o caso
/// comum; produto com redução, isenção ou cesta básica vira regra por NCM ou por grupo.
#[must_use]
pub fn regra_ibs_cbs_2026() -> Regra {
    Regra {
        id: "bib:ibs_cbs:2026".into(),
        versao: BIBLIOTECA_VERSAO,
        condicoes: Condicoes {
            regime_emitente: Some(crate::Regime::Normal),
            ..Condicoes::default()
        },
        resultado: Resultado::IbsCbs(crate::IbsCbs {
            cst: "000".into(),
            cclass_trib: "000001".into(),
            aliquota_ibs_uf: Percentual::milesimos(100),
            aliquota_ibs_mun: Percentual::ZERO,
            aliquota_cbs: Percentual::milesimos(900),
        }),
        prioridade: 0,
        // 1º/jan/2026 até 1º/jan/2027 (exclusive).
        vigencia: (
            cardeal_kernel::Data::de_dias(20_454),
            Some(cardeal_kernel::Data::de_dias(20_819)),
        ),
        estado: EstadoRegra::Aprovada,
        substitui: None,
        fonte: FonteRegra::Biblioteca,
    }
}
