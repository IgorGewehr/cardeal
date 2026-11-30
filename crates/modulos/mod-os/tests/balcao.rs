//! Os caminhos do balcão que precisam ser **uma transação só**: abrir OS cadastrando o
//! cliente na hora, aplicar todas as peças de uma vez, e a busca de OS feita no motor.

#![allow(clippy::result_large_err)] // `ErroArmazenamento` carrega detalhes de propósito

use cardeal_auth::{AutorizacoesEfetivas, EmissaoSessao, Escopo, Papel as PapelAuth, Sessao};
use cardeal_kernel::{CodigoErro, Id, Instante, Preco, Quantidade};
use cardeal_ledger::semear_plano_padrao;
use cardeal_modkit::{Ambiente, Despachante, Modulo, PedidoAtivacao, RegistroModulos};
use cardeal_storage::{Armazenamento, ConfigArmazenamento, ContextoEscrita, ErroArmazenamento};
use mod_clientes::{
    ContatoInicial, CriarPessoa, ModuloClientes, Papel, PessoaCadastrada, TipoContato, TipoPessoa,
};
use mod_estoque::{
    CriarGrupoProduto, CriarLocal, CriarProduto, CriarUnidade, GrupoProdutoCriado, LocalCriado,
    ModuloEstoque, ProdutoCriado, RegistrarEntrada, TipoLocal, UnidadeCriada,
};
use mod_os::{
    AbrirOrdemComClienteNovo, AbrirOrdemServico, AplicarPecas, AprovarOrcamentoOs,
    BuscarDetalheOrdem, BuscarOrdens, CancelarOrdemServico, DetalheOrdem, EnviarParaAprovacao,
    FiltroEstadoOs, IniciarExecucao, ItemOrcamentoNovo, ModuloOs, MontarOrcamentoOs,
    OrdemComClienteNovoAberta, OrdemServico, OrdemServicoAberta, OrdemServicoCancelada,
};
use serde::de::DeserializeOwned;
use tempfile::TempDir;

struct Balcao {
    _dir: TempDir,
    arm: Armazenamento,
    empresa: Id,
    d: Despachante,
    s: Sessao,
    amb: Ambiente,
}

impl Balcao {
    fn novo(permissoes: &[&str]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let arm =
            Armazenamento::abrir(ConfigArmazenamento::arquivo(dir.path().join("c.db"))).unwrap();
        arm.migrar(&[
            cardeal_ledger::migracoes::conjunto(),
            ModuloClientes.migracoes(),
            ModuloEstoque.migracoes(),
            mod_financeiro::ModuloFinanceiro.migracoes(),
            ModuloOs.migracoes(),
        ])
        .unwrap();
        let empresa = Id::novo();
        arm.escritor()
            .executar(
                ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo()),
                move |uow| {
                    uow.conexao()
                        .execute(
                            "INSERT INTO nucleo_empresa
                               (id, razao_social, nome_fantasia, cnpj, regime, endereco, perfil, criado_em)
                             VALUES (?1,'Teste LTDA','Teste','11222333000181','SimplesNacional','{}','comercio',0)",
                            [empresa.em_bytes().as_slice()],
                        )
                        .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))?;
                    semear_plano_padrao(uow, empresa)
                        .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
                },
            )
            .unwrap();

        let mut rm = RegistroModulos::novo();
        for m in [
            &mod_clientes::MANIFESTO,
            &mod_estoque::MANIFESTO,
            &mod_financeiro::MANIFESTO,
            &mod_os::MANIFESTO,
        ] {
            rm.registrar(m).unwrap();
        }
        let efetivo = rm
            .resolver(&PedidoAtivacao::nova().com_modulo("os"))
            .unwrap();

        let mut papel = PapelAuth::novo(empresa, "Balcão");
        for p in permissoes {
            papel = papel.com_permissao(*p);
        }
        let s = Sessao::abrir(EmissaoSessao::padrao(
            Id::novo(),
            Id::novo(),
            Escopo::empresa_inteira(empresa),
            AutorizacoesEfetivas::consolidar([&papel]),
            Instante::EPOCA,
        ));
        Self {
            _dir: dir,
            arm,
            empresa,
            d: Despachante::construir(&[
                &ModuloClientes,
                &ModuloEstoque,
                &mod_financeiro::ModuloFinanceiro,
                &ModuloOs,
            ])
            .unwrap(),
            s,
            amb: Ambiente::novo(empresa, efetivo),
        }
    }

    fn cmd<T: DeserializeOwned>(
        &self,
        nome: &str,
        c: &impl serde::Serialize,
    ) -> Result<T, cardeal_kernel::Erro> {
        self.d
            .executar_comando(
                nome,
                &postcard::to_stdvec(c).unwrap(),
                &self.s,
                &self.amb,
                self.arm.escritor(),
            )
            .map(|b| postcard::from_bytes(&b).unwrap())
    }

    fn consulta<T: DeserializeOwned>(&self, nome: &str, q: &impl serde::Serialize) -> T {
        postcard::from_bytes(
            &self
                .d
                .executar_consulta(
                    nome,
                    &postcard::to_stdvec(q).unwrap(),
                    &self.s,
                    &self.amb,
                    self.arm.leitor(),
                )
                .unwrap(),
        )
        .unwrap()
    }

    fn conta_pessoas(&self) -> i64 {
        let empresa = self.empresa;
        self.arm
            .leitor()
            .consultar(move |c| {
                c.query_row(
                    "SELECT COUNT(*) FROM clientes_pessoa WHERE empresa = ?1",
                    [empresa.em_bytes().as_slice()],
                    |r| r.get(0),
                )
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            })
            .unwrap()
    }

    fn cliente(&self, nome: &str) -> Id {
        let c: PessoaCadastrada = self.cmd("clientes.criar_pessoa.v1", &pessoa(nome)).unwrap();
        c.pessoa
    }

    fn abrir(&self, cliente: Id, equipamento: &str, defeito: &str) -> OrdemServicoAberta {
        self.cmd(
            "os.abrir_ordem_servico.v1",
            &AbrirOrdemServico {
                cliente,
                equipamento: equipamento.to_owned(),
                defeito_relatado: defeito.to_owned(),
                tecnico_responsavel: Id::novo(),
                garantia_dias: 90,
                ficha: mod_os::FichaEntrada::default(),
            },
        )
        .unwrap()
    }

    fn detalhe(&self, os: Id) -> DetalheOrdem {
        let d: Option<DetalheOrdem> = self.consulta(
            "os.buscar_detalhe_ordem.v1",
            &BuscarDetalheOrdem { ordem_servico: os },
        );
        d.unwrap()
    }

    fn buscar(&self, filtro: FiltroEstadoOs, termo: &str, clientes: Vec<Id>) -> Vec<u64> {
        let v: Vec<OrdemServico> = self.consulta(
            "os.buscar_ordens.v1",
            &BuscarOrdens {
                filtro,
                termo: termo.to_owned(),
                clientes,
                limite: 50,
            },
        );
        v.into_iter().map(|o| o.numero).collect()
    }
}

fn pessoa(nome: &str) -> CriarPessoa {
    CriarPessoa {
        tipo: TipoPessoa::Fisica,
        nome: nome.to_owned(),
        nome_fantasia: None,
        papel_inicial: Papel::Cliente,
        documento_tipo: None,
        documento_numero: None,
        data_nascimento: None,
        endereco: None,
        contato: Some(ContatoInicial {
            tipo: TipoContato::Whatsapp,
            valor: "31999998888".to_owned(),
        }),
    }
}

const TODAS: &[&str] = &[
    "clientes.pessoa.criar",
    "estoque.produto.criar",
    "estoque.local.criar",
    "estoque.movimento.entrada",
    "os.ordem.criar",
    "os.ordem.ver",
    "os.ordem.cancelar",
    "os.orcamento.montar",
    "os.orcamento.enviar",
    "os.orcamento.aprovar",
    "os.execucao.iniciar",
    "os.peca.aplicar",
    "estoque.saldo.ver",
];

#[test]
fn abrir_com_cliente_novo_grava_os_dois_juntos() {
    let b = Balcao::novo(TODAS);
    let r: OrdemComClienteNovoAberta = b
        .cmd(
            "os.abrir_ordem_com_cliente_novo.v1",
            &AbrirOrdemComClienteNovo {
                cliente: pessoa("Maria Souza"),
                contatos_extras: vec![ContatoInicial {
                    tipo: TipoContato::Email,
                    valor: "maria@exemplo.com".to_owned(),
                }],
                equipamento: "iPhone 11".to_owned(),
                defeito_relatado: "Não carrega".to_owned(),
                tecnico_responsavel: Id::novo(),
                garantia_dias: 90,
                ficha: mod_os::FichaEntrada::default(),
            },
        )
        .unwrap();
    assert_eq!(b.conta_pessoas(), 1);
    assert_eq!(b.detalhe(r.ordem.ordem_servico).ordem.cliente, r.cliente);
}

#[test]
fn abrir_com_cliente_novo_que_falha_nao_deixa_cliente_orfao() {
    let b = Balcao::novo(TODAS);
    // Defeito relatado vazio: a abertura da OS é recusada depois do cliente já ter sido
    // gravado na transação — o rollback leva os dois.
    let erro = b
        .cmd::<OrdemComClienteNovoAberta>(
            "os.abrir_ordem_com_cliente_novo.v1",
            &AbrirOrdemComClienteNovo {
                cliente: pessoa("Maria Souza"),
                contatos_extras: Vec::new(),
                equipamento: "iPhone 11".to_owned(),
                defeito_relatado: "   ".to_owned(),
                tecnico_responsavel: Id::novo(),
                garantia_dias: 90,
                ficha: mod_os::FichaEntrada::default(),
            },
        )
        .unwrap_err();
    assert_ne!(erro.codigo, CodigoErro::FALHA_INTERNA);
    assert_eq!(b.conta_pessoas(), 0);
}

#[test]
fn abrir_com_cliente_novo_exige_permissao_de_cadastrar_cliente() {
    let sem_cadastro: Vec<&str> = TODAS
        .iter()
        .copied()
        .filter(|p| *p != "clientes.pessoa.criar")
        .collect();
    let b = Balcao::novo(&sem_cadastro);
    let erro = b
        .cmd::<OrdemComClienteNovoAberta>(
            "os.abrir_ordem_com_cliente_novo.v1",
            &AbrirOrdemComClienteNovo {
                cliente: pessoa("Maria Souza"),
                contatos_extras: Vec::new(),
                equipamento: "iPhone 11".to_owned(),
                defeito_relatado: "Não carrega".to_owned(),
                tecnico_responsavel: Id::novo(),
                garantia_dias: 90,
                ficha: mod_os::FichaEntrada::default(),
            },
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::SEM_PERMISSAO);
    assert_eq!(b.conta_pessoas(), 0);
}

/// Uma OS em execução com uma peça (1 un do produto) orçada; devolve (os, item, local).
fn os_em_execucao_com_peca(b: &Balcao, cliente: Id, produto: Id) -> (Id, Id) {
    let os = b.abrir(cliente, "Notebook", "Tela quebrada").ordem_servico;
    let item: Id = b
        .cmd(
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: os,
                item: ItemOrcamentoNovo::Peca {
                    produto,
                    quantidade: Quantidade::unidades(1),
                    preco_unitario: Preco::reais(200),
                },
            },
        )
        .unwrap();
    b.cmd::<()>(
        "os.enviar_para_aprovacao.v1",
        &EnviarParaAprovacao { ordem_servico: os },
    )
    .unwrap();
    b.cmd::<()>(
        "os.aprovar_orcamento.v1",
        &AprovarOrcamentoOs {
            ordem_servico: os,
            identificacao_aprovador: "Cliente, CPF 529.982.247-25".to_owned(),
        },
    )
    .unwrap();
    b.cmd::<()>(
        "os.iniciar_execucao.v1",
        &IniciarExecucao { ordem_servico: os },
    )
    .unwrap();
    (os, item)
}

/// Produto "Tela" com 5 unidades a R$ 90 num local "Depósito"; devolve (produto, local).
fn produto_com_estoque(b: &Balcao) -> (Id, Id) {
    let grupo: GrupoProdutoCriado = b
        .cmd(
            "estoque.criar_grupo_produto.v1",
            &CriarGrupoProduto {
                codigo: "PECAS".to_owned(),
                nome: "Peças".to_owned(),
                pai: None,
            },
        )
        .unwrap();
    let unidade: UnidadeCriada = b
        .cmd(
            "estoque.criar_unidade.v1",
            &CriarUnidade {
                sigla: "UN".to_owned(),
                nome: "Unidade".to_owned(),
                fracionavel: false,
            },
        )
        .unwrap();
    let produto: ProdutoCriado = b
        .cmd(
            "estoque.criar_produto.v1",
            &CriarProduto {
                grupo_produto: grupo.grupo_produto,
                nome: "Tela".to_owned(),
                ncm: "85076000".to_owned(),
                unidade_padrao: unidade.unidade,
                codigo_barras: None,
                detalhes_tecnicos: None,
            },
        )
        .unwrap();
    let local: LocalCriado = b
        .cmd(
            "estoque.criar_local.v1",
            &CriarLocal {
                nome: "Depósito".to_owned(),
                tipo: TipoLocal::Deposito,
            },
        )
        .unwrap();
    let _: mod_estoque::EntradaRegistrada = b
        .cmd(
            "estoque.registrar_entrada.v1",
            &RegistrarEntrada {
                produto: produto.produto,
                local: local.local,
                quantidade: Quantidade::unidades(5),
                custo_unitario: Preco::reais(90),
            },
        )
        .unwrap();

    (produto.produto, local.local)
}

#[test]
fn aplicar_pecas_e_tudo_ou_nada() {
    let b = Balcao::novo(TODAS);
    let cliente = b.cliente("João");
    let (produto, local) = produto_com_estoque(&b);

    let (os1, item1) = os_em_execucao_com_peca(&b, cliente, produto);
    let (_os2, item_de_outra_os) = os_em_execucao_com_peca(&b, cliente, produto);

    // O segundo item é de outra OS: o lote inteiro é recusado e o primeiro não sai do estoque.
    b.cmd::<Vec<mod_os::PecaFoiAplicada>>(
        "os.aplicar_pecas.v1",
        &AplicarPecas {
            ordem_servico: os1,
            itens: vec![item1, item_de_outra_os],
            local,
        },
    )
    .unwrap_err();
    assert!(b.detalhe(os1).itens_peca.iter().all(|i| !i.aplicada));

    let feitas: Vec<mod_os::PecaFoiAplicada> = b
        .cmd(
            "os.aplicar_pecas.v1",
            &AplicarPecas {
                ordem_servico: os1,
                itens: vec![item1],
                local,
            },
        )
        .unwrap();
    assert_eq!(feitas.len(), 1);
    assert!(b.detalhe(os1).itens_peca.iter().all(|i| i.aplicada));
}

#[test]
fn buscar_ordens_filtra_no_motor_por_numero_texto_cliente_e_estado() {
    let b = Balcao::novo(TODAS);
    let joao = b.cliente("João");
    let maria = b.cliente("Maria");
    let n1 = b.abrir(joao, "Samsung A52", "Tela trincada").numero;
    let n2 = b.abrir(maria, "Furadeira Bosch", "Não liga").numero;
    let aberta3 = b.abrir(joao, "Notebook Acer", "Teclado com água");
    let _: OrdemServicoCancelada = b
        .cmd(
            "os.cancelar_ordem_servico.v1",
            &CancelarOrdemServico {
                ordem_servico: aberta3.ordem_servico,
            },
        )
        .unwrap();
    let n3 = aberta3.numero;

    // Ativas: a cancelada fica de fora; mais recentes primeiro.
    assert_eq!(b.buscar(FiltroEstadoOs::Ativas, "", vec![]), vec![n2, n1]);
    assert_eq!(
        b.buscar(FiltroEstadoOs::Todas, "", vec![]),
        vec![n3, n2, n1]
    );
    // Texto por palavras, sem acento/caixa, no aparelho e no defeito.
    assert_eq!(
        b.buscar(FiltroEstadoOs::Todas, "tela samsung", vec![]),
        vec![n1]
    );
    assert_eq!(b.buscar(FiltroEstadoOs::Todas, "AGUA", vec![]), vec![n3]);
    // Número (com ou sem #).
    assert_eq!(
        b.buscar(FiltroEstadoOs::Todas, &format!("#{n2}"), vec![]),
        vec![n2]
    );
    // Cliente resolvido pela tela.
    assert_eq!(
        b.buscar(FiltroEstadoOs::Todas, "maria", vec![maria]),
        vec![n2]
    );
    // Estado específico.
    assert_eq!(
        b.buscar(FiltroEstadoOs::Um(mod_os::EstadoOs::Cancelada), "", vec![]),
        vec![n3]
    );
}

#[test]
fn ordens_por_id_devolve_varias_numa_consulta_e_ignora_ids_desconhecidos() {
    let b = Balcao::novo(TODAS);
    let joao = b.cliente("João");
    let a = b.abrir(joao, "Notebook", "Não liga");
    let c = b.abrir(joao, "Celular", "Tela");
    let v: Vec<OrdemServico> = b.consulta(
        "os.ordens_por_id.v1",
        &mod_os::OrdensPorId {
            ordens: vec![a.ordem_servico, Id::novo(), c.ordem_servico],
        },
    );
    let mut numeros: Vec<u64> = v.iter().map(|o| o.numero).collect();
    numeros.sort_unstable();
    assert_eq!(numeros, vec![a.numero, c.numero]);
}

#[test]
fn ficha_de_entrada_e_gravada_na_abertura_e_corrigida_depois() {
    let b = Balcao::novo(&[TODAS, &["os.ordem.editar_dados"]].concat());
    let joao = b.cliente("João");
    let hoje = cardeal_kernel::Data::hoje(cardeal_kernel::Fuso::BRASILIA);
    let aberta: OrdemServicoAberta = b
        .cmd(
            "os.abrir_ordem_servico.v1",
            &AbrirOrdemServico {
                cliente: joao,
                equipamento: "iPhone 12".to_owned(),
                defeito_relatado: "Tela".to_owned(),
                tecnico_responsavel: Id::novo(),
                garantia_dias: 90,
                ficha: mod_os::FichaEntrada {
                    previsao_entrega: Some(hoje.mais_dias(3)),
                    numero_serie: "IMEI 3567".to_owned(),
                    acessorios: "Capinha azul".to_owned(),
                },
            },
        )
        .unwrap();
    let f = b.detalhe(aberta.ordem_servico).ordem.ficha;
    assert_eq!(f.previsao_entrega, Some(hoje.mais_dias(3)));
    assert_eq!(f.numero_serie, "IMEI 3567");

    // A peça atrasou: a previsão muda, o resto fica.
    b.cmd::<()>(
        "os.editar_dados_da_ordem.v1",
        &mod_os::EditarDadosDaOrdem {
            ordem_servico: aberta.ordem_servico,
            equipamento: None,
            complemento_defeito_relatado: None,
            ficha: Some(mod_os::FichaEntrada {
                previsao_entrega: Some(hoje.mais_dias(10)),
                ..f
            }),
            garantia_dias: None,
        },
    )
    .unwrap();
    let f = b.detalhe(aberta.ordem_servico).ordem.ficha;
    assert_eq!(f.previsao_entrega, Some(hoje.mais_dias(10)));
    assert_eq!(f.acessorios, "Capinha azul");
}

#[test]
fn linha_do_tempo_registra_cada_mudanca_de_estado_uma_vez() {
    let b = Balcao::novo(&[TODAS, &["os.ordem.editar_dados"]].concat());
    let joao = b.cliente("João");
    let os = b.abrir(joao, "Notebook", "Não liga").ordem_servico;
    let _: Id = b
        .cmd(
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: os,
                item: ItemOrcamentoNovo::MaoDeObra {
                    descricao: "Reparo".to_owned(),
                    valor: cardeal_kernel::Dinheiro::reais(100),
                    tecnico: Id::novo(),
                    horas: None,
                },
            },
        )
        .unwrap();
    // Editar dados não muda o estado: não entra na linha do tempo.
    b.cmd::<()>(
        "os.editar_dados_da_ordem.v1",
        &mod_os::EditarDadosDaOrdem {
            ordem_servico: os,
            equipamento: Some("Notebook Dell".to_owned()),
            complemento_defeito_relatado: None,
            ficha: None,
            garantia_dias: None,
        },
    )
    .unwrap();
    b.cmd::<()>(
        "os.enviar_para_aprovacao.v1",
        &EnviarParaAprovacao { ordem_servico: os },
    )
    .unwrap();
    let _: OrdemServicoCancelada = b
        .cmd(
            "os.cancelar_ordem_servico.v1",
            &CancelarOrdemServico { ordem_servico: os },
        )
        .unwrap();

    use mod_os::EstadoOs as E;
    let passos: Vec<E> = b.detalhe(os).historico.iter().map(|p| p.estado).collect();
    assert_eq!(
        passos,
        vec![E::Aberta, E::AguardandoAprovacao, E::Cancelada]
    );
}

fn orcar_peca(b: &Balcao, os: Id, produto: Id) -> Id {
    b.cmd(
        "os.montar_orcamento.v1",
        &MontarOrcamentoOs {
            ordem_servico: os,
            item: ItemOrcamentoNovo::Peca {
                produto,
                quantidade: Quantidade::unidades(1),
                preco_unitario: Preco::reais(200),
            },
        },
    )
    .unwrap()
}

#[test]
fn faturar_direto_baixa_a_peca_com_o_custo_real() {
    let b = Balcao::novo(&[TODAS, &["os.faturar"]].concat());
    let cliente = b.cliente("João");
    let (produto, _local) = produto_com_estoque(&b);
    let os = b.abrir(cliente, "Notebook", "Tela").ordem_servico;
    orcar_peca(&b, os, produto);

    // Faturada ainda Aberta, sem passar por execução nem "Aplicar".
    let _: mod_os::OrdemServicoFaturada = b
        .cmd(
            "os.faturar_ordem_servico.v1",
            &mod_os::FaturarOrdemServico {
                ordem_servico: os,
                parcelas: 1,
                primeiro_vencimento: cardeal_kernel::Data::hoje(cardeal_kernel::Fuso::BRASILIA),
                intervalo_dias: 0,
                pago_no_ato: None,
            },
        )
        .unwrap();
    let d = b.detalhe(os);
    assert!(d.itens_peca[0].aplicada, "a peça saiu do estoque");
    assert_eq!(d.itens_peca[0].custo_unitario, Preco::reais(90));
    let saldo: Quantidade = b.consulta(
        "estoque.saldo_disponivel_do_produto.v1",
        &mod_estoque::SaldoDisponivelDoProduto { produto },
    );
    assert_eq!(saldo, Quantidade::unidades(4));
}

#[test]
fn faturar_peca_comprada_por_fora_sem_local_cria_o_local_e_da_entrada_ao_custo_digitado() {
    let b = Balcao::novo(&[TODAS, &["os.faturar"]].concat());
    let cliente = b.cliente("Roberto");
    // Nenhum local de estoque cadastrado e a peça só existe pelo nome digitado na OS.
    let os = b.abrir(cliente, "Iphone 11", "Tela").ordem_servico;
    let item: Id = b
        .cmd(
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: os,
                item: ItemOrcamentoNovo::PecaNova {
                    nome: "Tela iphone 11".to_owned(),
                    grupo: None,
                    quantidade: Quantidade::unidades(1),
                    preco_unitario: Preco::reais(100),
                },
            },
        )
        .unwrap();
    b.cmd::<()>(
        "os.definir_preco_da_peca.v1",
        &mod_os::DefinirPrecoDaPeca {
            ordem_servico: os,
            item_peca: item,
            preco_unitario: Preco::reais(100),
            custo_previsto: Some(Preco::reais(100)),
        },
    )
    .unwrap();

    let _: mod_os::OrdemServicoFaturada = b
        .cmd(
            "os.faturar_ordem_servico.v1",
            &mod_os::FaturarOrdemServico {
                ordem_servico: os,
                parcelas: 1,
                primeiro_vencimento: cardeal_kernel::Data::hoje(cardeal_kernel::Fuso::BRASILIA),
                intervalo_dias: 0,
                pago_no_ato: None,
            },
        )
        .unwrap();
    let d = b.detalhe(os);
    let peca = &d.itens_peca[0];
    assert!(peca.aplicada, "a peça saiu do estoque");
    assert_eq!(peca.custo_unitario, Preco::reais(100), "ao custo digitado");
    let saldo: Quantidade = b.consulta(
        "estoque.saldo_disponivel_do_produto.v1",
        &mod_estoque::SaldoDisponivelDoProduto {
            produto: peca.produto,
        },
    );
    assert_eq!(
        saldo,
        Quantidade::ZERO,
        "entrou e saiu: nada sobra nem fica negativo"
    );
}

#[test]
fn concluir_aplica_sozinho_a_peca_que_faltava() {
    let b = Balcao::novo(&[TODAS, &["os.execucao.concluir"]].concat());
    let cliente = b.cliente("João");
    let (produto, _local) = produto_com_estoque(&b);
    let (os, _item) = os_em_execucao_com_peca(&b, cliente, produto);
    b.cmd::<()>(
        "os.concluir_execucao.v1",
        &mod_os::ConcluirExecucao { ordem_servico: os },
    )
    .unwrap();
    let d = b.detalhe(os);
    assert_eq!(d.ordem.estado, mod_os::EstadoOs::Concluida);
    assert!(d.itens_peca.iter().all(|i| i.aplicada));
}

#[test]
fn peca_sob_encomenda_do_orcamento_ate_a_chegada() {
    let b = Balcao::novo(
        &[
            TODAS,
            &[
                "financeiro.pagar.criar",
                "financeiro.pagar.baixar",
                "financeiro.pagar.ver",
            ],
        ]
        .concat(),
    );
    let cliente = b.cliente("Maria");
    // Um local precisa existir; a peça ainda não existe no catálogo.
    let _: mod_estoque::LocalCriado = b
        .cmd(
            "estoque.criar_local.v1",
            &mod_estoque::CriarLocal {
                nome: "Bancada".to_owned(),
                tipo: TipoLocal::Deposito,
            },
        )
        .unwrap();
    let os = b.abrir(cliente, "Samsung A52", "Tela").ordem_servico;

    // 1. Peça nova direto no orçamento, só pelo nome.
    let item: Id = b
        .cmd(
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: os,
                item: ItemOrcamentoNovo::PecaNova {
                    nome: "Tela Samsung A52 original".to_owned(),
                    grupo: None,
                    quantidade: Quantidade::unidades(1),
                    preco_unitario: Preco::reais(320),
                },
            },
        )
        .unwrap();

    // 2. Sem estoque: aparece na lista de compras; depois de encomendada, com o fornecedor.
    let lista = || -> Vec<mod_os::ItemAguardandoEstoque> {
        b.consulta(
            "os.pecas_aguardando_estoque.v1",
            &mod_os::PecasAguardandoEstoque,
        )
    };
    assert_eq!(lista().len(), 1);
    assert!(lista()[0].encomenda.is_none());
    b.cmd::<()>(
        "os.encomendar_peca.v1",
        &mod_os::EncomendarPeca {
            ordem_servico: os,
            item_peca: item,
            fornecedor: "Distribuidora Centro".to_owned(),
            custo_previsto: Some(Preco::reais(180)),
            previsao_chegada: None,
        },
    )
    .unwrap();
    let pendente = &lista()[0];
    assert_eq!(pendente.equipamento, "Samsung A52");
    assert_eq!(
        pendente.encomenda.as_ref().unwrap().fornecedor,
        "Distribuidora Centro"
    );

    // 3. Chegou, a prazo: aplicada com o custo real, some da lista, vira conta a pagar.
    let r: mod_os::ChegadaRegistrada = b
        .cmd(
            "os.registrar_chegada_da_peca.v1",
            &mod_os::RegistrarChegadaDaPeca {
                ordem_servico: os,
                item_peca: item,
                custo_unitario: Preco::reais(175),
                fornecedor: String::new(),
                pagamento: mod_os::PagamentoDaPeca::APrazo {
                    vencimento: cardeal_kernel::Data::hoje(cardeal_kernel::Fuso::BRASILIA)
                        .mais_dias(15),
                },
            },
        )
        .unwrap();
    assert_eq!(r.custo_total, cardeal_kernel::Dinheiro::reais(175));
    assert!(!r.pago);
    let d = b.detalhe(os);
    assert!(d.itens_peca[0].aplicada);
    assert_eq!(d.itens_peca[0].custo_unitario, Preco::reais(175));
    assert!(lista().is_empty());
    let a_pagar: Vec<mod_financeiro::ItemTituloEmAberto> = b.consulta(
        "financeiro.titulos_a_pagar_em_aberto.v1",
        &mod_financeiro::TitulosAPagarEmAberto,
    );
    assert_eq!(a_pagar.len(), 1);
    assert_eq!(
        a_pagar[0].descricao.as_deref(),
        Some("Peça da OS #1 — Distribuidora Centro")
    );

    // A peça cadastrada às pressas ficou com NCM pendente, sem travar nada.
    let saldo: Quantidade = b.consulta(
        "estoque.saldo_disponivel_do_produto.v1",
        &mod_estoque::SaldoDisponivelDoProduto {
            produto: d.itens_peca[0].produto,
        },
    );
    assert_eq!(saldo, Quantidade::ZERO, "entrou e saiu na mesma hora");
}

#[test]
fn chegada_paga_na_hora_nao_deixa_conta_em_aberto() {
    let b = Balcao::novo(
        &[
            TODAS,
            &[
                "financeiro.pagar.criar",
                "financeiro.pagar.baixar",
                "financeiro.pagar.ver",
            ],
        ]
        .concat(),
    );
    let cliente = b.cliente("João");
    let (produto, _) = produto_com_estoque(&b);
    let os = b.abrir(cliente, "Notebook", "Tela").ordem_servico;
    let item = orcar_peca(&b, os, produto);
    let r: mod_os::ChegadaRegistrada = b
        .cmd(
            "os.registrar_chegada_da_peca.v1",
            &mod_os::RegistrarChegadaDaPeca {
                ordem_servico: os,
                item_peca: item,
                custo_unitario: Preco::reais(100),
                fornecedor: "Loja da esquina".to_owned(),
                pagamento: mod_os::PagamentoDaPeca::PagoAgora {
                    meio_pagamento: mod_financeiro::MeioPagamento::Dinheiro,
                    conta_origem: None,
                },
            },
        )
        .unwrap();
    assert!(r.pago);
    let a_pagar: Vec<mod_financeiro::ItemTituloEmAberto> = b.consulta(
        "financeiro.titulos_a_pagar_em_aberto.v1",
        &mod_financeiro::TitulosAPagarEmAberto,
    );
    assert!(a_pagar.is_empty());
    // Sem permissão de financeiro, a chegada é recusada inteira.
    let sem = Balcao::novo(TODAS);
    let c2 = sem.cliente("Ana");
    let (p2, _) = produto_com_estoque(&sem);
    let os2 = sem.abrir(c2, "Tablet", "Bateria").ordem_servico;
    let item2 = orcar_peca(&sem, os2, p2);
    let erro = sem
        .cmd::<mod_os::ChegadaRegistrada>(
            "os.registrar_chegada_da_peca.v1",
            &mod_os::RegistrarChegadaDaPeca {
                ordem_servico: os2,
                item_peca: item2,
                custo_unitario: Preco::reais(100),
                fornecedor: String::new(),
                pagamento: mod_os::PagamentoDaPeca::PagoAgora {
                    meio_pagamento: mod_financeiro::MeioPagamento::Dinheiro,
                    conta_origem: None,
                },
            },
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::SEM_PERMISSAO);
    assert!(!sem.detalhe(os2).itens_peca[0].aplicada);
}

#[test]
fn margem_do_mes_soma_receita_e_custo_das_os_faturadas() {
    let b = Balcao::novo(&[TODAS, &["os.faturar"]].concat());
    let cliente = b.cliente("João");
    let (produto, _) = produto_com_estoque(&b);
    let hoje = cardeal_kernel::Data::hoje(cardeal_kernel::Fuso::BRASILIA);
    let faturar = |os: Id| {
        let _: mod_os::OrdemServicoFaturada = b
            .cmd(
                "os.faturar_ordem_servico.v1",
                &mod_os::FaturarOrdemServico {
                    ordem_servico: os,
                    parcelas: 1,
                    primeiro_vencimento: hoje,
                    intervalo_dias: 0,
                    pago_no_ato: None,
                },
            )
            .unwrap();
    };
    // Uma OS com peça (R$ 200 cobrado, R$ 90 de custo) faturada; outra aberta, fora da conta.
    let com_peca = b.abrir(cliente, "Notebook", "Tela").ordem_servico;
    orcar_peca(&b, com_peca, produto);
    faturar(com_peca);
    let aberta = b.abrir(cliente, "Tablet", "Bateria").ordem_servico;
    orcar_peca(&b, aberta, produto);

    let m: mod_os::MargemDasOrdens = b.consulta(
        "os.margem_das_ordens_no_periodo.v1",
        &mod_os::MargemDasOrdensNoPeriodo {
            periodo: cardeal_kernel::Periodo::novo(hoje.inicio_do_mes(), hoje.fim_do_mes()),
        },
    );
    assert_eq!(m.ordens, 1);
    assert_eq!(m.receita, cardeal_kernel::Dinheiro::reais(200));
    assert_eq!(m.custo_pecas, cardeal_kernel::Dinheiro::reais(90));
    assert_eq!(m.margem(), cardeal_kernel::Dinheiro::reais(110));

    // Fora do período (mês passado): nada.
    let m: mod_os::MargemDasOrdens = b.consulta(
        "os.margem_das_ordens_no_periodo.v1",
        &mod_os::MargemDasOrdensNoPeriodo {
            periodo: cardeal_kernel::Periodo::novo(
                hoje.inicio_do_mes().mais_meses(-1),
                hoje.inicio_do_mes().mais_dias(-1),
            ),
        },
    );
    assert_eq!(m.ordens, 0);

    // Por OS: a faturada tem o custo real; a aberta ainda tem a peça pendente, sem custo.
    let m: Option<mod_os::MargemDaOrdemServico> = b.consulta(
        "os.margem_da_ordem.v1",
        &mod_os::MargemDaOrdem {
            ordem_servico: com_peca,
        },
    );
    let m = m.expect("OS faturada");
    assert_eq!(m.margem(), cardeal_kernel::Dinheiro::reais(110));
    assert_eq!(m.percentual(), Some(55));
    assert_eq!(m.pecas_pendentes, 0);
    let m: Option<mod_os::MargemDaOrdemServico> = b.consulta(
        "os.margem_da_ordem.v1",
        &mod_os::MargemDaOrdem {
            ordem_servico: aberta,
        },
    );
    let m = m.expect("OS aberta");
    assert_eq!(
        (m.custo_pecas, m.pecas_pendentes),
        (cardeal_kernel::Dinheiro::ZERO, 1)
    );
}

#[test]
fn margem_prevista_no_orcamento_conta_a_peca_ao_custo_atual_e_o_servico_sem_custo_hora_como_lucro()
{
    let b = Balcao::novo(&[TODAS, &["os.margem.ver"]].concat());
    let cliente = b.cliente("João");
    let (produto, _) = produto_com_estoque(&b); // custo médio R$ 90
    let os = b.abrir(cliente, "Notebook", "Tela").ordem_servico;
    orcar_peca(&b, os, produto); // cobra R$ 200
    let _: Id = b
        .cmd(
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: os,
                item: ItemOrcamentoNovo::MaoDeObra {
                    descricao: "Troca de tela".into(),
                    valor: cardeal_kernel::Dinheiro::reais(80),
                    tecnico: Id::novo(),
                    horas: None,
                },
            },
        )
        .unwrap();

    let m: mod_os::MargemPrevista = b.consulta(
        "os.margem_prevista_da_ordem.v1",
        &mod_os::MargemPrevistaDaOrdem { ordem_servico: os },
    );
    // Receita das duas linhas (200 + 80); só a peça tem custo (90). O serviço, sem custo-hora,
    // entra com custo zero: é lucro do dono, e deixá-lo fora punha a OS no prejuízo.
    assert_eq!(m.painel.receita, cardeal_kernel::Dinheiro::reais(280));
    assert_eq!(m.painel.custo, cardeal_kernel::Dinheiro::reais(90));
    assert_eq!(m.painel.itens_sem_custo, 0);
    assert!(m.mao_de_obra_sem_custo_hora);
    assert!(
        m.custo_estimado,
        "a peça ainda não foi aplicada: custo médio de hoje"
    );
    // 280 de receita menos 4% de imposto (Simples Anexo I sem faturamento) e 90 de custo.
    // Sem custo operacional: despesa fixa é do mês, não da OS.
    assert_eq!(
        m.painel.margem_liquida,
        cardeal_kernel::Dinheiro::centavos(17_880)
    );
    assert!(!m.abaixo_do_minimo);
}

#[test]
fn receita_por_produto_soma_pecas_faturadas_e_garantia_rende_zero() {
    let b = Balcao::novo(&[TODAS, &["os.faturar", "os.margem.ver"]].concat());
    let cliente = b.cliente("João");
    let (produto, _) = produto_com_estoque(&b);
    let hoje = cardeal_kernel::Data::hoje(cardeal_kernel::Fuso::BRASILIA);
    let faturar = |os: Id| {
        let _: mod_os::OrdemServicoFaturada = b
            .cmd(
                "os.faturar_ordem_servico.v1",
                &mod_os::FaturarOrdemServico {
                    ordem_servico: os,
                    parcelas: 1,
                    primeiro_vencimento: hoje,
                    intervalo_dias: 0,
                    pago_no_ato: None,
                },
            )
            .unwrap();
    };
    let receita = |periodo: cardeal_kernel::Periodo| -> Vec<cardeal_analytics::ReceitaDoProduto> {
        b.consulta(
            "os.receita_por_produto.v1",
            &mod_os::ReceitaPorProduto { periodo },
        )
    };
    let mes = cardeal_kernel::Periodo::novo(hoje.inicio_do_mes(), hoje.fim_do_mes());

    let paga = b.abrir(cliente, "Notebook", "Tela").ordem_servico;
    orcar_peca(&b, paga, produto); // cobra R$ 200
    faturar(paga);
    let aberta = b.abrir(cliente, "Tablet", "Bateria").ordem_servico;
    orcar_peca(&b, aberta, produto); // não faturada: fora

    let r = receita(mes);
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].produto, produto);
    assert_eq!(r[0].quantidade, Quantidade::unidades(1));
    assert_eq!(r[0].receita, cardeal_kernel::Dinheiro::reais(200));

    // Uma segunda OS faturada, depois marcada como garantia: a peça sai, a receita é zero.
    let garantia = b.abrir(cliente, "Celular", "Tela").ordem_servico;
    orcar_peca(&b, garantia, produto);
    faturar(garantia);
    b.arm
        .escritor()
        .executar(
            ContextoEscrita::novo(b.empresa, Id::novo(), Id::novo(), Id::novo()),
            move |uow| {
                uow.conexao()
                    .execute(
                        "UPDATE os_item_peca SET coberto_garantia = 1 WHERE ordem_servico = ?1",
                        [garantia.em_bytes().as_slice()],
                    )
                    .map(|_| ())
                    .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            },
        )
        .unwrap();
    let r = receita(mes);
    assert_eq!(r.len(), 1);
    assert_eq!(
        r[0].quantidade,
        Quantidade::unidades(2),
        "as duas peças saíram"
    );
    assert_eq!(
        r[0].receita,
        cardeal_kernel::Dinheiro::reais(200),
        "garantia = 0"
    );

    // Mês passado: nada.
    let passado = cardeal_kernel::Periodo::novo(
        hoje.inicio_do_mes().mais_meses(-1),
        hoje.inicio_do_mes().mais_dias(-1),
    );
    assert!(receita(passado).is_empty());
}

#[test]
fn custo_hora_poe_a_mao_de_obra_nas_margens_prevista_e_real() {
    let b = Balcao::novo(
        &[
            TODAS,
            &[
                "os.margem.ver",
                "os.custo_hora.definir",
                "os.apontamento.iniciar",
                "os.apontamento.encerrar",
                "os.apontamento.ajustar",
            ],
        ]
        .concat(),
    );
    let cliente = b.cliente("João");
    let (produto, _) = produto_com_estoque(&b); // custo médio R$ 90
    let os = b.abrir(cliente, "Notebook", "Tela").ordem_servico;
    orcar_peca(&b, os, produto); // cobra R$ 200
    let tecnico = Id::novo();
    let _: Id = b
        .cmd(
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: os,
                item: ItemOrcamentoNovo::MaoDeObra {
                    descricao: "Troca de tela".into(),
                    valor: cardeal_kernel::Dinheiro::reais(80),
                    tecnico,
                    horas: Some(cardeal_kernel::Quantidade::unidades(2)),
                },
            },
        )
        .unwrap();
    // Padrão da oficina R$ 20/h; este técnico custa R$ 25/h (o dele vence o padrão).
    let definir = |tecnico: Option<Id>, reais: Option<i64>| {
        let () = b
            .cmd(
                "os.definir_custo_hora.v1",
                &mod_os::DefinirCustoHora {
                    tecnico,
                    custo_hora: reais.map(cardeal_kernel::Dinheiro::reais),
                },
            )
            .unwrap();
    };
    definir(None, Some(20));
    definir(Some(tecnico), Some(25));
    let tabela: mod_os::custo_hora::TabelaCustoHora =
        b.consulta("os.custos_hora.v1", &mod_os::CustosHora);
    assert_eq!(tabela.padrao, Some(cardeal_kernel::Dinheiro::reais(20)));

    // Prevista: 2 h × R$ 25 = R$ 50 de mão de obra, agora dentro das margens.
    let m: mod_os::MargemPrevista = b.consulta(
        "os.margem_prevista_da_ordem.v1",
        &mod_os::MargemPrevistaDaOrdem { ordem_servico: os },
    );
    assert_eq!(m.painel.custo, cardeal_kernel::Dinheiro::reais(140));
    assert_eq!(m.painel.itens_sem_custo, 0);
    // (200 + 80) × 96% − 140 = 128,80
    assert_eq!(
        m.painel.margem_liquida,
        cardeal_kernel::Dinheiro::centavos(12_880)
    );

    // Real: o técnico apontou 1h30 → R$ 37,50 na margem da OS.
    let ap: mod_os::ApontamentoIniciado = b
        .cmd(
            "os.iniciar_apontamento.v1",
            &mod_os::IniciarApontamento {
                ordem_servico: os,
                tecnico,
            },
        )
        .unwrap();
    let () = b
        .cmd(
            "os.encerrar_apontamento.v1",
            &mod_os::EncerrarApontamento {
                apontamento: ap.apontamento,
            },
        )
        .unwrap();
    let inicio = cardeal_kernel::Instante::de_micros(1_000_000_000);
    let () = b
        .cmd(
            "os.ajustar_apontamento.v1",
            &mod_os::AjustarApontamento {
                apontamento: ap.apontamento,
                novo_inicio: inicio,
                novo_fim: cardeal_kernel::Instante::de_micros(inicio.em_micros() + 5_400_000_000),
                motivo: "esqueceu de encerrar na hora".into(),
            },
        )
        .unwrap();
    let real: Option<mod_os::MargemDaOrdemServico> = b.consulta(
        "os.margem_da_ordem.v1",
        &mod_os::MargemDaOrdem { ordem_servico: os },
    );
    let real = real.unwrap();
    assert_eq!(
        real.custo_mao_de_obra,
        cardeal_kernel::Dinheiro::centavos(3_750)
    );
    assert!(!real.mao_de_obra_sem_custo);

    // Sem custo-hora nenhum (tira o do técnico e o padrão): avisa que ficou de fora.
    definir(Some(tecnico), None);
    definir(None, None);
    let real: Option<mod_os::MargemDaOrdemServico> = b.consulta(
        "os.margem_da_ordem.v1",
        &mod_os::MargemDaOrdem { ordem_servico: os },
    );
    let real = real.unwrap();
    assert_eq!(real.custo_mao_de_obra, cardeal_kernel::Dinheiro::ZERO);
    assert!(real.mao_de_obra_sem_custo);
}

/// Pedido do usuário (2026-11-07): a peça que não está no estoque entra sem preço; quando o
/// valor chega, define-se o custo previsto e o preço ao cliente — o total da OS acompanha e a
/// margem prevista usa o custo previsto.
#[test]
fn peca_sem_preco_recebe_custo_e_preco_depois_e_a_margem_acompanha() {
    let b = Balcao::novo(&[TODAS, &["os.margem.ver"]].concat());
    let cliente = b.cliente("Gabriel");
    let os = b.abrir(cliente, "Notebook Acer", "Não liga").ordem_servico;
    let item: Id = b
        .cmd(
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: os,
                item: ItemOrcamentoNovo::PecaNova {
                    nome: "Bateria Acer AC14B8K".into(),
                    grupo: None,
                    quantidade: Quantidade::unidades(1),
                    preco_unitario: Preco::ZERO,
                },
            },
        )
        .unwrap();
    assert_eq!(
        b.detalhe(os).ordem.valor_total,
        cardeal_kernel::Dinheiro::ZERO
    );

    let () = b
        .cmd(
            "os.definir_preco_da_peca.v1",
            &mod_os::DefinirPrecoDaPeca {
                ordem_servico: os,
                item_peca: item,
                preco_unitario: Preco::reais(150),
                custo_previsto: Some(Preco::reais(150)),
            },
        )
        .unwrap();
    assert_eq!(
        b.detalhe(os).ordem.valor_total,
        cardeal_kernel::Dinheiro::reais(150)
    );
    let m: mod_os::MargemPrevista = b.consulta(
        "os.margem_prevista_da_ordem.v1",
        &mod_os::MargemPrevistaDaOrdem { ordem_servico: os },
    );
    // Repasse a preço de custo: a peça não dá lucro (o lucro sai do serviço).
    assert_eq!(m.painel.custo, cardeal_kernel::Dinheiro::reais(150));
    assert_eq!(m.painel.itens_sem_custo, 0);
}

/// Pedido do usuário (2026-11-07): o cliente aprova o pré-orçamento no balcão — um clique
/// leva a OS de "em diagnóstico" a "em execução", com a aprovação registrada.
#[test]
fn iniciar_servico_no_balcao_aprova_e_inicia_numa_vez() {
    let b = Balcao::novo(TODAS);
    let cliente = b.cliente("Gabriel");
    let (produto, _) = produto_com_estoque(&b);
    let os = b.abrir(cliente, "Notebook", "Não liga").ordem_servico;
    orcar_peca(&b, os, produto);
    let () = b
        .cmd(
            "os.iniciar_servico_no_balcao.v1",
            &mod_os::IniciarServicoNoBalcao {
                ordem_servico: os,
                identificacao_aprovador: "Gabriel (no balcão)".into(),
            },
        )
        .unwrap();
    let d = b.detalhe(os);
    assert_eq!(d.ordem.estado, mod_os::EstadoOs::EmExecucao);
    assert_eq!(d.ordem.aprovado_por.as_deref(), Some("Gabriel (no balcão)"));

    // Sem nada orçado, não começa (não há o que aprovar).
    let vazia = b.abrir(cliente, "Celular", "Tela").ordem_servico;
    let r: Result<(), _> = b.cmd(
        "os.iniciar_servico_no_balcao.v1",
        &mod_os::IniciarServicoNoBalcao {
            ordem_servico: vazia,
            identificacao_aprovador: "Gabriel".into(),
        },
    );
    assert!(r.is_err());
    assert_eq!(b.detalhe(vazia).ordem.estado, mod_os::EstadoOs::Aberta);
}

/// Pedido do usuário (2026-11-26): custos internos da OS — o que a OS custou e o cliente não
/// vê. Saem do lucro da OS e do Rendimento, somados por categoria, e não mexem no total da OS.
#[test]
fn custos_internos_saem_do_lucro_e_nao_mexem_no_total_da_os() {
    use cardeal_kernel::Dinheiro;
    use mod_os::{CategoriaCustoInterno as Cat, CustoInternoRegistrado, RegistrarCustoInterno};

    let b = Balcao::novo(
        &[
            TODAS,
            &["os.faturar", "os.margem.ver", "os.custo_interno.registrar"],
        ]
        .concat(),
    );
    let cliente = b.cliente("Joana");
    let (produto, _) = produto_com_estoque(&b);
    let os = b.abrir(cliente, "Notebook", "Tela").ordem_servico;
    orcar_peca(&b, os, produto); // cobra R$ 200
    let lancar = |categoria, valor: i64| -> Result<CustoInternoRegistrado, _> {
        b.cmd(
            "os.registrar_custo_interno.v1",
            &RegistrarCustoInterno {
                ordem_servico: os,
                categoria,
                descricao: "  motoboy até o fornecedor ".into(),
                valor: Dinheiro::reais(valor),
            },
        )
    };
    lancar(Cat::Frete, 25).unwrap();
    let errado = lancar(Cat::Deslocamento, 40).unwrap();
    lancar(Cat::MaterialDeConsumo, 10).unwrap();
    assert!(lancar(Cat::Outro, 0).is_err(), "valor zero não entra");
    let () = b
        .cmd(
            "os.remover_custo_interno.v1",
            &mod_os::RemoverCustoInterno {
                ordem_servico: os,
                custo: errado.id,
            },
        )
        .unwrap();

    let custos: Vec<mod_os::CustoInterno> = b.consulta(
        "os.custos_internos_da_ordem.v1",
        &mod_os::CustosInternosDaOrdem { ordem_servico: os },
    );
    assert_eq!(custos.len(), 2);
    assert_eq!(custos[0].descricao, "motoboy até o fornecedor");
    assert_eq!(
        b.detalhe(os).ordem.valor_total,
        Dinheiro::reais(200),
        "o cliente não paga o custo interno"
    );

    let hoje = cardeal_kernel::Data::hoje(cardeal_kernel::Fuso::BRASILIA);
    let _: mod_os::OrdemServicoFaturada = b
        .cmd(
            "os.faturar_ordem_servico.v1",
            &mod_os::FaturarOrdemServico {
                ordem_servico: os,
                parcelas: 1,
                primeiro_vencimento: hoje,
                intervalo_dias: 0,
                pago_no_ato: None,
            },
        )
        .unwrap();
    let m: Option<mod_os::MargemDaOrdemServico> = b.consulta(
        "os.margem_da_ordem.v1",
        &mod_os::MargemDaOrdem { ordem_servico: os },
    );
    let m = m.unwrap();
    assert_eq!(m.custos_internos, Dinheiro::reais(35));
    assert_eq!(
        m.margem(),
        m.receita - m.custo_pecas - m.custo_mao_de_obra - Dinheiro::reais(35)
    );

    let mes = cardeal_kernel::Periodo::novo(hoje.inicio_do_mes(), hoje.fim_do_mes());
    let r: mod_os::RendimentoDoPeriodo = b.consulta(
        "os.rendimento_das_ordens.v1",
        &mod_os::RendimentoDasOrdens { periodo: mes },
    );
    assert_eq!(r.ordens[0].custos_internos, Dinheiro::reais(35));
    assert_eq!(r.totais.custos_internos, Dinheiro::reais(35));
    assert_eq!(
        r.custos_internos_por_categoria,
        vec![
            (Cat::Frete, Dinheiro::reais(25)),
            (Cat::MaterialDeConsumo, Dinheiro::reais(10))
        ]
    );

    // OS cancelada não recebe custo.
    let outra = b.abrir(cliente, "Tablet", "Bateria").ordem_servico;
    let _: OrdemServicoCancelada = b
        .cmd(
            "os.cancelar_ordem_servico.v1",
            &CancelarOrdemServico {
                ordem_servico: outra,
            },
        )
        .unwrap();
    let r: Result<CustoInternoRegistrado, _> = b.cmd(
        "os.registrar_custo_interno.v1",
        &RegistrarCustoInterno {
            ordem_servico: outra,
            categoria: Cat::Outro,
            descricao: String::new(),
            valor: Dinheiro::reais(5),
        },
    );
    assert!(r.is_err());
}

/// Pedido do usuário (2026-11-30): a OS faturada volta em garantia. Troca a peça sem cobrar,
/// a peça com defeito vai para o fornecedor — que aceita (crédito, peça nova) ou recusa — e
/// os custos extras entram; o lucro da OS sai certo e o faturamento original não muda.
#[test]
#[allow(clippy::too_many_lines)]
fn garantia_da_os_faturada_troca_devolve_e_fecha_o_lucro_certo() {
    use cardeal_kernel::{Dinheiro, Fuso};
    use mod_os::{
        AcionarGarantia, CategoriaCustoInterno as Cat, DevolucaoRegistrada, EncerrarGarantia,
        FormaRecuperacao, GarantiaAcionada, GarantiaDaOrdem, GarantiaDaOrdemServico,
        LancarCustoNaGarantia, OrdemEmGarantia, OrdensEmGarantia, PecaTrocada,
        RegistrarDevolucaoNaGarantia, ResponderDevolucao, RespostaDoFornecedor, SituacaoDevolucao,
        TrocarPecaNaGarantia,
    };

    let b = Balcao::novo(
        &[
            TODAS,
            &[
                "os.faturar",
                "os.desfaturar",
                "os.margem.ver",
                "os.garantia.acionar",
            ],
        ]
        .concat(),
    );
    let cliente = b.cliente("Joana");
    let fornecedor: PessoaCadastrada = b
        .cmd(
            "clientes.criar_pessoa.v1",
            &CriarPessoa {
                papel_inicial: Papel::Fornecedor,
                ..pessoa("Distribuidora X")
            },
        )
        .unwrap();
    let (produto, local) = produto_com_estoque(&b); // 5 telas a R$ 90
    let os = b.abrir(cliente, "iPhone 13", "Tela").ordem_servico;
    orcar_peca(&b, os, produto); // cobra R$ 200
    let acionar = |motivo: &str| -> Result<GarantiaAcionada, _> {
        b.cmd(
            "os.acionar_garantia.v1",
            &AcionarGarantia {
                ordem_servico: os,
                motivo: motivo.into(),
                previsao_entrega: None,
            },
        )
    };
    assert!(
        acionar("tela piscando").is_err(),
        "OS não faturada não aciona"
    );

    let hoje = cardeal_kernel::Data::hoje(Fuso::BRASILIA);
    let _: mod_os::OrdemServicoFaturada = b
        .cmd(
            "os.faturar_ordem_servico.v1",
            &mod_os::FaturarOrdemServico {
                ordem_servico: os,
                parcelas: 1,
                primeiro_vencimento: hoje,
                intervalo_dias: 0,
                pago_no_ato: None,
            },
        )
        .unwrap();
    assert!(acionar("  ").is_err(), "o motivo é obrigatório");
    let g = acionar("tela piscando de novo").unwrap();
    assert!(g.dentro_do_prazo, "faturada hoje com 90 dias de garantia");
    assert!(acionar("outra").is_err(), "um atendimento aberto por vez");
    let em: Vec<OrdemEmGarantia> = b.consulta("os.ordens_em_garantia.v1", &OrdensEmGarantia);
    assert_eq!(em.len(), 1);
    assert_eq!(em[0].ordem_servico, os);

    // Troca a tela (sai do estoque a R$ 90, sem cobrar).
    let troca: PecaTrocada = b
        .cmd(
            "os.trocar_peca_na_garantia.v1",
            &TrocarPecaNaGarantia {
                garantia: g.garantia,
                produto,
                descricao: "Tela".into(),
                quantidade: Quantidade::unidades(1),
                local,
            },
        )
        .unwrap();
    assert_eq!(troca.custo, Dinheiro::reais(90));
    let _: mod_os::CustoInternoRegistrado = b
        .cmd(
            "os.lancar_custo_na_garantia.v1",
            &LancarCustoNaGarantia {
                garantia: g.garantia,
                categoria: Cat::Frete,
                descricao: "motoboy até o fornecedor".into(),
                valor: Dinheiro::reais(15),
            },
        )
        .unwrap();
    // A tela com defeito vai para o fornecedor.
    let devolver = |valor: i64| -> DevolucaoRegistrada {
        b.cmd(
            "os.registrar_devolucao_na_garantia.v1",
            &RegistrarDevolucaoNaGarantia {
                garantia: g.garantia,
                descricao: "Tela com defeito".into(),
                produto: Some(produto),
                quantidade: Quantidade::unidades(1),
                fornecedor: Some(fornecedor.pessoa),
                valor_peca: Dinheiro::reais(valor),
                observacao: "RMA 123".into(),
            },
        )
        .unwrap()
    };
    let dev = devolver(90);
    let garantia = |b: &Balcao| -> GarantiaDaOrdem {
        b.consulta(
            "os.garantia_da_ordem.v1",
            &GarantiaDaOrdemServico { ordem_servico: os },
        )
    };
    let t = garantia(&b).totais;
    assert_eq!(t.pecas, Dinheiro::reais(90));
    assert_eq!(t.custos_extras, Dinheiro::reais(15));
    assert_eq!(t.a_recuperar, Dinheiro::reais(90));
    assert_eq!(t.custo_liquido(), Dinheiro::reais(105));

    let margem = |b: &Balcao| -> mod_os::MargemDaOrdemServico {
        let m: Option<mod_os::MargemDaOrdemServico> = b.consulta(
            "os.margem_da_ordem.v1",
            &mod_os::MargemDaOrdem { ordem_servico: os },
        );
        m.unwrap()
    };
    let m = margem(&b);
    assert_eq!(m.receita, Dinheiro::reais(200), "o faturamento não muda");
    assert_eq!(m.custo_garantia, Dinheiro::reais(90));
    assert_eq!(m.margem(), Dinheiro::reais(200 - 90 - 90 - 15));

    // O fornecedor aceita: crédito de R$ 90 → fica a receber dele e abate o custo.
    let responder = |devolucao: Id, resposta| -> Result<(), _> {
        b.cmd(
            "os.responder_devolucao.v1",
            &ResponderDevolucao {
                devolucao,
                resposta,
                observacao: String::new(),
            },
        )
    };
    responder(
        dev.devolucao,
        RespostaDoFornecedor::Aceita {
            forma: FormaRecuperacao::Credito,
            valor: Dinheiro::reais(90),
            local: None,
        },
    )
    .unwrap();
    assert_eq!(margem(&b).custo_garantia, Dinheiro::ZERO);
    let titulo = b
        .arm
        .leitor()
        .consultar(|c| {
            mod_financeiro::titulo_da_origem(c, b.empresa, "os_garantia", dev.devolucao)
                .map_err(|e| cardeal_storage::ErroArmazenamento::Sqlite(e.mensagem))
        })
        .unwrap()
        .expect("título a receber do fornecedor");
    assert_eq!(titulo.valor_original, Dinheiro::reais(90));
    assert!(
        responder(dev.devolucao, RespostaDoFornecedor::Recusada).is_err(),
        "já respondida"
    );

    // Engano: desfaz (o título é cancelado) e registra a recusa — a perda fica na OS.
    let () = b
        .cmd(
            "os.desfazer_resposta_da_devolucao.v1",
            &mod_os::DesfazerRespostaDaDevolucao {
                devolucao: dev.devolucao,
            },
        )
        .unwrap();
    assert_eq!(margem(&b).custo_garantia, Dinheiro::reais(90));
    responder(dev.devolucao, RespostaDoFornecedor::Recusada).unwrap();
    let ga = garantia(&b);
    assert_eq!(ga.totais.recusado, Dinheiro::reais(90));
    assert_eq!(
        ga.atendimentos[0].devolucoes[0].situacao,
        SituacaoDevolucao::Recusada
    );

    // Segunda peça: o fornecedor manda uma peça nova — volta ao estoque e abate o custo.
    let dev2 = devolver(90);
    assert!(
        responder(
            dev2.devolucao,
            RespostaDoFornecedor::Aceita {
                forma: FormaRecuperacao::PecaNova,
                valor: Dinheiro::reais(90),
                local: None,
            },
        )
        .is_err(),
        "peça nova precisa do local"
    );
    responder(
        dev2.devolucao,
        RespostaDoFornecedor::Aceita {
            forma: FormaRecuperacao::PecaNova,
            valor: Dinheiro::reais(90),
            local: Some(local),
        },
    )
    .unwrap();
    assert_eq!(margem(&b).custo_garantia, Dinheiro::ZERO);

    // A OS em garantia não desfatura.
    let r: Result<mod_os::OrdemServicoDesfaturada, _> = b.cmd(
        "os.desfaturar_ordem_servico.v1",
        &mod_os::DesfaturarOrdemServico { ordem_servico: os },
    );
    assert!(r.is_err());

    // Encerra renovando 30 dias; a lista deixa de mostrar "em garantia".
    let () = b
        .cmd(
            "os.encerrar_garantia.v1",
            &EncerrarGarantia {
                garantia: g.garantia,
                nova_garantia_dias: 30,
            },
        )
        .unwrap();
    let em: Vec<OrdemEmGarantia> = b.consulta("os.ordens_em_garantia.v1", &OrdensEmGarantia);
    assert!(em.is_empty());
    let ga = garantia(&b);
    assert_eq!(
        ga.atendimentos[0].garantia.nova_garantia_ate,
        Some(hoje.mais_dias(30))
    );
    assert!(ga.vence_em >= Some(hoje.mais_dias(30)));
    let troca_encerrada: Result<PecaTrocada, _> = b.cmd(
        "os.trocar_peca_na_garantia.v1",
        &TrocarPecaNaGarantia {
            garantia: g.garantia,
            produto,
            descricao: "Tela".into(),
            quantidade: Quantidade::unidades(1),
            local,
        },
    );
    assert!(
        troca_encerrada.is_err(),
        "atendimento encerrado não recebe troca"
    );

    // O Rendimento do mês desconta a garantia.
    let mes = cardeal_kernel::Periodo::novo(hoje.inicio_do_mes(), hoje.fim_do_mes());
    let r: mod_os::RendimentoDoPeriodo = b.consulta(
        "os.rendimento_das_ordens.v1",
        &mod_os::RendimentoDasOrdens { periodo: mes },
    );
    assert_eq!(r.ordens[0].custo_garantia, Dinheiro::ZERO);
    assert_eq!(r.ordens[0].custos_internos, Dinheiro::reais(15));
}
