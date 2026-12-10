//! Camada 3 (organisms) — `Grade`. `docs/12-ui-ux.md` §7: tabela virtualizada, cabeçalho
//! em `superficie_2`, **linha inteira** selecionável (não uma coluna só) e realçada no
//! hover — a peça de toda tela de listagem (contas a receber/pagar, produtos, ordens,
//! notas).
//!
//! Construída sobre `egui_extras::TableBuilder` (virtualização já resolvida lá) com a
//! aparência do design system por cima.
//!
//! O cabeçalho tem fundo próprio e linha divisória, as linhas são separadas por um fio, a grade
//! tem moldura com cantos arredondados, e número/dinheiro alinham à direita
//! (`ColunaGrade::numero`).
//!
//! **Larguras.** A grade reparte a largura ela mesma, a cada quadro ([`distribuir`]), e passa
//! ao `egui_extras` larguras exatas:
//!
//! - sobrando espaço, a coluna flexível (sem largura fixa, ou a de texto mais larga —
//!   [`coluna_que_absorve`]) fica com a sobra: a grade ocupa a largura do cartão num monitor
//!   grande;
//! - faltando, a flexível desce até o mínimo dela e as fixas encolhem na mesma proporção, até
//!   [`PISO_FIXAS`] da largura pedida; abaixo disso a grade rola na horizontal. Nenhuma coluna
//!   some cortada pela moldura (era assim que o Total do PDV sumia numa tela de 1280).
//!
//! Por isso as colunas não se redimensionam à mão: o `egui_extras` 0.29 guarda a largura de
//! coluna redimensionável do quadro anterior, e a "sobra" ficava congelada na largura do
//! primeiro quadro. E cada célula desenha num filho que não ocupa espaço nela
//! ([`celula_livre`]): a tabela nunca deixa uma coluna menor do que o conteúdo usou no quadro
//! anterior, e um texto cortado em "…" ou um número alinhado à direita usa a largura toda — a
//! coluna nunca mais encolheria.

use egui::{CursorIcon, Response, Rounding, Sense, Stroke, Ui};
use egui_extras::{Column, TableBuilder};

use crate::atoms::Rotulo;
use crate::tokens::{ativar, AlturaLinha, Espaco, Mov, Papel, Raio, TemaUi};

/// Altura do cabeçalho da grade — acompanha a escala tipográfica (o `RotuloCampo`).
const ALTURA_CABECALHO: f32 = 40.0;

/// Quantas linhas de esqueleto a grade mostra enquanto carrega.
const LINHAS_ESQUELETO: usize = 6;

/// Largura mínima de uma coluna sem largura fixa, para que ela nunca colapse a ponto de
/// truncar o próprio cabeçalho numa janela estreita.
const LARGURA_MINIMA_FLEXIVEL: f32 = 140.0;

/// Até quanto da largura pedida uma coluna fixa encolhe quando falta espaço, antes de a grade
/// passar a rolar na horizontal. 75%: um "R$ 1.234,56" ainda cabe na coluna de Total.
const PISO_FIXAS: f32 = 0.75;

/// Alinhamento horizontal do conteúdo de uma coluna. `docs/12-ui-ux.md` §7: números e
/// dinheiro alinham à direita para escanear (e comparar) uma coluna de cima a baixo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Alinhamento {
    #[default]
    Esquerda,
    Direita,
}

/// Direção de ordenação de uma coluna — devolvida pela tela em [`Grade::ordenacao`] para
/// desenhar a seta ▲/▼ ao lado do rótulo da coluna ativa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direcao {
    /// Do menor para o maior.
    Ascendente,
    /// Do maior para o menor.
    Descendente,
}

impl Direcao {
    /// A direção oposta — a tela normalmente chama isto ao receber de volta um clique na
    /// coluna que já era a ativa (`RespostaGrade::coluna_clicada`), para alternar o sentido.
    #[must_use]
    pub const fn invertida(self) -> Self {
        match self {
            Self::Ascendente => Self::Descendente,
            Self::Descendente => Self::Ascendente,
        }
    }

    const fn seta(self) -> &'static str {
        match self {
            Self::Ascendente => "▲",
            Self::Descendente => "▼",
        }
    }
}

/// A ordenação ativa de uma listagem — o que a tela guarda no próprio estado e devolve à
/// [`Grade::ordenacao`] a cada quadro.
///
/// Existe para que **o clique no cabeçalho se comporte igual em toda tela**: coluna nova
/// começa ascendente, clicar de novo na mesma inverte. Cinco telas repetiam esse `match`.
///
/// ```ignore
/// let resposta = Grade::nova(colunas).ordenacao(estado.ordenacao.atual()).mostrar(...);
/// if let Some((coluna, direcao)) = estado.ordenacao.clicar(&resposta) {
///     ordenar_produtos(&mut estado.produtos, coluna, direcao);
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Ordenacao(Option<(usize, Direcao)>);

impl Ordenacao {
    /// A coluna e a direção ativas, se o usuário já ordenou por alguma.
    #[must_use]
    pub const fn atual(self) -> Option<(usize, Direcao)> {
        self.0
    }

    /// Registra o clique de cabeçalho da `resposta` (se houve). Devolve a coluna e a nova
    /// direção para a tela reordenar os dados; `None` se nenhum cabeçalho foi clicado.
    pub fn clicar(&mut self, resposta: &RespostaGrade) -> Option<(usize, Direcao)> {
        let coluna = resposta.coluna_clicada?;
        let direcao = match self.0 {
            Some((atual, direcao)) if atual == coluna => direcao.invertida(),
            _ => Direcao::Ascendente,
        };
        self.0 = Some((coluna, direcao));
        self.0
    }
}

/// Uma coluna da grade: rótulo do cabeçalho e largura pedida (`None` — a coluna reparte o
/// espaço sobrando da tabela). Ver "Larguras" no topo do módulo.
pub struct ColunaGrade {
    /// O texto do cabeçalho.
    pub rotulo: &'static str,
    /// Largura pedida em pixels; `None` deixa a coluna repartir o espaço sobrando.
    pub largura_inicial: Option<f32>,
    alinhamento: Alinhamento,
}

impl ColunaGrade {
    #[must_use]
    /// Uma coluna que reparte o espaço sobrando da tabela (alinhada à esquerda).
    pub const fn nova(rotulo: &'static str) -> Self {
        Self {
            rotulo,
            largura_inicial: None,
            alinhamento: Alinhamento::Esquerda,
        }
    }

    #[must_use]
    /// Pede uma largura fixa. Numa janela estreita a coluna encolhe até [`PISO_FIXAS`] dela; a
    /// de texto mais larga fica com a sobra quando nenhuma coluna é flexível.
    pub const fn largura(mut self, px: f32) -> Self {
        self.largura_inicial = Some(px);
        self
    }

    #[must_use]
    /// Marca a coluna como numérica: conteúdo alinhado à direita (`docs/12-ui-ux.md` §7).
    /// Use em Nº, quantidade, dinheiro e duração — qualquer coluna que se compara na
    /// vertical.
    pub const fn numero(mut self) -> Self {
        self.alinhamento = Alinhamento::Direita;
        self
    }
}

/// A linha de uma [`Grade`] passada para o callback de `mostrar`/`desenhar`. Mesma API de
/// uso que o `egui_extras::TableRow` cru (`row.col(|ui| ...)`) — só acrescenta o alinhamento
/// por coluna, então nenhum call-site existente precisou mudar.
///
/// Três parâmetros de vida distintos de propósito: os dois primeiros são os do `TableRow`
/// interno (invariantes — vêm de `&mut Ui`, não podem ser unificados com nada), o terceiro é
/// o das colunas (emprestadas de `Grade`, escopo bem mais longo). Reaproveitar um só nome
/// para os três forçava o borrow checker a igualá-los e exigia `'static` de `colunas`.
pub struct LinhaGrade<'t, 'r, 'c> {
    linha: egui_extras::TableRow<'t, 'r>,
    colunas: &'c [ColunaGrade],
    indice_coluna: usize,
    /// A linha inteira é clicável: o texto das células não é selecionável (ver `col`).
    selecionavel: bool,
    /// Pinta o fio sob a linha (todas menos a última, que fecha na moldura).
    com_fio: bool,
    cor_fio: egui::Color32,
}

impl LinhaGrade<'_, '_, '_> {
    /// Desenha a próxima célula da linha, na ordem das colunas declaradas.
    pub fn col(&mut self, conteudo: impl FnOnce(&mut Ui)) -> (egui::Rect, egui::Response) {
        let alinhamento = self
            .colunas
            .get(self.indice_coluna)
            .map_or(Alinhamento::Esquerda, |c| c.alinhamento);
        let ultima = self.indice_coluna + 1 == self.colunas.len();
        let recuo = recuo(self.indice_coluna, ultima, alinhamento);
        self.indice_coluna += 1;
        let (fio_ligado, fio_cor) = (self.com_fio, self.cor_fio);
        let selecionavel = self.selecionavel;
        self.linha.col(|ui| {
            if fio_ligado {
                // O fio da célula cobre também meio espaçamento de cada lado: as células
                // vizinhas emendam e a linha corre de borda a borda.
                let r = ui.max_rect();
                let meio = ui.spacing().item_spacing / 2.0;
                ui.painter().hline(
                    (r.left() - meio.x)..=(r.right() + meio.x),
                    r.bottom() + meio.y,
                    Stroke::new(1.0_f32, fio_cor),
                );
            }
            let mut celula = celula_livre(ui);
            if selecionavel {
                // Rótulo selecionável sente clique e arrasto e fica por cima da linha: clicar no
                // nome do produto não selecionava a linha, só o espaço vazio em volta dele.
                celula.style_mut().interaction.selectable_labels = false;
            }
            // O mesmo recuo do rótulo do cabeçalho: o texto não encosta na moldura e fica na
            // mesma vertical do título da coluna.
            match alinhamento {
                Alinhamento::Esquerda => {
                    celula.add_space(recuo);
                    conteudo(&mut celula);
                }
                Alinhamento::Direita => {
                    celula.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(recuo);
                        conteudo(ui);
                    });
                }
            }
        })
    }

    /// Marca a linha inteira como selecionada (repassa ao `TableRow` cru).
    pub fn set_selected(&mut self, selecionada: bool) {
        self.linha.set_selected(selecionada);
    }

    /// A `Response` da linha inteira (`.clicked()`, `.hovered()`...).
    #[must_use]
    pub fn response(&self) -> egui::Response {
        self.linha.response()
    }
}

/// O que aconteceu na [`Grade`] neste frame — devolvido por [`Grade::mostrar`].
///
/// `Grade` é um componente controlado: ela não reordena os próprios dados nem alterna
/// direção sozinha. `coluna_clicada` só avisa qual cabeçalho foi clicado; a tela decide a
/// nova direção (tipicamente invertendo a atual, se for a mesma coluna, `Direcao::invertida`)
/// e ordena o seu vetor de dados, devolvendo o novo estado no próximo frame via
/// [`Grade::ordenacao`] — o mesmo padrão já usado por `selecionavel`/`selecionada`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RespostaGrade {
    /// Índice da linha clicada, quando a grade é `selecionavel`.
    pub linha_clicada: Option<usize>,
    /// Índice da coluna cujo cabeçalho foi clicado.
    pub coluna_clicada: Option<usize>,
}

/// Uma tabela densa, que reparte a largura sozinha, com seleção de linha inteira.
#[must_use]
pub struct Grade {
    colunas: Vec<ColunaGrade>,
    altura_linha: AlturaLinha,
    vazio: String,
    carregando: bool,
    selecionada: Option<usize>,
    selecionavel: bool,
    ordenacao: Option<(usize, Direcao)>,
    id_salt: Option<&'static str>,
    rolagem_horizontal: bool,
}

impl Grade {
    /// Uma grade com as colunas dadas, altura de linha confortável por padrão.
    pub fn nova(colunas: Vec<ColunaGrade>) -> Self {
        Self {
            colunas,
            altura_linha: AlturaLinha::Confortavel,
            vazio: "Nenhum registro.".to_owned(),
            carregando: false,
            selecionada: None,
            selecionavel: false,
            ordenacao: None,
            id_salt: None,
            rolagem_horizontal: false,
        }
    }

    /// Rola na horizontal quando as colunas não cabem — a tabela de 12 meses do fluxo de caixa
    /// numa tela de notebook: as colunas mantêm a largura e a grade ganha uma barra de rolagem
    /// embaixo, em vez de cortar os últimos meses na borda da janela.
    pub const fn rolagem_horizontal(mut self) -> Self {
        self.rolagem_horizontal = true;
        self
    }

    /// Sobrescreve o id de memória da tabela (estado que o `egui_extras` guarda entre
    /// quadros) quando duas grades **diferentes** acontecerem de ter
    /// exatamente o mesmo conjunto de rótulos de coluna — o padrão (derivado dos próprios
    /// rótulos, ver [`Self::desenhar`]) já resolve o caso comum sem precisar disto.
    pub const fn id_salt(mut self, s: &'static str) -> Self {
        self.id_salt = Some(s);
        self
    }

    /// A mensagem quando não há linhas ("Nenhuma conta a receber."). Sem ela, a grade mostra
    /// "Nenhum registro." — uma tabela vazia nunca fica em branco, sem dizer por quê.
    pub fn vazio(mut self, mensagem: impl Into<String>) -> Self {
        self.vazio = mensagem.into();
        self
    }

    /// Mostra linhas de esqueleto no lugar dos dados enquanto eles carregam. Estático (sem
    /// brilho animado): uma tela parada não pode manter a janela acordada (Pilar I).
    pub const fn carregando(mut self, v: bool) -> Self {
        self.carregando = v;
        self
    }

    /// Sobrescreve a altura de linha padrão (`docs/12-ui-ux.md` §4).
    pub const fn altura_linha(mut self, a: AlturaLinha) -> Self {
        self.altura_linha = a;
        self
    }

    /// Torna as linhas clicáveis e destaca `indice` (se algum). `mostrar` passa a devolver
    /// o índice da linha clicada.
    pub const fn selecionavel(mut self, indice: Option<usize>) -> Self {
        self.selecionavel = true;
        self.selecionada = indice;
        self
    }

    /// Configura a grade para uma listagem de cadastro com a coluna de ações
    /// ([`AcoesRegistro`](crate::molecules::AcoesRegistro)): linha inteira clicável e linha
    /// mais alta (`AlturaLinha::Toque`) — os botões pequenos têm 34px de altura mínima e
    /// ficavam colados nas bordas da linha padrão de 38px.
    pub const fn com_acoes(self) -> Self {
        self.selecionavel(None).altura_linha(AlturaLinha::Toque)
    }

    /// Marca qual coluna (índice) e direção está ordenando a tabela agora — desenha a seta
    /// ▲/▼ ao lado do rótulo dela. Componente controlado: a tela guarda esse estado e o
    /// devolve aqui a cada frame, veja [`RespostaGrade`].
    pub const fn ordenacao(mut self, o: Option<(usize, Direcao)>) -> Self {
        self.ordenacao = o;
        self
    }

    /// Desenha a grade. `total_linhas` é a contagem exata (só as linhas visíveis são
    /// montadas); `linha` preenche cada coluna na ordem declarada. Devolve o que foi
    /// clicado neste frame — linha (quando `selecionavel`) e/ou cabeçalho de coluna (quando
    /// alguma coluna foi clicada para ordenar).
    pub fn mostrar(
        self,
        ui: &mut Ui,
        total_linhas: usize,
        linha: impl FnMut(usize, &mut LinhaGrade<'_, '_, '_>),
    ) -> RespostaGrade {
        // `push_id` (e não `scope`): o `id_salt` precisa chegar também à área de rolagem da
        // tabela, senão duas grades no mesmo `ui` colidem mesmo com sais diferentes. O sal
        // padrão vem dos rótulos das colunas, como no estado da tabela.
        let sal: String = self.id_salt.map_or_else(
            || self.colunas.iter().map(|c| c.rotulo).collect(),
            str::to_owned,
        );
        // Dentro de uma área que já rola (o corpo da tela), a grade não rola por conta própria:
        // a rolagem dela ganhava só a altura que sobrava na janela — a 1280, duas linhas numa
        // janelinha, e a roda do mouse rolava ora a grade, ora a página. Assim ela cresce com as
        // linhas e a página rola; as que estão fora da vista continuam sem ser montadas (o
        // `egui_extras` pula as linhas fora do recorte). Num diálogo sem rolagem, rola como antes.
        let rola_por_conta = !dentro_de_rolagem(ui);
        ui.push_id(sal, |ui| {
            // Abaixo da largura mínima das colunas (todas no piso), a área rola em vez de
            // espremer — e nenhuma coluna some cortada pela moldura. Com `rolagem_horizontal`,
            // o mínimo é a largura pedida: tabelas largas (os 12 meses do DFC) não encolhem.
            let largura = largura_minima(
                &self.colunas,
                ui.spacing().item_spacing.x,
                self.rolagem_horizontal,
            );
            if self.rolagem_horizontal || ui.available_width() < largura {
                egui::ScrollArea::horizontal()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.set_min_width(largura);
                        self.desenhar(ui, total_linhas, linha, rola_por_conta)
                    })
                    .inner
            } else {
                self.desenhar(ui, total_linhas, linha, rola_por_conta)
            }
        })
        .inner
    }

    /// Quantas linhas o corpo desenha: as do esqueleto enquanto carrega.
    const fn linhas_a_desenhar(&self, total_linhas: usize) -> usize {
        if self.carregando {
            LINHAS_ESQUELETO
        } else {
            total_linhas
        }
    }

    /// A altura de todas as linhas (as do esqueleto, carregando), com o vão entre elas.
    ///
    /// Na rolagem da página, a rolagem da grade ganha essa altura: nunca rola sozinha e o recorte
    /// das linhas acompanha o da página. (Desligar a rolagem dela não serve: o `egui_extras`
    /// recortava as linhas pela altura que sobrava na janela e, rolada a página, o resto da grade
    /// ficava em branco.)
    fn altura_do_corpo(&self, total_linhas: usize, vao: f32) -> f32 {
        let n = self.linhas_a_desenhar(total_linhas);
        #[allow(clippy::cast_precision_loss)]
        let corpo = n as f32 * (self.altura_linha.pixels() + vao) + 1.0;
        corpo
    }

    fn desenhar(
        self,
        ui: &mut Ui,
        total_linhas: usize,
        mut linha: impl FnMut(usize, &mut LinhaGrade<'_, '_, '_>),
        rola_por_conta: bool,
    ) -> RespostaGrade {
        let cores = ui.cores();

        // Moldura: borda e cantos arredondados, para a grade não flutuar solta no fundo.
        egui::Frame::none()
            .fill(cores.superficie)
            .stroke(Stroke::new(1.0_f32, cores.borda))
            .rounding(Raio::CARTAO)
            .show(ui, |ui| {
                ui.set_width(ui.available_width().max(0.0));

                // Realce de linha on-brand: hover = `superficie_hover` sutil (não o cinza
                // forte de fábrica), linha selecionada = tint da marca com contorno. Zebra
                // (`striped`) usa `faint_bg_color`, já mapeado para `superficie_2` em
                // `instalar_estilo` — as três camadas (zebra/hover/seleção) compõem porque
                // `egui_extras` pinta zebra primeiro e sobrepõe hover/seleção por cima.
                {
                    let v = ui.visuals_mut();
                    v.widgets.hovered.bg_fill = cores.superficie_hover;
                    v.selection.bg_fill = cores.rubro_ativo;
                    v.selection.stroke = Stroke::new(1.0_f32, cores.rubro);
                }

                // Fundo do cabeçalho + linha divisória, pintados **antes** da tabela: o
                // `TableBuilder` do `egui_extras` não pinta nada atrás do cabeçalho por
                // conta própria, então antes ele saía com o mesmo peso visual do corpo — a
                // outra queixa grave das capturas ("cabeçalho quase igual ao corpo").
                pintar_faixa_do_cabecalho(ui, &cores);
                // O realce de linha do `egui_extras` sai meio espaçamento para cada lado: sem o
                // recorte, as linhas vazavam alguns pixels para fora da moldura.
                let corpo_inteiro = (!rola_por_conta)
                    .then(|| self.altura_do_corpo(total_linhas, ui.spacing().item_spacing.y));
                let recorte_da_moldura = ui.clip_rect().intersect(moldura(ui, None));
                ui.set_clip_rect(ui.clip_rect().intersect(moldura(ui, corpo_inteiro)));

                // `TableBuilder` usa `Id::new("__table_state")` como padrão — a MESMA
                // memória persistida (posição da janela e tudo mais sobrevive entre
                // execuções, `docs/19-estado-e-processo.md`) pra **qualquer** tabela do
                // app que não salte explicitamente (`egui_extras` 0.29, `TableBuilder::new`).
                // Sem isso, redimensionar uma coluna na tela de OS corrompia silenciosamente
                // a largura das colunas de Contas a Pagar, Estoque etc. — mesmo id, colunas
                // diferentes (achado pelo usuário: tabela do Fluxo de Caixa cortada na borda
                // da janela). O salto default vem dos próprios rótulos das colunas — já
                // distingue qualquer par de grades com conjuntos de coluna diferentes, sem
                // pedir que cada tela escolha um id à mão; `Grade::id_salt` cobre só o caso
                // raro de duas grades diferentes com os mesmos rótulos.
                let salto_padrao: String = self.colunas.iter().map(|c| c.rotulo).collect();
                let larguras = larguras_do_quadro(&self.colunas, ui);
                // O id do clique de ordenação combina **onde** a grade está (o `ui` que a contém:
                // duas grades em `push_id` diferentes não colidem) e o sal da tabela (duas com
                // `id_salt` diferentes também não). Derivá-lo do `ui` da célula colidia.
                let id_tabela = ui.id().with(self.id_salt.unwrap_or(&salto_padrao));
                let mut builder = TableBuilder::new(ui);
                builder = match self.id_salt {
                    Some(s) => builder.id_salt(s),
                    None => builder.id_salt(salto_padrao),
                };
                builder = builder
                    // Linhas separadas por um fio (não zebra): a primeira linha cinza colava no
                    // cabeçalho cinza e a lista parecia um bloco só.
                    .striped(false)
                    .resizable(false)
                    .sense(if self.selecionavel {
                        egui::Sense::click()
                    } else {
                        egui::Sense::hover()
                    })
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center));

                if let Some(corpo) = corpo_inteiro {
                    // Nunca rola sozinha: ver `altura_do_corpo`.
                    builder = builder.min_scrolled_height(corpo).max_scroll_height(corpo);
                }

                // `exact` liga o `clip` do `egui_extras`, que apagaria o fio entre as linhas: o
                // recorte do conteúdo é o de `celula_livre`.
                for largura in larguras {
                    builder = builder.column(Column::exact(largura).clip(false));
                }

                let colunas = &self.colunas;
                let selecionada = self.selecionada;
                let ordenacao = self.ordenacao;
                let mut clicada = None;
                let mut coluna_clicada = None;

                builder
                    .header(ALTURA_CABECALHO, |mut cabecalho| {
                        for (indice, coluna) in colunas.iter().enumerate() {
                            // O cabeçalho acompanha o alinhamento da própria coluna — um
                            // rótulo "Total" à esquerda não guia o olho até o número que
                            // fica à direita, embaixo dele. O clique de ordenação usa o
                            // `Response` que `cabecalho_coluna` monta na mão (via
                            // `ui.interact`), não o da célula: a tabela sente só `hover`
                            // quando a grade não é `selecionavel`, e o cabeçalho precisa
                            // clicar mesmo assim.
                            cabecalho.col(|ui| {
                                if cabecalho_coluna(
                                    &mut celula_livre(ui),
                                    &cores,
                                    coluna,
                                    (id_tabela, indice, indice + 1 == colunas.len()),
                                    ordenacao,
                                )
                                .clicked()
                                {
                                    coluna_clicada = Some(indice);
                                }
                            });
                        }
                    })
                    .body(|corpo| {
                        let n = self.linhas_a_desenhar(total_linhas);
                        corpo.rows(self.altura_linha.pixels(), n, |mut row| {
                            let indice = row.index();
                            if self.carregando {
                                linha_de_esqueleto(&mut row, &cores, indice, colunas.len());
                                return;
                            }
                            if self.selecionavel {
                                row.set_selected(selecionada == Some(indice));
                            }
                            let mut linha_grade = LinhaGrade {
                                linha: row,
                                colunas,
                                selecionavel: self.selecionavel,
                                indice_coluna: 0,
                                com_fio: indice + 1 < n,
                                cor_fio: cores.borda.gamma_multiply(0.6_f32),
                            };
                            linha(indice, &mut linha_grade);
                            if self.selecionavel && linha_grade.response().clicked() {
                                clicada = Some(indice);
                            }
                        });
                    });

                if total_linhas == 0 && !self.carregando {
                    // A mensagem fica abaixo da última linha, e na rolagem da página o recorte
                    // das linhas termina nela: sem linha nenhuma, a mensagem era recortada e a
                    // grade vazia aparecia em branco.
                    ui.set_clip_rect(recorte_da_moldura);
                    mensagem_vazia(ui, &cores, &self.vazio);
                }

                RespostaGrade {
                    linha_clicada: clicada,
                    coluna_clicada,
                }
            })
            .inner
    }
}

/// Desenha um cabeçalho de coluna clicável: rótulo + seta ▲/▼ quando é a coluna ativa da
/// ordenação, realce sutil no hover (`docs/12-ui-ux.md` §9: nenhum alvo clicável fica sem
/// feedback). Devolve a `Response` do próprio cabeçalho — a célula da tabela por trás só
/// sente `hover` quando a grade não é `selecionavel`, então o clique de ordenar precisa da
/// sua própria área interativa, não da da célula.
fn cabecalho_coluna(
    ui: &mut Ui,
    cores: &crate::tokens::Cores,
    coluna: &ColunaGrade,
    (id_tabela, indice, ultima): (egui::Id, usize, bool),
    ordenacao: Option<(usize, Direcao)>,
) -> Response {
    // O rótulo do cabeçalho não é selecionável: rótulo selecionável sente clique e arrasto,
    // fica por cima da área de ordenar, e clicar na palavra "Total" não ordenava — só o espaço
    // vazio em volta dela. Este `ui` é o da `celula_livre`: a mudança não vaza para fora.
    ui.style_mut().interaction.selectable_labels = false;
    let rect = ui.max_rect();
    let id = id_tabela.with(("ordenar", indice));
    let resp = ui.interact(rect, id, Sense::click());

    let th = ativar(ui, id.with("hover"), resp.hovered(), Mov::RAPIDO);
    if th > 0.001_f32 {
        ui.painter()
            .rect_filled(rect, 0.0, cores.superficie_hover.gamma_multiply(th));
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let direcao_ativa = ordenacao.and_then(|(i, d)| (i == indice).then_some(d));
    let cor_rotulo = direcao_ativa.map(|_| cores.rubro);

    let montar = |ui: &mut Ui| {
        ui.add_space(recuo(indice, ultima, coluna.alinhamento));
        let mut rotulo = Rotulo::campo(coluna.rotulo);
        if let Some(cor) = cor_rotulo {
            rotulo = rotulo.cor(cor);
        }
        let Some(direcao) = direcao_ativa else {
            ui.add(rotulo);
            return;
        };
        // A seta não pode sumir: numa coluna estreita ("Bom para"), o rótulo ocupava a célula e
        // a seta ficava fora do recorte. Agora quem encolhe, com "…", é o rótulo.
        let largura_seta = ui
            .painter()
            .layout_no_wrap(
                direcao.seta().to_owned(),
                Papel::RotuloCampo.font_id(),
                cores.rubro,
            )
            .size()
            .x;
        // Depois do rótulo vêm o vão entre itens, os 2 px e a seta.
        let reserva = largura_seta + 2.0_f32 + ui.spacing().item_spacing.x;
        ui.scope(|ui| {
            ui.set_max_width((ui.available_width() - reserva).max(0.0));
            ui.add(rotulo);
        });
        ui.add_space(2.0_f32);
        ui.add(Rotulo::campo(direcao.seta()).cor(cores.rubro));
    };
    match coluna.alinhamento {
        Alinhamento::Esquerda => montar(ui),
        Alinhamento::Direita => {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), montar);
        }
    }

    resp
}

/// O recuo do texto dentro da célula: a primeira coluna afasta-se mais da moldura (com 4 px o
/// texto encostava na borda arredondada da grade), e também a última quando é de número —
/// alinhada à direita, o valor encostava na borda do outro lado; as outras só o mínimo.
const fn recuo(indice_coluna: usize, ultima: bool, alinhamento: Alinhamento) -> f32 {
    if indice_coluna == 0 || (ultima && matches!(alinhamento, Alinhamento::Direita)) {
        Espaco::E12
    } else {
        Espaco::E4
    }
}

/// A mensagem de uma grade sem linhas, centralizada sob o cabeçalho.
fn mensagem_vazia(ui: &mut Ui, cores: &crate::tokens::Cores, texto: &str) {
    ui.add_space(Espaco::E24);
    ui.vertical_centered(|ui| {
        ui.add(Rotulo::interface(texto).cor(cores.texto_fraco));
    });
    ui.add_space(Espaco::E24);
}

/// Uma linha inteira de barras cinza no lugar de dados que ainda não chegaram.
fn linha_de_esqueleto(
    row: &mut egui_extras::TableRow<'_, '_>,
    cores: &crate::tokens::Cores,
    linha: usize,
    colunas: usize,
) {
    for coluna in 0..colunas {
        row.col(|ui| {
            let ui = &mut celula_livre(ui);
            // A largura varia por célula (determinística, sem sorteio) para não parecer uma
            // parede uniforme.
            let passo = u8::try_from((linha * 7 + coluna * 13) % 5).unwrap_or(0);
            let fracao = 0.35_f32 + 0.15_f32 * f32::from(passo);
            let largura = (ui.available_width() * fracao).clamp(24.0, 220.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(largura, 12.0), Sense::hover());
            ui.painter()
                .rect_filled(rect, Raio::PILULA, cores.borda.gamma_multiply(1.4_f32));
        });
    }
}

/// Fundo do cabeçalho + linha divisória, pintados **antes** da tabela (o `TableBuilder` do
/// `egui_extras` não pinta nada atrás do cabeçalho): sem isto ele saía com o mesmo peso
/// visual do corpo.
fn pintar_faixa_do_cabecalho(ui: &Ui, cores: &crate::tokens::Cores) {
    let faixa = egui::Rect::from_min_size(
        ui.cursor().left_top(),
        egui::vec2(ui.available_width(), ALTURA_CABECALHO),
    );
    ui.painter().rect_filled(
        faixa,
        Rounding {
            nw: Raio::CARTAO,
            ne: Raio::CARTAO,
            sw: 0.0,
            se: 0.0,
        },
        cores.superficie_2,
    );
    ui.painter().hline(
        faixa.x_range(),
        faixa.bottom(),
        Stroke::new(1.0_f32, cores.borda),
    );
}

/// Um filho do tamanho da célula que não ocupa espaço nela: a tabela não registra a largura
/// usada e deixa a coluna encolher com a janela (ver "Larguras" no topo do módulo). Recorta na
/// célula o que não couber. O recorte é este, e não o `clip` do `egui_extras`: aquele deixa 3px
/// de folga em volta da célula e apagava o fio entre as linhas, pintado meio vão abaixo dela.
fn celula_livre(ui: &mut Ui) -> Ui {
    let celula = ui.max_rect();
    let mut filho = ui.new_child(egui::UiBuilder::new().max_rect(celula).layout(*ui.layout()));
    filho.set_clip_rect(celula.intersect(ui.clip_rect()));
    filho
}

/// O recorte da grade: um pixel para dentro da borda; com `corpo` (a altura de todas as linhas,
/// na rolagem da página), vai do cabeçalho até o fim da última linha.
/// (Na rolagem da página, a altura de `max_rect` é a que sobrava na janela na hora do layout, e o
/// recorte nela apagava as linhas de baixo depois de rolar.)
fn moldura(ui: &Ui, corpo: Option<f32>) -> egui::Rect {
    let moldura = ui.max_rect().shrink(1.0);
    match corpo {
        None => moldura,
        Some(corpo) => egui::Rect::from_min_size(
            moldura.min,
            egui::vec2(moldura.width(), ALTURA_CABECALHO + corpo - 2.0),
        ),
    }
}

/// O `ui` está dentro de uma área de rolagem vertical (o corpo da tela, um diálogo que rola)?
fn dentro_de_rolagem(ui: &Ui) -> bool {
    ui.stack()
        .iter()
        .any(|s| s.kind() == Some(egui::UiKind::ScrollArea))
}

/// A largura pedida de uma coluna (a flexível, no mínimo dela).
fn pedida(coluna: &ColunaGrade) -> f32 {
    coluna.largura_inicial.unwrap_or(LARGURA_MINIMA_FLEXIVEL)
}

/// As larguras deste quadro (ver "Larguras" no topo do módulo), na largura que sobra no `ui`
/// — descontadas, como faz o `TableBuilder`, a barra de rolagem vertical e os vãos.
fn larguras_do_quadro(colunas: &[ColunaGrade], ui: &Ui) -> Vec<f32> {
    let espaco = ui.spacing();
    #[allow(clippy::cast_precision_loss)]
    let vaos = espaco.item_spacing.x * colunas.len().saturating_sub(1) as f32;
    let util = ui.available_rect_before_wrap().width() - espaco.scroll.allocated_width() - vaos;
    distribuir(colunas, util)
}

/// As larguras das colunas para somarem `util` (a largura da grade sem os vãos):
///
/// - sobrando, a sobra vai para as flexíveis (sem largura, ou a de [`coluna_que_absorve`]);
/// - faltando, as sem largura ficam no mínimo e as de largura pedida encolhem juntas, até
///   [`PISO_FIXAS`] — abaixo disso a soma passa de `util` e [`Grade::mostrar`] rola.
fn distribuir(colunas: &[ColunaGrade], util: f32) -> Vec<f32> {
    let absorve = coluna_que_absorve(colunas);
    let flexivel = |i: usize, c: &ColunaGrade| c.largura_inicial.is_none() || absorve == Some(i);
    let soma_pedida: f32 = colunas.iter().map(pedida).sum();
    let sobra = util - soma_pedida;
    if sobra >= 0.0 {
        let flexiveis = colunas
            .iter()
            .enumerate()
            .filter(|&(i, c)| flexivel(i, c))
            .count();
        #[allow(clippy::cast_precision_loss)]
        let extra = sobra / flexiveis.max(1) as f32;
        return colunas
            .iter()
            .enumerate()
            .map(|(i, c)| pedida(c) + if flexivel(i, c) { extra } else { 0.0 })
            .collect();
    }
    let soma_sem_largura: f32 = colunas
        .iter()
        .filter(|c| c.largura_inicial.is_none())
        .map(pedida)
        .sum();
    let soma_com_largura = soma_pedida - soma_sem_largura;
    let fator = if soma_com_largura > 0.0 {
        ((util - soma_sem_largura) / soma_com_largura).clamp(PISO_FIXAS, 1.0)
    } else {
        1.0
    };
    colunas
        .iter()
        .map(|c| {
            c.largura_inicial
                .map_or(LARGURA_MINIMA_FLEXIVEL, |px| px * fator)
        })
        .collect()
}

/// A menor largura em que a grade cabe sem rolar: as colunas no piso (ou, com
/// `rolagem_horizontal`, na largura pedida), os vãos e a folga da moldura e da barra de rolagem.
fn largura_minima(colunas: &[ColunaGrade], vao: f32, rolagem_horizontal: bool) -> f32 {
    let piso = if rolagem_horizontal { 1.0 } else { PISO_FIXAS };
    let soma: f32 = colunas
        .iter()
        .map(|c| {
            c.largura_inicial
                .map_or(LARGURA_MINIMA_FLEXIVEL, |px| px * piso)
        })
        .sum();
    #[allow(clippy::cast_precision_loss)]
    let vaos = vao * colunas.len().saturating_sub(1) as f32;
    soma + vaos + Espaco::E16
}

/// Sem nenhuma coluna flexível, qual delas absorve a sobra: a mais larga de texto (a descrição,
/// o nome; no empate, a primeira) — só números, a última. `None` se já há uma flexível.
fn coluna_que_absorve(colunas: &[ColunaGrade]) -> Option<usize> {
    if colunas.iter().any(|c| c.largura_inicial.is_none()) {
        return None;
    }
    colunas
        .iter()
        .enumerate()
        // A coluna das ações (sem rótulo) não é texto: esticá-la só afasta os botões.
        .filter(|(_, c)| c.alinhamento == Alinhamento::Esquerda && !c.rotulo.is_empty())
        .min_by(|(_, a), (_, b)| {
            b.largura_inicial
                .unwrap_or(0.0)
                .total_cmp(&a.largura_inicial.unwrap_or(0.0))
        })
        .map(|(i, _)| i)
        .or(colunas.len().checked_sub(1))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn clique(coluna: usize) -> RespostaGrade {
        RespostaGrade {
            linha_clicada: None,
            coluna_clicada: Some(coluna),
        }
    }

    #[test]
    fn coluna_nova_comeca_ascendente() {
        let mut o = Ordenacao::default();
        assert_eq!(o.clicar(&clique(2)), Some((2, Direcao::Ascendente)));
        assert_eq!(o.atual(), Some((2, Direcao::Ascendente)));
    }

    #[test]
    fn clicar_de_novo_na_mesma_coluna_inverte() {
        let mut o = Ordenacao::default();
        o.clicar(&clique(1));
        assert_eq!(o.clicar(&clique(1)), Some((1, Direcao::Descendente)));
        assert_eq!(o.clicar(&clique(1)), Some((1, Direcao::Ascendente)));
    }

    #[test]
    fn trocar_de_coluna_volta_a_ascendente() {
        let mut o = Ordenacao::default();
        o.clicar(&clique(1));
        o.clicar(&clique(1));
        assert_eq!(o.clicar(&clique(3)), Some((3, Direcao::Ascendente)));
    }

    #[test]
    fn sem_clique_de_cabecalho_nada_muda() {
        let mut o = Ordenacao::default();
        o.clicar(&clique(1));
        let sem_clique = RespostaGrade::default();
        assert_eq!(o.clicar(&sem_clique), None);
        assert_eq!(o.atual(), Some((1, Direcao::Ascendente)));
    }

    /// As colunas do cupom do PDV (`tela_pdv/visao.rs`).
    fn cupom() -> Vec<ColunaGrade> {
        vec![
            ColunaGrade::nova("Código").largura(150.0),
            ColunaGrade::nova("Produto"),
            ColunaGrade::nova("Qtd").largura(80.0).numero(),
            ColunaGrade::nova("Unit.").largura(110.0).numero(),
            ColunaGrade::nova("Desc.").largura(90.0).numero(),
            ColunaGrade::nova("Total").largura(120.0).numero(),
        ]
    }

    fn soma(larguras: &[f32]) -> f32 {
        larguras.iter().sum()
    }

    #[test]
    fn sobrando_espaco_a_coluna_flexivel_fica_com_a_sobra() {
        let l = distribuir(&cupom(), 1000.0);
        assert_eq!(l, vec![150.0, 450.0, 80.0, 110.0, 90.0, 120.0]);
    }

    #[test]
    fn faltando_espaco_as_fixas_encolhem_e_o_total_continua_na_grade() {
        // O cupom numa tela de 1280: ~590 de largura útil para 690 pedidos.
        let l = distribuir(&cupom(), 590.0);
        assert!((soma(&l) - 590.0).abs() < 0.01, "{l:?}");
        assert!(
            (l[1] - LARGURA_MINIMA_FLEXIVEL).abs() < 0.01,
            "Produto fica no mínimo"
        );
        assert!(
            l[5] < 120.0 && l[5] >= 120.0 * PISO_FIXAS,
            "Total encolhe: {}",
            l[5]
        );
    }

    #[test]
    fn abaixo_do_piso_a_grade_passa_da_largura_e_rola() {
        let l = distribuir(&cupom(), 300.0);
        assert!(
            (l[0] - 150.0 * PISO_FIXAS).abs() < 0.01,
            "Código no piso: {}",
            l[0]
        );
        assert!(soma(&l) > 300.0);
        // `mostrar` liga a rolagem abaixo desta largura (vãos de 8 e a folga da moldura).
        let minima = largura_minima(&cupom(), 8.0, false);
        assert!((minima - (soma(&l) + 5.0 * 8.0 + Espaco::E16)).abs() < 0.01);
        assert!(largura_minima(&cupom(), 8.0, true) > minima);
    }

    #[test]
    fn sem_coluna_flexivel_a_de_texto_mais_larga_absorve_e_tambem_encolhe() {
        let colunas = vec![
            ColunaGrade::nova("Data").largura(100.0),
            ColunaGrade::nova("Descrição").largura(240.0),
            ColunaGrade::nova("Valor").largura(120.0).numero(),
        ];
        assert_eq!(distribuir(&colunas, 560.0), vec![100.0, 340.0, 120.0]);
        let apertado = distribuir(&colunas, 414.0);
        assert!((soma(&apertado) - 414.0).abs() < 0.01, "{apertado:?}");
        assert!(apertado[1] < 240.0);
    }

    #[test]
    fn grade_vazia_na_rolagem_da_pagina_mostra_a_mensagem() {
        let ctx = egui::Context::default();
        crate::tokens::instalar_fontes(&ctx);
        let mut visivel = false;
        for _ in 0..2 {
            let entrada = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                ..Default::default()
            };
            let saida = ctx.run(entrada, |ctx| {
                crate::tokens::instalar_estilo(ctx, crate::tokens::Tema::default());
                egui::CentralPanel::default().show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        let _ = Grade::nova(vec![ColunaGrade::nova("Nome")])
                            .vazio("Nada por aqui.")
                            .mostrar(ui, 0, |_, _| {});
                    });
                });
            });
            // O texto tem que estar dentro do recorte com que foi desenhado.
            visivel = saida.shapes.iter().any(|c| match &c.shape {
                egui::Shape::Text(t) => {
                    t.galley.text() == "Nada por aqui."
                        && c.clip_rect.intersects(t.visual_bounding_rect())
                }
                _ => false,
            });
        }
        assert!(visivel, "a mensagem da grade vazia saiu recortada");
    }
}
