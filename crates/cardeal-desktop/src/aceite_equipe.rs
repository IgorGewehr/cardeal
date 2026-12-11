//! Testes de aceite contra os arquivos de referência da equipe do cliente (plano de contas
//! padrão, DFC e orçamento, estrutura mercadológica, cadastro de produtos). Cada teste nomeia a
//! exigência que protege: se um deles quebrar, a empresa nova deixou de receber o que a equipe
//! pediu como padrão.

use cardeal_kernel::texto::chave_busca;

use crate::testes_comum::motor_de_teste;

/// O "PLANO PADRÃO" da equipe: (código, nome, sintética?). Os nomes são os da planilha.
const PLANO_DA_EQUIPE: &[(&str, &str, bool)] = &[
    ("01", "RECEITAS OPERACIONAIS", true),
    ("01.01", "FATURAMENTO", true),
    ("01.01.01", "Venda de Mercadorias", false),
    ("01.01.02", "Receita de Serviços", false),
    ("01.01.03", "Venda de Produção", false),
    ("01.01.04", "Receita de Fretes", false),
    ("01.02", "DEDUÇÕES SOBRE O FATURAMENTO", true),
    ("01.02.01", "Devolução de Vendas", false),
    ("01.03", "IMPOSTOS SOBRE O FATURAMENTO", true),
    ("01.03.01", "COFINS", false),
    ("01.03.02", "CSLL", false),
    ("01.03.03", "ICMS", false),
    ("01.03.04", "IRPJ", false),
    ("01.03.05", "ISS", false),
    ("01.03.06", "PIS", false),
    ("01.03.07", "SIMPLES NACIONAL", false),
    ("02", "CUSTOS", true),
    ("02.01.01", "Compra de Mercadorias e Insumos", false),
    ("02.01.02", "Compra de Embalagens", false),
    ("02.01.03", "Frete Sobre Compras", false),
    ("02.01.04", "Frete Sobre Vendas", false),
    ("03", "DESPESAS OPERACIONAIS", true),
    ("03.01", "DESPESAS ADMINISTRATIVAS DE ESTRUTURA", true),
    ("03.01.01", "Aluguel", false),
    ("03.01.02", "Água", false),
    ("03.01.03", "Energia Elétrica", false),
    ("03.01.04", "Internet / Telefone / Celular", false),
    ("03.01.05", "Manutenção de Imóvel", false),
    ("03.01.06", "Taxas / Alvarás / Licenças", false),
    ("03.01.07", "Seguro Predial", false),
    ("03.01.08", "IPTU", false),
    ("03.02", "SERVIÇOS PROFISSIONAIS", true),
    ("03.02.01", "Honorários Contador", false),
    ("03.02.02", "Honorários Consultoria", false),
    ("03.02.03", "Honorários Advogado", false),
    ("03.02.04", "Segurança do Trabalho", false),
    ("03.03", "OUTRAS DESPESAS ADMINISTRATIVAS", true),
    ("03.03.01", "ARTs", false),
    ("03.03.02", "Brindes / Doações", false),
    ("03.03.03", "Eventos", false),
    ("03.03.04", "Sistemas", false),
    ("03.03.05", "Materiais de Expediente", false),
    ("03.03.06", "Materiais de Uso e Consumo", false),
    ("03.03.07", "Cartório", false),
    ("03.03.08", "Manutenção de Equipamentos", false),
    ("03.04", "DESPESAS COM VEÍCULOS", true),
    ("03.04.01", "Combustíveis", false),
    ("03.04.02", "Pneus", false),
    ("03.04.03", "Manutenção de Veículos", false),
    ("03.04.04", "IPVA / Despachante", false),
    ("03.04.05", "Seguro de Veículos", false),
    ("03.04.006", "Multas", false),
    ("03.05", "MARKETING", true),
    ("03.05.01", "Publicidade e Propaganda", false),
    ("03.05.02", "Assinaturas", false),
    ("03.06", "DESPESAS COM PESSOAL", true),
    ("03.06.01", "Salários", false),
    ("03.06.02", "Ações Trabalhistas", false),
    ("03.06.03", "Adiantamento de Salário", false),
    ("03.06.04", "Comissões", false),
    ("03.06.05", "Décimo Terceiro Salário", false),
    ("03.06.06", "EPIs", false),
    ("03.06.07", "Férias", false),
    ("03.06.08", "FGTS", false),
    ("03.06.09", "INSS", false),
    ("03.06.10", "IRRF e outros Impostos sobre a Folha", false),
    ("03.06.11", "Medicina Ocupacional", false),
    ("03.06.12", "Plano de Saúde", false),
    ("03.06.13", "Pró Labore", false),
    ("03.06.14", "Rescisões", false),
    ("03.06.15", "Seguro de Vida", false),
    ("03.06.16", "Treinamento", false),
    ("03.06.17", "Uniformes", false),
    ("03.06.18", "Viagens / Hospedagem / Alimentação", false),
    ("04", "FINANCEIRO", true),
    ("04.01", "RECEITA FINANCEIRA", true),
    ("04.01.01", "Juros Cobrados", false),
    ("04.01.02", "Rendimento de Aplicações Financeiras", false),
    ("04.02", "DESPESAS FINANCEIRAS", true),
    ("04.02.01", "Tarifa de Cartão", false),
    ("04.02.02", "Despesas Bancárias", false),
    ("04.02.03", "Inadimplência", false),
    ("04.02.04", "Juros e Multas sobre Tributos", false),
    ("04.02.05", "IOF", false),
    ("05", "ATIVIDADES DE FINANCIAMENTOS", true),
    ("05.01", "CRÉDITOS", true),
    ("05.01.01", "Aportes de Capital", false),
    ("05.01.02", "Captação de Empréstimos", false),
    ("05.02", "DÉBITOS", true),
    ("05.02.01", "IOF", false),
    ("05.02.02", "Juros Sobre Parcelas de Empréstimos", false),
    ("05.02.03", "Juros de Custódias", false),
    ("05.02.04", "Juros de Limite de Conta", false),
    ("05.02.05", "Juros de Fornecedores", false),
    ("05.02.06", "Pagamento de Parcelas de Empréstimos", false),
    ("05.02.07", "Parcelamento de Impostos", false),
    ("05.02.08", "Distribuição de Lucros", false),
    ("06", "ATIVIDADE DE INVESTIMENTOS", true),
    ("06.01", "Compra de Bens / Ativo Imobilizado", false),
    ("06.02", "Venda de Bens", false),
];

fn chave(nome: &str) -> String {
    chave_busca(nome)
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect()
}

/// Para as contas do plano da equipe que o sistema guarda com outro nome (ou em outro lugar do
/// plano), o nome da conta/categoria que cumpre o papel. Financiamento e investimento são
/// movimento das contas patrimoniais (Capital, Empréstimos, Imobilizado…), que o DFC gerencial
/// já mostra nos grupos "Atividades de financiamento/investimento".
const DE_PARA: &[(&str, &str)] = &[
    ("RECEITAS OPERACIONAIS", "Receitas"),
    ("FATURAMENTO", "Receitas"),
    ("Venda de Mercadorias", "Receita de vendas de mercadorias"),
    ("DEDUÇÕES SOBRE O FATURAMENTO", "Devoluções de venda"),
    ("Devolução de Vendas", "Devoluções de venda"),
    ("CUSTOS", "Custos dos produtos e serviços"),
    (
        "Compra de Mercadorias e Insumos",
        "Compra de mercadorias para revenda",
    ),
    ("Frete Sobre Compras", "Fretes sobre compras"),
    ("Frete Sobre Vendas", "Fretes sobre vendas"),
    ("DESPESAS OPERACIONAIS", "Custos e Despesas"),
    ("Internet / Telefone / Celular", "Telefone / Celular"),
    ("Honorários Contador", "Honorários do contador"),
    ("Honorários Consultoria", "Honorários de consultoria"),
    ("Honorários Advogado", "Honorários de advogado"),
    ("Assinaturas", "Assinatura de revistas e jornais"),
    ("Treinamento", "Treinamentos"),
    ("FINANCEIRO", "Despesas financeiras e bancárias"),
    ("RECEITA FINANCEIRA", "Rendimentos e juros recebidos"),
    ("ATIVIDADES DE FINANCIAMENTOS", "Passivo"),
    ("Aportes de Capital", "Capital"),
    ("Captação de Empréstimos", "Empréstimos"),
    ("DÉBITOS", "Obrigações de curto prazo"),
    ("Pagamento de Parcelas de Empréstimos", "Empréstimos"),
    ("Parcelamento de Impostos", "Impostos a recolher"),
    ("Distribuição de Lucros", "Retiradas / pró-labore"),
    ("ATIVIDADE DE INVESTIMENTOS", "Imobilizado"),
    (
        "Compra de Bens / Ativo Imobilizado",
        "Móveis, máquinas e equipamentos",
    ),
    ("Venda de Bens", "Móveis, máquinas e equipamentos"),
];

#[test]
fn toda_conta_do_plano_da_equipe_existe_na_empresa_nova() {
    let t = motor_de_teste();
    let _ = crate::tela_financeiro::montar_plano_padrao(&t.motor, &t.sessao);
    let plano: Vec<mod_financeiro::NoPlano> = t
        .motor
        .consultar(
            &t.sessao,
            "financeiro.plano_de_contas.v1",
            &mod_financeiro::PlanoDeContas,
        )
        .unwrap();
    let tem = |nome: &str| plano.iter().any(|n| chave(&n.nome) == chave(nome));
    let mut sem: Vec<&str> = Vec::new();
    for (_, nome, _) in PLANO_DA_EQUIPE {
        let atendida = tem(nome)
            || DE_PARA
                .iter()
                .any(|(de, para)| chave(de) == chave(nome) && tem(para));
        if !atendida {
            sem.push(nome);
        }
    }
    assert!(
        sem.is_empty(),
        "contas do plano da equipe sem correspondente: {sem:?}"
    );
}

#[test]
fn as_contas_analiticas_de_resultado_da_equipe_viram_categorias_para_lancar() {
    let t = motor_de_teste();
    let _ = crate::tela_financeiro::montar_plano_padrao(&t.motor, &t.sessao);
    let cats: Vec<mod_financeiro::CategoriaFinanceira> = t
        .motor
        .consultar(
            &t.sessao,
            "financeiro.categorias.v1",
            &mod_financeiro::Categorias,
        )
        .unwrap();
    let tem = |nome: &str| cats.iter().any(|c| chave(&c.nome) == chave(nome));
    // Só as de resultado: financiamento e investimento não são categoria de DRE.
    let patrimoniais = [
        "Aportes de Capital",
        "Captação de Empréstimos",
        "Pagamento de Parcelas de Empréstimos",
        "Parcelamento de Impostos",
        "Distribuição de Lucros",
        "Compra de Bens / Ativo Imobilizado",
        "Venda de Bens",
        "Devolução de Vendas",
    ];
    let mut sem: Vec<&str> = Vec::new();
    for (cod, nome, sintetica) in PLANO_DA_EQUIPE {
        if *sintetica || cod.starts_with("05") || cod.starts_with("06") {
            continue;
        }
        if patrimoniais.contains(nome) {
            continue;
        }
        let atendida = tem(nome)
            || DE_PARA
                .iter()
                .any(|(de, para)| chave(de) == chave(nome) && tem(para));
        if !atendida {
            sem.push(nome);
        }
    }
    assert!(
        sem.is_empty(),
        "categorias do plano da equipe ausentes: {sem:?}"
    );
}

#[test]
fn o_modelo_de_supermercado_monta_os_departamentos_da_equipe_e_os_nomes_dos_niveis() {
    let t = motor_de_teste();
    let r: mod_estoque::EstruturaImportada = t
        .motor
        .executar(
            &t.sessao,
            "estoque.aplicar_modelo_de_estrutura.v1",
            &mod_estoque::AplicarModeloDeEstrutura {
                modelo: "supermercado".to_owned(),
            },
        )
        .unwrap();
    assert!(r.criados > 600, "{} grupos", r.criados);
    let grupos: Vec<mod_estoque::NoArvoreGrupo> = t
        .motor
        .consultar(
            &t.sessao,
            "estoque.arvore_grupos_produto.v1",
            &mod_estoque::ArvoreGruposProduto,
        )
        .unwrap();
    assert_eq!(
        grupos.iter().filter(|g| g.nivel == 1).count(),
        13,
        "departamentos"
    );
    let nomes: Vec<String> = t
        .motor
        .consultar(
            &t.sessao,
            "estoque.nomes_dos_niveis.v1",
            &mod_estoque::NomesDosNiveis,
        )
        .unwrap();
    assert_eq!(&nomes[..3], ["Departamento", "Categoria", "Subcategoria"]);
    // Aplicar de novo não cria nada (idempotente).
    let de_novo: mod_estoque::EstruturaImportada = t
        .motor
        .executar(
            &t.sessao,
            "estoque.aplicar_modelo_de_estrutura.v1",
            &mod_estoque::AplicarModeloDeEstrutura {
                modelo: "supermercado".to_owned(),
            },
        )
        .unwrap();
    assert_eq!(de_novo.criados, 0);
}
