//! A NFC-e de ponta a ponta contra SQLite e o `Despachante` real: uma venda de verdade no PDV
//! (cliente com CPF, produto com estoque, tabela de preço, caixa aberto), o documento criado na
//! hora (sem rede), a tarefa que transmite a fila pelo provedor (simulado), e os caminhos que
//! não podem errar — rejeição e reenvio, resposta perdida conferida pela chave, API fora do ar,
//! numeração.

#![allow(clippy::result_large_err, clippy::too_many_lines)]

use std::sync::Arc;

use cardeal_auth::{
    AutorizacoesEfetivas, EmissaoSessao, Escopo, Papel as PapelAuth, Sessao, ValorLimite,
};
use cardeal_fiscal::{FiscalSimulado, RetornoSefaz, SituacaoRetorno};
use cardeal_kernel::{
    CodigoErro, Data, Dinheiro, Erro, Fuso, Id, Instante, Percentual, Preco, Quantidade,
};
use cardeal_ledger::semear_plano_padrao;
use cardeal_modkit::{Ambiente, Despachante, Modulo, PedidoAtivacao, Recursos, RegistroModulos};
use cardeal_storage::{
    Armazenamento, Cofre, ConfigArmazenamento, ContextoEscrita, ErroArmazenamento,
};
use mod_clientes::{
    CriarPessoa, ModuloClientes, Papel, PessoaCadastrada, TipoDocumento, TipoPessoa,
};
use mod_empresa::{DadosFiscais, DefinirDadosFiscaisEmpresa, EnderecoFiscal, ModuloEmpresa};
use mod_estoque::{
    CriarGrupoProduto, CriarLocal, CriarProduto, CriarUnidade, GrupoProdutoCriado, LocalCriado,
    ModuloEstoque, ProdutoCriado, RegistrarEntrada, TipoLocal, UnidadeCriada,
};
use mod_financeiro::{
    AbrirCaixa, CadastrarCaixa, CaixaCadastrado, CaixaFoiAberto, ModuloFinanceiro,
};
use mod_fiscal::{
    AmbienteFiscal, AnularDocumentoDaVenda, BuscarXmlsQueFaltam, CancelarNfce, ConfigurarNfce,
    DefinirAmbienteFiscal, DetalheDocumento, DocumentoFiscal, DocumentoResumo, EmitirNfceDoCupom,
    EstadoDocumento, InstalarCertificado, InutilizarNumero, ModuloFiscal, NotasDoMes,
    NotasFiscaisDoMes, PedidoDocumento, ProvedorFiscal, ReenviarDocumento, ResumoDaFilaFiscal,
    ResumoFiscal, SerieDoTerminal, SituacaoFiscal, SituacaoFiscalDaEmpresa, SituacaoNoMes,
    XmlQueFalta, TAREFA_TRANSMITIR,
};
use mod_pdv::{
    AbrirCupom, AdicionarItem, CupomAberto, EstornarVenda, FinalizarVenda, ModuloPdv,
    PagamentoInformado, VendaFoiEstornada,
};
use mod_vendas::{CriarRegraPreco, CriarTabelaPreco, ModuloVendas, TabelaPrecoCriada, TipoTabela};
use serde::de::DeserializeOwned;
use serde::Serialize;
use tempfile::TempDir;

struct Mundo {
    _dir: TempDir,
    arm: Armazenamento,
    desp: Despachante,
    amb: Ambiente,
    sessao: Sessao,
    sim: Arc<FiscalSimulado>,
    empresa: Id,
    /// Os módulos ativos (para montar o ambiente de outra empresa).
    conjunto: Arc<cardeal_modkit::ConjuntoEfetivo>,
}

struct Cenario {
    cliente: Id,
    produto: Id,
    sem_ncm: Id,
    local: Id,
    tabela: Id,
    caixa: Id,
}

impl Mundo {
    fn novo() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let arm =
            Armazenamento::abrir(ConfigArmazenamento::arquivo(dir.path().join("c.db"))).unwrap();
        arm.migrar(&[
            cardeal_ledger::migracoes::conjunto(),
            ModuloEmpresa.migracoes(),
            ModuloClientes.migracoes(),
            ModuloEstoque.migracoes(),
            ModuloFinanceiro.migracoes(),
            ModuloVendas.migracoes(),
            ModuloPdv.migracoes(),
            mod_os::ModuloOs.migracoes(),
            ModuloFiscal.migracoes(),
        ])
        .unwrap();
        let empresa = Id::novo();
        arm.escritor()
            .executar(ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo()), move |uow| {
                uow.conexao()
                    .execute(
                        "INSERT INTO nucleo_empresa
                           (id, razao_social, nome_fantasia, cnpj, regime, endereco, perfil, criado_em)
                         VALUES (?1,'Empresa Teste LTDA','Teste','11222333000181','SimplesNacional','{}','comercio',0)",
                        [empresa.em_bytes().as_slice()],
                    )
                    .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))?;
                semear_plano_padrao(uow, empresa).map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            })
            .unwrap();

        let mut rm = RegistroModulos::novo();
        for m in [
            &mod_empresa::MANIFESTO,
            &mod_clientes::MANIFESTO,
            &mod_estoque::MANIFESTO,
            &mod_financeiro::MANIFESTO,
            &mod_vendas::MANIFESTO,
            &mod_pdv::MANIFESTO,
            &mod_fiscal::MANIFESTO,
        ] {
            rm.registrar(m).unwrap();
        }
        let efetivo = rm
            .resolver(
                &PedidoAtivacao::nova()
                    .com_modulo("empresa")
                    .com_modulo("pdv")
                    .com_modulo("fiscal"),
            )
            .unwrap();
        let sim = Arc::new(FiscalSimulado::novo());
        let recursos = Recursos::novo()
            .com(Arc::new(Cofre::aleatorio()))
            .com(Arc::new(ProvedorFiscal::simulado(Arc::clone(&sim))));
        let conjunto = Arc::new(efetivo);
        let amb = Ambiente::compartilhado(empresa, Arc::clone(&conjunto))
            .com_recursos(Arc::new(recursos));

        let mut papel = PapelAuth::novo(empresa, "Dono");
        for p in [
            "clientes.pessoa.criar",
            "estoque.produto.criar",
            "estoque.local.criar",
            "estoque.movimento.entrada",
            "vendas.tabela_preco.criar",
            "vendas.tabela_preco.editar",
            "financeiro.caixa.cadastrar",
            "financeiro.caixa.abrir",
            "pdv.venda.editar",
            "pdv.venda.finalizar",
            "pdv.venda.estornar",
            "empresa.dados.ver",
            "empresa.dados.editar",
            "fiscal.ver",
            "fiscal.emitir",
            "fiscal.cancelar",
            "fiscal.configurar",
            "fiscal.regras.ver",
            "fiscal.regras.editar",
            "vendas.pedido.criar",
            "vendas.pedido.editar",
            "vendas.pedido.confirmar",
            "vendas.pedido.faturar",
            "vendas.devolucao.ver",
            "vendas.devolucao.solicitar",
            "vendas.devolucao.aprovar",
            "vendas.devolucao.concluir",
            "clientes.pessoa.editar",
            "estoque.tributario.editar",
        ] {
            papel = papel.com_permissao(p);
        }
        papel = papel.com_limite(
            "vendas.desconto_maximo",
            ValorLimite::Percentual(Percentual::pontos(10)),
        );
        let sessao = Sessao::abrir(EmissaoSessao::padrao(
            Id::novo(),
            Id::novo(),
            Escopo::empresa_inteira(empresa),
            AutorizacoesEfetivas::consolidar([&papel]),
            Instante::EPOCA,
        ));
        let desp = Despachante::construir(&[
            &ModuloEmpresa,
            &ModuloClientes,
            &ModuloEstoque,
            &ModuloFinanceiro,
            &ModuloVendas,
            &ModuloPdv,
            &ModuloFiscal,
        ])
        .unwrap();
        Self {
            _dir: dir,
            arm,
            desp,
            amb,
            sessao,
            sim,
            empresa,
            conjunto,
        }
    }

    fn executar<S: DeserializeOwned>(&self, nome: &str, cmd: &impl Serialize) -> Result<S, Erro> {
        let saida = self.desp.executar_comando(
            nome,
            &postcard::to_stdvec(cmd).unwrap(),
            &self.sessao,
            &self.amb,
            self.arm.escritor(),
        )?;
        Ok(postcard::from_bytes(&saida).unwrap())
    }

    /// Executa e descarta a saída.
    fn rodar(&self, nome: &str, cmd: &impl Serialize) -> Result<(), Erro> {
        self.desp
            .executar_comando(
                nome,
                &postcard::to_stdvec(cmd).unwrap(),
                &self.sessao,
                &self.amb,
                self.arm.escritor(),
            )
            .map(|_| ())
    }

    fn consultar<S: DeserializeOwned>(&self, nome: &str, q: &impl Serialize) -> S {
        let saida = self
            .desp
            .executar_consulta(
                nome,
                &postcard::to_stdvec(q).unwrap(),
                &self.sessao,
                &self.amb,
                self.arm.leitor(),
            )
            .unwrap();
        postcard::from_bytes(&saida).unwrap()
    }

    fn transmitir(&self) -> String {
        self.desp
            .executar_tarefa(
                TAREFA_TRANSMITIR,
                &self.sessao,
                &self.amb,
                self.arm.leitor(),
                self.arm.escritor(),
            )
            .unwrap()
    }

    fn documento(&self, id: Id) -> DetalheDocumento {
        self.consultar("fiscal.documento.v1", &DocumentoFiscal { documento: id })
    }

    /// Libera a próxima tentativa das NFS-e já.
    fn tentar_ja_nfse(&self) {
        let empresa = self.empresa;
        self.arm
            .escritor()
            .executar(
                ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo()),
                move |uow| {
                    uow.conexao()
                        .execute(
                            "UPDATE fiscal_nfse SET proxima_tentativa = 0 WHERE empresa = ?1",
                            [empresa.em_bytes().as_slice()],
                        )
                        .map(|_| ())
                        .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
                },
            )
            .unwrap();
    }

    /// Libera a próxima tentativa já (o teste não espera o backoff).
    fn tentar_ja(&self) {
        let empresa = self.empresa;
        self.arm
            .escritor()
            .executar(
                ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo()),
                move |uow| {
                    uow.conexao()
                        .execute(
                            "UPDATE fiscal_documento SET proxima_tentativa = 0 WHERE empresa = ?1",
                            [empresa.em_bytes().as_slice()],
                        )
                        .map(|_| ())
                        .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
                },
            )
            .unwrap();
    }

    fn cenario(&self) -> Cenario {
        let cliente: PessoaCadastrada = self
            .executar(
                "clientes.criar_pessoa.v1",
                &CriarPessoa {
                    tipo: TipoPessoa::Fisica,
                    nome: "João Silva".into(),
                    nome_fantasia: None,
                    papel_inicial: Papel::Cliente,
                    documento_tipo: Some(TipoDocumento::Cpf),
                    documento_numero: Some("52998224725".into()),
                    data_nascimento: None,
                    endereco: None,
                    contato: None,
                },
            )
            .unwrap();
        let grupo: GrupoProdutoCriado = self
            .executar(
                "estoque.criar_grupo_produto.v1",
                &CriarGrupoProduto {
                    codigo: "GERAL".into(),
                    nome: "Geral".into(),
                    pai: None,
                },
            )
            .unwrap();
        let unidade: UnidadeCriada = self
            .executar(
                "estoque.criar_unidade.v1",
                &CriarUnidade {
                    sigla: "UN".into(),
                    nome: "Unidade".into(),
                    fracionavel: false,
                },
            )
            .unwrap();
        let produto = |nome: &str, ncm: &str| -> Id {
            let p: ProdutoCriado = self
                .executar(
                    "estoque.criar_produto.v1",
                    &CriarProduto {
                        grupo_produto: grupo.grupo_produto,
                        nome: nome.into(),
                        ncm: ncm.into(),
                        unidade_padrao: unidade.unidade,
                        codigo_barras: None,
                        detalhes_tecnicos: None,
                    },
                )
                .unwrap();
            p.produto
        };
        let capinha = produto("Capinha de celular", "39269090");
        let brinde = produto("Brinde", "");
        let local: LocalCriado = self
            .executar(
                "estoque.criar_local.v1",
                &CriarLocal {
                    nome: "Loja".into(),
                    tipo: TipoLocal::Deposito,
                },
            )
            .unwrap();
        for p in [capinha, brinde] {
            self.rodar(
                "estoque.registrar_entrada.v1",
                &RegistrarEntrada {
                    produto: p,
                    local: local.local,
                    quantidade: Quantidade::unidades(50),
                    custo_unitario: Preco::reais(10),
                },
            )
            .unwrap();
        }
        let tabela: TabelaPrecoCriada = self
            .executar(
                "vendas.criar_tabela_preco.v1",
                &CriarTabelaPreco {
                    nome: "Balcão".into(),
                    tipo: TipoTabela::Venda,
                    vigente_de: Data::hoje(Fuso::BRASILIA).mais_dias(-1),
                    vigente_ate: None,
                },
            )
            .unwrap();
        for p in [capinha, brinde] {
            self.rodar(
                "vendas.criar_regra_preco.v1",
                &CriarRegraPreco {
                    tabela_preco: tabela.tabela_preco,
                    alvo_produto: Some(p),
                    alvo_grupo: None,
                    quantidade_minima: None,
                    preco: Preco::reais(25),
                    periodo_de: None,
                    periodo_ate: None,
                },
            )
            .unwrap();
        }
        let conta_caixa: Vec<u8> = self
            .arm
            .leitor()
            .consultar(|c| {
                c.query_row(
                    "SELECT id FROM razao_conta WHERE empresa = ?1 AND papel_padrao = 'Caixa'",
                    [self.empresa.em_bytes().as_slice()],
                    |r| r.get(0),
                )
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            })
            .unwrap();
        let caixa: CaixaCadastrado = self
            .executar(
                "financeiro.cadastrar_caixa.v1",
                &CadastrarCaixa {
                    nome: "Caixa 1".into(),
                    local_operacao: None,
                    conta_razao: Id::de_bytes(conta_caixa.try_into().unwrap()),
                    permite_negativo: false,
                },
            )
            .unwrap();
        let aberto: CaixaFoiAberto = self
            .executar(
                "financeiro.abrir_caixa.v1",
                &AbrirCaixa {
                    caixa: caixa.caixa,
                    valor_abertura: Dinheiro::ZERO,
                },
            )
            .unwrap();
        Cenario {
            cliente: cliente.pessoa,
            produto: capinha,
            sem_ncm: brinde,
            local: local.local,
            tabela: tabela.tabela_preco,
            caixa: aberto.sessao,
        }
    }

    /// Uma venda finalizada de `qtd` × R$ 25 do produto, em dinheiro; devolve o cupom.
    fn vender(&self, cen: &Cenario, produto: Id, qtd: i64, cliente: bool) -> Id {
        self.vender_no(Id::novo(), cen, produto, qtd, cliente)
    }

    /// Uma venda no terminal dado.
    fn vender_no(&self, terminal: Id, cen: &Cenario, produto: Id, qtd: i64, cliente: bool) -> Id {
        let cupom: CupomAberto = self
            .executar(
                "pdv.abrir_cupom.v1",
                &AbrirCupom {
                    sessao_caixa: cen.caixa,
                    terminal,
                    serie_fiscal: 1,
                    cliente: cliente.then_some(cen.cliente),
                    tabela_preco: cen.tabela,
                    local_expedicao: cen.local,
                    vendedor: None,
                },
            )
            .unwrap();
        self.rodar(
            "pdv.adicionar_item.v1",
            &AdicionarItem {
                cupom: cupom.cupom,
                produto,
                variacao: None,
                quantidade: Quantidade::unidades(qtd),
            },
        )
        .unwrap();
        self.rodar(
            "pdv.finalizar_venda.v1",
            &FinalizarVenda {
                cupom: cupom.cupom,
                pagamentos: vec![PagamentoInformado {
                    forma: mod_pdv::FormaPagamentoPdv::Dinheiro,
                    valor: Dinheiro::reais(25 * qtd),
                    prazo: None,
                }],
            },
        )
        .unwrap();
        cupom.cupom
    }

    fn emitir(&self, cupom: Id) -> DocumentoResumo {
        self.executar(
            "fiscal.emitir_nfce_do_cupom.v1",
            &EmitirNfceDoCupom { cupom },
        )
        .unwrap()
    }

    /// Dados fiscais, certificado e NFC-e ligada com o próximo número `proximo`.
    fn configurar(&self, proximo: u64) {
        let _: DadosFiscais = self
            .executar(
                "empresa.definir_dados_fiscais.v1",
                &DefinirDadosFiscaisEmpresa {
                    dados: DadosFiscais {
                        inscricao_estadual: "0960000000".into(),
                        inscricao_municipal: String::new(),
                        endereco: EnderecoFiscal {
                            logradouro: "Rua A".into(),
                            numero: "1".into(),
                            complemento: String::new(),
                            bairro: "Centro".into(),
                            municipio: "Porto Alegre".into(),
                            codigo_municipio: "4314902".into(),
                            uf: "RS".into(),
                            cep: "90010000".into(),
                        },
                    },
                },
            )
            .unwrap();
        let pfx = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../cardeal-fiscal/tests/dados/aes256.pfx"),
        )
        .unwrap();
        self.rodar(
            "fiscal.instalar_certificado.v1",
            &InstalarCertificado {
                arquivo: pfx,
                senha: "cardeal-teste".into(),
            },
        )
        .unwrap();
        self.rodar(
            "fiscal.configurar_nfce.v1",
            &ConfigurarNfce {
                emitir_nas_vendas: true,
                emitir_nas_os: false,
                serie: 1,
                proximo_numero: proximo,
                csc_id: "000001".into(),
                csc_token: Some("TOKEN-DE-TESTE".into()),
            },
        )
        .unwrap();
    }
}

fn retorno(situacao: SituacaoRetorno, codigo: &str) -> RetornoSefaz {
    RetornoSefaz {
        situacao,
        codigo: codigo.into(),
        motivo: format!("Rejeição: simulada {codigo}"),
        chave: None,
        protocolo: None,
        recebido_em: None,
        xml: None,
        xml_assinado: None,
        xml_cancelamento: None,
        erros: vec![],
        nao_enviado: false,
    }
}

#[test]
fn venda_vira_nfce_autorizada_pela_fila() {
    let m = Mundo::novo();
    let cen = m.cenario();

    // Sem configuração: o documento nasce rejeitado, dizendo o que falta — a venda não para.
    let cupom = m.vender(&cen, cen.produto, 2, true);
    let doc = m.emitir(cupom);
    assert_eq!(doc.estado, EstadoDocumento::Rejeitada);
    let motivo = doc.motivo.clone().unwrap();
    assert!(
        motivo.contains("certificado")
            && motivo.contains("CSC")
            && motivo.contains("dados fiscais"),
        "{motivo}"
    );

    // Configurada (o 1 já está reservado para esta venda), o reenvio põe na fila com o mesmo
    // número.
    m.configurar(2);
    let situacao: SituacaoFiscalDaEmpresa = m.consultar("fiscal.situacao.v1", &SituacaoFiscal);
    assert!(situacao.pendencias.is_empty(), "{:?}", situacao.pendencias);
    let doc = m
        .executar::<DocumentoResumo>(
            "fiscal.reenviar_documento.v1",
            &ReenviarDocumento { documento: doc.id },
        )
        .unwrap();
    assert_eq!(
        (doc.estado, doc.numero, doc.serie),
        (EstadoDocumento::Pendente, 1, 1)
    );
    assert_eq!(doc.total, Dinheiro::reais(50));
    // Repetir a emissão devolve o mesmo documento.
    assert_eq!(m.emitir(cupom).id, doc.id);

    let resumo: ResumoFiscal = m.consultar("fiscal.resumo_da_fila.v1", &ResumoDaFilaFiscal);
    assert_eq!(resumo.pendentes, 1);

    let saida = m.transmitir();
    let detalhe = m.documento(doc.id);
    assert!(
        saida.starts_with("1 autorizada"),
        "{saida}: {:?}",
        detalhe.resumo.motivo
    );
    assert_eq!(detalhe.resumo.estado, EstadoDocumento::Autorizada);
    let chave = detalhe.resumo.chave.clone().unwrap();
    assert_eq!(chave.len(), 44);
    assert!(detalhe.xml.as_deref().unwrap().contains("<qrCode>"));
    assert!(detalhe.resumo.protocolo.is_some() && detalhe.resumo.autorizado_em.is_some());
    let nota = detalhe.nota.unwrap();
    assert_eq!(nota.itens.len(), 1);
    assert_eq!(nota.itens[0].descricao, mod_fiscal::DESCRICAO_HOMOLOGACAO);
    assert_eq!(nota.itens[0].ncm, "39269090");
    assert_eq!(nota.itens[0].impostos.icms.csosn.as_deref(), Some("102"));
    assert_eq!(nota.emitente.endereco.uf, cardeal_kernel::Uf::Rs);
    assert!(nota.consumidor.is_some(), "CPF do cliente na nota");
    let resumo: ResumoFiscal = m.consultar("fiscal.resumo_da_fila.v1", &ResumoDaFilaFiscal);
    assert_eq!((resumo.pendentes, resumo.autorizadas_hoje), (0, 1));
    assert_eq!(m.transmitir(), "nada na fila");

    // Produto sem NCM: rejeitada na hora, sem ir à SEFAZ; o reenvio sem corrigir continua.
    let doc2 = m.emitir(m.vender(&cen, cen.sem_ncm, 1, false));
    assert_eq!((doc2.estado, doc2.numero), (EstadoDocumento::Rejeitada, 2));
    assert!(doc2
        .motivo
        .unwrap()
        .contains("Item 1 (Brinde): o produto está sem NCM"));
    let doc2 = m
        .executar::<DocumentoResumo>(
            "fiscal.reenviar_documento.v1",
            &ReenviarDocumento { documento: doc2.id },
        )
        .unwrap();
    assert_eq!(doc2.estado, EstadoDocumento::Rejeitada);
    assert_eq!(m.sim.emissoes.load(std::sync::atomic::Ordering::SeqCst), 1);

    // O número 1 já foi usado: não dá para voltar a série para trás.
    let erro = m
        .rodar(
            "fiscal.configurar_nfce.v1",
            &ConfigurarNfce {
                emitir_nas_vendas: true,
                emitir_nas_os: false,
                serie: 1,
                proximo_numero: 2,
                csc_id: "000001".into(),
                csc_token: None,
            },
        )
        .unwrap_err();
    assert!(erro.mensagem.contains("já foi usado"), "{}", erro.mensagem);
}

#[test]
fn rejeicao_resposta_perdida_e_api_fora_do_ar() {
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);

    // Rejeitada pela SEFAZ → reenviada → autorizada (mesmo número).
    let rejeitada = m.emitir(m.vender(&cen, cen.produto, 1, false));
    m.sim.programar(retorno(SituacaoRetorno::Rejeitado, "778"));
    assert!(m.transmitir().contains("1 rejeitada"));
    let d = m.documento(rejeitada.id).resumo;
    assert_eq!(
        (d.estado, d.codigo.as_deref()),
        (EstadoDocumento::Rejeitada, Some("778"))
    );
    assert!(d.motivo.unwrap().starts_with("o NCM de um produto"));
    let de_novo = m
        .executar::<DocumentoResumo>(
            "fiscal.reenviar_documento.v1",
            &ReenviarDocumento {
                documento: rejeitada.id,
            },
        )
        .unwrap();
    assert_eq!(de_novo.numero, rejeitada.numero);
    assert!(m.transmitir().starts_with("1 autorizada"));

    // A resposta se perdeu: fica "conferindo" e a consulta pela chave autoriza — sem emitir de
    // novo.
    let perdida = m.emitir(m.vender(&cen, cen.produto, 1, false));
    m.sim
        .programar(retorno(SituacaoRetorno::Processando, "TIMEOUT"));
    m.transmitir();
    let d = m.documento(perdida.id).resumo;
    assert_eq!(d.estado, EstadoDocumento::Incerta);
    assert!(d.chave.is_some());
    let emissoes = m.sim.emissoes.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(
        m.transmitir(),
        "nada na fila",
        "espera o backoff antes de conferir"
    );
    m.tentar_ja();
    assert!(m.transmitir().starts_with("1 autorizada"));
    assert_eq!(
        m.sim.emissoes.load(std::sync::atomic::Ordering::SeqCst),
        emissoes,
        "conferiu, não reemitiu"
    );
    assert_eq!(
        m.documento(perdida.id).resumo.estado,
        EstadoDocumento::Autorizada
    );

    // API fora do ar: a venda segue, a nota espera na fila e sai quando a API volta.
    m.sim.simular_fora_do_ar(true);
    let fila = m.emitir(m.vender(&cen, cen.produto, 1, false));
    assert!(m.transmitir().contains("1 na fila"));
    let d = m.documento(fila.id).resumo;
    assert_eq!((d.estado, d.tentativas), (EstadoDocumento::Pendente, 1));
    assert!(d.motivo.unwrap().contains("não respondeu"));
    let resumo: ResumoFiscal = m.consultar("fiscal.resumo_da_fila.v1", &ResumoDaFilaFiscal);
    assert_eq!(resumo.pendentes, 1);
    assert!(resumo.esperando_desde.is_some());
    m.sim.simular_fora_do_ar(false);
    m.tentar_ja();
    assert!(m.transmitir().starts_with("1 autorizada"));
    let numeros: Vec<u64> = [rejeitada.id, perdida.id, fila.id]
        .iter()
        .map(|id| m.documento(*id).resumo.numero)
        .collect();
    assert_eq!(numeros, vec![1, 2, 3]);
}

#[test]
fn notas_do_mes_vao_ao_contador_com_os_xmls() {
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    // Uma nota de teste em homologação, antes de ir para produção: não vai ao contador.
    m.emitir(m.vender(&cen, cen.produto, 1, false));
    assert!(m.transmitir().starts_with("1 autorizada"));
    m.rodar(
        "fiscal.definir_ambiente.v1",
        &DefinirAmbienteFiscal {
            ambiente: AmbienteFiscal::Producao,
        },
    )
    .unwrap();

    // Autorizada e cancelada: o cancelamento guarda o XML do evento.
    let a = m.emitir(m.vender(&cen, cen.produto, 1, false));
    let b = m.emitir(m.vender(&cen, cen.produto, 2, false));
    assert!(m.transmitir().starts_with("2 autorizada"));
    m.rodar(
        "fiscal.cancelar_nfce.v1",
        &CancelarNfce {
            documento: b.id,
            justificativa: "Venda registrada em duplicidade no caixa".into(),
        },
    )
    .unwrap();
    assert!(m.transmitir().contains("1 cancelada"));
    // A rejeitada que não vai sair: inutilizada, com o XML da inutilização.
    let c = m.emitir(m.vender(&cen, cen.sem_ncm, 1, false));
    m.rodar(
        "fiscal.inutilizar_numero.v1",
        &InutilizarNumero {
            documento: c.id,
            justificativa: "Produto sem NCM, venda refeita em outra nota".into(),
        },
    )
    .unwrap();
    assert!(m.transmitir().contains("1 inutilizada"));
    // A resposta se perdeu: a nota assinada fica guardada, e a consulta com ela devolve o
    // nfeProc.
    let d = m.emitir(m.vender(&cen, cen.produto, 1, false));
    m.sim
        .programar(retorno(SituacaoRetorno::Processando, "TIMEOUT"));
    m.transmitir();
    m.tentar_ja();
    assert!(m.transmitir().starts_with("1 autorizada"));
    // E uma rejeitada sem desfecho: o número é um buraco até alguém resolver.
    let e = m.emitir(m.vender(&cen, cen.sem_ncm, 1, false));
    assert_eq!(e.estado, EstadoDocumento::Rejeitada);

    let mes = Data::hoje(Fuso::BRASILIA).competencia();
    let n: NotasDoMes = m.consultar("fiscal.notas_do_mes.v1", &NotasFiscaisDoMes { mes });
    assert_eq!(n.de_homologacao, 1);
    let situacoes: Vec<(u64, SituacaoNoMes)> =
        n.notas.iter().map(|x| (x.numero, x.situacao)).collect();
    assert_eq!(
        situacoes,
        vec![
            (a.numero, SituacaoNoMes::Autorizada),
            (b.numero, SituacaoNoMes::Cancelada),
            (c.numero, SituacaoNoMes::Inutilizada),
            (d.numero, SituacaoNoMes::Autorizada),
        ]
    );
    let cancelada = &n.notas[1];
    assert!(cancelada.xml.as_deref().unwrap().starts_with("<nfeProc"));
    assert!(cancelada
        .xml_evento
        .as_deref()
        .unwrap()
        .starts_with("<procEventoNFe"));
    assert_eq!(
        cancelada.protocolo_evento.as_deref(),
        Some("135260000000001")
    );
    assert_eq!(cancelada.arquivos().len(), 2);
    assert!(n.notas[2]
        .xml_evento
        .as_deref()
        .unwrap()
        .starts_with("<procInutNFe"));
    assert_eq!(n.notas[0].data, Data::hoje(Fuso::BRASILIA));
    // Nenhum XML falta: até a nota confirmada pela consulta tem o seu.
    let confirmada = n.notas[3].xml.as_deref().unwrap();
    assert!(confirmada.starts_with("<nfeProc") && confirmada.contains("<dhEmi>"));
    assert_eq!(n.faltas(), vec![]);
    assert_eq!(n.total_autorizado(), a.total + d.total);
    let sem_desfecho: Vec<Id> = n.sem_desfecho.iter().map(|x| x.id).collect();
    assert_eq!(sem_desfecho, vec![e.id]);

    // O mês anterior não tem nada disso (nem a pendência, criada depois dele).
    let antes: NotasDoMes = m.consultar(
        "fiscal.notas_do_mes.v1",
        &NotasFiscaisDoMes {
            mes: mes.anterior(),
        },
    );
    assert_eq!(antes, NotasDoMes::default());
}

#[test]
fn o_xml_do_cancelamento_que_nao_veio_e_buscado_na_consulta() {
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    m.rodar(
        "fiscal.definir_ambiente.v1",
        &DefinirAmbienteFiscal {
            ambiente: AmbienteFiscal::Producao,
        },
    )
    .unwrap();
    let a = m.emitir(m.vender(&cen, cen.produto, 1, false));
    let b = m.emitir(m.vender(&cen, cen.produto, 2, false));
    assert!(m.transmitir().starts_with("2 autorizada"));
    for doc in [a.id, b.id] {
        m.rodar(
            "fiscal.cancelar_nfce.v1",
            &CancelarNfce {
                documento: doc,
                justificativa: "Venda registrada em duplicidade no caixa".into(),
            },
        )
        .unwrap();
    }
    // a: o provedor (antigo) aceitou o cancelamento sem devolver o XML; b: o cancelamento já
    // estava registrado — a resposta do primeiro pedido se perdeu.
    m.sim.programar(retorno(SituacaoRetorno::Autorizado, "135"));
    m.sim.programar(retorno(SituacaoRetorno::Rejeitado, "573"));
    assert!(m.transmitir().contains("2 cancelada"));
    let resumo: ResumoFiscal = m.consultar("fiscal.resumo_da_fila.v1", &ResumoDaFilaFiscal);
    assert_eq!(resumo.xmls_a_buscar, 2);

    // A consulta das duas: canceladas; a de `a` já traz o XML do cancelamento, a de `b` ainda
    // não (a SEFAZ não tinha) — a busca encerra assim mesmo.
    let chave = |id| m.documento(id).resumo.chave.unwrap();
    let (ca, cb) = (chave(a.id), chave(b.id));
    let evento = |c: &str, protocolo: &str| {
        format!(
            "<procEventoNFe><evento/><retEvento><infEvento><chNFe>{c}</chNFe>\
             <cStat>135</cStat><nProt>{protocolo}</nProt></infEvento></retEvento></procEventoNFe>"
        )
    };
    let cancelada = |c: &str, xml: Option<String>| RetornoSefaz {
        situacao: SituacaoRetorno::Cancelado,
        codigo: "101".into(),
        motivo: "Cancelamento de NF-e homologado".into(),
        chave: Some(c.into()),
        protocolo: Some("143".into()),
        recebido_em: None,
        xml: None,
        xml_assinado: None,
        xml_cancelamento: xml,
        erros: vec![],
        nao_enviado: false,
    };
    m.sim
        .definir_consulta(&ca, cancelada(&ca, Some(evento(&ca, "135260000000011"))));
    m.sim.definir_consulta(&cb, cancelada(&cb, None));
    let r = m.transmitir();
    assert!(r.contains("1 XML recuperado na SEFAZ"), "{r}");
    let mes = Data::hoje(Fuso::BRASILIA).competencia();
    let n: NotasDoMes = m.consultar("fiscal.notas_do_mes.v1", &NotasFiscaisDoMes { mes });
    assert_eq!(
        n.notas[0].xml_evento.as_deref(),
        Some(evento(&ca, "135260000000011").as_str())
    );
    assert_eq!(
        n.notas[0].protocolo_evento.as_deref(),
        Some("135260000000011")
    );
    assert_eq!(n.faltas(), vec![(XmlQueFalta::EventoDeCancelamento, 1)]);
    // A busca encerrou: nada mais na fila (e a vigia não dispara por ela).
    assert_eq!(m.transmitir(), "nada na fila");
    let resumo: ResumoFiscal = m.consultar("fiscal.resumo_da_fila.v1", &ResumoDaFilaFiscal);
    assert_eq!(resumo.xmls_a_buscar, 0);

    // O pacote do contador pede de novo, e agora a SEFAZ tem o de `b`. A mesma chave só é
    // consultada de novo depois de uma hora (a SEFAZ barra consulta repetida).
    m.sim
        .definir_consulta(&cb, cancelada(&cb, Some(evento(&cb, "135260000000012"))));
    let buscando: u32 = m
        .executar("fiscal.buscar_xmls_que_faltam.v1", &BuscarXmlsQueFaltam)
        .unwrap();
    assert_eq!(buscando, 1);
    assert_eq!(m.transmitir(), "nada na fila");
    m.tentar_ja();
    assert!(m.transmitir().contains("1 XML recuperado"));
    let n: NotasDoMes = m.consultar("fiscal.notas_do_mes.v1", &NotasFiscaisDoMes { mes });
    assert_eq!(n.faltas(), vec![]);
    assert_eq!(
        n.notas[1].protocolo_evento.as_deref(),
        Some("135260000000012")
    );
    // Nada mais a buscar.
    let buscando: u32 = m
        .executar("fiscal.buscar_xmls_que_faltam.v1", &BuscarXmlsQueFaltam)
        .unwrap();
    assert_eq!(buscando, 0);
}

#[test]
fn transmitir_sem_permissao_e_recusado() {
    let m = Mundo::novo();
    let mut papel = PapelAuth::novo(m.empresa, "Visitante");
    papel = papel.com_permissao("fiscal.ver");
    let visitante = Sessao::abrir(EmissaoSessao::padrao(
        Id::novo(),
        Id::novo(),
        Escopo::empresa_inteira(m.empresa),
        AutorizacoesEfetivas::consolidar([&papel]),
        Instante::EPOCA,
    ));
    let erro = m
        .desp
        .executar_tarefa(
            TAREFA_TRANSMITIR,
            &visitante,
            &m.amb,
            m.arm.leitor(),
            m.arm.escritor(),
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::SEM_PERMISSAO);
}

#[test]
fn cancela_a_autorizada_e_inutiliza_o_numero_da_rejeitada() {
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    let cancelar = |doc: Id, j: &str| {
        m.executar::<DocumentoResumo>(
            "fiscal.cancelar_nfce.v1",
            &CancelarNfce {
                documento: doc,
                justificativa: j.into(),
            },
        )
    };

    let a = m.emitir(m.vender(&cen, cen.produto, 1, false));
    assert!(m.transmitir().starts_with("1 autorizada"));

    // Justificativa curta é recusada na hora, com o campo marcado.
    let erro = cancelar(a.id, "erro").unwrap_err();
    assert_eq!(erro.campo.as_deref(), Some("justificativa"));
    // O pedido entra na fila; outro pedido em cima é recusado.
    let pedido = cancelar(a.id, "Venda registrada em duplicidade no caixa").unwrap();
    assert_eq!(
        (pedido.estado, pedido.pedido),
        (EstadoDocumento::Autorizada, Some(PedidoDocumento::Cancelar))
    );
    assert!(cancelar(a.id, "Venda registrada em duplicidade no caixa").is_err());
    let saida = m.transmitir();
    assert!(saida.contains("1 cancelada"), "{saida}");
    let d = m.documento(a.id).resumo;
    assert_eq!((d.estado, d.pedido), (EstadoDocumento::Cancelada, None));
    // Cancelada não se cancela de novo.
    assert!(cancelar(a.id, "Venda registrada em duplicidade no caixa").is_err());

    // Fora do prazo: a SEFAZ recusa; a nota continua autorizada, sem o pedido, com o motivo.
    let b = m.emitir(m.vender(&cen, cen.produto, 1, false));
    m.transmitir();
    cancelar(b.id, "Cliente desistiu da compra depois de pagar").unwrap();
    m.sim.programar(retorno(SituacaoRetorno::Rejeitado, "501"));
    assert!(m.transmitir().contains("1 pedido recusado"));
    let d = m.documento(b.id).resumo;
    assert_eq!((d.estado, d.pedido), (EstadoDocumento::Autorizada, None));
    assert!(d.motivo.unwrap().contains("prazo de cancelamento"));

    // A rejeitada que não vai mais sair: inutiliza o número.
    let c = m.emitir(m.vender(&cen, cen.sem_ncm, 1, false));
    assert_eq!(c.estado, EstadoDocumento::Rejeitada);
    let inutilizar = |doc: Id| {
        m.executar::<DocumentoResumo>(
            "fiscal.inutilizar_numero.v1",
            &InutilizarNumero {
                documento: doc,
                justificativa: "Produto sem NCM, venda refeita em outra nota".into(),
            },
        )
    };
    assert!(inutilizar(b.id).is_err(), "autorizada não se inutiliza");
    inutilizar(c.id).unwrap();
    assert!(m.transmitir().contains("1 inutilizada"));
    assert_eq!(
        m.documento(c.id).resumo.estado,
        EstadoDocumento::Inutilizada
    );
}

#[test]
fn venda_estornada_anula_a_nfce_conforme_o_estado() {
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    let estornar = |cupom: Id| -> Option<DocumentoResumo> {
        let _: VendaFoiEstornada = m
            .executar(
                "pdv.estornar_venda.v1",
                &EstornarVenda {
                    cupom,
                    motivo: "Cliente desistiu da compra".into(),
                    autorizado_por: Id::novo(),
                },
            )
            .unwrap();
        m.executar(
            "fiscal.anular_documento_da_venda.v1",
            &AnularDocumentoDaVenda {
                cupom,
                justificativa: "Venda estornada no PDV a pedido do cliente".into(),
            },
        )
        .unwrap()
    };
    let emissoes = || m.sim.emissoes.load(std::sync::atomic::Ordering::SeqCst);

    // Só a venda estornada anula a nota.
    let viva = m.vender(&cen, cen.produto, 1, false);
    let erro = m
        .executar::<Option<DocumentoResumo>>(
            "fiscal.anular_documento_da_venda.v1",
            &AnularDocumentoDaVenda {
                cupom: viva,
                justificativa: "Venda estornada no PDV a pedido do cliente".into(),
            },
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::ESTADO_INVALIDO);
    // Estornada antes de a NFC-e existir: nada a anular, e a nota não nasce mais.
    let sem_nota = m.vender(&cen, cen.produto, 1, false);
    assert!(estornar(sem_nota).is_none());
    assert!(m
        .executar::<DocumentoResumo>(
            "fiscal.emitir_nfce_do_cupom.v1",
            &EmitirNfceDoCupom { cupom: sem_nota },
        )
        .is_err());

    // Autorizada: cancela.
    let a = m.vender(&cen, cen.produto, 1, false);
    let doc_a = m.emitir(a);
    assert!(m.transmitir().starts_with("1 autorizada"));
    let d = estornar(a).unwrap();
    assert!(d.anulada);
    assert_eq!(d.pedido, Some(PedidoDocumento::Cancelar));
    assert!(m.transmitir().contains("1 cancelada"));
    assert_eq!(
        m.documento(doc_a.id).resumo.estado,
        EstadoDocumento::Cancelada
    );

    // Nunca transmitida: inutiliza o número, sem emitir.
    let b = m.vender(&cen, cen.produto, 1, false);
    let doc_b = m.emitir(b);
    let antes = emissoes();
    assert_eq!(
        estornar(b).unwrap().pedido,
        Some(PedidoDocumento::Inutilizar)
    );
    assert!(m.transmitir().contains("1 inutilizada"));
    assert_eq!(
        m.documento(doc_b.id).resumo.estado,
        EstadoDocumento::Inutilizada
    );
    assert_eq!(emissoes(), antes, "não emitiu a nota da venda desfeita");

    // Rejeitada: inutiliza, e não se reenvia mais.
    let c = m.vender(&cen, cen.produto, 1, false);
    let doc_c = m.emitir(c);
    m.sim.programar(retorno(SituacaoRetorno::Rejeitado, "778"));
    assert!(m.transmitir().contains("1 rejeitada"));
    assert_eq!(
        estornar(c).unwrap().pedido,
        Some(PedidoDocumento::Inutilizar)
    );
    assert!(m
        .executar::<DocumentoResumo>(
            "fiscal.reenviar_documento.v1",
            &ReenviarDocumento {
                documento: doc_c.id
            },
        )
        .is_err());
    assert!(m.transmitir().contains("1 inutilizada"));
    assert_eq!(
        m.documento(doc_c.id).resumo.estado,
        EstadoDocumento::Inutilizada
    );

    // Tentada sem resposta (pode ter chegado à SEFAZ): a fila emite primeiro e cancela logo
    // depois — o prazo de 30 minutos conta da autorização.
    m.sim.simular_fora_do_ar(true);
    let e = m.vender(&cen, cen.produto, 1, false);
    let doc_e = m.emitir(e);
    m.transmitir();
    let d = estornar(e).unwrap();
    assert_eq!(
        (d.estado, d.pedido, d.anulada),
        (EstadoDocumento::Pendente, None, true)
    );
    m.sim.simular_fora_do_ar(false);
    m.tentar_ja();
    assert!(m.transmitir().starts_with("1 autorizada"));
    let d = m.documento(doc_e.id).resumo;
    assert_eq!(
        (d.estado, d.pedido),
        (EstadoDocumento::Autorizada, Some(PedidoDocumento::Cancelar))
    );
    assert!(m.transmitir().contains("1 cancelada"));

    // Cancelamento recusado (fora do prazo): a nota segue valendo e o caso fica à vista.
    let f = m.vender(&cen, cen.produto, 1, false);
    let doc_f = m.emitir(f);
    m.transmitir();
    estornar(f);
    m.sim.programar(retorno(SituacaoRetorno::Rejeitado, "501"));
    assert!(m.transmitir().contains("1 pedido recusado"));
    let d = m.documento(doc_f.id).resumo;
    assert_eq!(d.estado, EstadoDocumento::Autorizada);
    assert!(d.anulacao_pendente());
    assert_eq!(
        m.transmitir(),
        "nada na fila",
        "não insiste num cancelamento recusado"
    );
}

#[test]
fn sefaz_fora_a_nota_sai_em_contingencia_e_e_transmitida_quando_ela_volta() {
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    m.sim.simular_sefaz_fora(true);

    // A SEFAZ fora e a API no ar: a nota não chegou, então sai assinada em contingência.
    let venda = m.vender(&cen, cen.produto, 1, false);
    let doc = m.emitir(venda);
    assert!(m.transmitir().contains("1 em contingência"));
    let d = m.documento(doc.id);
    assert_eq!(d.resumo.estado, EstadoDocumento::Contingencia);
    let chave = d.resumo.chave.clone().unwrap();
    assert_eq!(&chave[34..35], "9", "tpEmis 9 na chave");
    assert!(d.resumo.contingencia_em.is_some());
    assert!(d.resumo.prazo_da_contingencia().is_some());
    let xml = d
        .xml_assinado
        .clone()
        .expect("a nota assinada, para o DANFCE");
    assert!(xml.contains("<tpEmis>9</tpEmis>") && xml.contains("<qrCode>"));
    assert!(xml.contains("<xJust>SEFAZ indisponível para autorização"));
    assert_eq!(d.resumo.numero, doc.numero, "o mesmo número");
    let resumo: ResumoFiscal = m.consultar("fiscal.resumo_da_fila.v1", &ResumoDaFilaFiscal);
    assert_eq!(resumo.em_contingencia, 1);
    assert!(resumo.frase().starts_with("1 nota em contingência"));

    // A venda é desfeita enquanto isso: a nota já está com o consumidor — transmite e cancela.
    let _: mod_pdv::VendaFoiEstornada = m
        .executar(
            "pdv.estornar_venda.v1",
            &mod_pdv::EstornarVenda {
                cupom: venda,
                motivo: "Cliente desistiu da compra".into(),
                autorizado_por: Id::novo(),
            },
        )
        .unwrap();
    let anulada: Option<DocumentoResumo> = m
        .executar(
            "fiscal.anular_documento_da_venda.v1",
            &AnularDocumentoDaVenda {
                cupom: venda,
                justificativa: "Venda estornada no PDV a pedido do cliente".into(),
            },
        )
        .unwrap();
    assert_eq!(
        anulada.unwrap().pedido,
        None,
        "espera a contingência se resolver"
    );

    // Outra venda, ainda com a SEFAZ fora; a primeira continua esperando.
    let outra = m.emitir(m.vender(&cen, cen.produto, 2, false));
    m.tentar_ja();
    m.transmitir();
    assert_eq!(
        m.documento(outra.id).resumo.estado,
        EstadoDocumento::Contingencia
    );
    assert_eq!(
        m.documento(doc.id).resumo.estado,
        EstadoDocumento::Contingencia
    );
    assert_eq!(
        m.sim
            .contingencias
            .load(std::sync::atomic::Ordering::SeqCst),
        2
    );

    // A SEFAZ volta: o mesmo XML é transmitido e autorizado, com a mesma chave; a anulada vai
    // ao cancelamento.
    m.sim.simular_sefaz_fora(false);
    m.tentar_ja();
    assert!(m.transmitir().starts_with("2 autorizada"));
    let d = m.documento(doc.id);
    assert_eq!(d.resumo.chave.as_deref(), Some(chave.as_str()));
    assert!(d.xml.unwrap().starts_with("<nfeProc"));
    assert!(
        d.xml_assinado.is_none(),
        "o nfeProc substitui a nota assinada"
    );
    assert_eq!(d.resumo.pedido, Some(PedidoDocumento::Cancelar));
    m.tentar_ja();
    assert!(m.transmitir().contains("1 cancelada"));
    assert_eq!(
        m.documento(outra.id).resumo.estado,
        EstadoDocumento::Autorizada
    );

    // A API fora do ar (não só a SEFAZ): sem quem assine, a nota espera na fila.
    m.sim.simular_fora_do_ar(true);
    let sem_api = m.emitir(m.vender(&cen, cen.produto, 1, false));
    m.transmitir();
    assert_eq!(
        m.documento(sem_api.id).resumo.estado,
        EstadoDocumento::Pendente
    );
}

#[test]
fn a_nfce_leva_os_tributos_aproximados_da_tabela_do_ibpt_ou_os_padrao() {
    use mod_fiscal::tributos_aproximados::{
        Aliquotas, DefinirTributosPadrao, ImportarTabelaIbpt, Situacao, SituacaoTributosAproximados,
    };
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    let info = |doc: Id| {
        m.documento(doc)
            .nota
            .unwrap()
            .informacoes
            .unwrap_or_default()
    };

    // Sem tabela nem padrão: a nota sai sem o texto.
    let sem = m.emitir(m.vender(&cen, cen.produto, 1, false));
    assert!(!info(sem.id).contains("Trib. aprox."));

    // A tabela do IBPT: o NCM do produto a 13,45% federal e 18% estadual.
    let csv = "codigo;ex;tipo;descricao;nacionalfederal;importadosfederal;estadual;municipal;\
               vigenciainicio;vigenciafim;chave;versao;fonte\n\
               39269090;;0;Outras obras de plástico;13.45;17.95;18.00;0.00;01/12/2026;31/01/2027;\
               A1B2C3;26.1.A;IBPTax\n";
    m.rodar(
        "fiscal.importar_tabela_ibpt.v1",
        &ImportarTabelaIbpt { csv: csv.into() },
    )
    .unwrap();
    let s: Situacao = m.consultar(
        "fiscal.tributos_aproximados.v1",
        &SituacaoTributosAproximados,
    );
    assert_eq!((s.versao.as_deref(), s.linhas), (Some("26.1.A"), 1));
    let com = m.emitir(m.vender(&cen, cen.produto, 1, false));
    let texto = info(com.id);
    assert!(texto.contains("Trib. aprox.: R$"), "{texto}");
    assert!(texto.contains("Fonte: IBPT 26.1.A A1B2C3."), "{texto}");
    let total = com.total;
    let federal = total.aplicar(
        cardeal_kernel::Percentual::milesimos(13_450),
        cardeal_kernel::Arredondamento::MeioAcima,
    );
    assert!(
        texto.contains(&format!("{} Federal", federal.formatar_com_simbolo())),
        "{texto} / total {total:?}"
    );

    // NCM fora da tabela: o padrão da empresa, com a fonte dita.
    m.rodar(
        "fiscal.definir_tributos_padrao.v1",
        &DefinirTributosPadrao {
            padrao: Some(Aliquotas {
                federal_nacional: cardeal_kernel::Percentual::pontos(4),
                federal_importado: cardeal_kernel::Percentual::pontos(4),
                estadual: cardeal_kernel::Percentual::pontos(2),
                municipal: cardeal_kernel::Percentual::ZERO,
            }),
        },
    )
    .unwrap();
    m.rodar(
        "fiscal.importar_tabela_ibpt.v1",
        &ImportarTabelaIbpt {
            csv: csv.replace("39269090", "85171231"),
        },
    )
    .unwrap();
    let padrao = m.emitir(m.vender(&cen, cen.produto, 1, false));
    assert!(
        info(padrao.id).contains("Fonte: estimativa da empresa."),
        "{}",
        info(padrao.id)
    );
}

#[test]
fn sem_internet_a_nfce_sai_em_contingencia_assinada_no_cardeal_e_vai_quando_a_rede_volta() {
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    m.sim.simular_sem_conexao(true);

    // O caixa sem internet: nem a API é alcançada — o pedido com certeza não saiu, então as
    // duas vendas saem em contingência numa rodada só, sem tentar a rede de novo.
    let a = m.emitir(m.vender(&cen, cen.produto, 1, false));
    let b = m.emitir(m.vender(&cen, cen.produto, 2, false));
    let resumo = m.transmitir();
    assert!(resumo.contains("2 em contingência"), "{resumo}");
    for doc in [&a, &b] {
        let d = m.documento(doc.id);
        assert_eq!(d.resumo.estado, EstadoDocumento::Contingencia);
        assert_eq!(&d.resumo.chave.as_deref().unwrap()[34..35], "9");
        assert_eq!(d.resumo.numero, doc.numero, "o mesmo número");
        let xml = d.xml_assinado.expect("a nota assinada, para o DANFCE");
        assert!(
            xml.contains("<xJust>SEFAZ indisponível para autorização: sem conexão com a internet"),
            "{xml}"
        );
    }
    assert_eq!(
        m.sim
            .contingencias
            .load(std::sync::atomic::Ordering::SeqCst),
        2
    );

    // Ainda sem rede, a transmissão espera, sem gastar nada.
    m.tentar_ja();
    m.transmitir();
    assert_eq!(
        m.documento(a.id).resumo.estado,
        EstadoDocumento::Contingencia
    );

    // A rede volta: o mesmo XML vai e é autorizado.
    m.sim.simular_sem_conexao(false);
    m.tentar_ja();
    assert!(m.transmitir().starts_with("2 autorizada"));
    assert_eq!(m.documento(b.id).resumo.estado, EstadoDocumento::Autorizada);
}

#[test]
fn a_nota_que_ficou_sem_resposta_nao_vai_em_contingencia_sem_internet() {
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);

    // A API conectou e não respondeu: a nota pode ter chegado à SEFAZ.
    m.sim.simular_fora_do_ar(true);
    let doc = m.emitir(m.vender(&cen, cen.produto, 1, false));
    m.transmitir();
    assert_eq!(m.documento(doc.id).resumo.estado, EstadoDocumento::Pendente);

    // Depois, sem internet: outra nota com o mesmo número em contingência seria duplicidade —
    // esta espera a rede. Uma venda nova, que nunca saiu, vai em contingência.
    m.sim.simular_fora_do_ar(false);
    m.sim.simular_sem_conexao(true);
    let nova = m.emitir(m.vender(&cen, cen.produto, 2, false));
    m.tentar_ja();
    m.transmitir();
    assert_eq!(m.documento(doc.id).resumo.estado, EstadoDocumento::Pendente);
    assert_eq!(
        m.documento(nova.id).resumo.estado,
        EstadoDocumento::Contingencia
    );
    assert_eq!(
        m.sim
            .contingencias
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );

    // A rede volta: a que esperou é emitida normalmente.
    m.sim.simular_sem_conexao(false);
    m.tentar_ja();
    m.transmitir();
    assert_eq!(
        m.documento(doc.id).resumo.estado,
        EstadoDocumento::Autorizada
    );
}

#[test]
fn cada_caixa_numera_na_sua_serie() {
    use mod_fiscal::{DefinirSerieDoTerminal, SeriesDosTerminais};
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    let (caixa1, caixa2) = (Id::novo(), Id::novo());
    let definir = |terminal: Id, nome: &str, serie: Option<u32>, proximo: Option<u64>| {
        m.executar::<Vec<SerieDoTerminal>>(
            "fiscal.definir_serie_do_terminal.v1",
            &DefinirSerieDoTerminal {
                terminal,
                nome: nome.into(),
                serie,
                proximo_numero: proximo,
            },
        )
    };
    // A série da empresa (1) é a dos caixas sem série própria: não vira de um terminal.
    let erro = definir(caixa2, "Caixa 2", Some(1), None).unwrap_err();
    assert_eq!(erro.campo.as_deref(), Some("serie"));
    assert!(
        erro.mensagem.contains("é a da empresa"),
        "{}",
        erro.mensagem
    );
    // O caixa 2 na série 2, começando do 100 (a série já tinha sido usada em outro sistema).
    let series = definir(caixa2, " Caixa 2 ", Some(2), Some(100)).unwrap();
    assert_eq!(
        series,
        vec![SerieDoTerminal {
            terminal: caixa2,
            nome: "Caixa 2".into(),
            serie: 2,
            proximo_numero: 100,
        }]
    );
    // A série é de um terminal só; e a da empresa não pode virar a de um terminal.
    let erro = definir(Id::novo(), "Caixa 3", Some(2), None).unwrap_err();
    assert!(
        erro.mensagem.contains("já é do Caixa 2"),
        "{}",
        erro.mensagem
    );
    let erro = m
        .executar::<mod_fiscal::ConfiguracaoNfce>(
            "fiscal.configurar_nfce.v1",
            &ConfigurarNfce {
                emitir_nas_vendas: true,
                emitir_nas_os: false,
                serie: 2,
                proximo_numero: 1,
                csc_id: "000001".into(),
                csc_token: None,
            },
        )
        .unwrap_err();
    assert!(
        erro.mensagem.contains("é a do Caixa 2"),
        "{}",
        erro.mensagem
    );

    // As vendas: o caixa 2 na série 2 (100, 101); o caixa 1, sem série própria, na da empresa.
    let nota = |terminal| m.emitir(m.vender_no(terminal, &cen, cen.produto, 1, false));
    let a = nota(caixa2);
    let b = nota(caixa1);
    let c = nota(caixa2);
    assert_eq!((a.serie, a.numero), (2, 100));
    assert_eq!((b.serie, b.numero), (1, 1));
    assert_eq!((c.serie, c.numero), (2, 101));
    assert!(m.transmitir().starts_with("3 autorizada"));
    let series: Vec<SerieDoTerminal> =
        m.consultar("fiscal.series_dos_terminais.v1", &SeriesDosTerminais);
    assert_eq!(series[0].proximo_numero, 102);

    // Sem série própria de novo: volta à da empresa.
    assert!(definir(caixa2, "", None, None).unwrap().is_empty());
    let d = nota(caixa2);
    assert_eq!((d.serie, d.numero), (1, 2));
}

#[test]
fn a_nota_sem_resposta_ganha_substituta_em_contingencia() {
    use EstadoDocumento::{Autorizada, Cancelada, Contingencia, Incerta, Inutilizada};
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    let rodadas = |n: usize| {
        for _ in 0..n {
            m.tentar_ja();
            m.transmitir();
        }
    };
    let da_venda = |cupom: Id| -> Option<DocumentoResumo> {
        m.consultar(
            "fiscal.documento_da_venda.v1",
            &mod_fiscal::DocumentoDaVenda { cupom },
        )
    };

    // A resposta da emissão se perde (o simulador lembra da nota como autorizada).
    let venda = m.vender(&cen, cen.produto, 1, false);
    let a = m.emitir(venda);
    m.sim.programar(retorno(SituacaoRetorno::Erro, "TIMEOUT"));
    m.transmitir();
    assert_eq!(m.documento(a.id).resumo.estado, Incerta);
    // A SEFAZ cai: a consulta não responde, e o cliente ainda está no balcão — a substituta.
    m.sim.simular_sefaz_fora(true);
    m.tentar_ja();
    assert!(
        m.transmitir().contains("1 sem resposta substituída"),
        "a consulta sem resultado pede a substituta"
    );
    let b_id = m
        .documento(a.id)
        .resumo
        .substituida_por
        .expect("a substituta");
    assert_eq!(
        da_venda(venda).unwrap().id,
        b_id,
        "a nota da venda agora é a substituta"
    );
    rodadas(1);
    let b = m.documento(b_id).resumo;
    assert_eq!((b.estado, b.substitui), (Contingencia, Some(a.id)));
    assert_eq!((b.numero, b.total), (a.numero + 1, a.total));
    assert_eq!(&b.chave.unwrap()[34..35], "9");
    // Uma substituta só, por mais que a consulta siga sem resposta.
    rodadas(2);
    assert_eq!(
        m.sim
            .contingencias
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );

    // A SEFAZ volta: a substituta é autorizada; a original, achada autorizada, é cancelada por
    // substituição — depois de a substituta estar autorizada.
    m.sim.simular_sefaz_fora(false);
    rodadas(3);
    assert_eq!(m.documento(b_id).resumo.estado, Autorizada);
    let a_fim = m.documento(a.id).resumo;
    assert_eq!(a_fim.estado, Cancelada, "{:?}", a_fim.motivo);
    assert_eq!(a_fim.pedido, None);

    // Outra: a original não chegou à SEFAZ (217). Não é emitida de novo; o número é inutilizado.
    let venda = m.vender(&cen, cen.produto, 1, false);
    let c = m.emitir(venda);
    m.sim.programar(retorno(SituacaoRetorno::Erro, "TIMEOUT"));
    m.transmitir();
    let chave_c = m.documento(c.id).resumo.chave.unwrap();
    m.sim.simular_sefaz_fora(true);
    rodadas(2);
    let d_id = m
        .documento(c.id)
        .resumo
        .substituida_por
        .expect("a substituta");
    let mut nao_consta = retorno(SituacaoRetorno::Rejeitado, "217");
    nao_consta.chave = Some(chave_c.clone());
    m.sim.definir_consulta(&chave_c, nao_consta);
    let emissoes = m.sim.emissoes.load(std::sync::atomic::Ordering::SeqCst);
    m.sim.simular_sefaz_fora(false);
    rodadas(3);
    assert_eq!(m.documento(d_id).resumo.estado, Autorizada);
    let c_fim = m.documento(c.id).resumo;
    assert_eq!(c_fim.estado, Inutilizada, "{:?}", c_fim.motivo);
    assert_eq!(
        m.sim.emissoes.load(std::sync::atomic::Ordering::SeqCst),
        emissoes,
        "a original não foi emitida de novo"
    );
}

#[test]
fn o_pedido_faturado_vira_nfe_com_destinatario_e_duplicatas() {
    use mod_fiscal::{ConfiguracaoNfe, ConfigurarNfe, DocumentoDoPedido, EmitirNfeDoPedido};
    use mod_vendas::{
        AdicionarItemPedido, ConfirmarPedido, CriarPedido, FaturarPedido, ItemFoiAdicionado,
        PedidoCriado, PedidoFoiFaturado,
    };
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    // A NF-e numera na sua série, separada da NFC-e.
    let cfg: ConfiguracaoNfe = m
        .executar(
            "fiscal.configurar_nfe.v1",
            &ConfigurarNfe {
                serie: 2,
                proximo_numero: 50,
            },
        )
        .unwrap();
    assert_eq!((cfg.serie, cfg.proximo_numero), (2, 50));
    let pedido_faturado = |a_vista: bool| -> Id {
        let p: PedidoCriado = m
            .executar(
                "vendas.criar_pedido.v1",
                &CriarPedido {
                    cliente: cen.cliente,
                    vendedor: Id::novo(),
                    condicao_pagamento: Id::novo(),
                    tabela_preco: cen.tabela,
                    local_expedicao: cen.local,
                },
            )
            .unwrap();
        let _: ItemFoiAdicionado = m
            .executar(
                "vendas.adicionar_item_pedido.v1",
                &AdicionarItemPedido {
                    pedido: p.pedido,
                    produto: cen.produto,
                    variacao: None,
                    quantidade: Quantidade::unidades(2),
                    desconto_percentual: Percentual::ZERO,
                },
            )
            .unwrap();
        m.rodar(
            "vendas.confirmar_pedido.v1",
            &ConfirmarPedido { pedido: p.pedido },
        )
        .unwrap();
        let _: PedidoFoiFaturado = m
            .executar(
                "vendas.faturar_pedido.v1",
                &FaturarPedido {
                    pedido: p.pedido,
                    a_vista,
                },
            )
            .unwrap();
        p.pedido
    };
    let emitir = |pedido: Id| -> DocumentoResumo {
        m.executar(
            "fiscal.emitir_nfe_do_pedido.v1",
            &EmitirNfeDoPedido { pedido },
        )
        .unwrap()
    };

    // O cliente sem endereço: a nota nasce rejeitada, com o que corrigir.
    let sem_endereco = pedido_faturado(false);
    let d = emitir(sem_endereco);
    assert_eq!(d.estado, EstadoDocumento::Rejeitada);
    assert!(d.motivo.unwrap().contains("sem endereço"));

    // Com o endereço (em Caxias do Sul — o código IBGE sai pelo nome), a prazo.
    m.rodar(
        "clientes.adicionar_endereco.v1",
        &mod_clientes::AdicionarEndereco {
            pessoa: cen.cliente,
            tipo: mod_clientes::TipoEndereco::Residencial,
            logradouro: "Rua Sinimbu".into(),
            numero: "100".into(),
            complemento: None,
            bairro: "Centro".into(),
            cidade: "caxias do sul".into(),
            uf: "RS".into(),
            cep: "95020000".into(),
            principal: true,
        },
    )
    .unwrap();
    let a_prazo = pedido_faturado(false);
    let doc = emitir(a_prazo);
    assert_eq!(doc.estado, EstadoDocumento::Pendente, "{:?}", doc.motivo);
    assert_eq!(
        (doc.modelo, doc.serie, doc.numero),
        (mod_fiscal::ModeloFiscal::Nfe, 2, 51)
    );
    let nfe = m.documento(doc.id).nfe.expect("a NF-e guardada");
    assert_eq!(nfe.destinatario.endereco.codigo_municipio, "4305108");
    assert_eq!(nfe.destinatario.endereco.municipio, "Caxias do Sul");
    assert_eq!(
        nfe.destinatario.indicador_ie,
        cardeal_fiscal::IndicadorIe::NaoContribuinte
    );
    assert!(nfe.consumidor_final && nfe.a_prazo);
    assert_eq!(nfe.duplicatas.len(), 1);
    assert_eq!(nfe.duplicatas[0].valor, nfe.total());
    assert_eq!(nfe.itens[0].cfop, "5102", "dentro do RS");
    // Repetir devolve o mesmo documento; a fila autoriza, com a chave do modelo 55.
    assert_eq!(emitir(a_prazo).id, doc.id);
    assert!(m.transmitir().contains("autorizada"));
    let autorizada = m.documento(doc.id).resumo;
    assert_eq!(autorizada.estado, EstadoDocumento::Autorizada);
    assert_eq!(&autorizada.chave.unwrap()[20..22], "55");
    let do_pedido: Option<DocumentoResumo> = m.consultar(
        "fiscal.documento_do_pedido.v1",
        &DocumentoDoPedido { pedido: a_prazo },
    );
    assert_eq!(do_pedido.unwrap().id, doc.id);

    // À vista: sem duplicatas. E a NFC-e segue na série dela.
    let a_vista = emitir(pedido_faturado(true));
    let nfe = m.documento(a_vista.id).nfe.unwrap();
    assert!(!nfe.a_prazo && nfe.duplicatas.is_empty());
    assert_eq!(a_vista.numero, 52);
    let nfce = m.emitir(m.vender(&cen, cen.produto, 1, false));
    assert_eq!(
        (nfce.modelo, nfce.numero),
        (mod_fiscal::ModeloFiscal::Nfce, 1)
    );

    // A rejeitada se reenvia depois de corrigir o cadastro: mesmo número, agora pendente.
    let de_novo: DocumentoResumo = m
        .executar(
            "fiscal.reenviar_documento.v1",
            &ReenviarDocumento { documento: d.id },
        )
        .unwrap();
    assert_eq!(de_novo.estado, EstadoDocumento::Pendente);

    // A autorizadora da UF fora: a NF-e espera enquanto a SEFAZ não ativa a SVC...
    m.sim.simular_sefaz_fora(true);
    let na_svc = emitir(pedido_faturado(true));
    m.tentar_ja();
    m.transmitir();
    let d = m.documento(na_svc.id).resumo;
    assert_eq!(d.estado, EstadoDocumento::Pendente);
    assert!(
        d.motivo
            .as_deref()
            .unwrap_or("")
            .contains("a SVC não está ativa"),
        "{:?}",
        d.motivo
    );
    assert_eq!(
        m.sim
            .emissoes_em_svc
            .load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    // ...e sai pela SVC quando ela é ativada: outra chave, com o tpEmis 6, o mesmo número.
    m.sim.simular_svc(true);
    m.tentar_ja();
    m.transmitir();
    let d = m.documento(na_svc.id).resumo;
    assert_eq!(d.estado, EstadoDocumento::Autorizada, "{:?}", d.motivo);
    assert_eq!(
        &d.chave.as_deref().unwrap()[34..35],
        "6",
        "tpEmis 6 (SVC-AN)"
    );
    assert_eq!(d.numero, na_svc.numero);
    assert!(d.motivo.unwrap().contains("contingência SVC"));
    m.sim.simular_svc(false);
    m.sim.simular_sefaz_fora(false);
}

#[test]
fn a_nfe_do_pedido_leva_a_transportadora_do_cadastro_e_os_volumes() {
    use mod_fiscal::{DefinirTransporteDoPedido, EmitirNfeDoPedido, TransporteDaNota};
    use mod_vendas::{
        AdicionarItemPedido, ConfirmarPedido, CriarPedido, FaturarPedido, ItemFoiAdicionado,
        PedidoCriado, PedidoFoiFaturado,
    };
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    let endereco = |pessoa: Id, cidade: &str, uf: &str| {
        m.rodar(
            "clientes.adicionar_endereco.v1",
            &mod_clientes::AdicionarEndereco {
                pessoa,
                tipo: mod_clientes::TipoEndereco::Comercial,
                logradouro: "Rua Coronel Pedro Benedet".into(),
                numero: "1500".into(),
                complemento: None,
                bairro: "Centro".into(),
                cidade: cidade.into(),
                uf: uf.into(),
                cep: "89801000".into(),
                principal: true,
            },
        )
        .unwrap();
    };
    endereco(cen.cliente, "caxias do sul", "RS");
    let p: PedidoCriado = m
        .executar(
            "vendas.criar_pedido.v1",
            &CriarPedido {
                cliente: cen.cliente,
                vendedor: Id::novo(),
                condicao_pagamento: Id::novo(),
                tabela_preco: cen.tabela,
                local_expedicao: cen.local,
            },
        )
        .unwrap();
    let _: ItemFoiAdicionado = m
        .executar(
            "vendas.adicionar_item_pedido.v1",
            &AdicionarItemPedido {
                pedido: p.pedido,
                produto: cen.produto,
                variacao: None,
                quantidade: Quantidade::unidades(2),
                desconto_percentual: Percentual::ZERO,
            },
        )
        .unwrap();
    m.rodar(
        "vendas.confirmar_pedido.v1",
        &ConfirmarPedido { pedido: p.pedido },
    )
    .unwrap();
    let _: PedidoFoiFaturado = m
        .executar(
            "vendas.faturar_pedido.v1",
            &FaturarPedido {
                pedido: p.pedido,
                a_vista: true,
            },
        )
        .unwrap();
    let definir = |t: TransporteDaNota| -> Vec<String> {
        m.executar(
            "fiscal.definir_transporte_do_pedido.v1",
            &DefinirTransporteDoPedido {
                pedido: p.pedido,
                transporte: t,
            },
        )
        .unwrap()
    };
    let caixas = vec![cardeal_fiscal::Volume {
        quantidade: 12,
        especie: "CAIXA".into(),
        marca: Some("ECORA".into()),
        numeracao: Some("1 a 12".into()),
        peso_liquido: Some("48,5".parse().unwrap()),
        peso_bruto: Some("52,75".parse().unwrap()),
    }];

    // FOB sem transportadora nem volumes: as duas coisas faltam.
    let falta = definir(TransporteDaNota {
        modalidade: cardeal_fiscal::ModalidadeFrete::PorContaDoDestinatario,
        ..TransporteDaNota::default()
    });
    assert_eq!(falta.len(), 2, "{falta:?}");

    // A transportadora do cadastro, ainda sem endereço.
    let tr: mod_clientes::PessoaCadastrada = m
        .executar(
            "clientes.criar_pessoa.v1",
            &mod_clientes::CriarPessoa {
                tipo: mod_clientes::TipoPessoa::Juridica,
                nome: "Transportes Exemplo Ltda".into(),
                nome_fantasia: None,
                papel_inicial: mod_clientes::Papel::Transportadora,
                documento_tipo: Some(mod_clientes::TipoDocumento::Cnpj),
                documento_numero: Some("11.444.777/0001-61".into()),
                data_nascimento: None,
                endereco: None,
                contato: None,
            },
        )
        .unwrap();
    let fob = TransporteDaNota {
        modalidade: cardeal_fiscal::ModalidadeFrete::PorContaDoDestinatario,
        transportadora: Some(tr.pessoa),
        volumes: caixas,
    };
    let falta = definir(fob.clone());
    assert!(
        falta.len() == 1 && falta[0].contains("sem endereço"),
        "{falta:?}"
    );
    endereco(tr.pessoa, "Chapecó", "SC");
    assert!(definir(fob.clone()).is_empty());

    let doc: DocumentoResumo = m
        .executar(
            "fiscal.emitir_nfe_do_pedido.v1",
            &EmitirNfeDoPedido { pedido: p.pedido },
        )
        .unwrap();
    assert_eq!(doc.estado, EstadoDocumento::Pendente, "{:?}", doc.motivo);
    let t = m.documento(doc.id).nfe.expect("NF-e").transporte;
    assert_eq!(t.modalidade.codigo(), "1");
    let transportadora = t.transportadora.expect("transportadora");
    assert_eq!(
        transportadora.documento,
        cardeal_fiscal::DocumentoTransportadora::Cnpj(
            cardeal_kernel::Cnpj::novo("11444777000161").unwrap()
        )
    );
    assert_eq!(
        (transportadora.municipio.as_str(), transportadora.uf.sigla()),
        ("Chapecó", "SC")
    );
    assert_eq!(
        transportadora.endereco.as_deref(),
        Some("Rua Coronel Pedro Benedet, 1500 - Centro")
    );
    assert_eq!(t.volumes[0].quantidade, 12);
    // A nota foi para a fila: o transporte não muda mais.
    let r: Result<Vec<String>, _> = m.executar(
        "fiscal.definir_transporte_do_pedido.v1",
        &DefinirTransporteDoPedido {
            pedido: p.pedido,
            transporte: fob,
        },
    );
    assert!(r.is_err());
}

#[test]
fn a_nfe_autorizada_recebe_cartas_de_correcao_pela_fila() {
    use mod_fiscal::correcao::{
        CartaDeCorrecao, CartasDeCorrecao, EmitirCartaDeCorrecao, EstadoCarta,
    };
    use mod_vendas::{
        AdicionarItemPedido, ConfirmarPedido, CriarPedido, FaturarPedido, ItemFoiAdicionado,
        PedidoCriado, PedidoFoiFaturado,
    };
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    m.rodar(
        "fiscal.definir_ambiente.v1",
        &DefinirAmbienteFiscal {
            ambiente: AmbienteFiscal::Producao,
        },
    )
    .unwrap();
    m.rodar(
        "clientes.adicionar_endereco.v1",
        &mod_clientes::AdicionarEndereco {
            pessoa: cen.cliente,
            tipo: mod_clientes::TipoEndereco::Residencial,
            logradouro: "Rua Sinimbu".into(),
            numero: "100".into(),
            complemento: None,
            bairro: "Centro".into(),
            cidade: "Caxias do Sul".into(),
            uf: "RS".into(),
            cep: "95020000".into(),
            principal: true,
        },
    )
    .unwrap();
    let p: PedidoCriado = m
        .executar(
            "vendas.criar_pedido.v1",
            &CriarPedido {
                cliente: cen.cliente,
                vendedor: Id::novo(),
                condicao_pagamento: Id::novo(),
                tabela_preco: cen.tabela,
                local_expedicao: cen.local,
            },
        )
        .unwrap();
    let _: ItemFoiAdicionado = m
        .executar(
            "vendas.adicionar_item_pedido.v1",
            &AdicionarItemPedido {
                pedido: p.pedido,
                produto: cen.produto,
                variacao: None,
                quantidade: Quantidade::unidades(1),
                desconto_percentual: Percentual::ZERO,
            },
        )
        .unwrap();
    m.rodar(
        "vendas.confirmar_pedido.v1",
        &ConfirmarPedido { pedido: p.pedido },
    )
    .unwrap();
    let _: PedidoFoiFaturado = m
        .executar(
            "vendas.faturar_pedido.v1",
            &FaturarPedido {
                pedido: p.pedido,
                a_vista: true,
            },
        )
        .unwrap();
    let nfe: DocumentoResumo = m
        .executar(
            "fiscal.emitir_nfe_do_pedido.v1",
            &mod_fiscal::EmitirNfeDoPedido { pedido: p.pedido },
        )
        .unwrap();
    assert!(m.transmitir().contains("1 autorizada"));
    let carta = |documento: Id, texto: &str| {
        m.executar::<CartaDeCorrecao>(
            "fiscal.emitir_carta_de_correcao.v1",
            &EmitirCartaDeCorrecao {
                documento,
                texto: texto.into(),
            },
        )
    };
    let cartas = || -> Vec<CartaDeCorrecao> {
        m.consultar(
            "fiscal.cartas_de_correcao.v1",
            &CartasDeCorrecao { documento: nfe.id },
        )
    };
    // O texto curto e a NFC-e: recusados na hora.
    assert_eq!(
        carta(nfe.id, "curto").unwrap_err().campo.as_deref(),
        Some("texto")
    );
    let nfce = m.emitir(m.vender(&cen, cen.produto, 1, false));
    assert!(carta(nfce.id, "Corrige o nome do consumidor")
        .unwrap_err()
        .mensagem
        .contains("NFC-e não tem carta"));

    // A primeira: na fila, uma por vez.
    let primeira = carta(nfe.id, "Corrige o bairro do destinatário para Centro").unwrap();
    assert_eq!(
        (primeira.sequencia, primeira.estado),
        (1, EstadoCarta::Pendente)
    );
    assert!(carta(nfe.id, "Outra correção qualquer aqui")
        .unwrap_err()
        .mensagem
        .contains("esperando a SEFAZ"));
    let resumo: ResumoFiscal = m.consultar("fiscal.resumo_da_fila.v1", &ResumoDaFilaFiscal);
    assert_eq!(resumo.cartas_pendentes, 1);
    assert!(m.transmitir().contains("1 carta de correção registrada"));
    let registrada = &cartas()[0];
    assert_eq!(registrada.estado, EstadoCarta::Registrada);
    assert!(registrada.protocolo.is_some() && registrada.registrada_em.is_some());

    // A segunda recusada não gasta a sequência: a terceira volta a ser a 2.
    m.sim.programar(retorno(SituacaoRetorno::Rejeitado, "501"));
    assert_eq!(
        carta(nfe.id, "Corrige o complemento do endereço")
            .unwrap()
            .sequencia,
        2
    );
    assert!(m.transmitir().contains("1 recusada"));
    assert_eq!(cartas()[0].estado, EstadoCarta::Recusada);
    assert!(cartas()[0].motivo.is_some());
    assert_eq!(
        carta(nfe.id, "Corrige o complemento do endereço, de novo")
            .unwrap()
            .sequencia,
        2
    );
    m.transmitir();

    // No pacote do contador do mês: as duas registradas, pelo mês do registro.
    let mes = Data::hoje(Fuso::BRASILIA).competencia();
    let notas: NotasDoMes = m.consultar("fiscal.notas_do_mes.v1", &NotasFiscaisDoMes { mes });
    assert_eq!(notas.cartas.len(), 2);
    let (arquivo, xml) = notas.cartas[0].arquivo();
    assert!(
        arquivo.starts_with("Saidas/NF-e/CartasDeCorrecao/110110"),
        "{arquivo}"
    );
    assert!(arquivo.ends_with("01-procEventoNFe.xml"), "{arquivo}");
    assert!(xml.contains("<tpEvento>110110</tpEvento>"));
}

#[test]
fn a_devolucao_de_compra_vira_nfe_que_se_remonta_e_transmite() {
    use cardeal_fiscal::{DevolucaoDoItem, FinalidadeNfe};
    use mod_fiscal::devolucao_compra::{
        emitir_nfe_de_devolucao_comum, DadosDaDevolucao, DocumentoDaDevolucao, ItemDevolvidoNaNota,
    };
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    m.rodar(
        "clientes.adicionar_endereco.v1",
        &mod_clientes::AdicionarEndereco {
            pessoa: cen.cliente,
            tipo: mod_clientes::TipoEndereco::Comercial,
            logradouro: "Rua Sinimbu".into(),
            numero: "100".into(),
            complemento: None,
            bairro: "Centro".into(),
            cidade: "Caxias do Sul".into(),
            uf: "RS".into(),
            cep: "95020000".into(),
            principal: true,
        },
    )
    .unwrap();
    let devolucao = Id::novo();
    let fornecedor = cen.cliente;
    let mut dados = DadosDaDevolucao {
        chave_da_compra: None,
        numero_da_compra: "4600".into(),
        serie_da_compra: "1".into(),
        emissao_da_compra: Data::de_ymd(2026, 9, 1).unwrap(),
        motivo: "Produto com a embalagem avariada".into(),
        itens: vec![ItemDevolvidoNaNota {
            produto: cen.produto,
            ncm: String::new(),
            quantidade: Quantidade::unidades(4),
            valor_unitario: Preco::de_str("4").unwrap(),
            valor_bruto: Dinheiro::reais(16),
            desconto: Dinheiro::ZERO,
            origem: 0,
            icms: Some((Dinheiro::reais(20), Percentual::de_str("12").unwrap())),
            com_st: true,
            devolvido: DevolucaoDoItem {
                modalidade_st: Some("4".into()),
                base_st: Dinheiro::reais(28),
                aliquota_st: Some(Percentual::de_str("17").unwrap()),
                valor_st: Dinheiro::centavos(236),
                percentual_devolvido: Percentual::de_str("40").unwrap(),
                ipi_devolvido: Dinheiro::centavos(80),
                frete: Dinheiro::reais(4),
                ..DevolucaoDoItem::default()
            },
        }],
    };
    let emitir = |d: &DadosDaDevolucao| -> DocumentoResumo {
        let ctx = cardeal_modkit::Ctx::de_sessao(&m.sessao, &m.amb);
        let d = d.clone();
        m.arm
            .escritor()
            .executar(
                ContextoEscrita::novo(m.empresa, Id::novo(), Id::novo(), Id::novo()),
                move |uow| {
                    emitir_nfe_de_devolucao_comum(devolucao, fornecedor, &d, &ctx, uow)
                        .map_err(ErroArmazenamento::Dominio)
                },
            )
            .unwrap()
            .valor
    };

    // A nota de compra lançada à mão (sem chave): rejeitada já, com o porquê.
    let rejeitada = emitir(&dados);
    assert_eq!(rejeitada.estado, EstadoDocumento::Rejeitada);
    assert!(rejeitada
        .motivo
        .as_deref()
        .is_some_and(|m| m.contains("4600/1 não tem chave de acesso")));
    // Pelas Notas fiscais não se reenvia: é pela devolução.
    let reenvio: Result<DocumentoResumo, _> = m.executar(
        "fiscal.reenviar_documento.v1",
        &ReenviarDocumento {
            documento: rejeitada.id,
        },
    );
    assert!(reenvio.unwrap_err().mensagem.contains("em Compras"));
    // A rejeitada já guarda de onde veio o CFOP (a operação 120, interna com ST).
    let trilha = |doc: Id| -> Vec<mod_fiscal::LinhaDaTrilha> {
        m.consultar(
            "fiscal.trilha_do_documento.v1",
            &mod_fiscal::TrilhaDoDocumento { documento: doc },
        )
    };
    let antes = trilha(rejeitada.id);
    assert_eq!(antes.len(), 1, "{antes:?}");
    assert_eq!(antes[0].cfop, "5411");
    let op: Option<mod_fiscal::OperacaoNoDocumento> = m.consultar(
        "fiscal.operacao_do_documento.v1",
        &mod_fiscal::OperacaoDoDocumento {
            documento: rejeitada.id,
        },
    );
    assert_eq!(op.unwrap().rotulo(), "120 — Devolução de compra");
    // De outro CNPJ, a trilha deste documento não aparece.
    {
        let outra_empresa = Id::novo();
        let papel = PapelAuth::novo(outra_empresa, "Fiscal").com_permissao("fiscal.ver");
        let amb_outra = Ambiente::compartilhado(outra_empresa, Arc::clone(&m.conjunto));
        let outra = Sessao::abrir(EmissaoSessao::padrao(
            Id::novo(),
            Id::novo(),
            Escopo::empresa_inteira(outra_empresa),
            AutorizacoesEfetivas::consolidar([&papel]),
            Instante::EPOCA,
        ));
        let b = m
            .desp
            .executar_consulta(
                "fiscal.trilha_do_documento.v1",
                &postcard::to_stdvec(&mod_fiscal::TrilhaDoDocumento {
                    documento: rejeitada.id,
                })
                .unwrap(),
                &outra,
                &amb_outra,
                m.arm.leitor(),
            )
            .unwrap();
        let vista: Vec<mod_fiscal::LinhaDaTrilha> = postcard::from_bytes(&b).unwrap();
        assert!(vista.is_empty(), "a trilha é do CNPJ do documento");
    }

    // A empresa troca a regra da biblioteca (interna com ST) por 5949: a remontagem usa a nova
    // e troca a trilha — uma linha por item, não duas.
    {
        use mod_fiscal::motor::biblioteca::{chave, id_da_operacao};
        use mod_fiscal::motor::{Condicoes, Destino};
        m.executar::<mod_fiscal::RegraGravada>(
            "fiscal.gravar_regra_de_cfop.v1",
            &mod_fiscal::GravarRegraDeCfop {
                id: Some("bib:devolucao_compra:interna_st".into()),
                condicoes: Condicoes {
                    operacao: Some(id_da_operacao(chave::DEVOLUCAO_COMPRA)),
                    destino: Some(Destino::Interna),
                    com_st: Some(true),
                    ..Condicoes::default()
                },
                cfop: "5949".into(),
                prioridade: 0,
                vigencia_inicio: Data::de_ymd(2026, 1, 1).unwrap(),
            },
        )
        .unwrap();
    }

    // Com a chave, remonta no mesmo número e vai para a fila; de novo, é a mesma nota.
    dados.chave_da_compra = Some("4".repeat(44));
    let pendente = emitir(&dados);
    let depois = trilha(pendente.id);
    assert_eq!(depois.len(), 1, "{depois:?}");
    assert_eq!(depois[0].cfop, "5949");
    assert!(
        depois[0].explicacao.contains("emp:"),
        "{}",
        depois[0].explicacao
    );
    assert_eq!(
        (pendente.id, pendente.numero),
        (rejeitada.id, rejeitada.numero)
    );
    assert_eq!(pendente.estado, EstadoDocumento::Pendente);
    assert_eq!(emitir(&dados).id, pendente.id);
    // Sem internet a NF-e não tem contingência off-line: fica na fila, com o motivo, no mesmo
    // número — e vai sozinha quando a rede volta.
    m.sim.simular_sem_conexao(true);
    m.transmitir();
    let esperando = m.documento(pendente.id).resumo;
    assert_eq!(esperando.estado, EstadoDocumento::Pendente, "{esperando:?}");
    assert_eq!(esperando.numero, pendente.numero);
    m.sim.simular_sem_conexao(false);
    m.tentar_ja();
    assert!(m.transmitir().contains("1 autorizada"));
    let doc: Option<DocumentoResumo> = m.consultar(
        "fiscal.documento_da_devolucao.v1",
        &DocumentoDaDevolucao { devolucao },
    );
    assert_eq!(doc.unwrap().estado, EstadoDocumento::Autorizada);
    let nfe = m.documento(pendente.id).nfe.unwrap();
    assert_eq!(nfe.finalidade, FinalidadeNfe::Devolucao);
    assert_eq!(nfe.referencias, vec!["4".repeat(44)]);
    assert_eq!(nfe.itens[0].cfop, "5949");
    assert_eq!(nfe.total(), Dinheiro::centavos(2_316));
}

#[test]
fn a_devolucao_da_venda_em_nfe_vira_nfe_de_entrada() {
    use cardeal_fiscal::FinalidadeNfe;
    use mod_fiscal::devolucao_venda::{DocumentoDaDevolucaoDeVenda, EmitirNfeDaDevolucaoDeVenda};
    use mod_vendas::{
        AdicionarItemPedido, AprovarDevolucao, ConcluirDevolucao, ConfirmarPedido, CriarPedido,
        Devolucao, DevolucaoFoiConcluida, FaturarPedido, ItemFoiAdicionado, PedidoCriado,
        PedidoFoiFaturado, SolicitarDevolucao,
    };
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    m.rodar(
        "clientes.adicionar_endereco.v1",
        &mod_clientes::AdicionarEndereco {
            pessoa: cen.cliente,
            tipo: mod_clientes::TipoEndereco::Residencial,
            logradouro: "Rua Sinimbu".into(),
            numero: "100".into(),
            complemento: None,
            bairro: "Centro".into(),
            cidade: "Caxias do Sul".into(),
            uf: "RS".into(),
            cep: "95020000".into(),
            principal: true,
        },
    )
    .unwrap();
    let p: PedidoCriado = m
        .executar(
            "vendas.criar_pedido.v1",
            &CriarPedido {
                cliente: cen.cliente,
                vendedor: Id::novo(),
                condicao_pagamento: Id::novo(),
                tabela_preco: cen.tabela,
                local_expedicao: cen.local,
            },
        )
        .unwrap();
    let item: ItemFoiAdicionado = m
        .executar(
            "vendas.adicionar_item_pedido.v1",
            &AdicionarItemPedido {
                pedido: p.pedido,
                produto: cen.produto,
                variacao: None,
                quantidade: Quantidade::unidades(2),
                desconto_percentual: Percentual::ZERO,
            },
        )
        .unwrap();
    m.rodar(
        "vendas.confirmar_pedido.v1",
        &ConfirmarPedido { pedido: p.pedido },
    )
    .unwrap();
    let _: PedidoFoiFaturado = m
        .executar(
            "vendas.faturar_pedido.v1",
            &FaturarPedido {
                pedido: p.pedido,
                a_vista: false,
            },
        )
        .unwrap();
    let venda: DocumentoResumo = m
        .executar(
            "fiscal.emitir_nfe_do_pedido.v1",
            &mod_fiscal::EmitirNfeDoPedido { pedido: p.pedido },
        )
        .unwrap();
    assert!(m.transmitir().contains("1 autorizada"));
    let chave_venda = m.documento(venda.id).resumo.chave.unwrap();

    // 1 de 2 volta; a NF-e de entrada só sai da devolução concluída.
    let d: Devolucao = m
        .executar(
            "vendas.solicitar_devolucao.v1",
            &SolicitarDevolucao {
                pedido: p.pedido,
                itens: vec![(item.item, Quantidade::unidades(1))],
                motivo: "Produto com defeito de fábrica".into(),
            },
        )
        .unwrap();
    let cedo: Result<DocumentoResumo, _> = m.executar(
        "fiscal.emitir_nfe_da_devolucao_de_venda.v1",
        &EmitirNfeDaDevolucaoDeVenda { devolucao: d.id },
    );
    assert_eq!(cedo.unwrap_err().codigo, CodigoErro::ESTADO_INVALIDO);
    let _: Devolucao = m
        .executar(
            "vendas.aprovar_devolucao.v1",
            &AprovarDevolucao { devolucao: d.id },
        )
        .unwrap();
    let feita: DevolucaoFoiConcluida = m
        .executar(
            "vendas.concluir_devolucao.v1",
            &ConcluirDevolucao { devolucao: d.id },
        )
        .unwrap();
    assert_eq!(
        feita.abatido, d.valor_total,
        "a prazo: abate a conta a receber"
    );

    let entrada: DocumentoResumo = m
        .executar(
            "fiscal.emitir_nfe_da_devolucao_de_venda.v1",
            &EmitirNfeDaDevolucaoDeVenda { devolucao: d.id },
        )
        .unwrap();
    assert_eq!(
        entrada.estado,
        EstadoDocumento::Pendente,
        "{:?}",
        entrada.motivo
    );
    assert_eq!(entrada.numero, venda.numero + 1, "a mesma série da NF-e");
    // A nota de entrada guarda a operação e o porquê do CFOP de cada item.
    let trilha: Vec<mod_fiscal::LinhaDaTrilha> = m.consultar(
        "fiscal.trilha_do_documento.v1",
        &mod_fiscal::TrilhaDoDocumento {
            documento: entrada.id,
        },
    );
    assert!(!trilha.is_empty(), "a devolução de venda tem trilha");
    let op: Option<mod_fiscal::OperacaoNoDocumento> = m.consultar(
        "fiscal.operacao_do_documento.v1",
        &mod_fiscal::OperacaoDoDocumento {
            documento: entrada.id,
        },
    );
    assert!(op.is_some(), "a devolução de venda guarda a operação");
    assert!(m.transmitir().contains("1 autorizada"));
    let doc: Option<DocumentoResumo> = m.consultar(
        "fiscal.documento_da_devolucao_de_venda.v1",
        &DocumentoDaDevolucaoDeVenda { devolucao: d.id },
    );
    assert_eq!(doc.unwrap().estado, EstadoDocumento::Autorizada);
    let nfe = m.documento(entrada.id).nfe.unwrap();
    assert!(!nfe.saida, "NF-e de entrada");
    assert_eq!(nfe.finalidade, FinalidadeNfe::Devolucao);
    assert_eq!(nfe.referencias, vec![chave_venda]);
    assert_eq!(nfe.itens[0].cfop, "1202");
    assert_eq!(nfe.itens[0].quantidade, Quantidade::unidades(1));
    assert_eq!(nfe.itens[0].impostos.icms.csosn.as_deref(), Some("900"));
    assert_eq!(nfe.total(), d.valor_total);
}

#[test]
fn a_os_faturada_vira_nfse_pela_fila_consulta_o_dps_e_cancela() {
    use cardeal_fiscal::{MotivoCancelamentoNfse, RetornoNfse, SituacaoNfse};
    use mod_fiscal::nfse::{
        CancelarNfse, ConfiguracaoNfse, ConfigurarNfse, EmitirNfseDaOs, EstadoNfse, NfseDaOs,
        NfseResumo,
    };
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    // Uma OS faturada com duas mãos de obra (uma de cortesia) e uma peça.
    let ordem = Id::novo();
    let (empresa, cliente) = (m.empresa, cen.cliente);
    m.arm
        .escritor()
        .executar(
            ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo()),
            move |uow| {
                let c = uow.conexao();
                let erro = |e: rusqlite::Error| ErroArmazenamento::Sqlite(e.to_string());
                c.execute(
                    "INSERT INTO os_ordem_servico
                       (id, empresa, numero, cliente, equipamento, data_abertura,
                        tecnico_responsavel, estado, valor_total)
                     VALUES (?1, ?2, 42, ?3, 'Notebook Dell', 0, ?4, 'Faturada', 25000)",
                    rusqlite::params![
                        ordem.em_bytes().as_slice(),
                        empresa.em_bytes().as_slice(),
                        cliente.em_bytes().as_slice(),
                        Id::novo().em_bytes().as_slice()
                    ],
                )
                .map_err(erro)?;
                for (descricao, valor) in [("Diagnóstico", 5_000), ("Troca de bateria", 10_000), ("Limpeza", 0)] {
                    c.execute(
                        "INSERT INTO os_item_mao_de_obra (id, ordem_servico, descricao, valor, tecnico)
                         VALUES (?1, ?2, ?3, ?4, ?5)",
                        rusqlite::params![
                            Id::novo().em_bytes().as_slice(),
                            ordem.em_bytes().as_slice(),
                            descricao,
                            valor,
                            Id::novo().em_bytes().as_slice()
                        ],
                    )
                    .map_err(erro)?;
                }
                Ok(())
            },
        )
        .unwrap();
    let emitir = || -> Result<NfseResumo, Erro> {
        m.executar("fiscal.emitir_nfse_da_os.v1", &EmitirNfseDaOs { ordem })
    };

    // Sem a configuração, não sai; configurada, a empresa sem inscrição municipal é rejeição.
    assert_eq!(emitir().unwrap_err().codigo, CodigoErro::REGRA_VIOLADA);
    let cfg: ConfiguracaoNfse = m
        .executar(
            "fiscal.configurar_nfse.v1",
            &ConfigurarNfse {
                codigo_tributacao_nacional: "14.01.01".into(),
                item_lc116: "1401".into(),
                codigo_tributacao_municipal: None,
                nbs: None,
                aliquota: Percentual::de_str("6").unwrap(),
                serie: 900,
                proximo_numero: Some(10),
            },
        )
        .unwrap();
    assert_eq!(
        (
            cfg.codigo_tributacao_nacional.as_str(),
            cfg.item_lc116.as_str()
        ),
        ("140101", "14.01")
    );
    // No padrão nacional (Porto Alegre) a inscrição municipal não é exigida: já entra na fila.
    let primeira = emitir().unwrap();
    assert_eq!(
        (primeira.estado, primeira.numero),
        (EstadoNfse::Pendente, 10),
        "{:?}",
        primeira.motivo
    );
    let _: DadosFiscais = m
        .executar(
            "empresa.definir_dados_fiscais.v1",
            &DefinirDadosFiscaisEmpresa {
                dados: DadosFiscais {
                    inscricao_estadual: "0960000000".into(),
                    inscricao_municipal: "12345".into(),
                    endereco: EnderecoFiscal {
                        logradouro: "Rua A".into(),
                        numero: "1".into(),
                        complemento: String::new(),
                        bairro: "Centro".into(),
                        municipio: "Porto Alegre".into(),
                        codigo_municipio: "4314902".into(),
                        uf: "RS".into(),
                        cep: "90010000".into(),
                    },
                },
            },
        )
        .unwrap();

    // Emitir de novo devolve a mesma (mesmo número); a resposta se perde (o DPS chegou): a fila
    // consulta pelo DPS e acha a NFS-e, sem emitir outra.
    let pendente = emitir().unwrap();
    assert_eq!(
        (pendente.estado, pendente.numero),
        (EstadoNfse::Pendente, 10)
    );
    assert_eq!(pendente.total, Dinheiro::reais(150), "só a mão de obra");
    m.sim.registrar_nfse(900, 10);
    m.sim.programar_nfse(RetornoNfse {
        situacao: SituacaoNfse::Erro,
        numero: None,
        chave: None,
        codigo_verificacao: None,
        xml: None,
        mensagens: vec!["tempo esgotado".into()],
    });
    m.transmitir();
    let incerta: Option<NfseResumo> = m.consultar("fiscal.nfse_da_os.v1", &NfseDaOs { ordem });
    assert_eq!(incerta.unwrap().estado, EstadoNfse::Incerta);
    let resumo: ResumoFiscal = m.consultar("fiscal.resumo_da_fila.v1", &ResumoDaFilaFiscal);
    assert_eq!(resumo.nfse_na_fila, 1);
    m.tentar_ja_nfse();
    assert!(m.transmitir().contains("NFS-e: 1 autorizada"));
    let autorizada: NfseResumo = m
        .consultar::<Option<NfseResumo>>("fiscal.nfse_da_os.v1", &NfseDaOs { ordem })
        .unwrap();
    assert_eq!(autorizada.estado, EstadoNfse::Autorizada);
    assert_eq!(autorizada.numero_nfse, Some(1));
    assert_eq!(autorizada.chave.as_deref().map(str::len), Some(50));
    // Emitir de novo devolve a mesma.
    assert_eq!(emitir().unwrap().id, autorizada.id);

    // Cancelar: o pedido vai pela fila.
    let curto: Result<NfseResumo, _> = m.executar(
        "fiscal.cancelar_nfse.v1",
        &CancelarNfse {
            nfse: autorizada.id,
            motivo: MotivoCancelamentoNfse::ServicoNaoPrestado,
            justificativa: "curta".into(),
        },
    );
    assert_eq!(curto.unwrap_err().campo.as_deref(), Some("justificativa"));
    let pedido: NfseResumo = m
        .executar(
            "fiscal.cancelar_nfse.v1",
            &CancelarNfse {
                nfse: autorizada.id,
                motivo: MotivoCancelamentoNfse::ServicoNaoPrestado,
                justificativa: "O cliente desistiu do conserto".into(),
            },
        )
        .unwrap();
    assert!(pedido.cancelamento_pedido);
    assert!(m.transmitir().contains("1 cancelada"));
    let cancelada: NfseResumo = m
        .consultar::<Option<NfseResumo>>("fiscal.nfse_da_os.v1", &NfseDaOs { ordem })
        .unwrap();
    assert_eq!(cancelada.estado, EstadoNfse::Cancelada);

    // A aba NFS-e de Notas fiscais: a nota, com a OS e o cliente.
    let lista: Vec<mod_fiscal::nfse::NfseNaLista> = m.consultar(
        "fiscal.nfses_emitidas.v1",
        &mod_fiscal::nfse::NfsesEmitidas { limite: 50 },
    );
    assert_eq!(lista.len(), 1);
    assert_eq!(lista[0].resumo.id, autorizada.id);
    assert_eq!(lista[0].resumo.estado, EstadoNfse::Cancelada);
    assert_eq!(lista[0].numero_os, Some(42));
    assert!(!lista[0].tomador.is_empty(), "o nome do cliente da OS");
}

/// Uma compra de outra empresa (CST 00, 17%), com a empresa do teste como destinatária.
const COMPRA_PARA_EFD: &str = r#"<nfeProc versao="4.00"><NFe><infNFe Id="NFe43261011444777000161550010000007771000007770" versao="4.00">
<ide><mod>55</mod><serie>1</serie><nNF>777</nNF><dhEmi>DATAT08:00:00-03:00</dhEmi><tpNF>1</tpNF><finNFe>1</finNFe></ide>
<emit><CNPJ>11444777000161</CNPJ><xNome>Atacado Gama</xNome><enderEmit><xLgr>Rua C</xLgr><nro>1</nro><xBairro>Norte</xBairro><cMun>4304606</cMun><UF>RS</UF></enderEmit><IE>0960099999</IE><CRT>3</CRT></emit>
<dest><CNPJ>11222333000181</CNPJ><xNome>Empresa Teste LTDA</xNome><indIEDest>1</indIEDest></dest>
<det nItem="1"><prod><cProd>X9</cProd><xProd>CAPINHA</xProd><NCM>39269090</NCM><CFOP>5102</CFOP><uCom>PC</uCom><qCom>10.0000</qCom><vProd>100.00</vProd></prod>
<imposto><ICMS><ICMS00><orig>0</orig><CST>00</CST><vBC>100.00</vBC><pICMS>17.0000</pICMS><vICMS>17.00</vICMS></ICMS00></ICMS></imposto></det>
<total><ICMSTot><vBC>100.00</vBC><vICMS>17.00</vICMS><vProd>100.00</vProd><vNF>100.00</vNF></ICMSTot></total>
<transp><modFrete>1</modFrete></transp></infNFe></NFe></nfeProc>"#;

#[test]
fn o_mes_vira_efd_icms_ipi_com_a_apuracao_e_o_saldo_credor() {
    use mod_fiscal::efd::{
        ConfiguracaoEfd, ConfigurarEfd, Contabilista, EfdDoMes, EntradaEscriturada, GerarEfd,
        ItemDoCadastro, RegistrarApuracaoIcms,
    };
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    let hoje = Data::hoje(Fuso::BRASILIA);
    let mes = hoje.competencia();
    let gerar = |competencia, entradas: Vec<EntradaEscriturada>| -> EfdDoMes {
        m.consultar(
            "fiscal.gerar_efd.v1",
            &GerarEfd {
                competencia,
                substituta: false,
                entradas,
                saldo_credor_anterior: None,
            },
        )
    };
    // No Simples, não há EFD ICMS/IPI.
    let simples = gerar(mes, vec![]);
    assert!(simples.arquivo.is_none());
    assert!(simples.impedimentos[0].contains("Simples Nacional"));

    // Lucro Presumido, o produto com CST 00 a 18%, notas de produção.
    let empresa = m.empresa;
    m.arm
        .escritor()
        .executar(
            ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo()),
            move |uow| {
                uow.conexao()
                    .execute(
                        "UPDATE nucleo_empresa SET regime = 'LucroPresumido' WHERE id = ?1",
                        [empresa.em_bytes().as_slice()],
                    )
                    .map(|_| ())
                    .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            },
        )
        .unwrap();
    m.rodar(
        "estoque.definir_campos_fiscais_do_produto.v1",
        &mod_estoque::DefinirCamposFiscaisDoProduto {
            produto: cen.produto,
            campos: mod_estoque::fiscal::CamposFiscais {
                cst_icms: Some("00".into()),
                aliquota_icms: Some(Percentual::pontos(18)),
                ..mod_estoque::fiscal::CamposFiscais::default()
            },
        },
    )
    .unwrap();
    m.rodar(
        "fiscal.definir_ambiente.v1",
        &DefinirAmbienteFiscal {
            ambiente: AmbienteFiscal::Producao,
        },
    )
    .unwrap();
    let a = m.emitir(m.vender(&cen, cen.produto, 2, false));
    let b = m.emitir(m.vender(&cen, cen.produto, 1, false));
    assert!(m.transmitir().starts_with("2 autorizada"));
    m.rodar(
        "fiscal.cancelar_nfce.v1",
        &CancelarNfce {
            documento: b.id,
            justificativa: "Venda registrada em duplicidade no caixa".into(),
        },
    )
    .unwrap();
    assert!(m.transmitir().contains("1 cancelada"));

    // Sem o contabilista, não sai.
    let sem_config = gerar(mes, vec![]);
    assert!(
        sem_config.impedimentos[0].contains("contabilista"),
        "{sem_config:?}"
    );
    let configuracao = ConfiguracaoEfd {
        contabilista: Contabilista {
            nome: "Ana Contadora".into(),
            cpf: "52998224725".into(),
            crc: "RS-012345/O".into(),
            codigo_municipio: "4314902".into(),
            ..Contabilista::default()
        },
        codigo_receita: "0221".into(),
        dia_vencimento: 12,
        ..ConfiguracaoEfd::default()
    };
    m.rodar(
        "fiscal.configurar_efd.v1",
        &ConfigurarEfd {
            configuracao: configuracao.clone(),
        },
    )
    .unwrap();
    let lida: ConfiguracaoEfd = m.consultar(
        "fiscal.configuracao_efd.v1",
        &mod_fiscal::efd::ConfiguracaoDaEfd,
    );
    assert_eq!(lida, configuracao);

    let compra = EntradaEscriturada {
        xml: COMPRA_PARA_EFD.replace("DATA", &hoje.formatar_iso()),
        data_entrada: hoje,
        itens: vec![Some(ItemDoCadastro {
            codigo: mod_fiscal::codigo_do_produto(cen.produto),
            descricao: "Capinha de celular".into(),
            unidade: "UN".into(),
            ncm: "39269090".into(),
            gtin: None,
            cest: None,
        })],
    };
    let efd = gerar(mes, vec![compra]);
    assert!(efd.impedimentos.is_empty(), "{:?}", efd.impedimentos);
    let arquivo = efd.arquivo.unwrap();
    let linhas: Vec<Vec<&str>> = arquivo
        .texto
        .lines()
        .map(|l| l.trim_matches('|').split('|').collect())
        .collect();
    let do_reg = |reg: &str| -> Vec<&Vec<&str>> { linhas.iter().filter(|l| l[0] == reg).collect() };
    // A autorizada e a cancelada (só com a chave), e a compra.
    let c100 = do_reg("C100");
    assert_eq!(c100.len(), 3);
    let numero = a.numero.to_string();
    assert_eq!(
        c100[0][..8],
        ["C100", "1", "0", "", "65", "00", "1", numero.as_str(),]
    );
    assert_eq!(c100[0][8].len(), 44, "a chave da autorizada");
    assert_eq!(c100[0][11], "50,00");
    assert_eq!(c100[1][5], "02");
    assert_eq!(c100[2][1..6], ["0", "1", "11444777000161", "55", "00"]);
    let c190 = do_reg("C190");
    assert_eq!(
        c190[0][1..7],
        ["000", "5102", "18,00", "50,00", "50,00", "9,00"]
    );
    assert_eq!(
        c190[1][1..7],
        ["000", "1102", "17,00", "100,00", "100,00", "17,00"]
    );
    let codigo = mod_fiscal::codigo_do_produto(cen.produto);
    assert_eq!(do_reg("C170")[0][2], codigo);
    assert_eq!(do_reg("0200")[0][1], codigo);
    assert_eq!(linhas[0][1], "020");
    assert_eq!(linhas[0][13], "A");
    // 9 de débito, 17 de crédito: 8 de saldo credor para o mês seguinte.
    assert_eq!(arquivo.apuracao.debitos, Dinheiro::reais(9));
    assert_eq!(arquivo.apuracao.creditos, Dinheiro::reais(17));
    assert_eq!(
        arquivo.apuracao.saldo_credor_a_transportar,
        Dinheiro::reais(8)
    );
    assert!(
        arquivo.avisos[0].contains("Sem a apuração"),
        "{:?}",
        arquivo.avisos
    );

    // Registrada a apuração, o mês seguinte abre com o saldo.
    m.rodar(
        "fiscal.registrar_apuracao_icms.v1",
        &RegistrarApuracaoIcms {
            competencia: mes,
            apuracao: arquivo.apuracao,
        },
    )
    .unwrap();
    let seguinte = gerar(mes.proxima(), vec![]).arquivo.unwrap();
    assert_eq!(seguinte.apuracao.saldo_credor_anterior, Dinheiro::reais(8));
    assert_eq!(
        seguinte.apuracao.saldo_credor_a_transportar,
        Dinheiro::reais(8)
    );
    assert!(!seguinte.avisos.iter().any(|x| x.contains("Sem a apuração")));
    assert_eq!(seguinte.documentos, 0);
}

// ------------------------------------------------------------------ NFC-e das peças da OS

/// Uma OS faturada com uma peça cobrada (`produto`, 2 × R$ 100) e R$ 100 de mão de obra, e o
/// lançamento do faturamento (a origem da NFC-e das peças).
fn os_faturada_com_peca(m: &Mundo, cliente: Id, produto: Id) -> Id {
    let (empresa, ordem) = (m.empresa, Id::novo());
    m.arm
        .escritor()
        .executar(
            ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo()),
            move |uow| {
                let c = uow.conexao();
                let erro = |e: rusqlite::Error| ErroArmazenamento::Sqlite(e.to_string());
                let b = |i: Id| i.em_bytes().to_vec();
                c.execute(
                    "INSERT INTO os_ordem_servico
                       (id, empresa, numero, cliente, equipamento, data_abertura,
                        tecnico_responsavel, estado, valor_total)
                     VALUES (?1, ?2, 7, ?3, 'Celular', 0, ?4, 'Faturada', 30000)",
                    rusqlite::params![b(ordem), b(empresa), b(cliente), b(Id::novo())],
                )
                .map_err(erro)?;
                c.execute(
                    "INSERT INTO os_item_peca
                       (id, ordem_servico, produto, quantidade, preco_unitario, custo_unitario,
                        aplicada)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)",
                    rusqlite::params![
                        b(Id::novo()),
                        b(ordem),
                        b(produto),
                        Quantidade::unidades(2).unidades_internas(),
                        Preco::reais(100).unidades_internas(),
                        Preco::reais(40).unidades_internas()
                    ],
                )
                .map_err(erro)?;
                c.execute(
                    "INSERT INTO os_item_mao_de_obra (id, ordem_servico, descricao, valor, tecnico)
                     VALUES (?1, ?2, 'Troca de tela', 10000, ?3)",
                    rusqlite::params![b(Id::novo()), b(ordem), b(Id::novo())],
                )
                .map_err(erro)?;
                c.execute(
                    "INSERT INTO razao_lancamento
                       (id, empresa, numero, competencia, estado, origem_modulo, origem_tipo,
                        origem_id, historico, criado_em, criado_por, dispositivo)
                     VALUES (?1, ?2, 9001, 0, 'Confirmado', 'os', 'ordem_servico', ?3,
                             'Ordem de serviço #7 faturada', 0, ?4, ?4)",
                    rusqlite::params![b(Id::novo()), b(empresa), b(ordem), b(Id::novo())],
                )
                .map_err(erro)?;
                Ok(())
            },
        )
        .unwrap();
    ordem
}

/// O que as notas da OS dizem ao desfaturar (o recurso que a distribuição injeta no `mod-os`).
fn ao_desfaturar(m: &Mundo, ordem: Id) -> Option<String> {
    let empresa = m.empresa;
    m.arm
        .escritor()
        .executar(
            ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo()),
            move |uow| {
                mod_fiscal::nfce_os::notas_fiscais_da_os()
                    .impedimento(uow.conexao(), empresa, ordem)
                    .map_err(|e| ErroArmazenamento::Sqlite(e.mensagem))
            },
        )
        .unwrap()
        .valor
}

#[test]
fn as_pecas_da_os_faturada_saem_em_nfce_e_a_nota_autorizada_barra_o_desfaturamento() {
    use mod_fiscal::nfce_os::{EmitirNfceDasPecasDaOs, NfceDasPecasDaOs};
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    let ordem = os_faturada_com_peca(&m, cen.cliente, cen.produto);
    assert!(ao_desfaturar(&m, ordem).is_none(), "sem nota, nada impede");

    let emitir = |meio| -> DocumentoResumo {
        m.executar(
            "fiscal.emitir_nfce_das_pecas_da_os.v1",
            &EmitirNfceDasPecasDaOs { ordem, meio },
        )
        .unwrap()
    };
    let doc = emitir(Some(cardeal_fiscal::MeioPagamento::Pix));
    assert_eq!(doc.estado, EstadoDocumento::Pendente, "{:?}", doc.motivo);
    assert_eq!(doc.total, Dinheiro::reais(200), "só as peças");
    // Emitir de novo devolve a mesma nota.
    assert_eq!(emitir(None).id, doc.id);
    let nota = m.documento(doc.id).nota.unwrap();
    assert_eq!(nota.itens.len(), 1);
    assert_eq!(nota.pagamentos[0].meio, cardeal_fiscal::MeioPagamento::Pix);
    assert_eq!(nota.pagamentos[0].valor, Dinheiro::reais(200));
    assert!(
        nota.consumidor.is_some(),
        "o cliente da OS vai como consumidor"
    );

    assert!(m.transmitir().contains("1 autorizada"));
    let autorizada: Option<DocumentoResumo> = m.consultar(
        "fiscal.nfce_das_pecas_da_os.v1",
        &NfceDasPecasDaOs { ordem },
    );
    assert_eq!(autorizada.unwrap().estado, EstadoDocumento::Autorizada);
    let motivo = ao_desfaturar(&m, ordem).expect("a NFC-e autorizada impede");
    assert!(motivo.contains("cancele a NFC-e"), "{motivo}");

    // Cancelada (pela fila), a OS pode ser desfaturada.
    let _: DocumentoResumo = m
        .executar(
            "fiscal.cancelar_nfce.v1",
            &CancelarNfce {
                documento: doc.id,
                justificativa: "Cliente devolveu a peça trocada".into(),
            },
        )
        .unwrap();
    assert!(ao_desfaturar(&m, ordem).unwrap().contains("na fila"));
    assert!(m.transmitir().contains("1 cancelada"));
    assert!(ao_desfaturar(&m, ordem).is_none());
}

#[test]
fn a_nfce_das_pecas_que_nao_saiu_e_anulada_ao_desfaturar_e_a_nfse_autorizada_impede() {
    use mod_fiscal::nfce_os::EmitirNfceDasPecasDaOs;
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    // A peça sem NCM: a nota nasce rejeitada (o que corrigir).
    let ordem = os_faturada_com_peca(&m, cen.cliente, cen.sem_ncm);
    let doc: DocumentoResumo = m
        .executar(
            "fiscal.emitir_nfce_das_pecas_da_os.v1",
            &EmitirNfceDasPecasDaOs { ordem, meio: None },
        )
        .unwrap();
    assert_eq!(doc.estado, EstadoDocumento::Rejeitada);
    // Desfaturar não trava: a nota que não saiu é anulada e o número vai ser inutilizado.
    assert!(ao_desfaturar(&m, ordem).is_none());
    let anulada = m.documento(doc.id).resumo;
    assert!(anulada.anulada);
    assert_eq!(anulada.pedido, Some(PedidoDocumento::Inutilizar));

    // A NFS-e autorizada da mesma OS impede.
    let empresa = m.empresa;
    m.arm
        .escritor()
        .executar(
            ContextoEscrita::novo(empresa, Id::novo(), Id::novo(), Id::novo()),
            move |uow| {
                uow.conexao()
                    .execute(
                        "INSERT INTO fiscal_nfse
                           (id, empresa, origem_modulo, origem, ambiente, serie, numero, estado,
                            total, criado_em)
                         VALUES (?1, ?2, 'os', ?3, 'homologacao', 900, 1, 'Autorizada', 10000, 0)",
                        rusqlite::params![
                            Id::novo().em_bytes().to_vec(),
                            empresa.em_bytes().to_vec(),
                            ordem.em_bytes().to_vec()
                        ],
                    )
                    .map(|_| ())
                    .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            },
        )
        .unwrap();
    assert!(ao_desfaturar(&m, ordem)
        .unwrap()
        .contains("cancele a NFS-e"));
}

/// Pedido do usuário (2026-11-30): cliente empresa pede NF-e (modelo 55) das peças da OS, não
/// NFC-e. Uma exclui a outra — as mesmas peças nunca saem em duas notas — e a NF-e autorizada
/// barra o desfaturamento como a NFC-e.
#[test]
fn as_pecas_da_os_saem_em_nfe_para_o_cliente_empresa_e_nunca_em_duas_notas() {
    use mod_fiscal::nfce_os::{EmitirNfceDasPecasDaOs, EmitirNfeDasPecasDaOs, NfeDasPecasDaOs};
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    let ordem = os_faturada_com_peca(&m, cen.cliente, cen.produto);
    let emitir_nfe = || -> DocumentoResumo {
        m.executar(
            "fiscal.emitir_nfe_das_pecas_da_os.v1",
            &EmitirNfeDasPecasDaOs { ordem },
        )
        .unwrap()
    };

    // O cliente sem endereço: a NF-e nasce rejeitada, com o que corrigir.
    let rejeitada = emitir_nfe();
    assert_eq!(rejeitada.estado, EstadoDocumento::Rejeitada);
    assert_eq!(rejeitada.modelo, mod_fiscal::ModeloFiscal::Nfe);
    assert!(rejeitada.motivo.unwrap().contains("sem endereço"));
    // Rejeitada não trava a NFC-e... mas aqui o caminho é corrigir e reenviar a NF-e.
    m.rodar(
        "clientes.adicionar_endereco.v1",
        &mod_clientes::AdicionarEndereco {
            pessoa: cen.cliente,
            tipo: mod_clientes::TipoEndereco::Comercial,
            logradouro: "Rua Sinimbu".into(),
            numero: "100".into(),
            complemento: None,
            bairro: "Centro".into(),
            cidade: "caxias do sul".into(),
            uf: "RS".into(),
            cep: "95020000".into(),
            principal: true,
        },
    )
    .unwrap();
    let doc: DocumentoResumo = m
        .executar(
            "fiscal.reenviar_documento.v1",
            &ReenviarDocumento {
                documento: rejeitada.id,
            },
        )
        .unwrap();
    assert_eq!(doc.estado, EstadoDocumento::Pendente, "{:?}", doc.motivo);
    assert_eq!(doc.total, Dinheiro::reais(200), "só as peças");
    assert_eq!(emitir_nfe().id, doc.id, "emitir de novo devolve a mesma");
    let nfe = m.documento(doc.id).nfe.expect("a NF-e guardada");
    assert_eq!(nfe.itens.len(), 1);
    assert_eq!(nfe.destinatario.endereco.municipio, "Caxias do Sul");

    // A NFC-e das mesmas peças é recusada.
    let r: Result<DocumentoResumo, _> = m.executar(
        "fiscal.emitir_nfce_das_pecas_da_os.v1",
        &EmitirNfceDasPecasDaOs { ordem, meio: None },
    );
    assert!(r.unwrap_err().mensagem.contains("NF-e"));

    assert!(m.transmitir().contains("autorizada"));
    let da_os: Option<DocumentoResumo> =
        m.consultar("fiscal.nfe_das_pecas_da_os.v1", &NfeDasPecasDaOs { ordem });
    assert_eq!(da_os.unwrap().estado, EstadoDocumento::Autorizada);
    let motivo = ao_desfaturar(&m, ordem).expect("a NF-e autorizada impede");
    assert!(motivo.contains("cancele a NF-e"), "{motivo}");
}

#[test]
fn a_nfce_das_pecas_que_saiu_barra_a_nfe_e_a_rejeitada_da_lugar_a_ela() {
    use mod_fiscal::nfce_os::{EmitirNfceDasPecasDaOs, EmitirNfeDasPecasDaOs};
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    let ordem = os_faturada_com_peca(&m, cen.cliente, cen.produto);
    let nfce: DocumentoResumo = m
        .executar(
            "fiscal.emitir_nfce_das_pecas_da_os.v1",
            &EmitirNfceDasPecasDaOs { ordem, meio: None },
        )
        .unwrap();
    assert_eq!(nfce.estado, EstadoDocumento::Pendente, "{:?}", nfce.motivo);
    let r: Result<DocumentoResumo, _> = m.executar(
        "fiscal.emitir_nfe_das_pecas_da_os.v1",
        &EmitirNfeDasPecasDaOs { ordem },
    );
    assert!(r.unwrap_err().mensagem.contains("cancele"));

    // A NFC-e rejeitada (nunca saiu) é anulada quando a NF-e é emitida.
    let m = Mundo::novo();
    let cen = m.cenario();
    m.configurar(1);
    let outra = os_faturada_com_peca(&m, cen.cliente, cen.sem_ncm);
    let rejeitada: DocumentoResumo = m
        .executar(
            "fiscal.emitir_nfce_das_pecas_da_os.v1",
            &EmitirNfceDasPecasDaOs {
                ordem: outra,
                meio: None,
            },
        )
        .unwrap();
    assert_eq!(rejeitada.estado, EstadoDocumento::Rejeitada);
    let _: DocumentoResumo = m
        .executar(
            "fiscal.emitir_nfe_das_pecas_da_os.v1",
            &EmitirNfeDasPecasDaOs { ordem: outra },
        )
        .unwrap();
    assert!(m.documento(rejeitada.id).resumo.anulada);
}

// --- Operações e regras (motor fiscal, ADR-0023) -------------------------------------------

mod regras {
    use super::*;
    use mod_fiscal::motor::biblioteca::{chave, id_da_operacao};
    use mod_fiscal::motor::{Condicoes, Destino, EstadoRegra, FonteRegra, Operacao};
    use mod_fiscal::{
        AjustarOperacao, EncerrarRegra, GravarRegraDeCfop, OperacoesFiscais, RegraGravada,
        RegraNaLista, RegrasDaOperacao, SimulacaoCfop, SimularCfop,
    };

    fn hoje() -> Data {
        Data::de_ymd(2026, 12, 8).unwrap()
    }

    fn trilha(m: &Mundo, documento: Id) -> Vec<mod_fiscal::LinhaDaTrilha> {
        m.consultar(
            "fiscal.trilha_do_documento.v1",
            &mod_fiscal::TrilhaDoDocumento { documento },
        )
    }

    #[test]
    fn empresa_sem_linhas_sai_igual_e_a_nota_guarda_o_por_que() {
        let m = Mundo::novo();
        let cen = m.cenario();
        // Sem configuração a nota nasce rejeitada sem chegar ao motor: trilha vazia.
        let doc = m.emitir(m.vender(&cen, cen.produto, 1, false));
        assert_eq!(doc.estado, EstadoDocumento::Rejeitada);
        assert!(trilha(&m, doc.id).is_empty());
        // Configurada, o reenvio remonta e grava a trilha: o 5102 da biblioteca.
        m.configurar(2);
        let doc = m
            .executar::<DocumentoResumo>(
                "fiscal.reenviar_documento.v1",
                &ReenviarDocumento { documento: doc.id },
            )
            .unwrap();
        assert_eq!(doc.estado, EstadoDocumento::Pendente, "{:?}", doc.motivo);
        let linhas = trilha(&m, doc.id);
        assert_eq!(linhas.len(), 1, "{linhas:?}");
        assert_eq!(linhas[0].item, 1);
        assert_eq!(linhas[0].cfop, "5102");
        assert!(
            linhas[0]
                .explicacao
                .contains("bib:venda_consumidor:interna"),
            "{}",
            linhas[0].explicacao
        );
    }

    fn regras(m: &Mundo, op: &str) -> Vec<RegraNaLista> {
        m.consultar(
            "fiscal.regras_da_operacao.v1",
            &RegrasDaOperacao {
                operacao: id_da_operacao(op),
            },
        )
    }

    fn gravar(
        m: &Mundo,
        id: Option<&str>,
        condicoes: Condicoes,
        cfop: &str,
    ) -> Result<RegraGravada, Erro> {
        m.executar(
            "fiscal.gravar_regra_de_cfop.v1",
            &GravarRegraDeCfop {
                id: id.map(Into::into),
                condicoes,
                cfop: cfop.into(),
                prioridade: 0,
                vigencia_inicio: hoje(),
            },
        )
    }

    fn da_devolucao_interna() -> Condicoes {
        Condicoes {
            operacao: Some(id_da_operacao(chave::DEVOLUCAO_COMPRA)),
            destino: Some(Destino::Interna),
            com_st: Some(false),
            ..Condicoes::default()
        }
    }

    fn situacao_ibs_cbs(m: &Mundo) -> mod_fiscal::SituacaoDoIbsCbs {
        m.consultar("fiscal.situacao_ibs_cbs.v1", &mod_fiscal::SituacaoIbsCbs)
    }

    fn ibs_cbs(cst: &str, classe: &str, cbs: i64) -> mod_fiscal::motor::IbsCbs {
        mod_fiscal::motor::IbsCbs {
            cst: cst.into(),
            cclass_trib: classe.into(),
            aliquota_ibs_uf: Percentual::milesimos(50),
            aliquota_ibs_mun: Percentual::milesimos(50),
            aliquota_cbs: Percentual::milesimos(cbs),
        }
    }

    fn gravar_ibs_cbs(
        m: &Mundo,
        id: Option<&str>,
        ncm: Option<&str>,
        regra: mod_fiscal::motor::IbsCbs,
        inicio: Data,
    ) -> Result<RegraGravada, Erro> {
        m.executar(
            "fiscal.gravar_regra_de_ibs_cbs.v1",
            &mod_fiscal::GravarRegraDeIbsCbs {
                id: id.map(Into::into),
                ncm_prefixo: ncm.map(Into::into),
                ibs_cbs: regra,
                vigencia_inicio: inicio,
            },
        )
    }

    #[test]
    fn a_regra_de_ibs_cbs_da_empresa_e_gravada_versionada_e_validada() {
        let m = Mundo::novo();
        // A biblioteca traz a de 2026 e a de 2027; em 2026-12-08 vale a de 2026. A empresa grava
        // a dela para 2027 logo abaixo sem empatar com a da biblioteca.
        let s = situacao_ibs_cbs(&m);
        assert_eq!(s.regras.len(), 2, "{s:?}");
        assert_eq!(s.vigente.as_ref().unwrap().regra.id, "bib:ibs_cbs:2026");
        // Formato errado do CST, alíquota fora de 0–100 e NCM com letras: recusados.
        let ano = Data::de_ymd(2027, 1, 1).unwrap();
        for (r, ncm, frase) in [
            (ibs_cbs("00", "000001", 900), None, "3 dígitos"),
            (ibs_cbs("000", "1", 900), None, "6 dígitos"),
            (ibs_cbs("000", "000001", 200_000), None, "entre 0% e 100%"),
            (ibs_cbs("000", "000001", 900), Some("85ab"), "NCM"),
        ] {
            let e = gravar_ibs_cbs(&m, None, ncm, r, ano).unwrap_err();
            assert!(e.mensagem.contains(frase), "{}", e.mensagem);
        }
        // A de 2027: nova, depois uma versão dela, e a regra por NCM ao lado.
        let g = gravar_ibs_cbs(&m, None, None, ibs_cbs("000", "000001", 880), ano).unwrap();
        assert_eq!((g.id.starts_with("emp:"), g.versao), (true, 1));
        let g2 = gravar_ibs_cbs(&m, Some(&g.id), None, ibs_cbs("000", "000001", 890), ano).unwrap();
        assert_eq!((g2.id.as_str(), g2.versao), (g.id.as_str(), 2));
        gravar_ibs_cbs(&m, None, Some("8544"), ibs_cbs("200", "200003", 100), ano).unwrap();
        let s = situacao_ibs_cbs(&m);
        assert_eq!(s.regras.len(), 4, "{s:?}");
        // Uma segunda geral na mesma vigência empata com a primeira.
        let e = gravar_ibs_cbs(&m, None, None, ibs_cbs("000", "000001", 100), ano).unwrap_err();
        assert!(e.mensagem.contains("Já existe a regra"), "{}", e.mensagem);
    }

    #[test]
    fn empresa_nova_tem_a_biblioteca() {
        let m = Mundo::novo();
        let ops: Vec<Operacao> = m.consultar("fiscal.operacoes.v1", &OperacoesFiscais);
        assert_eq!(ops.len(), 23);
        let r = regras(&m, chave::DEVOLUCAO_COMPRA);
        let ids: Vec<&str> = r.iter().map(|r| r.regra.id.as_str()).collect();
        assert!(ids.contains(&"bib:devolucao_compra:inter_st"), "{ids:?}");
        let st = r
            .iter()
            .find(|r| r.regra.id == "bib:devolucao_compra:inter_st")
            .unwrap();
        assert_eq!(st.descricao, "interestadual, com ST");
        assert_eq!(st.regra.fonte, FonteRegra::Biblioteca);
    }

    #[test]
    fn editar_regra_da_biblioteca_substitui_e_gera_versoes() {
        let m = Mundo::novo();
        let g = gravar(
            &m,
            Some("bib:devolucao_compra:interna"),
            da_devolucao_interna(),
            "5949",
        )
        .unwrap();
        assert!(g.id.starts_with("emp:"));
        assert_eq!(g.versao, 1);
        let r = regras(&m, chave::DEVOLUCAO_COMPRA);
        assert!(
            r.iter()
                .all(|r| r.regra.id != "bib:devolucao_compra:interna"),
            "a original sai da lista"
        );
        let nova = r.iter().find(|r| r.regra.id == g.id).unwrap();
        assert_eq!(nova.regra.resultado.valor(), "5949");
        let g2 = gravar(&m, Some(&g.id), da_devolucao_interna(), "5202").unwrap();
        assert_eq!((g2.id.as_str(), g2.versao), (g.id.as_str(), 2));
        let r = regras(&m, chave::DEVOLUCAO_COMPRA);
        let nova = r.iter().find(|r| r.regra.id == g.id).unwrap();
        assert_eq!(
            (nova.regra.versao, nova.regra.resultado.valor().into_owned()),
            (2, "5202".to_owned())
        );
    }

    #[test]
    fn encerrar_a_substituta_nao_devolve_a_original() {
        let m = Mundo::novo();
        let g = gravar(
            &m,
            Some("bib:devolucao_compra:interna"),
            da_devolucao_interna(),
            "5949",
        )
        .unwrap();
        m.rodar(
            "fiscal.encerrar_regra.v1",
            &EncerrarRegra {
                id: g.id.clone(),
                em: Data::de_ymd(2000, 1, 1).unwrap(),
            },
        )
        .unwrap();
        let r = regras(&m, chave::DEVOLUCAO_COMPRA);
        assert!(r
            .iter()
            .all(|r| r.regra.id != "bib:devolucao_compra:interna"));
        let enc = r.iter().find(|r| r.regra.id == g.id).unwrap();
        assert_eq!(enc.regra.estado, EstadoRegra::Inativa);
    }

    #[test]
    fn encerrar_a_da_biblioteca_e_empate_e_cfop_errado() {
        let m = Mundo::novo();
        m.rodar(
            "fiscal.encerrar_regra.v1",
            &EncerrarRegra {
                id: "bib:devolucao_compra:interna".into(),
                em: hoje(),
            },
        )
        .unwrap();
        assert!(regras(&m, chave::DEVOLUCAO_COMPRA)
            .iter()
            .all(|r| r.regra.id != "bib:devolucao_compra:interna"));

        let geral = Condicoes {
            operacao: Some(id_da_operacao(chave::VENDA)),
            ncm_prefixo: Some("2202".into()),
            ..Condicoes::default()
        };
        gravar(&m, None, geral.clone(), "5102").unwrap();
        let e = gravar(&m, None, geral.clone(), "5405").unwrap_err();
        assert!(e.mensagem.contains("mesmas condições"), "{}", e.mensagem);
        let e = gravar(&m, None, geral, "1102").unwrap_err();
        assert!(e.mensagem.contains("é de entrada"), "{}", e.mensagem);
    }

    #[test]
    fn desativar_operacao_e_sem_permissao() {
        let m = Mundo::novo();
        m.rodar(
            "fiscal.ajustar_operacao.v1",
            &AjustarOperacao {
                id: id_da_operacao(chave::DEVOLUCAO_COMPRA),
                ativa: false,
                natureza: "Devolução ao fornecedor".into(),
            },
        )
        .unwrap();
        let ops: Vec<Operacao> = m.consultar("fiscal.operacoes.v1", &OperacoesFiscais);
        let d = ops.iter().find(|o| o.codigo == 120).unwrap();
        assert!(!d.ativa);
        assert_eq!(d.natureza, "Devolução ao fornecedor");
        // A empresa guarda só o que mudou (ativa e natureza), não uma cópia da operação: o que a
        // biblioteca corrigir na operação chega a ela, e um campo novo não quebra a leitura.
        let (ativa, natureza): (i64, String) = m
            .arm
            .leitor()
            .consultar(|c| {
                c.query_row(
                    "SELECT ativa, natureza FROM fiscal_operacao_ajuste WHERE empresa = ?1",
                    [m.empresa.em_bytes().as_slice()],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(|e| ErroArmazenamento::Sqlite(e.to_string()))
            })
            .unwrap();
        assert_eq!((ativa, natureza.as_str()), (0, "Devolução ao fornecedor"));

        let mut sem = m;
        let papel = PapelAuth::novo(sem.empresa, "Caixa").com_permissao("fiscal.regras.ver");
        sem.sessao = Sessao::abrir(EmissaoSessao::padrao(
            Id::novo(),
            Id::novo(),
            Escopo::empresa_inteira(sem.empresa),
            AutorizacoesEfetivas::consolidar([&papel]),
            Instante::EPOCA,
        ));
        let e = gravar(&sem, None, da_devolucao_interna(), "5202").unwrap_err();
        assert_eq!(e.codigo, CodigoErro::SEM_PERMISSAO, "{e:?}");
    }

    #[test]
    fn operacao_120_desativada_rejeita_a_nfe_e_volta_ao_reativar() {
        use mod_fiscal::devolucao_compra::{
            emitir_nfe_de_devolucao_comum, DadosDaDevolucao, ItemDevolvidoNaNota,
        };
        let m = Mundo::novo();
        let cen = m.cenario();
        m.configurar(1);
        m.rodar(
            "clientes.adicionar_endereco.v1",
            &mod_clientes::AdicionarEndereco {
                pessoa: cen.cliente,
                tipo: mod_clientes::TipoEndereco::Comercial,
                logradouro: "Rua Sinimbu".into(),
                numero: "100".into(),
                complemento: None,
                bairro: "Centro".into(),
                cidade: "Caxias do Sul".into(),
                uf: "RS".into(),
                cep: "95020000".into(),
                principal: true,
            },
        )
        .unwrap();
        let ajustar = |ativa: bool| {
            m.rodar(
                "fiscal.ajustar_operacao.v1",
                &AjustarOperacao {
                    id: id_da_operacao(chave::DEVOLUCAO_COMPRA),
                    ativa,
                    natureza: "Devolução ao fornecedor".into(),
                },
            )
            .unwrap();
        };
        let devolucao = Id::novo();
        let dados = DadosDaDevolucao {
            chave_da_compra: Some("4".repeat(44)),
            numero_da_compra: "4600".into(),
            serie_da_compra: "1".into(),
            emissao_da_compra: Data::de_ymd(2026, 9, 1).unwrap(),
            motivo: "Produto com a embalagem avariada".into(),
            itens: vec![ItemDevolvidoNaNota {
                produto: cen.produto,
                ncm: String::new(),
                quantidade: Quantidade::unidades(1),
                valor_unitario: Preco::de_str("4").unwrap(),
                valor_bruto: Dinheiro::reais(4),
                desconto: Dinheiro::ZERO,
                origem: 0,
                icms: None,
                com_st: false,
                devolvido: cardeal_fiscal::DevolucaoDoItem::default(),
            }],
        };
        let emitir = || -> DocumentoResumo {
            let ctx = cardeal_modkit::Ctx::de_sessao(&m.sessao, &m.amb);
            let d = dados.clone();
            m.arm
                .escritor()
                .executar(
                    ContextoEscrita::novo(m.empresa, Id::novo(), Id::novo(), Id::novo()),
                    move |uow| {
                        emitir_nfe_de_devolucao_comum(devolucao, cen.cliente, &d, &ctx, uow)
                            .map_err(ErroArmazenamento::Dominio)
                    },
                )
                .unwrap()
                .valor
        };
        // Desativada: a nota nasce rejeitada, dizendo onde ativar (a devolução fica como está).
        ajustar(false);
        let rejeitada = emitir();
        assert_eq!(rejeitada.estado, EstadoDocumento::Rejeitada);
        let motivo = rejeitada.motivo.clone().unwrap_or_default();
        assert!(motivo.contains("está desativada"), "{motivo}");
        assert!(motivo.contains("Operações e regras"), "{motivo}");
        // Reativada, remonta no mesmo número, com a natureza da empresa e o CFOP da 120.
        ajustar(true);
        let pendente = emitir();
        assert_eq!(
            pendente.estado,
            EstadoDocumento::Pendente,
            "{:?}",
            pendente.motivo
        );
        assert_eq!(
            (pendente.id, pendente.numero),
            (rejeitada.id, rejeitada.numero)
        );
        let nfe = m.documento(pendente.id).nfe.unwrap();
        assert_eq!(nfe.natureza, "Devolução ao fornecedor");
        assert_eq!(nfe.itens[0].cfop, "5202");
    }

    #[test]
    fn simular_explica() {
        let m = Mundo::novo();
        let cen = m.cenario();
        m.configurar(1);
        let s: SimulacaoCfop = m.consultar(
            "fiscal.simular_cfop.v1",
            &SimularCfop {
                operacao: id_da_operacao(chave::VENDA_CONSUMIDOR),
                produto: cen.produto,
                pessoa: None,
            },
        );
        assert_eq!(s.cfop.as_deref(), Some("5102"), "{}", s.explicacao);
        assert!(
            s.explicacao.contains("Biblioteca padrão"),
            "{}",
            s.explicacao
        );
    }
}
