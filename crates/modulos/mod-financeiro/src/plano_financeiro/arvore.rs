//! A árvore do plano de contas financeiro — o modelo de planilha que o escritório usa com os
//! clientes ("Modelo de Plano de Contas" e "Modelo DFC"): seis grupos, na ordem em que o DFC é
//! lido. Só dados e regras puras; nada de banco.
//!
//! ```text
//! 01 Receitas operacionais   01.01 Faturamento · 01.02 Deduções · 01.03 Impostos
//!                                                          (=) Receita líquida
//! 02 Custos                                                (=) Margem de contribuição financeira
//! 03 Despesas operacionais   03.01 … 03.06                 (=) Resultado financeiro operacional
//! 04 Financeiro              04.01 Receita · 04.02 Despesas
//! 05 Atividades de financiamentos   05.01 Créditos · 05.02 Débitos
//! 06 Atividade de investimentos                            (=) Resultado financeiro líquido
//! ```

use crate::titulo::EspecieTitulo;

/// Uma agrupadora da árvore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GrupoDoPlano {
    /// O código (`"03.01"`).
    pub codigo: &'static str,
    /// O nome.
    pub nome: &'static str,
    /// A conta do Razão sob a qual nasce a conta de uma categoria nova do grupo. `None` = a
    /// agrupadora só tem subgrupos.
    pub pai_no_razao: Option<&'static str>,
    /// A conta analítica que uma categoria nova do grupo usa, quando o grupo é patrimonial (não
    /// se abre conta por categoria: empréstimo é empréstimo).
    pub conta_fixa: Option<&'static str>,
}

/// Uma linha da árvore que recebe lançamento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContaDoModelo {
    /// O código (`"03.01.01"`).
    pub codigo: &'static str,
    /// O nome, como está na planilha.
    pub nome: &'static str,
    /// Credora na planilha = a receber; devedora = a pagar.
    pub especie: EspecieTitulo,
    /// O código da conta do Razão onde a categoria lança.
    pub razao: &'static str,
}

const fn grupo(codigo: &'static str, nome: &'static str, pai: &'static str) -> GrupoDoPlano {
    GrupoDoPlano {
        codigo,
        nome,
        pai_no_razao: Some(pai),
        conta_fixa: None,
    }
}

const fn raiz(codigo: &'static str, nome: &'static str) -> GrupoDoPlano {
    GrupoDoPlano {
        codigo,
        nome,
        pai_no_razao: None,
        conta_fixa: None,
    }
}

const fn fixo(codigo: &'static str, nome: &'static str, conta: &'static str) -> GrupoDoPlano {
    GrupoDoPlano {
        codigo,
        nome,
        pai_no_razao: None,
        conta_fixa: Some(conta),
    }
}

const fn entra(codigo: &'static str, nome: &'static str, razao: &'static str) -> ContaDoModelo {
    ContaDoModelo {
        codigo,
        nome,
        especie: EspecieTitulo::Receber,
        razao,
    }
}

const fn sai(codigo: &'static str, nome: &'static str, razao: &'static str) -> ContaDoModelo {
    ContaDoModelo {
        codigo,
        nome,
        especie: EspecieTitulo::Pagar,
        razao,
    }
}

/// As agrupadoras, na ordem do plano.
pub const GRUPOS: &[GrupoDoPlano] = &[
    raiz("01", "Receitas operacionais"),
    grupo("01.01", "Faturamento", "4"),
    fixo("01.02", "Deduções sobre o faturamento", "4.5"),
    grupo("01.03", "Impostos sobre o faturamento", "5.50"),
    raiz("02", "Custos"),
    grupo("02.01", "Custos diretos", "5.51"),
    raiz("03", "Despesas operacionais"),
    grupo("03.01", "Despesas administrativas de estrutura", "5.52"),
    grupo("03.02", "Serviços profissionais", "5.53"),
    grupo("03.03", "Outras despesas administrativas", "5.54"),
    grupo("03.04", "Despesas com veículos", "5.55"),
    grupo("03.05", "Marketing", "5.56"),
    grupo("03.06", "Despesas com pessoal", "5.57"),
    raiz("04", "Financeiro"),
    grupo("04.01", "Receita financeira", "4.30"),
    grupo("04.02", "Despesas financeiras", "5.58"),
    raiz("05", "Atividades de financiamentos"),
    fixo("05.01", "Créditos", "2.1.04"),
    fixo("05.02", "Débitos", "2.1.04"),
    fixo("06", "Atividade de investimentos", "1.4.01"),
];

/// As contas do modelo, na ordem do plano.
pub const CONTAS: &[ContaDoModelo] = &[
    entra("01.01.01", "Venda de Mercadorias", "4.1"),
    entra("01.01.02", "Receita de Serviços", "4.2"),
    entra("01.01.03", "Venda de Produção", "4.24"),
    entra("01.01.04", "Receita de Fretes", "4.25"),
    sai("01.02.01", "Devolução de Vendas", "4.5"),
    sai("01.03.01", "COFINS", "5.50.05"),
    sai("01.03.02", "CSLL", "5.50.07"),
    sai("01.03.03", "ICMS", "5.50.02"),
    sai("01.03.04", "IRPJ", "5.50.06"),
    sai("01.03.05", "ISS", "5.50.03"),
    sai("01.03.06", "PIS", "5.50.04"),
    sai("01.03.07", "Simples Nacional", "5.50.01"),
    sai("02.01.01", "Compra de Mercadorias e Insumos", "5.51.02"),
    sai("02.01.02", "Compra de Embalagens", "5.51.03"),
    sai("02.01.03", "Frete Sobre Compras", "5.51.04"),
    sai("02.01.04", "Frete Sobre Vendas", "5.51.05"),
    sai("03.01.01", "Aluguel", "5.52.01"),
    sai("03.01.02", "Água", "5.52.02"),
    sai("03.01.03", "Energia Elétrica", "5.52.03"),
    sai("03.01.04", "Internet / Telefone / Celular", "5.52.05"),
    sai("03.01.05", "Manutenção de Imóvel", "5.52.06"),
    sai("03.01.06", "Taxas / Alvarás / Licenças", "5.52.07"),
    sai("03.01.07", "Seguro Predial", "5.52.08"),
    sai("03.01.08", "IPTU", "5.52.09"),
    sai("03.02.01", "Honorários Contador", "5.53.01"),
    sai("03.02.02", "Honorários Consultoria", "5.53.02"),
    sai("03.02.03", "Honorários Advogado", "5.53.03"),
    sai("03.02.04", "Segurança do Trabalho", "5.53.04"),
    sai("03.03.01", "ARTs", "5.54.08"),
    sai("03.03.02", "Brindes / Doações", "5.54.07"),
    sai("03.03.03", "Eventos", "5.54.06"),
    sai("03.03.04", "Sistemas", "5.54.01"),
    sai("03.03.05", "Materiais de Expediente", "5.54.02"),
    sai("03.03.06", "Materiais de Uso e Consumo", "5.54.03"),
    sai("03.03.07", "Cartório", "5.54.05"),
    sai("03.03.08", "Manutenção de Equipamentos", "5.54.04"),
    sai("03.04.01", "Combustíveis", "5.55.01"),
    sai("03.04.02", "Pneus", "5.55.03"),
    sai("03.04.03", "Manutenção de Veículos", "5.55.02"),
    sai("03.04.04", "IPVA / Despachante", "5.55.04"),
    sai("03.04.05", "Seguro de Veículos", "5.55.05"),
    sai("03.04.06", "Multas", "5.55.06"),
    sai("03.05.01", "Publicidade e Propaganda", "5.56.01"),
    sai("03.05.02", "Assinaturas", "5.56.02"),
    sai("03.06.01", "Salários", "5.57.01"),
    sai("03.06.02", "Ações Trabalhistas", "5.57.18"),
    sai("03.06.03", "Adiantamento de Salário", "5.57.10"),
    sai("03.06.04", "Comissões", "5.57.03"),
    sai("03.06.05", "Décimo Terceiro Salário", "5.57.04"),
    sai("03.06.06", "EPIs", "5.57.14"),
    sai("03.06.07", "Férias", "5.57.05"),
    sai("03.06.08", "FGTS", "5.57.07"),
    sai("03.06.09", "INSS", "5.57.08"),
    sai(
        "03.06.10",
        "IRRF e outros Impostos sobre a Folha",
        "5.57.09",
    ),
    sai("03.06.11", "Medicina Ocupacional", "5.57.13"),
    sai("03.06.12", "Plano de Saúde", "5.57.11"),
    sai("03.06.13", "Pró Labore", "5.57.02"),
    sai("03.06.14", "Rescisões", "5.57.06"),
    sai("03.06.15", "Seguro de Vida", "5.57.12"),
    sai("03.06.16", "Treinamento", "5.57.16"),
    sai("03.06.17", "Uniformes", "5.57.15"),
    sai("03.06.18", "Viagens / Hospedagem / Alimentação", "5.57.17"),
    entra("04.01.01", "Juros Cobrados", "4.30.01"),
    entra(
        "04.01.02",
        "Rendimento de Aplicações Financeiras",
        "4.30.02",
    ),
    sai("04.02.01", "Tarifa de Cartão", "5.58.02"),
    sai("04.02.02", "Despesas Bancárias", "5.58.01"),
    sai("04.02.03", "Inadimplência", "5.58.09"),
    sai("04.02.04", "Juros e Multas sobre Tributos", "5.58.03"),
    sai("04.02.05", "IOF", "5.58.04"),
    entra("05.01.01", "Aportes de Capital", "3.1"),
    entra("05.01.02", "Captação de Empréstimos", "2.1.04"),
    // A planilha chama esta e a 04.02.05 de "IOF"; com o mesmo nome não daria para saber qual
    // escolher no lançamento.
    sai("05.02.01", "IOF sobre Empréstimos", "5.58.10"),
    sai("05.02.02", "Juros Sobre Parcelas de Empréstimos", "5.58.05"),
    sai("05.02.03", "Juros de Custódias", "5.58.08"),
    sai("05.02.04", "Juros de Limite de Conta", "5.58.06"),
    sai("05.02.05", "Juros de Fornecedores", "5.58.07"),
    sai("05.02.06", "Pagamento de Parcelas de Empréstimos", "2.1.04"),
    sai("05.02.07", "Parcelamento de Impostos", "2.1.02"),
    sai("05.02.08", "Distribuição de Lucros", "3.3"),
    sai("06.01", "Compra de Bens / Ativo Imobilizado", "1.4.01"),
    entra("06.02", "Venda de Bens", "1.4.01"),
];

/// A agrupadora de um código, se ele é de uma.
#[must_use]
pub fn grupo_por_codigo(codigo: &str) -> Option<&'static GrupoDoPlano> {
    GRUPOS.iter().find(|g| g.codigo == codigo)
}

/// O código da agrupadora em que uma conta do plano fica (`"03.01.07"` → `"03.01"`; `"06.01"` →
/// `"06"`).
#[must_use]
pub fn grupo_de(codigo: &str) -> &str {
    codigo.rfind('.').map_or(codigo, |i| &codigo[..i])
}

/// O próximo código livre dentro de uma agrupadora, dado o que já está em uso.
#[must_use]
pub fn proximo_codigo<'a>(grupo: &str, em_uso: impl IntoIterator<Item = &'a str>) -> String {
    let maior = em_uso
        .into_iter()
        .chain(CONTAS.iter().map(|c| c.codigo))
        .filter(|c| grupo_de(c) == grupo)
        .filter_map(|c| c.rsplit('.').next()?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("{grupo}.{:02}", maior + 1)
}

/// Onde o dinheiro de uma conta do Razão aparece no plano financeiro, quando não há categoria
/// dizendo: a conta do modelo, ou só a agrupadora (a linha fica com o nome da conta contábil).
/// `entrou` separa o que a mesma conta patrimonial é nos dois sentidos (empréstimo tomado ×
/// parcela paga; bem vendido × bem comprado). `papel` é o efetivo (próprio ou herdado).
#[must_use]
pub fn lugar_da_conta(
    razao: &str,
    papel: Option<&str>,
    grupo_fluxo: Option<&str>,
    entrou: bool,
) -> Option<&'static str> {
    let exato = match razao {
        "2.1.04" => Some(if entrou { "05.01.02" } else { "05.02.06" }),
        "3.1" | "3.3" => Some(if entrou { "05.01.01" } else { "05.02.08" }),
        "1.4.01" => Some(if entrou { "06.02" } else { "06.01" }),
        "1.4.02" => Some("06"),
        "2.1.02" => Some("01.03"),
        "5.51.01" | "1.3.01" | "1.3.02" => Some("02.01.01"),
        "5.52.04" => Some("03.01.04"),
        "5.7" => Some("04.02.01"),
        _ => CONTAS.iter().find(|c| c.razao == razao).map(|c| c.codigo),
    };
    if exato.is_some() {
        return exato;
    }
    // Uma conta criada dentro de uma agrupadora do modelo (ou mais fundo) fica nela.
    let mut pai = razao;
    while let Some(i) = pai.rfind('.') {
        pai = &pai[..i];
        if let Some(g) = GRUPOS.iter().find(|g| g.pai_no_razao == Some(pai)) {
            if pai != "4" {
                return Some(g.codigo);
            }
        }
    }
    match grupo_fluxo {
        Some("Investimento") => return Some("06"),
        Some("Financiamento") => return Some(if entrou { "05.01" } else { "05.02" }),
        _ => {}
    }
    Some(match papel.unwrap_or("") {
        "ReceitaVendas"
        | "ReceitaServicos"
        | "ReceitaAlugueis"
        | "ReceitaHospedagem"
        | "OutrasReceitas"
        | "ClientesAReceber"
        | "CartoesAReceber"
        | "ChequesAReceber"
        | "AdiantamentoCliente" => "01.01",
        "DescontosConcedidos" | "DevolucoesVenda" => "01.02",
        "ImpostosSobreVenda" | "ImpostosARecolher" => "01.03",
        "Cmv"
        | "CustoServico"
        | "Fornecedores"
        | "AdiantamentoFornecedor"
        | "ImpostosARecuperar" => "02.01",
        p if p.starts_with("Estoque") => "02.01",
        "Ocupacao" => "03.01",
        "DespesaAdministrativa" | "Perdas" | "QuebraCaixa" => "03.03",
        "DespesaComercial" => "03.05",
        "DespesaPessoal" | "SalariosAPagar" => "03.06",
        "ReceitaFinanceira" => "04.01",
        "DespesaFinanceira" | "TaxasCartao" | "CartoesARepassar" => "04.02",
        "Emprestimos" | "Capital" | "Retiradas" => {
            if entrou {
                "05.01"
            } else {
                "05.02"
            }
        }
        "Aplicacoes" => "06",
        _ if razao.starts_with("1.4") => "06",
        _ if razao.starts_with("4.") => "01.01",
        _ if razao.starts_with("5.") => "03.03",
        _ => return None,
    })
}

#[cfg(test)]
mod testes {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn a_arvore_e_a_da_planilha() {
        assert_eq!(CONTAS.len(), 81);
        let codigos: HashSet<&str> = CONTAS.iter().map(|c| c.codigo).collect();
        assert_eq!(codigos.len(), CONTAS.len());
        let nomes: HashSet<String> = CONTAS
            .iter()
            .map(|c| cardeal_kernel::texto::chave_busca(c.nome))
            .collect();
        assert_eq!(nomes.len(), CONTAS.len(), "nomes distintos (o IOF)");
        for c in CONTAS {
            assert!(
                grupo_por_codigo(grupo_de(c.codigo)).is_some(),
                "{}",
                c.codigo
            );
        }
        let quantas = |g: &str| CONTAS.iter().filter(|c| grupo_de(c.codigo) == g).count();
        assert_eq!(quantas("01.01"), 4);
        assert_eq!(quantas("01.03"), 7);
        assert_eq!(quantas("02.01"), 4);
        assert_eq!(quantas("03.01"), 8);
        assert_eq!(quantas("03.06"), 18);
        assert_eq!(quantas("05.02"), 8);
        assert_eq!(quantas("06"), 2);
    }

    #[test]
    fn juros_de_emprestimo_e_financiamento() {
        for razao in ["5.58.05", "5.58.06", "5.58.07", "5.58.08", "5.58.10"] {
            let lugar = lugar_da_conta(razao, Some("DespesaFinanceira"), None, false).unwrap();
            assert!(lugar.starts_with("05.02."), "{razao} -> {lugar}");
        }
    }

    #[test]
    fn a_conta_patrimonial_depende_do_sentido() {
        let l = |c, e| lugar_da_conta(c, None, None, e);
        assert_eq!(l("2.1.04", true), Some("05.01.02"));
        assert_eq!(l("2.1.04", false), Some("05.02.06"));
        assert_eq!(l("1.4.01", true), Some("06.02"));
        assert_eq!(l("1.4.01", false), Some("06.01"));
    }

    #[test]
    fn conta_criada_no_grupo_fica_no_grupo() {
        assert_eq!(lugar_da_conta("5.55.09", None, None, false), Some("03.04"));
        assert_eq!(
            lugar_da_conta("4.26", Some("ReceitaVendas"), None, true),
            Some("01.01")
        );
        assert_eq!(lugar_da_conta("1.2.06", None, None, true), None);
    }

    #[test]
    fn proximo_codigo_nao_repete() {
        assert_eq!(proximo_codigo("03.04", []), "03.04.07");
        assert_eq!(proximo_codigo("03.04", ["03.04.07"]), "03.04.08");
        assert_eq!(proximo_codigo("06", []), "06.03");
    }
}
