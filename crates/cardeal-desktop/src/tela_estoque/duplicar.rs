//! "Duplicar cadastro": parte de um produto parecido (mesmo grupo, NCM, perfil fiscal, margem…)
//! e pede só o que muda — o nome e, se já souber, o código de barras. Quem cadastra muita
//! variação (sabor, tamanho, marca) não repete o preenchimento.

use super::*;
use mod_estoque::{DuplicarProduto, ProdutoCriado};

/// O que a pessoa digita ao duplicar.
#[derive(Default)]
pub(super) struct EstadoDuplicar {
    produto: Option<Id>,
    nome: String,
    codigo_barras: String,
}

pub(super) fn abrir(estado: &mut EstadoTelaEstoque, indice: usize) {
    let Some(p) = estado.produtos.get(indice) else {
        return;
    };
    estado.dup = EstadoDuplicar {
        produto: Some(p.produto),
        nome: p.nome.clone(),
        codigo_barras: String::new(),
    };
    estado.movimentos.clear();
    estado.dlg = Dlg::Duplicar;
}

fn duplicar(ctx: &egui::Context, motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaEstoque) {
    let Some(origem) = estado.dup.produto else {
        return;
    };
    let r: Result<ProdutoCriado, _> = motor.executar(
        sessao,
        "estoque.duplicar_produto.v1",
        &DuplicarProduto {
            origem,
            nome: estado.dup.nome.clone(),
            codigo_barras: (!estado.dup.codigo_barras.trim().is_empty())
                .then(|| estado.dup.codigo_barras.clone()),
        },
    );
    match r {
        Ok(_) => {
            estado.dlg = Dlg::Fechado;
            estado.carregar(motor, sessao);
            notificar(ctx, Notificacao::sucesso("Cadastro duplicado"));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

pub(super) fn dialogo(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    let enter =
        ctx.input(|i| i.key_pressed(egui::Key::Enter)) && !ctx.memory(|m| m.any_popup_open());
    let fechar = Dialogo::nova("Duplicar cadastro").largura(520.0).mostrar(
        ctx,
        estado,
        |ui, estado| {
            ui.add(Rotulo::apoio(
                "O novo produto nasce igual ao original — grupo, unidade, NCM, perfil fiscal, \
                 margem e comissão —, sem estoque e sem código de barras. Troque o nome para o \
                 que muda (sabor, tamanho, marca).",
            ));
            ui.add_space(Espaco::E12);
            ui.add(Campo::novo("Nome do novo produto", &mut estado.dup.nome));
            ui.add_space(Espaco::E12);
            ui.add(
                Campo::novo("Código de barras (opcional)", &mut estado.dup.codigo_barras)
                    .marcador("GTIN / EAN do novo item"),
            );
        },
        |ui, estado| {
            let pronto = !estado.dup.nome.trim().is_empty();
            let clicou = ui
                .add(Botao::primario("Duplicar").habilitado(pronto))
                .clicked();
            if (clicou || enter) && pronto {
                duplicar(ui.ctx(), motor, sessao, estado);
            }
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                estado.dlg = Dlg::Fechado;
            }
        },
    );
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}
