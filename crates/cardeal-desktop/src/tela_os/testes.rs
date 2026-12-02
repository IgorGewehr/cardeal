//! Testes ponta a ponta da tela de OS: motor real (SQLite temporário), admin logado.

use super::*;
use cardeal_kernel::{Preco, Quantidade};
use mod_clientes::{CriarPessoa as CriarCliente, PessoaCadastrada as ClienteCriado};
use mod_clientes::{TipoDocumento, TipoPessoa};
use mod_estoque::{
    CriarGrupoProduto, CriarLocal, CriarProduto, CriarUnidade, GrupoProdutoCriado, LocalCriado,
    ProdutoCriado, RegistrarEntrada, TipoLocal, UnidadeCriada,
};

/// Abre um motor real (SQLite em arquivo temporário) com o admin logado, cria cliente,
/// produto, local e 5 unidades em estoque, e abre uma OS. Devolve o que os testes usam.
struct Cenario {
    motor: Motor,
    sessao: Sessao,
    ctx: egui::Context,
    estado: EstadoTelaOs,
    os: Id,
    produto: Id,
    grupo: Id,
    /// Por último: a pasta do banco só some depois de o motor fechar (ver `testes_comum`).
    _pasta: tempfile::TempDir,
}

fn cenario() -> Cenario {
    let crate::testes_comum::MotorDeTeste {
        motor,
        sessao,
        _pasta: pasta,
    } = crate::testes_comum::motor_de_teste();

    let cliente: ClienteCriado = motor
        .executar(
            &sessao,
            "clientes.criar_pessoa.v1",
            &CriarCliente {
                tipo: TipoPessoa::Fisica,
                nome: "Cliente Teste".to_owned(),
                nome_fantasia: None,
                papel_inicial: PapelCliente::Cliente,
                documento_tipo: Some(TipoDocumento::Cpf),
                documento_numero: Some("52998224725".to_owned()),
                data_nascimento: None,
                endereco: None,
                contato: None,
            },
        )
        .expect("cliente");
    let grupo: GrupoProdutoCriado = motor
        .executar(
            &sessao,
            "estoque.criar_grupo_produto.v1",
            &CriarGrupoProduto {
                codigo: "PECAS".to_owned(),
                nome: "Peças".to_owned(),
                pai: None,
            },
        )
        .expect("grupo");
    let unidade: UnidadeCriada = motor
        .executar(
            &sessao,
            "estoque.criar_unidade.v1",
            &CriarUnidade {
                sigla: "UN".to_owned(),
                nome: "Unidade".to_owned(),
                fracionavel: false,
            },
        )
        .expect("unidade");
    let produto: ProdutoCriado = motor
        .executar(
            &sessao,
            "estoque.criar_produto.v1",
            &CriarProduto {
                grupo_produto: grupo.grupo_produto,
                nome: "Tela original".to_owned(),
                ncm: "85076000".to_owned(),
                unidade_padrao: unidade.unidade,
                codigo_barras: None,
                detalhes_tecnicos: None,
            },
        )
        .expect("produto");
    let local: LocalCriado = motor
        .executar(
            &sessao,
            "estoque.criar_local.v1",
            &CriarLocal {
                nome: "Depósito".to_owned(),
                tipo: TipoLocal::Deposito,
            },
        )
        .expect("local");
    motor
        .executar(
            &sessao,
            "estoque.registrar_entrada.v1",
            &RegistrarEntrada {
                produto: produto.produto,
                local: local.local,
                quantidade: Quantidade::unidades(5),
                custo_unitario: Preco::reais(90),
            },
        )
        .expect("entrada");
    let aberta: OrdemServicoAberta = motor
        .executar(
            &sessao,
            "os.abrir_ordem_servico.v1",
            &AbrirOrdemServico {
                cliente: cliente.pessoa,
                equipamento: "Notebook".to_owned(),
                defeito_relatado: "Tela quebrada".to_owned(),
                tecnico_responsavel: sessao.usuario(),
                garantia_dias: 90,
                ficha: mod_os::FichaEntrada::default(),
            },
        )
        .expect("abrir OS");

    let mut estado = EstadoTelaOs::default();
    estado.carregar(&motor, &sessao);
    Cenario {
        _pasta: pasta,
        motor,
        sessao,
        ctx: egui::Context::default(),
        estado,
        os: aberta.ordem_servico,
        produto: produto.produto,
        grupo: grupo.grupo_produto,
    }
}

fn disponivel(c: &Cenario) -> Quantidade {
    c.estado
        .produtos
        .iter()
        .find(|p| p.produto == c.produto)
        .expect("produto na lista")
        .disponivel
}

/// Laudo editável também em diagnóstico, e o formulário reabre preenchido com o atual.
#[test]
fn laudo_e_corrigido_em_diagnostico_e_o_formulario_reabre_preenchido() {
    let mut c = cenario();
    for (problema, diagnostico) in [
        ("Tela quebrada", None),
        ("Tela e flat quebrados", Some("Trocar")),
    ] {
        aplicar_e_recarregar(
            &c.ctx,
            &c.motor,
            &c.sessao,
            &mut c.estado,
            c.os,
            "os.registrar_laudo.v1",
            &RegistrarLaudo {
                ordem_servico: c.os,
                descricao_problema: problema.to_owned(),
                diagnostico: diagnostico.map(str::to_owned),
                tecnico: c.sessao.usuario(),
            },
            "ok",
        );
    }
    let d = c.estado.detalhe.as_ref().expect("detalhe");
    assert_eq!(d.ordem.estado, EstadoOs::EmDiagnostico);
    assert_eq!(c.estado.laudo_problema, "Tela e flat quebrados");
    assert_eq!(c.estado.laudo_diagnostico, "Trocar");
}

/// O caminho que antes travava: peça orçada, OS em execução, e a tela sem como aplicar.
/// Agora aplicar tira do estoque e libera "Concluir execução".
#[test]
fn aplicar_peca_pela_tela_baixa_o_estoque_e_destrava_a_conclusao() {
    let mut c = cenario();
    assert_eq!(
        c.estado.aplicar_local,
        c.estado.locais.first().map(|l| l.id)
    );

    let item_peca: Id = c
        .motor
        .executar(
            &c.sessao,
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: c.os,
                item: ItemOrcamentoNovo::Peca {
                    produto: c.produto,
                    quantidade: Quantidade::unidades(2),
                    preco_unitario: Preco::reais(160),
                },
            },
        )
        .expect("peça no orçamento");
    let ordem_servico = c.os;
    c.motor
        .executar(
            &c.sessao,
            "os.enviar_para_aprovacao.v1",
            &EnviarParaAprovacao { ordem_servico },
        )
        .expect("enviar para aprovação");
    c.motor
        .executar(
            &c.sessao,
            "os.aprovar_orcamento.v1",
            &AprovarOrcamentoOs {
                ordem_servico,
                identificacao_aprovador: "Cliente Teste".to_owned(),
            },
        )
        .expect("aprovar");
    c.motor
        .executar(
            &c.sessao,
            "os.iniciar_execucao.v1",
            &IniciarExecucao { ordem_servico },
        )
        .expect("iniciar execução");
    c.estado.abrir_detalhe(&c.motor, &c.sessao, c.os);
    assert_eq!(disponivel(&c), Quantidade::unidades(5));

    aplicar_pecas(
        &c.ctx,
        &c.motor,
        &c.sessao,
        &mut c.estado,
        c.os,
        &[item_peca],
    );

    let d = c.estado.detalhe.as_ref().expect("detalhe");
    assert!(
        d.itens_peca.iter().all(|i| i.aplicada),
        "a peça deveria constar aplicada"
    );
    assert_eq!(
        disponivel(&c),
        Quantidade::unidades(3),
        "duas unidades saíram do estoque"
    );
    c.motor
        .executar(
            &c.sessao,
            "os.concluir_execucao.v1",
            &ConcluirExecucao {
                ordem_servico: c.os,
            },
        )
        .expect("com a peça aplicada, a execução conclui");
}

/// Remover um item errado do orçamento devolve o total.
#[test]
fn remover_item_pela_tela_desconta_do_total() {
    let mut c = cenario();
    let item: Id = c
        .motor
        .executar(
            &c.sessao,
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: c.os,
                item: ItemOrcamentoNovo::MaoDeObra {
                    descricao: "Serviço lançado errado".to_owned(),
                    valor: "80,00".parse().expect("valor"),
                    tecnico: c.sessao.usuario(),
                    horas: None,
                },
            },
        )
        .expect("mão de obra");
    c.estado.abrir_detalhe(&c.motor, &c.sessao, c.os);
    assert!(!c
        .estado
        .detalhe
        .as_ref()
        .expect("detalhe")
        .ordem
        .valor_total
        .e_zero());

    aplicar_e_recarregar(
        &c.ctx,
        &c.motor,
        &c.sessao,
        &mut c.estado,
        c.os,
        "os.remover_item_orcamento.v1",
        &RemoverItemOrcamento {
            ordem_servico: c.os,
            item,
            tipo: TipoItemOrcamento::MaoDeObra,
        },
        "removido",
    );
    let d = c.estado.detalhe.as_ref().expect("detalhe");
    assert!(d.itens_mao_de_obra.is_empty());
    assert!(d.ordem.valor_total.e_zero());
}

/// Lança R$ 300 de mão de obra na OS do cenário e abre o detalhe — ponto de partida dos
/// testes de faturamento.
fn com_mao_de_obra_de_300(c: &mut Cenario) {
    let _: Id = c
        .motor
        .executar(
            &c.sessao,
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: c.os,
                item: ItemOrcamentoNovo::MaoDeObra {
                    descricao: "Troca de tela".to_owned(),
                    valor: "300,00".parse().expect("valor"),
                    tecnico: c.sessao.usuario(),
                    horas: None,
                },
            },
        )
        .expect("mão de obra");
    c.estado.abrir_detalhe(&c.motor, &c.sessao, c.os);
}

#[test]
fn faturar_a_prazo_gera_as_parcelas_em_aberto_no_financeiro() {
    let mut c = cenario();
    com_mao_de_obra_de_300(&mut c);
    let os = c.estado.detalhe.as_ref().expect("detalhe").ordem.clone();

    c.estado.dlg = Dlg::faturar();
    if let Dlg::Faturar(p) = &mut c.estado.dlg {
        p.condicao.a_prazo = true;
        p.condicao.parcelas = "3".to_owned();
        p.condicao.primeiro_vencimento = Data::hoje(Fuso::BRASILIA).mais_dias(30).to_string();
        p.condicao.intervalo_dias = "30".to_owned();
    }
    faturar_os(&c.ctx, &c.motor, &c.sessao, &mut c.estado, &os);

    let d = c.estado.detalhe.as_ref().expect("detalhe");
    assert_eq!(d.ordem.estado, EstadoOs::Faturada);
    let abertas: Vec<mod_financeiro::ItemTituloEmAberto> = c
        .motor
        .consultar(
            &c.sessao,
            "financeiro.titulos_a_receber_em_aberto.v1",
            &mod_financeiro::TitulosAReceberEmAberto,
        )
        .expect("em aberto");
    assert_eq!(abertas.len(), 3);
    let total = abertas
        .iter()
        .fold(Dinheiro::ZERO, |acc, p| acc + p.saldo());
    assert_eq!(total, "300,00".parse::<Dinheiro>().expect("valor"));
}

#[test]
fn faturar_a_vista_no_pix_cai_na_conta_bancaria_escolhida() {
    let mut c = cenario();
    com_mao_de_obra_de_300(&mut c);
    let os = c.estado.detalhe.as_ref().expect("detalhe").ordem.clone();
    let criar = |nome: &str| -> Id {
        let r: mod_financeiro::ContaBancariaCriada = c
            .motor
            .executar(
                &c.sessao,
                "financeiro.criar_conta_bancaria.v1",
                &mod_financeiro::CriarContaBancaria {
                    nome: nome.to_owned(),
                },
            )
            .expect("conta");
        r.conta
    };
    let _nubank = criar("Nubank");
    let inter = criar("Inter");

    c.estado.dlg = Dlg::faturar();
    if let Dlg::Faturar(p) = &mut c.estado.dlg {
        p.condicao.meio = Some(MeioPagamento::Pix);
        p.condicao.conta = Some(inter);
    }
    faturar_os(&c.ctx, &c.motor, &c.sessao, &mut c.estado, &os);

    let contas: Vec<mod_financeiro::ItemContaDisponivel> = c
        .motor
        .consultar(
            &c.sessao,
            "financeiro.contas_disponiveis.v1",
            &mod_financeiro::ContasDisponiveis,
        )
        .expect("contas");
    let saldo = |id: Id| contas.iter().find(|x| x.conta == id).expect("conta").saldo;
    assert_eq!(saldo(inter), "300,00".parse::<Dinheiro>().expect("valor"));
    assert!(saldo(_nubank).e_zero());
}

#[test]
fn nova_os_com_cliente_novo_pela_tela_cadastra_e_abre_juntos() {
    let mut c = cenario();
    let clientes_antes = c.estado.clientes.len();
    c.estado.dlg = Dlg::nova();
    if let Dlg::Nova {
        cliente: pessoa,
        equipamento,
        defeito_relatado,
        ..
    } = &mut c.estado.dlg
    {
        pessoa.novo = true;
        pessoa.nome = "Oficina do Zé".to_owned();
        pessoa.telefone = "31999990000".to_owned();
        pessoa.email = "ze@oficina.com".to_owned();
        *equipamento = "Parafusadeira Makita".to_owned();
        *defeito_relatado = "Bateria não segura carga".to_owned();
    }
    abrir_os(&c.ctx, &c.motor, &c.sessao, &mut c.estado);

    assert_eq!(c.estado.clientes.len(), clientes_antes + 1);
    let d = c.estado.detalhe.as_ref().expect("detalhe da OS aberta");
    assert_eq!(d.ordem.equipamento, "Parafusadeira Makita");
    let novo = c
        .estado
        .clientes
        .iter()
        .find(|p| p.nome == "Oficina do Zé")
        .expect("cliente novo");
    assert_eq!(d.ordem.cliente, novo.pessoa);
}

#[test]
fn busca_da_lista_acha_pelo_nome_do_cliente_e_respeita_o_status() {
    let mut c = cenario();
    c.estado.busca = "cliente teste".to_owned();
    c.estado.buscar_ordens(&c.motor, &c.sessao);
    assert_eq!(c.estado.ordens.len(), 1);

    c.estado.busca = "ninguém com esse nome".to_owned();
    c.estado.buscar_ordens(&c.motor, &c.sessao);
    assert!(c.estado.ordens.is_empty());

    c.estado.busca.clear();
    c.estado.filtro_status = Some(FiltroStatusOs::Um(EstadoOs::Faturada));
    c.estado.buscar_ordens(&c.motor, &c.sessao);
    assert!(c.estado.ordens.is_empty());
    // Os indicadores continuam olhando a fila ativa inteira.
    assert_eq!(c.estado.ativas.len(), 1);
}

#[test]
fn peca_escolhida_sugere_quantidade_1_e_o_ultimo_preco_cobrado() {
    let mut c = cenario();
    let _: Id = c
        .motor
        .executar(
            &c.sessao,
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: c.os,
                item: ItemOrcamentoNovo::Peca {
                    produto: c.produto,
                    quantidade: Quantidade::unidades(1),
                    preco_unitario: Preco::reais(245),
                },
            },
        )
        .expect("peça");
    c.estado.limpar_campos();
    sugerir_preco(&c.motor, &c.sessao, &mut c.estado, c.produto);
    assert_eq!(c.estado.peca_qtd, "1");
    assert_eq!(c.estado.peca_preco, "245,00");
    assert!(c.estado.peca_preco_dica.starts_with("Último preço"));
}

#[test]
fn nova_os_grava_a_ficha_e_a_lista_conta_a_atrasada() {
    let mut c = cenario();
    c.estado.dlg = Dlg::nova();
    let cliente = c.estado.ordens[0].cliente;
    if let Dlg::Nova {
        cliente: pessoa,
        equipamento,
        defeito_relatado,
        ficha,
        ..
    } = &mut c.estado.dlg
    {
        pessoa.selecionada = Some(cliente);
        *equipamento = "Tablet".to_owned();
        *defeito_relatado = "Não carrega".to_owned();
        ficha.previsao = Data::hoje(Fuso::BRASILIA).mais_dias(-2).to_string();
        ficha.numero_serie = "SN-778".to_owned();
    }
    abrir_os(&c.ctx, &c.motor, &c.sessao, &mut c.estado);
    let d = c.estado.detalhe.as_ref().expect("detalhe");
    assert_eq!(d.ordem.ficha.numero_serie, "SN-778");
    let hoje = Data::hoje(Fuso::BRASILIA);
    assert_eq!(
        c.estado
            .ativas
            .iter()
            .filter(|o| o.ficha.atrasada_em(hoje))
            .count(),
        1
    );
    // O histórico do aparelho da OS nova não inclui ela mesma nem o notebook do cenário.
    assert!(c.estado.historico.is_empty());
}

#[test]
fn mensagem_do_whatsapp_acompanha_o_estado_da_os() {
    let mut c = cenario();
    c.estado.abrir_detalhe(&c.motor, &c.sessao, c.os);
    let d = c.estado.detalhe.clone().expect("detalhe");
    let msg = mensagem_whatsapp(&c.estado, &d);
    assert!(msg.starts_with("Olá, Cliente!"), "{msg}");
    assert!(msg.contains("Recebemos seu Notebook"), "{msg}");
}

#[test]
fn proximo_passo_e_linha_do_tempo_acompanham_o_fluxo() {
    let mut c = cenario();
    c.estado.abrir_detalhe(&c.motor, &c.sessao, c.os);
    let d = c.estado.detalhe.clone().expect("detalhe");
    // Aberta e sem orçamento: nada a empurrar ainda.
    assert_eq!(proximo_passo(&d), None);
    let passos = passos_da_linha_do_tempo(&d, &c.estado.usuarios);
    assert_eq!(passos[0].titulo, "Aberta");
    assert_eq!(
        passos[0].situacao,
        cardeal_ui::molecules::SituacaoPasso::Atual
    );
    assert!(passos[0].detalhe.contains("Igor"), "{:?}", passos[0]);
    assert_eq!(
        passos.last().map(|p| p.titulo.as_str()),
        Some("Faturada"),
        "o resto do caminho aparece como pendente"
    );

    let _: Id = c
        .motor
        .executar(
            &c.sessao,
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: c.os,
                item: ItemOrcamentoNovo::MaoDeObra {
                    descricao: "Reparo".to_owned(),
                    valor: "90,00".parse().expect("valor"),
                    tecnico: c.sessao.usuario(),
                    horas: None,
                },
            },
        )
        .expect("mão de obra");
    c.estado.abrir_detalhe(&c.motor, &c.sessao, c.os);
    let d = c.estado.detalhe.clone().expect("detalhe");
    // No balcão o passo natural é iniciar o serviço; o orçamento formal é a alternativa.
    assert_eq!(proximo_passo(&d), Some(ProximoPasso::IniciarServico));

    executar_proximo(
        &c.ctx,
        &c.motor,
        &c.sessao,
        &mut c.estado,
        c.os,
        ProximoPasso::EnviarParaAprovacao,
    );
    let d = c.estado.detalhe.clone().expect("detalhe");
    assert_eq!(d.ordem.estado, EstadoOs::AguardandoAprovacao);
    assert_eq!(proximo_passo(&d), Some(ProximoPasso::Aprovar));
    let passos = passos_da_linha_do_tempo(&d, &c.estado.usuarios);
    let feitos: Vec<&str> = passos
        .iter()
        .filter(|p| p.situacao != cardeal_ui::molecules::SituacaoPasso::Pendente)
        .map(|p| p.titulo.as_str())
        .collect();
    assert_eq!(feitos, vec!["Aberta", "Orçamento enviado"]);
    assert_eq!(
        passos
            .iter()
            .find(|p| p.situacao == cardeal_ui::molecules::SituacaoPasso::Pendente)
            .map(|p| p.titulo.as_str()),
        Some("Orçamento aprovado")
    );

    // Aprovar sem dizer quem aprovou não abre a confirmação.
    executar_proximo(
        &c.ctx,
        &c.motor,
        &c.sessao,
        &mut c.estado,
        c.os,
        ProximoPasso::Aprovar,
    );
    assert!(c.estado.confirmar_acao.is_none());
}

#[test]
fn peca_nova_pelo_orcamento_vai_para_a_lista_de_compras_e_chega_pela_tela() {
    let mut c = cenario();
    c.estado.abrir_detalhe(&c.motor, &c.sessao, c.os);
    // Nada escolhido na lista, só o nome digitado: vira peça nova.
    c.estado.peca_busca = "Conector de carga USB-C".to_owned();
    c.estado.peca_preco = "60,00".to_owned();
    adicionar_peca(&c.ctx, &c.motor, &c.sessao, &mut c.estado, c.os);
    let d = c.estado.detalhe.clone().expect("detalhe");
    assert_eq!(d.itens_peca.len(), 1);
    let item = d.itens_peca[0].clone();
    assert_eq!(
        nome_do_produto(&c.estado.produtos, item.produto),
        "Conector de carga USB-C"
    );
    // Sem saldo: está na lista de compras e a etiqueta diz "a comprar".
    assert!(c
        .estado
        .pecas_a_comprar
        .iter()
        .any(|p| p.item_peca == item.id));
    assert!(falta_no_estoque(
        &item,
        &c.estado.produtos,
        Quantidade::ZERO
    ));

    // Chegou, a prazo, pelo diálogo.
    let mut f = FormChegada::novo(c.os, item.id, None, "Conector".to_owned(), true);
    f.custo = "22,50".to_owned();
    f.fornecedor = "Loja do centro".to_owned();
    f.pagamento.condicao.a_prazo = true;
    f.pagamento.condicao.primeiro_vencimento = Data::hoje(Fuso::BRASILIA).mais_dias(10).to_string();
    c.estado.dlg = Dlg::Chegou(Box::new(f));
    registrar_chegada(&c.ctx, &c.motor, &c.sessao, &mut c.estado);

    let d = c.estado.detalhe.clone().expect("volta para a OS");
    assert!(d.itens_peca[0].aplicada);
    assert_eq!(d.itens_peca[0].custo_unitario, Preco::centavos(2250));
    assert!(c.estado.pecas_a_comprar.is_empty());
}

#[test]
fn margem_prevista_estima_a_peca_pelo_custo_medio_ate_ela_ser_aplicada() {
    let mut c = cenario();
    let _: Id = c
        .motor
        .executar(
            &c.sessao,
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: c.os,
                item: ItemOrcamentoNovo::Peca {
                    produto: c.produto,
                    quantidade: Quantidade::unidades(2),
                    preco_unitario: Preco::reais(250),
                },
            },
        )
        .expect("peça");
    c.estado.abrir_detalhe(&c.motor, &c.sessao, c.os);
    let m = c.estado.margem_prevista.clone().expect("painel de margem");
    // Pendente: custo médio do estoque (R$ 90) × 2, marcado como estimativa.
    assert_eq!(m.painel.receita, Dinheiro::reais(500));
    assert_eq!(m.painel.custo, Dinheiro::reais(180));
    assert!(m.custo_estimado);
}

#[test]
fn nova_os_a_partir_da_ficha_do_cliente_ja_vem_com_ele() {
    let mut c = cenario();
    let cliente = c.estado.ordens[0].cliente;
    c.estado.nova_para_cliente(cliente);
    let Dlg::Nova {
        cliente: pessoa, ..
    } = &c.estado.dlg
    else {
        panic!("abriu outro diálogo");
    };
    assert_eq!(pessoa.selecionada, Some(cliente));
}

/// Regressão: o "Editar" da lista só funcionava na última linha (o closure por linha
/// sobrescrevia o clique com o `None` das seguintes).
#[test]
fn editar_da_lista_funciona_em_qualquer_linha() {
    let mut c = cenario();
    let primeira = c.os;
    c.estado.carregar(&c.motor, &c.sessao);
    let cliente = c.estado.ordens[0].cliente;
    let segunda: OrdemServicoAberta = c
        .motor
        .executar(
            &c.sessao,
            "os.abrir_ordem_servico.v1",
            &AbrirOrdemServico {
                cliente,
                equipamento: "Segundo aparelho".to_owned(),
                defeito_relatado: "não liga".to_owned(),
                tecnico_responsavel: c.sessao.usuario(),
                garantia_dias: 90,
                ficha: mod_os::FichaEntrada::default(),
            },
        )
        .expect("segunda OS");
    let segunda = segunda.ordem_servico;
    cardeal_ui::tokens::instalar_fontes(&c.ctx);
    cardeal_ui::tokens::instalar_estilo(&c.ctx, cardeal_ui::tokens::Tema::Claro);
    c.estado.carregar(&c.motor, &c.sessao);
    assert_eq!(c.estado.ordens.len(), 2);
    let ctx = c.ctx.clone();
    let roda = |c: &mut Cenario, evs: Vec<egui::Event>| {
        let entrada = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            events: evs,
            ..Default::default()
        };
        let _ = ctx.run(entrada, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                mostrar(ui, &c.motor, &c.sessao, &mut c.estado);
            });
        });
    };
    roda(&mut c, vec![]);
    roda(&mut c, vec![]);
    let mut abertas = std::collections::HashSet::new();
    for y in (400..600).step_by(4) {
        for x in (1010..1070).step_by(10) {
            c.estado.dlg = Dlg::Fechado;
            let p = egui::pos2(x as f32, y as f32);
            roda(&mut c, vec![egui::Event::PointerMoved(p)]);
            let b = |pressed| egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            roda(&mut c, vec![b(true)]);
            roda(&mut c, vec![b(false)]);
            roda(&mut c, vec![]);
            if let Dlg::EditarDados(id) = c.estado.dlg {
                abertas.insert(id);
            }
        }
    }
    assert!(
        abertas.contains(&primeira) && abertas.contains(&segunda),
        "{abertas:?}"
    );
}

#[test]
fn custo_hora_da_equipe_grava_padrao_e_por_tecnico_so_o_que_mudou() {
    let c = cenario();
    let mut estado = EstadoTelaOs::default();
    estado.carregar(&c.motor, &c.sessao);
    assert!(!estado.usuarios.is_empty(), "o dono é o primeiro técnico");
    let usuarios = estado.usuarios.clone();
    estado.custo_hora.carregar(&c.motor, &c.sessao, &usuarios);
    let eu = usuarios[0].id;

    estado.custo_hora.padrao = "abc".into();
    assert!(super::custo_hora::salvar(&c.motor, &c.sessao, &mut estado).is_err());
    estado.custo_hora.padrao = "30,00".into();
    estado.custo_hora.tecnicos.insert(eu, "45,50".into());
    assert_eq!(
        super::custo_hora::salvar(&c.motor, &c.sessao, &mut estado),
        Ok(2)
    );
    // Salvar de novo sem mexer não grava nada.
    assert_eq!(
        super::custo_hora::salvar(&c.motor, &c.sessao, &mut estado),
        Ok(0)
    );
    let tabela: mod_os::custo_hora::TabelaCustoHora = c
        .motor
        .consultar(&c.sessao, "os.custos_hora.v1", &mod_os::CustosHora)
        .expect("tabela");
    assert_eq!(tabela.padrao, Some(Dinheiro::reais(30)));
    assert_eq!(tabela.do_tecnico(eu), Some(Dinheiro::centavos(4_550)));

    // Apagar o do técnico volta ao padrão.
    estado.custo_hora.tecnicos.insert(eu, String::new());
    assert_eq!(
        super::custo_hora::salvar(&c.motor, &c.sessao, &mut estado),
        Ok(1)
    );
    let tabela: mod_os::custo_hora::TabelaCustoHora = c
        .motor
        .consultar(&c.sessao, "os.custos_hora.v1", &mod_os::CustosHora)
        .expect("tabela");
    assert_eq!(tabela.do_tecnico(eu), Some(Dinheiro::reais(30)));

    // O diálogo desenha num quadro de verdade.
    estado.dlg = Dlg::CustoHora;
    let ctx = egui::Context::default();
    cardeal_ui::tokens::instalar_fontes(&ctx);
    cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
    for _ in 0..2 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            super::custo_hora::dialogo(ctx, &c.motor, &c.sessao, &mut estado);
        });
    }
}

#[test]
fn os_faturada_emite_a_nfse_e_mostra_o_que_corrigir() {
    let mut c = cenario();
    com_mao_de_obra_de_300(&mut c);
    let os = c.estado.detalhe.as_ref().expect("detalhe").ordem.clone();
    c.estado.dlg = Dlg::faturar();
    faturar_os(&c.ctx, &c.motor, &c.sessao, &mut c.estado, &os);
    let emitir = |c: &Cenario| -> Result<mod_fiscal::nfse::NfseResumo, cardeal_kernel::Erro> {
        c.motor.executar(
            &c.sessao,
            "fiscal.emitir_nfse_da_os.v1",
            &mod_fiscal::nfse::EmitirNfseDaOs { ordem: c.os },
        )
    };
    // Sem a configuração da NFS-e, o erro diz onde configurar.
    assert!(emitir(&c)
        .unwrap_err()
        .mensagem
        .contains("Configurações › Fiscal"));
    let _: mod_fiscal::nfse::ConfiguracaoNfse = c
        .motor
        .executar(
            &c.sessao,
            "fiscal.configurar_nfse.v1",
            &mod_fiscal::nfse::ConfigurarNfse {
                codigo_tributacao_nacional: "14.01.01".into(),
                item_lc116: "14.01".into(),
                codigo_tributacao_municipal: None,
                nbs: None,
                aliquota: cardeal_kernel::Percentual::de_str("6").expect("percentual"),
                serie: 900,
                proximo_numero: None,
            },
        )
        .expect("configurar");
    // A empresa ainda sem dados fiscais nem certificado: a NFS-e nasce rejeitada, com o porquê.
    let n = emitir(&c).expect("emitir");
    assert_eq!(n.estado, mod_fiscal::nfse::EstadoNfse::Rejeitada);
    assert_eq!(n.total, "300,00".parse::<Dinheiro>().expect("valor"));
    assert!(n.motivo.expect("motivo").contains("certificado"));

    // O detalhe da OS faturada desenha a seção da NFS-e.
    c.estado.dlg = Dlg::Fechado;
    let ctx = egui::Context::default();
    cardeal_ui::tokens::instalar_fontes(&ctx);
    cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
    for _ in 0..2 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                mostrar(ui, &c.motor, &c.sessao, &mut c.estado);
            });
        });
    }
}

#[test]
fn iniciar_servico_no_balcao_pela_tela_vai_direto_para_execucao() {
    let mut c = cenario();
    let _: Id = c
        .motor
        .executar(
            &c.sessao,
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: c.os,
                item: ItemOrcamentoNovo::MaoDeObra {
                    descricao: "Troca de bateria".to_owned(),
                    valor: "120,00".parse().expect("valor"),
                    tecnico: c.sessao.usuario(),
                    horas: None,
                },
            },
        )
        .expect("mão de obra");
    c.estado.abrir_detalhe(&c.motor, &c.sessao, c.os);
    executar_proximo(
        &c.ctx,
        &c.motor,
        &c.sessao,
        &mut c.estado,
        c.os,
        ProximoPasso::IniciarServico,
    );
    let d = c.estado.detalhe.clone().expect("detalhe");
    assert_eq!(d.ordem.estado, EstadoOs::EmExecucao);
    assert!(d
        .ordem
        .aprovado_por
        .as_deref()
        .is_some_and(|a| a.contains("balcão")));
    assert_eq!(proximo_passo(&d), Some(ProximoPasso::ConcluirExecucao));
}

#[test]
fn custo_e_preco_da_peca_sao_opcionais_e_um_vale_pelo_outro() {
    use super::orcamento::valores_da_peca;
    let p = |t: &str| t.parse::<Preco>().unwrap();
    assert_eq!(valores_da_peca("", ""), Some((Preco::ZERO, Preco::ZERO)));
    assert_eq!(valores_da_peca("100", ""), Some((p("100"), p("100"))));
    assert_eq!(valores_da_peca("", "150"), Some((p("150"), p("150"))));
    assert_eq!(valores_da_peca("100", "150"), Some((p("100"), p("150"))));
    assert_eq!(valores_da_peca("x", ""), None);
}

fn margem_de_15_em_pecas(c: &Cenario) {
    c.motor
        .executar(
            &c.sessao,
            "estoque.definir_margem_do_grupo.v1",
            &mod_estoque::DefinirMargemDoGrupo {
                grupo: c.grupo,
                margem: Some(Percentual::pontos(15)),
            },
        )
        .expect("margem");
}

fn markup_do_produto(c: &Cenario, custo: Option<Dinheiro>) -> Preco {
    let s: mod_estoque::SugestaoDePreco = c
        .motor
        .consultar(
            &c.sessao,
            "estoque.preco_sugerido_do_produto.v1",
            &mod_estoque::PrecoSugeridoDoProduto {
                produto: c.produto,
                custo,
            },
        )
        .expect("sugestão");
    Preco::centavos(s.sugerido.expect("preço").preco.em_centavos())
}

#[test]
fn peca_do_estoque_sem_tabela_vem_com_o_preco_do_markup() {
    let mut c = cenario();
    margem_de_15_em_pecas(&c);
    c.estado.limpar_campos();
    sugerir_preco(&c.motor, &c.sessao, &mut c.estado, c.produto);
    assert_eq!(c.estado.peca_preco, markup_do_produto(&c, None).formatar());
    assert!(
        c.estado
            .peca_preco_dica
            .starts_with("Sugerido pela categoria Peças"),
        "{}",
        c.estado.peca_preco_dica
    );
    // A conta do preço vem junto, e fecha: custo + parcelas + lucro = preço.
    let conta = c.estado.peca_conta.clone().expect("conta do preço");
    let soma = conta
        .parcelas
        .iter()
        .fold(conta.custo + conta.lucro, |a, p| a + p.valor);
    assert_eq!(soma, conta.preco);
}

#[test]
fn peca_nova_digitada_calcula_o_preco_ao_digitar_o_custo() {
    let mut c = cenario();
    margem_de_15_em_pecas(&c);
    c.estado.carregar(&c.motor, &c.sessao);
    c.estado.abrir_detalhe(&c.motor, &c.sessao, c.os);
    c.estado.peca_busca = "Tela A52".to_owned();
    c.estado.peca_custo = "15,00".to_owned();
    recalcular_preco_pelo_custo(&c.motor, &c.sessao, &mut c.estado);
    let esperado: mod_estoque::SugestaoDePreco = c
        .motor
        .consultar(
            &c.sessao,
            "estoque.preco_sugerido_no_grupo.v1",
            &mod_estoque::PrecoSugeridoNoGrupo {
                grupo: c.grupo,
                custo: Dinheiro::reais(15),
            },
        )
        .expect("sugestão");
    let preco = Preco::centavos(esperado.sugerido.expect("preço").preco.em_centavos());
    assert_eq!(c.estado.peca_preco, preco.formatar());
    assert!(preco > Preco::reais(15), "o markup soma ao custo");

    adicionar_peca(&c.ctx, &c.motor, &c.sessao, &mut c.estado, c.os);
    let d = c.estado.detalhe.clone().expect("detalhe");
    let item = d.itens_peca.last().expect("peça").clone();
    assert_eq!(item.preco_unitario, preco);
    assert_eq!(item.custo_unitario, Preco::reais(15));
}

#[test]
fn preco_digitado_pelo_usuario_nao_muda_com_o_custo() {
    let mut c = cenario();
    margem_de_15_em_pecas(&c);
    c.estado.carregar(&c.motor, &c.sessao);
    c.estado.peca_busca = "Tela A52".to_owned();
    c.estado.peca_preco = "40,00".to_owned();
    c.estado.peca_preco_manual = true;
    c.estado.peca_custo = "15,00".to_owned();
    recalcular_preco_pelo_custo(&c.motor, &c.sessao, &mut c.estado);
    assert_eq!(c.estado.peca_preco, "40,00");
}

#[test]
fn tabela_de_preco_vence_o_markup() {
    let mut c = cenario();
    margem_de_15_em_pecas(&c);
    let tabela: mod_vendas::TabelaPrecoCriada = c
        .motor
        .executar(
            &c.sessao,
            "vendas.criar_tabela_preco.v1",
            &mod_vendas::CriarTabelaPreco {
                nome: "Balcão".into(),
                tipo: mod_vendas::TipoTabela::Venda,
                vigente_de: Data::hoje(Fuso::BRASILIA).mais_dias(-1),
                vigente_ate: None,
            },
        )
        .expect("tabela");
    let _: mod_vendas::RegraPrecoCriada = c
        .motor
        .executar(
            &c.sessao,
            "vendas.criar_regra_preco.v1",
            &mod_vendas::CriarRegraPreco {
                tabela_preco: tabela.tabela_preco,
                alvo_produto: Some(c.produto),
                alvo_grupo: None,
                quantidade_minima: None,
                preco: Preco::reais(300),
                periodo_de: None,
                periodo_ate: None,
            },
        )
        .expect("regra");
    c.estado.limpar_campos();
    sugerir_preco(&c.motor, &c.sessao, &mut c.estado, c.produto);
    assert_eq!(c.estado.peca_preco, "300,00");
    assert!(c.estado.peca_preco_dica.starts_with("Preço da tabela"));
}

#[test]
fn escolher_sugestao_respeita_a_ordem() {
    let t = Some((Preco::reais(3), "tabela".to_owned()));
    let m = Some((Preco::reais(2), "markup".to_owned()));
    let u = Some((Preco::reais(1), "último".to_owned()));
    assert_eq!(escolher_sugestao(t.clone(), m.clone(), u.clone()), t);
    assert_eq!(escolher_sugestao(None, m.clone(), u.clone()), m);
    assert_eq!(escolher_sugestao(None, None, u.clone()), u);
    assert_eq!(escolher_sugestao(None, None, None), None);
}

#[test]
fn rendimento_mostra_a_os_faturada_com_as_somas() {
    let mut c = cenario();
    com_mao_de_obra_de_300(&mut c);
    let os = c.estado.detalhe.as_ref().expect("detalhe").ordem.clone();
    c.estado.dlg = Dlg::faturar();
    if let Dlg::Faturar(p) = &mut c.estado.dlg {
        p.condicao.a_prazo = true;
        p.condicao.parcelas = "1".to_owned();
        p.condicao.primeiro_vencimento = Data::hoje(Fuso::BRASILIA).mais_dias(30).to_string();
        p.condicao.intervalo_dias = "30".to_owned();
    }
    faturar_os(&c.ctx, &c.motor, &c.sessao, &mut c.estado, &os);
    c.estado.dlg = Dlg::Fechado;
    c.estado.aba = AbaOs::Rendimento;
    let ctx = egui::Context::default();
    cardeal_ui::tokens::instalar_fontes(&ctx);
    cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
    for _ in 0..2 {
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                mostrar(ui, &c.motor, &c.sessao, &mut c.estado);
            });
        });
    }
    let r = &c.estado.rendimento;
    assert!(r.erro().is_none(), "{:?}", r.erro());
    assert_eq!(r.totais().ordens, 1);
    assert_eq!(
        r.totais().receita(),
        "300,00".parse::<Dinheiro>().expect("valor")
    );
}

/// Pedido do usuário (2026-12-02): com a OS em execução, o serviço lançado se edita e se
/// remove, e o total acompanha. A peça já aplicada continua sem sair.
#[test]
fn servico_em_execucao_se_edita_e_se_remove() {
    let mut c = cenario();
    let servico: Id = c
        .motor
        .executar(
            &c.sessao,
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: c.os,
                item: ItemOrcamentoNovo::MaoDeObra {
                    descricao: "Troca de subplaca".to_owned(),
                    valor: "85,00".parse().expect("valor"),
                    tecnico: c.sessao.usuario(),
                    horas: None,
                },
            },
        )
        .expect("mão de obra");
    let peca: Id = c
        .motor
        .executar(
            &c.sessao,
            "os.montar_orcamento.v1",
            &MontarOrcamentoOs {
                ordem_servico: c.os,
                item: ItemOrcamentoNovo::Peca {
                    produto: c.produto,
                    quantidade: Quantidade::unidades(1),
                    preco_unitario: Preco::reais(45),
                },
            },
        )
        .expect("peça");
    c.estado.abrir_detalhe(&c.motor, &c.sessao, c.os);
    executar_proximo(
        &c.ctx,
        &c.motor,
        &c.sessao,
        &mut c.estado,
        c.os,
        ProximoPasso::IniciarServico,
    );
    assert_eq!(
        c.estado.detalhe.as_ref().expect("detalhe").ordem.estado,
        EstadoOs::EmExecucao
    );

    aplicar_e_recarregar(
        &c.ctx,
        &c.motor,
        &c.sessao,
        &mut c.estado,
        c.os,
        "os.editar_item_mao_de_obra.v1",
        &mod_os::EditarItemMaoDeObra {
            ordem_servico: c.os,
            item: servico,
            descricao: "  Troca de subplaca e conector ".to_owned(),
            valor: "120,00".parse().expect("valor"),
            horas: Some(Quantidade::unidades(1)),
        },
        "editado",
    );
    let d = c.estado.detalhe.as_ref().expect("detalhe");
    let item = &d.itens_mao_de_obra[0];
    assert_eq!(item.descricao, "Troca de subplaca e conector");
    assert_eq!(item.valor, "120,00".parse().expect("valor"));
    assert_eq!(item.horas, Some(Quantidade::unidades(1)));
    assert_eq!(d.ordem.valor_total, "165,00".parse().expect("valor"));

    // Descrição vazia não passa.
    let vazio: Result<(), _> = c.motor.executar(
        &c.sessao,
        "os.editar_item_mao_de_obra.v1",
        &mod_os::EditarItemMaoDeObra {
            ordem_servico: c.os,
            item: servico,
            descricao: "   ".to_owned(),
            valor: "1,00".parse().expect("valor"),
            horas: None,
        },
    );
    assert!(vazio.is_err());

    aplicar_e_recarregar(
        &c.ctx,
        &c.motor,
        &c.sessao,
        &mut c.estado,
        c.os,
        "os.remover_item_orcamento.v1",
        &RemoverItemOrcamento {
            ordem_servico: c.os,
            item: servico,
            tipo: TipoItemOrcamento::MaoDeObra,
        },
        "removido",
    );
    let d = c.estado.detalhe.as_ref().expect("detalhe");
    assert!(d.itens_mao_de_obra.is_empty());
    assert_eq!(d.ordem.valor_total, "45,00".parse().expect("valor"));

    // A peça aplicada já baixou o estoque: não sai da OS.
    aplicar_pecas(&c.ctx, &c.motor, &c.sessao, &mut c.estado, c.os, &[peca]);
    let r: Result<(), _> = c.motor.executar(
        &c.sessao,
        "os.remover_item_orcamento.v1",
        &RemoverItemOrcamento {
            ordem_servico: c.os,
            item: peca,
            tipo: TipoItemOrcamento::Peca,
        },
    );
    assert!(r.is_err(), "peça aplicada não deveria sair da OS");
}
