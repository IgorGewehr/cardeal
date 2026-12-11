//! Camada 3 (organisms) — `LayoutTela`: o esqueleto de toda tela de módulo.
//!
//! `docs/12-ui-ux.md` §2 (densidade honesta) e §7. Resolve as três queixas de layout de uma
//! vez:
//!
//! - **cabeçalho fixo** com título + ações (não rola com o conteúdo);
//! - **corpo rolável** (`ScrollArea`) — conteúdo maior que a janela nunca é cortado;
//! - **painel de detalhe responsivo**: lado a lado com a lista acima de ~900px de largura,
//!   empilhado abaixo disso (janela estreita, PDV em tela pequena).
//!
//! As seções recebem um `&mut T` (o estado da tela) em vez de capturá-lo — assim o mesmo
//! estado mutável pode alimentar cabeçalho, lista e detalhe sem o borrow-checker reclamar de
//! acesso duplo.

use egui::{Context, ScrollArea, Ui};

use crate::atoms::Botao;

use crate::tokens::{Espaco, TemaUi};

/// Largura da janela abaixo da qual lista e detalhe se empilham em vez de ficar lado a lado.
const LIMIAR_COLUNAS: f32 = 900.0;

const ID_RELATORIOS_LIGADOS: &str = "lunno-relatorios-ligados";
const ID_RELATORIOS_PEDIDO: &str = "lunno-relatorios-pedido";

/// Liga (ou desliga) o botão **Relatórios** no cabeçalho de toda tela que usa o [`LayoutTela`]:
/// o app decide por área se há relatórios, e a tela não precisa saber. O clique vira um pedido
/// que o app lê com [`pedido_de_relatorios`].
pub fn habilitar_relatorios(ctx: &Context, ligado: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(ID_RELATORIOS_LIGADOS), ligado));
}

/// `true` uma vez por clique no botão **Relatórios** do cabeçalho (e zera o pedido).
#[must_use]
pub fn pedido_de_relatorios(ctx: &Context) -> bool {
    ctx.data_mut(|d| {
        let id = egui::Id::new(ID_RELATORIOS_PEDIDO);
        let pedido = d.get_temp::<bool>(id).unwrap_or(false);
        d.insert_temp(id, false);
        pedido
    })
}

const ID_CONSULTOR_LIGADO: &str = "lunno-consultor-ligado";
const ID_CONSULTOR_PEDIDO: &str = "lunno-consultor-pedido";

/// Liga (ou desliga) o botão **Consultor** (IA) no cabeçalho das telas.
pub fn habilitar_consultor(ctx: &Context, ligado: bool) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(ID_CONSULTOR_LIGADO), ligado));
}

/// `true` uma vez por clique no botão **Consultor** do cabeçalho (e zera o pedido).
#[must_use]
pub fn pedido_de_consultor(ctx: &Context) -> bool {
    ctx.data_mut(|d| {
        let id = egui::Id::new(ID_CONSULTOR_PEDIDO);
        let pedido = d.get_temp::<bool>(id).unwrap_or(false);
        d.insert_temp(id, false);
        pedido
    })
}

/// Pede a abertura do Consultor (o mesmo que o botão do cabeçalho), de dentro de uma tela.
pub fn pedir_consultor(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(ID_CONSULTOR_PEDIDO), true));
}

fn botao_consultor(ui: &mut Ui) {
    let ligado = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::new(ID_CONSULTOR_LIGADO)))
        .unwrap_or(false);
    if ligado
        && ui
            .add(Botao::secundario("Consultor").pequeno())
            .on_hover_text("Uma leitura do seu mês em português simples, com o que fazer primeiro")
            .clicked()
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(ID_CONSULTOR_PEDIDO), true));
    }
}

fn botao_relatorios(ui: &mut Ui) {
    botao_consultor(ui);
    let ligado = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::new(ID_RELATORIOS_LIGADOS)))
        .unwrap_or(false);
    if ligado
        && ui
            .add(Botao::secundario("Relatórios").pequeno())
            .on_hover_text("Relatórios desta área, com período e classe, em PDF ou Excel")
            .clicked()
    {
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(ID_RELATORIOS_PEDIDO), true));
    }
}

/// O esqueleto de uma tela: cabeçalho + corpo rolável, com ou sem painel de detalhe.
#[must_use]
pub struct LayoutTela {
    titulo: String,
    fracao_lista: f32,
}

impl LayoutTela {
    /// Uma tela com o título dado.
    pub fn nova(titulo: impl Into<String>) -> Self {
        Self {
            titulo: titulo.into(),
            fracao_lista: 0.58,
        }
    }

    /// Ajusta a fração da largura dada à lista quando há painel de detalhe (padrão 0.58).
    pub const fn fracao_lista(mut self, f: f32) -> Self {
        self.fracao_lista = f;
        self
    }

    /// Tela simples: cabeçalho + um corpo rolável.
    pub fn mostrar<T>(
        self,
        ui: &mut Ui,
        estado: &mut T,
        acoes: impl FnOnce(&mut Ui, &mut T),
        corpo: impl FnOnce(&mut Ui, &mut T),
    ) {
        let largura = ui.available_width();
        cabecalho(ui, &self.titulo, |ui| {
            acoes(ui, &mut *estado);
            botao_relatorios(ui);
        });
        corpo_rolavel(ui, largura, |ui| corpo(ui, &mut *estado));
    }

    /// Tela com abas de primeiro nível: as abas (`Abas::navegacao`) ficam à esquerda **na mesma
    /// linha** das ações, e o fio sob elas corre a largura toda. Antes a linha das ações vinha
    /// sozinha, com a esquerda vazia, e as abas numa segunda linha: duas faixas para o que cabe
    /// numa.
    pub fn mostrar_com_abas<T>(
        self,
        ui: &mut Ui,
        estado: &mut T,
        abas: impl FnOnce(&mut Ui, &mut T),
        acoes: impl FnOnce(&mut Ui, &mut T),
        corpo: impl FnOnce(&mut Ui, &mut T),
    ) {
        Self::cabecalho_com_abas(ui, estado, None, abas, acoes, corpo);
    }

    /// Como [`Self::mostrar_com_abas`], com uma **chave** antes das abas (o "Contas: Da empresa
    /// | Pessoais" do Financeiro). Na linha única ela abre o cabeçalho; quando as abas não cabem
    /// ao lado das ações e descem, a chave fica na linha das ações, à esquerda — antes essa
    /// linha ia com a esquerda vazia e a chave descia junto, espremendo as abas.
    pub fn mostrar_com_chave_e_abas<T>(
        self,
        ui: &mut Ui,
        estado: &mut T,
        chave: impl FnOnce(&mut Ui, &mut T),
        abas: impl FnOnce(&mut Ui, &mut T),
        acoes: impl FnOnce(&mut Ui, &mut T),
        corpo: impl FnOnce(&mut Ui, &mut T),
    ) {
        let mut chave = Some(chave);
        let mut desenhar_chave = |ui: &mut Ui, estado: &mut T| {
            if let Some(c) = chave.take() {
                c(ui, estado);
            }
        };
        Self::cabecalho_com_abas(ui, estado, Some(&mut desenhar_chave), abas, acoes, corpo);
    }

    fn cabecalho_com_abas<T>(
        ui: &mut Ui,
        estado: &mut T,
        mut chave: Option<DesenharChave<'_, T>>,
        abas: impl FnOnce(&mut Ui, &mut T),
        acoes: impl FnOnce(&mut Ui, &mut T),
        corpo: impl FnOnce(&mut Ui, &mut T),
    ) {
        let cores = ui.cores();
        let largura = ui.available_width();
        let esquerda = ui.cursor().left();
        let altura_linha = Espaco::E48 + Espaco::E8;
        // Abas que não cabem ao lado das ações (janela estreita, muitas abas) quebravam em várias
        // linhas espremidas à esquerda. Nesse caso elas descem para uma linha só delas, até a
        // janela voltar a ficar mais larga do que quando quebraram.
        let id_empilhar = ui.id().with("layout_tela_abas_empilhadas");
        let empilhar = ui
            .data(|d| d.get_temp::<f32>(id_empilhar))
            .is_some_and(|quebrou_em| largura <= quebrou_em + 1.0);
        if empilhar {
            ui.allocate_ui_with_layout(
                egui::vec2(largura, altura_linha),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    acoes(ui, &mut *estado);
                    botao_relatorios(ui);
                    if let Some(c) = chave.as_mut() {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            c(ui, &mut *estado);
                        });
                    }
                },
            );
            ui.allocate_ui_with_layout(
                egui::vec2(largura, 0.0),
                egui::Layout::left_to_right(egui::Align::Max),
                |ui| abas(ui, &mut *estado),
            );
        } else {
            ui.data_mut(|d| d.remove::<f32>(id_empilhar));
            let mut base_abas = None;
            let linha = ui
                .allocate_ui_with_layout(
                    // Mais alta que os botões: eles ficam centrados com folga sobre o fio, e as
                    // abas assentam no fio.
                    egui::vec2(largura, altura_linha),
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        acoes(ui, &mut *estado);
                        botao_relatorios(ui);
                        ui.add_space(Espaco::E24);
                        let filho =
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Max), |ui| {
                                if let Some(c) = chave.as_mut() {
                                    c(ui, &mut *estado);
                                    ui.add_space(Espaco::E24);
                                }
                                abas(ui, &mut *estado);
                            });
                        base_abas = Some(filho.response.rect);
                    },
                )
                .response
                .rect;
            if base_abas.is_some_and(|r| r.height() > altura_linha + 1.0) {
                ui.data_mut(|d| d.insert_temp(id_empilhar, largura));
                ui.ctx().request_repaint();
            }
            // O fio das abas continua até a borda direita, sob as ações.
            let y = base_abas
                .map_or(linha.bottom(), |r| r.bottom())
                .max(linha.top());
            ui.painter().hline(
                esquerda..=esquerda + largura,
                y - 0.5,
                egui::Stroke::new(1.0_f32, cores.borda),
            );
        }
        ui.add_space(Espaco::E16);
        corpo_rolavel(ui, largura, |ui| corpo(ui, &mut *estado));
    }

    /// Tela mestre-detalhe responsiva.
    pub fn mostrar_com_detalhe<T>(
        self,
        ui: &mut Ui,
        estado: &mut T,
        acoes: impl FnOnce(&mut Ui, &mut T),
        lista: impl FnOnce(&mut Ui, &mut T),
        detalhe: impl FnOnce(&mut Ui, &mut T),
    ) {
        let cores = ui.cores();
        cabecalho(ui, &self.titulo, |ui| {
            acoes(ui, &mut *estado);
            botao_relatorios(ui);
        });

        let largura = ui.available_width();
        if largura >= LIMIAR_COLUNAS {
            let largura_lista = (largura * self.fracao_lista).max(320.0);
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(largura_lista, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(largura_lista);
                        ScrollArea::vertical()
                            .id_salt("lista")
                            .auto_shrink([false, false])
                            .show(ui, |ui| lista(ui, &mut *estado));
                    },
                );
                ui.add_space(Espaco::E16);
                // Do corpo para baixo: não corta o cabeçalho, que é da tela inteira.
                ui.painter().vline(
                    ui.cursor().left(),
                    ui.cursor().top()..=ui.clip_rect().bottom(),
                    egui::Stroke::new(1.0_f32, cores.borda),
                );
                ui.add_space(Espaco::E16);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width().max(0.0));
                    ScrollArea::vertical()
                        .id_salt("detalhe")
                        .auto_shrink([false, false])
                        .show(ui, |ui| detalhe(ui, &mut *estado));
                });
            });
        } else {
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(ui.available_width().max(0.0));
                    lista(ui, &mut *estado);
                    ui.add_space(Espaco::E24);
                    ui.separator();
                    ui.add_space(Espaco::E16);
                    detalhe(ui, &mut *estado);
                });
        }
    }
}

/// Quanto a área de rolagem passa da largura do conteúdo, para dentro da margem direita da
/// tela: é onde corre a barra de rolagem (flutuante, 4 px + respiro).
/// A chave ("Contas: Da empresa · Pessoais") desenhada antes das abas.
type DesenharChave<'a, T> = &'a mut dyn FnMut(&mut Ui, &mut T);

const CALHA_DA_ROLAGEM: f32 = Espaco::E12;

/// O corpo rolável: o conteúdo na largura medida antes do cabeçalho (a mesma do fio das abas e
/// das ações) e a barra de rolagem na calha da margem direita — antes ela corria **por cima**
/// da borda dos cartões e do botão da ponta, e um filho um pouco largo demais empurrava o corpo
/// inteiro para dentro da margem.
fn corpo_rolavel(ui: &mut Ui, largura: f32, corpo: impl FnOnce(&mut Ui)) {
    let altura = ui.available_height().max(0.0);
    let largura = largura.max(0.0);
    ui.allocate_ui_with_layout(
        egui::vec2(largura + CALHA_DA_ROLAGEM, altura),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_max_width(largura + CALHA_DA_ROLAGEM);
            ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(largura);
                    ui.set_max_width(largura);
                    corpo(ui);
                });
        },
    );
}

/// `_titulo`: a sidebar já indica a seção ativa e a barra de título da janela mostra
/// o nome do app — repetir o nome da tela aqui só comia espaço vertical sem dizer nada de novo
/// (pedido explícito do usuário). O parâmetro fica para uso futuro (título de janela por
/// aba, telemetria) — cada tela continua passando `LayoutTela::nova("Financeiro")` etc., só
/// não aparece mais desenhado.
///
/// Tela sem ações no cabeçalho (ex.: Notas fiscais): nada de faixa vazia com uma linha embaixo
/// — o conteúdo começa no topo. As ações rodam num filho que não ocupa espaço; o quadro em que
/// elas aparecem (ou somem) troca o modo e repinta.
fn cabecalho(ui: &mut Ui, _titulo: &str, acoes: impl FnOnce(&mut Ui)) {
    let cores = ui.cores();
    let id_vazio = ui.id().with("cabecalho_vazio");
    let vazio_antes = ui.data(|d| d.get_temp::<bool>(id_vazio)).unwrap_or(false);
    if vazio_antes {
        let mut filho = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(ui.available_rect_before_wrap())
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        acoes(&mut filho);
        if filho.min_rect().width() >= 1.0 {
            ui.data_mut(|d| d.insert_temp(id_vazio, false));
            ui.ctx().request_repaint();
        }
        return;
    }
    let dentro = ui
        .horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), acoes)
                .response
                .rect
                .width()
        })
        .inner;
    if dentro < 1.0 {
        ui.data_mut(|d| d.insert_temp(id_vazio, true));
        ui.ctx().request_repaint();
    }
    ui.add_space(Espaco::E8);
    let linha = ui.available_rect_before_wrap();
    ui.painter().hline(
        linha.x_range(),
        linha.top(),
        egui::Stroke::new(1.0_f32, cores.borda),
    );
    ui.add_space(Espaco::E16);
}

/// Como o `ui.columns` do egui, mas cada coluna com a sua fração da largura (`pesos`
/// relativos: `[3.0, 1.0]` = três quartos e um quarto). Para linhas de campos de tamanhos
/// diferentes — a descrição de um item larga, a quantidade estreita — em vez de cinco colunas
/// iguais em que a descrição não cabe e o "Qtd" sobra.
pub fn colunas_com_pesos<R>(
    ui: &mut Ui,
    pesos: &[f32],
    conteudo: impl FnOnce(&mut [Ui]) -> R,
) -> R {
    let n = pesos.len().max(1);
    let espaco = ui.spacing().item_spacing.x;
    #[allow(clippy::cast_precision_loss)]
    let util = (ui.available_width() - espaco * (n - 1) as f32).max(0.0);
    let soma: f32 = pesos.iter().copied().sum::<f32>().max(f32::EPSILON);
    let topo = ui.cursor().min;
    let altura = ui.available_height();
    let mut x = topo.x;
    let mut colunas: Vec<Ui> = pesos
        .iter()
        .map(|p| {
            let largura = util * p / soma;
            let rect =
                egui::Rect::from_min_size(egui::pos2(x, topo.y), egui::vec2(largura, altura));
            x += largura + espaco;
            let mut filho = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(egui::Layout::top_down_justified(egui::Align::Min)),
            );
            filho.set_width(largura);
            filho
        })
        .collect();
    let r = conteudo(&mut colunas);
    let fundo = colunas
        .iter()
        .map(|c| c.min_rect().bottom())
        .fold(topo.y, f32::max);
    let direita = colunas
        .iter()
        .map(|c| c.max_rect().right())
        .fold(topo.x, f32::max);
    ui.advance_cursor_after_rect(egui::Rect::from_min_max(topo, egui::pos2(direita, fundo)));
    r
}
