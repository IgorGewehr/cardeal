//! Notas fiscais — a fila e o histórico das NFC-e das vendas (`docs/modulos/fiscal.md`): o que
//! está na fila, conferindo, rejeitado (com o que corrigir) e autorizado. Daqui se reenvia a
//! nota rejeitada depois de corrigir e se manda transmitir na hora.

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Fuso, Id, Instante};
use cardeal_modkit::Icone;
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo, Tom, ValorDinheiro};
use cardeal_ui::molecules::{dado, Abas, BarraFiltros, Campo, CartaoKpi, EstadoVazio};
use cardeal_ui::organisms::{
    notificar, ColunaGrade, Direcao, FaixaKpi, Grade, LayoutTela, Notificacao, Ordenacao, Painel,
};
use cardeal_ui::tokens::{Espaco, TemaUi};
use eframe::egui;
use mod_fiscal::correcao::{CartaDeCorrecao, CartasDeCorrecao, EmitirCartaDeCorrecao, EstadoCarta};
use mod_fiscal::{
    AmbienteFiscal, CancelarNfce, DetalheDocumento, DocumentoFiscal, DocumentoResumo,
    DocumentosFiscais, EstadoDocumento, InutilizarNumero, LinhaDaTrilha, OperacaoDoDocumento,
    OperacaoNoDocumento, PedidoDocumento, ReenviarDocumento, ResumoDaFilaFiscal, ResumoFiscal,
    TrilhaDoDocumento,
};

use crate::fiscal_fundo;

const FUSO: Fuso = Fuso::BRASILIA;

/// O filtro da lista.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Filtro {
    /// Tudo o que precisa de atenção: na fila, conferindo, rejeitadas.
    #[default]
    Atencao,
    /// Só as autorizadas.
    Autorizadas,
    /// Todas.
    Todas,
}

/// Que notas a tela mostra.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TipoDeNota {
    /// NFC-e e NF-e (mercadoria).
    #[default]
    Mercadoria,
    /// NFS-e (serviço, das OS).
    Servico,
}

/// O estado da tela.
#[derive(Default)]
pub struct EstadoNotas {
    /// Mercadoria (NFC-e/NF-e) ou serviço (NFS-e).
    pub tipo: TipoDeNota,
    /// As NFS-e (lidas ao abrir a aba e a cada rodada da fila).
    pub nfses: Vec<mod_fiscal::nfse::NfseNaLista>,
    /// A aba NFS-e mostra só as que pedem atenção.
    pub nfse_so_atencao: bool,
    /// A busca da aba NFS-e (número, DPS, OS, cliente, valor ou motivo).
    pub nfse_busca: String,
    /// A ordem da aba NFS-e (clique no cabeçalho).
    pub nfse_ordenacao: Ordenacao,
    pub documentos: Vec<DocumentoResumo>,
    pub resumo: Option<ResumoFiscal>,
    pub filtro: Filtro,
    /// O que se digitou na busca (número, chave, valor ou o motivo da SEFAZ).
    pub busca: String,
    /// A coluna e a direção em que a lista está ordenada (clique no cabeçalho).
    pub ordenacao: Ordenacao,
    pub detalhe: Option<DetalheDocumento>,
    pub erro: Option<String>,
    /// A geração da transmissão em segundo plano que esta lista já mostra.
    pub geracao_vista: u64,
    /// O cancelamento/inutilização sendo pedido no detalhe: o pedido e a justificativa.
    pub pedindo: Option<(PedidoDocumento, String)>,
    /// As cartas de correção da NF-e aberta no detalhe: a nota e as cartas.
    pub cartas: Option<(Id, Vec<CartaDeCorrecao>)>,
    /// A carta de correção sendo escrita no detalhe.
    pub corrigindo: Option<String>,
    /// A operação e o porquê do CFOP de cada item do documento aberto no detalhe.
    pub por_que: Option<PorQueDoCfop>,
}

/// A operação fiscal de um documento e de onde veio o CFOP de cada item (a trilha do motor).
#[derive(Debug, Clone)]
pub struct PorQueDoCfop {
    /// O documento.
    pub documento: Id,
    /// A operação ("120 — Devolução de compra"); `None` nos documentos de antes do motor.
    pub operacao: Option<OperacaoNoDocumento>,
    /// O CFOP de cada item e o porquê.
    pub trilha: Vec<LinhaDaTrilha>,
    /// Os itens com o porquê aberto.
    pub abertos: std::collections::HashSet<u32>,
}

impl PorQueDoCfop {
    fn carregar(motor: &Motor, sessao: &Sessao, documento: Id) -> Self {
        Self {
            documento,
            operacao: motor
                .consultar(
                    sessao,
                    "fiscal.operacao_do_documento.v1",
                    &OperacaoDoDocumento { documento },
                )
                .unwrap_or_default(),
            trilha: motor
                .consultar(
                    sessao,
                    "fiscal.trilha_do_documento.v1",
                    &TrilhaDoDocumento { documento },
                )
                .unwrap_or_default(),
            abertos: std::collections::HashSet::new(),
        }
    }

    /// A operação e, item a item, o CFOP com "Ver por quê".
    fn mostrar(&mut self, ui: &mut egui::Ui) {
        if self.operacao.is_none() && self.trilha.is_empty() {
            return;
        }
        ui.add(Rotulo::sobrelinha("Operação e CFOP"));
        if let Some(op) = &self.operacao {
            ui.add(Rotulo::campo(format!("Operação fiscal: {}", op.rotulo())));
        }
        for linha in &self.trilha {
            let aberto = self.abertos.contains(&linha.item);
            ui.horizontal(|ui| {
                ui.add(Rotulo::campo(format!(
                    "Item {}: CFOP {}",
                    linha.item, linha.cfop
                )));
                if ui
                    .add(Botao::fantasma(if aberto { "Esconder" } else { "Ver por quê" }).pequeno())
                    .clicked()
                {
                    if aberto {
                        self.abertos.remove(&linha.item);
                    } else {
                        self.abertos.insert(linha.item);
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
        ui.add_space(Espaco::E8);
    }
}

/// Pede a carta de correção da NF-e e dispara a transmissão.
///
/// # Errors
/// O erro do comando (texto curto, nota não autorizada, carta já na fila, as 20 usadas).
pub fn corrigir(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoNotas,
    documento: Id,
    texto: &str,
) -> Result<CartaDeCorrecao, String> {
    let carta: CartaDeCorrecao = motor
        .executar(
            sessao,
            "fiscal.emitir_carta_de_correcao.v1",
            &EmitirCartaDeCorrecao {
                documento,
                texto: texto.to_owned(),
            },
        )
        .map_err(|e| e.mensagem)?;
    estado.corrigindo = None;
    fiscal_fundo::disparar(ctx, motor, sessao);
    estado.carregar(motor, sessao);
    Ok(carta)
}

/// O que a carta de correção pode e não pode corrigir (Ajuste SINIEF 01/07).
const SOBRE_A_CARTA: &str = "A carta de correção corrige dados cadastrais, endereço, descrição \
    e informações complementares. Não corrige valores, quantidades, impostos, o CNPJ/CPF de quem \
    emite ou recebe nem as datas — para isso, cancele a nota e emita outra. Cada carta substitui a \
    anterior: escreva todas as correções.";

/// Pede o cancelamento (autorizada) ou a inutilização (rejeitada) do documento e dispara a
/// transmissão.
///
/// # Errors
/// O erro do comando (justificativa curta, estado errado, pedido repetido).
pub fn pedir(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoNotas,
    documento: Id,
    pedido: PedidoDocumento,
    justificativa: &str,
) -> Result<DocumentoResumo, String> {
    let justificativa = justificativa.trim().to_owned();
    let r: Result<DocumentoResumo, _> = match pedido {
        PedidoDocumento::Cancelar => motor.executar(
            sessao,
            "fiscal.cancelar_nfce.v1",
            &CancelarNfce {
                documento,
                justificativa,
            },
        ),
        PedidoDocumento::Inutilizar => motor.executar(
            sessao,
            "fiscal.inutilizar_numero.v1",
            &InutilizarNumero {
                documento,
                justificativa,
            },
        ),
        PedidoDocumento::CancelarPorSubstituicao => {
            return Err("O cancelamento por substituição a fila pede sozinha".to_owned());
        }
    };
    let d = r.map_err(|e| e.mensagem)?;
    estado.pedindo = None;
    fiscal_fundo::disparar(ctx, motor, sessao);
    estado.carregar(motor, sessao);
    Ok(d)
}

impl EstadoNotas {
    /// Carrega a lista e o resumo.
    pub fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        self.geracao_vista = fiscal_fundo::geracao();
        match motor.consultar(
            sessao,
            "fiscal.documentos.v1",
            &DocumentosFiscais { estado: None },
        ) {
            Ok(d) => {
                self.documentos = d;
                self.erro = None;
            }
            Err(e) => {
                self.documentos.clear();
                self.erro = Some(e.mensagem);
            }
        }
        self.resumo = motor
            .consultar(sessao, "fiscal.resumo_da_fila.v1", &ResumoDaFilaFiscal)
            .ok();
        self.nfses = motor
            .consultar(
                sessao,
                "fiscal.nfses_emitidas.v1",
                &mod_fiscal::nfse::NfsesEmitidas { limite: 2000 },
            )
            .unwrap_or_default();
        self.cartas = None;
        if let Some(d) = &self.detalhe {
            let id = d.resumo.id;
            self.detalhe = motor
                .consultar(
                    sessao,
                    "fiscal.documento.v1",
                    &DocumentoFiscal { documento: id },
                )
                .ok();
        }
    }

    /// Abre um documento no detalhe (vindo de outra tela): todas as notas, o documento aberto.
    pub fn abrir_documento(&mut self, motor: &Motor, sessao: &Sessao, documento: Id) {
        self.tipo = TipoDeNota::Mercadoria;
        self.filtro = Filtro::Todas;
        self.carregar(motor, sessao);
        self.detalhe = motor
            .consultar(
                sessao,
                "fiscal.documento.v1",
                &DocumentoFiscal { documento },
            )
            .ok();
    }

    fn visiveis(&self) -> Vec<&DocumentoResumo> {
        let busca = termo_de_busca(&self.busca);
        let mut lista: Vec<&DocumentoResumo> = self
            .documentos
            .iter()
            .filter(|d| busca.is_empty() || texto_de_busca(d).contains(&busca))
            .filter(|d| match self.filtro {
                Filtro::Atencao => matches!(
                    d.estado,
                    EstadoDocumento::Pendente
                        | EstadoDocumento::Incerta
                        | EstadoDocumento::Contingencia
                        | EstadoDocumento::Rejeitada
                ),
                Filtro::Autorizadas => d.estado == EstadoDocumento::Autorizada,
                Filtro::Todas => true,
            })
            .collect();
        // Ordena a cada quadro, e não a lista guardada: a fila recarrega os documentos a cada
        // transmissão e desfaria a ordem escolhida.
        if let Some((coluna, direcao)) = self.ordenacao.atual() {
            ordenar_notas(&mut lista, coluna, direcao);
        }
        lista
    }
}

/// A busca como se compara: sem acento, em minúsculas e sem espaços nas pontas.
pub(crate) fn termo_de_busca(busca: &str) -> String {
    cardeal_kernel::texto::sem_acentos(busca.trim()).to_lowercase()
}

/// Onde a busca procura numa nota: modelo, série e número ("NFC-e 1-23"), a chave, o total
/// ("R$ 12,50") e o motivo da SEFAZ.
fn texto_de_busca(d: &DocumentoResumo) -> String {
    termo_de_busca(&format!(
        "{} {}-{} {} {} {}",
        nome_do_modelo(d.modelo),
        d.serie,
        d.numero,
        d.chave.as_deref().unwrap_or_default(),
        d.total,
        d.motivo.as_deref().unwrap_or_default(),
    ))
}

/// Ordena as notas pela coluna clicada no cabeçalho (Nº, Data, Total, Situação). As outras
/// colunas (o detalhe, as ações) não mudam a ordem.
fn ordenar_notas(lista: &mut [&DocumentoResumo], coluna: usize, direcao: Direcao) {
    lista.sort_by(|a, b| {
        let ordem = match coluna {
            0 => (nome_do_modelo(a.modelo), a.serie, a.numero).cmp(&(
                nome_do_modelo(b.modelo),
                b.serie,
                b.numero,
            )),
            1 => a.criado_em.cmp(&b.criado_em),
            2 => a.total.cmp(&b.total),
            3 => a.estado.rotulo().cmp(b.estado.rotulo()),
            _ => std::cmp::Ordering::Equal,
        };
        match direcao {
            Direcao::Ascendente => ordem,
            Direcao::Descendente => ordem.reverse(),
        }
    });
}

/// Reenvia uma nota rejeitada e dispara a transmissão.
///
/// # Errors
/// O erro do comando.
pub fn reenviar(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoNotas,
    documento: Id,
) -> Result<DocumentoResumo, String> {
    let d: DocumentoResumo = motor
        .executar(
            sessao,
            "fiscal.reenviar_documento.v1",
            &ReenviarDocumento { documento },
        )
        .map_err(|e| e.mensagem)?;
    if d.estado == EstadoDocumento::Pendente {
        fiscal_fundo::disparar(ctx, motor, sessao);
    }
    estado.carregar(motor, sessao);
    Ok(d)
}

/// "NFC-e" ou "NF-e".
const fn nome_do_modelo(m: mod_fiscal::ModeloFiscal) -> &'static str {
    match m {
        mod_fiscal::ModeloFiscal::Nfce => "NFC-e",
        mod_fiscal::ModeloFiscal::Nfe => "NF-e",
    }
}

/// A etiqueta da situação do documento.
pub(crate) fn etiqueta(d: &DocumentoResumo) -> Etiqueta {
    let rotulo = d.estado.rotulo();
    match d.estado {
        EstadoDocumento::Autorizada => Etiqueta::positiva(rotulo),
        EstadoDocumento::Pendente | EstadoDocumento::Incerta => Etiqueta::info(rotulo),
        EstadoDocumento::Contingencia => Etiqueta::atencao(rotulo),
        EstadoDocumento::Rejeitada | EstadoDocumento::Denegada => Etiqueta::negativa(rotulo),
        EstadoDocumento::Cancelada | EstadoDocumento::Inutilizada => Etiqueta::neutra(rotulo),
    }
}

/// O que a linha da nota diz: a chave da autorizada; o prazo da que está em contingência; o
/// motivo das outras.
fn texto_da_linha(d: &DocumentoResumo) -> String {
    let fechada = matches!(
        d.estado,
        EstadoDocumento::Cancelada | EstadoDocumento::Inutilizada
    );
    if d.substituida_por.is_some() && !fechada {
        return "Ficou sem resposta da SEFAZ e foi substituída por outra NFC-e, em contingência — \
                esta vai ser cancelada por substituição ou inutilizada sozinha."
            .to_owned();
    }
    match (d.estado, d.prazo_da_contingencia()) {
        (EstadoDocumento::Autorizada, _) => d.chave.clone().unwrap_or_default(),
        (EstadoDocumento::Contingencia, Some(prazo)) => format!(
            "Cupom fiscal emitido em contingência — a SEFAZ estava fora. Transmitir até {}.",
            prazo.formatar(cardeal_kernel::Fuso::BRASILIA)
        ),
        _ => d.motivo.clone().unwrap_or_default(),
    }
}

/// A tela.
pub fn mostrar(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoNotas) {
    if estado.geracao_vista != fiscal_fundo::geracao() {
        estado.carregar(motor, sessao);
    }
    LayoutTela::nova("Notas fiscais").mostrar_com_abas(
        ui,
        estado,
        abas,
        |ui, _| {
            if fiscal_fundo::rodando() {
                ui.add(Etiqueta::info("transmitindo…").com_ponto());
            }
        },
        |ui, estado| corpo(ui, motor, sessao, estado),
    );
}

fn abas(ui: &mut egui::Ui, estado: &mut EstadoNotas) {
    if let Some(t) = Abas::nova(&[
        (TipoDeNota::Mercadoria, "NFC-e e NF-e"),
        (TipoDeNota::Servico, "NFS-e (serviços)"),
    ])
    .navegacao()
    .selecionada(estado.tipo)
    .id_salt("notas-tipo")
    .mostrar(ui)
    {
        estado.tipo = t;
    }
}

fn corpo(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoNotas) {
    if let Some(e) = &estado.erro {
        EstadoVazio::novo(Icone::Nota, e.clone()).mostrar(ui);
        return;
    }
    if estado.tipo == TipoDeNota::Servico {
        crate::tela_notas_nfse::corpo(ui, motor, sessao, estado);
        return;
    }
    let r = estado.resumo.clone().unwrap_or_default();
    let tom_se = |n: u32, tom: Tom| if n == 0 { Tom::Neutro } else { tom };
    let mut cartoes = vec![
        CartaoKpi::contagem("Na fila", r.pendentes).tom(tom_se(r.pendentes, Tom::Atencao)),
        CartaoKpi::contagem("Conferindo", r.incertas).tom(tom_se(r.incertas, Tom::Atencao)),
        CartaoKpi::contagem("Rejeitadas", r.rejeitadas).tom(tom_se(r.rejeitadas, Tom::Negativo)),
        CartaoKpi::contagem("Autorizadas hoje", r.autorizadas_hoje)
            .tom(tom_se(r.autorizadas_hoje, Tom::Positivo)),
    ];
    // A contingência só aparece quando há: a SEFAZ esteve fora e o prazo de 24 h corre.
    if r.em_contingencia > 0 {
        let prazo = r.contingencia_desde.map_or_else(String::new, |d| {
            format!(
                "transmitir até {}",
                d.mais_segundos(mod_fiscal::PRAZO_DA_CONTINGENCIA_SEGUNDOS)
                    .formatar(cardeal_kernel::Fuso::BRASILIA)
            )
        });
        cartoes.insert(
            2,
            CartaoKpi::contagem("Em contingência", r.em_contingencia)
                .variacao(prazo)
                .tom(Tom::Atencao),
        );
    }
    FaixaKpi::nova(cartoes).mostrar(ui);
    ui.add_space(Espaco::E12);
    let pode = sessao.concede("fiscal.emitir") && !fiscal_fundo::rodando();
    let mut transmitir = false;
    BarraFiltros::nova(&mut estado.busca)
        .marcador("Buscar por número, chave ou valor")
        .acao(|ui| {
            transmitir = ui
                .add_enabled(pode, Botao::secundario("Transmitir agora").pequeno())
                .clicked();
        })
        .mostrar(ui);
    if transmitir && fiscal_fundo::disparar(ui.ctx(), motor, sessao) {
        notificar(ui.ctx(), Notificacao::info("Transmitindo a fila…"));
    }
    ui.horizontal(|ui| {
        if let Some(f) = Abas::nova(&[
            (Filtro::Atencao, "Precisam de atenção"),
            (Filtro::Autorizadas, "Autorizadas"),
            (Filtro::Todas, "Todas"),
        ])
        .selecionada(estado.filtro)
        .id_salt("notas-filtro")
        .mostrar(ui)
        {
            estado.filtro = f;
        }
        if let Some(Err(m)) = fiscal_fundo::ultimo_resultado() {
            ui.add_space(Espaco::E12);
            ui.add(Rotulo::apoio(format!("Última tentativa: {m}")).cor(ui.cores().negativo));
        }
    });
    ui.add_space(Espaco::E8);
    grade(ui, motor, sessao, estado);
    detalhe(ui, motor, sessao, estado);
}

fn grade(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoNotas) {
    let linhas: Vec<DocumentoResumo> = estado.visiveis().into_iter().cloned().collect();
    let pode_reenviar = sessao.concede("fiscal.emitir");
    let mut reenviar_id = None;
    let mut ver_id = None;
    let resposta = Grade::nova(vec![
        ColunaGrade::nova("Nº").largura(80.0),
        ColunaGrade::nova("Data").largura(110.0),
        ColunaGrade::nova("Total").largura(110.0).numero(),
        // Cabe a situação e a etiqueta "teste" ao lado ("Rejeitada teste" cortava em 120).
        ColunaGrade::nova("Situação").largura(170.0),
        ColunaGrade::nova("Detalhe"),
        ColunaGrade::nova("").largura(180.0),
    ])
    .com_acoes()
    .id_salt("notas-fiscais")
    .ordenacao(estado.ordenacao.atual())
    .vazio(if estado.busca.trim().is_empty() {
        match estado.filtro {
            Filtro::Atencao => "Nenhuma nota precisa de atenção.",
            _ => "Nenhuma nota neste recorte.",
        }
    } else {
        "Nenhuma nota para essa busca."
    })
    .mostrar(ui, linhas.len(), |i, row| {
        let d = &linhas[i];
        row.col(|ui| {
            ui.add(Rotulo::interface(format!(
                "{} {}-{}",
                nome_do_modelo(d.modelo),
                d.serie,
                d.numero
            )));
        });
        row.col(|ui| {
            ui.add(Rotulo::campo(d.criado_em.data(FUSO).formatar()));
        });
        row.col(|ui| {
            ui.add(ValorDinheiro::novo(d.total).neutro());
        });
        row.col(|ui| {
            ui.horizontal(|ui| {
                ui.add(etiqueta(d));
                if let Some(p) = d.pedido {
                    ui.add(Etiqueta::atencao(p.rotulo()));
                }
                if d.anulacao_pendente() {
                    ui.add(Etiqueta::negativa("venda desfeita, cancelamento recusado"));
                } else if d.anulada {
                    ui.add(Etiqueta::neutra("venda desfeita"));
                }
                if d.ambiente == AmbienteFiscal::Homologacao {
                    ui.add(Etiqueta::neutra("teste"));
                }
            });
        });
        row.col(|ui| {
            // Numa linha, terminando em "…": o motivo da SEFAZ quebrava em três linhas numa linha
            // de altura fixa e o fim era cortado. Inteiro sob o ponteiro e em "Detalhes".
            let texto = texto_da_linha(d);
            let _ = ui.add(Rotulo::campo(texto.clone())).on_hover_text(texto);
        });
        row.col(|ui| {
            ui.horizontal(|ui| {
                if d.estado == EstadoDocumento::Rejeitada
                    && pode_reenviar
                    && ui.add(Botao::primario("Reenviar").pequeno()).clicked()
                {
                    reenviar_id = Some(d.id);
                }
                if ui.add(Botao::fantasma("Detalhes").pequeno()).clicked() {
                    ver_id = Some(d.id);
                }
            });
        });
    });
    // A ordem vale a partir do próximo quadro: `visiveis` ordena com ela.
    let _ = estado.ordenacao.clicar(&resposta);
    if let Some(id) = reenviar_id {
        match reenviar(ui.ctx(), motor, sessao, estado, id) {
            Ok(d) if d.estado == EstadoDocumento::Pendente => {
                notificar(ui.ctx(), Notificacao::sucesso("Nota de volta na fila"));
            }
            Ok(d) => notificar(
                ui.ctx(),
                Notificacao::aviso(d.motivo.unwrap_or_else(|| "Ainda falta corrigir".into())),
            ),
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e)),
        }
    }
    if let Some(id) = ver_id {
        estado.detalhe = motor
            .consultar(
                sessao,
                "fiscal.documento.v1",
                &DocumentoFiscal { documento: id },
            )
            .ok();
    }
}

/// O que o pedido de cancelamento diz, com o prazo (30 minutos para a NFC-e).
fn texto_do_cancelamento(prazo: Option<mod_fiscal::PrazoDeCancelamento>) -> String {
    let inicio = prazo.map_or_else(
        || "Cancelar esta NFC-e na SEFAZ.".to_owned(),
        mod_fiscal::PrazoDeCancelamento::aviso,
    );
    format!("{inicio} A venda em si não é desfeita aqui.")
}

fn detalhe(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoNotas) {
    let Some(d) = estado.detalhe.clone() else {
        return;
    };
    let pode_cancelar = sessao.concede("fiscal.cancelar") && d.resumo.pedido.is_none();
    // O prazo de cancelamento corre: avisa, não bloqueia (algumas UFs aceitam fora dele).
    let prazo = d
        .resumo
        .prazo_de_cancelamento(Instante::agora())
        .filter(|_| d.resumo.pedido.is_none() && !d.resumo.anulada);
    if prazo.is_some_and(|p| p.dentro()) {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs(30));
    }
    let nfe = d.resumo.modelo == mod_fiscal::ModeloFiscal::Nfe;
    if nfe && estado.cartas.as_ref().map(|c| c.0) != Some(d.resumo.id) {
        let cartas = motor
            .consultar(
                sessao,
                "fiscal.cartas_de_correcao.v1",
                &CartasDeCorrecao {
                    documento: d.resumo.id,
                },
            )
            .unwrap_or_default();
        estado.cartas = Some((d.resumo.id, cartas));
    }
    if estado.por_que.as_ref().map(|p| p.documento) != Some(d.resumo.id) {
        estado.por_que = Some(PorQueDoCfop::carregar(motor, sessao, d.resumo.id));
    }
    let mut por_que = estado.por_que.take();
    let cartas = estado
        .cartas
        .as_ref()
        .filter(|c| nfe && c.0 == d.resumo.id)
        .map(|c| c.1.clone())
        .unwrap_or_default();
    let pode_corrigir = nfe
        && d.resumo.estado == EstadoDocumento::Autorizada
        && sessao.concede("fiscal.emitir")
        && !cartas.iter().any(|k| k.estado == EstadoCarta::Pendente)
        && cartas
            .iter()
            .filter(|k| k.estado == EstadoCarta::Registrada)
            .count()
            < mod_fiscal::correcao::MAXIMO_DE_CARTAS as usize;
    let mut fechar = false;
    let mut abrir_carta = false;
    let mut enviar_carta = false;
    let mut desistir_carta = false;
    let mut imprimir = None;
    let mut danfe = None;
    let mut abrir_pedido = None;
    let mut confirmar = false;
    let mut desistir = false;
    ui.add_space(Espaco::E12);
    Painel::novo()
        .titulo(format!(
            "{} {}-{}",
            nome_do_modelo(d.resumo.modelo),
            d.resumo.serie,
            d.resumo.numero
        ))
        .mostrar(ui, |ui| {
            ui.columns(3, |c| {
                dado(&mut c[0], "Situação", d.resumo.estado.rotulo());
                dado(&mut c[1], "Total", &d.resumo.total.formatar_com_simbolo());
                dado(
                    &mut c[2],
                    "Ambiente",
                    match d.resumo.ambiente {
                        AmbienteFiscal::Homologacao => "Homologação (teste)",
                        AmbienteFiscal::Producao => "Produção",
                    },
                );
            });
            ui.add_space(Espaco::E8);
            if let Some(chave) = &d.resumo.chave {
                dado(ui, "Chave de acesso", chave);
                ui.add_space(Espaco::E8);
            }
            if let Some(p) = &d.resumo.protocolo {
                dado(ui, "Protocolo", p);
                ui.add_space(Espaco::E8);
            }
            if let Some(p) = prazo {
                ui.add(Rotulo::sobrelinha("Prazo de cancelamento"));
                ui.add(
                    Rotulo::interface(p.curto()).cor(if p.dentro() {
                        ui.cores().texto
                    } else {
                        ui.cores().atencao
                    }),
                );
                ui.add_space(Espaco::E8);
            }
            if let Some(m) = &d.resumo.motivo {
                dado(ui, "Última resposta", m);
                ui.add_space(Espaco::E8);
            }
            if let Some(nota) = &d.nota {
                ui.add(Rotulo::sobrelinha("Itens"));
                for item in &nota.itens {
                    ui.add(Rotulo::campo(format!(
                        "{} × {} — {} (NCM {}, CFOP {})",
                        item.quantidade.formatar(0),
                        item.descricao,
                        item.valor_liquido().formatar_com_simbolo(),
                        item.ncm,
                        item.cfop
                    )));
                }
                if let Some(c) = &nota.consumidor {
                    ui.add_space(Espaco::E4);
                    let doc = match c.documento {
                        cardeal_fiscal::DocumentoConsumidor::Cpf(cpf) => {
                            format!("CPF {}", cpf.mascarado())
                        }
                        cardeal_fiscal::DocumentoConsumidor::Cnpj(cnpj) => {
                            format!("CNPJ {}", cnpj.formatar())
                        }
                    };
                    ui.add(Rotulo::apoio(format!("Consumidor: {doc}")));
                }
                ui.add_space(Espaco::E8);
            }
            if let Some(p) = por_que.as_mut() {
                p.mostrar(ui);
            }
            if let Some(p) = d.resumo.pedido {
                ui.add(Etiqueta::atencao(p.rotulo()).com_ponto());
                ui.add_space(Espaco::E8);
            }
            if !cartas.is_empty() {
                ui.add(Rotulo::sobrelinha("Cartas de correção"));
                for k in &cartas {
                    ui.horizontal(|ui| {
                        ui.add(
                            match k.estado {
                                EstadoCarta::Pendente => Etiqueta::atencao(k.estado.rotulo()),
                                EstadoCarta::Registrada => Etiqueta::positiva(k.estado.rotulo()),
                                EstadoCarta::Recusada => Etiqueta::negativa(k.estado.rotulo()),
                            }
                            .com_ponto(),
                        );
                        ui.add(
                            Rotulo::campo(format!("{}ª — {}", k.sequencia, k.texto)).quebravel(),
                        );
                    });
                    if k.estado != EstadoCarta::Registrada {
                        if let Some(m) = &k.motivo {
                            ui.add(Rotulo::apoio(m.clone()).quebravel());
                        }
                    }
                }
                ui.add_space(Espaco::E8);
            }
            if let Some(texto) = estado.corrigindo.as_mut() {
                Painel::novo().realce(Tom::Info).mostrar(ui, |ui| {
                    ui.add(Rotulo::interface(SOBRE_A_CARTA).quebravel());
                    ui.add_space(Espaco::E8);
                    ui.add(Campo::novo("Correção (15 a 1000 caracteres)", texto).multilinha(4));
                    ui.add_space(Espaco::E8);
                    ui.horizontal(|ui| {
                        enviar_carta = ui
                            .add(Botao::primario("Enviar carta de correção"))
                            .clicked();
                        desistir_carta = ui.add(Botao::fantasma("Desistir")).clicked();
                    });
                });
                ui.add_space(Espaco::E8);
            }
            if let Some((pedido, justificativa)) = estado.pedindo.as_mut() {
                let fora_do_prazo = prazo.is_some_and(|p| !p.dentro());
                let tom = if *pedido == PedidoDocumento::Cancelar && fora_do_prazo {
                    Tom::Negativo
                } else {
                    Tom::Atencao
                };
                Painel::novo().realce(tom).mostrar(ui, |ui| {
                    ui.add(Rotulo::interface(match pedido {
                        PedidoDocumento::Cancelar | PedidoDocumento::CancelarPorSubstituicao => {
                            texto_do_cancelamento(prazo)
                        }
                        PedidoDocumento::Inutilizar => {
                            "Inutilizar o número desta nota, que não vai mais ser enviada — sem isso ele fica como um buraco na série.".to_owned()
                        }
                    }).quebravel());
                    ui.add_space(Espaco::E8);
                    ui.add(
                        Campo::novo("Justificativa (15 a 255 caracteres)", justificativa)
                            .multilinha(2),
                    );
                    ui.add_space(Espaco::E8);
                    ui.horizontal(|ui| {
                        confirmar = ui
                            .add(Botao::destrutivo(match pedido {
                                PedidoDocumento::Cancelar
                                | PedidoDocumento::CancelarPorSubstituicao => "Confirmar cancelamento",
                                PedidoDocumento::Inutilizar => "Confirmar inutilização",
                            }))
                            .clicked();
                        desistir = ui.add(Botao::fantasma("Desistir")).clicked();
                    });
                });
                ui.add_space(Espaco::E8);
            }
            ui.horizontal(|ui| {
                if d.resumo.modelo == mod_fiscal::ModeloFiscal::Nfe
                    && d.resumo.estado == EstadoDocumento::Autorizada
                    && ui.add(Botao::secundario("Imprimir DANFE")).clicked()
                {
                    danfe = Some(d.resumo.id);
                }
                if pode_corrigir
                    && estado.corrigindo.is_none()
                    && ui.add(Botao::secundario("Carta de correção")).clicked()
                {
                    abrir_carta = true;
                }
                if d.resumo.modelo == mod_fiscal::ModeloFiscal::Nfce
                    && matches!(
                        d.resumo.estado,
                        EstadoDocumento::Autorizada | EstadoDocumento::Contingencia
                    )
                    && ui.add(Botao::secundario("Imprimir cupom fiscal")).clicked()
                {
                    imprimir = Some(d.resumo.id);
                }
                if pode_cancelar && estado.pedindo.is_none() {
                    if d.resumo.estado == EstadoDocumento::Autorizada
                        && ui
                            .add(Botao::fantasma(match d.resumo.modelo {
                                mod_fiscal::ModeloFiscal::Nfe => "Cancelar NF-e",
                                mod_fiscal::ModeloFiscal::Nfce => "Cancelar NFC-e",
                            }))
                            .clicked()
                    {
                        abrir_pedido = Some(PedidoDocumento::Cancelar);
                    }
                    if d.resumo.estado == EstadoDocumento::Rejeitada
                        && ui.add(Botao::fantasma("Inutilizar número")).clicked()
                    {
                        abrir_pedido = Some(PedidoDocumento::Inutilizar);
                    }
                }
                fechar = ui.add(Botao::secundario("Fechar")).clicked();
            });
        });
    estado.por_que = por_que;
    if let Some(p) = abrir_pedido {
        estado.pedindo = Some((p, String::new()));
    }
    if abrir_carta {
        // A nova substitui a anterior: começa do texto da última registrada.
        let ultima = cartas
            .iter()
            .find(|k| k.estado == EstadoCarta::Registrada)
            .map(|k| k.texto.clone());
        estado.corrigindo = Some(ultima.unwrap_or_default());
    }
    if desistir_carta {
        estado.corrigindo = None;
    }
    if enviar_carta {
        let texto = estado.corrigindo.clone().unwrap_or_default();
        match corrigir(ui.ctx(), motor, sessao, estado, d.resumo.id, &texto) {
            Ok(_) => notificar(ui.ctx(), Notificacao::sucesso("Carta de correção na fila")),
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e)),
        }
    }
    if desistir {
        estado.pedindo = None;
    }
    if confirmar {
        if let Some((pedido, justificativa)) = estado.pedindo.clone() {
            match pedir(
                ui.ctx(),
                motor,
                sessao,
                estado,
                d.resumo.id,
                pedido,
                &justificativa,
            ) {
                Ok(_) => notificar(
                    ui.ctx(),
                    Notificacao::sucesso(match pedido {
                        PedidoDocumento::Cancelar | PedidoDocumento::CancelarPorSubstituicao => {
                            "Cancelamento na fila"
                        }
                        PedidoDocumento::Inutilizar => "Inutilização na fila",
                    }),
                ),
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e)),
            }
        }
    }
    if fechar {
        estado.detalhe = None;
        estado.pedindo = None;
        estado.corrigindo = None;
    }
    if let Some(id) = danfe {
        match crate::danfe::imprimir(motor, sessao, id) {
            Ok(_) => notificar(ui.ctx(), Notificacao::sucesso("DANFE aberto para imprimir")),
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e)),
        }
    }
    if let Some(id) = imprimir {
        match crate::danfce::imprimir(motor, sessao, id) {
            Ok(saida) => notificar(
                ui.ctx(),
                Notificacao::sucesso(saida.mensagem("Cupom fiscal")),
            ),
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e)),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes_comum::motor_de_teste;

    fn documento(estado: EstadoDocumento, numero: u64) -> DocumentoResumo {
        DocumentoResumo {
            id: Id::novo(),
            modelo: mod_fiscal::ModeloFiscal::Nfce,
            serie: 1,
            numero,
            ambiente: AmbienteFiscal::Homologacao,
            estado,
            total: cardeal_kernel::Dinheiro::reais(50),
            chave: (estado == EstadoDocumento::Autorizada).then(|| "4".repeat(44)),
            protocolo: None,
            codigo: None,
            motivo: (estado == EstadoDocumento::Rejeitada).then(|| "o produto está sem NCM".into()),
            origem: Id::novo(),
            tentativas: 0,
            criado_em: cardeal_kernel::Instante::agora(),
            autorizado_em: None,
            pedido: None,
            anulada: false,
            contingencia_em: None,
            substitui: None,
            substituida_por: None,
        }
    }

    #[test]
    fn busca_acha_por_numero_valor_e_motivo_sem_acento() {
        let mut estado = EstadoNotas {
            filtro: Filtro::Todas,
            documentos: vec![
                documento(EstadoDocumento::Autorizada, 23),
                documento(EstadoDocumento::Rejeitada, 24),
            ],
            ..EstadoNotas::default()
        };
        let numeros = |e: &EstadoNotas| e.visiveis().iter().map(|d| d.numero).collect::<Vec<_>>();
        estado.busca = "1-23".into();
        assert_eq!(numeros(&estado), [23]);
        estado.busca = "50,00".into();
        assert_eq!(numeros(&estado), [23, 24]);
        // "NCM" do motivo da rejeitada, digitado sem acento e em minúsculas.
        estado.busca = "  produto esta sem ncm ".into();
        assert_eq!(numeros(&estado), [24]);
        estado.busca = "4444".into();
        assert_eq!(numeros(&estado), [23], "pela chave da autorizada");
    }

    #[test]
    fn ordena_pelo_cabecalho_e_a_ordem_sobrevive_a_recarga() {
        let mut estado = EstadoNotas {
            filtro: Filtro::Todas,
            documentos: vec![
                documento(EstadoDocumento::Autorizada, 7),
                documento(EstadoDocumento::Autorizada, 30),
                documento(EstadoDocumento::Autorizada, 12),
            ],
            ..EstadoNotas::default()
        };
        let clique = cardeal_ui::organisms::RespostaGrade {
            linha_clicada: None,
            coluna_clicada: Some(0),
        };
        let numeros = |e: &EstadoNotas| e.visiveis().iter().map(|d| d.numero).collect::<Vec<_>>();
        let _ = estado.ordenacao.clicar(&clique);
        let crescente = numeros(&estado);
        let _ = estado.ordenacao.clicar(&clique);
        let decrescente = numeros(&estado);
        assert_eq!(crescente, [7, 12, 30]);
        assert_eq!(decrescente, [30, 12, 7]);
        // A fila recarrega a lista na ordem dela; a tela continua mostrando a escolhida.
        estado.documentos.reverse();
        assert_eq!(numeros(&estado), [30, 12, 7]);
    }

    fn desenhar(motor: &Motor, sessao: &Sessao, estado: &mut EstadoNotas) {
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    mostrar(ui, motor, sessao, estado);
                });
            });
        }
    }

    #[test]
    fn a_contingencia_pede_atencao_mostra_o_prazo_e_o_indicador() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let mut estado = EstadoNotas::default();
        estado.carregar(m, s);
        let desde = cardeal_kernel::Instante::de_micros(1_793_030_400_000_000);
        let mut d = documento(EstadoDocumento::Contingencia, 4);
        d.contingencia_em = Some(desde);
        assert_eq!(
            texto_da_linha(&d),
            "Cupom fiscal emitido em contingência — a SEFAZ estava fora. Transmitir até \
             27/10/2026 13:00."
        );
        let mut substituida = documento(EstadoDocumento::Incerta, 3);
        substituida.substituida_por = Some(Id::novo());
        assert!(texto_da_linha(&substituida).contains("foi substituída por outra NFC-e"));
        estado.documentos = vec![d, documento(EstadoDocumento::Autorizada, 5)];
        assert_eq!(estado.visiveis().len(), 1, "a contingência pede atenção");
        estado.resumo = Some(ResumoFiscal {
            em_contingencia: 1,
            contingencia_desde: Some(desde),
            ..ResumoFiscal::default()
        });
        estado.geracao_vista = fiscal_fundo::geracao();
        desenhar(m, s, &mut estado);
        assert_eq!(estado.resumo.map(|r| r.em_contingencia), Some(1));
    }

    #[test]
    fn lista_filtra_e_desenha() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let mut estado = EstadoNotas::default();
        estado.carregar(m, s);
        assert!(estado.documentos.is_empty());
        assert_eq!(estado.resumo.as_ref().map(|r| r.pendentes), Some(0));
        desenhar(m, s, &mut estado);

        // Com documentos (como a fila os devolve), o filtro padrão mostra o que pede atenção.
        estado.documentos = vec![
            documento(EstadoDocumento::Autorizada, 1),
            documento(EstadoDocumento::Rejeitada, 2),
            documento(EstadoDocumento::Pendente, 3),
        ];
        let numeros = |e: &EstadoNotas| e.visiveis().iter().map(|d| d.numero).collect::<Vec<_>>();
        assert_eq!(numeros(&estado), vec![2, 3]);
        estado.filtro = Filtro::Autorizadas;
        assert_eq!(numeros(&estado), vec![1]);
        estado.filtro = Filtro::Todas;
        estado.geracao_vista = fiscal_fundo::geracao();
        let (rejeitada, documentos) = (estado.documentos[1].clone(), estado.documentos.clone());
        estado.detalhe = Some(DetalheDocumento {
            resumo: rejeitada,
            nota: None,
            nfe: None,
            xml: None,
            xml_assinado: None,
        });
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                corpo(ui, m, s, &mut estado);
            });
        });
        assert_eq!(estado.documentos, documentos);

        // Reenviar um documento que não existe dá erro, sem quebrar a tela.
        assert!(reenviar(&ctx, m, s, &mut estado, Id::novo()).is_err());
    }

    #[test]
    fn detalhe_com_cancelamento_aberto_e_pedido_invalido() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let mut estado = EstadoNotas::default();
        estado.carregar(m, s);
        // Autorizada há 45 minutos: passou o prazo da NFC-e — o pedido avisa, não bloqueia.
        let mut resumo = documento(EstadoDocumento::Autorizada, 9);
        resumo.autorizado_em = Some(Instante::agora().mais_segundos(-45 * 60));
        let prazo = resumo.prazo_de_cancelamento(Instante::agora());
        assert!(prazo.is_some_and(|p| !p.dentro()));
        let texto = texto_do_cancelamento(prazo);
        assert!(texto.contains("passou o prazo de 30 min"), "{texto}");
        assert!(texto.ends_with("A venda em si não é desfeita aqui."));
        assert_eq!(
            texto_do_cancelamento(None),
            "Cancelar esta NFC-e na SEFAZ. A venda em si não é desfeita aqui."
        );
        estado.detalhe = Some(DetalheDocumento {
            resumo,
            nota: None,
            nfe: None,
            xml: None,
            xml_assinado: None,
        });
        estado.pedindo = Some((
            PedidoDocumento::Cancelar,
            "Cliente desistiu da compra".into(),
        ));
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    detalhe(ui, m, s, &mut estado);
                });
            });
        }
        // A NFC-e não tem carta de correção (o documento nem existe: o erro volta, o formulário
        // fica aberto).
        estado.corrigindo = Some("Corrige o bairro do destinatário para Centro".into());
        let id = estado.detalhe.as_ref().unwrap().resumo.id;
        assert!(corrigir(&ctx, m, s, &mut estado, id, "Corrige o bairro para Centro").is_err());
        assert!(estado.corrigindo.is_some());
        // O documento não existe na base: o pedido volta com erro e o formulário fica aberto.
        let id = estado.detalhe.as_ref().unwrap().resumo.id;
        assert!(pedir(
            &ctx,
            m,
            s,
            &mut estado,
            id,
            PedidoDocumento::Cancelar,
            "Cliente desistiu da compra"
        )
        .is_err());
        assert!(estado.pedindo.is_some());
    }
}
