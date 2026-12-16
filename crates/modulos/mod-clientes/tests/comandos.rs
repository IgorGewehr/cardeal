//! Os comandos de clientes atravessando o `Despachante` real contra SQLite: autorização,
//! transação e persistência — tudo junto.

#![allow(clippy::result_large_err)] // `ErroArmazenamento` carrega detalhes de propósito

use cardeal_auth::{AutorizacoesEfetivas, EmissaoSessao, Escopo, Papel as PapelAuth, Sessao};
use cardeal_kernel::{CodigoErro, Dinheiro, Id, Instante};
use cardeal_modkit::{Ambiente, Despachante, Modulo, PedidoAtivacao, RegistroModulos};
use cardeal_storage::{Armazenamento, ConfigArmazenamento, ContextoEscrita, ErroArmazenamento};
use mod_clientes::{
    AdicionarContato, AdicionarEndereco, AdicionarPapel, ContatoFoiAdicionado, CriarPessoa,
    DefinirLimiteCredito, DesativarPessoa, DetalhePessoa, EditarPessoa, EnderecoFoiAdicionado,
    ItemPessoa, LimiteCreditoDefinido, ModuloClientes, Papel, PapelFoiAdicionado, PessoaCadastrada,
    PessoaDesativada, PessoaDetalhada, PessoaEditada, PessoaReativada, PessoasPorPapel,
    ReativarPessoa, TipoContato, TipoDocumento, TipoEndereco, TipoPessoa, MANIFESTO,
};
use tempfile::TempDir;

fn base() -> (TempDir, Armazenamento, Id) {
    let dir = tempfile::tempdir().unwrap();
    let arm =
        Armazenamento::abrir(ConfigArmazenamento::arquivo(dir.path().join("cardeal.db"))).unwrap();
    arm.migrar(&[ModuloClientes.migracoes()]).unwrap();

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
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .unwrap();

    (dir, arm, empresa)
}

fn ambiente(empresa: Id) -> Ambiente {
    let mut rm = RegistroModulos::novo();
    rm.registrar(&MANIFESTO).unwrap();
    let efetivo = rm
        .resolver(&PedidoAtivacao::nova().com_modulo("clientes"))
        .unwrap();
    Ambiente::novo(empresa, efetivo)
}

fn sessao(empresa: Id, permissoes: &[&str]) -> Sessao {
    let mut papel = PapelAuth::novo(empresa, "Testador");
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

fn carga(v: &impl serde::Serialize) -> Vec<u8> {
    postcard::to_stdvec(v).unwrap()
}

fn conta_pessoas(arm: &Armazenamento, empresa: Id) -> i64 {
    arm.leitor()
        .consultar(|c| {
            c.query_row(
                "SELECT COUNT(*) FROM clientes_pessoa WHERE empresa = ?1",
                [empresa.em_bytes().as_slice()],
                |r| r.get(0),
            )
            .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
        })
        .unwrap()
}

fn criar_pessoa(d: &Despachante, arm: &Armazenamento, empresa: Id, s: &Sessao) -> Id {
    let cmd = CriarPessoa {
        tipo: TipoPessoa::Juridica,
        nome: "Mercado Bom Preço LTDA".to_string(),
        nome_fantasia: Some("Mercado Bom Preço".to_string()),
        papel_inicial: Papel::Cliente,
        documento_tipo: Some(TipoDocumento::Cnpj),
        documento_numero: Some("11.222.333/0001-81".to_string()),
        data_nascimento: None,
        endereco: None,
        contato: None,
    };
    let saida = d
        .executar_comando(
            "clientes.criar_pessoa.v1",
            &carga(&cmd),
            s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    postcard::from_bytes::<PessoaCadastrada>(&saida)
        .unwrap()
        .pessoa
}

#[test]
fn criar_pessoa_grava_o_cadastro_e_o_documento() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(empresa, &["clientes.pessoa.criar"]);

    let pessoa = criar_pessoa(&d, &arm, empresa, &s);
    assert_ne!(pessoa, Id::NULO);
    assert_eq!(conta_pessoas(&arm, empresa), 1);
}

#[test]
fn criar_pessoa_com_documento_repetido_e_recusado() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(empresa, &["clientes.pessoa.criar"]);
    criar_pessoa(&d, &arm, empresa, &s);

    let cmd = CriarPessoa {
        tipo: TipoPessoa::Juridica,
        nome: "Outra Razão Social LTDA".to_string(),
        nome_fantasia: None,
        papel_inicial: Papel::Fornecedor,
        documento_tipo: Some(TipoDocumento::Cnpj),
        documento_numero: Some("11222333000181".to_string()),
        data_nascimento: None,
        endereco: None,
        contato: None,
    };
    let erro = d
        .executar_comando(
            "clientes.criar_pessoa.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::DUPLICADO);
    assert_eq!(conta_pessoas(&arm, empresa), 1);
}

#[test]
fn criar_pessoa_sem_documento_e_aceito() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(empresa, &["clientes.pessoa.criar"]);

    let cmd = CriarPessoa {
        tipo: TipoPessoa::Fisica,
        nome: "Cliente de Balcão".to_string(),
        nome_fantasia: None,
        papel_inicial: Papel::Cliente,
        documento_tipo: None,
        documento_numero: None,
        data_nascimento: None,
        endereco: None,
        contato: None,
    };
    // Duas vezes sem documento — nenhuma checagem de duplicidade dispara.
    for _ in 0..2 {
        d.executar_comando(
            "clientes.criar_pessoa.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    }
    assert_eq!(conta_pessoas(&arm, empresa), 2);
}

#[test]
fn sem_permissao_criar_pessoa_e_recusado() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(empresa, &["clientes.pessoa.ver"]);

    let cmd = CriarPessoa {
        tipo: TipoPessoa::Fisica,
        nome: "João Silva".to_string(),
        nome_fantasia: None,
        papel_inicial: Papel::Cliente,
        documento_tipo: Some(TipoDocumento::Cpf),
        documento_numero: Some("52998224725".to_string()),
        data_nascimento: None,
        endereco: None,
        contato: None,
    };
    let erro = d
        .executar_comando(
            "clientes.criar_pessoa.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::SEM_PERMISSAO);
    assert_eq!(conta_pessoas(&arm, empresa), 0);
}

#[test]
fn editar_pessoa_atualiza_o_nome() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(
        empresa,
        &["clientes.pessoa.criar", "clientes.pessoa.editar"],
    );
    let pessoa = criar_pessoa(&d, &arm, empresa, &s);

    let cmd = EditarPessoa {
        pessoa,
        nome: Some("Mercado Bom Preço Comércio LTDA".to_string()),
        nome_fantasia: None,
        observacao: Some("cliente desde 2020".to_string()),
        data_nascimento: None,
    };
    let saida = d
        .executar_comando(
            "clientes.editar_pessoa.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let editada: PessoaEditada = postcard::from_bytes(&saida).unwrap();
    assert_eq!(editada.pessoa, pessoa);
}

#[test]
fn desativar_pessoa_some_da_busca_padrao_e_reativar_devolve() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(
        empresa,
        &[
            "clientes.pessoa.criar",
            "clientes.pessoa.editar",
            "clientes.pessoa.ver",
        ],
    );
    let pessoa = criar_pessoa(&d, &arm, empresa, &s);

    let saida = d
        .executar_comando(
            "clientes.desativar_pessoa.v1",
            &carga(&DesativarPessoa { pessoa }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let desativada: PessoaDesativada = postcard::from_bytes(&saida).unwrap();
    assert_eq!(desativada.pessoa, pessoa);

    let saida = d
        .executar_consulta(
            "clientes.pessoas_por_papel.v1",
            &carga(&PessoasPorPapel {
                papel: Papel::Cliente,
                busca: None,
            }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let itens: Vec<ItemPessoa> = postcard::from_bytes(&saida).unwrap();
    assert!(
        itens.is_empty(),
        "pessoa desativada não deveria aparecer na busca padrão"
    );

    let saida = d
        .executar_comando(
            "clientes.reativar_pessoa.v1",
            &carga(&ReativarPessoa { pessoa }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let reativada: PessoaReativada = postcard::from_bytes(&saida).unwrap();
    assert_eq!(reativada.pessoa, pessoa);

    let saida = d
        .executar_consulta(
            "clientes.pessoas_por_papel.v1",
            &carga(&PessoasPorPapel {
                papel: Papel::Cliente,
                busca: None,
            }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let itens: Vec<ItemPessoa> = postcard::from_bytes(&saida).unwrap();
    assert_eq!(
        itens.len(),
        1,
        "pessoa reativada devia voltar pra busca padrão"
    );
}

#[test]
fn adicionar_papel_coexiste_e_recusa_duplicata() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(
        empresa,
        &["clientes.pessoa.criar", "clientes.papel.gerenciar"],
    );
    let pessoa = criar_pessoa(&d, &arm, empresa, &s);

    let cmd = AdicionarPapel {
        pessoa,
        papel: Papel::Fornecedor,
    };
    let saida = d
        .executar_comando(
            "clientes.adicionar_papel.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let resultado: PapelFoiAdicionado = postcard::from_bytes(&saida).unwrap();
    assert_eq!(resultado.papel, Papel::Fornecedor);

    let erro = d
        .executar_comando(
            "clientes.adicionar_papel.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::DUPLICADO);
}

#[test]
fn a_mesma_pessoa_pode_ser_fornecedor_e_banco() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(
        empresa,
        &[
            "clientes.pessoa.criar",
            "clientes.pessoa.ver",
            "clientes.papel.gerenciar",
        ],
    );
    let pessoa = criar_pessoa(&d, &arm, empresa, &s);
    for papel in [Papel::Fornecedor, Papel::Banco] {
        d.executar_comando(
            "clientes.adicionar_papel.v1",
            &carga(&AdicionarPapel { pessoa, papel }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    }
    let ids = |papel| -> Vec<_> {
        let saida = d
            .executar_consulta(
                "clientes.pessoas_por_papel.v1",
                &carga(&PessoasPorPapel { papel, busca: None }),
                &s,
                &ambiente(empresa),
                arm.leitor(),
            )
            .unwrap();
        let itens: Vec<ItemPessoa> = postcard::from_bytes(&saida).unwrap();
        itens.into_iter().map(|i| i.pessoa).collect()
    };
    assert!(ids(Papel::Banco).contains(&pessoa));
    assert!(ids(Papel::Fornecedor).contains(&pessoa));
}

#[test]
fn definir_limite_credito_cria_e_depois_ajusta() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(
        empresa,
        &["clientes.pessoa.criar", "clientes.credito.definir_limite"],
    );
    let pessoa = criar_pessoa(&d, &arm, empresa, &s);

    let cmd = DefinirLimiteCredito {
        pessoa,
        limite: Dinheiro::reais(5000),
    };
    let saida = d
        .executar_comando(
            "clientes.definir_limite_credito.v1",
            &carga(&cmd),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let definido: LimiteCreditoDefinido = postcard::from_bytes(&saida).unwrap();
    assert_eq!(definido.limite, Dinheiro::reais(5000));

    let cmd2 = DefinirLimiteCredito {
        pessoa,
        limite: Dinheiro::reais(8000),
    };
    let saida = d
        .executar_comando(
            "clientes.definir_limite_credito.v1",
            &carga(&cmd2),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap();
    let definido: LimiteCreditoDefinido = postcard::from_bytes(&saida).unwrap();
    assert_eq!(definido.limite, Dinheiro::reais(8000));
}

#[test]
fn pessoas_por_papel_lista_e_filtra_por_busca() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(empresa, &["clientes.pessoa.criar", "clientes.pessoa.ver"]);
    let pessoa = criar_pessoa(&d, &arm, empresa, &s);

    let saida = d
        .executar_consulta(
            "clientes.pessoas_por_papel.v1",
            &carga(&PessoasPorPapel {
                papel: Papel::Cliente,
                busca: None,
            }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let itens: Vec<ItemPessoa> = postcard::from_bytes(&saida).unwrap();
    assert_eq!(itens.len(), 1);
    assert_eq!(itens[0].pessoa, pessoa);
    assert_eq!(itens[0].documento.as_deref(), Some("11222333000181"));

    let saida = d
        .executar_consulta(
            "clientes.pessoas_por_papel.v1",
            &carga(&PessoasPorPapel {
                papel: Papel::Cliente,
                busca: Some("não existe ninguém assim".to_string()),
            }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let vazio: Vec<ItemPessoa> = postcard::from_bytes(&saida).unwrap();
    assert!(vazio.is_empty());

    let saida = d
        .executar_consulta(
            "clientes.pessoas_por_papel.v1",
            &carga(&PessoasPorPapel {
                papel: Papel::Fornecedor,
                busca: None,
            }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let sem_papel: Vec<ItemPessoa> = postcard::from_bytes(&saida).unwrap();
    assert!(sem_papel.is_empty());
}

#[test]
fn detalhe_pessoa_traz_documentos_e_none_para_inexistente() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(empresa, &["clientes.pessoa.criar", "clientes.pessoa.ver"]);
    let pessoa = criar_pessoa(&d, &arm, empresa, &s);

    let saida = d
        .executar_consulta(
            "clientes.detalhe_pessoa.v1",
            &carga(&DetalhePessoa { pessoa }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let detalhe: Option<PessoaDetalhada> = postcard::from_bytes(&saida).unwrap();
    let detalhe = detalhe.unwrap();
    assert_eq!(detalhe.pessoa.id, pessoa);
    assert_eq!(detalhe.documentos.len(), 1);
    assert!(detalhe.limite_credito.is_none());

    let saida = d
        .executar_consulta(
            "clientes.detalhe_pessoa.v1",
            &carga(&DetalhePessoa { pessoa: Id::novo() }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let nenhuma: Option<PessoaDetalhada> = postcard::from_bytes(&saida).unwrap();
    assert!(nenhuma.is_none());
}

#[test]
fn adicionar_contato_e_endereco_aparecem_na_ficha() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(
        empresa,
        &[
            "clientes.pessoa.criar",
            "clientes.pessoa.editar",
            "clientes.pessoa.ver",
        ],
    );
    let pessoa = criar_pessoa(&d, &arm, empresa, &s);

    let celular: ContatoFoiAdicionado = postcard::from_bytes(
        &d.executar_comando(
            "clientes.adicionar_contato.v1",
            &carga(&AdicionarContato {
                pessoa,
                tipo: TipoContato::Celular,
                valor: "(31) 98888-7777".to_string(),
                principal: true,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_ne!(celular.contato, Id::NULO);

    let endereco: EnderecoFoiAdicionado = postcard::from_bytes(
        &d.executar_comando(
            "clientes.adicionar_endereco.v1",
            &carga(&AdicionarEndereco {
                pessoa,
                tipo: TipoEndereco::Comercial,
                logradouro: "Rua das Flores".to_string(),
                numero: "123".to_string(),
                complemento: None,
                bairro: "Centro".to_string(),
                cidade: "Belo Horizonte".to_string(),
                uf: "MG".to_string(),
                cep: "30110-010".to_string(),
                principal: true,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_ne!(endereco.endereco, Id::NULO);

    let saida = d
        .executar_consulta(
            "clientes.detalhe_pessoa.v1",
            &carga(&DetalhePessoa { pessoa }),
            &s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    let detalhe: PessoaDetalhada = postcard::from_bytes::<Option<PessoaDetalhada>>(&saida)
        .unwrap()
        .unwrap();
    assert_eq!(detalhe.contatos.len(), 1);
    assert_eq!(detalhe.contatos[0].valor, "31988887777");
    assert!(detalhe.contatos[0].principal);
    assert_eq!(detalhe.enderecos.len(), 1);
    assert_eq!(detalhe.enderecos[0].cidade, "Belo Horizonte");

    // Formato inválido é recusado.
    let erro = d
        .executar_comando(
            "clientes.adicionar_contato.v1",
            &carga(&AdicionarContato {
                pessoa,
                tipo: TipoContato::Email,
                valor: "nao-e-email".to_string(),
                principal: false,
            }),
            &s,
            &ambiente(empresa),
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::ENTRADA_INVALIDA);
}

#[test]
fn busca_acha_pelo_telefone_e_o_catalogo_nao_para_em_200() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(empresa, &["clientes.pessoa.criar", "clientes.pessoa.ver"]);
    let criar = |nome: String, tel: Option<&str>| {
        let _: PessoaCadastrada = postcard::from_bytes(
            &d.executar_comando(
                "clientes.criar_pessoa.v1",
                &carga(&CriarPessoa {
                    tipo: TipoPessoa::Fisica,
                    nome,
                    nome_fantasia: None,
                    papel_inicial: Papel::Cliente,
                    documento_tipo: None,
                    documento_numero: None,
                    data_nascimento: None,
                    endereco: None,
                    contato: tel.map(|t| mod_clientes::ContatoInicial {
                        tipo: mod_clientes::TipoContato::Whatsapp,
                        valor: t.to_owned(),
                    }),
                }),
                &s,
                &ambiente(empresa),
                arm.escritor(),
            )
            .unwrap(),
        )
        .unwrap();
    };
    criar("Maria Souza".to_owned(), Some("(31) 98888-7777"));
    for i in 0..205 {
        criar(format!("Cliente {i:03}"), None);
    }
    let buscar = |busca: Option<&str>| -> Vec<ItemPessoa> {
        postcard::from_bytes(
            &d.executar_consulta(
                "clientes.pessoas_por_papel.v1",
                &carga(&PessoasPorPapel {
                    papel: Papel::Cliente,
                    busca: busca.map(str::to_owned),
                }),
                &s,
                &ambiente(empresa),
                arm.leitor(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    // Pelos dígitos do telefone, com ou sem máscara.
    for termo in ["98888 7777", "988887777", "8888-77"] {
        let achados = buscar(Some(termo));
        assert_eq!(achados.len(), 1, "{termo}");
        assert_eq!(achados[0].nome, "Maria Souza");
    }
    // O catálogo inteiro, sem o teto de 200.
    assert_eq!(buscar(None).len(), 206);
}

fn cliente_chamado(d: &Despachante, arm: &Armazenamento, empresa: Id, s: &Sessao, nome: &str) {
    let cmd = CriarPessoa {
        tipo: TipoPessoa::Fisica,
        nome: nome.to_string(),
        nome_fantasia: None,
        papel_inicial: Papel::Cliente,
        documento_tipo: None,
        documento_numero: None,
        data_nascimento: None,
        endereco: None,
        contato: None,
    };
    d.executar_comando(
        "clientes.criar_pessoa.v1",
        &carga(&cmd),
        s,
        &ambiente(empresa),
        arm.escritor(),
    )
    .unwrap();
}

fn pagina(
    d: &Despachante,
    arm: &Armazenamento,
    empresa: Id,
    s: &Sessao,
    busca: Option<&str>,
    pedido: cardeal_modkit::PedidoPagina,
) -> cardeal_modkit::Pagina<ItemPessoa> {
    let q = mod_clientes::ListarPessoas {
        papel: Papel::Cliente,
        busca: busca.map(Into::into),
        pagina: pedido,
    };
    let saida = d
        .executar_consulta(
            "clientes.pessoas.v2",
            &carga(&q),
            s,
            &ambiente(empresa),
            arm.leitor(),
        )
        .unwrap();
    postcard::from_bytes(&saida).unwrap()
}

#[test]
fn listagem_paginada_entrega_todos_em_ordem_sem_repetir_nem_pular() {
    use cardeal_modkit::PedidoPagina;
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(empresa, &["clientes.pessoa.criar", "clientes.pessoa.ver"]);
    for i in 0..130 {
        // Nomes repetidos de propósito: o desempate pelo id tem de funcionar.
        cliente_chamado(&d, &arm, empresa, &s, &format!("Cliente {:03}", i / 2));
    }

    let p1 = pagina(&d, &arm, empresa, &s, None, PedidoPagina::primeira(50));
    assert_eq!(p1.total, Some(130));
    assert_eq!(p1.itens.len(), 50);

    // Entre a página 1 e a 2, alguém cadastra um cliente que cai *antes* do cursor: com
    // OFFSET ele empurraria tudo e repetiria uma linha; com cursor, nada muda.
    cliente_chamado(&d, &arm, empresa, &s, "AAA Recém-chegado");

    let mut todos = p1.itens.clone();
    let mut proximo = p1.proximo.clone();
    let mut paginas = 1;
    while let Some(c) = proximo {
        let p = pagina(
            &d,
            &arm,
            empresa,
            &s,
            None,
            PedidoPagina {
                apos: Some(c),
                limite: 50,
            },
        );
        assert!(p.total.is_none(), "total só na primeira página");
        todos.extend(p.itens);
        proximo = p.proximo;
        paginas += 1;
    }
    assert_eq!(paginas, 3);
    assert_eq!(todos.len(), 130, "sem perder nem repetir");
    let ids: std::collections::HashSet<_> = todos.iter().map(|p| p.pessoa).collect();
    assert_eq!(ids.len(), 130);
    assert!(
        todos.windows(2).all(|w| w[0].nome <= w[1].nome),
        "em ordem de nome"
    );
}

#[test]
fn listagem_paginada_busca_no_servidor_e_teto_por_pagina() {
    use cardeal_modkit::PedidoPagina;
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(empresa, &["clientes.pessoa.criar", "clientes.pessoa.ver"]);
    for i in 0..30 {
        cliente_chamado(&d, &arm, empresa, &s, &format!("Silva {i:02}"));
        cliente_chamado(&d, &arm, empresa, &s, &format!("Souza {i:02}"));
    }
    let p = pagina(
        &d,
        &arm,
        empresa,
        &s,
        Some("silva"),
        PedidoPagina::primeira(20),
    );
    assert_eq!(p.total, Some(30));
    assert!(p.itens.iter().all(|x| x.nome.starts_with("Silva")));
    let tudo = pagina(
        &d,
        &arm,
        empresa,
        &s,
        None,
        PedidoPagina::primeira(u16::MAX),
    );
    assert_eq!(tudo.itens.len(), 60, "abaixo do teto vem tudo numa página");
    assert!(tudo.proximo.is_none());
}

#[test]
fn importar_pessoas_cria_com_contatos_endereco_e_limite_e_nao_duplica() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(
        empresa,
        &[
            "clientes.pessoa.criar",
            "clientes.pessoa.ver",
            "clientes.credito.definir_limite",
        ],
    );
    let amb = ambiente(empresa);
    let csv = "Nome;CPF/CNPJ;Celular;E-mail;Rua;Número;Bairro;Cidade;UF;CEP;Limite de crédito;Papel\n\
               Ana Lima;529.982.247-25;(51) 99999-0000;ana@exemplo.com;Rua A;10;Centro;Porto Alegre;RS;90010-000;800,00;\n\
               Distribuidora Sul Ltda;11.222.333/0001-81;;;;;;;;;;Fornecedor\n\
               Bruno Sem Documento;;;;;;;;;;;\n";

    let previa: mod_clientes::importacao::PreviaImportacaoClientes = postcard::from_bytes(
        &d.executar_consulta(
            "clientes.previa_importacao_pessoas.v1",
            &carga(&mod_clientes::PreviaDaImportacaoDePessoas { texto: csv.into() }),
            &s,
            &amb,
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        (previa.novos, previa.fornecedores, previa.com_limite),
        (3, 1, 1)
    );
    assert_eq!(conta_pessoas(&arm, empresa), 0, "a prévia não grava");

    let feito: mod_clientes::PessoasImportadas = postcard::from_bytes(
        &d.executar_comando(
            "clientes.importar_pessoas.v1",
            &carga(&mod_clientes::ImportarPessoas { texto: csv.into() }),
            &s,
            &amb,
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!((feito.criadas, feito.ja_existiam), (3, 0));
    assert_eq!(conta_pessoas(&arm, empresa), 3);
    let contar = |sql: &str| -> i64 {
        arm.leitor()
            .consultar(|c| {
                c.query_row(sql, [], |r| r.get(0))
                    .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            })
            .unwrap()
    };
    assert_eq!(contar("SELECT COUNT(*) FROM clientes_contato"), 2);
    assert_eq!(contar("SELECT COUNT(*) FROM clientes_endereco"), 1);
    assert_eq!(contar("SELECT COUNT(*) FROM clientes_limite_credito"), 1);
    assert_eq!(
        contar("SELECT COUNT(*) FROM clientes_papel WHERE papel = 'Fornecedor'"),
        1
    );

    // De novo: nada a criar.
    let de_novo: mod_clientes::PessoasImportadas = postcard::from_bytes(
        &d.executar_comando(
            "clientes.importar_pessoas.v1",
            &carga(&mod_clientes::ImportarPessoas { texto: csv.into() }),
            &s,
            &amb,
            arm.escritor(),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!((de_novo.criadas, de_novo.ja_existiam), (0, 3));

    // Uma linha com erro recusa o arquivo inteiro.
    let erro = d
        .executar_comando(
            "clientes.importar_pessoas.v1",
            &carga(&mod_clientes::ImportarPessoas {
                texto: "Nome;CPF\nCarla;390.533.447-05\nDani;123\n".into(),
            }),
            &s,
            &amb,
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::REGRA_VIOLADA);
    assert!(erro.mensagem.contains("linha 3"), "{}", erro.mensagem);
    assert_eq!(conta_pessoas(&arm, empresa), 3);

    // Limite sem a permissão de definir limite: recusado.
    let sem_limite = sessao(empresa, &["clientes.pessoa.criar"]);
    let erro = d
        .executar_comando(
            "clientes.importar_pessoas.v1",
            &carga(&mod_clientes::ImportarPessoas {
                texto: "Nome;Limite\nEva;100\n".into(),
            }),
            &sem_limite,
            &amb,
            arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::SEM_PERMISSAO);
}

#[test]
fn tirar_de_um_grupo_tira_da_lista_e_o_ultimo_grupo_fica() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(
        empresa,
        &[
            "clientes.pessoa.criar",
            "clientes.pessoa.ver",
            "clientes.papel.gerenciar",
        ],
    );
    let pessoa = criar_pessoa(&d, &arm, empresa, &s);
    let amb = ambiente(empresa);
    let papel = Papel::Fornecedor;
    d.executar_comando(
        "clientes.adicionar_papel.v1",
        &carga(&AdicionarPapel { pessoa, papel }),
        &s,
        &amb,
        arm.escritor(),
    )
    .unwrap();
    let remover = |papel| {
        d.executar_comando(
            "clientes.remover_papel.v1",
            &carga(&mod_clientes::RemoverPapel { pessoa, papel }),
            &s,
            &amb,
            arm.escritor(),
        )
    };
    remover(Papel::Fornecedor).unwrap();
    let saida = d
        .executar_consulta(
            "clientes.pessoas_por_papel.v1",
            &carga(&PessoasPorPapel { papel, busca: None }),
            &s,
            &amb,
            arm.leitor(),
        )
        .unwrap();
    let itens: Vec<ItemPessoa> = postcard::from_bytes(&saida).unwrap();
    assert!(itens.is_empty());
    remover(Papel::Fornecedor).expect("repetir não é erro");

    let detalhe: Option<PessoaDetalhada> = postcard::from_bytes(
        &d.executar_consulta(
            "clientes.detalhe_pessoa.v1",
            &carga(&DetalhePessoa { pessoa }),
            &s,
            &amb,
            arm.leitor(),
        )
        .unwrap(),
    )
    .unwrap();
    let ultimo = detalhe
        .unwrap()
        .pessoa
        .papeis
        .into_iter()
        .find(|p| p.ativo)
        .unwrap();
    assert_eq!(
        remover(ultimo.papel).unwrap_err().codigo,
        CodigoErro::VALOR_INVALIDO
    );
}

#[test]
fn documento_e_inscricao_estadual_entram_depois_do_cadastro() {
    let (_dir, arm, empresa) = base();
    let d = Despachante::construir(&[&ModuloClientes]).unwrap();
    let s = sessao(
        empresa,
        &[
            "clientes.pessoa.criar",
            "clientes.pessoa.ver",
            "clientes.pessoa.editar",
        ],
    );
    let amb = ambiente(empresa);
    let nova = |nome: &str| -> Id {
        let saida = d
            .executar_comando(
                "clientes.criar_pessoa.v1",
                &carga(&CriarPessoa {
                    tipo: TipoPessoa::Juridica,
                    nome: nome.to_owned(),
                    nome_fantasia: None,
                    papel_inicial: Papel::Cliente,
                    documento_tipo: None,
                    documento_numero: None,
                    data_nascimento: None,
                    endereco: None,
                    contato: None,
                }),
                &s,
                &amb,
                arm.escritor(),
            )
            .unwrap();
        postcard::from_bytes::<PessoaCadastrada>(&saida)
            .unwrap()
            .pessoa
    };
    let (a, b) = (nova("Alfa LTDA"), nova("Beta LTDA"));
    let definir = |pessoa, tipo, numero: &str| {
        d.executar_comando(
            "clientes.definir_documento.v1",
            &carga(&mod_clientes::DefinirDocumento {
                pessoa,
                tipo,
                numero: numero.to_owned(),
            }),
            &s,
            &amb,
            arm.escritor(),
        )
    };
    let numeros = |pessoa| -> Vec<(TipoDocumento, String)> {
        let saida = d
            .executar_consulta(
                "clientes.detalhe_pessoa.v1",
                &carga(&DetalhePessoa { pessoa }),
                &s,
                &amb,
                arm.leitor(),
            )
            .unwrap();
        let p: Option<PessoaDetalhada> = postcard::from_bytes(&saida).unwrap();
        p.unwrap()
            .documentos
            .into_iter()
            .map(|x| (x.tipo, x.numero))
            .collect()
    };

    definir(a, TipoDocumento::Cnpj, "11.222.333/0001-81").unwrap();
    definir(a, TipoDocumento::Cnpj, "11222333000181").expect("salvar de novo o mesmo");
    assert_eq!(
        numeros(a),
        [(TipoDocumento::Cnpj, "11222333000181".to_owned())]
    );
    assert!(
        definir(a, TipoDocumento::Cnpj, "11222333000182").is_err(),
        "dígito errado"
    );
    assert_eq!(
        definir(b, TipoDocumento::Cnpj, "11222333000181")
            .unwrap_err()
            .codigo,
        CodigoErro::DUPLICADO
    );

    definir(a, TipoDocumento::Ie, "isento").unwrap();
    definir(b, TipoDocumento::Ie, "ISENTO").expect("duas empresas podem ser isentas");
    definir(b, TipoDocumento::Ie, "255.123.456").unwrap();
    assert_eq!(numeros(b), [(TipoDocumento::Ie, "255123456".to_owned())]);
    definir(b, TipoDocumento::Ie, "").unwrap();
    assert!(numeros(b).is_empty());
}
