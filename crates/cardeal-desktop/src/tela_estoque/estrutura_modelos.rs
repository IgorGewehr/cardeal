//! "Usar um modelo" da aba Estrutura: a empresa escolhe um modelo pronto (supermercado,
//! assistência técnica…), vê o que ele cria e monta a árvore com um clique — já com os nomes de
//! nível do setor ("Departamento › Categoria › Subcategoria"). Só cria o que falta; nunca mexe
//! no que a empresa já cadastrou.

use super::*;
use mod_estoque::hierarquia::definir_nomes_dos_niveis;
use mod_estoque::{AplicarModeloDeEstrutura, EstruturaImportada, ResumoDeModelo};

/// Os modelos lidos e o escolhido.
#[derive(Default)]
pub(super) struct EstadoModelos {
    modelos: Vec<ResumoDeModelo>,
    escolhido: Option<usize>,
}

impl EstadoModelos {
    fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        self.modelos = motor
            .consultar(
                sessao,
                "estoque.modelos_de_estrutura.v1",
                &mod_estoque::ModelosDeEstrutura,
            )
            .unwrap_or_default();
        self.escolhido = if self.modelos.is_empty() {
            None
        } else {
            Some(0)
        };
    }
}

/// Lê os nomes que a empresa dá aos níveis e passa a mostrá-los em todo o app. Chamado no login
/// e quando o estoque carrega; falha de leitura deixa os nomes padrão.
pub(crate) fn carregar_nomes_dos_niveis(motor: &Motor, sessao: &Sessao) {
    let nomes: Result<Vec<String>, _> = motor.consultar(
        sessao,
        "estoque.nomes_dos_niveis.v1",
        &mod_estoque::NomesDosNiveis,
    );
    // Sem leitura válida, volta ao padrão: nunca ficam os nomes da empresa anterior.
    definir_nomes_dos_niveis(nomes.ok().and_then(|n| <[String; 4]>::try_from(n).ok()));
}

pub(super) fn abrir(motor: &Motor, sessao: &Sessao, estado: &mut EstadoTelaEstoque) {
    estado.est.modelos.carregar(motor, sessao);
    estado.dlg = Dlg::ModeloDeEstrutura;
}

fn aplicar(
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) -> Result<EstruturaImportada, String> {
    let Some(m) = estado
        .est
        .modelos
        .escolhido
        .and_then(|i| estado.est.modelos.modelos.get(i))
    else {
        return Err("Escolha um modelo.".to_owned());
    };
    let r: EstruturaImportada = motor
        .executar(
            sessao,
            "estoque.aplicar_modelo_de_estrutura.v1",
            &AplicarModeloDeEstrutura {
                modelo: m.id.clone(),
            },
        )
        .map_err(|e| e.mensagem)?;
    carregar_nomes_dos_niveis(motor, sessao);
    estado.carregar(motor, sessao);
    Ok(r)
}

pub(super) fn dialogo(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaEstoque,
) {
    let fechar = Dialogo::nova("Montar a estrutura a partir de um modelo")
        .largura(620.0)
        .mostrar(ctx, estado, corpo, |ui, estado| {
            let pode = estado.est.modelos.escolhido.is_some();
            if ui
                .add(Botao::primario("Montar estrutura").habilitado(pode))
                .clicked()
            {
                match aplicar(motor, sessao, estado) {
                    Ok(r) => {
                        notificar(
                            ui.ctx(),
                            Notificacao::sucesso(if r.criados == 0 {
                                "A estrutura já estava completa".to_owned()
                            } else {
                                cardeal_kernel::contagem(
                                    r.criados,
                                    "grupo criado",
                                    "grupos criados",
                                )
                            }),
                        );
                        estado.dlg = Dlg::Fechado;
                    }
                    Err(e) => notificar(ui.ctx(), Notificacao::erro(e)),
                }
            }
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                estado.dlg = Dlg::Fechado;
            }
        });
    if fechar {
        estado.dlg = Dlg::Fechado;
    }
}

fn corpo(ui: &mut egui::Ui, estado: &mut EstadoTelaEstoque) {
    ui.add(Rotulo::apoio(
        "Escolha o modelo mais parecido com o seu negócio. Ele cria os grupos que faltam e não \
         mexe no que você já cadastrou — depois você renomeia, apaga ou acrescenta o que quiser, \
         e cada nível pode ter margem e perfil fiscal próprios.",
    ));
    ui.add_space(Espaco::E12);
    let m = &mut estado.est.modelos;
    let opcoes: Vec<(usize, String)> = m
        .modelos
        .iter()
        .enumerate()
        .map(|(i, r)| (i, r.nome.clone()))
        .collect();
    SeletorOpcao::novo("Modelo", &mut m.escolhido)
        .opcoes(opcoes)
        .mostrar(ui);
    let Some(r) = m.escolhido.and_then(|i| m.modelos.get(i)) else {
        return;
    };
    ui.add_space(Espaco::E12);
    ui.add(Rotulo::interface(r.descricao.clone()));
    ui.add_space(Espaco::E12);
    FaixaKpi::nova(vec![
        CartaoKpi::contagem("Grupos que ele cria", r.grupos).tom(Tom::Positivo),
        CartaoKpi::contagem(
            "Níveis",
            r.niveis.iter().filter(|n| !n.is_empty()).count().min(3),
        )
        .tom(Tom::Neutro),
    ])
    .mostrar(ui);
    ui.add_space(Espaco::E12);
    ui.add(Rotulo::sobrelinha(
        r.niveis[..r.niveis.len().min(3)].join(" › "),
    ));
    ui.add_space(Espaco::E4);
    ui.horizontal_wrapped(|ui| {
        for n in r.primeiro_nivel.iter().take(24) {
            ui.add(Etiqueta::neutra(n.clone()));
        }
    });
}
