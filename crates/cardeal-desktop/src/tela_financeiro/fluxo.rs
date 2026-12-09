//! As abas "Fluxo" (extrato do disponível) e "Bancos" (contas e saldos).

use super::*;

pub(super) fn painel_fluxo(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    ui.horizontal(|ui| {
        ui.add(Rotulo::sobrelinha("Período"));
        ui.add_space(Espaco::E8);
        if let Some(d) = Abas::nova(&[(30_i64, "30 dias"), (90, "90 dias"), (365, "12 meses")])
            .selecionada(estado.fluxo_dias)
            .id_salt("financeiro-fluxo-periodo")
            .mostrar(ui)
        {
            estado.fluxo_dias = d;
            estado.carregar_fluxo(motor, sessao);
        }
        ui.add_space(Espaco::E24);
        ui.add(Rotulo::sobrelinha("Ver"));
        ui.add_space(Espaco::E8);
        if let Some(nome) = estado.fluxo_conta.clone() {
            ui.add(Etiqueta::nova(format!("Só {nome}"), Tom::Neutro));
            ui.add_space(Espaco::E8);
            if ui
                .add(Botao::fantasma("Ver todas as contas").pequeno())
                .clicked()
            {
                estado.fluxo_conta = None;
            }
        } else if let Some(r) =
            Abas::nova(&[(0_u8, "Tudo"), (1, "Fluxo de caixa"), (2, "Fluxo bancário")])
                .selecionada(estado.fluxo_recorte)
                .id_salt("financeiro-fluxo-recorte")
                .mostrar(ui)
        {
            estado.fluxo_recorte = r;
        }
    });
    ui.add_space(Espaco::E12);

    // Fluxo de caixa é o local de "bater o caixa": o lojista confere o físico contra o
    // sistema, então os cards aqui são só saldo em caixa e saldo em bancos — nada de
    // "entrou/saiu no período" (isso mora nos cards de Contas a Receber/Pagar agora,
    // pedido explícito do usuário).
    let saldo_caixa: Dinheiro = estado
        .contas_disp
        .iter()
        .filter(|c| c.e_caixa)
        .map(|c| c.saldo)
        .fold(Dinheiro::ZERO, |a, b| a + b);
    let saldo_bancos: Dinheiro = estado
        .contas_disp
        .iter()
        .filter(|c| !c.e_caixa)
        .map(|c| c.saldo)
        .fold(Dinheiro::ZERO, |a, b| a + b);

    let tom_saldo = |s: Dinheiro| {
        if s.e_negativo() {
            Tom::Negativo
        } else {
            Tom::Neutro
        }
    };
    FaixaKpi::nova(vec![
        kpi(
            "Saldo em caixa",
            saldo_caixa,
            tom_saldo(saldo_caixa),
            Some("confira contra o caixa físico"),
        ),
        kpi(
            "Saldo em conta bancária",
            saldo_bancos,
            tom_saldo(saldo_bancos),
            None,
        ),
    ])
    .mostrar(ui);
    ui.add_space(Espaco::E16);

    // Só o que já aconteceu: o extrato vem das baixas realizadas até hoje — título em aberto
    // (mesmo lançado para daqui a 30 dias) mora em A pagar/A receber, não aqui.
    let caixas: std::collections::HashSet<&str> = estado
        .contas_disp
        .iter()
        .filter(|c| c.e_caixa)
        .map(|c| c.nome.as_str())
        .collect();
    let recorte = estado.fluxo_recorte;
    let so_conta = estado.fluxo_conta.as_deref();
    let movimentos: Vec<&ItemMovimentoDisponivel> = estado
        .extrato
        .iter()
        .filter(|m| so_conta.is_none_or(|c| m.conta_nome == c))
        .filter(|m| match recorte {
            1 => caixas.contains(m.conta_nome.as_str()),
            2 => !caixas.contains(m.conta_nome.as_str()),
            _ => true,
        })
        .collect();

    if movimentos.is_empty() {
        EstadoVazio::novo(
            Icone::Dinheiro,
            "Nenhum movimento no período. Aqui só entra o que de fato entrou ou saiu do caixa e \
             dos bancos — título ainda em aberto não aparece.",
        )
        .mostrar(ui);
        return;
    }

    ui.add(Rotulo::titulo_secao(so_conta.map_or_else(
        || "Extrato".to_owned(),
        |c| format!("Extrato de {c}"),
    )));
    ui.add_space(Espaco::E8);
    let mut acc = Dinheiro::ZERO;
    let linhas: Vec<(String, String, String, String, Dinheiro, Dinheiro)> = movimentos
        .iter()
        .map(|m| {
            acc += m.valor;
            // O mesmo nome da conta a pagar/receber que gerou o movimento; sem título por
            // trás (suprimento, sangria, venda direto no caixa), o histórico do lançamento.
            let nome = m
                .descricao_titulo
                .clone()
                .unwrap_or_else(|| m.historico.clone());
            let origem = estado.rotulo_origem(m).unwrap_or("—").to_owned();
            (
                m.data.formatar_curta(),
                nome,
                origem,
                m.conta_nome.clone(),
                m.valor,
                acc,
            )
        })
        .collect();
    // Origem só se algum movimento tem uma: sem nenhuma, era uma coluna inteira de "—".
    let com_origem = linhas.iter().any(|l| l.2 != "—");
    let mut colunas = vec![
        ColunaGrade::nova("Data").largura(96.0),
        ColunaGrade::nova("Lançamento"),
    ];
    if com_origem {
        colunas.push(ColunaGrade::nova("Origem").largura(170.0));
    }
    colunas.extend([
        ColunaGrade::nova("Conta").largura(140.0),
        ColunaGrade::nova("Valor").largura(130.0).numero(),
        ColunaGrade::nova("Acumulado").largura(130.0).numero(),
    ]);
    Grade::nova(colunas).mostrar(ui, linhas.len(), |i, row| {
        let (data, nome, origem, conta, valor, acumulado) = &linhas[i];
        row.col(|ui| {
            ui.add(Rotulo::campo(data.clone()));
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(nome.clone()));
        });
        if com_origem {
            row.col(|ui| {
                ui.add(Rotulo::campo(origem.clone()));
            });
        }
        row.col(|ui| {
            ui.add(Rotulo::campo(conta.clone()));
        });
        row.col(|ui| {
            ui.add(ValorDinheiro::novo(*valor).com_sinal());
        });
        row.col(|ui| {
            ui.add(ValorDinheiro::novo(*acumulado).por_sinal());
        });
    });
}
