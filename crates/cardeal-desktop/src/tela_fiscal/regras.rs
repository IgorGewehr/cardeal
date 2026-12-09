//! Configurações › Fiscal › **Operações e regras**: o CFOP de cada nota sai daqui (ADR-0023).
//! Em cima, as operações da empresa (ativar, trocar a natureza impressa); escolhida uma, as
//! regras de CFOP dela — da biblioteca padrão do Lunno, do cadastro do produto ou da
//! empresa — com nova, editar e encerrar; embaixo, o simulador ("que CFOP sai?") e, com outra
//! empresa no grupo, copiar uma regra de lá. Sem `fiscal.regras.editar`, tudo em leitura.

use cardeal_cliente::{EmpresaDoGrupo, Motor, Sessao};
use cardeal_kernel::{CodigoErro, Data, Erro, Fuso, Id};
use cardeal_ui::atoms::{Botao, Caixa, Etiqueta, Rotulo, Tom};
use cardeal_ui::molecules::{
    AcaoRegistro, AcoesLinha, AcoesRegistro, Campo, OpcaoBusca, SecaoExpansivel, SeletorBusca,
    SeletorOpcao, TituloComAjuda,
};
use cardeal_ui::organisms::{
    dialogo_confirmacao, notificar, ColunaGrade, Dialogo, EstadoSeletorArvore, Grade, NoArvore,
    Notificacao, Painel, SeletorEmArvore,
};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_fiscal::motor::{
    Condicoes, Destino, EstadoRegra, FonteRegra, Operacao, Regime, TipoDestinatario, TipoOperacao,
};
use mod_fiscal::{
    AjustarOperacao, CopiarRegraDeOutraEmpresa, EncerrarRegra, GravarRegraDeCfop, OperacoesFiscais,
    RegraGravada, RegraNaLista, RegrasDaOperacao, RegrasDeOutraEmpresa, SimulacaoCfop, SimularCfop,
};

const FUSO: Fuso = Fuso::BRASILIA;

/// O aviso fixo do topo.
pub const AVISO_BIBLIOTECA: &str =
    "Os CFOPs da biblioteca padrão são sugestões a confirmar com o seu contador.";

/// O formulário de uma regra (nova ou editada).
#[derive(Clone, Default)]
pub struct FormRegra {
    /// A regra que muda (`None` = nova).
    pub id: Option<String>,
    pub destino: Option<Option<Destino>>,
    pub destinatario: Option<Option<TipoDestinatario>>,
    pub com_st: Option<Option<bool>>,
    pub regime: Option<Option<Regime>>,
    pub uf_destino: String,
    pub ncm: String,
    pub grupo: Option<Id>,
    seletor_grupo: EstadoSeletorArvore,
    pub produto: Option<Id>,
    busca_produto: String,
    pub cfop: String,
    pub prioridade: String,
    pub vigencia: String,
    pub erro: Option<String>,
}

impl FormRegra {
    pub(crate) fn nova() -> Self {
        Self {
            destino: Some(None),
            destinatario: Some(None),
            com_st: Some(None),
            regime: Some(None),
            prioridade: "0".into(),
            vigencia: Data::hoje(FUSO).formatar(),
            ..Self::default()
        }
    }

    fn de(r: &RegraNaLista) -> Self {
        let c = &r.regra.condicoes;
        Self {
            id: Some(r.regra.id.clone()),
            destino: Some(c.destino),
            destinatario: Some(c.destinatario),
            com_st: Some(c.com_st),
            regime: Some(c.regime_emitente),
            uf_destino: c.uf_destino.clone().unwrap_or_default(),
            ncm: c.ncm_prefixo.clone().unwrap_or_default(),
            grupo: c.grupo_produto,
            produto: c.produto,
            cfop: r.regra.resultado.valor().to_string(),
            prioridade: r.regra.prioridade.to_string(),
            vigencia: Data::hoje(FUSO).formatar(),
            ..Self::default()
        }
    }

    /// As condições do formulário, para a operação dada.
    fn condicoes(&self, operacao: Id) -> Condicoes {
        let texto = |s: &str| {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_uppercase())
        };
        Condicoes {
            operacao: Some(operacao),
            grupo_produto: self.grupo,
            produto: self.produto,
            ncm_prefixo: texto(&self.ncm)
                .map(|n| n.chars().filter(char::is_ascii_digit).collect::<String>())
                .filter(|n| !n.is_empty()),
            uf_destino: texto(&self.uf_destino),
            destino: self.destino.flatten(),
            destinatario: self.destinatario.flatten(),
            regime_emitente: self.regime.flatten(),
            com_st: self.com_st.flatten(),
            ..Condicoes::default()
        }
    }
}

/// O simulador.
#[derive(Clone, Default)]
pub struct FormSimulacao {
    pub operacao: Option<Id>,
    pub produto: Option<Id>,
    busca_produto: String,
    pub pessoa: Option<Id>,
    busca_pessoa: String,
    pub resultado: Option<SimulacaoCfop>,
}

/// O estado da seção.
#[derive(Default)]
pub struct EstadoRegras {
    pub operacoes: Vec<Operacao>,
    /// A operação escolhida.
    pub operacao: Option<Id>,
    pub regras: Vec<RegraNaLista>,
    /// O diálogo da regra aberto.
    pub dialogo: Option<FormRegra>,
    /// A operação em edição: (operação, ativa, natureza).
    pub natureza: Option<(Id, bool, String)>,
    /// A regra a encerrar (confirmação).
    pub encerrar: Option<RegraNaLista>,
    pub simulacao: FormSimulacao,
    produtos: Vec<(Id, String)>,
    pessoas: Vec<mod_clientes::ItemPessoa>,
    grupos: Vec<NoArvore>,
    outras: Vec<EmpresaDoGrupo>,
    pub outra: Option<Id>,
    pub regras_da_outra: Vec<RegraNaLista>,
    /// O CFOP de cada operação num relance ("5102 · 6102"), para a lista.
    cfops: Vec<(Id, String)>,
}

impl EstadoRegras {
    /// Lê as operações (escolhe a primeira que emite nota) e as regras dela, mais os catálogos
    /// dos seletores.
    pub fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        if !sessao.concede("fiscal.regras.ver") {
            return;
        }
        self.operacoes = motor
            .consultar(sessao, "fiscal.operacoes.v1", &OperacoesFiscais)
            .unwrap_or_default();
        if self
            .operacao
            .is_none_or(|o| !self.operacoes.iter().any(|x| x.id == o))
        {
            self.operacao = self
                .operacoes
                .iter()
                .find(|o| o.emite_documento)
                .map(|o| o.id);
        }
        self.cfops = self
            .operacoes
            .iter()
            .filter(|o| o.emite_documento)
            .map(|o| {
                let regras: Vec<RegraNaLista> = motor
                    .consultar(
                        sessao,
                        "fiscal.regras_da_operacao.v1",
                        &RegrasDaOperacao { operacao: o.id },
                    )
                    .unwrap_or_default();
                (o.id, resumo_de_cfops(&regras))
            })
            .collect();
        self.carregar_regras(motor, sessao);
        let produtos: Vec<mod_estoque::ProdutoParaLote> = motor
            .consultar(
                sessao,
                "estoque.produtos_para_lote.v1",
                &mod_estoque::ProdutosParaLote::default(),
            )
            .unwrap_or_default();
        self.produtos = produtos.into_iter().map(|p| (p.produto, p.nome)).collect();
        self.pessoas = motor
            .consultar(
                sessao,
                "clientes.pessoas_por_papel.v1",
                &mod_clientes::PessoasPorPapel {
                    papel: mod_clientes::Papel::Cliente,
                    busca: None,
                },
            )
            .unwrap_or_default();
        self.grupos = crate::recorte_estrutura::nos_dos_grupos(motor, sessao);
        let ativa = motor.empresa_da_sessao(sessao);
        self.outras = motor
            .empresas_do_grupo(sessao)
            .map(|v| v.into_iter().filter(|e| Some(e.id) != ativa).collect())
            .unwrap_or_default();
    }

    /// As regras da operação escolhida.
    pub fn carregar_regras(&mut self, motor: &Motor, sessao: &Sessao) {
        self.regras = match self.operacao {
            Some(operacao) => motor
                .consultar(
                    sessao,
                    "fiscal.regras_da_operacao.v1",
                    &RegrasDaOperacao { operacao },
                )
                .unwrap_or_default(),
            None => Vec::new(),
        };
        // Gravou ou encerrou: o resumo da lista acompanha.
        if let Some(o) = self.operacao {
            let resumo = resumo_de_cfops(&self.regras);
            match self.cfops.iter_mut().find(|(id, _)| *id == o) {
                Some(c) => c.1 = resumo,
                None => self.cfops.push((o, resumo)),
            }
        }
    }

    /// O CFOP da operação num relance, para a lista ("—" se não emite nota).
    pub fn resumo_cfop(&self, operacao: Id) -> &str {
        self.cfops
            .iter()
            .find(|(id, _)| *id == operacao)
            .map_or("—", |(_, c)| c.as_str())
    }

    /// Abre o diálogo de regra nova (a cena de demonstração).
    #[cfg_attr(not(feature = "demo"), allow(dead_code))]
    pub fn abrir_nova(&mut self) {
        self.dialogo = Some(FormRegra::nova());
    }

    fn operacao_escolhida(&self) -> Option<&Operacao> {
        self.operacao
            .and_then(|o| self.operacoes.iter().find(|x| x.id == o))
    }
}

/// A origem da regra numa palavra: "Biblioteca" (a padrão do Lunno), "Produto" (o cadastro),
/// "Sua", "Copiada" (de outra empresa). O nome inteiro vai na dica.
#[must_use]
pub const fn origem(f: &FonteRegra) -> &'static str {
    match f {
        FonteRegra::Biblioteca => "Biblioteca",
        FonteRegra::CadastroDoProduto => "Produto",
        FonteRegra::Empresa { .. } => "Sua",
        FonteRegra::Replicada { .. } => "Copiada",
    }
}

const fn tipo(t: TipoOperacao) -> &'static str {
    match t {
        TipoOperacao::Saida => "Saída",
        TipoOperacao::Entrada => "Entrada",
        TipoOperacao::Interna => "Sem nota",
    }
}

fn vigencia(r: &RegraNaLista) -> String {
    match r.regra.vigencia {
        (de, None) => de.formatar(),
        (de, Some(ate)) => format!("{} até {}", de.formatar(), ate.mais_dias(-1).formatar()),
    }
}

/// O CFOP de dentro e de fora do estado (e do exterior, se houver) das regras gerais que valem
/// hoje — sem produto, grupo, NCM, UF nem ST; a da empresa no lugar da biblioteca. O resto (ST,
/// não contribuinte, produto…) aparece nas regras da operação.
#[must_use]
pub fn resumo_de_cfops(regras: &[RegraNaLista]) -> String {
    let geral = |r: &&RegraNaLista| {
        let c = &r.regra.condicoes;
        vale(r)
            && c.produto.is_none()
            && c.grupo_produto.is_none()
            && c.ncm_prefixo.is_none()
            && c.origem.is_none()
            && c.uf_origem.is_none()
            && c.uf_destino.is_none()
            && c.regime_emitente.is_none()
            && c.regime_destinatario.is_none()
            && c.com_st != Some(true)
            && matches!(c.destinatario, None | Some(TipoDestinatario::Contribuinte))
    };
    let partes: Vec<String> = [Destino::Interna, Destino::Interestadual, Destino::Exterior]
        .into_iter()
        .filter_map(|d| {
            regras
                .iter()
                .filter(geral)
                .filter(|r| r.regra.condicoes.destino == Some(d))
                .min_by_key(|r| r.regra.fonte == FonteRegra::Biblioteca)
                .map(|r| r.regra.resultado.valor().into_owned())
        })
        .collect();
    if partes.is_empty() {
        "—".into()
    } else {
        partes.join(" · ")
    }
}

/// A regra vale hoje?
fn vale(r: &RegraNaLista) -> bool {
    r.regra.estado == EstadoRegra::Aprovada && r.regra.vigente_em(Data::hoje(FUSO))
}

/// Grava a regra do diálogo.
///
/// # Errors
/// CFOP, prioridade ou data inválidos, ou o erro do comando.
pub fn gravar(motor: &Motor, sessao: &Sessao, estado: &mut EstadoRegras) -> Result<(), Erro> {
    let (Some(operacao), Some(form)) = (estado.operacao, estado.dialogo.as_ref()) else {
        return Err(Erro::obrigatorio("operacao"));
    };
    let prioridade = form.prioridade.trim();
    let prioridade = if prioridade.is_empty() {
        0
    } else {
        prioridade.parse::<i32>().map_err(|_| {
            Erro::novo(
                CodigoErro::VALOR_INVALIDO,
                "Prioridade: um número inteiro (0 é o normal)",
            )
        })?
    };
    let vigencia_inicio = Data::de_str(form.vigencia.trim()).map_err(|_| {
        Erro::novo(
            CodigoErro::DATA_INVALIDA,
            "Vale a partir de: uma data como 01/01/2027",
        )
    })?;
    let comando = GravarRegraDeCfop {
        id: form.id.clone(),
        condicoes: form.condicoes(operacao),
        cfop: form.cfop.trim().to_owned(),
        prioridade,
        vigencia_inicio,
    };
    let _: RegraGravada = motor.executar(sessao, "fiscal.gravar_regra_de_cfop.v1", &comando)?;
    estado.dialogo = None;
    estado.carregar_regras(motor, sessao);
    Ok(())
}

/// Encerra a regra a partir de hoje.
///
/// # Errors
/// O erro do comando.
pub fn encerrar(
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoRegras,
    id: &str,
) -> Result<(), Erro> {
    let comando = EncerrarRegra {
        id: id.to_owned(),
        em: Data::hoje(FUSO),
    };
    let (): () = motor.executar(sessao, "fiscal.encerrar_regra.v1", &comando)?;
    estado.carregar_regras(motor, sessao);
    Ok(())
}

/// Ativa/desativa uma operação ou troca a natureza.
///
/// # Errors
/// O erro do comando.
pub fn ajustar(
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoRegras,
    id: Id,
    ativa: bool,
    natureza: String,
) -> Result<(), Erro> {
    let (): () = motor.executar(
        sessao,
        "fiscal.ajustar_operacao.v1",
        &AjustarOperacao {
            id,
            ativa,
            natureza,
        },
    )?;
    estado.operacoes = motor
        .consultar(sessao, "fiscal.operacoes.v1", &OperacoesFiscais)
        .unwrap_or_default();
    Ok(())
}

/// Roda o simulador.
pub fn simular(motor: &Motor, sessao: &Sessao, estado: &mut EstadoRegras) {
    let s = &mut estado.simulacao;
    let (Some(operacao), Some(produto)) = (s.operacao, s.produto) else {
        s.resultado = None;
        return;
    };
    s.resultado = Some(
        motor
            .consultar(
                sessao,
                "fiscal.simular_cfop.v1",
                &SimularCfop {
                    operacao,
                    produto,
                    pessoa: s.pessoa,
                },
            )
            .unwrap_or_else(|e| SimulacaoCfop {
                cfop: None,
                explicacao: e.mensagem,
            }),
    );
}

/// O cartão desta seção: a largura toda da coluna (as grades precisam dela).
fn cartao(ui: &mut egui::Ui, conteudo: impl FnOnce(&mut egui::Ui)) {
    Painel::novo().amplo().mostrar(ui, conteudo);
}

/// Desenha a seção.
pub fn secao(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoRegras) {
    let pode = sessao.concede("fiscal.regras.editar");
    Painel::novo()
        .amplo()
        .realce(Tom::Atencao)
        .mostrar(ui, |ui| {
            ui.add(Rotulo::interface(AVISO_BIBLIOTECA).quebravel());
        });
    ui.add_space(Espaco::E16);
    operacoes(ui, motor, sessao, estado, pode);
    ui.add_space(Espaco::E16);
    regras(ui, estado, pode);
    ui.add_space(Espaco::E16);
    simulador(ui, motor, sessao, estado);
    if pode && !estado.outras.is_empty() {
        ui.add_space(Espaco::E16);
        copiar(ui, motor, sessao, estado);
    }
    dialogo_regra(ui, motor, sessao, estado);
    dialogo_natureza(ui, motor, sessao, estado);
    confirmar_encerrar(ui, motor, sessao, estado);
}

fn operacoes(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoRegras,
    pode: bool,
) {
    let mut escolher = None;
    let mut editar: Option<(Id, bool, String)> = None;
    cartao(ui, |ui| {
        ui.add(TituloComAjuda::novo(
            "Operações",
            "Cada nota sai por uma operação (Venda, Devolução de compra…): é ela que diz o CFOP, \
             pelas regras abaixo, e a natureza impressa na nota. A coluna CFOP mostra o de dentro \
             e o de fora do estado; clique na operação para ver e mudar as regras dela. Desativada, a nota daquela \
             operação não sai — diz onde ativar.",
        ));
        ui.add_space(Espaco::E12);
        // Umas sete linhas à vista; a lista inteira rola dentro da grade.
        ui.allocate_ui(egui::vec2(ui.available_width(), 380.0), |ui| {
            let mut colunas = vec![
                // Larguras para a grade caber, sem rolar de lado, ao lado dos passos numa tela
                // de 1280: CFOP cabe "5102 · 6102"; Situação, "Desativada"; Código, o rótulo.
                ColunaGrade::nova("Código").largura(80.0),
                ColunaGrade::nova("Operação"),
                ColunaGrade::nova("CFOP").largura(120.0),
                ColunaGrade::nova("Tipo").largura(90.0),
                ColunaGrade::nova("Situação").largura(120.0),
            ];
            if pode {
                colunas
                    .push(ColunaGrade::nova("").largura(AcoesRegistro::LARGURA_COLUNA_SO_EDITAR));
            }
            let ops = &estado.operacoes;
            let cfops_das_ops: Vec<String> = ops
                .iter()
                .map(|o| estado.resumo_cfop(o.id).to_owned())
                .collect();
            let escolhida = estado
                .operacao
                .and_then(|o| ops.iter().position(|x| x.id == o));
            let r = Grade::nova(colunas)
                .id_salt("fiscal-operacoes")
                .com_acoes()
                .selecionavel(escolhida)
                .vazio("Sem permissão para ver as operações.")
                .mostrar(ui, ops.len(), |i, row| {
                    let o = &ops[i];
                    row.col(|ui| {
                        ui.add(Rotulo::campo(o.codigo.to_string()));
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::interface(o.nome.clone()));
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::interface(
                            cfops_das_ops.get(i).cloned().unwrap_or_default(),
                        ));
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::campo(tipo(o.tipo)));
                    });
                    row.col(|ui| {
                        ui.add(if o.ativa {
                            Etiqueta::positiva("Ativa")
                        } else {
                            Etiqueta::neutra("Desativada")
                        });
                    });
                    if pode {
                        row.col(|ui| {
                            if AcoesRegistro::novo().excluir(false).mostrar(ui).is_some() {
                                editar = Some((o.id, o.ativa, o.natureza.clone()));
                            }
                        });
                    }
                });
            if let Some(i) = r.linha_clicada {
                escolher = Some(ops[i].id);
            }
        });
    });
    if editar.is_some() {
        estado.natureza = editar;
    }
    if let Some(o) = escolher.filter(|o| Some(*o) != estado.operacao) {
        estado.operacao = Some(o);
        estado.carregar_regras(motor, sessao);
    }
}

fn regras(ui: &mut egui::Ui, estado: &mut EstadoRegras, pode: bool) {
    let Some(op) = estado.operacao_escolhida().cloned() else {
        return;
    };
    let mut editar = None;
    let mut encerrar_esta = None;
    let mut nova = false;
    cartao(ui, |ui| {
        ui.horizontal(|ui| {
            ui.add(TituloComAjuda::novo(
                format!("Regras de CFOP — {} {}", op.codigo, op.nome),
                "Vale a regra mais específica: produto vence grupo, que vence NCM, UF e o \
                 resto. Editar uma regra da biblioteca cria uma sua no lugar dela; encerrar \
                 tira a regra a partir de hoje (o histórico fica).",
            ));
            if pode && op.emite_documento {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    nova = ui.add(Botao::primario("Nova regra").pequeno()).clicked();
                });
            }
        });
        ui.add_space(Espaco::E12);
        let mut colunas = vec![
            ColunaGrade::nova("Quando"),
            ColunaGrade::nova("CFOP").largura(64.0),
            ColunaGrade::nova("Desde").largura(110.0),
            ColunaGrade::nova("Origem").largura(96.0),
        ];
        if pode {
            // "Encerrar" é mais comprido que "Excluir": a coluna pede mais, para caber mesmo
            // encolhida (75%) numa tela de 1280.
            colunas.push(ColunaGrade::nova("").largura(AcoesRegistro::LARGURA_COLUNA + 40.0));
        }
        let lista = &estado.regras;
        let vazio = if op.emite_documento {
            "Nenhuma regra: as notas desta operação não saem até ter uma."
        } else {
            "Esta operação não emite nota: não tem CFOP."
        };
        // A grade com a altura das regras que tem (até umas oito linhas; o resto rola).
        let altura = 52.0 + 62.0 * (lista.len().clamp(1, 8) as f32);
        ui.allocate_ui(egui::vec2(ui.available_width(), altura), |ui| {
            Grade::nova(colunas)
                .id_salt("fiscal-regras")
                .com_acoes()
                .vazio(vazio)
                .mostrar(ui, lista.len(), |i, row| {
                    let r = &lista[i];
                    let vale = vale(r);
                    row.col(|ui| {
                        ui.add(Rotulo::interface(r.descricao.clone()));
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::interface(r.regra.resultado.valor().into_owned()));
                    });
                    row.col(|ui| {
                        if vale {
                            ui.add(Rotulo::campo(vigencia(r)));
                        } else {
                            ui.add(Etiqueta::neutra("Encerrada"))
                                .on_hover_text(vigencia(r));
                        }
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::campo(origem(&r.regra.fonte)));
                    });
                    if pode {
                        row.col(|ui| {
                            let cadastro = r.regra.fonte == FonteRegra::CadastroDoProduto;
                            match AcoesRegistro::novo()
                                .rotulo_excluir("Encerrar")
                                .editar(!cadastro)
                                .excluir(vale && !cadastro)
                                .mostrar(ui)
                            {
                                Some(AcaoRegistro::Editar) => editar = Some(i),
                                Some(AcaoRegistro::Excluir) => encerrar_esta = Some(i),
                                None => {}
                            }
                        });
                    }
                });
        });
    });
    if nova {
        estado.dialogo = Some(FormRegra::nova());
    }
    if let Some(i) = editar {
        estado.dialogo = Some(FormRegra::de(&estado.regras[i]));
    }
    if let Some(i) = encerrar_esta {
        estado.encerrar = Some(estado.regras[i].clone());
    }
}

fn opcoes_de_produto(produtos: &[(Id, String)]) -> Vec<OpcaoBusca<Id>> {
    produtos
        .iter()
        .map(|(id, nome)| OpcaoBusca::nova(*id, nome.clone()))
        .collect()
}

fn simulador(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoRegras) {
    let mut rodar = false;
    let produtos = opcoes_de_produto(&estado.produtos);
    let pessoas = crate::pessoa::opcoes(&estado.pessoas);
    let com_nota: Vec<(Id, String)> = estado
        .operacoes
        .iter()
        .filter(|o| o.emite_documento)
        .map(|o| (o.id, format!("{} — {}", o.codigo, o.nome)))
        .collect();
    cartao(ui, |ui| {
        ui.add(TituloComAjuda::novo(
            "Simular",
            "Que CFOP sai para esta operação, este produto e este cliente — e por quê. Sem \
             cliente, é o consumidor final na UF da empresa.",
        ));
        ui.add_space(Espaco::E12);
        let s = &mut estado.simulacao;
        ui.columns(3, |c| {
            let mut sel = SeletorOpcao::novo("Operação", &mut s.operacao).placeholder("Escolha");
            for (id, nome) in &com_nota {
                sel = sel.opcao(*id, nome.clone());
            }
            sel.mostrar(&mut c[0]);
            SeletorBusca::novo("Produto", &mut s.busca_produto, &mut s.produto)
                .opcoes(produtos)
                .marcador("Buscar produto…")
                .mostrar(&mut c[1]);
            SeletorBusca::novo("Cliente (opcional)", &mut s.busca_pessoa, &mut s.pessoa)
                .opcoes(pessoas)
                .marcador("Consumidor final")
                .mostrar(&mut c[2]);
        });
        ui.add_space(Espaco::E12);
        ui.horizontal(|ui| {
            rodar = ui
                .add_enabled(
                    s.operacao.is_some() && s.produto.is_some(),
                    Botao::secundario("Simular").pequeno(),
                )
                .clicked();
            if s.pessoa.is_some() && ui.add(Botao::fantasma("Sem cliente").pequeno()).clicked() {
                s.pessoa = None;
                s.busca_pessoa.clear();
            }
        });
        if let Some(r) = &s.resultado {
            ui.add_space(Espaco::E12);
            ui.horizontal(|ui| {
                match &r.cfop {
                    Some(c) => ui.add(Etiqueta::positiva(format!("CFOP {c}"))),
                    None => ui.add(Etiqueta::negativa("Sem CFOP")),
                };
                ui.add_space(Espaco::E8);
                ui.add(Rotulo::campo(r.explicacao.clone()).quebravel());
            });
        }
    });
    if rodar {
        simular(motor, sessao, estado);
    }
}

fn copiar(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoRegras) {
    let mut trocou = false;
    let mut copiar_esta = None;
    cartao(ui, |ui| {
        SecaoExpansivel::nova("Copiar uma regra de outra empresa do grupo").mostrar(ui, |ui| {
            let antes = estado.outra;
            let mut sel = SeletorOpcao::novo("Empresa", &mut estado.outra).placeholder("Escolha");
            for e in &estado.outras {
                sel = sel.opcao(e.id, e.nome.clone());
            }
            sel.mostrar(ui);
            trocou = antes != estado.outra;
            ui.add_space(Espaco::E8);
            let suas: Vec<&RegraNaLista> = estado
                .regras_da_outra
                .iter()
                .filter(|r| matches!(r.regra.fonte, FonteRegra::Empresa { .. }))
                .collect();
            let nomes: Vec<String> = suas
                .iter()
                .map(|r| {
                    let op = r
                        .regra
                        .condicoes
                        .operacao
                        .and_then(|o| estado.operacoes.iter().find(|x| x.id == o))
                        .map_or_else(String::new, |o| format!("{} — ", o.codigo));
                    format!("{op}{}", r.descricao)
                })
                .collect();
            Grade::nova(vec![
                ColunaGrade::nova("Regra"),
                ColunaGrade::nova("CFOP").largura(70.0),
                ColunaGrade::nova("").largura(AcoesRegistro::LARGURA_COLUNA),
            ])
            .id_salt("fiscal-regras-outra")
            .com_acoes()
            .vazio("Nenhuma regra própria nessa empresa.")
            .mostrar(ui, suas.len(), |i, row| {
                row.col(|ui| {
                    ui.add(Rotulo::interface(nomes[i].clone()));
                });
                row.col(|ui| {
                    ui.add(Rotulo::interface(
                        suas[i].regra.resultado.valor().into_owned(),
                    ));
                });
                row.col(|ui| {
                    if AcoesLinha::novas(&["Copiar"]).mostrar(ui).is_some() {
                        copiar_esta = Some(suas[i].regra.id.clone());
                    }
                });
            });
        });
    });
    if trocou {
        estado.regras_da_outra = match estado.outra {
            Some(empresa) => motor
                .consultar(
                    sessao,
                    "fiscal.regras_de_outra_empresa.v1",
                    &RegrasDeOutraEmpresa { empresa },
                )
                .unwrap_or_default(),
            None => Vec::new(),
        };
    }
    if let (Some(regra), Some(empresa)) = (copiar_esta, estado.outra) {
        let r: Result<RegraGravada, _> = motor.executar(
            sessao,
            "fiscal.copiar_regra_de_outra_empresa.v1",
            &CopiarRegraDeOutraEmpresa { empresa, regra },
        );
        match r {
            Ok(_) => {
                notificar(
                    ui.ctx(),
                    Notificacao::sucesso("Regra copiada para esta empresa"),
                );
                estado.carregar_regras(motor, sessao);
            }
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
}

fn dialogo_regra(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoRegras) {
    if estado.dialogo.is_none() {
        return;
    }
    let titulo = estado.operacao_escolhida().map_or_else(String::new, |o| {
        format!("Regra de CFOP — {} {}", o.codigo, o.nome)
    });
    let produtos = opcoes_de_produto(&estado.produtos);
    let grupos = estado.grupos.clone();
    let mut salvar = false;
    let fechar = Dialogo::nova(titulo)
        .descricao(
            "Deixe em \"Qualquer\" o que não importa: quanto mais condições, mais específica a \
             regra (e ela vence as gerais).",
        )
        .medio()
        .mostrar(
            ui.ctx(),
            &mut estado.dialogo,
            |ui, d| {
                let Some(f) = d else { return };
                ui.columns(2, |c| {
                    SeletorOpcao::novo("Destino", &mut f.destino)
                        .opcao(None, "Qualquer")
                        .opcao(Some(Destino::Interna), "Dentro do estado")
                        .opcao(Some(Destino::Interestadual), "Para outro estado")
                        .mostrar(&mut c[0]);
                    SeletorOpcao::novo("Quem recebe", &mut f.destinatario)
                        .opcao(None, "Qualquer")
                        .opcao(Some(TipoDestinatario::Contribuinte), "Contribuinte do ICMS")
                        .opcao(Some(TipoDestinatario::NaoContribuinte), "Não contribuinte")
                        .opcao(Some(TipoDestinatario::ConsumidorFinal), "Consumidor final")
                        .mostrar(&mut c[1]);
                });
                ui.add_space(Espaco::E8);
                ui.columns(2, |c| {
                    SeletorOpcao::novo("Substituição tributária", &mut f.com_st)
                        .opcao(None, "Qualquer")
                        .opcao(Some(true), "Com ST")
                        .opcao(Some(false), "Sem ST")
                        .mostrar(&mut c[0]);
                    SeletorOpcao::novo("Regime da empresa", &mut f.regime)
                        .opcao(None, "Qualquer")
                        .opcao(Some(Regime::Simples), "Simples Nacional")
                        .opcao(Some(Regime::Normal), "Regime normal")
                        .mostrar(&mut c[1]);
                });
                ui.add_space(Espaco::E8);
                ui.columns(2, |c| {
                    c[0].add(Campo::novo("UF de destino", &mut f.uf_destino).marcador("Qualquer"));
                    c[1].add(Campo::novo("NCM começa com", &mut f.ncm).marcador("Qualquer"));
                });
                ui.add_space(Espaco::E8);
                ui.columns(2, |c| {
                    SeletorEmArvore::novo("Grupo", &mut f.grupo, &grupos, &mut f.seletor_grupo)
                        .marcador("Qualquer")
                        .opcao_vazia("Qualquer")
                        .mostrar(&mut c[0]);
                    SeletorBusca::novo("Produto", &mut f.busca_produto, &mut f.produto)
                        .opcoes(produtos)
                        .marcador("Qualquer")
                        .mostrar(&mut c[1]);
                });
                ui.add_space(Espaco::E8);
                ui.columns(3, |c| {
                    c[0].add(Campo::novo("CFOP", &mut f.cfop).marcador("5102"));
                    c[1].add(Campo::novo("Prioridade", &mut f.prioridade).marcador("0"));
                    c[2].add(Campo::novo("Vale a partir de", &mut f.vigencia));
                });
                if let Some(e) = &f.erro {
                    ui.add_space(Espaco::E8);
                    ui.add(cardeal_ui::molecules::MensagemErro::nova(e.clone()));
                }
            },
            |ui, d| {
                salvar = ui.add(Botao::primario("Gravar regra")).clicked();
                if ui.add(Botao::secundario("Cancelar")).clicked() {
                    *d = None;
                }
            },
        );
    if fechar {
        estado.dialogo = None;
    }
    if salvar {
        match gravar(motor, sessao, estado) {
            Ok(()) => notificar(ui.ctx(), Notificacao::sucesso("Regra gravada")),
            Err(e) => {
                if let Some(f) = estado.dialogo.as_mut() {
                    f.erro = Some(e.mensagem);
                }
            }
        }
    }
}

fn dialogo_natureza(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoRegras) {
    if estado.natureza.is_none() {
        return;
    }
    let mut salvar = false;
    let fechar = Dialogo::nova("Editar operação")
        .descricao(
            "A natureza é o texto impresso na nota (natOp). Desativada, a nota desta operação \
             não sai — e diz onde ativar.",
        )
        .pequeno()
        .mostrar(
            ui.ctx(),
            &mut estado.natureza,
            |ui, n| {
                if let Some((_, ativa, texto)) = n {
                    ui.add(Campo::novo("Natureza da operação", texto));
                    ui.add_space(Espaco::E8);
                    ui.add(Caixa::nova(ativa, "Ativa: as notas desta operação saem"));
                }
            },
            |ui, n| {
                salvar = ui.add(Botao::primario("Salvar")).clicked();
                if ui.add(Botao::secundario("Cancelar")).clicked() {
                    *n = None;
                }
            },
        );
    if fechar {
        estado.natureza = None;
    }
    if salvar {
        if let Some((id, ativa, texto)) = estado.natureza.clone() {
            match ajustar(motor, sessao, estado, id, ativa, texto) {
                Ok(()) => {
                    estado.natureza = None;
                    notificar(
                        ui.ctx(),
                        Notificacao::sucesso(if ativa {
                            "Operação salva"
                        } else {
                            "Operação desativada: as notas dela não saem"
                        }),
                    );
                }
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
    }
}

fn confirmar_encerrar(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoRegras,
) {
    let Some(r) = estado.encerrar.clone() else {
        return;
    };
    let mensagem = format!(
        "A regra \"{}\" (CFOP {}) deixa de valer a partir de hoje. As notas já emitidas não \
         mudam.",
        r.descricao,
        r.regra.resultado.valor()
    );
    let resposta = dialogo_confirmacao(ui.ctx(), "Encerrar regra", &mensagem, "Encerrar");
    if resposta.confirmado {
        match encerrar(motor, sessao, estado, &r.regra.id) {
            Ok(()) => notificar(ui.ctx(), Notificacao::sucesso("Regra encerrada")),
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
    if resposta.confirmado || resposta.fechar {
        estado.encerrar = None;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes_comum::motor_de_teste;
    use mod_fiscal::motor::biblioteca::{chave, id_da_operacao};

    fn desenhar(m: &Motor, s: &Sessao, e: &mut EstadoRegras) {
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| secao(ui, m, s, e));
        });
    }

    #[test]
    fn aba_regras_mostra_a_biblioteca() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let mut e = EstadoRegras::default();
        e.carregar(m, s);
        assert_eq!(e.operacoes.len(), 23);
        assert!(e.operacoes.iter().any(|o| o.nome == "Devolução de compra"));
        e.operacao = Some(id_da_operacao(chave::DEVOLUCAO_COMPRA));
        e.carregar_regras(m, s);
        let interna = e
            .regras
            .iter()
            .find(|r| r.regra.id == "bib:devolucao_compra:interna")
            .unwrap();
        assert_eq!(interna.regra.resultado.valor(), "5202");
        assert_eq!(origem(&interna.regra.fonte), "Biblioteca");
        desenhar(m, s, &mut e);
    }

    #[test]
    fn a_lista_de_operacoes_mostra_o_cfop_de_dentro_e_de_fora_do_estado() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let mut e = EstadoRegras::default();
        e.carregar(m, s);
        let venda = id_da_operacao(chave::VENDA);
        let devolucao = id_da_operacao(chave::DEVOLUCAO_COMPRA);
        assert_eq!(e.resumo_cfop(venda), "5102 · 6102");
        assert_eq!(e.resumo_cfop(devolucao), "5202 · 6202");
        // A regra da empresa entra no lugar da biblioteca, no resumo também.
        e.operacao = Some(devolucao);
        e.carregar_regras(m, s);
        let mut regras = e.regras.clone();
        let i = regras
            .iter()
            .position(|r| r.regra.id == "bib:devolucao_compra:interna")
            .unwrap();
        let mut sua = regras[i].clone();
        sua.regra.id = "emp:x".into();
        sua.regra.fonte = FonteRegra::Empresa {
            criada_por: Id::novo(),
            aprovada_por: None,
        };
        sua.regra.resultado = mod_fiscal::motor::Resultado::Cfop("5949".into());
        regras.push(sua);
        assert_eq!(resumo_de_cfops(&regras), "5949 · 6202");
        assert_eq!(resumo_de_cfops(&[]), "—");
    }

    #[test]
    fn gravar_regra_pelo_dialogo() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let mut e = EstadoRegras::default();
        e.carregar(m, s);
        e.operacao = Some(id_da_operacao(chave::DEVOLUCAO_COMPRA));
        e.carregar_regras(m, s);
        // CFOP de entrada numa saída: o diálogo fica aberto com a frase.
        let mut f = FormRegra::nova();
        f.destino = Some(Some(Destino::Interna));
        f.uf_destino = "pr".into();
        f.cfop = "1202".into();
        e.dialogo = Some(f);
        assert!(gravar(m, s, &mut e).is_err());
        assert!(e.dialogo.is_some());
        // Corrigido, grava; a lista mostra a regra como "Sua".
        e.dialogo.as_mut().unwrap().cfop = "5949".into();
        gravar(m, s, &mut e).unwrap();
        assert!(e.dialogo.is_none());
        let sua = e
            .regras
            .iter()
            .find(|r| r.regra.resultado.valor() == "5949")
            .unwrap()
            .clone();
        assert_eq!(origem(&sua.regra.fonte), "Sua");
        assert_eq!(sua.regra.condicoes.uf_destino.as_deref(), Some("PR"));
        // Editar uma da biblioteca a substitui; encerrar a sua a tira de hoje em diante.
        let bib = e
            .regras
            .iter()
            .find(|r| r.regra.id == "bib:devolucao_compra:inter")
            .unwrap()
            .clone();
        let mut f = FormRegra::de(&bib);
        f.cfop = "6949".into();
        e.dialogo = Some(f);
        gravar(m, s, &mut e).unwrap();
        assert!(e.regras.iter().any(|r| r.regra.resultado.valor() == "6949"
            && r.regra.substitui.as_deref() == Some("bib:devolucao_compra:inter")));
        let id = sua.regra.id.clone();
        encerrar(m, s, &mut e, &id).unwrap();
        assert!(!e.regras.iter().any(|r| r.regra.id == id && vale(r)));
        // Desativar a operação e desenhar com o diálogo aberto.
        ajustar(
            m,
            s,
            &mut e,
            id_da_operacao(chave::DEVOLUCAO_COMPRA),
            false,
            "Devolução".into(),
        )
        .unwrap();
        assert!(!e.operacoes.iter().find(|o| o.codigo == 120).unwrap().ativa);
        e.dialogo = Some(FormRegra::nova());
        desenhar(m, s, &mut e);
    }
}
