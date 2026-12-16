//! Os comandos do financeiro atravessando o `Despachante` real contra SQLite: autorização,
//! transação, receituário no Razão e persistência — tudo junto.

#![allow(clippy::result_large_err)] // `ErroArmazenamento` carrega detalhes de propósito

use cardeal_auth::{AutorizacoesEfetivas, EmissaoSessao, Escopo, Papel, Sessao};
use cardeal_kernel::Percentual;
use cardeal_kernel::{CodigoErro, Data, Dinheiro, Fuso, Id, Instante, Periodo};
use cardeal_ledger::{semear_plano_padrao, Contas, Contraparte, PapelConta, RepositorioRazao};
use cardeal_modkit::{Ambiente, Ctx, Despachante, Modulo, PedidoAtivacao, RegistroModulos};
use cardeal_storage::{Armazenamento, ConfigArmazenamento, ContextoEscrita, ErroArmazenamento};
use mod_financeiro::{
    lancar_titulo_comum, materializar_recorrencias_pendentes, AbrirCaixa, AlterarVencimento,
    BaixarPagamento, BaixarRecebimento, CadastrarCaixa, CaixaFoiAberto, CaixaFoiFechado,
    CancelarTitulo, CancelarTransferencia, CategoriaCriada, CategoriaFinanceira, Categorias,
    ConstrutorTitulo, ContaBancariaCriada, ContasDisponiveis, CriarCategoria, CriarContaBancaria,
    CriarRecorrencia, DadosLancamentoTitulo, DefinirSaldoInicial, DesativarContaDisponivel,
    EditarRecorrencia, EncerrarRecorrencia, EspecieTitulo, EstornarBaixa, ExtratoDisponivel,
    FecharCaixa, ItemContaDisponivel, ItemTituloEmAberto, ItemTotalPorCategoria, ItemTransferencia,
    LancarTituloAPagar, LancarTituloAReceber, MeioPagamento, ModuloFinanceiro, PagamentoBaixado,
    ParcelasAReceberNoPeriodo, Periodicidade, PoliticaJuros, QuitadoAgora, RecebimentoBaixado,
    RecorrenciaCriada, RecorrenciaEncerrada, Recorrencias, RegistrarSangria, RegistrarSuprimento,
    RenegociarTitulo, RepositorioFinanceiro, SaldoInicialDefinido, SangriaFoiRegistrada,
    SuprimentoFoiRegistrado, TipoValor, TituloAPagarLancado, TituloAReceberLancado, TituloDaOrigem,
    TituloFoiCancelado, TitulosAReceberEmAberto, TotalPorCategoriaNoPeriodo,
    TotalRecebidoNoPeriodo, TransferenciaFeita, Transferencias, TransferirEntreContas, MANIFESTO,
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

/// Um `Ctx` de verdade, montado sem passar pelo lookup por nome do `Despachante` — o que
/// `materializar_recorrencias_pendentes` exige (não é `Comando`: `docs/modulos/
/// financeiro.md` §5 já a descrevia como "tarefa agendada, sem permissão de usuário").
fn ctx_direto(empresa: Id) -> Ctx {
    let mut rm = RegistroModulos::novo();
    rm.registrar(&MANIFESTO).unwrap();
    let efetivo = rm
        .resolver(&PedidoAtivacao::nova().com_modulo("financeiro"))
        .unwrap();
    let ambiente = Ambiente::novo(empresa, efetivo);
    let sessao = Sessao::abrir(EmissaoSessao::padrao(
        Id::novo(),
        Id::novo(),
        Escopo::empresa_inteira(empresa),
        AutorizacoesEfetivas::default(),
        Instante::EPOCA,
    ));
    Ctx::de_sessao(&sessao, &ambiente)
}

fn hoje() -> Data {
    Data::hoje(Fuso::BRASILIA)
}

fn carga(v: &impl Serialize) -> Vec<u8> {
    postcard::to_stdvec(v).unwrap()
}

fn conta_lancamentos(arm: &Armazenamento, empresa: Id) -> i64 {
    arm.leitor()
        .consultar(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM razao_lancamento WHERE empresa = ?1",
                [empresa.em_bytes().as_slice()],
                |r| r.get(0),
            )
            .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .unwrap()
}

fn conta_baixas(arm: &Armazenamento, empresa: Id) -> i64 {
    arm.leitor()
        .consultar(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM financeiro_baixa WHERE empresa = ?1",
                [empresa.em_bytes().as_slice()],
                |r| r.get(0),
            )
            .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .unwrap()
}

/// A conta analítica de papel `Caixa` que `semear_plano_padrao` já deixou pronta — é a que os
/// testes de caixa usam como `conta_razao` de um `Caixa` recém-cadastrado.
fn conta_papel_caixa(arm: &Armazenamento, empresa: Id) -> Id {
    let bytes: Vec<u8> = arm
        .leitor()
        .consultar(|c| {
            c.query_row(
                "SELECT id FROM razao_conta WHERE empresa = ?1 AND papel_padrao = 'Caixa'",
                [empresa.em_bytes().as_slice()],
                |r| r.get(0),
            )
            .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .unwrap();
    Id::de_bytes(bytes.try_into().expect("id tem 16 bytes"))
}

fn lancar(
    d: &Despachante,
    arm: &Armazenamento,
    empresa: Id,
    s: &Sessao,
    valor: Dinheiro,
    parcelas: u16,
) -> TituloAReceberLancado {
    let cmd = LancarTituloAReceber {
        cliente: Some(Id::novo()),
        valor_total: valor,
        emissao: hoje(),
        parcelas,
        primeiro_vencimento: hoje(),
        intervalo_dias: 30,
        observacao: None,
        categoria: None,
        quitado_agora: None,
    };
    let saida = d
        .executar_comando(
            "financeiro.lancar_titulo_a_receber.v1",
            &carga(&cmd),
            s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    postcard::from_bytes(&saida).unwrap()
}

#[test]
fn lancar_titulo_cria_parcelas_e_um_lancamento_confirmado_por_parcela() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(empresa, &["financeiro.receber.criar"]);

    let out = lancar(&d, &arm, empresa, &s, Dinheiro::reais(90), 3);
    assert_eq!(out.parcelas.len(), 3);
    assert_eq!(out.lancamentos.len(), 3);
    assert_eq!(conta_lancamentos(&arm, empresa), 3);
}

/// Pedido explícito do usuário: lançar um título avulso não deve exigir cliente/fornecedor
/// cadastrado — `cliente`/`fornecedor: None` ainda gera título, parcela e lançamento
/// balanceado normalmente, só sem a partida marcada com uma contraparte.
#[test]
fn lancar_titulo_sem_pessoa_informada_funciona_para_receber_e_pagar() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();

    let s_receber = sessao(empresa, &["financeiro.receber.criar"]);
    let receber = LancarTituloAReceber {
        cliente: None,
        valor_total: Dinheiro::reais(150),
        emissao: hoje(),
        parcelas: 1,
        primeiro_vencimento: hoje(),
        intervalo_dias: 0,
        observacao: Some("Receita avulsa sem cliente identificado".to_string()),
        categoria: None,
        quitado_agora: None,
    };
    let saida: TituloAReceberLancado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.lancar_titulo_a_receber.v1",
            &carga(&receber),
            &s_receber,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(saida.parcelas.len(), 1);

    let s_pagar = sessao(empresa, &["financeiro.pagar.criar"]);
    let pagar = LancarTituloAPagar {
        fornecedor: None,
        valor_total: Dinheiro::reais(80),
        emissao: hoje(),
        parcelas: 1,
        primeiro_vencimento: hoje(),
        intervalo_dias: 0,
        observacao: Some("Despesa avulsa sem fornecedor identificado".to_string()),
        categoria: None,
        quitado_agora: None,
    };
    let saida: TituloAPagarLancado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.lancar_titulo_a_pagar.v1",
            &carga(&pagar),
            &s_pagar,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(saida.parcelas.len(), 1);

    // Os dois lançamentos (D/C balanceado) foram gravados de verdade, sem contraparte.
    assert_eq!(conta_lancamentos(&arm, empresa), 2);
}

#[test]
fn baixa_em_dia_quita_a_parcela_e_gera_lancamento_realizado() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.receber.criar", "financeiro.receber.baixar"],
    );

    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(100), 1);
    let cmd = BaixarRecebimento {
        parcela: titulo.parcelas[0],
        valor: Dinheiro::reais(100),
        data: hoje(),
        meio_pagamento: MeioPagamento::Dinheiro,
        conta_destino: None,
    };
    let saida = d
        .executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let baixada: RecebimentoBaixado = postcard::from_bytes(&saida).unwrap();

    assert!(baixada.parcela_quitada);
    assert_eq!(baixada.saldo_restante, Dinheiro::ZERO);
    assert_eq!(conta_baixas(&arm, empresa), 1);
    // 1 lançamento Confirmado (título) + 1 Realizado (baixa).
    assert_eq!(conta_lancamentos(&arm, empresa), 2);
}

/// Pedido explícito do usuário: o fluxo de caixa deve dizer de onde veio o dinheiro, não só
/// "Baixa da parcela N" — `ExtratoDisponivel` remonta `origem_modulo`/`origem_id` do título por
/// trás da baixa (aqui, `"avulso"`, o único origem que este teste consegue produzir sem
/// depender de outro módulo; `"os"`/`"vendas"`/`"compras"` seguem o mesmo caminho de SQL).
#[test]
fn extrato_disponivel_remonta_a_origem_do_titulo_por_tras_da_baixa() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.banco.ver",
        ],
    );

    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(100), 1);
    let cmd = BaixarRecebimento {
        parcela: titulo.parcelas[0],
        valor: Dinheiro::reais(100),
        data: hoje(),
        meio_pagamento: MeioPagamento::Dinheiro,
        conta_destino: None,
    };
    d.executar_comando(
        "financeiro.baixar_recebimento.v1",
        &carga(&cmd),
        &s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();

    let saida = d
        .executar_consulta(
            "financeiro.extrato_disponivel.v1",
            &carga(&ExtratoDisponivel {
                periodo: Periodo::novo(hoje().mais_dias(-1), hoje()),
                conta: None,
            }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let extrato: Vec<mod_financeiro::ItemMovimentoDisponivel> =
        postcard::from_bytes(&saida).unwrap();

    assert_eq!(extrato.len(), 1);
    // "avulso" nunca tem `origem_id` (não há agregado de outro módulo a apontar) — o
    // `origem_modulo` sozinho já é o sinal completo aqui; `"os"`/`"vendas"`/`"compras"` são os
    // casos que também preenchem `origem_id`, testados pelos próprios módulos de origem.
    assert_eq!(extrato[0].origem_modulo.as_deref(), Some("avulso"));
    assert_eq!(extrato[0].origem_id, None);
}

#[test]
fn baixa_parcial_deixa_saldo_e_nao_quita() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.receber.criar", "financeiro.receber.baixar"],
    );

    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(100), 1);
    let cmd = BaixarRecebimento {
        parcela: titulo.parcelas[0],
        valor: Dinheiro::reais(40),
        data: hoje(),
        meio_pagamento: MeioPagamento::Dinheiro,
        conta_destino: None,
    };
    let saida = d
        .executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let baixada: RecebimentoBaixado = postcard::from_bytes(&saida).unwrap();
    assert!(!baixada.parcela_quitada);
    assert_eq!(baixada.saldo_restante, Dinheiro::reais(60));
}

#[test]
fn sem_a_permissao_de_criar_o_lancamento_e_recusado() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(empresa, &["financeiro.receber.ver"]); // não pode criar

    let cmd = LancarTituloAReceber {
        cliente: Some(Id::novo()),
        valor_total: Dinheiro::reais(10),
        emissao: hoje(),
        parcelas: 1,
        primeiro_vencimento: hoje(),
        intervalo_dias: 30,
        observacao: None,
        categoria: None,
        quitado_agora: None,
    };
    let erro = d
        .executar_comando(
            "financeiro.lancar_titulo_a_receber.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::SEM_PERMISSAO);
    assert_eq!(conta_lancamentos(&arm, empresa), 0);
}

#[test]
fn baixa_acima_do_devido_falha_e_desfaz_tudo() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.receber.criar", "financeiro.receber.baixar"],
    );

    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(100), 1);
    let antes = conta_lancamentos(&arm, empresa);

    let cmd = BaixarRecebimento {
        parcela: titulo.parcelas[0],
        valor: Dinheiro::reais(150),
        data: hoje(),
        meio_pagamento: MeioPagamento::Dinheiro,
        conta_destino: None,
    };
    let erro = d
        .executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);
    // Nada foi gravado: nem o lançamento Realizado, nem a baixa.
    assert_eq!(conta_lancamentos(&arm, empresa), antes);
    assert_eq!(conta_baixas(&arm, empresa), 0);
}

#[test]
fn fluxo_a_pagar_espelha_o_a_receber() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.pagar.criar", "financeiro.pagar.baixar"],
    );

    let cmd = LancarTituloAPagar {
        fornecedor: Some(Id::novo()),
        valor_total: Dinheiro::reais(500),
        emissao: hoje(),
        parcelas: 2,
        primeiro_vencimento: hoje(),
        intervalo_dias: 30,
        observacao: Some("conta de luz".into()),
        categoria: None,
        quitado_agora: None,
    };
    let saida = d
        .executar_comando(
            "financeiro.lancar_titulo_a_pagar.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let titulo: TituloAPagarLancado = postcard::from_bytes(&saida).unwrap();
    assert_eq!(titulo.parcelas.len(), 2);
    assert_eq!(conta_lancamentos(&arm, empresa), 2);

    let baixa = BaixarPagamento {
        parcela: titulo.parcelas[0],
        valor: Dinheiro::reais(250),
        data: hoje(),
        meio_pagamento: MeioPagamento::Pix,
        conta_destino: None,
    };
    let saida = d
        .executar_comando(
            "financeiro.baixar_pagamento.v1",
            &carga(&baixa),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let baixado: PagamentoBaixado = postcard::from_bytes(&saida).unwrap();
    assert!(baixado.parcela_quitada);
    assert_eq!(baixado.saldo_restante, Dinheiro::ZERO);
    assert_eq!(conta_baixas(&arm, empresa), 1);
    assert_eq!(conta_lancamentos(&arm, empresa), 3);
}

fn cadastrar_caixa(d: &Despachante, arm: &Armazenamento, empresa: Id, s: &Sessao) -> Id {
    let cmd = CadastrarCaixa {
        nome: "Caixa 1".to_string(),
        local_operacao: None,
        conta_razao: conta_papel_caixa(arm, empresa),
        permite_negativo: false,
    };
    let saida = d
        .executar_comando(
            "financeiro.cadastrar_caixa.v1",
            &carga(&cmd),
            s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    postcard::from_bytes::<mod_financeiro::CaixaCadastrado>(&saida)
        .unwrap()
        .caixa
}

#[test]
fn ciclo_completo_de_caixa_abre_suprimenta_sangra_e_fecha_sem_quebra() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.caixa.cadastrar",
            "financeiro.caixa.abrir",
            "financeiro.caixa.suprimento",
            "financeiro.caixa.sangria",
            "financeiro.caixa.fechar",
        ],
    );

    let caixa = cadastrar_caixa(&d, &arm, empresa, &s);

    let abertura = AbrirCaixa {
        caixa,
        valor_abertura: Dinheiro::reais(100),
    };
    let saida = d
        .executar_comando(
            "financeiro.abrir_caixa.v1",
            &carga(&abertura),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let aberto: CaixaFoiAberto = postcard::from_bytes(&saida).unwrap();
    assert!(aberto.lancamento_suprimento.is_some());

    let suprimento = RegistrarSuprimento {
        sessao: aberto.sessao,
        valor: Dinheiro::reais(50),
    };
    let saida = d
        .executar_comando(
            "financeiro.registrar_suprimento.v1",
            &carga(&suprimento),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let _: SuprimentoFoiRegistrado = postcard::from_bytes(&saida).unwrap();

    let sangria = RegistrarSangria {
        sessao: aberto.sessao,
        valor: Dinheiro::reais(30),
        motivo: "Troco para o cofre".to_string(),
    };
    let saida = d
        .executar_comando(
            "financeiro.registrar_sangria.v1",
            &carga(&sangria),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let _: SangriaFoiRegistrada = postcard::from_bytes(&saida).unwrap();

    // 100 (abertura) + 50 (suprimento) − 30 (sangria) = 120, sem quebra.
    let fechamento = FecharCaixa {
        sessao: aberto.sessao,
        valor_contado: Dinheiro::reais(120),
        motivo: None,
    };
    let saida = d
        .executar_comando(
            "financeiro.fechar_caixa.v1",
            &carga(&fechamento),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let fechado: CaixaFoiFechado = postcard::from_bytes(&saida).unwrap();
    assert_eq!(fechado.valor_esperado, Dinheiro::reais(120));
    assert_eq!(fechado.quebra, Dinheiro::ZERO);
    assert!(fechado.lancamento_ajuste.is_none());
}

#[test]
fn abrir_caixa_recusa_uma_segunda_sessao_no_mesmo_caixa() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.caixa.cadastrar", "financeiro.caixa.abrir"],
    );
    let caixa = cadastrar_caixa(&d, &arm, empresa, &s);

    let abrir = AbrirCaixa {
        caixa,
        valor_abertura: Dinheiro::ZERO,
    };
    d.executar_comando(
        "financeiro.abrir_caixa.v1",
        &carga(&abrir),
        &s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();

    let erro = d
        .executar_comando(
            "financeiro.abrir_caixa.v1",
            &carga(&abrir),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::ESTADO_INVALIDO);
}

#[test]
fn sangria_acima_do_saldo_do_caixa_e_recusada() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.caixa.cadastrar",
            "financeiro.caixa.abrir",
            "financeiro.caixa.sangria",
        ],
    );
    let caixa = cadastrar_caixa(&d, &arm, empresa, &s);
    let abertura = AbrirCaixa {
        caixa,
        valor_abertura: Dinheiro::reais(100),
    };
    let saida = d
        .executar_comando(
            "financeiro.abrir_caixa.v1",
            &carga(&abertura),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let aberto: CaixaFoiAberto = postcard::from_bytes(&saida).unwrap();

    let sangria = RegistrarSangria {
        sessao: aberto.sessao,
        valor: Dinheiro::reais(150),
        motivo: "tentativa acima do saldo".to_string(),
    };
    let erro = d
        .executar_comando(
            "financeiro.registrar_sangria.v1",
            &carga(&sangria),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);
}

#[test]
fn fechamento_com_quebra_acima_da_tolerancia_exige_motivo_e_gera_ajuste() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.caixa.cadastrar",
            "financeiro.caixa.abrir",
            "financeiro.caixa.fechar",
        ],
    );
    let caixa = cadastrar_caixa(&d, &arm, empresa, &s);
    let abertura = AbrirCaixa {
        caixa,
        valor_abertura: Dinheiro::reais(100),
    };
    let saida = d
        .executar_comando(
            "financeiro.abrir_caixa.v1",
            &carga(&abertura),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let aberto: CaixaFoiAberto = postcard::from_bytes(&saida).unwrap();

    let sem_motivo = FecharCaixa {
        sessao: aberto.sessao,
        valor_contado: Dinheiro::reais(80),
        motivo: None,
    };
    let erro = d
        .executar_comando(
            "financeiro.fechar_caixa.v1",
            &carga(&sem_motivo),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);

    let com_motivo = FecharCaixa {
        sessao: aberto.sessao,
        valor_contado: Dinheiro::reais(80),
        motivo: Some("gaveta batida errada no troco".to_string()),
    };
    let saida = d
        .executar_comando(
            "financeiro.fechar_caixa.v1",
            &carga(&com_motivo),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let fechado: CaixaFoiFechado = postcard::from_bytes(&saida).unwrap();
    assert_eq!(fechado.quebra, Dinheiro::reais(-20));
    assert!(fechado.lancamento_ajuste.is_some());
}

#[test]
fn baixar_pagamento_recusa_uma_parcela_a_receber() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.receber.criar", "financeiro.pagar.baixar"],
    );

    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(100), 1);
    let cmd = BaixarPagamento {
        parcela: titulo.parcelas[0],
        valor: Dinheiro::reais(100),
        data: hoje(),
        meio_pagamento: MeioPagamento::Pix,
        conta_destino: None,
    };
    let erro = d
        .executar_comando(
            "financeiro.baixar_pagamento.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);
    assert_eq!(conta_baixas(&arm, empresa), 0);
}

#[test]
fn titulos_a_receber_em_aberto_lista_por_vencimento_e_ignora_quitados() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.receber.ver",
        ],
    );

    let aberto = lancar(&d, &arm, empresa, &s, Dinheiro::reais(100), 1);
    let quitado = lancar(&d, &arm, empresa, &s, Dinheiro::reais(50), 1);
    let cmd = BaixarRecebimento {
        parcela: quitado.parcelas[0],
        valor: Dinheiro::reais(50),
        data: hoje(),
        meio_pagamento: MeioPagamento::Dinheiro,
        conta_destino: None,
    };
    d.executar_comando(
        "financeiro.baixar_recebimento.v1",
        &carga(&cmd),
        &s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();

    let saida = d
        .executar_consulta(
            "financeiro.titulos_a_receber_em_aberto.v1",
            &carga(&TitulosAReceberEmAberto),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let itens: Vec<ItemTituloEmAberto> = postcard::from_bytes(&saida).unwrap();

    assert_eq!(itens.len(), 1);
    assert_eq!(itens[0].titulo, aberto.titulo);
    assert_eq!(itens[0].saldo(), Dinheiro::reais(100));
}

#[test]
fn parcelas_a_receber_no_periodo_inclui_quitadas_e_total_recebido_soma_a_baixa() {
    // Pedido explícito do usuário: ao contrário de `TitulosAReceberEmAberto`, a listagem de
    // Contas a Receber precisa mostrar também o que já foi recebido, não só o em aberto.
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.receber.ver",
        ],
    );

    let aberto = lancar(&d, &arm, empresa, &s, Dinheiro::reais(100), 1);
    let quitado = lancar(&d, &arm, empresa, &s, Dinheiro::reais(50), 1);
    let cmd = BaixarRecebimento {
        parcela: quitado.parcelas[0],
        valor: Dinheiro::reais(50),
        data: hoje(),
        meio_pagamento: MeioPagamento::Dinheiro,
        conta_destino: None,
    };
    d.executar_comando(
        "financeiro.baixar_recebimento.v1",
        &carga(&cmd),
        &s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();

    let periodo = Periodo::novo(hoje().mais_dias(-1), hoje().mais_dias(1));
    let saida = d
        .executar_consulta(
            "financeiro.parcelas_a_receber_no_periodo.v1",
            &carga(&ParcelasAReceberNoPeriodo { periodo }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let itens: Vec<ItemTituloEmAberto> = postcard::from_bytes(&saida).unwrap();
    assert_eq!(itens.len(), 2);
    assert!(itens.iter().any(|i| i.titulo == aberto.titulo));
    assert!(itens.iter().any(|i| i.titulo == quitado.titulo));

    let saida = d
        .executar_consulta(
            "financeiro.total_recebido_no_periodo.v1",
            &carga(&TotalRecebidoNoPeriodo { periodo }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let total: Dinheiro = postcard::from_bytes(&saida).unwrap();
    assert_eq!(total, Dinheiro::reais(50));
}

#[test]
fn titulos_a_receber_em_aberto_sem_permissao_e_recusado() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(empresa, &[]);

    let erro = d
        .executar_consulta(
            "financeiro.titulos_a_receber_em_aberto.v1",
            &carga(&TitulosAReceberEmAberto),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::SEM_PERMISSAO);
}

#[test]
fn estornar_baixa_reverte_o_lancamento_e_reabre_a_parcela() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.receber.estornar",
        ],
    );

    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(100), 1);
    let baixada: RecebimentoBaixado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&BaixarRecebimento {
                parcela: titulo.parcelas[0],
                valor: Dinheiro::reais(100),
                data: hoje(),
                meio_pagamento: MeioPagamento::Dinheiro,
                conta_destino: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(baixada.parcela_quitada);
    // 1 Confirmado (título) + 1 Realizado (baixa).
    assert_eq!(conta_lancamentos(&arm, empresa), 2);

    let estornada: mod_financeiro::BaixaFoiEstornada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.estornar_baixa.v1",
            &carga(&EstornarBaixa {
                baixa: baixada.baixa,
                motivo: "cliente pagou por engano, devolvido em dinheiro".to_string(),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(estornada.parcela, titulo.parcelas[0]);
    // + 1 lançamento de estorno.
    assert_eq!(conta_lancamentos(&arm, empresa), 3);

    // A parcela reabriu — uma nova baixa total volta a funcionar.
    let rebaixada: RecebimentoBaixado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&BaixarRecebimento {
                parcela: titulo.parcelas[0],
                valor: Dinheiro::reais(100),
                data: hoje(),
                meio_pagamento: MeioPagamento::Dinheiro,
                conta_destino: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(rebaixada.parcela_quitada);

    // Estornar a mesma baixa de novo é recusado (idempotência).
    let erro = d
        .executar_comando(
            "financeiro.estornar_baixa.v1",
            &carga(&EstornarBaixa {
                baixa: baixada.baixa,
                motivo: "tentativa de estorno duplicado".to_string(),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::ESTADO_INVALIDO);
}

#[test]
fn renegociar_titulo_consolida_o_saldo_em_aberto_num_titulo_novo() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.receber.renegociar",
        ],
    );

    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(200), 2);
    // Quita a primeira parcela; a segunda (100) fica em aberto.
    d.executar_comando(
        "financeiro.baixar_recebimento.v1",
        &carga(&BaixarRecebimento {
            parcela: titulo.parcelas[0],
            valor: Dinheiro::reais(100),
            data: hoje(),
            meio_pagamento: MeioPagamento::Dinheiro,
            conta_destino: None,
        }),
        &s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();
    let lancamentos_antes = conta_lancamentos(&arm, empresa);

    let renegociado: mod_financeiro::TituloFoiRenegociado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.renegociar_titulo.v1",
            &carga(&RenegociarTitulo {
                titulo: titulo.titulo,
                numero_parcelas: 1,
                primeiro_vencimento: hoje().mais_dias(60),
                intervalo_dias: 0,
                politica_juros: PoliticaJuros::Nenhum,
                taxa_juros: None,
                multa: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(renegociado.saldo, Dinheiro::reais(100));
    assert_ne!(renegociado.titulo_novo, titulo.titulo);
    // Renegociação não posta no Razão — a receita já foi reconhecida na emissão original.
    assert_eq!(conta_lancamentos(&arm, empresa), lancamentos_antes);

    // Sem saldo em aberto (título já totalmente absorvido/quitado), renegociar é recusado.
    let erro = d
        .executar_comando(
            "financeiro.renegociar_titulo.v1",
            &carga(&RenegociarTitulo {
                titulo: titulo.titulo,
                numero_parcelas: 1,
                primeiro_vencimento: hoje().mais_dias(60),
                intervalo_dias: 0,
                politica_juros: PoliticaJuros::Nenhum,
                taxa_juros: None,
                multa: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);
}

#[test]
fn estornar_baixa_de_parcela_ja_renegociada_e_recusado() {
    // Regressão: `Parcela::reverter_baixa` sempre pousa em `Parcial`/`Aberta`, sem saber que
    // a parcela pode ter avançado para `Renegociada` — reverter uma baixa antiga sem checar
    // isso reabriria uma parcela cujo saldo já foi consolidado no título novo da
    // renegociação, duplicando a dívida.
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.receber.renegociar",
            "financeiro.receber.estornar",
        ],
    );

    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(200), 1);
    // Baixa parcial: a parcela fica `Parcial`, ainda com saldo — e com uma baixa no histórico.
    let baixada: RecebimentoBaixado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&BaixarRecebimento {
                parcela: titulo.parcelas[0],
                valor: Dinheiro::reais(80),
                data: hoje(),
                meio_pagamento: MeioPagamento::Dinheiro,
                conta_destino: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(!baixada.parcela_quitada);

    // Renegocia o saldo em aberto (120) — a parcela original vira `Renegociada`.
    d.executar_comando(
        "financeiro.renegociar_titulo.v1",
        &carga(&RenegociarTitulo {
            titulo: titulo.titulo,
            numero_parcelas: 1,
            primeiro_vencimento: hoje().mais_dias(30),
            intervalo_dias: 0,
            politica_juros: PoliticaJuros::Nenhum,
            taxa_juros: None,
            multa: None,
        }),
        &s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();

    // Estornar a baixa parcial dada antes da renegociação é recusado — não pousaria em lugar
    // nenhum coerente (a parcela já não representa a dívida viva).
    let erro = d
        .executar_comando(
            "financeiro.estornar_baixa.v1",
            &carga(&EstornarBaixa {
                baixa: baixada.baixa,
                motivo: "tentativa de estorno pós-renegociação".to_string(),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::ESTADO_INVALIDO);
}

#[test]
fn criar_conta_bancaria_abre_contas_sucessivas_e_recebe_baixa() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.banco.criar",
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
        ],
    );

    let primeira: mod_financeiro::ContaBancariaCriada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.criar_conta_bancaria.v1",
            &carga(&CriarContaBancaria {
                nome: "Nubank".to_string(),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(primeira.codigo, "1.1.05");

    let segunda: mod_financeiro::ContaBancariaCriada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.criar_conta_bancaria.v1",
            &carga(&CriarContaBancaria {
                nome: "Banco do Brasil".to_string(),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(segunda.codigo, "1.1.06");
    assert_ne!(primeira.conta, segunda.conta);

    // A conta nova recebe baixa de verdade, como o Caixa.
    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(300), 1);
    let baixada: RecebimentoBaixado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&BaixarRecebimento {
                parcela: titulo.parcelas[0],
                valor: Dinheiro::reais(300),
                data: hoje(),
                meio_pagamento: MeioPagamento::Dinheiro,
                conta_destino: Some(primeira.conta),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(baixada.parcela_quitada);
}

#[test]
fn meio_pagamento_dinheiro_cai_no_caixa_pix_e_cartao_caem_no_banco() {
    // Pedido explícito do usuário (2026-09-15): "se for dinheiro cai na conta caixa, se não
    // cai na conta bancária" — sem `conta_destino` explícito, o meio de pagamento decide.
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.receber.criar", "financeiro.receber.baixar"],
    );

    let baixar = |valor: Dinheiro, meio: MeioPagamento| {
        let titulo = lancar(&d, &arm, empresa, &s, valor, 1);
        d.executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&BaixarRecebimento {
                parcela: titulo.parcelas[0],
                valor,
                data: hoje(),
                meio_pagamento: meio,
                conta_destino: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    };

    baixar(Dinheiro::reais(50), MeioPagamento::Dinheiro);
    baixar(Dinheiro::reais(70), MeioPagamento::Pix);
    baixar(Dinheiro::reais(30), MeioPagamento::Cartao);

    assert_eq!(
        saldo_papel(&arm, empresa, PapelConta::Caixa),
        Dinheiro::reais(50)
    );
    assert_eq!(
        saldo_papel(&arm, empresa, PapelConta::Bancos),
        Dinheiro::reais(100)
    );
}

fn conta_papel(arm: &Armazenamento, empresa: Id, papel: PapelConta) -> Id {
    let ctx = ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo());
    arm.escritor()
        .executar(ctx, move |uow| {
            let repo = RepositorioRazao::novo(uow);
            Contas::nova(&repo, empresa).papel(papel).map_err(liga)
        })
        .unwrap()
        .valor()
}

/// O saldo `Realizado` de uma conta pelo papel dela — usado pra confirmar em qual conta
/// (Caixa ou Bancos) uma baixa realmente pousou, conforme o `meio_pagamento`.
fn saldo_papel(arm: &Armazenamento, empresa: Id, papel: PapelConta) -> Dinheiro {
    let conta = conta_papel(arm, empresa, papel);
    let ctx = ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo());
    arm.escritor()
        .executar(ctx, move |uow| {
            RepositorioRazao::novo(uow)
                .saldo_realizado(conta)
                .map_err(liga)
        })
        .unwrap()
        .valor()
}

#[test]
fn criar_categoria_aparece_na_lista_de_ativas() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.categoria.criar", "financeiro.categoria.ver"],
    );

    let criada: CategoriaCriada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.criar_categoria.v1",
            &carga(&CriarCategoria {
                nome: "Aluguel".to_string(),
                especie: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();

    let lista: Vec<CategoriaFinanceira> = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.categorias.v1",
            &carga(&Categorias),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0].id, criada.categoria);
    assert_eq!(lista[0].nome, "Aluguel");

    // Nome vazio é recusado.
    let erro = d
        .executar_comando(
            "financeiro.criar_categoria.v1",
            &carga(&CriarCategoria {
                nome: "   ".to_string(),
                especie: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::ENTRADA_INVALIDA);
}

#[test]
fn criar_recorrencia_nao_lanca_na_hora_e_materializar_e_idempotente() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.recorrencia.criar", "financeiro.categoria.criar"],
    );
    let conta_despesa = conta_papel(&arm, empresa, PapelConta::DespesaAdministrativa);

    let categoria: CategoriaCriada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.criar_categoria.v1",
            &carga(&CriarCategoria {
                nome: "Aluguel".to_string(),
                especie: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();

    let fornecedor = Id::novo();
    let _criada: RecorrenciaCriada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.criar_recorrencia.v1",
            &carga(&CriarRecorrencia {
                descricao: "Aluguel da loja".to_string(),
                especie: mod_financeiro::EspecieTitulo::Pagar,
                contraparte: Some(Contraparte::Fornecedor(fornecedor)),
                tipo_valor: TipoValor::Fixo,
                valor_fixo: Some(Dinheiro::reais(2200)),
                indice: None,
                media_ultimos_n: None,
                periodicidade: Periodicidade::Mensal,
                // O dia de hoje e 20 dias de antecedência: exatamente uma ocorrência na
                // janela em qualquer data ("dia 1" + 35 dias pegava duas no fim do mês).
                dia_referencia: Some(u8::try_from(hoje().dia()).unwrap()),
                expressao_cron: None,
                inicio: hoje(),
                fim: None,
                conta_contrapartida: conta_despesa,
                centro_custo: None,
                categoria: Some(categoria.categoria),
                antecedencia_geracao_dias: 20,
                intervalo_meses: 1,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();

    // Nenhum título nasce ao criar a regra.
    assert_eq!(conta_lancamentos(&arm, empresa), 0);

    let ctx = ctx_direto(empresa);
    let gerados: Vec<Id> = arm
        .escritor()
        .executar(
            ContextoEscrita::novo(empresa, ctx.usuario, ctx.dispositivo, Id::novo()),
            move |uow| materializar_recorrencias_pendentes(&ctx, uow).map_err(liga_erro),
        )
        .unwrap()
        .valor();
    assert_eq!(gerados.len(), 1);
    assert_eq!(conta_lancamentos(&arm, empresa), 1);

    // Rodar de novo no mesmo dia não duplica (a checagem é contra o título já gravado).
    let ctx2 = ctx_direto(empresa);
    let gerados2: Vec<Id> = arm
        .escritor()
        .executar(
            ContextoEscrita::novo(empresa, ctx2.usuario, ctx2.dispositivo, Id::novo()),
            move |uow| materializar_recorrencias_pendentes(&ctx2, uow).map_err(liga_erro),
        )
        .unwrap()
        .valor();
    assert!(gerados2.is_empty());
    assert_eq!(conta_lancamentos(&arm, empresa), 1);
}

#[test]
fn criar_recorrencia_sem_contraparte_materializa_titulo_avulso() {
    // Pedido explícito do usuário: cliente/fornecedor não são obrigatórios ao lançar uma
    // recorrência — um débito automático recorrente sem pessoa identificada continua
    // funcionando, igual a um título avulso.
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.recorrencia.criar", "financeiro.receber.ver"],
    );
    let amb = ambiente(empresa);
    let conta_despesa = conta_papel(&arm, empresa, PapelConta::DespesaAdministrativa);

    let criada: RecorrenciaCriada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.criar_recorrencia.v1",
            &carga(&CriarRecorrencia {
                descricao: "Tarifa bancária mensal".to_string(),
                especie: mod_financeiro::EspecieTitulo::Pagar,
                contraparte: None,
                tipo_valor: TipoValor::Fixo,
                valor_fixo: Some(Dinheiro::reais(35)),
                indice: None,
                media_ultimos_n: None,
                periodicidade: Periodicidade::Mensal,
                // O dia de hoje e 20 dias de antecedência: exatamente uma ocorrência na
                // janela em qualquer data ("dia 1" + 35 dias pegava duas no fim do mês).
                dia_referencia: Some(u8::try_from(hoje().dia()).unwrap()),
                expressao_cron: None,
                inicio: hoje(),
                fim: None,
                conta_contrapartida: conta_despesa,
                centro_custo: None,
                categoria: None,
                antecedencia_geracao_dias: 20,
                intervalo_meses: 1,
            }),
            &s,
            &amb,
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();

    let ctx = ctx_direto(empresa);
    let gerados: Vec<Id> = arm
        .escritor()
        .executar(
            ContextoEscrita::novo(empresa, ctx.usuario, ctx.dispositivo, Id::novo()),
            move |uow| materializar_recorrencias_pendentes(&ctx, uow).map_err(liga_erro),
        )
        .unwrap()
        .valor();
    assert_eq!(gerados.len(), 1);

    let titulo: Option<mod_financeiro::Titulo> = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.titulo_da_origem.v1",
            &carga(&TituloDaOrigem {
                origem_modulo: "financeiro_recorrencia".to_string(),
                origem_id: criada.recorrencia,
            }),
            &s,
            &amb,
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(titulo.unwrap().contraparte.is_none());
}

fn liga_erro(e: cardeal_kernel::Erro) -> ErroArmazenamento {
    ErroArmazenamento::Sqlite(e.to_string())
}

#[test]
fn total_por_categoria_no_periodo_agrega_o_que_foi_baixado() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.categoria.criar",
            "financeiro.categoria.ver",
        ],
    );

    let categoria: CategoriaCriada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.criar_categoria.v1",
            &carga(&CriarCategoria {
                nome: "Assinatura SaaS — Cliente X".to_string(),
                especie: Some(mod_financeiro::EspecieTitulo::Receber),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();

    let cmd = LancarTituloAReceber {
        cliente: Some(Id::novo()),
        valor_total: Dinheiro::reais(500),
        emissao: hoje(),
        parcelas: 1,
        primeiro_vencimento: hoje(),
        intervalo_dias: 30,
        observacao: None,
        categoria: Some(categoria.categoria),
        quitado_agora: None,
    };
    let lancado: TituloAReceberLancado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.lancar_titulo_a_receber.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();

    d.executar_comando(
        "financeiro.baixar_recebimento.v1",
        &carga(&BaixarRecebimento {
            parcela: lancado.parcelas[0],
            valor: Dinheiro::reais(500),
            data: hoje(),
            meio_pagamento: MeioPagamento::Dinheiro,
            conta_destino: None,
        }),
        &s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();

    let totais: Vec<ItemTotalPorCategoria> = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.total_por_categoria_no_periodo.v1",
            &carga(&TotalPorCategoriaNoPeriodo {
                periodo: Periodo::novo(hoje().mais_dias(-1), hoje().mais_dias(1)),
            }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();

    assert_eq!(totais.len(), 1);
    assert_eq!(totais[0].categoria, Some(categoria.categoria));
    assert_eq!(totais[0].total_baixado, Dinheiro::reais(500));
    assert_eq!(totais[0].competencia, hoje().competencia());
}

#[test]
fn titulo_da_origem_encontra_o_titulo_vinculado_a_outro_modulo() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(empresa, &["financeiro.receber.ver"]);
    let amb = ambiente(empresa);
    let cliente = Id::novo();
    let ordem_de_servico = Id::novo();

    // Um título gravado do jeito que `mod-os::FaturarOrdemServico` grava — direto pelo
    // construtor + `inserir_titulo`, com `origem("os", Some(id))` — não pelo comando
    // `LancarTituloAReceber` (que sempre nasce "avulso").
    let ctx_escrita = ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo());
    let titulo_id = arm
        .escritor()
        .executar(ctx_escrita, move |uow| {
            let tcp = ConstrutorTitulo::novo(
                empresa,
                EspecieTitulo::Receber,
                Some(Contraparte::Cliente(cliente)),
                Dinheiro::reais(240),
                hoje(),
            )
            .origem("os", Some(ordem_de_servico))
            .parcelas(1, hoje(), 0)
            .construir()
            .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))?;
            RepositorioFinanceiro::novo(uow).inserir_titulo(&tcp)?;
            Ok(tcp.titulo.id)
        })
        .unwrap()
        .valor;

    // Encontra pelo par origem_modulo/origem_id.
    let achado: Option<mod_financeiro::Titulo> = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.titulo_da_origem.v1",
            &carga(&TituloDaOrigem {
                origem_modulo: "os".to_string(),
                origem_id: ordem_de_servico,
            }),
            &s,
            &amb,
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(achado.unwrap().id, titulo_id);

    // Um id de origem diferente não encontra nada.
    let nada: Option<mod_financeiro::Titulo> = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.titulo_da_origem.v1",
            &carga(&TituloDaOrigem {
                origem_modulo: "os".to_string(),
                origem_id: Id::novo(),
            }),
            &s,
            &amb,
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(nada.is_none());
}

/// Pedido do usuário (2026-12-05): a OS faturada já nasce com a categoria "Receita de
/// serviços", a venda e o PDV com "Venda de mercadorias"; a que vem escolhida fica, e conta a
/// pagar de outro módulo não ganha categoria por adivinhação.
#[test]
fn receita_de_outro_modulo_sem_categoria_ganha_a_da_receita_que_ela_e() {
    let (_dir, arm, empresa) = base();
    let ctx_escrita = ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo());
    let ids = arm
        .escritor()
        .executar(ctx_escrita, move |uow| {
            mod_financeiro::semear_plano_gerencial(uow, empresa)
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))?;
            let mut ids = Vec::new();
            for (especie, origem) in [
                (EspecieTitulo::Receber, "os"),
                (EspecieTitulo::Receber, "pdv"),
                (EspecieTitulo::Receber, "vendas"),
                (EspecieTitulo::Pagar, "compras"),
            ] {
                let tcp =
                    ConstrutorTitulo::novo(empresa, especie, None, Dinheiro::reais(100), hoje())
                        .origem(origem, Some(Id::novo()))
                        .parcelas(1, hoje(), 0)
                        .construir()
                        .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))?;
                RepositorioFinanceiro::novo(uow).inserir_titulo(&tcp)?;
                ids.push(tcp.titulo.id);
            }
            Ok(ids)
        })
        .unwrap()
        .valor;
    let categoria_de = |titulo: Id| -> Option<String> {
        arm.leitor()
            .consultar(|c| {
                c.query_row(
                    "SELECT c.nome FROM financeiro_titulo t
                     LEFT JOIN financeiro_categoria c ON c.id = t.categoria WHERE t.id = ?1",
                    [titulo.em_bytes().as_slice()],
                    |r| r.get::<_, Option<String>>(0),
                )
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            })
            .unwrap()
    };
    assert_eq!(categoria_de(ids[0]).as_deref(), Some("Receita de Serviços"));
    assert_eq!(
        categoria_de(ids[1]).as_deref(),
        Some("Venda de Mercadorias")
    );
    assert_eq!(
        categoria_de(ids[2]).as_deref(),
        Some("Venda de Mercadorias")
    );
    assert_eq!(categoria_de(ids[3]), None);
}

#[test]
fn baixas_da_parcela_lista_o_historico_mais_recente_primeiro_e_marca_estorno() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.receber.estornar",
            "financeiro.receber.ver",
        ],
    );
    let amb = ambiente(empresa);

    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(200), 1);
    let baixa1: RecebimentoBaixado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&BaixarRecebimento {
                parcela: titulo.parcelas[0],
                valor: Dinheiro::reais(50),
                data: hoje(),
                meio_pagamento: MeioPagamento::Dinheiro,
                conta_destino: None,
            }),
            &s,
            &amb,
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    let _baixa2: RecebimentoBaixado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&BaixarRecebimento {
                parcela: titulo.parcelas[0],
                valor: Dinheiro::reais(150),
                data: hoje().mais_dias(1),
                meio_pagamento: MeioPagamento::Dinheiro,
                conta_destino: None,
            }),
            &s,
            &amb,
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();

    let historico: Vec<mod_financeiro::ItemBaixa> = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.baixas_da_parcela.v1",
            &carga(&mod_financeiro::BaixasDaParcela {
                parcela: titulo.parcelas[0],
            }),
            &s,
            &amb,
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(historico.len(), 2);
    // Mais recente primeiro.
    assert_eq!(historico[0].valor_recebido, Dinheiro::reais(150));
    assert_eq!(historico[1].valor_recebido, Dinheiro::reais(50));
    assert!(!historico[0].estornada && !historico[1].estornada);

    // Estorna a primeira baixa (a mais antiga) e confere que o histórico reflete isso.
    d.executar_comando(
        "financeiro.estornar_baixa.v1",
        &carga(&EstornarBaixa {
            baixa: baixa1.baixa,
            motivo: "valor lançado errado".to_string(),
        }),
        &s,
        &amb,
        arm.escritor(),
    )
    .unwrap();

    let historico: Vec<mod_financeiro::ItemBaixa> = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.baixas_da_parcela.v1",
            &carga(&mod_financeiro::BaixasDaParcela {
                parcela: titulo.parcelas[0],
            }),
            &s,
            &amb,
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    let estornada = historico.iter().find(|b| b.baixa == baixa1.baixa).unwrap();
    assert!(estornada.estornada);
}

#[test]
fn comando_materializar_recupera_ocorrencias_que_passaram_com_o_sistema_fechado() {
    // A regra semanal começou há 20 dias e ninguém rodou a geração desde então: as três
    // ocorrências já vencidas (hoje-20, hoje-13, hoje-6) nascem de uma vez, pelo comando que o
    // desktop dispara ao entrar — e rodar de novo não duplica.
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(empresa, &["financeiro.recorrencia.criar"]);
    let conta_despesa = conta_papel(&arm, empresa, PapelConta::DespesaAdministrativa);

    let _criada: RecorrenciaCriada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.criar_recorrencia.v1",
            &carga(&CriarRecorrencia {
                descricao: "Diarista".to_string(),
                especie: mod_financeiro::EspecieTitulo::Pagar,
                contraparte: None,
                tipo_valor: TipoValor::Fixo,
                valor_fixo: Some(Dinheiro::reais(150)),
                indice: None,
                media_ultimos_n: None,
                periodicidade: Periodicidade::Semanal,
                dia_referencia: None,
                expressao_cron: None,
                inicio: hoje().mais_dias(-20),
                fim: None,
                conta_contrapartida: conta_despesa,
                centro_custo: None,
                categoria: None,
                antecedencia_geracao_dias: 0,
                intervalo_meses: 1,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();

    let materializar = || -> Vec<Id> {
        postcard::from_bytes(
            &d.executar_comando(
                "financeiro.materializar_recorrencias.v1",
                &carga(&mod_financeiro::MaterializarRecorrencias),
                &s,
                &ambiente(empresa),
                arm.escritor(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    assert_eq!(materializar().len(), 3);
    assert_eq!(conta_lancamentos(&arm, empresa), 3);
    assert!(materializar().is_empty());
    assert_eq!(conta_lancamentos(&arm, empresa), 3);
}

/// Lança um título a receber de parcela única, vencendo em `venc`.
fn receber(
    d: &Despachante,
    s: &Sessao,
    arm: &Armazenamento,
    empresa: Id,
    reais: i64,
    venc: Data,
) -> (Id, Id) {
    let t: TituloAReceberLancado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.lancar_titulo_a_receber.v1",
            &carga(&LancarTituloAReceber {
                cliente: None,
                valor_total: Dinheiro::reais(reais),
                emissao: venc.min(hoje()),
                parcelas: 1,
                primeiro_vencimento: venc,
                intervalo_dias: 0,
                observacao: Some(format!("Serviço de R$ {reais}")),
                categoria: None,
                quitado_agora: None,
            }),
            s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    (t.titulo, t.parcelas[0])
}

fn situacao(
    d: &Despachante,
    s: &Sessao,
    arm: &Armazenamento,
    empresa: Id,
    parcela: Id,
) -> mod_financeiro::SituacaoNaData {
    postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.situacao_da_parcela.v1",
            &carga(&mod_financeiro::SituacaoDaParcela {
                parcela,
                data: hoje(),
            }),
            s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap()
}

#[test]
fn baixa_em_lote_quita_pelo_total_devido_com_juros_e_e_tudo_ou_nada() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.receber.ver",
            "financeiro.receber.renegociar",
        ],
    );

    // Uma parcela vencida há 10 dias com multa de 2% (via renegociação, que é quem aceita
    // política de juros), e duas em dia.
    let (titulo_velho, _) = receber(&d, &s, &arm, empresa, 100, hoje().mais_dias(-30));
    let renegociado: mod_financeiro::TituloFoiRenegociado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.renegociar_titulo.v1",
            &carga(&RenegociarTitulo {
                titulo: titulo_velho,
                numero_parcelas: 1,
                primeiro_vencimento: hoje().mais_dias(-10),
                intervalo_dias: 0,
                politica_juros: PoliticaJuros::Nenhum,
                taxa_juros: None,
                multa: Some(Percentual::pontos(2)),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    let abertas: Vec<ItemTituloEmAberto> = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.titulos_a_receber_em_aberto.v1",
            &carga(&TitulosAReceberEmAberto),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    let vencida = abertas
        .iter()
        .find(|p| p.titulo == renegociado.titulo_novo)
        .unwrap()
        .parcela;
    let (_, em_dia_1) = receber(&d, &s, &arm, empresa, 200, hoje().mais_dias(5));
    let (_, em_dia_2) = receber(&d, &s, &arm, empresa, 300, hoje().mais_dias(5));

    // A situação na data já traz a multa: é isso que a tela sugere para quitar.
    let sit = situacao(&d, &s, &arm, empresa, vencida);
    assert_eq!(sit.principal, Dinheiro::reais(100));
    assert_eq!(sit.multa, Dinheiro::reais(2));
    assert_eq!(sit.total_devido, Dinheiro::reais(102));

    let lote = |parcelas: Vec<Id>| {
        d.executar_comando(
            "financeiro.baixar_recebimentos_em_lote.v1",
            &carga(&mod_financeiro::BaixarRecebimentosEmLote(
                mod_financeiro::DadosBaixaEmLote {
                    parcelas,
                    data: hoje(),
                    meio_pagamento: MeioPagamento::Pix,
                    conta_destino: None,
                },
            )),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
    };

    let feitas: mod_financeiro::BaixasEmLoteFeitas =
        postcard::from_bytes(&lote(vec![vencida, em_dia_1]).unwrap()).unwrap();
    assert_eq!(feitas.quantidade, 2);
    assert_eq!(feitas.total, Dinheiro::reais(302));
    // A vencida quitou de verdade (a multa entrou junto), não virou parcial.
    assert!(situacao(&d, &s, &arm, empresa, vencida)
        .total_devido
        .e_zero());

    // Lote com uma já quitada: recusado inteiro — a outra continua em aberto.
    lote(vec![em_dia_2, vencida]).unwrap_err();
    assert_eq!(
        situacao(&d, &s, &arm, empresa, em_dia_2).total_devido,
        Dinheiro::reais(300)
    );
}

/// "Já foi pago": a conta paga agora nasce quitada — título, parcela e baixa num COMMIT só,
/// sem sobrar nada em aberto para dar baixa depois.
#[test]
fn lancar_ja_quitado_grava_titulo_e_baixa_juntos() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.pagar.criar", "financeiro.pagar.baixar"],
    );

    let cmd = LancarTituloAPagar {
        fornecedor: None,
        valor_total: Dinheiro::reais(80),
        emissao: hoje(),
        parcelas: 1,
        primeiro_vencimento: hoje(),
        intervalo_dias: 0,
        observacao: Some("Conta de luz".to_string()),
        categoria: None,
        quitado_agora: Some(QuitadoAgora {
            meio_pagamento: MeioPagamento::Dinheiro,
            conta: None,
        }),
    };
    d.executar_comando(
        "financeiro.lancar_titulo_a_pagar.v1",
        &carga(&cmd),
        &s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();

    assert_eq!(conta_baixas(&arm, empresa), 1);
    // 1 Confirmado (título) + 1 Realizado (baixa).
    assert_eq!(conta_lancamentos(&arm, empresa), 2);
}

/// Sem permissão de baixar, o "já recebido" é recusado inteiro — nem o título fica gravado.
#[test]
fn lancar_ja_quitado_sem_permissao_de_baixa_nao_grava_nada() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(empresa, &["financeiro.receber.criar"]);

    let mut cmd = LancarTituloAReceber {
        cliente: None,
        valor_total: Dinheiro::reais(50),
        emissao: hoje(),
        parcelas: 1,
        primeiro_vencimento: hoje(),
        intervalo_dias: 0,
        observacao: None,
        categoria: None,
        quitado_agora: Some(QuitadoAgora {
            meio_pagamento: MeioPagamento::Pix,
            conta: None,
        }),
    };
    let erro = d
        .executar_comando(
            "financeiro.lancar_titulo_a_receber.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::SEM_PERMISSAO);

    // Com permissão, mas parcelado: quitado agora é pagamento único.
    let s = sessao(
        empresa,
        &["financeiro.receber.criar", "financeiro.receber.baixar"],
    );
    cmd.parcelas = 2;
    cmd.intervalo_dias = 30;
    let erro = d
        .executar_comando(
            "financeiro.lancar_titulo_a_receber.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);
    assert_eq!(conta_lancamentos(&arm, empresa), 0);
}

#[test]
fn listagem_paginada_traz_o_saldo_de_tudo_e_nao_da_pagina() {
    use cardeal_modkit::PedidoPagina;
    use mod_financeiro::{
        FiltroParcelas, ListarParcelasAReceber, PaginaParcelas, SituacaoParcelas,
    };
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.receber.criar", "financeiro.receber.ver"],
    );
    for _ in 0..25 {
        lancar(&d, &arm, empresa, &s, Dinheiro::reais(30), 3); // 75 parcelas de R$ 10
    }
    let listar = |pagina: PedidoPagina| -> PaginaParcelas {
        let q = ListarParcelasAReceber(FiltroParcelas {
            situacao: SituacaoParcelas::EmAberto,
            periodo: None,
            pagina,
        });
        postcard::from_bytes(
            &d.executar_consulta(
                "financeiro.parcelas_a_receber.v2",
                &carga(&q),
                &s,
                &ambiente(empresa),
                arm.leitor(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let p1 = listar(PedidoPagina::primeira(30));
    assert_eq!(p1.pagina.itens.len(), 30);
    assert_eq!(p1.pagina.total, Some(75));
    assert_eq!(
        p1.saldo_total,
        Some(Dinheiro::reais(750)),
        "o total é do filtro inteiro, não das 30 da página"
    );

    let mut todas = p1.pagina.itens;
    let mut proximo = p1.pagina.proximo;
    while let Some(c) = proximo {
        let p = listar(PedidoPagina {
            apos: Some(c),
            limite: 30,
        });
        assert!(p.saldo_total.is_none());
        todas.extend(p.pagina.itens);
        proximo = p.pagina.proximo;
    }
    assert_eq!(todas.len(), 75);
    assert!(todas.windows(2).all(|w| w[0].vencimento <= w[1].vencimento));
    let unicas: std::collections::HashSet<_> = todas.iter().map(|i| i.parcela).collect();
    assert_eq!(unicas.len(), 75);
}

/// O último lançamento à mão de um fornecedor pré-preenche o próximo — o título que veio de
/// outro módulo (uma nota de compra) não serve de modelo, e a receber não se mistura.
#[test]
fn ultimo_lancamento_da_pessoa_e_o_manual_mais_recente_da_mesma_especie() {
    use mod_financeiro::{UltimoLancamento, UltimoLancamentoAPagar, UltimoLancamentoAReceber};

    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.categoria.criar",
            "financeiro.pagar.criar",
            "financeiro.pagar.ver",
            "financeiro.receber.ver",
        ],
    );
    let cat: CategoriaCriada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.criar_categoria.v1",
            &carga(&CriarCategoria {
                nome: "Energia".into(),
                especie: Some(EspecieTitulo::Pagar),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    let fornecedor = Id::novo();
    let consultar = |pagar: bool| -> Option<UltimoLancamento> {
        let bytes = if pagar {
            d.executar_consulta(
                "financeiro.ultimo_lancamento_a_pagar.v1",
                &carga(&UltimoLancamentoAPagar { pessoa: fornecedor }),
                &s,
                &ambiente(empresa),
                arm.leitor(),
            )
        } else {
            d.executar_consulta(
                "financeiro.ultimo_lancamento_a_receber.v1",
                &carga(&UltimoLancamentoAReceber { pessoa: fornecedor }),
                &s,
                &ambiente(empresa),
                arm.leitor(),
            )
        };
        postcard::from_bytes(&bytes.unwrap()).unwrap()
    };
    assert_eq!(consultar(true), None, "nada lançado ainda");

    let lancar_luz = |dias: i32, centavos: i64, texto: &str| {
        d.executar_comando(
            "financeiro.lancar_titulo_a_pagar.v1",
            &carga(&LancarTituloAPagar {
                fornecedor: Some(fornecedor),
                valor_total: Dinheiro::centavos(centavos),
                emissao: hoje().mais_dias(dias),
                parcelas: 1,
                primeiro_vencimento: hoje().mais_dias(dias),
                intervalo_dias: 0,
                observacao: Some(texto.into()),
                categoria: Some(cat.categoria),
                quitado_agora: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    };
    lancar_luz(-30, 31_240, "Conta de luz de setembro");
    lancar_luz(-1, 29_810, "Conta de luz de outubro");
    // Um título mais novo do mesmo fornecedor, mas vindo de uma nota de compra.
    lancar_luz(0, 99_900, "NF 123");
    arm.escritor()
        .executar(
            ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo()),
            |uow| {
                uow.conexao()
                    .execute(
                        "UPDATE financeiro_titulo SET origem_modulo = 'compras'
                         WHERE valor_original = 99900",
                        [],
                    )
                    .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            },
        )
        .unwrap();

    let u = consultar(true).expect("o de outubro");
    assert_eq!(u.valor_total, Dinheiro::centavos(29_810));
    assert_eq!(u.observacao.as_deref(), Some("Conta de luz de outubro"));
    assert_eq!(u.categoria, Some(cat.categoria));
    assert_eq!((u.emissao, u.parcelas), (hoje().mais_dias(-1), 1));
    assert_eq!(consultar(false), None, "a receber não se mistura");
}

/// A régua de cobrança pelo despachante: a fila de hoje sai dos títulos em aberto, o registro
/// do envio tira o cliente da fila, e a régua da empresa substitui a padrão.
#[test]
fn regua_monta_a_fila_registra_o_envio_e_aceita_regua_propria() {
    use mod_financeiro::{
        DefinirReguaDeCobranca, EtapaRegua, FilaDoDia, RegistrarCobranca, ReguaDeCobranca,
    };

    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.ver",
            "financeiro.cobranca.configurar",
            "financeiro.cobranca.enviar",
        ],
    );
    let lancar_com = |cliente: Option<Id>, reais: i64, vence_em: i32| -> TituloAReceberLancado {
        let cmd = LancarTituloAReceber {
            cliente,
            valor_total: Dinheiro::reais(reais),
            emissao: hoje().mais_dias(vence_em.min(0) - 10),
            parcelas: 1,
            primeiro_vencimento: hoje().mais_dias(vence_em),
            intervalo_dias: 0,
            observacao: None,
            categoria: None,
            quitado_agora: None,
        };
        postcard::from_bytes(
            &d.executar_comando(
                "financeiro.lancar_titulo_a_receber.v1",
                &carga(&cmd),
                &s,
                &ambiente(empresa),
                arm.escritor(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let (ana, beto) = (Id::novo(), Id::novo());
    lancar_com(Some(ana), 100, -8); // 8 dias de atraso → etapa de 7
    lancar_com(Some(beto), 80, 3); // vence em 3 → lembrete
    lancar_com(None, 50, -20); // sem cliente: não há a quem cobrar
    let fila = || -> FilaDoDia {
        postcard::from_bytes(
            &d.executar_consulta(
                "financeiro.fila_de_cobranca.v1",
                &carga(&mod_financeiro::FilaDeCobranca),
                &s,
                &ambiente(empresa),
                arm.leitor(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let f = fila();
    assert_eq!(f.empresa, "Teste");
    assert_eq!(f.itens.len(), 2);
    assert_eq!((f.itens[0].cliente, f.itens[0].etapa.dias), (ana, 7));
    assert_eq!(f.itens[0].valor, Dinheiro::reais(100));
    assert_eq!(
        (f.itens[1].cliente, f.itens[1].etapa.nome.as_str()),
        (beto, "Lembrete")
    );

    // Enviou para a Ana: ela sai da fila até a próxima etapa (15 dias).
    let registrar = |parcelas: Vec<(Id, i32)>| {
        d.executar_comando(
            "financeiro.registrar_cobranca.v1",
            &carga(&RegistrarCobranca {
                parcelas,
                pulada: false,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
    };
    registrar(f.itens[0].parcelas.clone()).unwrap();
    let f = fila();
    assert_eq!(f.itens.len(), 1);
    assert_eq!(f.itens[0].cliente, beto);
    // Parcela que não existe: recusado.
    let e = registrar(vec![(Id::novo(), 1)]).unwrap_err();
    assert_eq!(e.codigo, CodigoErro::NAO_ENCONTRADO);

    // A empresa troca a régua por uma etapa só, aos 5 dias: a Ana (já cobrada na de 7) e o
    // Beto (ainda não venceu) ficam fora.
    let definir = |etapas: Vec<EtapaRegua>| {
        d.executar_comando(
            "financeiro.definir_regua_de_cobranca.v1",
            &carga(&DefinirReguaDeCobranca { etapas }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
    };
    let cinco = EtapaRegua {
        dias: 5,
        nome: "Atraso".into(),
        mensagem: "Olá, {nome}: {valor} em aberto.".into(),
    };
    definir(vec![cinco.clone()]).unwrap();
    let regua: Vec<EtapaRegua> = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.regua_de_cobranca.v1",
            &carga(&ReguaDeCobranca),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(regua, vec![cinco.clone()]);
    assert!(fila().itens.is_empty());
    // Duas etapas no mesmo dia: recusado, e a régua gravada continua a de antes.
    let e = definir(vec![cinco.clone(), cinco]).unwrap_err();
    assert_eq!(e.codigo, CodigoErro::ENTRADA_INVALIDA);
}

/// Quantas contas do Razão ficaram com saldo diferente de zero, somando todas as partidas.
fn contas_com_saldo(arm: &Armazenamento, empresa: Id) -> i64 {
    arm.leitor()
        .consultar(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM (
                   SELECT rp.conta, SUM(rp.valor) s FROM razao_partida rp
                   JOIN razao_lancamento rl ON rl.id = rp.lancamento
                   WHERE rl.empresa = ?1 GROUP BY rp.conta HAVING s <> 0)",
                [empresa.em_bytes().as_slice()],
                |r| r.get(0),
            )
            .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .unwrap()
}

fn cancelar(
    d: &Despachante,
    arm: &Armazenamento,
    empresa: Id,
    s: &Sessao,
    titulo: Id,
    motivo: &str,
) -> Result<TituloFoiCancelado, cardeal_kernel::Erro> {
    d.executar_comando(
        "financeiro.cancelar_titulo.v1",
        &carga(&CancelarTitulo {
            titulo,
            motivo: motivo.to_string(),
        }),
        s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .map(|b| postcard::from_bytes(&b).unwrap())
}

#[test]
fn cancelar_titulo_lancado_errado_estorna_tudo_e_trava_a_baixa() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.titulo.cancelar",
        ],
    );
    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(90), 3);

    let curto = cancelar(&d, &arm, empresa, &s, titulo.titulo, "errei").unwrap_err();
    assert_eq!(curto.codigo, CodigoErro::ENTRADA_INVALIDA);
    let sem = sessao(empresa, &["financeiro.receber.criar"]);
    let negado = cancelar(
        &d,
        &arm,
        empresa,
        &sem,
        titulo.titulo,
        "Lançado em duplicidade",
    )
    .unwrap_err();
    assert_eq!(negado.codigo, CodigoErro::SEM_PERMISSAO);

    let feito = cancelar(
        &d,
        &arm,
        empresa,
        &s,
        titulo.titulo,
        "Lançado em duplicidade",
    )
    .unwrap();
    assert_eq!((feito.parcelas, feito.valor), (3, Dinheiro::reais(90)));
    // Três lançamentos e três estornos: o Razão volta a zero em toda conta.
    assert_eq!(conta_lancamentos(&arm, empresa), 6);
    assert_eq!(contas_com_saldo(&arm, empresa), 0);

    // Parcela cancelada não aceita baixa (não "ressuscita" a receita).
    let baixa = d
        .executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&BaixarRecebimento {
                parcela: titulo.parcelas[0],
                valor: Dinheiro::reais(30),
                data: hoje(),
                meio_pagamento: MeioPagamento::Dinheiro,
                conta_destino: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(baixa.codigo, CodigoErro::ESTADO_INVALIDO);
    assert_eq!(
        cancelar(
            &d,
            &arm,
            empresa,
            &s,
            titulo.titulo,
            "Lançado em duplicidade"
        )
        .unwrap_err()
        .codigo,
        CodigoErro::ESTADO_INVALIDO
    );
}

#[test]
fn cancelar_titulo_com_baixa_exige_estornar_antes() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.receber.estornar",
            "financeiro.titulo.cancelar",
        ],
    );
    let titulo = lancar(&d, &arm, empresa, &s, Dinheiro::reais(100), 1);
    let baixada: RecebimentoBaixado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.baixar_recebimento.v1",
            &carga(&BaixarRecebimento {
                parcela: titulo.parcelas[0],
                valor: Dinheiro::reais(40),
                data: hoje(),
                meio_pagamento: MeioPagamento::Dinheiro,
                conta_destino: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    let erro = cancelar(
        &d,
        &arm,
        empresa,
        &s,
        titulo.titulo,
        "Cliente nunca existiu",
    )
    .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);
    assert!(erro.mensagem.contains("estorne"), "{}", erro.mensagem);

    d.executar_comando(
        "financeiro.estornar_baixa.v1",
        &carga(&EstornarBaixa {
            baixa: baixada.baixa,
            motivo: "Recebimento lançado por engano".to_string(),
        }),
        &s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();
    cancelar(
        &d,
        &arm,
        empresa,
        &s,
        titulo.titulo,
        "Cliente nunca existiu",
    )
    .unwrap();
    assert_eq!(contas_com_saldo(&arm, empresa), 0);
}

/// Um título "de compra" lançado pelo corpo comum, como o `mod-compras` faz.
fn titulo_de_compra(arm: &Armazenamento, empresa: Id) -> (Id, Id) {
    let ctx_escrita = ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo());
    let gravado = arm
        .escritor()
        .executar(ctx_escrita, move |uow| {
            lancar_titulo_comum(
                DadosLancamentoTitulo {
                    especie: EspecieTitulo::Pagar,
                    contraparte: None,
                    valor_total: Dinheiro::reais(500),
                    emissao: hoje(),
                    parcelas: 1,
                    primeiro_vencimento: hoje().mais_dias(30),
                    intervalo_dias: 30,
                    cronograma: None,
                    centro_custo: None,
                    observacao: None,
                    categoria: None,
                    origem_modulo: "compras",
                    origem_id: Some(Id::novo()),
                    papel_contraparte: PapelConta::Fornecedores,
                    papel_resultado: PapelConta::EstoqueMercadorias,
                },
                &ctx_direto(empresa),
                uow,
            )
            .map_err(liga_erro)
        })
        .unwrap()
        .valor;
    (gravado.titulo, gravado.parcelas[0])
}

#[test]
fn titulo_de_compra_nao_se_cancela_pelo_financeiro_mas_o_vencimento_muda() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &["financeiro.titulo.cancelar", "financeiro.titulo.editar"],
    );
    let (titulo, parcela) = titulo_de_compra(&arm, empresa);
    let erro = cancelar(&d, &arm, empresa, &s, titulo, "Nota lançada em duplicidade").unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);
    assert!(
        erro.mensagem.contains("nota de compra"),
        "{}",
        erro.mensagem
    );

    let alterar = |vencimento: Data| {
        d.executar_comando(
            "financeiro.alterar_vencimento.v1",
            &carga(&AlterarVencimento {
                parcela,
                vencimento,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
    };
    // O fornecedor prorrogou: vale para título de qualquer origem.
    alterar(hoje().mais_dias(45)).unwrap();
    let vencimento: i64 = arm
        .leitor()
        .consultar(|c| {
            c.query_row(
                "SELECT vencimento FROM financeiro_parcela WHERE id = ?1",
                [parcela.em_bytes().as_slice()],
                |r| r.get(0),
            )
            .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .unwrap();
    assert_eq!(vencimento, i64::from(hoje().mais_dias(45).em_dias()));
    // Antes da emissão, não.
    assert_eq!(
        alterar(hoje().mais_dias(-1)).unwrap_err().codigo,
        CodigoErro::ENTRADA_INVALIDA
    );
    // Sem a permissão, não.
    let sem = sessao(empresa, &["financeiro.titulo.cancelar"]);
    let negado = d
        .executar_comando(
            "financeiro.alterar_vencimento.v1",
            &carga(&AlterarVencimento {
                parcela,
                vencimento: hoje().mais_dias(60),
            }),
            &sem,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(negado.codigo, CodigoErro::SEM_PERMISSAO);
}

fn sessao_bancos(empresa: Id) -> Sessao {
    sessao(
        empresa,
        &[
            "financeiro.banco.ver",
            "financeiro.banco.criar",
            "financeiro.banco.editar",
            "financeiro.banco.saldo_inicial",
            "financeiro.banco.transferir",
        ],
    )
}

fn nova_conta(d: &Despachante, arm: &Armazenamento, empresa: Id, s: &Sessao, nome: &str) -> Id {
    let c: ContaBancariaCriada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.criar_conta_bancaria.v1",
            &carga(&CriarContaBancaria {
                nome: nome.to_string(),
            }),
            s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    c.conta
}

fn saldos(
    d: &Despachante,
    arm: &Armazenamento,
    empresa: Id,
    s: &Sessao,
) -> Vec<ItemContaDisponivel> {
    postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.contas_disponiveis.v1",
            &carga(&ContasDisponiveis),
            s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap()
}

fn saldo_de(
    d: &Despachante,
    arm: &Armazenamento,
    empresa: Id,
    s: &Sessao,
    conta: Id,
) -> Option<Dinheiro> {
    saldos(d, arm, empresa, s)
        .into_iter()
        .find(|c| c.conta == conta)
        .map(|c| c.saldo)
}

fn definir(
    d: &Despachante,
    arm: &Armazenamento,
    empresa: Id,
    s: &Sessao,
    conta: Id,
    reais: i64,
) -> Result<SaldoInicialDefinido, cardeal_kernel::Erro> {
    d.executar_comando(
        "financeiro.definir_saldo_inicial.v1",
        &carga(&DefinirSaldoInicial {
            conta,
            saldo: Dinheiro::reais(reais),
            data: hoje().mais_dias(-10),
        }),
        s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .map(|b| postcard::from_bytes(&b).unwrap())
}

#[test]
fn saldo_inicial_substitui_em_vez_de_somar_e_aceita_cheque_especial() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao_bancos(empresa);
    let banco = nova_conta(&d, &arm, empresa, &s, "Sicredi");

    assert_eq!(
        definir(&d, &arm, empresa, &s, banco, 12_000)
            .unwrap()
            .saldo_atual,
        Dinheiro::reais(12_000)
    );
    // Redefinir ajusta: um saldo inicial só (lá no gestao-raiz havia dois e as telas divergiam).
    assert_eq!(
        definir(&d, &arm, empresa, &s, banco, 10_000)
            .unwrap()
            .saldo_atual,
        Dinheiro::reais(10_000)
    );
    assert_eq!(
        saldo_de(&d, &arm, empresa, &s, banco),
        Some(Dinheiro::reais(10_000))
    );
    // Negativo: banco no cheque especial.
    assert_eq!(
        definir(&d, &arm, empresa, &s, banco, -500)
            .unwrap()
            .saldo_atual,
        Dinheiro::reais(-500)
    );
    // Zero tira o saldo inicial.
    let zero = definir(&d, &arm, empresa, &s, banco, 0).unwrap();
    assert_eq!((zero.lancamento, zero.saldo_atual), (None, Dinheiro::ZERO));
    // Só conta do Disponível.
    let receita = conta_papel(&arm, empresa, PapelConta::ReceitaVendas);
    assert_eq!(
        definir(&d, &arm, empresa, &s, receita, 100)
            .unwrap_err()
            .codigo,
        CodigoErro::ENTRADA_INVALIDA
    );
}

#[test]
fn transferir_do_caixa_exige_dinheiro_e_cancelar_estorna_os_dois_lados() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao_bancos(empresa);
    let caixa = conta_papel(&arm, empresa, PapelConta::Caixa);
    let banco = nova_conta(&d, &arm, empresa, &s, "Sicredi");
    let outro = nova_conta(&d, &arm, empresa, &s, "Cresol");
    definir(&d, &arm, empresa, &s, caixa, 300).unwrap();
    let transferir = |origem: Id, destino: Id, reais: i64| {
        d.executar_comando(
            "financeiro.transferir_entre_contas.v1",
            &carga(&TransferirEntreContas {
                origem,
                destino,
                valor: Dinheiro::reais(reais),
                data: hoje(),
                observacao: Some("Depósito do caixa".to_string()),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
    };

    // Dinheiro em espécie não fica negativo.
    let erro = transferir(caixa, banco, 500).unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);
    assert!(erro.mensagem.contains("300,00"), "{}", erro.mensagem);
    assert_eq!(
        transferir(caixa, caixa, 10).unwrap_err().codigo,
        CodigoErro::ENTRADA_INVALIDA
    );

    let feita: TransferenciaFeita =
        postcard::from_bytes(&transferir(caixa, banco, 200).unwrap()).unwrap();
    assert_eq!(
        saldo_de(&d, &arm, empresa, &s, caixa),
        Some(Dinheiro::reais(100))
    );
    assert_eq!(
        saldo_de(&d, &arm, empresa, &s, banco),
        Some(Dinheiro::reais(200))
    );
    // Banco pode ir para o cheque especial.
    transferir(outro, banco, 50).unwrap();
    assert_eq!(
        saldo_de(&d, &arm, empresa, &s, outro),
        Some(Dinheiro::reais(-50))
    );

    let lista: Vec<ItemTransferencia> = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.transferencias.v1",
            &carga(&Transferencias),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(lista.len(), 2);
    assert!(lista
        .iter()
        .any(|t| t.origem == "Caixa" && t.destino == "Sicredi"));

    let cancelar = |motivo: &str| {
        d.executar_comando(
            "financeiro.cancelar_transferencia.v1",
            &carga(&CancelarTransferencia {
                transferencia: feita.transferencia,
                motivo: motivo.to_string(),
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
    };
    assert_eq!(
        cancelar("errei").unwrap_err().codigo,
        CodigoErro::ENTRADA_INVALIDA
    );
    cancelar("Depósito não foi feito").unwrap();
    assert_eq!(
        saldo_de(&d, &arm, empresa, &s, caixa),
        Some(Dinheiro::reais(300))
    );
    assert_eq!(
        saldo_de(&d, &arm, empresa, &s, banco),
        Some(Dinheiro::reais(50))
    );
    assert_eq!(
        cancelar("Depósito não foi feito").unwrap_err().codigo,
        CodigoErro::ESTADO_INVALIDO
    );
}

#[test]
fn desativar_conta_so_sem_saldo_e_nunca_a_do_sistema() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao_bancos(empresa);
    let banco = nova_conta(&d, &arm, empresa, &s, "Banco antigo");
    let desativar = |conta: Id| {
        d.executar_comando(
            "financeiro.desativar_conta.v1",
            &carga(&DesativarContaDisponivel { conta }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
    };
    let caixa = conta_papel(&arm, empresa, PapelConta::Caixa);
    assert_eq!(
        desativar(caixa).unwrap_err().codigo,
        CodigoErro::ENTRADA_INVALIDA
    );
    definir(&d, &arm, empresa, &s, banco, 80).unwrap();
    let erro = desativar(banco).unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);
    assert!(erro.mensagem.contains("transfira"), "{}", erro.mensagem);
    definir(&d, &arm, empresa, &s, banco, 0).unwrap();
    desativar(banco).unwrap();
    assert_eq!(
        saldo_de(&d, &arm, empresa, &s, banco),
        None,
        "some da lista"
    );
    // Conta desativada não recebe mais nada.
    assert_eq!(
        definir(&d, &arm, empresa, &s, banco, 10)
            .unwrap_err()
            .codigo,
        CodigoErro::ENTRADA_INVALIDA
    );
}

/// Soma das partidas de um papel (qualquer estado menos previsto): o original estornado e o
/// estorno se anulam.
fn saldo_contabil(arm: &Armazenamento, empresa: Id, papel: PapelConta) -> i64 {
    let conta = conta_papel(arm, empresa, papel);
    arm.leitor()
        .consultar(|c| {
            c.query_row(
                "SELECT COALESCE(SUM(p.valor), 0) FROM razao_partida p
                 JOIN razao_lancamento l ON l.id = p.lancamento
                 WHERE p.conta = ?1 AND l.estado <> 'Previsto'",
                [conta.em_bytes().as_slice()],
                |r| r.get(0),
            )
            .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .unwrap()
}

#[test]
fn importar_contas_em_aberto_e_saldo_de_abertura_acha_ou_cadastra_a_pessoa_e_nao_duplica() {
    let (_dir, arm, empresa) = base();
    arm.migrar(&[mod_clientes::ModuloClientes.migracoes()])
        .unwrap();
    let d = Despachante::construir(&[&ModuloFinanceiro, &mod_clientes::ModuloClientes]).unwrap();
    let mut rm = RegistroModulos::novo();
    rm.registrar(&MANIFESTO).unwrap();
    rm.registrar(&mod_clientes::MANIFESTO).unwrap();
    let amb = Ambiente::novo(
        empresa,
        rm.resolver(
            &PedidoAtivacao::nova()
                .com_modulo("financeiro")
                .com_modulo("clientes"),
        )
        .unwrap(),
    );
    let s = sessao(
        empresa,
        &[
            "financeiro.titulo.importar",
            "financeiro.receber.criar",
            "financeiro.pagar.criar",
            "financeiro.titulo.cancelar",
            "clientes.pessoa.criar",
        ],
    );
    let ana: mod_clientes::PessoaCadastrada = postcard::from_bytes(
        &d.executar_comando(
            "clientes.criar_pessoa.v1",
            &carga(&mod_clientes::CriarPessoa {
                tipo: mod_clientes::TipoPessoa::Fisica,
                nome: "Ana Lima".into(),
                nome_fantasia: None,
                papel_inicial: mod_clientes::Papel::Cliente,
                documento_tipo: Some(mod_clientes::TipoDocumento::Cpf),
                documento_numero: Some("52998224725".into()),
                data_nascimento: None,
                endereco: None,
                contato: None,
            }),
            &s,
            &amb,
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();

    let futuro = hoje().mais_dias(20).formatar();
    let passado = hoje().mais_dias(-10).formatar();
    let csv = format!(
        "Tipo;Nome;CPF/CNPJ;Vencimento;Valor;Número\n\
         Receber;Ana;529.982.247-25;{futuro};150,00;NF 10\n\
         Receber;Bruno Novo;;{passado};50,00;\n\
         Pagar;Distribuidora Sul;11.222.333/0001-81;{futuro};300,00;Boleto 99\n"
    );

    let previa: mod_financeiro::importacao::PreviaImportacaoContas = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.previa_importacao_contas.v1",
            &carga(&mod_financeiro::PreviaDaImportacaoDeContas { texto: csv.clone() }),
            &s,
            &amb,
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert!(previa.erros.is_empty(), "{:?}", previa.erros);
    assert_eq!(
        (previa.a_receber, previa.a_pagar, previa.vencidas),
        (2, 1, 1)
    );
    assert_eq!(previa.total_a_receber, Dinheiro::reais(200));
    assert_eq!(
        previa.pessoas_novas,
        vec!["Bruno Novo", "Distribuidora Sul"]
    );
    assert_eq!(previa.amostra[0].pessoa, "Ana Lima", "achada pelo CPF");
    assert_eq!(conta_lancamentos(&arm, empresa), 0, "a prévia não grava");

    let importar = |texto: &str, sessao: &Sessao| {
        d.executar_comando(
            "financeiro.importar_contas.v1",
            &carga(&mod_financeiro::ImportarContasEmAberto {
                texto: texto.into(),
            }),
            sessao,
            &amb,
            arm.escritor(),
        )
    };
    let feito: mod_financeiro::ContasImportadas =
        postcard::from_bytes(&importar(&csv, &s).unwrap()).unwrap();
    assert_eq!(
        (feito.a_receber, feito.a_pagar, feito.pessoas_criadas),
        (2, 1, 2)
    );
    // Saldo de abertura: o balanço mostra quem deve; a DRE não muda.
    assert_eq!(
        saldo_contabil(&arm, empresa, PapelConta::ClientesAReceber),
        20_000
    );
    assert_eq!(
        saldo_contabil(&arm, empresa, PapelConta::Fornecedores),
        -30_000
    );
    assert_eq!(
        saldo_contabil(&arm, empresa, PapelConta::LucrosAcumulados),
        10_000
    );
    assert_eq!(saldo_contabil(&arm, empresa, PapelConta::OutrasReceitas), 0);
    let contraparte_da_nf: Vec<u8> = arm
        .leitor()
        .consultar(|c| {
            c.query_row(
                "SELECT contraparte_id FROM financeiro_titulo WHERE observacao = 'Doc. NF 10'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .unwrap();
    assert_eq!(contraparte_da_nf, ana.pessoa.em_bytes().to_vec());

    // De novo: nada a criar.
    let de_novo: mod_financeiro::ContasImportadas =
        postcard::from_bytes(&importar(&csv, &s).unwrap()).unwrap();
    assert_eq!(
        (de_novo.a_receber + de_novo.a_pagar, de_novo.ja_existiam),
        (0, 3)
    );

    // A conta importada errada pode ser cancelada, e não volta numa nova importação.
    let titulo: Vec<u8> = arm
        .leitor()
        .consultar(|c| {
            c.query_row(
                "SELECT id FROM financeiro_titulo WHERE especie = 'Pagar'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .unwrap();
    d.executar_comando(
        "financeiro.cancelar_titulo.v1",
        &carga(&CancelarTitulo {
            titulo: Id::de_bytes(titulo.try_into().unwrap()),
            motivo: "Já tinha sido pago no sistema antigo".into(),
        }),
        &s,
        &amb,
        arm.escritor(),
    )
    .unwrap();
    assert_eq!(saldo_contabil(&arm, empresa, PapelConta::Fornecedores), 0);
    let de_novo: mod_financeiro::ContasImportadas =
        postcard::from_bytes(&importar(&csv, &s).unwrap()).unwrap();
    assert_eq!(de_novo.ja_existiam, 3);

    // Pessoa nova sem a permissão de cadastrar: recusado, e nada é gravado.
    let sem_cadastro = sessao(
        empresa,
        &["financeiro.titulo.importar", "financeiro.receber.criar"],
    );
    let antes = conta_lancamentos(&arm, empresa);
    let erro = importar(
        &format!("Tipo;Nome;Vencimento;Valor\nR;Carla Nova;{futuro};10\n"),
        &sem_cadastro,
    )
    .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::SEM_PERMISSAO);
    assert!(
        erro.mensagem.contains("importe os clientes antes"),
        "{}",
        erro.mensagem
    );
    assert_eq!(conta_lancamentos(&arm, empresa), antes);
}

/// Pedido do usuário (2026-11-07): o fluxo de caixa/bancário é só o que A pagar/A receber já
/// realizou — com o **mesmo nome** do título. `ExtratoDisponivel` devolve a descrição do
/// título por trás da baixa.
#[test]
fn extrato_disponivel_traz_o_nome_do_titulo_quitado() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(
        empresa,
        &[
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.banco.ver",
        ],
    );
    let receber = LancarTituloAReceber {
        cliente: None,
        valor_total: Dinheiro::reais(250),
        emissao: hoje(),
        parcelas: 1,
        primeiro_vencimento: hoje(),
        intervalo_dias: 0,
        observacao: Some("Conserto do notebook Acer".to_string()),
        categoria: None,
        quitado_agora: None,
    };
    let lancado: TituloAReceberLancado = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.lancar_titulo_a_receber.v1",
            &carga(&receber),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    d.executar_comando(
        "financeiro.baixar_recebimento.v1",
        &carga(&BaixarRecebimento {
            parcela: lancado.parcelas[0],
            valor: Dinheiro::reais(250),
            data: hoje(),
            meio_pagamento: MeioPagamento::Pix,
            conta_destino: None,
        }),
        &s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();

    let extrato: Vec<mod_financeiro::ItemMovimentoDisponivel> = postcard::from_bytes(
        &d.executar_consulta(
            "financeiro.extrato_disponivel.v1",
            &carga(&ExtratoDisponivel {
                periodo: Periodo::novo(hoje().mais_dias(-1), hoje()),
                conta: None,
            }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(extrato.len(), 1);
    assert_eq!(
        extrato[0].descricao_titulo.as_deref(),
        Some("Conserto do notebook Acer")
    );
}

#[test]
fn editar_e_encerrar_recorrencia_cancela_so_as_contas_futuras_sem_baixa() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let s = sessao(empresa, &["financeiro.recorrencia.criar"]);
    let conta_despesa = conta_papel(&arm, empresa, PapelConta::DespesaAdministrativa);

    let criada: RecorrenciaCriada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.criar_recorrencia.v1",
            &carga(&CriarRecorrencia {
                descricao: "Internet".to_string(),
                especie: mod_financeiro::EspecieTitulo::Pagar,
                contraparte: None,
                tipo_valor: TipoValor::Fixo,
                valor_fixo: Some(Dinheiro::reais(120)),
                indice: None,
                media_ultimos_n: None,
                periodicidade: Periodicidade::Mensal,
                dia_referencia: Some(u8::try_from(hoje().dia()).unwrap()),
                expressao_cron: None,
                inicio: hoje(),
                fim: None,
                conta_contrapartida: conta_despesa,
                centro_custo: None,
                categoria: None,
                antecedencia_geracao_dias: 20,
                intervalo_meses: 1,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    let ctx = ctx_direto(empresa);
    let gerados: Vec<Id> = arm
        .escritor()
        .executar(
            ContextoEscrita::novo(empresa, ctx.usuario, ctx.dispositivo, Id::novo()),
            move |uow| materializar_recorrencias_pendentes(&ctx, uow).map_err(liga_erro),
        )
        .unwrap()
        .valor();
    assert_eq!(gerados.len(), 1);

    // Editar: a regra muda, a conta já gerada não.
    d.executar_comando(
        "financeiro.editar_recorrencia.v1",
        &carga(&EditarRecorrencia {
            recorrencia: criada.recorrencia,
            descricao: "Internet fibra".to_string(),
            valor_fixo: Some(Dinheiro::reais(150)),
            dia_referencia: Some(u8::try_from(hoje().dia()).unwrap()),
            fim: None,
            categoria: None,
        }),
        &s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();
    let regras = |arm: &Armazenamento| -> Vec<mod_financeiro::Recorrencia> {
        postcard::from_bytes(
            &d.executar_consulta(
                "financeiro.recorrencias.v1",
                &carga(&Recorrencias),
                &s,
                &ambiente(empresa),
                arm.leitor(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let r = &regras(&arm)[0];
    assert_eq!(r.descricao, "Internet fibra");
    assert_eq!(r.valor_fixo, Some(Dinheiro::reais(150)));
    assert!(r.ativa);

    // Valor inválido é recusado pela validação da regra.
    let erro = d
        .executar_comando(
            "financeiro.editar_recorrencia.v1",
            &carga(&EditarRecorrencia {
                recorrencia: criada.recorrencia,
                descricao: "Internet".to_string(),
                valor_fixo: None,
                dia_referencia: Some(1),
                fim: None,
                categoria: None,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::ENTRADA_INVALIDA);

    // Encerrar cancelando as futuras: a conta gerada (vence hoje, sem baixa) é cancelada.
    let enc: RecorrenciaEncerrada = postcard::from_bytes(
        &d.executar_comando(
            "financeiro.encerrar_recorrencia.v1",
            &carga(&EncerrarRecorrencia {
                recorrencia: criada.recorrencia,
                cancelar_futuras: true,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(enc.contas_canceladas, 1);

    // Os dois comandos auditados que deram certo entraram na trilha (o recusado, não), sem
    // a carga, e a corrente confere.
    let (trilha, quebra): (Vec<String>, Option<i64>) = arm
        .leitor()
        .consultar(|c| {
            let mut stmt = c
                .prepare("SELECT acao FROM nucleo_auditoria ORDER BY seq")
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))?;
            let acoes = stmt
                .query_map([], |r| r.get(0))
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))?
                .collect::<Result<Vec<String>, _>>()
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))?;
            Ok((acoes, cardeal_storage::conferir_trilha(c)?))
        })
        .unwrap();
    assert_eq!(
        trilha,
        [
            "financeiro.editar_recorrencia.v1",
            "financeiro.encerrar_recorrencia.v1"
        ]
    );
    assert_eq!(quebra, None);
    assert_eq!(enc.valor_cancelado, Dinheiro::reais(120));
    assert!(!regras(&arm)[0].ativa);

    // Encerrada, a regra não gera mais nada.
    let ctx2 = ctx_direto(empresa);
    let gerados2: Vec<Id> = arm
        .escritor()
        .executar(
            ContextoEscrita::novo(empresa, ctx2.usuario, ctx2.dispositivo, Id::novo()),
            move |uow| materializar_recorrencias_pendentes(&ctx2, uow).map_err(liga_erro),
        )
        .unwrap()
        .valor();
    assert!(gerados2.is_empty());
}

#[test]
fn pagamento_acima_do_limite_precisa_de_aprovacao() {
    use mod_financeiro::aprovacao::{
        AprovacoesDePagamento, DecidirPagamento, DefinirLimiteDeAprovacao, EstadoAprovacao,
        PainelAprovacoes,
    };
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloFinanceiro]).unwrap();
    let financeiro = sessao(
        empresa,
        &[
            "financeiro.pagar.criar",
            "financeiro.pagar.baixar",
            "financeiro.pagar.ver",
        ],
    );
    let dono = sessao(
        empresa,
        &[
            "financeiro.pagar.criar",
            "financeiro.pagar.baixar",
            "financeiro.pagar.ver",
            "financeiro.pagar.autorizar",
        ],
    );
    let cmd = |s: &Sessao, nome: &str, c: Vec<u8>| {
        d.executar_comando(nome, &c, s, &ambiente(empresa), arm.escritor())
    };
    let lancar = |valor: i64| -> TituloAPagarLancado {
        postcard::from_bytes(
            &cmd(
                &financeiro,
                "financeiro.lancar_titulo_a_pagar.v1",
                carga(&LancarTituloAPagar {
                    fornecedor: Some(Id::novo()),
                    valor_total: Dinheiro::reais(valor),
                    emissao: hoje(),
                    parcelas: 1,
                    primeiro_vencimento: hoje(),
                    intervalo_dias: 0,
                    observacao: Some(format!("conta de {valor}")),
                    categoria: None,
                    quitado_agora: None,
                }),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let pagar = |s: &Sessao, parcela: Id, valor: i64| {
        cmd(
            s,
            "financeiro.baixar_pagamento.v1",
            carga(&BaixarPagamento {
                parcela,
                valor: Dinheiro::reais(valor),
                data: hoje(),
                meio_pagamento: MeioPagamento::Pix,
                conta_destino: None,
            }),
        )
    };
    let painel = || -> PainelAprovacoes {
        postcard::from_bytes(
            &d.executar_consulta(
                "financeiro.aprovacoes_de_pagamento.v1",
                &carga(&AprovacoesDePagamento),
                &financeiro,
                &ambiente(empresa),
                arm.leitor(),
            )
            .unwrap(),
        )
        .unwrap()
    };

    // Sem limite, tudo se paga; quem não aprova não define o limite.
    let pequena = lancar(500);
    let grande = lancar(2_000);
    assert!(cmd(
        &financeiro,
        "financeiro.definir_limite_de_aprovacao.v1",
        carga(&DefinirLimiteDeAprovacao {
            limite: Some(Dinheiro::reais(1_000)),
        }),
    )
    .is_err());
    cmd(
        &dono,
        "financeiro.definir_limite_de_aprovacao.v1",
        carga(&DefinirLimiteDeAprovacao {
            limite: Some(Dinheiro::reais(1_000)),
        }),
    )
    .unwrap();

    // Abaixo do limite: paga. Acima: pendente, recusada.
    pagar(&financeiro, pequena.parcelas[0], 500).unwrap();
    let erro = pagar(&financeiro, grande.parcelas[0], 2_000).unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);
    let p = painel();
    assert_eq!(p.limite, Some(Dinheiro::reais(1_000)));
    assert_eq!(p.itens.len(), 1);
    assert_eq!(p.itens[0].estado, EstadoAprovacao::Pendente);

    // Rejeitar pede o motivo, e o motivo volta no erro de quem tenta pagar.
    let decidir = |aprovar: bool, comentario: &str| {
        cmd(
            &dono,
            "financeiro.decidir_pagamento.v1",
            carga(&DecidirPagamento {
                titulo: grande.titulo,
                aprovar,
                comentario: comentario.into(),
            }),
        )
    };
    assert!(decidir(false, " ").is_err());
    decidir(false, "fornecedor errado").unwrap();
    let erro = pagar(&financeiro, grande.parcelas[0], 2_000).unwrap_err();
    assert!(
        erro.mensagem.contains("fornecedor errado"),
        "{}",
        erro.mensagem
    );
    assert_eq!(painel().itens[0].estado, EstadoAprovacao::Rejeitada);

    // Aprovada, o financeiro paga.
    decidir(true, "").unwrap();
    pagar(&financeiro, grande.parcelas[0], 2_000).unwrap();
    assert!(painel().itens.is_empty());

    // Quem aprova paga direto (a aprovação fica gravada junto).
    let outra = lancar(3_000);
    pagar(&dono, outra.parcelas[0], 3_000).unwrap();

    // Sem limite, volta a valer tudo.
    cmd(
        &dono,
        "financeiro.definir_limite_de_aprovacao.v1",
        carga(&DefinirLimiteDeAprovacao { limite: None }),
    )
    .unwrap();
    let ultima = lancar(5_000);
    pagar(&financeiro, ultima.parcelas[0], 5_000).unwrap();
    assert_eq!(painel(), PainelAprovacoes::default());
}
