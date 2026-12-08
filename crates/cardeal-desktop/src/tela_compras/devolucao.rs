//! "Devolver ao fornecedor" no diálogo de uma nota confirmada: quanto de cada item volta e por
//! quê; a mercadoria sai do estoque, a conta a pagar da nota é abatida e o que sobrar vira
//! crédito com o fornecedor. Abaixo, as devoluções feitas, cada uma com a NF-e de devolução —
//! emitir, a situação na fila, o DANFE.

use std::collections::HashMap;

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Id, Quantidade};
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo};
use cardeal_ui::molecules::Campo;
use cardeal_ui::organisms::{notificar, Notificacao};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_compras::{
    DevolucaoAoFornecedor, DevolucaoFeita, DevolucoesDaNota, DevolverAoFornecedor,
    EmitirNfeDaDevolucao, ItemADevolver, ItemNotaEntrada, MOTIVO_MINIMO_DEVOLUCAO,
};
use mod_fiscal::devolucao_compra::DocumentoDaDevolucao;
use mod_fiscal::{DocumentoResumo, EstadoDocumento};

use crate::fiscal_fundo;

/// O formulário de uma devolução: quanto volta de cada item e por quê. O mesmo no diálogo da
/// nota e na aba Devoluções.
#[derive(Default)]
pub(super) struct FormDevolucao {
    /// Quanto volta, por item (texto do campo).
    quantidades: HashMap<Id, String>,
    motivo: String,
}

impl FormDevolucao {
    /// Os itens pedidos (os com quantidade positiva).
    fn pedidos(&self, itens: &[ItemNotaEntrada]) -> Vec<ItemADevolver> {
        itens
            .iter()
            .filter_map(|i| {
                let q = Quantidade::de_str(self.quantidades.get(&i.id)?.trim()).ok()?;
                q.e_positiva().then_some(ItemADevolver {
                    item: i.id,
                    quantidade: q,
                })
            })
            .collect()
    }

    /// Há o que devolver e o motivo tem o tamanho mínimo.
    pub(super) fn pronto(&self, itens: &[ItemNotaEntrada]) -> bool {
        !self.pedidos(itens).is_empty()
            && self.motivo.trim().chars().count() >= MOTIVO_MINIMO_DEVOLUCAO
    }

    /// Quanto volta de um item (para os testes).
    #[cfg(test)]
    pub(super) fn definir(&mut self, item: Id, quantidade: &str, motivo: &str) {
        self.quantidades.insert(item, quantidade.to_owned());
        self.motivo = motivo.to_owned();
    }

    /// Registra a devolução; feita, limpa o formulário.
    ///
    /// # Errors
    /// A mensagem do comando.
    pub(super) fn devolver(
        &mut self,
        motor: &Motor,
        sessao: &Sessao,
        nota: Id,
        itens: &[ItemNotaEntrada],
    ) -> Result<DevolucaoFeita, String> {
        let feito: DevolucaoFeita = motor
            .executar(
                sessao,
                "compras.devolver_ao_fornecedor.v1",
                &DevolverAoFornecedor {
                    nota_entrada: nota,
                    itens: self.pedidos(itens),
                    motivo: self.motivo.trim().to_owned(),
                },
            )
            .map_err(|e| e.mensagem)?;
        *self = Self::default();
        Ok(feito)
    }
}

/// Quanto de cada item já voltou nas devoluções dadas.
pub(super) fn ja_devolvido(devolucoes: &[DevolucaoAoFornecedor]) -> HashMap<Id, Quantidade> {
    let mut m: HashMap<Id, Quantidade> = HashMap::new();
    for d in devolucoes {
        for i in &d.itens {
            *m.entry(i.item).or_insert(Quantidade::ZERO) += i.quantidade;
        }
    }
    m
}

/// Os campos do formulário: cada item com quanto entrou e quanto ainda pode voltar, e o motivo.
pub(super) fn campos(
    ui: &mut egui::Ui,
    form: &mut FormDevolucao,
    itens: &[ItemNotaEntrada],
    ja: &HashMap<Id, Quantidade>,
) {
    for item in itens {
        let voltou = ja.get(&item.id).copied().unwrap_or(Quantidade::ZERO);
        let resta = item.quantidade - voltou;
        ui.add(
            Rotulo::interface(format!(
                "{} — entrou {}, pode voltar {}",
                item.descricao_fornecedor,
                item.quantidade.formatar(0),
                resta.max(Quantidade::ZERO).formatar(0)
            ))
            .quebravel(),
        );
        if resta.e_positiva() {
            let texto = form.quantidades.entry(item.id).or_default();
            ui.add(Campo::novo("Quanto volta", texto).marcador("0"));
        }
        ui.add_space(Espaco::E4);
    }
    ui.add(
        Campo::novo("Motivo (vai na NF-e de devolução)", &mut form.motivo)
            .marcador("Ex.: produto com a embalagem avariada"),
    );
    if !form.pronto(itens) {
        ui.add_space(Espaco::E4);
        ui.add(Rotulo::apoio(format!(
            "Informe quanto volta de ao menos um item e o motivo (ao menos \
             {MOTIVO_MINIMO_DEVOLUCAO} caracteres)."
        )));
    }
}

/// As devoluções da nota aberta e o formulário de uma nova.
#[derive(Default)]
pub(super) struct EstadoDevolucao {
    /// A nota cujas devoluções estão carregadas.
    nota: Option<Id>,
    devolucoes: Vec<DevolucaoAoFornecedor>,
    /// A NF-e de cada devolução (`None`: ainda não emitida).
    notas_fiscais: HashMap<Id, Option<DocumentoResumo>>,
    /// A geração da fila fiscal que as NF-e mostram.
    geracao_vista: u64,
    /// O formulário de uma devolução nova está aberto.
    aberta: bool,
    form: FormDevolucao,
}

impl EstadoDevolucao {
    fn carregar(&mut self, motor: &Motor, sessao: &Sessao, nota: Id) {
        self.nota = Some(nota);
        self.geracao_vista = fiscal_fundo::geracao();
        self.devolucoes = motor
            .consultar(
                sessao,
                "compras.devolucoes_da_nota.v1",
                &DevolucoesDaNota { nota_entrada: nota },
            )
            .unwrap_or_default();
        self.notas_fiscais = self
            .devolucoes
            .iter()
            .map(|d| {
                let doc = motor
                    .consultar(
                        sessao,
                        "fiscal.documento_da_devolucao.v1",
                        &DocumentoDaDevolucao { devolucao: d.id },
                    )
                    .unwrap_or_default();
                (d.id, doc)
            })
            .collect();
    }
}

/// O texto do resultado da devolução.
pub(super) fn resultado(feito: &DevolucaoFeita) -> String {
    let mut msg = format!(
        "Devolução de {} registrada",
        feito.valor_total.formatar_com_simbolo()
    );
    if feito.abatido.e_positivo() {
        msg.push_str(&format!(
            " — {} abatidos da conta a pagar",
            feito.abatido.formatar_com_simbolo()
        ));
    }
    let credito = feito.valor_total - feito.abatido;
    if feito.credito.is_some() && credito.e_positivo() {
        msg.push_str(&format!(
            "; {} de crédito com o fornecedor (Contas a receber)",
            credito.formatar_com_simbolo()
        ));
    }
    msg
}

/// O bloco das devoluções. `pode_devolver`: a nota está confirmada. Devolve `true` quando
/// devolveu (a tela recarrega a nota).
pub(super) fn secao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoDevolucao,
    nota: Id,
    itens: &[ItemNotaEntrada],
    pode_devolver: bool,
) -> bool {
    if estado.nota != Some(nota) || estado.geracao_vista != fiscal_fundo::geracao() {
        estado.carregar(motor, sessao, nota);
    }
    let mut devolveu = false;
    if !estado.devolucoes.is_empty() {
        lista(ui, motor, sessao, estado);
        ui.add_space(Espaco::E12);
    }
    if !pode_devolver || !sessao.concede("compras.devolucao.criar") {
        return false;
    }
    if !estado.aberta {
        ui.add(
            Rotulo::apoio(
                "Mercadoria com defeito, vencida ou a mais? Devolva ao fornecedor: ela sai do \
                 estoque, a conta a pagar da nota é abatida e, se já foi paga, o valor vira \
                 crédito com ele.",
            )
            .quebravel(),
        );
        ui.add_space(Espaco::E8);
        if ui
            .add(Botao::secundario("Devolver ao fornecedor…"))
            .clicked()
        {
            estado.aberta = true;
        }
        return false;
    }
    ui.add(Rotulo::titulo_secao("Devolver ao fornecedor"));
    ui.add_space(Espaco::E8);
    let ja = ja_devolvido(&estado.devolucoes);
    campos(ui, &mut estado.form, itens, &ja);
    ui.add_space(Espaco::E8);
    let pode = estado.form.pronto(itens);
    ui.horizontal(|ui| {
        if ui
            .add(Botao::destrutivo("Devolver").habilitado(pode))
            .clicked()
        {
            match estado.form.devolver(motor, sessao, nota, itens) {
                Ok(feito) => {
                    notificar(ui.ctx(), Notificacao::sucesso(resultado(&feito)));
                    estado.aberta = false;
                    estado.nota = None;
                    devolveu = true;
                }
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e)),
            }
        }
        if ui.add(Botao::secundario("Cancelar")).clicked() {
            estado.aberta = false;
            estado.form = FormDevolucao::default();
        }
    });
    devolveu
}

/// O que se pediu no bloco da NF-e de uma devolução.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AcaoNfe {
    /// Emitir (ou emitir de novo, rejeitada) a NF-e da devolução.
    Emitir(Id),
    /// Imprimir o DANFE do documento.
    Danfe(Id),
}

/// A etiqueta do estado da NF-e de devolução ("NF-e 1-12: Autorizada").
pub(super) fn etiqueta_nfe(doc: &DocumentoResumo) -> Etiqueta {
    let texto = format!("NF-e {}-{}: {}", doc.serie, doc.numero, doc.estado.rotulo());
    match doc.estado {
        EstadoDocumento::Autorizada => Etiqueta::positiva(texto),
        EstadoDocumento::Rejeitada | EstadoDocumento::Denegada => Etiqueta::negativa(texto),
        _ => Etiqueta::atencao(texto),
    }
    .com_ponto()
}

/// O bloco da NF-e de uma devolução: emitir, a situação, o DANFE, o porquê da rejeição.
pub(super) fn bloco_nfe(
    ui: &mut egui::Ui,
    sessao: &Sessao,
    devolucao: Id,
    nfe: Option<&DocumentoResumo>,
) -> Option<AcaoNfe> {
    let mut acao = None;
    ui.horizontal(|ui| match nfe {
        None => {
            if sessao.concede("fiscal.emitir")
                && ui
                    .add(Botao::secundario("Emitir NF-e de devolução"))
                    .clicked()
            {
                acao = Some(AcaoNfe::Emitir(devolucao));
            }
        }
        Some(doc) => {
            ui.add(etiqueta_nfe(doc));
            if doc.estado == EstadoDocumento::Autorizada
                && ui.add(Botao::secundario("Imprimir DANFE")).clicked()
            {
                acao = Some(AcaoNfe::Danfe(doc.id));
            }
            if doc.estado == EstadoDocumento::Rejeitada
                && sessao.concede("fiscal.emitir")
                && ui.add(Botao::secundario("Emitir de novo")).clicked()
            {
                acao = Some(AcaoNfe::Emitir(devolucao));
            }
        }
    });
    if let Some(m) = nfe
        .filter(|n| n.estado == EstadoDocumento::Rejeitada)
        .and_then(|n| n.motivo.clone())
    {
        ui.add(Rotulo::apoio(m).quebravel());
    }
    acao
}

/// Cria (ou remonta) a NF-e da devolução e, se foi para a fila, dispara a transmissão.
///
/// # Errors
/// A mensagem do comando.
pub(super) fn emitir_nfe(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    devolucao: Id,
) -> Result<DocumentoResumo, String> {
    let doc: DocumentoResumo = motor
        .executar(
            sessao,
            "compras.emitir_nfe_da_devolucao.v1",
            &EmitirNfeDaDevolucao { devolucao },
        )
        .map_err(|e| e.mensagem)?;
    if doc.estado != EstadoDocumento::Rejeitada {
        fiscal_fundo::disparar(ctx, motor, sessao);
    }
    Ok(doc)
}

/// Faz o que se pediu no bloco da NF-e e avisa o resultado.
pub(super) fn executar_acao_nfe(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    acao: AcaoNfe,
) {
    match acao {
        AcaoNfe::Emitir(devolucao) => match emitir_nfe(ctx, motor, sessao, devolucao) {
            Ok(doc) if doc.estado == EstadoDocumento::Rejeitada => notificar(
                ctx,
                Notificacao::aviso(
                    doc.motivo
                        .unwrap_or_else(|| "A NF-e de devolução foi rejeitada".into()),
                ),
            ),
            Ok(_) => notificar(
                ctx,
                Notificacao::sucesso("NF-e de devolução na fila de transmissão"),
            ),
            Err(e) => notificar(ctx, Notificacao::erro(e)),
        },
        AcaoNfe::Danfe(id) => match crate::danfe::imprimir(motor, sessao, id) {
            Ok(_) => notificar(ctx, Notificacao::sucesso("DANFE aberto para imprimir")),
            Err(e) => notificar(ctx, Notificacao::erro(e)),
        },
    }
}

/// As devoluções feitas, com a NF-e de cada uma.
fn lista(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoDevolucao) {
    ui.add(Rotulo::titulo_secao("Devoluções ao fornecedor"));
    ui.add_space(Espaco::E8);
    let mut acao = None;
    for d in &estado.devolucoes {
        ui.add(Rotulo::interface(format!(
            "{} — {} — {}",
            d.data.formatar(),
            d.valor_total.formatar_com_simbolo(),
            d.motivo
        )));
        for i in &d.itens {
            ui.add(Rotulo::campo(format!(
                "{} × {} ({})",
                i.quantidade.formatar(0),
                i.descricao,
                i.valor.formatar_com_simbolo()
            )));
        }
        if let Some(texto) = texto_do_abatimento(d) {
            ui.add(Rotulo::apoio(texto));
        }
        let nfe = estado.notas_fiscais.get(&d.id).cloned().flatten();
        if let Some(a) = bloco_nfe(ui, sessao, d.id, nfe.as_ref()) {
            acao = Some(a);
        }
        ui.add_space(Espaco::E8);
    }
    if let Some(a) = acao {
        executar_acao_nfe(ui.ctx(), motor, sessao, a);
        if matches!(a, AcaoNfe::Emitir(_)) {
            estado.nota = None;
        }
    }
}

/// "Abateu R$ x da conta a pagar; R$ y ficaram de crédito com o fornecedor."
pub(super) fn texto_do_abatimento(d: &DevolucaoAoFornecedor) -> Option<String> {
    let credito = d.valor_total - d.abatido;
    if d.credito.is_some() && credito.e_positivo() && !d.abatido.e_positivo() {
        Some(format!(
            "A conta da nota já estava paga: {} ficaram de crédito com o fornecedor.",
            credito.formatar_com_simbolo()
        ))
    } else if d.credito.is_some() && credito.e_positivo() {
        Some(format!(
            "Abateu {} da conta a pagar; {} ficaram de crédito com o fornecedor.",
            d.abatido.formatar_com_simbolo(),
            credito.formatar_com_simbolo()
        ))
    } else if d.abatido.e_positivo() {
        Some(format!(
            "Abateu {} da conta a pagar.",
            d.abatido.formatar_com_simbolo()
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod testes {
    use cardeal_kernel::Dinheiro;

    use super::*;

    #[test]
    fn o_resultado_diz_o_abatido_e_o_credito() {
        let feito = DevolucaoFeita {
            devolucao: Id::novo(),
            valor_total: Dinheiro::centavos(3_474),
            abatido: Dinheiro::centavos(579),
            credito: Some(Id::novo()),
            nota_devolvida: true,
        };
        assert_eq!(
            resultado(&feito),
            "Devolução de R$ 34,74 registrada — R$ 5,79 abatidos da conta a pagar; R$ 28,95 de \
             crédito com o fornecedor (Contas a receber)"
        );
        let so_abate = DevolucaoFeita {
            abatido: Dinheiro::centavos(2_316),
            valor_total: Dinheiro::centavos(2_316),
            credito: None,
            ..feito
        };
        assert_eq!(
            resultado(&so_abate),
            "Devolução de R$ 23,16 registrada — R$ 23,16 abatidos da conta a pagar"
        );
    }
}
