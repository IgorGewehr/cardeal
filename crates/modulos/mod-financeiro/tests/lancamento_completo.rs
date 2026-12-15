//! O lançamento completo da tela do Financeiro: cronograma editado parcela a parcela,
//! centro de custo (cadastro, duplicidade) e a conta escolhida mesmo quando o meio é Dinheiro.

#![allow(clippy::result_large_err)]

use cardeal_auth::{AutorizacoesEfetivas, EmissaoSessao, Escopo, Papel, Sessao};
use cardeal_kernel::{CodigoErro, Data, Dinheiro, Id, Instante};
use cardeal_ledger::semear_plano_padrao;
use cardeal_modkit::{Ambiente, Despachante, Modulo, PedidoAtivacao, RegistroModulos};
use cardeal_storage::{Armazenamento, ConfigArmazenamento, ContextoEscrita, ErroArmazenamento};
use mod_financeiro::{
    CentroDeCustoCriado, CentrosDeCusto, ContaBancariaCriada, ContasDisponiveis,
    CriarCentroDeCusto, CriarContaBancaria, ItemCentroDeCusto, ItemContaDisponivel,
    LancarTituloAPagarCompleto, LancarTituloAReceberCompleto, MeioPagamento, ModuloFinanceiro,
    QuitadoAgora, TituloAPagarLancado, TituloAReceberLancado, MANIFESTO,
};
use serde::Serialize;
use tempfile::TempDir;

fn liga(e: cardeal_ledger::ErroRazao) -> ErroArmazenamento {
    ErroArmazenamento::Sqlite(e.to_string())
}

fn base() -> (TempDir, Armazenamento, Id) {
    let dir = tempfile::tempdir().unwrap();
    let arm =
        Armazenamento::abrir(ConfigArmazenamento::arquivo(dir.path().join("cardeal.db"))).unwrap();
    arm.migrar(&[
        cardeal_ledger::migracoes::conjunto(),
        ModuloFinanceiro.migracoes(),
    ])
    .unwrap();

    let empresa = Id::novo();
    let ctx = ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo());
    arm.escritor()
        .executar(ctx, move |uow| {
            uow.conexao()
                .execute(
                    "INSERT INTO nucleo_empresa
                       (id, razao_social, nome_fantasia, cnpj, regime, endereco, perfil, criado_em)
                     VALUES (?1,'Teste LTDA','Teste','11222333000181','SimplesNacional','{}','comercio',0)",
                    [empresa.em_bytes().as_slice()],
                )
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))?;
            semear_plano_padrao(uow, empresa).map_err(liga)
        })
        .unwrap();

    (dir, arm, empresa)
}

fn ambiente(empresa: Id) -> Ambiente {
    let mut rm = RegistroModulos::novo();
    rm.registrar(&MANIFESTO).unwrap();
    let efetivo = rm
        .resolver(&PedidoAtivacao::nova().com_modulo("financeiro"))
        .unwrap();
    Ambiente::novo(empresa, efetivo)
}

fn sessao(empresa: Id, permissoes: &[&str]) -> Sessao {
    let mut papel = Papel::novo(empresa, "Financeiro");
    for p in permissoes {
        papel = papel.com_permissao(*p);
    }
    Sessao::abrir(EmissaoSessao::padrao(
        Id::novo(),
        Id::novo(),
        Escopo::empresa_inteira(empresa),
        AutorizacoesEfetivas::consolidar([&papel]),
        Instante::EPOCA,
    ))
}

fn carga(v: &impl Serialize) -> Vec<u8> {
    postcard::to_stdvec(v).unwrap()
}

fn d(ano: i32, mes: u32, dia: u32) -> Data {
    Data::de_ymd(ano, mes, dia).unwrap()
}

const TUDO: &[&str] = &[
    "financeiro.pagar.criar",
    "financeiro.pagar.baixar",
    "financeiro.receber.criar",
    "financeiro.receber.baixar",
    "financeiro.centro_custo.criar",
    "financeiro.centro_custo.ver",
    "financeiro.banco.criar",
    "financeiro.banco.ver",
];

fn centros(
    d: &Despachante,
    arm: &Armazenamento,
    s: &Sessao,
    empresa: Id,
) -> Vec<ItemCentroDeCusto> {
    postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.centros_custo.v1",
            &carga(&CentrosDeCusto),
            s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap()
}

#[test]
fn centro_de_custo_cria_lista_e_recusa_nome_vazio_ou_repetido() {
    let (_dir, arm, empresa) = base();
    let desp = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(empresa, TUDO);
    let criar = |nome: &str| {
        desp.executar_comando(
            "financeiro.criar_centro_custo.v1",
            &carga(&CriarCentroDeCusto {
                nome: nome.to_owned(),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
    };
    let c: CentroDeCustoCriado = postcard::from_bytes(&criar("Fábrica").unwrap()).unwrap();
    criar("Administrativo").unwrap();
    let lista = centros(&desp, &arm, &s, empresa);
    assert_eq!(
        lista.iter().map(|i| i.nome.as_str()).collect::<Vec<_>>(),
        ["Administrativo", "Fábrica"]
    );
    assert!(lista.iter().any(|i| i.id == c.centro));
    assert_eq!(
        criar("  ").unwrap_err().codigo,
        CodigoErro::ENTRADA_INVALIDA
    );
    assert_eq!(
        criar("fábrica").unwrap_err().codigo,
        CodigoErro::REGRA_VIOLADA
    );
}

#[test]
fn a_pagar_completo_guarda_cronograma_editado_e_centro_de_custo() {
    let (_dir, arm, empresa) = base();
    let desp = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(empresa, TUDO);
    let centro: CentroDeCustoCriado = postcard::from_bytes(
        &desp
            .executar_comando(
                "financeiro.criar_centro_custo.v1",
                &carga(&CriarCentroDeCusto {
                    nome: "Logística".to_owned(),
                }),
                &s,
                &ambiente(empresa),
                arm.escritor(),
            )
            .unwrap(),
    )
    .unwrap();

    // 3 parcelas, a 2ª puxada para o dia 20 (a sugestão seria dia 10) e valores diferentes.
    let r: TituloAPagarLancado = postcard::from_bytes(
        &desp
            .executar_comando(
                "financeiro.lancar_titulo_a_pagar_completo.v1",
                &carga(&LancarTituloAPagarCompleto {
                    fornecedor: None,
                    valor_total: Dinheiro::reais(300),
                    emissao: d(2026, 12, 1),
                    parcelas: 3,
                    primeiro_vencimento: d(2027, 1, 10),
                    intervalo_dias: 30,
                    cronograma: Some(vec![
                        (d(2027, 1, 10), Dinheiro::reais(100)),
                        (d(2027, 2, 20), Dinheiro::reais(120)),
                        (d(2027, 3, 10), Dinheiro::reais(80)),
                    ]),
                    observacao: None,
                    categoria: None,
                    centro_custo: Some(centro.centro),
                    quitado_agora: None,
                }),
                &s,
                &ambiente(empresa),
                arm.escritor(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(r.parcelas.len(), 3);

    let (n, cc, dias_2a_1a): (i64, Option<Vec<u8>>, i64) = arm
        .leitor()
        .consultar(|c| {
            let n = c
                .query_row("SELECT COUNT(*) FROM financeiro_parcela", [], |r| r.get(0))
                .unwrap();
            let cc = c
                .query_row("SELECT centro_custo FROM financeiro_titulo", [], |r| {
                    r.get(0)
                })
                .unwrap();
            let dif = c
                .query_row(
                    "SELECT (SELECT vencimento FROM financeiro_parcela WHERE numero = 2)
                          - (SELECT vencimento FROM financeiro_parcela WHERE numero = 1)",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            Ok((n, cc, dif))
        })
        .unwrap();
    assert_eq!(n, 3);
    assert_eq!(cc.as_deref(), Some(centro.centro.em_bytes().as_slice()));
    assert_eq!(dias_2a_1a, 41, "10/jan -> 20/fev");

    // A soma tem que fechar: cronograma de 290 para um título de 300 é recusado.
    let erro = desp
        .executar_comando(
            "financeiro.lancar_titulo_a_pagar_completo.v1",
            &carga(&LancarTituloAPagarCompleto {
                fornecedor: None,
                valor_total: Dinheiro::reais(300),
                emissao: d(2026, 12, 1),
                parcelas: 2,
                primeiro_vencimento: d(2027, 1, 10),
                intervalo_dias: 30,
                cronograma: Some(vec![
                    (d(2027, 1, 10), Dinheiro::reais(100)),
                    (d(2027, 2, 10), Dinheiro::reais(190)),
                ]),
                observacao: None,
                categoria: None,
                centro_custo: None,
                quitado_agora: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::ENTRADA_INVALIDA);
}

#[test]
fn a_receber_em_dinheiro_cai_na_conta_escolhida_e_nao_no_caixa_padrao() {
    let (_dir, arm, empresa) = base();
    let desp = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(empresa, TUDO);
    let nova: ContaBancariaCriada = postcard::from_bytes(
        &desp
            .executar_comando(
                "financeiro.criar_conta_bancaria.v1",
                &carga(&CriarContaBancaria {
                    nome: "Caixa da recepção".to_owned(),
                }),
                &s,
                &ambiente(empresa),
                arm.escritor(),
            )
            .unwrap(),
    )
    .unwrap();
    let r: TituloAReceberLancado = postcard::from_bytes(
        &desp
            .executar_comando(
                "financeiro.lancar_titulo_a_receber_completo.v1",
                &carga(&LancarTituloAReceberCompleto {
                    cliente: None,
                    valor_total: Dinheiro::reais(50),
                    emissao: d(2026, 12, 1),
                    parcelas: 1,
                    primeiro_vencimento: d(2026, 12, 1),
                    intervalo_dias: 0,
                    cronograma: None,
                    observacao: None,
                    categoria: None,
                    centro_custo: None,
                    quitado_agora: Some(QuitadoAgora {
                        meio_pagamento: MeioPagamento::Dinheiro,
                        conta: Some(nova.conta),
                    }),
                }),
                &s,
                &ambiente(empresa),
                arm.escritor(),
            )
            .unwrap(),
    )
    .unwrap();
    assert_eq!(r.parcelas.len(), 1);

    let contas: Vec<ItemContaDisponivel> = postcard::from_bytes(
        &desp
            .executar_consulta(
                "financeiro.contas_disponiveis.v1",
                &carga(&ContasDisponiveis),
                &s,
                &ambiente(empresa),
                arm.leitor(),
            )
            .unwrap(),
    )
    .unwrap();
    let saldo = |id: Id| contas.iter().find(|c| c.conta == id).unwrap().saldo;
    assert_eq!(saldo(nova.conta), Dinheiro::reais(50));
    let caixa = contas.iter().find(|c| c.e_caixa).unwrap();
    assert_eq!(caixa.saldo, Dinheiro::ZERO);
}
