//! A aba **Devoluções** de Compras: as devoluções ao fornecedor do mês, com a NF-e de cada uma;
//! **Nova devolução** escolhe a nota de entrada e pede os itens e o motivo (o mesmo formulário do
//! diálogo da nota, [`super::devolucao::campos`]); a **ficha** mostra os itens, o abatimento e o
//! crédito, e a NF-e: a operação fiscal ("120 — Devolução de compra"), o CFOP de cada item com o
//! porquê (a regra que decidiu), emitir, o DANFE e o caminho até Notas fiscais.

use std::collections::{HashMap, HashSet};

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Competencia, Data, Dinheiro, Fuso, Id, Quantidade};
use cardeal_modkit::Icone;
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo, Tom, ValorDinheiro};
use cardeal_ui::molecules::{
    BarraFiltros, Campo, CartaoKpi, EstadoVazio, SeletorMes, SeletorOpcao,
};
use cardeal_ui::organisms::{
    notificar, ColunaGrade, Dialogo, Direcao, FaixaKpi, Grade, Notificacao, Ordenacao, Painel,
};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_compras::{
    DevolucaoFeita, DevolucaoNaLista, DevolucoesDaNota, DevolucoesDoPeriodo, ItemNotaEntrada,
    ItensDaNota, NotaDevolvivel, NotasDevolviveis,
};
use mod_fiscal::{
    DocumentoResumo, EstadoDocumento, LinhaDaTrilha, OperacaoDoDocumento, OperacaoNoDocumento,
    TrilhaDoDocumento,
};

use super::devolucao::{self, AcaoNfe, FormDevolucao};
use crate::fiscal_fundo;

/// A situação da NF-e de devolução, para o filtro. A ordem é a do caminho da nota (e a de
/// ordenar a coluna NF-e).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum SituacaoNfe {
    AEmitir,
    NaFila,
    Autorizada,
    Rejeitada,
}

impl SituacaoNfe {
    fn de(nfe: Option<&DocumentoResumo>) -> Self {
        match nfe.map(|d| d.estado) {
            None => Self::AEmitir,
            Some(EstadoDocumento::Autorizada) => Self::Autorizada,
            Some(EstadoDocumento::Rejeitada | EstadoDocumento::Denegada) => Self::Rejeitada,
            Some(_) => Self::NaFila,
        }
    }
}

/// A nota escolhida em "Nova devolução": os itens e o que deles já voltou.
pub(super) struct NotaEscolhida {
    nota: NotaDevolvivel,
    itens: Vec<ItemNotaEntrada>,
    ja: HashMap<Id, Quantidade>,
    form: FormDevolucao,
}

/// O diálogo "Nova devolução".
#[derive(Default)]
pub(super) struct Nova {
    busca: String,
    notas: Vec<NotaDevolvivel>,
    escolhida: Option<NotaEscolhida>,
}

/// A ficha aberta: a devolução, a operação da NF-e e a trilha do CFOP.
pub(super) struct Ficha {
    linha: DevolucaoNaLista,
    operacao: Option<OperacaoNoDocumento>,
    trilha: Vec<LinhaDaTrilha>,
    /// Os itens cujo "por quê" está aberto.
    abertos: HashSet<u32>,
}

/// O estado da aba.
#[derive(Default)]
pub(super) struct EstadoDevolucoes {
    /// O mês mostrado (`None`: o atual).
    mes: Option<Competencia>,
    lista: Vec<DevolucaoNaLista>,
    busca: String,
    situacao: Option<SituacaoNfe>,
    /// A coluna e a direção da lista (clique no cabeçalho).
    ordenacao: Ordenacao,
    /// O crédito com fornecedores ainda em aberto (`None`: sem permissão para ver).
    credito_em_aberto: Option<Dinheiro>,
    erro: Option<String>,
    geracao_vista: u64,
    nova: Option<Nova>,
    ficha: Option<Ficha>,
    /// "Ver em Notas fiscais": o documento a abrir lá (a tela principal troca de área).
    pub(super) pedido_nota_fiscal: Option<Id>,
}

impl EstadoDevolucoes {
    fn mes(&self) -> Competencia {
        self.mes
            .unwrap_or_else(|| Data::hoje(Fuso::BRASILIA).competencia())
    }

    /// Recarrega a lista do mês, o crédito em aberto e a ficha aberta.
    pub(super) fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        self.geracao_vista = fiscal_fundo::geracao();
        let mes = self.mes();
        match motor.consultar(
            sessao,
            "compras.devolucoes_do_periodo.v1",
            &DevolucoesDoPeriodo {
                de: mes.primeiro_dia(),
                ate: mes.ultimo_dia(),
            },
        ) {
            Ok(l) => {
                self.lista = l;
                self.erro = None;
            }
            Err(e) => self.erro = Some(e.mensagem),
        }
        self.credito_em_aberto = sessao.concede("financeiro.receber.ver").then(|| {
            motor
                .consultar(
                    sessao,
                    "financeiro.titulos_a_receber_em_aberto.v1",
                    &mod_financeiro::TitulosAReceberEmAberto,
                )
                .map(|v: Vec<mod_financeiro::ItemTituloEmAberto>| {
                    v.iter()
                        .filter(|t| t.origem_modulo == "compras_devolucao")
                        .map(|t| t.valor_original - t.valor_baixado)
                        .sum()
                })
                .unwrap_or(Dinheiro::ZERO)
        });
        if let Some(id) = self.ficha.as_ref().map(|f| f.linha.devolucao.id) {
            self.abrir_ficha(motor, sessao, id);
        }
    }

    /// Abre a ficha de uma devolução da lista.
    pub(super) fn abrir_ficha(&mut self, motor: &Motor, sessao: &Sessao, devolucao: Id) {
        let Some(linha) = self
            .lista
            .iter()
            .find(|l| l.devolucao.id == devolucao)
            .cloned()
        else {
            self.ficha = None;
            return;
        };
        let (operacao, trilha) = linha.nfe.as_ref().map_or((None, Vec::new()), |doc| {
            (
                motor
                    .consultar(
                        sessao,
                        "fiscal.operacao_do_documento.v1",
                        &OperacaoDoDocumento { documento: doc.id },
                    )
                    .unwrap_or_default(),
                motor
                    .consultar(
                        sessao,
                        "fiscal.trilha_do_documento.v1",
                        &TrilhaDoDocumento { documento: doc.id },
                    )
                    .unwrap_or_default(),
            )
        });
        let abertos = self
            .ficha
            .take()
            .filter(|f| f.linha.devolucao.id == devolucao)
            .map(|f| f.abertos)
            .unwrap_or_default();
        self.ficha = Some(Ficha {
            linha,
            operacao,
            trilha,
            abertos,
        });
    }

    /// Abre "Nova devolução" com as notas que ainda se devolvem.
    pub(super) fn abrir_nova(&mut self, motor: &Motor, sessao: &Sessao) {
        let mut nova = Nova::default();
        nova.buscar(motor, sessao);
        self.nova = Some(nova);
    }

    /// Emite (ou emite de novo) a NF-e de uma devolução e recarrega (os testes; a ficha passa
    /// por [`devolucao::executar_acao_nfe`], que também avisa).
    #[cfg(test)]
    ///
    /// # Errors
    /// A mensagem do comando.
    pub(super) fn emitir(
        &mut self,
        ctx: &egui::Context,
        motor: &Motor,
        sessao: &Sessao,
        devolucao: Id,
    ) -> Result<DocumentoResumo, String> {
        let doc = devolucao::emitir_nfe(ctx, motor, sessao, devolucao)?;
        self.carregar(motor, sessao);
        Ok(doc)
    }

    /// As linhas que passam na busca e no filtro da situação.
    fn visiveis(&self) -> Vec<usize> {
        let termo = cardeal_kernel::texto::sem_acentos(self.busca.trim()).to_lowercase();
        let mut indices: Vec<usize> = (0..self.lista.len())
            .filter(|&i| {
                let l = &self.lista[i];
                (termo.is_empty()
                    || cardeal_kernel::texto::sem_acentos(&l.fornecedor_nome)
                        .to_lowercase()
                        .contains(&termo)
                    || l.numero_nota.contains(&termo))
                    && self
                        .situacao
                        .is_none_or(|s| s == SituacaoNfe::de(l.nfe.as_ref()))
            })
            .collect();
        // A ordem vale sobre os visíveis, a cada quadro: a fila fiscal recarrega a lista.
        if let Some((coluna, direcao)) = self.ordenacao.atual() {
            let lista = &self.lista;
            indices.sort_by(|&a, &b| {
                let (a, b) = (&lista[a], &lista[b]);
                let ordem = match coluna {
                    0 => a.devolucao.data.cmp(&b.devolucao.data),
                    1 => cardeal_kernel::texto::sem_acentos(&a.fornecedor_nome)
                        .to_lowercase()
                        .cmp(
                            &cardeal_kernel::texto::sem_acentos(&b.fornecedor_nome).to_lowercase(),
                        ),
                    // O número da nota como número ("9" antes de "10"), quando é número.
                    2 => (a.numero_nota.parse::<u64>().ok(), &a.numero_nota)
                        .cmp(&(b.numero_nota.parse::<u64>().ok(), &b.numero_nota)),
                    3 => a.devolucao.itens.len().cmp(&b.devolucao.itens.len()),
                    4 => a.devolucao.valor_total.cmp(&b.devolucao.valor_total),
                    5 => credito(a).cmp(&credito(b)),
                    6 => SituacaoNfe::de(a.nfe.as_ref()).cmp(&SituacaoNfe::de(b.nfe.as_ref())),
                    _ => std::cmp::Ordering::Equal,
                };
                match direcao {
                    Direcao::Ascendente => ordem,
                    Direcao::Descendente => ordem.reverse(),
                }
            });
        }
        indices
    }
}

/// O crédito que a devolução deixou com o fornecedor e ainda não foi abatido.
fn credito(l: &DevolucaoNaLista) -> Dinheiro {
    let d = &l.devolucao;
    if d.credito.is_some() {
        d.valor_total - d.abatido
    } else {
        Dinheiro::ZERO
    }
}

impl Nova {
    fn buscar(&mut self, motor: &Motor, sessao: &Sessao) {
        self.notas = motor
            .consultar(
                sessao,
                "compras.notas_devolviveis.v1",
                &NotasDevolviveis {
                    busca: self.busca.clone(),
                },
            )
            .unwrap_or_default();
    }

    /// Escolhe a nota: carrega os itens e o que já voltou deles.
    pub(super) fn escolher(&mut self, motor: &Motor, sessao: &Sessao, nota: Id) {
        let Some(n) = self.notas.iter().find(|n| n.nota == nota).cloned() else {
            return;
        };
        let itens: Vec<ItemNotaEntrada> = motor
            .consultar(sessao, "compras.itens_da_nota.v1", &ItensDaNota { nota })
            .unwrap_or_default();
        let feitas = motor
            .consultar(
                sessao,
                "compras.devolucoes_da_nota.v1",
                &DevolucoesDaNota { nota_entrada: nota },
            )
            .unwrap_or_default();
        self.escolhida = Some(NotaEscolhida {
            nota: n,
            itens,
            ja: devolucao::ja_devolvido(&feitas),
            form: FormDevolucao::default(),
        });
    }

    /// O formulário da nota escolhida (para os testes).
    #[cfg(test)]
    pub(super) fn form(&mut self) -> Option<(&mut FormDevolucao, &[ItemNotaEntrada])> {
        self.escolhida
            .as_mut()
            .map(|e| (&mut e.form, e.itens.as_slice()))
    }
}

/// Registra a devolução da nota escolhida; feita, fecha o diálogo, recarrega e abre a ficha.
///
/// # Errors
/// A mensagem do comando, ou "escolha a nota".
pub(super) fn devolver(
    estado: &mut EstadoDevolucoes,
    motor: &Motor,
    sessao: &Sessao,
) -> Result<DevolucaoFeita, String> {
    let Some(e) = estado.nova.as_mut().and_then(|n| n.escolhida.as_mut()) else {
        return Err("Escolha a nota de entrada".into());
    };
    let feito = e.form.devolver(motor, sessao, e.nota.nota, &e.itens)?;
    estado.nova = None;
    // A devolução é de hoje: a lista volta ao mês atual para mostrá-la.
    estado.mes = None;
    estado.carregar(motor, sessao);
    estado.abrir_ficha(motor, sessao, feito.devolucao);
    Ok(feito)
}

/// O botão primário do cabeçalho.
pub(super) fn cabecalho(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoDevolucoes,
) {
    if sessao.concede("compras.devolucao.criar")
        && ui
            .add(Botao::primario("+ Nova devolução").tecla(cardeal_ui::atoms::ATALHO_NOVO))
            .clicked()
    {
        estado.abrir_nova(motor, sessao);
    }
}

/// O miolo da aba: os indicadores, os filtros e a grade.
pub(super) fn corpo(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoDevolucoes,
) {
    if estado.geracao_vista != fiscal_fundo::geracao() {
        estado.carregar(motor, sessao);
    }
    if let Some(erro) = &estado.erro {
        ui.add(cardeal_ui::molecules::MensagemErro::nova(erro.clone()));
        ui.add_space(Espaco::E12);
    }
    let devolvido: Dinheiro = estado.lista.iter().map(|l| l.devolucao.valor_total).sum();
    let a_emitir = estado
        .lista
        .iter()
        .filter(|l| {
            matches!(
                SituacaoNfe::de(l.nfe.as_ref()),
                SituacaoNfe::AEmitir | SituacaoNfe::Rejeitada
            )
        })
        .count();
    let mut cartoes = vec![CartaoKpi::novo("Devolvido no mês", devolvido)
        .variacao(match estado.lista.len() {
            1 => "1 devolução".to_owned(),
            n => format!("{n} devoluções"),
        })
        .compacto()
        .tom(Tom::Neutro)];
    if let Some(credito) = estado.credito_em_aberto {
        cartoes.push(
            CartaoKpi::novo("Crédito com fornecedores", credito)
                .variacao("a receber deles, em aberto")
                .compacto()
                .tom(if credito.e_positivo() {
                    Tom::Info
                } else {
                    Tom::Neutro
                }),
        );
    }
    cartoes.push(
        CartaoKpi::contagem("NF-e a emitir", a_emitir)
            .variacao("ainda não emitidas ou rejeitadas")
            .compacto()
            .tom(if a_emitir > 0 {
                Tom::Atencao
            } else {
                Tom::Neutro
            }),
    );
    FaixaKpi::nova(cartoes).mostrar(ui);
    ui.add_space(Espaco::E12);

    let mes = estado.mes();
    let mut recarregar = false;
    let situacao = &mut estado.situacao;
    let novo_mes = &mut estado.mes;
    BarraFiltros::nova(&mut estado.busca)
        .marcador("Buscar por fornecedor ou número da nota")
        .filtro(|ui| {
            SeletorOpcao::novo("Situação da NF-e", situacao)
                .sem_rotulo()
                .placeholder("Todas as situações")
                .opcao(SituacaoNfe::AEmitir, "A emitir")
                .opcao(SituacaoNfe::NaFila, "Na fila")
                .opcao(SituacaoNfe::Autorizada, "Autorizada")
                .opcao(SituacaoNfe::Rejeitada, "Rejeitada")
                .mostrar(ui);
        })
        .acao(|ui| {
            if let Some(m) = SeletorMes::novo(mes)
                .sem_rotulo()
                .com_atual(Data::hoje(Fuso::BRASILIA).competencia())
                .mostrar(ui)
            {
                *novo_mes = Some(m);
                recarregar = true;
            }
        })
        .mostrar(ui);
    if recarregar {
        estado.carregar(motor, sessao);
    }

    if estado.lista.is_empty() {
        if estado.erro.is_none()
            && EstadoVazio::novo(
                Icone::Carrinho,
                "Nenhuma devolução ao fornecedor neste mês.",
            )
            .acao("Fazer uma devolução")
            .mostrar(ui)
            && sessao.concede("compras.devolucao.criar")
        {
            estado.abrir_nova(motor, sessao);
        }
        return;
    }
    let indices = estado.visiveis();
    let colunas = vec![
        ColunaGrade::nova("Data").largura(96.0),
        ColunaGrade::nova("Fornecedor"),
        ColunaGrade::nova("Nota").largura(90.0),
        ColunaGrade::nova("Itens").largura(60.0).numero(),
        ColunaGrade::nova("Valor").largura(120.0).numero(),
        ColunaGrade::nova("Crédito").largura(120.0).numero(),
        ColunaGrade::nova("NF-e").largura(210.0),
    ];
    let resposta = Grade::nova(colunas)
        .id_salt("devolucoes")
        .selecionavel(None)
        .ordenacao(estado.ordenacao.atual())
        .vazio("Nenhuma devolução para essa busca.")
        .mostrar(ui, indices.len(), |i, row| {
            let l = &estado.lista[indices[i]];
            let d = &l.devolucao;
            row.col(|ui| {
                ui.add(Rotulo::campo(d.data.formatar_curta()));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(l.fornecedor_nome.clone()));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(l.numero_nota.clone()));
            });
            row.col(|ui| {
                ui.add(Rotulo::campo(d.itens.len().to_string()));
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(d.valor_total));
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(credito(l)));
            });
            row.col(|ui| match &l.nfe {
                Some(doc) => {
                    ui.add(devolucao::etiqueta_nfe(doc));
                }
                None => {
                    ui.add(Etiqueta::nova("A emitir", Tom::Neutro).com_ponto());
                }
            });
        });
    if let Some(i) = resposta.linha_clicada {
        let id = estado.lista[indices[i]].devolucao.id;
        estado.abrir_ficha(motor, sessao, id);
    }
    // A ordem vale a partir do próximo quadro: `visiveis` ordena com ela.
    let _ = estado.ordenacao.clicar(&resposta);
}

/// Os diálogos da aba: "Nova devolução" e a ficha.
pub(super) fn dialogos(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoDevolucoes,
) {
    if estado.nova.is_some() {
        dialogo_nova(ctx, motor, sessao, estado);
    } else if estado.ficha.is_some() {
        dialogo_ficha(ctx, motor, sessao, estado);
    }
}

fn dialogo_nova(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoDevolucoes,
) {
    let mut devolver_agora = false;
    let fechar = Dialogo::nova("Nova devolução ao fornecedor")
        .descricao(
            "A mercadoria sai do estoque, a conta a pagar da nota é abatida e, se já foi paga, \
             o valor vira crédito com o fornecedor.",
        )
        .largura(760.0)
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                let Some(nova) = estado.nova.as_mut() else {
                    return;
                };
                if let Some(e) = nova.escolhida.as_mut() {
                    ui.add(Rotulo::titulo_secao(format!(
                        "Nota {} — {}",
                        e.nota.numero, e.nota.fornecedor_nome
                    )));
                    ui.add(Rotulo::apoio(format!(
                        "Emitida em {}, {}",
                        e.nota.emissao.formatar(),
                        e.nota.valor.formatar_com_simbolo()
                    )));
                    ui.add_space(Espaco::E12);
                    devolucao::campos(ui, &mut e.form, &e.itens, &e.ja);
                    return;
                }
                ui.add(Rotulo::interface("De qual nota de entrada?"));
                ui.add_space(Espaco::E8);
                if ui
                    .add(
                        Campo::novo("Buscar", &mut nova.busca)
                            .marcador("Fornecedor, número ou chave da nota"),
                    )
                    .changed()
                {
                    nova.buscar(motor, sessao);
                }
                ui.add_space(Espaco::E8);
                let colunas = vec![
                    ColunaGrade::nova("Fornecedor"),
                    ColunaGrade::nova("Nota").largura(90.0),
                    ColunaGrade::nova("Emissão").largura(96.0),
                    ColunaGrade::nova("Valor").largura(120.0).numero(),
                ];
                let resposta = Grade::nova(colunas)
                    .id_salt("notas-devolviveis")
                    .selecionavel(None)
                    .vazio("Nenhuma nota confirmada com o que devolver.")
                    .mostrar(ui, nova.notas.len(), |i, row| {
                        let n = &nova.notas[i];
                        row.col(|ui| {
                            ui.add(Rotulo::interface(n.fornecedor_nome.clone()));
                        });
                        row.col(|ui| {
                            ui.add(Rotulo::interface(n.numero.clone()));
                        });
                        row.col(|ui| {
                            ui.add(Rotulo::campo(n.emissao.formatar_curta()));
                        });
                        row.col(|ui| {
                            ui.add(ValorDinheiro::novo(n.valor));
                        });
                    });
                if let Some(i) = resposta.linha_clicada {
                    let id = nova.notas[i].nota;
                    nova.escolher(motor, sessao, id);
                }
            },
            |ui, estado| {
                let Some(nova) = estado.nova.as_mut() else {
                    return;
                };
                if let Some(e) = &nova.escolhida {
                    if ui
                        .add(Botao::destrutivo("Devolver").habilitado(e.form.pronto(&e.itens)))
                        .clicked()
                    {
                        devolver_agora = true;
                    }
                    if ui.add(Botao::secundario("Outra nota")).clicked() {
                        nova.escolhida = None;
                    }
                }
            },
        );
    if devolver_agora {
        match devolver(estado, motor, sessao) {
            Ok(feito) => notificar(ctx, Notificacao::sucesso(devolucao::resultado(&feito))),
            Err(e) => notificar(ctx, Notificacao::erro(e)),
        }
    } else if fechar {
        estado.nova = None;
    }
}

fn dialogo_ficha(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoDevolucoes,
) {
    let Some(ficha) = estado.ficha.as_ref() else {
        return;
    };
    let titulo = format!(
        "Devolução de {} — nota {}",
        ficha.linha.fornecedor_nome, ficha.linha.numero_nota
    );
    let mut acao: Option<AcaoNfe> = None;
    let mut ver_em_notas = None;
    let fechar = Dialogo::nova(titulo)
        .descricao(format!(
            "{} — {}",
            ficha.linha.devolucao.data.formatar(),
            ficha.linha.devolucao.motivo
        ))
        .largura(760.0)
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                let Some(f) = estado.ficha.as_mut() else {
                    return;
                };
                let d = &f.linha.devolucao;
                let colunas = vec![
                    ColunaGrade::nova("Item"),
                    ColunaGrade::nova("Quantidade").largura(100.0).numero(),
                    ColunaGrade::nova("Valor").largura(120.0).numero(),
                ];
                Grade::nova(colunas).id_salt("itens-da-devolucao").mostrar(
                    ui,
                    d.itens.len(),
                    |i, row| {
                        let it = &d.itens[i];
                        row.col(|ui| {
                            ui.add(Rotulo::interface(it.descricao.clone()));
                        });
                        row.col(|ui| {
                            ui.add(Rotulo::campo(it.quantidade.formatar(0)));
                        });
                        row.col(|ui| {
                            ui.add(ValorDinheiro::novo(it.valor));
                        });
                    },
                );
                ui.add_space(Espaco::E8);
                ui.add(Rotulo::interface(format!(
                    "Total devolvido: {}",
                    d.valor_total.formatar_com_simbolo()
                )));
                if let Some(t) = devolucao::texto_do_abatimento(d) {
                    ui.add(Rotulo::apoio(t));
                }
                ui.add_space(Espaco::E12);
                Painel::novo()
                    .titulo("NF-e de devolução")
                    .mostrar(ui, |ui| {
                        if let Some(op) = &f.operacao {
                            ui.add(Rotulo::campo(format!("Operação fiscal: {}", op.rotulo())));
                            ui.add_space(Espaco::E4);
                        }
                        for linha in &f.trilha {
                            let aberto = f.abertos.contains(&linha.item);
                            ui.horizontal(|ui| {
                                let descricao = d
                                    .itens
                                    .get(usize::try_from(linha.item).unwrap_or(1).saturating_sub(1))
                                    .map_or_else(String::new, |i| i.descricao.clone());
                                ui.add(Rotulo::interface(format!(
                                    "Item {}: CFOP {} — {descricao}",
                                    linha.item, linha.cfop
                                )));
                                if ui
                                    .add(
                                        Botao::fantasma(if aberto {
                                            "Esconder"
                                        } else {
                                            "Ver por quê"
                                        })
                                        .pequeno(),
                                    )
                                    .clicked()
                                {
                                    if aberto {
                                        f.abertos.remove(&linha.item);
                                    } else {
                                        f.abertos.insert(linha.item);
                                    }
                                }
                            });
                            if aberto {
                                ui.add(Rotulo::apoio(linha.explicacao.clone()).quebravel());
                                if let Some(t) = &linha.ibs_cbs {
                                    ui.add(Rotulo::apoio(t.clone()).quebravel());
                                }
                            }
                        }
                        if !f.trilha.is_empty() {
                            ui.add_space(Espaco::E8);
                        }
                        if let Some(a) =
                            devolucao::bloco_nfe(ui, sessao, d.id, f.linha.nfe.as_ref())
                        {
                            acao = Some(a);
                        }
                        if f.linha.nfe.is_none() {
                            ui.add(
                            Rotulo::apoio(
                                "O CFOP de cada item sai da operação 120 — Devolução de compra, \
                                 pelas regras de Configurações › Fiscal › Operações e regras.",
                            )
                            .quebravel(),
                        );
                        }
                    });
            },
            |ui, estado| {
                let Some(f) = estado.ficha.as_ref() else {
                    return;
                };
                if let Some(doc) = &f.linha.nfe {
                    if sessao.concede("fiscal.ver")
                        && ui.add(Botao::secundario("Ver em Notas fiscais")).clicked()
                    {
                        ver_em_notas = Some(doc.id);
                    }
                }
            },
        );
    if let Some(a) = acao {
        devolucao::executar_acao_nfe(ctx, motor, sessao, a);
        if matches!(a, AcaoNfe::Emitir(_)) {
            estado.carregar(motor, sessao);
        }
    }
    if let Some(doc) = ver_em_notas {
        estado.pedido_nota_fiscal = Some(doc);
        estado.ficha = None;
    } else if fechar {
        estado.ficha = None;
    }
}

#[cfg(test)]
impl EstadoDevolucoes {
    pub(super) fn nova_mut(&mut self) -> Option<&mut Nova> {
        self.nova.as_mut()
    }
    pub(super) fn lista(&self) -> &[DevolucaoNaLista] {
        &self.lista
    }
    pub(super) fn ficha_operacao(&self) -> Option<String> {
        self.ficha
            .as_ref()?
            .operacao
            .as_ref()
            .map(OperacaoNoDocumento::rotulo)
    }
    pub(super) fn ficha_trilha(&self) -> Vec<LinhaDaTrilha> {
        self.ficha
            .as_ref()
            .map(|f| f.trilha.clone())
            .unwrap_or_default()
    }
    pub(super) fn notas_devolviveis(&self) -> Vec<Id> {
        self.nova
            .as_ref()
            .map(|n| n.notas.iter().map(|n| n.nota).collect())
            .unwrap_or_default()
    }
}

/// Uma nota de entrada de demonstração: o fornecedor, o número e os itens (código, descrição,
/// NCM, quantidade, preço em centavos).
#[cfg(feature = "demo")]
fn xml_demo(cnpj: &str, nome: &str, numero: u32, itens: &[(&str, &str, &str, u32, i64)]) -> String {
    let mut det = String::new();
    let mut total = 0;
    for (n, (cod, desc, ncm, q, preco)) in itens.iter().enumerate() {
        let v = i64::from(*q) * preco;
        total += v;
        det.push_str(&format!(
            "<det nItem=\"{}\"><prod><cProd>{cod}</cProd><cEAN>SEM GTIN</cEAN><xProd>{desc}</xProd>\
             <NCM>{ncm}</NCM><qCom>{q}.0000</qCom><vUnCom>{}.{:02}</vUnCom>\
             <vProd>{}.{:02}</vProd></prod></det>",
            n + 1,
            preco / 100,
            preco % 100,
            v / 100,
            v % 100
        ));
    }
    let chave = format!("{:0>44}", format!("3126104554391500018155001{numero:09}"));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><nfeProc xmlns=\"http://www.portalfiscal.inf.br/nfe\">\
         <NFe><infNFe Id=\"NFe{chave}\" versao=\"4.00\"><ide><nNF>{numero}</nNF><serie>1</serie>\
         <dhEmi>2026-12-01T09:00:00-03:00</dhEmi></ide><emit><CNPJ>{cnpj}</CNPJ><xNome>{nome}</xNome>\
         </emit>{det}<total><ICMSTot><vProd>{t}</vProd><vFrete>0.00</vFrete><vSeg>0.00</vSeg>\
         <vOutro>0.00</vOutro><vNF>{t}</vNF></ICMSTot></total></infNFe></NFe></nfeProc>",
        t = format!("{}.{:02}", total / 100, total % 100)
    )
}

#[cfg(feature = "demo")]
impl EstadoDevolucoes {
    /// A NF-e da primeira devolução que já tem uma.
    pub(super) fn primeira_nfe(&self) -> Option<Id> {
        self.lista.iter().find_map(|l| l.nfe.as_ref().map(|d| d.id))
    }
}

/// A cena `compras-devolucoes`: duas notas confirmadas, duas devoluções (uma com a NF-e já
/// pedida) e a aba aberta; `abrir`: "ficha" abre a da NF-e, "nova" abre "Nova devolução" com a
/// nota que ainda tem o que devolver.
#[cfg(feature = "demo")]
pub(super) fn preparar_demo(
    estado: &mut EstadoDevolucoes,
    motor: &Motor,
    sessao: &Sessao,
    abrir: &str,
) {
    use mod_compras::{
        ConfirmarEntrada, CriarProdutoDoItem, DevolverAoFornecedor, ImportarNotaDeArquivoXml,
        ItemADevolver,
    };
    let local = motor
        .consultar(sessao, "estoque.locais.v1", &mod_estoque::Locais)
        .ok()
        .and_then(|l: Vec<mod_estoque::ItemLocal>| l.first().map(|l| l.id))
        .or_else(|| {
            motor
                .executar(
                    sessao,
                    "estoque.criar_local.v1",
                    &mod_estoque::CriarLocal {
                        nome: "Loja".into(),
                        tipo: mod_estoque::TipoLocal::Loja,
                    },
                )
                .ok()
                .map(|l: mod_estoque::LocalCriado| l.local)
        });
    let Some(local) = local else { return };
    let notas = [
        (
            "45543915000181",
            "Distribuidora Minas Bebidas LTDA",
            48_213,
            vec![
                ("REF-2L", "REFRIGERANTE COLA 2L PET", "22021000", 48, 789),
                ("AGU-500", "AGUA MINERAL SEM GAS 500ML", "22011000", 96, 129),
            ],
            vec![(0, "6"), (1, "12")],
            "Garrafas amassadas e vazando no recebimento",
        ),
        (
            "11444777000161",
            "Atacado Central Alimentos SA",
            9_921,
            vec![(
                "BIS-140",
                "BISCOITO RECHEADO CHOCOLATE 140G",
                "19053100",
                60,
                249,
            )],
            vec![(0, "60")],
            "Lote com validade vencida, devolvido inteiro",
        ),
    ];
    let mut primeira = None;
    for (cnpj, nome, numero, itens, voltam, motivo) in notas {
        let Ok(r) = motor.executar(
            sessao,
            "compras.importar_nota_de_arquivo_xml.v1",
            &ImportarNotaDeArquivoXml {
                xml: xml_demo(cnpj, nome, numero, &itens),
            },
        ) else {
            continue;
        };
        let itens_nota: Vec<ItemNotaEntrada> = motor
            .consultar(
                sessao,
                "compras.itens_da_nota.v1",
                &ItensDaNota {
                    nota: r.nota_entrada,
                },
            )
            .unwrap_or_default();
        for (i, it) in itens_nota.iter().enumerate() {
            let _ = motor.executar(
                sessao,
                "compras.criar_produto_do_item.v1",
                &CriarProdutoDoItem {
                    item_nota: it.id,
                    nome: itens[i].1.to_owned(),
                    grupo: None,
                },
            );
        }
        let _ = motor.executar(
            sessao,
            "compras.confirmar_entrada.v1",
            &ConfirmarEntrada {
                nota_entrada: r.nota_entrada,
                local,
                gerar_titulo_a_pagar: Some(true),
                pago_no_ato: Some(true),
                parcelas: None,
                incluir_st_estimado: false,
            },
        );
        let pedido: Vec<ItemADevolver> = voltam
            .iter()
            .filter_map(|(i, q)| {
                Some(ItemADevolver {
                    item: itens_nota.get(*i)?.id,
                    quantidade: Quantidade::de_str(q).ok()?,
                })
            })
            .collect();
        if let Ok(feito) = motor.executar(
            sessao,
            "compras.devolver_ao_fornecedor.v1",
            &DevolverAoFornecedor {
                nota_entrada: r.nota_entrada,
                itens: pedido,
                motivo: motivo.into(),
            },
        ) {
            primeira.get_or_insert(feito.devolucao);
        }
    }
    if let Some(d) = primeira {
        let _ = motor.executar(
            sessao,
            "compras.emitir_nfe_da_devolucao.v1",
            &mod_compras::EmitirNfeDaDevolucao { devolucao: d },
        );
    }
    estado.carregar(motor, sessao);
    match (abrir, primeira) {
        ("ficha", Some(d)) => estado.abrir_ficha(motor, sessao, d),
        ("nova", _) => {
            estado.abrir_nova(motor, sessao);
            if let Some(nova) = estado.nova.as_mut() {
                if let Some(n) = nova.notas.first().map(|n| n.nota) {
                    nova.escolher(motor, sessao, n);
                }
            }
        }
        _ => {}
    }
}
