//! "Contas em atraso": a lista do que venceu e continua em aberto, a receber ou a pagar
//! (cada uma na sua), aberta pelo quadro "Em atraso" do Dashboard. Cada linha tem as ações de
//! trabalho — baixar, editar, excluir — que abrem o mesmo diálogo da lista de contas.

use cardeal_ui::molecules::AcoesLinha;

use super::ajustes::SecaoAjuste;
use super::*;

/// As contas vencidas e em aberto da espécie, as mais antigas primeiro.
fn vencidas(estado: &EstadoTelaFinanceiro, receber: bool, hoje: Data) -> Vec<ItemTituloEmAberto> {
    let origem = if receber {
        &estado.abertos_receber
    } else {
        &estado.abertos_pagar
    };
    let mut v: Vec<ItemTituloEmAberto> = origem
        .iter()
        .filter(|p| p.vencimento < hoje && p.saldo().e_positivo())
        .cloned()
        .collect();
    v.sort_by_key(|p| p.vencimento);
    v
}

pub(super) fn dialogo(
    ctx: &egui::Context,
    sessao: &Sessao,
    estado: &mut EstadoTelaFinanceiro,
    receber: bool,
) {
    let hoje = Data::hoje(Fuso::BRASILIA);
    let lista = vencidas(estado, receber, hoje);
    let total = lista.iter().fold(Dinheiro::ZERO, |a, p| a + p.saldo());
    let baixar = sessao.concede(if receber {
        "financeiro.receber.baixar"
    } else {
        "financeiro.pagar.baixar"
    });
    let editar = sessao.concede("financeiro.titulo.editar");
    let excluir = sessao.concede("financeiro.titulo.excluir");
    let mut acao: Option<(usize, usize)> = None;
    let titulo = if receber {
        "Contas a receber em atraso"
    } else {
        "Contas a pagar em atraso"
    };
    let fechar = Dialogo::nova(titulo)
        .descricao(format!(
            "{} · {} em aberto. Baixe, edite ou exclua direto daqui.",
            cardeal_kernel::contagem(lista.len(), "conta", "contas"),
            total.formatar_com_simbolo()
        ))
        .largura(900.0)
        .alto()
        .mostrar(
            ctx,
            estado,
            |ui, estado| {
                if lista.is_empty() {
                    ui.add(Rotulo::apoio("Nada vencido em aberto."));
                    return;
                }
                let mut rotulos: Vec<&str> = Vec::new();
                if baixar {
                    rotulos.push(if receber { "Receber" } else { "Pagar" });
                }
                if editar {
                    rotulos.push("Editar");
                }
                if excluir {
                    rotulos.push("Excluir");
                }
                let perigosa = rotulos.iter().position(|r| *r == "Excluir");
                let colunas = vec![
                    ColunaGrade::nova("Vencimento").largura(110.0),
                    ColunaGrade::nova("Atraso").largura(90.0),
                    ColunaGrade::nova("Descrição"),
                    ColunaGrade::nova("Pessoa/Empresa").largura(190.0),
                    ColunaGrade::nova("Valor").largura(120.0).numero(),
                    ColunaGrade::nova("").largura(260.0),
                ];
                Grade::nova(colunas).mostrar(ui, lista.len(), |i, row| {
                    let p = &lista[i];
                    row.col(|ui| {
                        ui.add(Rotulo::interface(p.vencimento.formatar()));
                    });
                    row.col(|ui| {
                        let dias = p.vencimento.dias_ate(hoje).max(0);
                        ui.add(Etiqueta::nova(format!("{dias} dias"), Tom::Negativo));
                    });
                    row.col(|ui| {
                        let d = p.descricao.clone().unwrap_or_else(|| "—".to_owned());
                        ui.add(Rotulo::interface(d.clone())).on_hover_text(d);
                    });
                    row.col(|ui| {
                        ui.add(Rotulo::interface(estado.nome_contraparte(&p.contraparte)));
                    });
                    row.col(|ui| {
                        ui.add(ValorDinheiro::novo(p.saldo()));
                    });
                    row.col(|ui| {
                        let mut a = AcoesLinha::novas(&rotulos);
                        if let Some(k) = perigosa {
                            a = a.perigosa(k);
                        }
                        if let Some(k) = a.mostrar(ui) {
                            acao = Some((i, k));
                        }
                    });
                });
            },
            |ui, estado| {
                if ui.add(Botao::secundario("Fechar")).clicked() {
                    estado.dlg = Dlg::Fechado;
                }
            },
        );
    if fechar {
        estado.dlg = Dlg::Fechado;
        return;
    }
    let Some((i, k)) = acao else { return };
    // Os rótulos presentes, na mesma ordem em que foram montados.
    let mut quais = Vec::new();
    if baixar {
        quais.push("baixar");
    }
    if editar {
        quais.push("editar");
    }
    if excluir {
        quais.push("excluir");
    }
    let secao = match quais.get(k).copied() {
        Some("editar") => Some(SecaoAjuste::Editar),
        Some("excluir") => Some(SecaoAjuste::Cancelar),
        _ => None,
    };
    estado.dlg = Dlg::da_parcela(&lista[i], secao);
}
