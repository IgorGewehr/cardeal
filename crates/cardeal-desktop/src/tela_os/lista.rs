//! A listagem de OS: indicadores da fila ativa, busca/filtro (no motor) e a grade.

use super::*;

pub(super) fn lista(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaOs) {
    // Visões rápidas: as faturadas saem da fila ativa, então precisam de um atalho à vista
    // (e fora do early-return abaixo, senão sem OS em aberto a tela nem as oferece).
    let atual = estado.filtro_status.unwrap_or(FiltroStatusOs::Ativas);
    let mut abas = Abas::nova(&[
        (FiltroStatusOs::Ativas, "Em aberto"),
        (FiltroStatusOs::Um(EstadoOs::Faturada), "Faturadas"),
        (FiltroStatusOs::EmGarantia, "Em garantia"),
        (FiltroStatusOs::Todos, "Todas"),
    ])
    .id_salt("os-visao");
    if matches!(
        atual,
        FiltroStatusOs::Ativas
            | FiltroStatusOs::Todos
            | FiltroStatusOs::EmGarantia
            | FiltroStatusOs::Um(EstadoOs::Faturada)
    ) {
        abas = abas.selecionada(atual);
    }
    if let Some(nova) = abas.mostrar(ui) {
        estado.filtro_status = Some(nova);
        estado.buscar_ordens(motor, sessao);
    }
    ui.add_space(Espaco::E8);

    let sem_busca = estado.busca.trim().is_empty()
        && matches!(estado.filtro_status, None | Some(FiltroStatusOs::Ativas));
    if estado.ativas.is_empty() && estado.ordens.is_empty() && sem_busca {
        if estado.erro.is_none()
            && EstadoVazio::novo(Icone::Ferramenta, "Nenhuma ordem em aberto.")
                .acao("Abrir a primeira OS")
                .mostrar(ui)
        {
            estado.dlg = Dlg::nova();
        }
        return;
    }

    // Saúde do pipeline (`docs/12-ui-ux.md` §6): sempre sobre a fila ativa inteira, não sobre
    // o que a busca/filtro está mostrando agora.
    let valor_parado = estado
        .ativas
        .iter()
        .fold(Dinheiro::ZERO, |acc, os| acc + os.valor_total);
    let hoje = Data::hoje(Fuso::BRASILIA);
    let contar =
        |f: &dyn Fn(&OrdemServico) -> bool| estado.ativas.iter().filter(|os| f(os)).count();
    let atrasadas = contar(&|os| os.ficha.atrasada_em(hoje));
    let aguardando_cliente = contar(&|os| os.estado == EstadoOs::AguardandoAprovacao);
    let prontas = contar(&|os| os.estado == EstadoOs::Concluida);
    FaixaKpi::nova(vec![
        CartaoKpi::contagem("Ordens em aberto", estado.ativas.len()).variacao(format!(
            "{} em serviços",
            valor_parado.formatar_com_simbolo()
        )),
        CartaoKpi::contagem("Atrasadas", atrasadas).variacao("passaram da previsão"),
        CartaoKpi::contagem("Aguardando aprovação", aguardando_cliente)
            .variacao("orçamento com o cliente"),
        CartaoKpi::contagem("Prontas", prontas).variacao("avisar o cliente e faturar"),
    ])
    .mostrar(ui);

    let filtro_antes = estado.filtro_status;
    let busca_mudou = BarraFiltros::nova(&mut estado.busca)
        .marcador("Buscar por nº, aparelho, defeito ou cliente")
        .filtro(|ui| {
            SeletorOpcao::novo("Status", &mut estado.filtro_status)
                .sem_rotulo()
                .opcao(FiltroStatusOs::Ativas, "Ativas (padrão)")
                .opcao(FiltroStatusOs::Todos, "Todas")
                .opcoes(
                    [
                        EstadoOs::Aberta,
                        EstadoOs::EmDiagnostico,
                        EstadoOs::AguardandoAprovacao,
                        EstadoOs::Aprovada,
                        EstadoOs::EmExecucao,
                        EstadoOs::Concluida,
                        EstadoOs::Faturada,
                        EstadoOs::Cancelada,
                        EstadoOs::Reprovada,
                    ]
                    .map(|e| (FiltroStatusOs::Um(e), estado_etiqueta(e).0)),
                )
                .mostrar(ui);
        })
        .mostrar(ui);
    if busca_mudou || estado.filtro_status != filtro_antes {
        estado.buscar_ordens(motor, sessao);
    }

    let indices: Vec<usize> = (0..estado.ordens.len()).collect();
    let colunas = vec![
        ColunaGrade::nova("Nº").largura(56.0).numero(),
        ColunaGrade::nova("Aparelho"),
        ColunaGrade::nova("Cliente").largura(180.0),
        // Estado cabe "Aguardando aprovação" mesmo encolhido numa tela de 1280; Ações cabe
        // "Editar" e "Excluir" (~130), e Previsão, "06/12 · atrasada".
        ColunaGrade::nova("Estado").largura(180.0),
        ColunaGrade::nova("Previsão").largura(140.0),
        ColunaGrade::nova("Total").largura(110.0).numero(),
        ColunaGrade::nova("Ações").largura(AcoesRegistro::LARGURA_COLUNA),
    ];
    let mut acao_clicada = None;
    let resposta = Grade::nova(colunas)
        .com_acoes()
        .ordenacao(estado.ordenacao.atual())
        .vazio("Nenhuma ordem para essa busca/filtro de status.")
        .mostrar(ui, indices.len(), |i, row| {
            let os = &estado.ordens[indices[i]];
            row.col(|ui| {
                ui.add(Rotulo::interface(os.numero.to_string()));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(equipamento_label(os).to_owned()));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(nome_cliente(
                    &estado.clientes,
                    os.cliente,
                )));
            });
            row.col(|ui| {
                if estado.em_garantia.contains(&os.id) {
                    ui.add(Etiqueta::atencao("Em garantia"));
                } else {
                    let (rotulo, tom) = estado_etiqueta(os.estado);
                    ui.add(Etiqueta::nova(rotulo, tom));
                }
            });
            row.col(|ui| match etiqueta_previsao(os, hoje) {
                Some(e) => {
                    ui.add(e);
                }
                None => {
                    ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
                }
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(os.valor_total));
            });
            row.col(|ui| {
                // Só sobrescreve quando ESTA linha foi clicada: o closure roda uma vez por
                // linha, e atribuir o `None` das outras apagava o clique de qualquer linha que
                // não fosse a última.
                if let Some(a) = AcoesRegistro::novo()
                    .excluir(pode_cancelar(os.estado))
                    .mostrar(ui)
                {
                    acao_clicada = Some((
                        a,
                        os.id,
                        os.equipamento.clone(),
                        equipamento_label(os).to_owned(),
                        FormFicha::de(&os.ficha),
                        os.garantia_dias == 0,
                    ));
                }
            });
        });

    if let Some((coluna, direcao)) = estado.ordenacao.clicar(&resposta) {
        ordenar_ordens(&mut estado.ordens, &estado.clientes, coluna, direcao);
    }
    if let Some((acao, id, equipamento, rotulo, ficha, sem_garantia)) = acao_clicada {
        match acao {
            AcaoRegistro::Editar => {
                estado.editar_equipamento = equipamento;
                estado.editar_ficha = ficha;
                estado.sem_garantia = sem_garantia;
                estado.editar_complemento_defeito.clear();
                estado.dlg = Dlg::EditarDados(id);
            }
            AcaoRegistro::Excluir => estado.confirmar_exclusao = Some((id, rotulo)),
        }
    } else if let Some(i) = resposta.linha_clicada {
        let id = estado.ordens[indices[i]].id;
        estado.abrir_detalhe(motor, sessao, id);
    }
}

/// Ordena `ordens` pela coluna clicada no cabeçalho da [`Grade`] (Nº, Aparelho, Cliente,
/// Estado, Total).
pub(super) fn ordenar_ordens(
    ordens: &mut [OrdemServico],
    clientes: &[ItemPessoa],
    coluna: usize,
    direcao: Direcao,
) {
    ordens.sort_by(|a, b| {
        let ordem = match coluna {
            0 => a.numero.cmp(&b.numero),
            1 => equipamento_label(a).cmp(equipamento_label(b)),
            2 => nome_cliente(clientes, a.cliente).cmp(nome_cliente(clientes, b.cliente)),
            3 => estado_etiqueta(a.estado).0.cmp(estado_etiqueta(b.estado).0),
            // Sem previsão vai para o fim na ordem crescente.
            4 => match (a.ficha.previsao_entrega, b.ficha.previsao_entrega) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            },
            5 => a.valor_total.cmp(&b.valor_total),
            _ => std::cmp::Ordering::Equal,
        };
        match direcao {
            Direcao::Ascendente => ordem,
            Direcao::Descendente => ordem.reverse(),
        }
    });
}
