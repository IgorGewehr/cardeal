//! As abas "A receber" / "A pagar": período, indicadores e a grade de parcelas.

use super::*;
use cardeal_ui::atoms::Caixa;
use cardeal_ui::organisms::RespostaGrade;

/// O seletor de período das abas "A receber"/"A pagar" — presets de calendário + uma faixa
/// digitada (`PresetPeriodo::Personalizado`). Devolve `true` quando o período mudou e a
/// tela precisa recarregar.
pub(super) fn seletor_periodo(ui: &mut egui::Ui, filtro: &mut FiltroPeriodo) -> bool {
    let mut mudou = false;
    ui.horizontal(|ui| {
        ui.add(Rotulo::sobrelinha("Período"));
        ui.add_space(Espaco::E8);
        mudou |= presets_de_periodo(ui, filtro);
    });
    mudou | faixa_personalizada(ui, filtro)
}

/// Os presets (Dia … Personalizado), sem rótulo: nas contas eles vão na linha das subabas.
pub(super) fn presets_de_periodo(ui: &mut egui::Ui, filtro: &mut FiltroPeriodo) -> bool {
    let novo = Abas::nova(&[
        (PresetPeriodo::Dia, "Dia"),
        (PresetPeriodo::Semana, "Semana"),
        (PresetPeriodo::Mes, "Mês"),
        (PresetPeriodo::Trimestre, "Trimestre"),
        (PresetPeriodo::Semestre, "Semestre"),
        (PresetPeriodo::Ano, "Ano"),
        (PresetPeriodo::Personalizado, "Personalizado"),
    ])
    .selecionada(filtro.preset)
    .id_salt("financeiro-periodo")
    .mostrar(ui);
    let Some(preset) = novo else { return false };
    filtro.preset = preset;
    if preset == PresetPeriodo::Personalizado {
        let hoje = Data::hoje(Fuso::BRASILIA).to_string();
        if filtro.de_personalizado.is_empty() {
            filtro.de_personalizado = hoje.clone();
        }
        if filtro.ate_personalizado.is_empty() {
            filtro.ate_personalizado = hoje;
        }
        false
    } else {
        true
    }
}

/// "De … Até … Aplicar", só no período personalizado.
pub(super) fn faixa_personalizada(ui: &mut egui::Ui, filtro: &mut FiltroPeriodo) -> bool {
    if filtro.preset != PresetPeriodo::Personalizado {
        return false;
    }
    let mut mudou = false;
    ui.add_space(Espaco::E8);
    ui.horizontal(|ui| {
        ui.add(Campo::novo("De", &mut filtro.de_personalizado).mascara(Mascara::Data));
        ui.add_space(Espaco::E8);
        ui.add(Campo::novo("Até", &mut filtro.ate_personalizado).mascara(Mascara::Data));
        ui.add_space(Espaco::E8);
        if ui.add(Botao::secundario("Aplicar")).clicked() {
            mudou = true;
        }
    });
    mudou
}

pub(super) fn lista(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    // Os presets do período já vieram na linha das subabas; aqui, só a faixa personalizada.
    if faixa_personalizada(ui, &mut estado.periodo) {
        estado.carregar_parcelas_periodo(motor, sessao);
    }
    ui.add_space(Espaco::E12);

    let hoje = Data::hoje(Fuso::BRASILIA);
    let periodo = estado.periodo.resolver(hoje);
    let a_receber = estado.aba.a_receber();

    // Os dois cards pedidos explicitamente pelo usuário: quanto foi de fato recebido/pago
    // no período (baixas, não vencimento) e a projeção do que ainda vai vencer — nunca
    // some da tela mesmo com a lista vazia, pra sempre dar pra ver "nada aconteceu nesse
    // período" com números, não um vazio mudo.
    let vencidas = estado
        .parcelas
        .iter()
        .filter(|p| p.estado.aceita_baixa() && p.vencimento < hoje)
        .count();
    // Dinheiro que sai é vermelho; que entra, verde.
    let tom = if a_receber {
        Tom::Positivo
    } else {
        Tom::Negativo
    };
    FaixaKpi::nova(vec![
        CartaoKpi::novo(
            if a_receber {
                "Recebido no período"
            } else {
                "Pago no período"
            },
            estado.baixado_periodo,
        )
        .tom(tom),
        CartaoKpi::contagem("Vencidas", vencidas),
        CartaoKpi::novo(
            if a_receber {
                format!("A receber até {}", periodo.ate.formatar_curta())
            } else {
                format!("A pagar até {}", periodo.ate.formatar_curta())
            },
            estado.projecao_periodo,
        )
        .tom(tom),
    ])
    .mostrar(ui);
    ui.add_space(Espaco::E16);

    if estado.parcelas.is_empty() {
        let msg = if a_receber {
            "Nada a receber nesse período."
        } else {
            "Nada a pagar nesse período."
        };
        EstadoVazio::novo(Icone::Dinheiro, msg).mostrar(ui);
        return;
    }

    let opcoes_categoria: Vec<(FiltroCategoria, String)> = [
        (FiltroCategoria::Todas, "Todas as categorias".to_owned()),
        (FiltroCategoria::Sem, "Sem categoria".to_owned()),
    ]
    .into_iter()
    .chain(
        estado
            .categorias
            .iter()
            .map(|c| (FiltroCategoria::Uma(c.id), c.nome.clone())),
    )
    .collect();
    BarraFiltros::nova(&mut estado.busca)
        .marcador("Buscar por nome, descrição, categoria ou OS")
        .filtro(|ui| {
            SeletorOpcao::novo("Categoria", &mut estado.filtro_categoria)
                .sem_rotulo()
                .placeholder("Todas as categorias")
                .opcoes(opcoes_categoria)
                .mostrar(ui);
        })
        .filtro(|ui| {
            SeletorOpcao::novo("Grupo de pessoas", &mut estado.filtro_grupo)
                .sem_rotulo()
                .placeholder("Todas as pessoas")
                .opcoes(
                    std::iter::once((FiltroGrupo::Todos, "Todas as pessoas")).chain(
                        GRUPOS_DE_PESSOAS
                            .iter()
                            .map(|(p, nome)| (FiltroGrupo::De(*p), *nome)),
                    ),
                )
                .mostrar(ui);
        })
        .acao(|ui| {
            // "Receber/Pagar várias" liga o modo de seleção; ligado, a faixa abaixo assume.
            if estado.selecao.is_none() {
                let rotulo = if a_receber {
                    "Receber várias"
                } else {
                    "Pagar várias"
                };
                if ui.add(Botao::secundario(rotulo).pequeno()).clicked() {
                    estado.selecao = Some(Vec::new());
                }
            }
        })
        .mostrar(ui);

    // A situação em abas com a contagem de cada uma (a busca e a categoria valem para todas),
    // como "A receber · Recebidas" do protótipo — antes ficava escondida num seletor.
    ui.add_space(Espaco::E8);
    let situacoes = [
        (FiltroParcelas::Todas, "Todas"),
        (FiltroParcelas::EmAberto, "Em aberto"),
        (FiltroParcelas::Vencidas, "Vencidas"),
        (
            FiltroParcelas::Quitadas,
            if a_receber { "Recebidas" } else { "Pagas" },
        ),
    ];
    let rotulos: Vec<String> = situacoes
        .iter()
        .map(|(s, nome)| format!("{nome} · {}", estado.parcelas_filtradas(*s, hoje).len()))
        .collect();
    let itens: Vec<(FiltroParcelas, &str)> = situacoes
        .iter()
        .zip(&rotulos)
        .map(|((s, _), r)| (*s, r.as_str()))
        .collect();
    let situacao = estado.filtro_situacao.unwrap_or(FiltroParcelas::Todas);
    if let Some(s) = Abas::nova(&itens)
        .selecionada(situacao)
        .id_salt("financeiro-situacao")
        .mostrar(ui)
    {
        estado.filtro_situacao = Some(s);
    }
    ui.add_space(Espaco::E8);
    let situacao = estado.filtro_situacao.unwrap_or(FiltroParcelas::Todas);
    let indices = estado.parcelas_filtradas(situacao, hoje);
    barra_selecao(ui, estado);
    let selecionando = estado.selecao.is_some();
    // Com a coluna da caixa de seleção na frente, os índices de coluna andam uma casa.
    let desloc = usize::from(selecionando);
    // A grade cabe na tela sem rolar para o lado: só as colunas que dizem algo. Cliente/
    // Favorecido e Categoria só aparecem se alguma parcela da lista tem um (conta de luz e
    // DAS costumam ser lançados sem favorecido: era uma coluna inteira de "—"); "Parc." só
    // se há parcelamento; o que já
    // entrou fica implícito no estado ("Parcial"/"Recebida") e na coluna "Em aberto". A
    // origem e a descrição dividem uma coluna (a descrição automática repetia a origem).
    // Os números das colunas lógicas são os de `ordenar_parcelas`.
    let filtradas = || indices.iter().map(|&i| &estado.parcelas[i]);
    let com_contraparte = filtradas().any(|p| p.contraparte.is_some());
    let com_categoria = filtradas().any(|p| p.categoria.is_some());
    let com_parcelas = filtradas().any(|p| p.numero > 1);
    let mut logicas: Vec<usize> = Vec::new();
    if com_contraparte {
        logicas.push(0);
    }
    if com_categoria {
        logicas.push(1);
    }
    logicas.push(2);
    if com_parcelas {
        logicas.push(4);
    }
    logicas.extend([5, 6, 8, 9]);
    let mut colunas = Vec::with_capacity(logicas.len() + 2);
    if selecionando {
        colunas.push(ColunaGrade::nova("").largura(40.0));
    }
    for &l in &logicas {
        colunas.push(match l {
            0 => ColunaGrade::nova("Pessoa/Empresa").largura(170.0),
            1 => ColunaGrade::nova("Categoria").largura(160.0),
            // A que reparte a sobra: a 1280 as fixas não encolhem (a de ações cortava os links).
            2 => ColunaGrade::nova("Referente a"),
            4 => ColunaGrade::nova("Parc.").largura(52.0).numero(),
            5 => ColunaGrade::nova("Vencimento").largura(104.0),
            6 => ColunaGrade::nova("Valor").largura(116.0).numero(),
            8 => ColunaGrade::nova("Em aberto").largura(116.0).numero(),
            _ => ColunaGrade::nova("Situação").largura(116.0),
        });
    }
    // Receber/Pagar à mão em toda parcela em aberto. Some no modo de seleção: ali o clique
    // marca, não abre.
    if !selecionando {
        // Receber/Pagar e Editar (editar e excluir a conta).
        colunas.push(
            ColunaGrade::nova("Ações")
                .largura(cardeal_ui::molecules::AcoesLinha::LARGURA_COLUNA_DUAS),
        );
    }
    let rotulo_baixa = if a_receber { "Receber" } else { "Pagar" };
    let aprova = sessao.concede(mod_financeiro::aprovacao::PERMISSAO_APROVAR);
    let visivel = |logica: usize| logicas.iter().position(|&l| l == logica);
    let ordem_visivel = estado
        .ordenacao
        .atual()
        .and_then(|(c, d)| visivel(c).map(|v| (v + desloc, d)));
    let mut marcada_na_caixa = None;
    let mut acao_clicada: Option<usize> = None;
    let mut ajuste_clicado: Option<(usize, super::ajustes::SecaoAjuste)> = None;
    let edita = sessao.concede("financeiro.titulo.editar");
    let resposta = Grade::nova(colunas)
        .ordenacao(ordem_visivel)
        .vazio("Nenhuma parcela para essa busca.")
        .mostrar(ui, indices.len(), |i, row| {
            let p = &estado.parcelas[indices[i]];
            if let Some(ids) = &estado.selecao {
                row.col(|ui| {
                    if p.estado.aceita_baixa() {
                        let mut marcada = ids.contains(&p.parcela);
                        if ui.add(Caixa::nova(&mut marcada, "")).changed() {
                            marcada_na_caixa = Some(i);
                        }
                    }
                });
            }
            // Vermelho só para o que está em aberto e passou do prazo: uma parcela já
            // recebida com vencimento antigo não é problema nenhum.
            let vencida = p.estado.aceita_baixa() && p.vencimento < hoje;
            for &l in &logicas {
                row.col(|ui| match l {
                    0 => {
                        let nome = estado.nome_contraparte(&p.contraparte);
                        if nome == "—" {
                            ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
                        } else {
                            // Quem é a parcela é o que o olho procura primeiro na linha.
                            ui.add(Rotulo::interface(nome).cor(ui.cores().texto_forte));
                        }
                    }
                    1 => {
                        if p.categoria.is_some() {
                            ui.add(Rotulo::interface(estado.nome_categoria(p.categoria)));
                        } else {
                            ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
                        }
                    }
                    2 => referente_a(ui, estado, p),
                    4 => {
                        ui.add(Rotulo::interface(p.numero.to_string()));
                    }
                    5 => {
                        let r = Rotulo::interface(p.vencimento.to_string());
                        ui.add(if vencida {
                            r.cor(ui.cores().negativo)
                        } else {
                            r
                        });
                    }
                    6 => {
                        ui.add(ValorDinheiro::novo(p.valor_original).neutro());
                    }
                    8 => {
                        // O que falta só faz sentido enquanto a parcela está em aberto.
                        if p.estado.aceita_baixa() && !p.saldo().e_zero() {
                            ui.add(ValorDinheiro::novo(p.saldo()).neutro());
                        } else {
                            ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
                        }
                    }
                    _ => {
                        ui.add(etiqueta_estado_parcela(p.estado, vencida, a_receber));
                    }
                });
            }
            if !selecionando {
                row.col(|ui| {
                    // Um botão neutro só: a fileira de links coloridos (Pagar · Editar ·
                    // Excluir) em toda linha pesava a tela. Editar e excluir ficam no diálogo
                    // que o clique na linha abre.
                    // Acima do limite de aprovação e sem aprovação, quem não aprova vê a
                    // situação em vez do botão (pagar daria erro).
                    let travada = !a_receber
                        && !aprova
                        && matches!(
                            estado.aprovacoes.estado_do_titulo(p.titulo),
                            Some(
                                mod_financeiro::aprovacao::EstadoAprovacao::Pendente
                                    | mod_financeiro::aprovacao::EstadoAprovacao::Rejeitada
                            )
                        );
                    if p.estado.aceita_baixa() && travada {
                        ui.add(Etiqueta::atencao("Aprovação"))
                            .on_hover_text("Acima do limite: precisa ser aprovada antes de pagar (A pagar › Aprovações)");
                    }
                    // As ações da linha como as da OS e do estoque (links que acendem na linha
                    // sob o ponteiro), não botões com borda: a 1280 o "Editar" saía cortado.
                    // Editar abre o diálogo da conta só com isso (sem a baixa) — mudar valor,
                    // vencimento ou descrição, ou excluir.
                    let baixa = p.estado.aceita_baixa() && !travada;
                    let editar = p.estado.aceita_baixa() && edita;
                    let mut rotulos: Vec<&str> = Vec::with_capacity(2);
                    if baixa {
                        rotulos.push(rotulo_baixa);
                    }
                    if editar {
                        rotulos.push("Editar");
                    }
                    if !rotulos.is_empty() {
                        match cardeal_ui::molecules::AcoesLinha::novas(&rotulos).mostrar(ui) {
                            Some(0) if baixa => acao_clicada = Some(i),
                            Some(_) => {
                                ajuste_clicado = Some((i, super::ajustes::SecaoAjuste::Editar));
                            }
                            None => {}
                        }
                    }
                });
            }
        });

    if let Some(coluna) = resposta.coluna_clicada {
        if let Some(&logica) = coluna.checked_sub(desloc).and_then(|v| logicas.get(v)) {
            let resposta = RespostaGrade {
                coluna_clicada: Some(logica),
                ..resposta
            };
            if let Some((coluna, direcao)) = estado.ordenacao.clicar(&resposta) {
                let nomes = estado.nomes.clone();
                let categorias: HashMap<Id, String> = estado
                    .categorias
                    .iter()
                    .map(|c| (c.id, c.nome.clone()))
                    .collect();
                ordenar_parcelas(&mut estado.parcelas, &nomes, &categorias, coluna, direcao);
            }
        }
    }
    // Selecionando, o clique na linha (ou na caixa) marca/desmarca em vez de abrir a baixa.
    if selecionando {
        if let Some(i) = marcada_na_caixa.or(resposta.linha_clicada) {
            let p = &estado.parcelas[indices[i]];
            if p.estado.aceita_baixa() {
                let id = p.parcela;
                if let Some(ids) = &mut estado.selecao {
                    if let Some(pos) = ids.iter().position(|x| *x == id) {
                        ids.remove(pos);
                    } else {
                        ids.push(id);
                    }
                }
            }
        }
        return;
    }
    if let Some(i) = acao_clicada {
        estado.dlg = Dlg::da_parcela(&estado.parcelas[indices[i]], None);
        return;
    }
    if let Some((i, secao)) = ajuste_clicado {
        estado.dlg = Dlg::da_parcela(&estado.parcelas[indices[i]], Some(secao));
        return;
    }
    if let Some(i) = resposta.linha_clicada {
        let p = &estado.parcelas[indices[i]];
        // Em aberto abre para dar baixa; quitada abre para consulta (histórico e estorno).
        // Cancelada/renegociada não têm o que fazer aqui.
        if matches!(
            p.estado,
            EstadoParcela::Aberta | EstadoParcela::Parcial | EstadoParcela::Quitada
        ) {
            estado.dlg = Dlg::da_parcela(p, None);
        }
    }
}

/// "Referente a": de onde veio a parcela (a OS, a compra, o PDV…) e, quando foi lançada à
/// mão, a descrição. O nome do cliente sai da etiqueta da OS — já está na primeira coluna —
/// e a descrição completa fica na dica.
fn referente_a(ui: &mut egui::Ui, estado: &EstadoTelaFinanceiro, p: &ItemTituloEmAberto) {
    let descricao = p
        .descricao
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());
    let (texto, tom) = estado.origem_da_parcela(p);
    let manual = !matches!(
        p.origem_modulo.as_str(),
        "os" | "os_peca" | "compras" | "pdv" | "vendas" | "estoque" | "financeiro_recorrencia"
    );
    let resp = match descricao {
        Some(d) if manual => ui.add(Rotulo::interface(d.to_owned()).cor(ui.cores().texto_medio)),
        _ => {
            let curto = texto.split_once(" — ").map_or(texto.as_str(), |(a, _)| a);
            ui.add(Etiqueta::nova(curto.to_owned(), tom))
        }
    };
    if let Some(d) = descricao {
        resp.on_hover_text(d.to_owned());
    }
}

/// Etiqueta colorida para o estado de uma parcela — a lista mostra qualquer estado agora
/// (`parcelas_no_periodo` não filtra), então além de `Aberta`/`Parcial` também chega
/// `Quitada`/`Cancelada`/`Renegociada` (rótulo neutro, caso padrão). Vencida pesa mais que
/// o estado em si, por isso entra primeiro na escolha do tom. Quitada é verde e diz "Recebida"
/// ou "Paga" conforme a aba — o que o usuário quer ler, não o termo do backend.
pub(super) fn etiqueta_estado_parcela(
    estado: EstadoParcela,
    vencida: bool,
    a_receber: bool,
) -> Etiqueta {
    match (estado, vencida) {
        (EstadoParcela::Quitada, _) => {
            Etiqueta::positiva(if a_receber { "Recebida" } else { "Paga" })
        }
        (EstadoParcela::Parcial, true) => Etiqueta::negativa("Parcial · vencida"),
        (EstadoParcela::Parcial, false) => Etiqueta::info("Parcial"),
        (EstadoParcela::Aberta, true) => Etiqueta::negativa("Vencida"),
        (EstadoParcela::Aberta, false) => Etiqueta::neutra("Aberta"),
        (outro, _) => Etiqueta::neutra(outro.rotulo()),
    }
}

/// Ordena `parcelas` pela coluna clicada no cabeçalho da [`Grade`] de `lista` (mesma ordem
/// das colunas: Contraparte, Categoria, Origem, Descrição, Parc., Vencimento, Valor, Recebido/Pago, Saldo, Estado). `nomes` resolve o nome de
/// exibição da contraparte — a própria coluna 0 ordena por ele, não pelo id.
pub(super) fn ordenar_parcelas(
    parcelas: &mut [ItemTituloEmAberto],
    nomes: &HashMap<Id, String>,
    categorias: &HashMap<Id, String>,
    coluna: usize,
    direcao: Direcao,
) {
    let nome_de = |p: &ItemTituloEmAberto| -> String {
        let Some(c) = p.contraparte else {
            return String::new();
        };
        let id = match c {
            Contraparte::Cliente(i)
            | Contraparte::Fornecedor(i)
            | Contraparte::Funcionario(i)
            | Contraparte::Socio(i)
            | Contraparte::Outro(i) => i,
        };
        nomes.get(&id).cloned().unwrap_or_default()
    };
    let cat_de = |p: &ItemTituloEmAberto| {
        p.categoria
            .and_then(|c| categorias.get(&c))
            .cloned()
            .unwrap_or_default()
    };
    parcelas.sort_by(|a, b| {
        let ordem = match coluna {
            0 => nome_de(a).cmp(&nome_de(b)),
            1 => cat_de(a).cmp(&cat_de(b)),
            2 => a.origem_modulo.cmp(&b.origem_modulo),
            3 => a.descricao.cmp(&b.descricao),
            4 => a.numero.cmp(&b.numero),
            5 => a.vencimento.cmp(&b.vencimento),
            6 => a.valor_original.cmp(&b.valor_original),
            7 => a.valor_baixado.cmp(&b.valor_baixado),
            8 => a.saldo().cmp(&b.saldo()),
            9 => a.estado.rotulo().cmp(b.estado.rotulo()),
            _ => std::cmp::Ordering::Equal,
        };
        match direcao {
            Direcao::Ascendente => ordem,
            Direcao::Descendente => ordem.reverse(),
        }
    });
}

/// A faixa acima da grade para quitar várias parcelas de uma vez: "Baixar várias" liga o
/// modo de seleção; com ele ligado, mostra quantas e quanto estão marcadas e o botão que abre
/// [`Dlg::BaixarLote`].
fn barra_selecao(ui: &mut egui::Ui, estado: &mut EstadoTelaFinanceiro) {
    let Some(ids) = &estado.selecao else { return };
    let quantas = ids.len();
    let total = estado
        .parcelas
        .iter()
        .filter(|p| ids.contains(&p.parcela))
        .fold(Dinheiro::ZERO, |acc, p| acc + p.saldo());
    Painel::novo()
        .realce(Tom::Info)
        .compacto()
        .mostrar(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(Rotulo::interface(format!(
                    "{} · {}",
                    cardeal_kernel::contagem(quantas, "selecionada", "selecionadas"),
                    total.formatar_com_simbolo()
                )));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            Botao::primario("Baixar selecionadas")
                                .tom(if estado.aba.a_receber() {
                                    Tom::Positivo
                                } else {
                                    Tom::Negativo
                                })
                                .pequeno()
                                .habilitado(quantas > 0),
                        )
                        .clicked()
                    {
                        estado.dlg = Dlg::BaixarLote {
                            data: Data::hoje(Fuso::BRASILIA).to_string(),
                            pagamento: crate::pagamento::EstadoPagamento::novo(MeioPagamento::Pix)
                                .com_todas_as_contas(),
                        };
                    }
                    if ui
                        .add(Botao::fantasma("Cancelar seleção").pequeno())
                        .clicked()
                    {
                        estado.selecao = None;
                    }
                });
            });
        });
    ui.add_space(Espaco::E8);
}

impl EstadoTelaFinanceiro {
    /// De onde veio a parcela, para a coluna Origem: a OS com o cliente, a compra, o PDV, a
    /// recorrência ou o lançamento manual — o que separa receita de serviço, custo de peça e
    /// despesa fixa sem abrir nada.
    pub(super) fn origem_da_parcela(&self, p: &ItemTituloEmAberto) -> (String, Tom) {
        let (texto, tom) = match p.origem_modulo.as_str() {
            "os" => {
                let os = p.origem_id.and_then(|id| self.origem_labels.get(&id));
                return (os.cloned().unwrap_or_else(|| "OS".to_owned()), Tom::Info);
            }
            "os_peca" => ("Peça de OS", Tom::Atencao),
            "compras" => ("Compra", Tom::Atencao),
            "pdv" => ("PDV", Tom::Positivo),
            "vendas" => ("Venda", Tom::Positivo),
            "estoque" => ("Estoque", Tom::Neutro),
            "financeiro_recorrencia" => ("Recorrência", Tom::Neutro),
            _ => ("Manual", Tom::Neutro),
        };
        (texto.to_owned(), tom)
    }

    pub(super) fn etiqueta_origem(&self, p: &ItemTituloEmAberto) -> Etiqueta {
        let (texto, tom) = self.origem_da_parcela(p);
        Etiqueta::nova(texto, tom)
    }
}
