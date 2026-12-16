//! A aba Contas bancárias: o caixa e os bancos com o saldo de cada um, o **saldo inicial** (o
//! primeiro dia de qualquer cliente), a **transferência** entre contas (depositar o caixa no
//! banco), a lista das transferências com o cancelamento, e **desativar** a conta que não se usa.

use mod_financeiro::{
    CancelarTransferencia, DefinirSaldoInicial, DesativarContaDisponivel, ItemTransferencia,
    SaldoInicialDefinido, TransferenciaFeita, TransferirEntreContas,
};

use super::*;

/// Os campos do diálogo de transferência.
#[derive(Debug, Clone, Default)]
pub(super) struct FormTransferencia {
    pub(super) origem: Option<Id>,
    pub(super) destino: Option<Id>,
    pub(super) valor: String,
    pub(super) data: String,
    pub(super) observacao: String,
}

fn hoje_texto() -> String {
    Data::hoje(Fuso::BRASILIA).to_string()
}

pub(super) fn valor_de(texto: &str) -> Option<Dinheiro> {
    Dinheiro::de_str(texto.trim()).ok()
}

pub(super) fn painel_bancos(ui: &mut egui::Ui, sessao: &Sessao, estado: &mut EstadoTelaFinanceiro) {
    if estado.contas_disp.is_empty() {
        if EstadoVazio::novo(Icone::Dinheiro, "Nenhuma conta de caixa ou banco ainda.")
            .acao("+ Nova conta bancária")
            .mostrar(ui)
        {
            estado.dlg = Dlg::NovaContaBancaria {
                nome: String::new(),
                saldo: String::new(),
                dados: FormDadosConta::default(),
            };
        }
        return;
    }
    let total: Dinheiro = estado
        .contas_disp
        .iter()
        .map(|c| c.saldo)
        .fold(Dinheiro::ZERO, |a, b| a + b);
    let editar = sessao.concede("financeiro.banco.editar");
    let saldo_de_admin = sessao.concede("financeiro.banco.saldo_inicial");
    let transferir = sessao.concede("financeiro.banco.transferir");

    let mut colunas = vec![
        ColunaGrade::nova("Conta"),
        ColunaGrade::nova("Tipo").largura(130.0),
        ColunaGrade::nova("Banco · agência · conta").largura(220.0),
        ColunaGrade::nova("Saldo").largura(140.0).numero(),
    ];
    colunas.push(ColunaGrade::nova("").largura(if editar { 370.0 } else { 100.0 }));
    let mut nova = false;
    let mut nova_transferencia = false;
    let mut saldo_inicial: Option<(Id, String)> = None;
    let mut desativar: Option<(Id, String)> = None;
    let mut extrato: Option<String> = None;
    let mut editar_dados: Option<usize> = None;
    Painel::novo()
        .titulo(format!(
            "Total disponível · {}",
            total.formatar_com_simbolo()
        ))
        .compacto()
        .mostrar_com_acoes(
            ui,
            |ui| {
                nova = ui
                    .add(Botao::secundario("+ Nova conta bancária").pequeno())
                    .clicked();
                if transferir {
                    nova_transferencia =
                        ui.add(Botao::secundario("Transferir").pequeno()).clicked();
                }
            },
            |ui| {
                Grade::nova(colunas).mostrar(ui, estado.contas_disp.len(), |i, row| {
                    let c = &estado.contas_disp[i];
                    row.col(|ui| {
                        ui.add(Rotulo::interface(c.nome.clone()));
                    });
                    let dados = estado.dados_contas.iter().find(|d| d.conta == c.conta);
                    row.col(|ui| {
                        let tipo = dados.map_or(
                            if c.e_caixa {
                                "Caixa físico"
                            } else {
                                "Conta corrente"
                            },
                            |d| d.tipo.rotulo(),
                        );
                        ui.add(Rotulo::campo(tipo));
                    });
                    row.col(|ui| {
                        let texto = dados.map(resumo_bancario).unwrap_or_default();
                        ui.add(Rotulo::campo(if texto.is_empty() {
                            "—".to_owned()
                        } else {
                            texto
                        }));
                    });
                    row.col(|ui| {
                        ui.add(ValorDinheiro::novo(c.saldo).por_sinal());
                    });
                    row.col(|ui| {
                        let acoes: &[&str] = if editar && saldo_de_admin {
                            &["Extrato", "Editar", "Saldo inicial", "Desativar"]
                        } else if editar {
                            &["Extrato", "Editar", "Desativar"]
                        } else {
                            &["Extrato"]
                        };
                        match cardeal_ui::molecules::AcoesLinha::novas(acoes)
                            .perigosa(3)
                            .mostrar(ui)
                        {
                            Some(0) => extrato = Some(c.nome.clone()),
                            Some(1) => editar_dados = Some(i),
                            Some(2) if saldo_de_admin => {
                                saldo_inicial = Some((c.conta, c.nome.clone()))
                            }
                            Some(3) => desativar = Some((c.conta, c.nome.clone())),
                            _ => {}
                        }
                    });
                });
            },
        );
    if let Some(i) = editar_dados {
        let c = &estado.contas_disp[i];
        let dados = estado
            .dados_contas
            .iter()
            .find(|d| d.conta == c.conta)
            .map_or_else(FormDadosConta::default, FormDadosConta::de);
        estado.dlg = Dlg::DadosConta {
            conta: c.conta,
            nome: c.nome.clone(),
            dados,
        };
    }
    if let Some(nome) = extrato {
        estado.fluxo_conta = Some(nome);
        estado.fluxo_recorte = 0;
        estado.aba = Aba::Fluxo;
    }
    if nova {
        estado.dlg = Dlg::NovaContaBancaria {
            nome: String::new(),
            saldo: String::new(),
            dados: FormDadosConta::default(),
        };
    }
    if nova_transferencia {
        estado.dlg = Dlg::Transferir(FormTransferencia {
            data: hoje_texto(),
            ..FormTransferencia::default()
        });
    }
    if let Some((conta, nome)) = saldo_inicial {
        estado.dlg = Dlg::SaldoInicial {
            conta,
            nome,
            valor: String::new(),
            data: hoje_texto(),
        };
    }
    if let Some((conta, nome)) = desativar {
        estado.dlg = Dlg::DesativarConta { conta, nome };
    }

    if !estado.transferencias.is_empty() {
        ui.add_space(Espaco::E16);
        lista_transferencias(ui, transferir, estado);
    }
}

fn lista_transferencias(ui: &mut egui::Ui, pode_cancelar: bool, estado: &mut EstadoTelaFinanceiro) {
    let mut cancelar: Option<(Id, String)> = None;
    Painel::novo()
        .titulo("Transferências")
        .compacto()
        .mostrar(ui, |ui| {
            let colunas = vec![
                ColunaGrade::nova("Data").largura(100.0),
                ColunaGrade::nova("De"),
                ColunaGrade::nova("Para"),
                ColunaGrade::nova("Valor").largura(130.0).numero(),
                ColunaGrade::nova("").largura(120.0),
            ];
            Grade::nova(colunas)
                .id_salt("financeiro-transferencias")
                .mostrar(ui, estado.transferencias.len(), |i, row| {
                    let t = &estado.transferencias[i];
                    row.col(|ui| {
                        ui.add(Rotulo::campo(t.data.to_string()));
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::interface(t.origem.clone()));
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::interface(t.destino.clone()));
                    });
                    row.col(|ui| {
                        ui.add(ValorDinheiro::novo(t.valor).por_sinal());
                    });
                    row.col(|ui| {
                        if t.cancelada_em.is_some() {
                            ui.add(Etiqueta::neutra("cancelada"));
                        } else if pode_cancelar
                            && ui.add(Botao::fantasma("Cancelar").pequeno()).clicked()
                        {
                            cancelar = Some((
                                t.id,
                                format!(
                                    "{} de {} para {} em {}",
                                    t.valor.formatar_com_simbolo(),
                                    t.origem,
                                    t.destino,
                                    t.data.formatar()
                                ),
                            ));
                        }
                    });
                });
        });
    if let Some((id, descricao)) = cancelar {
        estado.dlg = Dlg::CancelarTransferencia {
            id,
            descricao,
            motivo: String::new(),
        };
    }
}

/// Recarrega as contas e as transferências depois de uma mudança, avisa e fecha o diálogo.
fn concluir(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    mensagem: String,
) {
    estado.dlg = Dlg::Fechado;
    estado.carregar_fluxo(motor, sessao);
    notificar(ctx, Notificacao::sucesso(mensagem));
}

pub(super) fn dialogo_conta_bancaria(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let fechar = Dialogo::nova("Nova conta bancária").largura(540.0).mostrar(
        ctx,
        estado,
        |ui, estado| {
            let Dlg::NovaContaBancaria { nome, saldo, dados } = &mut estado.dlg else {
                return;
            };
            ui.add(Rotulo::apoio(
                "Entra no plano como conta analítica do grupo 1.1 (Disponível).",
            ));
            ui.add_space(Espaco::E8);
            ui.add(Campo::novo("Nome", nome).marcador("Nubank — cc 12345-6"));
            ui.add_space(Espaco::E12);
            campos_dados(ui, dados);
            if sessao.concede("financeiro.banco.saldo_inicial") {
                ui.add_space(Espaco::E8);
                ui.add(Campo::novo("Saldo hoje (opcional)", saldo).marcador("0,00"));
            }
        },
        |ui, estado| {
            if ui.add(Botao::primario("Criar")).clicked() {
                criar_conta(ui.ctx(), motor, sessao, estado);
            }
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                estado.dlg = Dlg::Fechado;
            }
        },
    );
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

pub(super) fn criar_conta(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let Dlg::NovaContaBancaria { nome, saldo, dados } = &estado.dlg else {
        return;
    };
    let nome = nome.trim().to_owned();
    let dados = dados.clone();
    if nome.is_empty() {
        notificar(ctx, Notificacao::aviso("Informe o nome da conta."));
        return;
    }
    let saldo = match saldo.trim() {
        "" => None,
        t => match valor_de(t) {
            Some(v) => Some(v),
            None => {
                notificar(ctx, Notificacao::aviso("Saldo: um valor como 1.250,00."));
                return;
            }
        },
    };
    let criada: Result<ContaBancariaCriada, _> = motor.executar(
        sessao,
        "financeiro.criar_conta_bancaria.v1",
        &CriarContaBancaria { nome },
    );
    let criada = match criada {
        Ok(c) => c,
        Err(e) => {
            notificar(ctx, Notificacao::erro(e.mensagem));
            return;
        }
    };
    if let Err(e) = gravar_dados(motor, sessao, criada.conta, &dados) {
        notificar(
            ctx,
            Notificacao::erro("A conta foi criada, mas o tipo e os dados bancários não").detalhe(e),
        );
    }
    if let Some(saldo) = saldo.filter(|s| !s.e_zero()) {
        let r: Result<SaldoInicialDefinido, _> = motor.executar(
            sessao,
            "financeiro.definir_saldo_inicial.v1",
            &DefinirSaldoInicial {
                conta: criada.conta,
                saldo,
                data: Data::hoje(Fuso::BRASILIA),
            },
        );
        if let Err(e) = r {
            notificar(
                ctx,
                Notificacao::erro("A conta foi criada, mas o saldo inicial não")
                    .detalhe(e.mensagem),
            );
        }
    }
    concluir(
        ctx,
        motor,
        sessao,
        estado,
        "Conta bancária criada".to_owned(),
    );
}

pub(super) fn dialogo_saldo_inicial(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let Dlg::SaldoInicial { nome, .. } = &estado.dlg else {
        return;
    };
    let titulo = format!("Saldo inicial · {nome}");
    let mut confirmar = false;
    let fechar = Dialogo::nova(titulo).largura(540.0).mostrar(
        ctx,
        estado,
        |ui, estado| {
            let Dlg::SaldoInicial { valor, data, .. } = &mut estado.dlg else {
                return;
            };
            ui.add(
                Rotulo::apoio(
                    "Quanto havia nesta conta no dia em que você começou a usar o Lunno. \
                     Redefinir substitui o anterior; negativo para banco no cheque especial.",
                )
                .quebravel(),
            );
            ui.add_space(Espaco::E8);
            ui.columns(2, |c| {
                c[0].add(Campo::novo("Saldo", valor).marcador("0,00"));
                c[1].add(Campo::novo("Em", data).mascara(Mascara::Data));
            });
        },
        |ui, estado| {
            confirmar = ui.add(Botao::primario("Salvar")).clicked();
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                estado.dlg = Dlg::Fechado;
            }
        },
    );
    if confirmar {
        let Dlg::SaldoInicial {
            conta, valor, data, ..
        } = &estado.dlg
        else {
            return;
        };
        let (Some(saldo), Ok(data)) = (valor_de(valor), data.parse::<Data>()) else {
            notificar(
                ctx,
                Notificacao::aviso("Informe o saldo (ex.: 1.250,00) e a data."),
            );
            return;
        };
        let r: Result<SaldoInicialDefinido, _> = motor.executar(
            sessao,
            "financeiro.definir_saldo_inicial.v1",
            &DefinirSaldoInicial {
                conta: *conta,
                saldo,
                data,
            },
        );
        match r {
            Ok(s) => concluir(
                ctx,
                motor,
                sessao,
                estado,
                format!(
                    "Saldo atual da conta: {}",
                    s.saldo_atual.formatar_com_simbolo()
                ),
            ),
            Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
        }
        return;
    }
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

pub(super) fn dialogo_transferir(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let opcoes: Vec<(Id, String)> = estado
        .contas_disp
        .iter()
        .map(|c| {
            (
                c.conta,
                format!("{} · {}", c.nome, c.saldo.formatar_com_simbolo()),
            )
        })
        .collect();
    let mut confirmar = false;
    let fechar = Dialogo::nova("Transferir entre contas")
        .largura(520.0)
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                let Dlg::Transferir(f) = &mut estado.dlg else {
                    return;
                };
                ui.columns(2, |c| {
                    SeletorOpcao::novo("De", &mut f.origem)
                        .opcoes(opcoes.iter().cloned())
                        .placeholder("Escolha a conta")
                        .mostrar(&mut c[0]);
                    SeletorOpcao::novo("Para", &mut f.destino)
                        .opcoes(opcoes.iter().cloned())
                        .placeholder("Escolha a conta")
                        .mostrar(&mut c[1]);
                });
                ui.add_space(Espaco::E8);
                ui.columns(2, |c| {
                    c[0].add(Campo::novo("Valor", &mut f.valor).marcador("0,00"));
                    c[1].add(Campo::novo("Data", &mut f.data).mascara(Mascara::Data));
                });
                ui.add_space(Espaco::E8);
                ui.add(
                    Campo::novo("Observação (opcional)", &mut f.observacao)
                        .marcador("Depósito do caixa"),
                );
            },
            |ui, _| {
                confirmar = ui.add(Botao::primario("Transferir")).clicked();
            },
        );
    if confirmar {
        let Dlg::Transferir(f) = &estado.dlg else {
            return;
        };
        let (Some(origem), Some(destino)) = (f.origem, f.destino) else {
            notificar(
                ctx,
                Notificacao::aviso("Escolha a conta de origem e a de destino."),
            );
            return;
        };
        let (Some(valor), Ok(data)) = (valor_de(&f.valor), f.data.parse::<Data>()) else {
            notificar(ctx, Notificacao::aviso("Informe o valor e a data."));
            return;
        };
        let r: Result<TransferenciaFeita, _> = motor.executar(
            sessao,
            "financeiro.transferir_entre_contas.v1",
            &TransferirEntreContas {
                origem,
                destino,
                valor,
                data,
                observacao: Some(f.observacao.clone()),
            },
        );
        match r {
            Ok(_) => concluir(
                ctx,
                motor,
                sessao,
                estado,
                format!("Transferência de {} feita", valor.formatar_com_simbolo()),
            ),
            Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
        }
        return;
    }
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

pub(super) fn dialogo_cancelar_transferencia(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let Dlg::CancelarTransferencia { descricao, .. } = &estado.dlg else {
        return;
    };
    let descricao = descricao.clone();
    let mut confirmar = false;
    let fechar = Dialogo::nova("Cancelar transferência")
        .descricao(descricao)
        .largura(480.0)
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                let Dlg::CancelarTransferencia { motivo, .. } = &mut estado.dlg else {
                    return;
                };
                ui.add(
                    Rotulo::apoio(
                        "O dinheiro volta para a conta de origem (os dois lados são estornados).",
                    )
                    .quebravel(),
                );
                ui.add_space(Espaco::E8);
                ui.add(Campo::novo("Motivo", motivo).marcador("Depósito não foi feito"));
            },
            |ui, _| {
                confirmar = ui
                    .add(Botao::destrutivo("Cancelar transferência"))
                    .clicked();
            },
        );
    if confirmar {
        let Dlg::CancelarTransferencia { id, motivo, .. } = &estado.dlg else {
            return;
        };
        let r: Result<(), _> = motor.executar(
            sessao,
            "financeiro.cancelar_transferencia.v1",
            &CancelarTransferencia {
                transferencia: *id,
                motivo: motivo.clone(),
            },
        );
        match r {
            Ok(()) => concluir(
                ctx,
                motor,
                sessao,
                estado,
                "Transferência cancelada".to_owned(),
            ),
            Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
        }
        return;
    }
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

pub(super) fn confirmar_desativacao(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let Dlg::DesativarConta { conta, nome } = &estado.dlg else {
        return;
    };
    let (conta, nome) = (*conta, nome.clone());
    let resposta = cardeal_ui::organisms::dialogo_confirmacao(
        ctx,
        "Desativar conta",
        &format!(
            "{nome} deixa de aparecer nas listas e não recebe mais lançamentos. O histórico \
             continua. Só se desativa conta sem saldo."
        ),
        "Desativar",
    );
    if resposta.confirmado {
        let r: Result<(), _> = motor.executar(
            sessao,
            "financeiro.desativar_conta.v1",
            &DesativarContaDisponivel { conta },
        );
        match r {
            Ok(()) => concluir(ctx, motor, sessao, estado, format!("{nome} desativada")),
            Err(e) => {
                notificar(ctx, Notificacao::erro(e.mensagem));
                estado.dlg = Dlg::Fechado;
            }
        }
    } else if resposta.fechar {
        estado.dlg = Dlg::Fechado;
    }
}

/// As transferências, para a lista da aba.
pub(super) fn carregar_transferencias(motor: &Motor, sessao: &Sessao) -> Vec<ItemTransferencia> {
    if !sessao.concede("financeiro.banco.ver") {
        return Vec::new();
    }
    motor
        .consultar(
            sessao,
            "financeiro.transferencias.v1",
            &mod_financeiro::Transferencias,
        )
        .unwrap_or_default()
}

/// O tipo, o banco, a agência e o número de uma conta, como digitados.
#[derive(Debug, Clone, Default)]
pub(super) struct FormDadosConta {
    tipo: mod_financeiro::TipoContaBancaria,
    banco: String,
    agencia: String,
    numero: String,
}

impl FormDadosConta {
    fn de(d: &mod_financeiro::DadosContaBancaria) -> Self {
        Self {
            tipo: d.tipo,
            banco: d.banco.clone(),
            agencia: d.agencia.clone(),
            numero: d.numero.clone(),
        }
    }
}

/// "Sicredi · ag. 0101 · cc 12345-6" (o que houver).
fn resumo_bancario(d: &mod_financeiro::DadosContaBancaria) -> String {
    let mut partes = Vec::new();
    if !d.banco.is_empty() {
        partes.push(d.banco.clone());
    }
    if !d.agencia.is_empty() {
        partes.push(format!("ag. {}", d.agencia));
    }
    if !d.numero.is_empty() {
        partes.push(d.numero.clone());
    }
    partes.join(" · ")
}

/// Os campos do tipo e dos dados bancários (o caixa físico não tem banco).
fn campos_dados(ui: &mut egui::Ui, f: &mut FormDadosConta) {
    use mod_financeiro::TipoContaBancaria as T;
    ui.add(Rotulo::sobrelinha("Tipo"));
    ui.add_space(Espaco::E4);
    let itens: Vec<(T, &str)> = T::TODOS.iter().map(|t| (*t, t.rotulo())).collect();
    if let Some(t) = Abas::nova(&itens)
        .selecionada(f.tipo)
        .id_salt("financeiro-tipo-conta")
        .mostrar(ui)
    {
        f.tipo = t;
    }
    if f.tipo == T::CaixaFisico {
        return;
    }
    ui.add_space(Espaco::E8);
    ui.add(Campo::novo("Banco", &mut f.banco).marcador("Sicredi, Nubank, Banco do Brasil…"));
    ui.add_space(Espaco::E8);
    ui.columns(2, |c| {
        c[0].add(Campo::novo("Agência", &mut f.agencia).marcador("0101"));
        c[1].add(Campo::novo("Conta", &mut f.numero).marcador("12345-6"));
    });
}

fn gravar_dados(
    motor: &Motor,
    sessao: &Sessao,
    conta: Id,
    f: &FormDadosConta,
) -> Result<(), String> {
    let caixa = f.tipo == mod_financeiro::TipoContaBancaria::CaixaFisico;
    let campo = |s: &str| {
        if caixa {
            String::new()
        } else {
            s.trim().to_owned()
        }
    };
    motor
        .executar(
            sessao,
            "financeiro.definir_dados_conta_bancaria.v1",
            &mod_financeiro::DefinirDadosContaBancaria {
                dados: mod_financeiro::DadosContaBancaria {
                    conta,
                    tipo: f.tipo,
                    banco: campo(&f.banco),
                    agencia: campo(&f.agencia),
                    numero: campo(&f.numero),
                },
            },
        )
        .map_err(|e| e.mensagem)
}

/// Editar o tipo e os dados bancários de uma conta.
pub(super) fn dialogo_dados_conta(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let titulo = match &estado.dlg {
        Dlg::DadosConta { nome, .. } => nome.clone(),
        _ => return,
    };
    let mut salvar = false;
    let fechar = Dialogo::nova(titulo).largura(540.0).mostrar(
        ctx,
        estado,
        |ui, estado| {
            if let Dlg::DadosConta { dados, .. } = &mut estado.dlg {
                campos_dados(ui, dados);
            }
        },
        |ui, estado| {
            salvar = ui.add(Botao::primario("Salvar")).clicked();
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                estado.dlg = Dlg::Fechado;
            }
        },
    );
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
    if salvar {
        let Dlg::DadosConta { conta, dados, .. } = &estado.dlg else {
            return;
        };
        match gravar_dados(motor, sessao, *conta, dados) {
            Ok(()) => concluir(ctx, motor, sessao, estado, "Conta atualizada".to_owned()),
            Err(e) => notificar(ctx, Notificacao::erro(e)),
        }
    }
}
