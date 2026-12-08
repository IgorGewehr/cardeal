//! A ponte entre a nota e o motor de regras: o [`Contexto`] a partir do emitente e do
//! destinatário, o [`ItemDoContexto`] a partir do produto, e as regras que o **cadastro do
//! produto** ainda carrega (os campos antigos de CFOP de saída, que continuam valendo como
//! regra do produto — desenho §4.5).

use cardeal_fiscal::{Crt, Destinatario, Emitente, IndicadorIe};
use cardeal_kernel::Data;
use cardeal_regras_fiscais::biblioteca::chave;
use cardeal_regras_fiscais::{
    Condicoes, Contexto, Destino, EstadoRegra, FonteRegra, ItemDoContexto, Operacao, Regime, Regra,
    Resultado, TipoDestinatario,
};
use mod_estoque::ProdutoParaNota;

/// O regime do motor a partir do CRT.
#[must_use]
pub fn regime(crt: Crt) -> Regime {
    if crt.e_simples() {
        Regime::Simples
    } else {
        Regime::Normal
    }
}

/// O tipo do destinatário pelo indicador da IE.
#[must_use]
pub fn tipo_do_destinatario(d: &Destinatario) -> TipoDestinatario {
    match d.indicador_ie {
        IndicadorIe::Contribuinte => TipoDestinatario::Contribuinte,
        IndicadorIe::Isento | IndicadorIe::NaoContribuinte => TipoDestinatario::NaoContribuinte,
    }
}

/// O contexto da nota. Sem destinatário: o consumidor final, na UF da empresa (NFC-e).
#[must_use]
pub fn contexto(
    emitente: &Emitente,
    destinatario: Option<&Destinatario>,
    operacao: &Operacao,
    data: Data,
) -> Contexto {
    Contexto {
        operacao: operacao.id,
        data,
        uf_emitente: emitente.endereco.uf.sigla().into(),
        regime_emitente: regime(emitente.crt),
        uf_destinatario: destinatario.map(|d| d.endereco.uf.sigla().to_string()),
        exterior: false,
        destinatario: destinatario.map_or(TipoDestinatario::ConsumidorFinal, tipo_do_destinatario),
        regime_destinatario: None,
    }
}

/// O item do contexto: o NCM (só dígitos), a origem do perfil e se tem ST.
#[must_use]
pub fn item_do_contexto(p: &ProdutoParaNota, ncm: &str, com_st: bool) -> ItemDoContexto {
    ItemDoContexto {
        produto: p.id,
        grupos: p.grupos.clone(),
        ncm: ncm.chars().filter(char::is_ascii_digit).collect(),
        origem: p.fiscal.origem.unwrap_or(0),
        com_st,
    }
}

/// O CFOP de saída para outra UF a partir do interno — o que o cadastro antigo fazia quando
/// só o CFOP de dentro da UF estava preenchido: o `5` vira `6`, e o `5405` vira `6404`.
fn interestadual_do_interno(cfop: &str) -> String {
    match cfop {
        "5405" => "6404".to_string(),
        c if c.starts_with('5') => format!("6{}", &c[1..]),
        c => c.to_string(),
    }
}

/// As regras que o cadastro do produto (ou do grupo dele) ainda carrega: só nas operações de
/// venda (100 e a NFC-e). Valem como uma regra do produto: vencem a biblioteca.
#[must_use]
pub fn regras_do_cadastro(p: &ProdutoParaNota, operacao: &Operacao) -> Vec<Regra> {
    if !matches!(
        operacao.chave.as_deref(),
        Some(chave::VENDA | chave::VENDA_CONSUMIDOR)
    ) {
        return Vec::new();
    }
    let dentro = p
        .fiscal
        .cfop_saida_dentro_uf
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty());
    let fora = p
        .fiscal
        .cfop_saida_fora_uf
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .map(str::to_string)
        .or_else(|| dentro.map(interestadual_do_interno));
    let regra = |caso: &str, cfop: &str, destino: Destino| Regra {
        id: format!("cad:{}:{caso}", p.id),
        versao: 1,
        condicoes: Condicoes {
            operacao: Some(operacao.id),
            produto: Some(p.id),
            destino: Some(destino),
            ..Condicoes::default()
        },
        resultado: Resultado::Cfop(cfop.into()),
        prioridade: 0,
        vigencia: (Data::de_dias(0), None),
        estado: EstadoRegra::Aprovada,
        substitui: None,
        fonte: FonteRegra::CadastroDoProduto,
    };
    let mut regras = Vec::new();
    if let Some(c) = dentro {
        regras.push(regra("interna", c, Destino::Interna));
    }
    if let Some(c) = fora {
        regras.push(regra("inter", &c, Destino::Interestadual));
    }
    regras
}

#[cfg(test)]
mod testes {
    use super::*;
    use cardeal_kernel::Id;
    use cardeal_regras_fiscais::biblioteca::operacoes_padrao;
    use mod_estoque::fiscal::CamposFiscais;

    fn produto(dentro: Option<&str>, fora: Option<&str>) -> ProdutoParaNota {
        ProdutoParaNota {
            id: Id::de_bytes([4; 16]),
            nome: "Coca".into(),
            ncm: "22021000".into(),
            cest: None,
            gtin: None,
            unidade: "UN".into(),
            fiscal: CamposFiscais {
                cfop_saida_dentro_uf: dentro.map(Into::into),
                cfop_saida_fora_uf: fora.map(Into::into),
                ..CamposFiscais::default()
            },
            grupos: vec![],
        }
    }

    fn op(c: &str) -> Operacao {
        operacoes_padrao()
            .into_iter()
            .find(|o| o.chave.as_deref() == Some(c))
            .unwrap()
    }

    #[test]
    fn o_cadastro_vira_regra_so_nas_vendas() {
        let p = produto(Some("5405"), None);
        let r = regras_do_cadastro(&p, &op(chave::VENDA));
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].resultado.valor(), "5405");
        assert_eq!(
            r[1].resultado.valor(),
            "6404",
            "o fora da UF sai do de dentro"
        );
        assert_eq!(r[0].fonte, FonteRegra::CadastroDoProduto);
        assert_eq!(
            regras_do_cadastro(&p, &op(chave::VENDA_CONSUMIDOR)).len(),
            2
        );
        assert!(regras_do_cadastro(&p, &op(chave::DEVOLUCAO_COMPRA)).is_empty());
        let p = produto(Some("5102"), Some("6108"));
        assert_eq!(
            regras_do_cadastro(&p, &op(chave::VENDA))[1]
                .resultado
                .valor(),
            "6108"
        );
        assert!(regras_do_cadastro(&produto(None, None), &op(chave::VENDA)).is_empty());
    }
}
