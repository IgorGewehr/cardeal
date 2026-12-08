//! "Editar" de um serviço da OS: corrige a descrição, o valor e as horas previstas de uma mão
//! de obra já lançada (`os.editar_item_mao_de_obra.v1`). O total da OS acompanha.

use super::*;

/// O formulário.
pub(super) struct FormEditarServico {
    item: Id,
    descricao: String,
    valor: String,
    horas: String,
}

impl FormEditarServico {
    pub(super) fn de_item(item: &mod_os::ItemMaoDeObra) -> Self {
        Self {
            item: item.id,
            descricao: item.descricao.clone(),
            valor: item.valor.formatar(),
            horas: item.horas.map(|h| h.formatar(1)).unwrap_or_default(),
        }
    }
}

/// O dialog. Fecha voltando ao detalhe.
pub(super) fn dialogo_editar_servico(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaOs,
) {
    let Some(os) = estado.detalhe.as_ref().map(|d| d.ordem.id) else {
        estado.dlg = Dlg::Fechado;
        return;
    };
    let mut salvar = false;
    let mut cancelar = false;
    let fechar = Dialogo::nova("Editar serviço").pequeno().mostrar(
        ctx,
        estado,
        |ui, estado| {
            let Dlg::EditarServico(f) = &mut estado.dlg else {
                return;
            };
            ui.add(Campo::novo("Serviço", &mut f.descricao).marcador("Ex.: troca de tela"));
            ui.columns(2, |c| {
                c[0].add(Campo::novo("Valor", &mut f.valor).marcador("80,00"));
                c[1].add(Campo::novo("Horas previstas", &mut f.horas).marcador("opcional"));
            });
        },
        |ui, _| {
            salvar = ui.add(Botao::primario("Salvar")).clicked();
            cancelar = ui.add(Botao::secundario("Cancelar")).clicked();
        },
    );
    if fechar || cancelar {
        estado.dlg = Dlg::Detalhe;
        return;
    }
    if !salvar {
        return;
    }
    let Dlg::EditarServico(f) = &estado.dlg else {
        return;
    };
    if f.descricao.trim().is_empty() {
        notificar(ctx, Notificacao::aviso("Descreva o serviço."));
        return;
    }
    let Ok(valor) = f.valor.trim().parse::<Dinheiro>() else {
        notificar(
            ctx,
            Notificacao::aviso("Valor inválido — use o formato 80,00"),
        );
        return;
    };
    let horas = match f.horas.trim() {
        "" => None,
        h => match Quantidade::de_str(h) {
            Ok(q) if q.e_positiva() => Some(q),
            _ => {
                notificar(
                    ctx,
                    Notificacao::aviso(
                        "Horas inválidas — use, por exemplo, 1,5 ou deixe em branco",
                    ),
                );
                return;
            }
        },
    };
    let cmd = mod_os::EditarItemMaoDeObra {
        ordem_servico: os,
        item: f.item,
        descricao: f.descricao.trim().to_owned(),
        valor,
        horas,
    };
    aplicar_e_recarregar(
        ctx,
        motor,
        sessao,
        estado,
        os,
        "os.editar_item_mao_de_obra.v1",
        &cmd,
        "Serviço atualizado",
    );
}
