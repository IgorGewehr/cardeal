//! Cadastros › Centros de custo: as áreas da empresa (Administrativo, Comercial, Fábrica,
//! Logística) para onde o lançamento aponta o gasto. Sem escolha, o lançamento fica em "Geral".

use super::*;

pub(super) fn painel(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
) {
    let pode = sessao.concede("financeiro.centro_custo.criar");
    ui.add(Rotulo::apoio(
        "Para saber quanto cada área gasta. Escolher um centro no lançamento é opcional: sem \
         escolha, o gasto fica em \"Geral\".",
    ));
    ui.add_space(Espaco::E12);
    if estado.centros.is_empty() {
        let mut novo = false;
        let vazio = EstadoVazio::novo(Icone::Grafico, "Nenhum centro de custo cadastrado ainda.");
        if pode {
            novo = vazio.acao("+ Novo centro de custo").mostrar(ui);
        } else {
            vazio.mostrar(ui);
        }
        if novo {
            estado.dlg_rapido = Some(DlgRapido::Centro {
                nome: String::new(),
            });
        }
        return;
    }
    let mut novo = false;
    let mut desativar: Option<(Id, String)> = None;
    Painel::novo()
        .titulo(format!("Centros de custo · {}", estado.centros.len()))
        .compacto()
        .mostrar_com_acoes(
            ui,
            |ui| {
                if pode {
                    novo = ui
                        .add(Botao::secundario("+ Novo centro de custo").pequeno())
                        .clicked();
                }
            },
            |ui| {
                let colunas = vec![
                    ColunaGrade::nova("Nome"),
                    ColunaGrade::nova("").largura(120.0),
                ];
                Grade::nova(colunas).mostrar(ui, estado.centros.len(), |i, row| {
                    let c = &estado.centros[i];
                    row.col(|ui| {
                        ui.add(Rotulo::interface(c.nome.clone()));
                    });
                    row.col(|ui| {
                        if pode
                            && cardeal_ui::molecules::AcoesLinha::novas(&["Desativar"])
                                .perigosa(0)
                                .mostrar(ui)
                                == Some(0)
                        {
                            desativar = Some((c.id, c.nome.clone()));
                        }
                    });
                });
            },
        );
    if novo {
        estado.dlg_rapido = Some(DlgRapido::Centro {
            nome: String::new(),
        });
    }
    if let Some((id, nome)) = desativar {
        match motor.executar(
            sessao,
            "financeiro.desativar_centro_custo.v1",
            &mod_financeiro::DesativarCentroDeCusto { centro: id },
        ) {
            Ok(()) => {
                estado.carregar_centros(motor, sessao);
                notificar(
                    ui.ctx(),
                    Notificacao::sucesso(format!(
                        "\"{nome}\" desativado. Os lançamentos antigos mantêm o vínculo."
                    )),
                );
            }
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
}
