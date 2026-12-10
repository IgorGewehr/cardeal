//! O plano de contas: modelos por segmento, contas novas e categorias que lançam em conta própria.

#![allow(clippy::result_large_err)]

use cardeal_auth::{AutorizacoesEfetivas, EmissaoSessao, Escopo, Papel, Sessao};
use cardeal_kernel::{CodigoErro, Data, Dinheiro, Fuso, Id, Instante, Periodo};
use cardeal_ledger::semear_plano_padrao;
use cardeal_ledger::ModeloDePlano;
use cardeal_modkit::{Ambiente, Despachante, Modulo, PedidoAtivacao, RegistroModulos};
use cardeal_storage::{Armazenamento, ConfigArmazenamento, ContextoEscrita, ErroArmazenamento};
use mod_financeiro::dre::Dre;
use mod_financeiro::{
    AplicarModeloDePlano, CategoriasPorConta, CriarCategoriasSugeridas, CriarContaDoPlano,
    DreDoPeriodo, LancarTituloAPagar, ModeloAplicado, ModuloFinanceiro, NoPlano, PlanoDeContas,
    VincularCategoriaAConta, MANIFESTO,
};
use serde::de::DeserializeOwned;
use serde::Serialize;
use tempfile::TempDir;

struct Cena {
    _dir: TempDir,
    arm: Armazenamento,
    empresa: Id,
    d: Despachante,
}

fn cena() -> Cena {
    let dir = tempfile::tempdir().unwrap();
    let arm =
        Armazenamento::abrir(ConfigArmazenamento::arquivo(dir.path().join("cardeal.db"))).unwrap();
    arm.migrar(&[
        cardeal_ledger::migracoes::conjunto(),
        ModuloFinanceiro.migracoes(),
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
    Cena {
        _dir: dir,
        arm,
        empresa,
        d: Despachante::construir(&[&ModuloFinanceiro]).unwrap(),
    }
}

impl Cena {
    fn sessao(&self, usuario: Id, permissoes: &[&str]) -> Sessao {
        let mut papel = Papel::novo(self.empresa, "Teste");
        for p in permissoes {
            papel = papel.com_permissao(*p);
        }
        Sessao::abrir(EmissaoSessao::padrao(
            usuario,
            Id::novo(),
            Escopo::empresa_inteira(self.empresa),
            AutorizacoesEfetivas::consolidar([&papel]),
            Instante::EPOCA,
        ))
    }

    fn ambiente(&self) -> Ambiente {
        let mut rm = RegistroModulos::novo();
        rm.registrar(&MANIFESTO).unwrap();
        let efetivo = rm
            .resolver(&PedidoAtivacao::nova().com_modulo("financeiro"))
            .unwrap();
        Ambiente::novo(self.empresa, efetivo)
    }

    fn cmd<T: DeserializeOwned>(&self, s: &Sessao, nome: &str, c: &impl Serialize) -> T {
        let saida = self
            .d
            .executar_comando(
                nome,
                &postcard::to_stdvec(c).unwrap(),
                s,
                &self.ambiente(),
                self.arm.escritor(),
            )
            .unwrap();
        postcard::from_bytes(&saida).unwrap()
    }

    fn consulta<T: DeserializeOwned>(&self, s: &Sessao, nome: &str, c: &impl Serialize) -> T {
        let saida = self
            .d
            .executar_consulta(
                nome,
                &postcard::to_stdvec(c).unwrap(),
                s,
                &self.ambiente(),
                self.arm.leitor(),
            )
            .unwrap();
        postcard::from_bytes(&saida).unwrap()
    }
}

fn hoje() -> Data {
    Data::hoje(Fuso::BRASILIA)
}

const PERMS: &[&str] = &[
    "financeiro.plano.ver",
    "financeiro.plano.editar",
    "financeiro.categoria.criar",
    "financeiro.categoria.ver",
    "financeiro.pagar.criar",
    "financeiro.dre.ver",
];

fn plano(c: &Cena, s: &Sessao) -> Vec<NoPlano> {
    c.consulta(s, "financeiro.plano_de_contas.v1", &PlanoDeContas)
}

fn por_codigo<'a>(p: &'a [NoPlano], codigo: &str) -> &'a NoPlano {
    p.iter()
        .find(|n| n.codigo == codigo)
        .unwrap_or_else(|| panic!("conta {codigo}"))
}

#[test]
fn plano_base_vem_pronto_em_ordem_de_codigo() {
    let c = cena();
    let s = c.sessao(Id::novo(), PERMS);
    let p = plano(&c, &s);
    let codigos: Vec<&str> = p.iter().map(|n| n.codigo.as_str()).collect();
    assert!(codigos.len() > 40, "o plano padrão já vem semeado");
    let pos = |cod: &str| codigos.iter().position(|c| *c == cod).unwrap();
    assert!(pos("1") < pos("1.1") && pos("1.1") < pos("1.1.01") && pos("1.1.01") < pos("1.2"));
    assert!(pos("5.3") < pos("5.10"), "ordem numérica, não alfabética");
    assert!(por_codigo(&p, "5.1").papel.as_deref() == Some("Cmv"));
    assert!(por_codigo(&p, "5").sintetica);
}

#[test]
fn modelo_acrescenta_contas_uma_vez_so_e_liga_as_categorias_de_mesmo_nome() {
    let c = cena();
    let s = c.sessao(Id::novo(), PERMS);
    let _: u32 = c.cmd(
        &s,
        "financeiro.criar_categorias_sugeridas.v1",
        &CriarCategoriasSugeridas,
    );
    let antes: Vec<(Id, Id)> = c.consulta(
        &s,
        "financeiro.categorias_por_conta.v1",
        &CategoriasPorConta,
    );
    // A única de mesmo nome no plano base é "Outras receitas": já lança na conta certa.
    assert_eq!(antes.len(), 1);

    let r: ModeloAplicado = c.cmd(
        &s,
        "financeiro.aplicar_modelo_de_plano.v1",
        &AplicarModeloDePlano {
            modelo: ModeloDePlano::AssistenciaTecnica,
        },
    );
    assert!(r.criadas.contains(&"5.20".to_owned()) && r.criadas.contains(&"4.22".to_owned()));
    assert!(
        r.categorias_vinculadas >= 10,
        "aluguel, energia, pró-labore…: {}",
        r.categorias_vinculadas
    );
    let p = plano(&c, &s);
    assert_eq!(por_codigo(&p, "5.20").nome, "Aluguel");
    assert_eq!(
        por_codigo(&p, "4.22").papel.as_deref(),
        Some("ReceitaServicos")
    );

    // Idempotente: a segunda vez não cria nada.
    let r2: ModeloAplicado = c.cmd(
        &s,
        "financeiro.aplicar_modelo_de_plano.v1",
        &AplicarModeloDePlano {
            modelo: ModeloDePlano::AssistenciaTecnica,
        },
    );
    assert!(r2.criadas.is_empty());
    // Outro modelo soma só o que lhe é próprio.
    let r3: ModeloAplicado = c.cmd(
        &s,
        "financeiro.aplicar_modelo_de_plano.v1",
        &AplicarModeloDePlano {
            modelo: ModeloDePlano::Comercio,
        },
    );
    assert!(!r3.criadas.contains(&"5.20".to_owned()));
}

#[test]
fn despesa_com_categoria_vinculada_cai_na_conta_propria_e_aparece_na_dre() {
    let c = cena();
    let s = c.sessao(Id::novo(), PERMS);
    let _: u32 = c.cmd(
        &s,
        "financeiro.criar_categorias_sugeridas.v1",
        &CriarCategoriasSugeridas,
    );
    let _: ModeloAplicado = c.cmd(
        &s,
        "financeiro.aplicar_modelo_de_plano.v1",
        &AplicarModeloDePlano {
            modelo: ModeloDePlano::Comercio,
        },
    );
    let categorias: Vec<mod_financeiro::CategoriaFinanceira> =
        c.consulta(&s, "financeiro.categorias.v1", &mod_financeiro::Categorias);
    let aluguel = categorias.iter().find(|x| x.nome == "Aluguel").unwrap().id;

    let h = hoje();
    let _: mod_financeiro::TituloAPagarLancado = c.cmd(
        &s,
        "financeiro.lancar_titulo_a_pagar.v1",
        &LancarTituloAPagar {
            fornecedor: None,
            valor_total: Dinheiro::reais(1_500),
            emissao: h,
            parcelas: 1,
            primeiro_vencimento: h,
            intervalo_dias: 0,
            observacao: None,
            categoria: Some(aluguel),
            quitado_agora: None,
        },
    );
    // Sem categoria vinculada: cai na conta genérica (administrativas), como sempre.
    let _: mod_financeiro::TituloAPagarLancado = c.cmd(
        &s,
        "financeiro.lancar_titulo_a_pagar.v1",
        &LancarTituloAPagar {
            fornecedor: None,
            valor_total: Dinheiro::reais(200),
            emissao: h,
            parcelas: 1,
            primeiro_vencimento: h,
            intervalo_dias: 0,
            observacao: None,
            categoria: None,
            quitado_agora: None,
        },
    );
    let dre: Dre = c.consulta(
        &s,
        "financeiro.dre_do_periodo.v1",
        &DreDoPeriodo {
            periodo: Periodo::novo(h.inicio_do_mes(), h.fim_do_mes()),
        },
    );
    let linha = |nome: &str| {
        dre.linhas
            .iter()
            .find(|l| l.rotulo == nome)
            .map(|l| l.valor)
    };
    assert_eq!(
        linha("Aluguel"),
        Some(Dinheiro::reais(-1_500)),
        "o aluguel ganhou linha própria"
    );
    assert_eq!(
        linha("Despesas administrativas"),
        Some(Dinheiro::reais(-200))
    );
    assert_eq!(dre.lucro_liquido, Dinheiro::reais(-1_700));
}

#[test]
fn vinculo_exige_conta_analitica_da_natureza_certa_e_pode_ser_desfeito() {
    let c = cena();
    let s = c.sessao(Id::novo(), PERMS);
    let _: u32 = c.cmd(
        &s,
        "financeiro.criar_categorias_sugeridas.v1",
        &CriarCategoriasSugeridas,
    );
    let categorias: Vec<mod_financeiro::CategoriaFinanceira> =
        c.consulta(&s, "financeiro.categorias.v1", &mod_financeiro::Categorias);
    let aluguel = categorias.iter().find(|x| x.nome == "Aluguel").unwrap().id;
    let p = plano(&c, &s);

    let tenta = |conta: Option<Id>| {
        c.d.executar_comando(
            "financeiro.vincular_categoria_a_conta.v1",
            &postcard::to_stdvec(&VincularCategoriaAConta {
                categoria: aluguel,
                conta,
            })
            .unwrap(),
            &s,
            &c.ambiente(),
            c.arm.escritor(),
        )
    };
    // Conta de receita para categoria de pagar, e conta sintética: recusadas.
    assert_eq!(
        tenta(Some(por_codigo(&p, "4.1").id)).unwrap_err().codigo,
        CodigoErro::REGRA_VIOLADA
    );
    assert_eq!(
        tenta(Some(por_codigo(&p, "5").id)).unwrap_err().codigo,
        CodigoErro::REGRA_VIOLADA
    );
    // Despesa analítica: aceita; e desfaz com None.
    tenta(Some(por_codigo(&p, "5.4").id)).unwrap();
    let pares: Vec<(Id, Id)> = c.consulta(
        &s,
        "financeiro.categorias_por_conta.v1",
        &CategoriasPorConta,
    );
    assert!(pares.contains(&(por_codigo(&p, "5.4").id, aluguel)));
    assert_eq!(pares.len(), 2, "mais 'Outras receitas', ligada pelo nome");
    tenta(None).unwrap();
    let depois: Vec<(Id, Id)> = c.consulta(
        &s,
        "financeiro.categorias_por_conta.v1",
        &CategoriasPorConta,
    );
    assert_eq!(depois.len(), 1);
}

#[test]
fn conta_nova_ganha_codigo_respeita_5_niveis_e_so_agrupadora_recebe_filha() {
    let c = cena();
    let s = c.sessao(Id::novo(), PERMS);
    let p = plano(&c, &s);
    let raiz = por_codigo(&p, "5").id;
    let nova =
        |pai: Id, nome: &str, agrupadora: bool| -> Result<mod_financeiro::ContaDoPlanoCriada, _> {
            c.d.executar_comando(
                "financeiro.criar_conta_do_plano.v1",
                &postcard::to_stdvec(&CriarContaDoPlano {
                    pai,
                    nome: nome.into(),
                    agrupadora,
                })
                .unwrap(),
                &s,
                &c.ambiente(),
                c.arm.escritor(),
            )
            .map(|b| postcard::from_bytes(&b).unwrap())
        };
    let g1 = nova(raiz, "Despesas da loja", true).unwrap();
    assert_eq!(g1.codigo, "5.12", "o próximo livre depois de 5.11");
    let g2 = nova(g1.conta, "Operação", true).unwrap();
    assert_eq!(g2.codigo, "5.12.01");
    let g3 = nova(g2.conta, "Fixas", true).unwrap();
    let folha = nova(g3.conta, "Conta no nível cinco", false).unwrap();
    assert_eq!(folha.codigo.split('.').count(), 5);
    let g4 = nova(g3.conta, "Agrupadora no nível cinco", true).unwrap();
    // Abaixo do 5º nível, ou sob conta analítica, ou sem nome: recusa.
    assert!(nova(g4.conta, "Sexto", false).is_err());
    assert!(nova(folha.conta, "Filha de analítica", false).is_err());
    assert!(nova(por_codigo(&p, "5.1").id, "Filha de analítica", false).is_err());
    assert!(nova(raiz, "  ", false).is_err());
    // A conta nova aparece na árvore, no lugar certo.
    let p = plano(&c, &s);
    let pos = |cod: &str| p.iter().position(|n| n.codigo == cod).unwrap();
    assert!(pos("5.12") > pos("5.11") && pos("5.12.01") == pos("5.12") + 1);
}

/// Categoria criada no grupo: a conta vem junto, já ligada; renomear troca as duas; desativar
/// tira a categoria (e a conta, que era só dela) das listas. Nome repetido é recusado.
#[test]
fn categoria_no_grupo_cria_renomeia_e_desativa_junto_com_a_conta() {
    let c = cena();
    let s = c.sessao(Id::novo(), PERMS);
    let _: ModeloAplicado = c.cmd(
        &s,
        "financeiro.aplicar_modelo_de_plano.v1",
        &AplicarModeloDePlano {
            modelo: ModeloDePlano::GestaoFinanceira,
        },
    );
    let p = plano(&c, &s);
    let estrutura = p
        .iter()
        .find(|n| n.sintetica && n.codigo == "5.52")
        .expect("grupo de estrutura")
        .clone();

    let criada: mod_financeiro::CategoriaNoGrupoCriada = c.cmd(
        &s,
        "financeiro.criar_categoria_no_grupo.v1",
        &mod_financeiro::CriarCategoriaNoGrupo {
            grupo: estrutura.id,
            nome: "  Limpeza  ".to_owned(),
        },
    );
    let p = plano(&c, &s);
    let conta = p.iter().find(|n| n.id == criada.conta).expect("conta nova");
    assert_eq!(conta.nome, "Limpeza");
    assert_eq!(conta.pai, Some(estrutura.id));
    let ligadas: Vec<(Id, Id)> = c.consulta(
        &s,
        "financeiro.categorias_por_conta.v1",
        &CategoriasPorConta,
    );
    assert!(ligadas.contains(&(criada.conta, criada.categoria)));

    // Repetida (sem diferenciar maiúsculas): recusada.
    let repetida = c.d.executar_comando(
        "financeiro.criar_categoria_no_grupo.v1",
        &postcard::to_stdvec(&mod_financeiro::CriarCategoriaNoGrupo {
            grupo: estrutura.id,
            nome: "aluguel".to_owned(),
        })
        .unwrap(),
        &s,
        &c.ambiente(),
        c.arm.escritor(),
    );
    assert_eq!(repetida.unwrap_err().codigo, CodigoErro::DUPLICADO);

    let _: () = c.cmd(
        &s,
        "financeiro.renomear_categoria.v1",
        &mod_financeiro::RenomearCategoria {
            categoria: criada.categoria,
            nome: "Limpeza e conservação".to_owned(),
        },
    );
    let p = plano(&c, &s);
    assert_eq!(
        p.iter().find(|n| n.id == criada.conta).unwrap().nome,
        "Limpeza e conservação"
    );

    let _: () = c.cmd(
        &s,
        "financeiro.desativar_categoria.v1",
        &mod_financeiro::DesativarCategoria {
            categoria: criada.categoria,
        },
    );
    let cats: Vec<mod_financeiro::CategoriaFinanceira> =
        c.consulta(&s, "financeiro.categorias.v1", &mod_financeiro::Categorias);
    assert!(cats.iter().all(|x| x.id != criada.categoria));
    let p = plano(&c, &s);
    assert!(!p.iter().find(|n| n.id == criada.conta).unwrap().ativa);
}

/// Renomear a categoria de uma conta do plano base ("Venda de mercadorias" → 4.1) muda só a
/// categoria: a conta que o sistema usa sozinho fica com o nome dela.
#[test]
fn renomear_categoria_da_conta_base_nao_mexe_na_conta() {
    let c = cena();
    let s = c.sessao(Id::novo(), PERMS);
    let _: ModeloAplicado = c.cmd(
        &s,
        "financeiro.aplicar_modelo_de_plano.v1",
        &AplicarModeloDePlano {
            modelo: ModeloDePlano::GestaoFinanceira,
        },
    );
    let cats: Vec<mod_financeiro::CategoriaFinanceira> =
        c.consulta(&s, "financeiro.categorias.v1", &mod_financeiro::Categorias);
    let vendas = cats
        .iter()
        .find(|x| x.nome == "Venda de mercadorias")
        .expect("categoria de vendas");
    let _: () = c.cmd(
        &s,
        "financeiro.renomear_categoria.v1",
        &mod_financeiro::RenomearCategoria {
            categoria: vendas.id,
            nome: "Vendas no balcão".to_owned(),
        },
    );
    let p = plano(&c, &s);
    assert_eq!(
        por_codigo(&p, "4.1").nome,
        "Receita de vendas de mercadorias"
    );
}

/// A base de quem usa o sistema desde antes do plano padrão: categorias próprias soltas
/// ("Serviço", "venda", "Peça"…), nenhuma ligada ao plano, e OS já faturadas sem categoria.
#[test]
fn garantir_padrao_liga_as_categorias_soltas_e_classifica_a_receita_que_ficou_sem() {
    use cardeal_kernel::Dinheiro;
    use mod_financeiro::{
        CategoriaCriada, ConstrutorTitulo, CriarCategoria, EspecieTitulo, GarantirPlanoPadrao,
        PadraoGarantido, RepositorioFinanceiro,
    };

    let c = cena();
    let s = c.sessao(Id::novo(), PERMS);
    for (nome, especie) in [
        ("Serviço", EspecieTitulo::Receber),
        ("venda", EspecieTitulo::Receber),
        ("Peça", EspecieTitulo::Pagar),
        ("Aluguel", EspecieTitulo::Pagar),
        ("Contabilidade", EspecieTitulo::Pagar),
        ("Digisat", EspecieTitulo::Pagar),
    ] {
        let _: CategoriaCriada = c.cmd(
            &s,
            "financeiro.criar_categoria.v1",
            &CriarCategoria {
                nome: nome.to_owned(),
                especie: Some(especie),
            },
        );
    }
    let empresa = c.empresa;
    let titulos = c
        .arm
        .escritor()
        .executar(
            ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo()),
            move |uow| {
                let mut ids = Vec::new();
                for (especie, origem) in [
                    (EspecieTitulo::Receber, "os"),
                    (EspecieTitulo::Receber, "os"),
                    (EspecieTitulo::Receber, "pdv"),
                    (EspecieTitulo::Pagar, "compras"),
                ] {
                    let tcp = ConstrutorTitulo::novo(
                        empresa,
                        especie,
                        None,
                        Dinheiro::reais(100),
                        hoje(),
                    )
                    .origem(origem, Some(Id::novo()))
                    .parcelas(1, hoje(), 0)
                    .construir()
                    .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))?;
                    RepositorioFinanceiro::novo(uow).inserir_titulo(&tcp)?;
                    ids.push(tcp.titulo.id);
                }
                Ok(ids)
            },
        )
        .unwrap()
        .valor;
    let categoria_do = |titulo: Id| -> Option<String> {
        c.arm
            .leitor()
            .consultar(|con| {
                con.query_row(
                    "SELECT c.nome FROM financeiro_titulo t
                     LEFT JOIN financeiro_categoria c ON c.id = t.categoria WHERE t.id = ?1",
                    [titulo.em_bytes().as_slice()],
                    |r| r.get::<_, Option<String>>(0),
                )
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            })
            .unwrap()
    };
    // Sem categoria ligada à conta de serviços, nada foi classificado na criação.
    assert!(titulos.iter().all(|t| categoria_do(*t).is_none()));

    let r: PadraoGarantido = c.cmd(
        &s,
        "financeiro.garantir_plano_padrao.v1",
        &GarantirPlanoPadrao,
    );
    assert!(r.contas_criadas > 30, "a gestão financeira completa: {r:?}");
    assert_eq!(r.lancamentos_classificados, 3, "{r:?}");
    // A "Serviço" do usuário virou a receita de serviços (e não ganhou uma gêmea).
    assert_eq!(categoria_do(titulos[0]).as_deref(), Some("Serviço"));
    assert_eq!(categoria_do(titulos[1]).as_deref(), Some("Serviço"));
    assert_eq!(categoria_do(titulos[2]).as_deref(), Some("venda"));
    // A pagar de outro módulo continua sem categoria por adivinhação (decisão de 2026-12-05).
    assert_eq!(categoria_do(titulos[3]), None);

    let p = plano(&c, &s);
    let vinculos: Vec<(Id, Id)> = c.consulta(
        &s,
        "financeiro.categorias_por_conta.v1",
        &CategoriasPorConta,
    );
    let conta_de = |nome: &str| -> Option<String> {
        let cat: Vec<mod_financeiro::CategoriaFinanceira> =
            c.consulta(&s, "financeiro.categorias.v1", &mod_financeiro::Categorias);
        let id = cat.iter().find(|x| x.nome == nome)?.id;
        let conta = vinculos.iter().find(|(_, k)| *k == id)?.0;
        Some(p.iter().find(|n| n.id == conta)?.nome.clone())
    };
    assert_eq!(conta_de("Serviço").as_deref(), Some("Receita de serviços"));
    assert_eq!(
        conta_de("venda").as_deref(),
        Some("Receita de vendas de mercadorias")
    );
    assert_eq!(
        conta_de("Peça").as_deref(),
        Some("Compra de mercadorias para revenda")
    );
    assert_eq!(conta_de("Aluguel").as_deref(), Some("Aluguel"));
    assert_eq!(
        conta_de("Contabilidade").as_deref(),
        Some("Honorários do contador")
    );
    // O que não é inequívoco fica para o usuário escolher.
    assert_eq!(conta_de("Digisat"), None);

    // Idempotente: rodar de novo não muda nada.
    let de_novo: PadraoGarantido = c.cmd(
        &s,
        "financeiro.garantir_plano_padrao.v1",
        &GarantirPlanoPadrao,
    );
    assert!(de_novo.nada(), "{de_novo:?}");
}
