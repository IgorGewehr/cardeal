//! O plano de contas financeiro de ponta a ponta: os valores de exemplo da planilha "Modelo DFC"
//! lançados numa empresa nova, cada um na sua categoria, têm de dar o mesmo DFC da planilha.

#![allow(clippy::result_large_err)]

use cardeal_auth::{AutorizacoesEfetivas, EmissaoSessao, Escopo, Papel, Sessao};
use cardeal_kernel::{Data, Dinheiro, Fuso, Id, Instante};
use cardeal_ledger::semear_plano_padrao;
use cardeal_modkit::{Ambiente, Despachante, Modulo, PedidoAtivacao, RegistroModulos};
use cardeal_storage::{Armazenamento, ConfigArmazenamento, ContextoEscrita, ErroArmazenamento};
use mod_financeiro::dfc_gerencial::{DfcGerencial, DfcGerencialDoAno, GrupoGerencial as G};
use mod_financeiro::plano_financeiro::{
    CategoriaNoPlanoCriada, CriarCategoriaNoPlano, ItemDoPlanoFinanceiro, MoverCategoriaNoPlano,
    PlanoFinanceiro, CONTAS,
};
use mod_financeiro::{
    CategoriaCriada, CriarCategoria, EspecieTitulo, GarantirPlanoPadrao, LancarTituloAPagar,
    LancarTituloAReceber, MeioPagamento, ModuloFinanceiro, PadraoGarantido, QuitadoAgora,
    MANIFESTO,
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
    fn sessao(&self) -> Sessao {
        let mut papel = Papel::novo(self.empresa, "Teste");
        for p in [
            "financeiro.plano.ver",
            "financeiro.plano.editar",
            "financeiro.categoria.criar",
            "financeiro.categoria.ver",
            "financeiro.pagar.criar",
            "financeiro.pagar.baixar",
            "financeiro.receber.criar",
            "financeiro.receber.baixar",
            "financeiro.dre.ver",
            "financeiro.pagar.ver",
            "financeiro.recorrencia.criar",
        ] {
            papel = papel.com_permissao(p);
        }
        Sessao::abrir(EmissaoSessao::padrao(
            Id::novo(),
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

    fn garantir(&self, s: &Sessao) -> PadraoGarantido {
        self.cmd(
            s,
            "financeiro.garantir_plano_padrao.v1",
            &GarantirPlanoPadrao,
        )
    }

    fn plano(&self, s: &Sessao) -> Vec<ItemDoPlanoFinanceiro> {
        self.consulta(s, "financeiro.plano_financeiro.v1", &PlanoFinanceiro)
    }

    fn categoria(&self, s: &Sessao, codigo: &str) -> Id {
        self.plano(s)
            .into_iter()
            .find(|i| i.codigo == codigo && i.categoria.is_some())
            .and_then(|i| i.categoria)
            .unwrap_or_else(|| panic!("categoria {codigo}"))
    }

    /// Lança à vista, já pago ou recebido, na categoria.
    fn lancar(&self, s: &Sessao, categoria: Id, especie: EspecieTitulo, reais: i64) {
        let h = hoje();
        let quitado_agora = Some(QuitadoAgora {
            meio_pagamento: MeioPagamento::Dinheiro,
            conta: None,
        });
        if especie == EspecieTitulo::Receber {
            let _: mod_financeiro::TituloAReceberLancado = self.cmd(
                s,
                "financeiro.lancar_titulo_a_receber.v1",
                &LancarTituloAReceber {
                    cliente: None,
                    valor_total: Dinheiro::reais(reais),
                    emissao: h,
                    parcelas: 1,
                    primeiro_vencimento: h,
                    intervalo_dias: 0,
                    observacao: None,
                    categoria: Some(categoria),
                    quitado_agora,
                },
            );
        } else {
            let _: mod_financeiro::TituloAPagarLancado = self.cmd(
                s,
                "financeiro.lancar_titulo_a_pagar.v1",
                &LancarTituloAPagar {
                    fornecedor: None,
                    valor_total: Dinheiro::reais(reais),
                    emissao: h,
                    parcelas: 1,
                    primeiro_vencimento: h,
                    intervalo_dias: 0,
                    observacao: None,
                    categoria: Some(categoria),
                    quitado_agora,
                },
            );
        }
    }

    fn dfc(&self, s: &Sessao) -> DfcGerencial {
        self.consulta(
            s,
            "financeiro.dfc_gerencial_do_ano.v1",
            &DfcGerencialDoAno {
                ano: hoje().competencia().ano(),
            },
        )
    }
}

fn hoje() -> Data {
    Data::hoje(Fuso::BRASILIA)
}

/// Os valores de exemplo da coluna F do "Modelo DFC", por conta do plano.
const PLANILHA: &[(&str, i64)] = &[
    ("01.01.01", 1_000_000),
    ("01.02.01", 1_500),
    ("01.03.01", 2_000),
    ("01.03.02", 2_500),
    ("01.03.03", 1_500),
    ("01.03.05", 150),
    ("01.03.06", 1_200),
    ("02.01.01", 650_000),
    ("02.01.03", 25_000),
    ("02.01.04", 2_000),
    ("03.01.01", 2_000),
    ("03.01.02", 500),
    ("03.01.03", 1_500),
    ("03.01.04", 200),
    ("03.01.05", 452),
    ("03.01.06", 150),
    ("03.01.07", 700),
    ("03.01.08", 200),
    ("03.02.01", 500),
    ("03.02.02", 500),
    ("03.02.03", 500),
    ("03.02.04", 500),
    ("03.03.01", 150),
    ("03.03.02", 420),
    ("03.03.04", 1_500),
    ("03.03.05", 800),
    ("03.03.06", 500),
    ("03.03.07", 230),
    ("03.03.08", 540),
    ("03.04.01", 5_000),
    ("03.04.02", 2_000),
    ("03.04.03", 2_300),
    ("03.04.04", 200),
    ("03.04.05", 800),
    ("03.04.06", 230),
    ("03.05.01", 1_500),
    ("03.05.02", 200),
    ("03.06.01", 70_000),
    ("03.06.03", 1_000),
    ("03.06.04", 18_000),
    ("03.06.06", 520),
    ("03.06.07", 4_500),
    ("03.06.08", 6_000),
    ("03.06.09", 15_000),
    ("03.06.10", 1_300),
    ("03.06.11", 500),
    ("03.06.12", 1_250),
    ("03.06.13", 10_000),
    ("03.06.14", 2_400),
    ("03.06.15", 400),
    ("03.06.17", 740),
    ("03.06.18", 4_200),
    ("04.01.01", 520),
    ("04.01.02", 1_800),
    ("04.02.01", 1_200),
    ("04.02.02", 1_500),
    ("05.01.02", 200_000),
    ("05.02.01", 2_130),
    ("05.02.02", 12_000),
    ("05.02.03", 7_410),
    ("05.02.04", 8_000),
    ("05.02.05", 2_400),
    ("05.02.06", 45_000),
    ("05.02.07", 6_230),
    ("06.01", 4_520),
];

#[test]
fn o_dfc_do_sistema_bate_com_o_da_planilha() {
    let c = cena();
    let s = c.sessao();
    c.garantir(&s);
    for (codigo, reais) in PLANILHA {
        let especie = CONTAS.iter().find(|m| m.codigo == *codigo).unwrap().especie;
        c.lancar(&s, c.categoria(&s, codigo), especie, *reais);
    }
    let d = c.dfc(&s);
    let mes = hoje().competencia().mes() as usize - 1;
    let grupo = |g: G| {
        d.grupos
            .iter()
            .find(|x| x.grupo == g)
            .map_or(Dinheiro::ZERO, |x| x.realizado[mes])
    };
    let r = Dinheiro::reais;
    assert_eq!(grupo(G::Receitas), r(1_000_000));
    assert_eq!(grupo(G::Deducoes), r(-1_500));
    assert_eq!(grupo(G::Impostos), r(-7_350));
    let receita_liquida = grupo(G::Receitas) + grupo(G::Deducoes) + grupo(G::Impostos);
    assert_eq!(receita_liquida, r(991_150));
    assert_eq!(grupo(G::Custos), r(-677_000));
    let margem = receita_liquida + grupo(G::Custos);
    assert_eq!(margem, r(314_150));
    // A planilha mostra 158.182 aqui: a fórmula F27 dela pula o Marketing (1.700). O sistema soma.
    assert_eq!(grupo(G::Despesas), r(-158_182 - 1_700));
    assert_eq!(margem + grupo(G::Despesas), r(155_968 - 1_700));
    assert_eq!(grupo(G::Financeiro), r(-380));
    assert_eq!(grupo(G::Financiamentos), r(116_830));
    assert_eq!(grupo(G::Investimentos), r(-4_520));
    assert_eq!(grupo(G::Outros), Dinheiro::ZERO);
    assert_eq!(d.variacao[mes], r(267_898 - 1_700));

    // Cada valor na sua linha, com o nome da planilha.
    for (codigo, reais) in PLANILHA {
        let m = CONTAS.iter().find(|m| m.codigo == *codigo).unwrap();
        let linha = d
            .grupos
            .iter()
            .flat_map(|g| &g.linhas)
            .find(|l| l.codigo == *codigo)
            .unwrap_or_else(|| panic!("linha {codigo} {}", m.nome));
        let sinal = if m.especie == EspecieTitulo::Receber {
            1
        } else {
            -1
        };
        assert_eq!(
            linha.realizado[mes],
            r(reais * sinal),
            "{codigo} {}",
            m.nome
        );
        assert_eq!(linha.nome, m.nome);
    }
}

#[test]
fn empresa_nova_nasce_com_as_contas_da_planilha_e_nada_mais() {
    let c = cena();
    let s = c.sessao();
    c.garantir(&s);
    let categorias: Vec<_> = c
        .plano(&s)
        .into_iter()
        .filter(|i| i.categoria.is_some())
        .map(|i| (i.codigo, i.nome))
        .collect();
    let esperado: Vec<_> = CONTAS
        .iter()
        .map(|m| (m.codigo.to_owned(), m.nome.to_owned()))
        .collect();
    assert_eq!(categorias, esperado);
    assert!(c.garantir(&s).nada(), "idempotente");
}

/// Quem já usava o sistema: as categorias dele ganham o código, sem gêmeas.
#[test]
fn categoria_que_ja_existia_ganha_o_lugar_dela_sem_duplicar() {
    let c = cena();
    let s = c.sessao();
    for (nome, especie) in [
        ("Serviço", EspecieTitulo::Receber),
        ("aluguel", EspecieTitulo::Pagar),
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
    c.garantir(&s);
    let p = c.plano(&s);
    let em = |codigo: &str| -> Vec<&str> {
        p.iter()
            .filter(|i| i.categoria.is_some() && i.codigo == codigo)
            .map(|i| i.nome.as_str())
            .collect()
    };
    assert_eq!(em("01.01.02"), ["Serviço"]);
    assert_eq!(em("03.01.01"), ["aluguel"]);
    // O que não dá para adivinhar fica sem grupo, no fim, para a pessoa escolher.
    let ultimo = p.last().unwrap();
    assert_eq!(
        (ultimo.codigo.as_str(), ultimo.nome.as_str()),
        ("", "Digisat")
    );

    let movida: CategoriaNoPlanoCriada = c.cmd(
        &s,
        "financeiro.mover_categoria_no_plano.v1",
        &MoverCategoriaNoPlano {
            categoria: ultimo.categoria.unwrap(),
            grupo: "03.03".to_owned(),
        },
    );
    assert_eq!(movida.codigo, "03.03.09");
    c.lancar(&s, movida.categoria, EspecieTitulo::Pagar, 90);
    let d = c.dfc(&s);
    let linha = d
        .grupos
        .iter()
        .flat_map(|g| &g.linhas)
        .find(|l| l.codigo == "03.03.09")
        .unwrap();
    assert_eq!(linha.nome, "Digisat");
    assert_eq!(
        linha.agrupadora.as_deref(),
        Some("Outras despesas administrativas")
    );
}

#[test]
fn categoria_criada_num_grupo_entra_no_dfc_dentro_dele() {
    let c = cena();
    let s = c.sessao();
    c.garantir(&s);
    let criada: CategoriaNoPlanoCriada = c.cmd(
        &s,
        "financeiro.criar_categoria_no_plano.v1",
        &CriarCategoriaNoPlano {
            grupo: "03.04".to_owned(),
            nome: "Lavação".to_owned(),
            especie: EspecieTitulo::Pagar,
        },
    );
    assert_eq!(criada.codigo, "03.04.07");
    let consorcio: CategoriaNoPlanoCriada = c.cmd(
        &s,
        "financeiro.criar_categoria_no_plano.v1",
        &CriarCategoriaNoPlano {
            grupo: "05.02".to_owned(),
            nome: "Consórcio".to_owned(),
            especie: EspecieTitulo::Pagar,
        },
    );
    c.lancar(&s, criada.categoria, EspecieTitulo::Pagar, 80);
    c.lancar(&s, consorcio.categoria, EspecieTitulo::Pagar, 700);
    let d = c.dfc(&s);
    let linha = |nome: &str| {
        d.grupos
            .iter()
            .flat_map(|g| g.linhas.iter().map(move |l| (g.grupo, l)))
            .find(|(_, l)| l.nome == nome)
            .unwrap()
    };
    assert_eq!(linha("Lavação").0, G::Despesas);
    assert_eq!(linha("Consórcio").0, G::Financiamentos);
    assert_eq!(linha("Consórcio").1.codigo, "05.02.09");
}

/// A parcela de um empréstimo lançada a prazo é passivo contra fornecedores: ao ser paga, tem de
/// sair em financiamentos, e não em "pagamentos a fornecedores" nos custos.
#[test]
fn parcela_de_emprestimo_a_prazo_e_venda_de_bem_a_prazo_caem_no_grupo_certo() {
    let c = cena();
    let s = c.sessao();
    c.garantir(&s);
    let h = hoje();
    let p: mod_financeiro::TituloAPagarLancado = c.cmd(
        &s,
        "financeiro.lancar_titulo_a_pagar.v1",
        &LancarTituloAPagar {
            fornecedor: None,
            valor_total: Dinheiro::reais(1_000),
            emissao: h,
            parcelas: 1,
            primeiro_vencimento: h,
            intervalo_dias: 0,
            observacao: None,
            categoria: Some(c.categoria(&s, "05.02.06")),
            quitado_agora: None,
        },
    );
    let _: mod_financeiro::PagamentoBaixado = c.cmd(
        &s,
        "financeiro.baixar_pagamento.v1",
        &mod_financeiro::BaixarPagamento {
            parcela: p.parcelas[0],
            valor: Dinheiro::reais(1_000),
            data: h,
            meio_pagamento: MeioPagamento::Dinheiro,
            conta_destino: None,
        },
    );
    let r: mod_financeiro::TituloAReceberLancado = c.cmd(
        &s,
        "financeiro.lancar_titulo_a_receber.v1",
        &LancarTituloAReceber {
            cliente: None,
            valor_total: Dinheiro::reais(3_000),
            emissao: h,
            parcelas: 1,
            primeiro_vencimento: h,
            intervalo_dias: 0,
            observacao: None,
            categoria: Some(c.categoria(&s, "06.02")),
            quitado_agora: None,
        },
    );
    let _: mod_financeiro::RecebimentoBaixado = c.cmd(
        &s,
        "financeiro.baixar_recebimento.v1",
        &mod_financeiro::BaixarRecebimento {
            parcela: r.parcelas[0],
            valor: Dinheiro::reais(3_000),
            data: h,
            meio_pagamento: MeioPagamento::Dinheiro,
            conta_destino: None,
        },
    );
    let d = c.dfc(&s);
    let mes = h.competencia().mes() as usize - 1;
    let achar = |codigo: &str| {
        d.grupos
            .iter()
            .flat_map(|g| {
                g.linhas
                    .iter()
                    .map(move |l| (g.grupo, l.realizado[mes], &l.codigo))
            })
            .find(|(_, _, k)| *k == codigo)
            .map(|(g, v, _)| (g, v))
    };
    assert_eq!(
        achar("05.02.06"),
        Some((G::Financiamentos, Dinheiro::reais(-1_000)))
    );
    assert_eq!(
        achar("06.02"),
        Some((G::Investimentos, Dinheiro::reais(3_000)))
    );
    assert_eq!(d.sem_origem, Dinheiro::ZERO);
}

/// A recorrência mais comum de um financiamento: a conta vem da categoria (um passivo), a conta
/// a pagar nasce sozinha e, paga, sai em financiamentos.
#[test]
fn recorrencia_de_parcela_de_emprestimo_cai_em_financiamentos() {
    use mod_financeiro::{Periodicidade, TipoValor};
    let c = cena();
    let s = c.sessao();
    c.garantir(&s);
    let h = hoje();
    let categoria = c.categoria(&s, "05.02.06");
    let vinculos: Vec<(Id, Id)> = c.consulta(
        &s,
        "financeiro.categorias_por_conta.v1",
        &mod_financeiro::CategoriasPorConta,
    );
    let conta = vinculos.iter().find(|(_, k)| *k == categoria).unwrap().0;
    let _: mod_financeiro::RecorrenciaCriada = c.cmd(
        &s,
        "financeiro.criar_recorrencia.v1",
        &mod_financeiro::CriarRecorrencia {
            descricao: "Empréstimo".to_owned(),
            especie: EspecieTitulo::Pagar,
            contraparte: None,
            tipo_valor: TipoValor::Fixo,
            valor_fixo: Some(Dinheiro::reais(500)),
            indice: None,
            media_ultimos_n: None,
            periodicidade: Periodicidade::Mensal,
            dia_referencia: Some(u8::try_from(h.dia()).unwrap()),
            expressao_cron: None,
            inicio: h,
            fim: Some(h),
            conta_contrapartida: conta,
            centro_custo: None,
            categoria: Some(categoria),
            antecedencia_geracao_dias: 0,
            intervalo_meses: 1,
        },
    );
    let _: Vec<Id> = c.cmd(
        &s,
        "financeiro.materializar_recorrencias.v1",
        &mod_financeiro::MaterializarRecorrencias,
    );
    let parcelas: Vec<mod_financeiro::ItemTituloEmAberto> = c.consulta(
        &s,
        "financeiro.parcelas_a_pagar_no_periodo.v1",
        &mod_financeiro::ParcelasAPagarNoPeriodo {
            periodo: cardeal_kernel::Periodo::novo(h, h),
        },
    );
    assert_eq!(parcelas.len(), 1);
    let _: mod_financeiro::PagamentoBaixado = c.cmd(
        &s,
        "financeiro.baixar_pagamento.v1",
        &mod_financeiro::BaixarPagamento {
            parcela: parcelas[0].parcela,
            valor: Dinheiro::reais(500),
            data: h,
            meio_pagamento: MeioPagamento::Dinheiro,
            conta_destino: None,
        },
    );
    let d = c.dfc(&s);
    let mes = h.competencia().mes() as usize - 1;
    let (grupo, linha) = d
        .grupos
        .iter()
        .flat_map(|g| g.linhas.iter().map(move |l| (g.grupo, l)))
        .find(|(_, l)| l.codigo == "05.02.06")
        .unwrap();
    assert_eq!(grupo, G::Financiamentos);
    assert_eq!(linha.realizado[mes], Dinheiro::reais(-500));
}
