//! Configurações › Registro de ações: quem fez o quê e quando, lido da trilha de auditoria
//! (`empresa.registro_acoes.v1`), e se a corrente de hash da trilha confere.
//!
//! Só leitura, e só para quem administra os usuários. Entra na trilha o que mexe em dinheiro,
//! estoque, nota ou acesso (baixas, estornos, cancelamentos, notas emitidas, usuários) — o
//! comando e quem o executou, nunca os dados digitados.

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::Fuso;
use cardeal_modkit::Icone;
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo};
use cardeal_ui::molecules::{Abas, EstadoVazio};
use cardeal_ui::organisms::{ColunaGrade, Grade};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_empresa::{RegistroDeAcoes, RegistroLido};

/// A permissão que abre a aba.
pub(super) const PERMISSAO: &str = "empresa.usuarios.gerenciar";

/// O registro lido e o recorte escolhido.
#[derive(Default)]
pub(super) struct EstadoRegistro {
    lido: Option<RegistroLido>,
    erro: Option<String>,
    /// A área escolhida (`None` = todas).
    area: Option<&'static str>,
}

impl EstadoRegistro {
    pub(super) fn carregar(motor: &Motor, sessao: &Sessao) -> Self {
        if !sessao.concede(PERMISSAO) {
            return Self::default();
        }
        match motor.consultar(
            sessao,
            "empresa.registro_acoes.v1",
            &RegistroDeAcoes::default(),
        ) {
            Ok(lido) => Self {
                lido: Some(lido),
                ..Self::default()
            },
            Err(e) => Self {
                erro: Some(e.mensagem),
                ..Self::default()
            },
        }
    }
}

/// Desenha a seção; devolve `true` quando pedem para ler de novo.
pub(super) fn secao(ui: &mut egui::Ui, estado: &mut EstadoRegistro) -> bool {
    let mut atualizar = false;
    ui.horizontal(|ui| {
        ui.add(Rotulo::titulo_secao("Registro de ações"));
        ui.add_space(Espaco::E12);
        atualizar = ui.add(Botao::fantasma("Atualizar").pequeno()).clicked();
    });
    ui.add_space(Espaco::E4);
    ui.add(Rotulo::apoio(
        "O que mexe em dinheiro, estoque, notas e acesso fica registrado com quem fez e quando. \
         O registro não se apaga nem se edita pelo sistema.",
    ));
    ui.add_space(Espaco::E12);

    if let Some(e) = &estado.erro {
        ui.add(cardeal_ui::molecules::MensagemErro::nova(e.clone()));
        return atualizar;
    }
    let Some(lido) = &estado.lido else {
        return atualizar;
    };

    // A conferência da corrente: cada registro carrega o hash do anterior, então mexer num
    // deles direto no banco aparece aqui.
    ui.add(match lido.quebra_em {
        None => Etiqueta::positiva("Íntegro: nenhum registro foi alterado ou removido"),
        Some(seq) => Etiqueta::negativa(format!(
            "Alterado: o registro nº {seq} não confere — algo mexeu no banco por fora do sistema"
        )),
    });
    ui.add_space(Espaco::E12);

    if lido.acoes.is_empty() {
        EstadoVazio::novo(
            Icone::Chave,
            "Nenhuma ação registrada ainda. Baixas, estornos, notas e mudanças de usuário \
             aparecem aqui assim que acontecerem.",
        )
        .mostrar(ui);
        return atualizar;
    }

    // As áreas presentes, na ordem em que aparecem pela primeira vez (a mais recente antes).
    let mut areas: Vec<&'static str> = Vec::new();
    for a in &lido.acoes {
        if !areas.contains(&a.area()) {
            areas.push(a.area());
        }
    }
    let mut itens: Vec<(Option<&'static str>, &str)> = vec![(None, "Todas")];
    itens.extend(areas.iter().map(|a| (Some(*a), *a)));
    if let Some(a) = Abas::nova(&itens)
        .selecionada(estado.area)
        .id_salt("config-registro-area")
        .mostrar(ui)
    {
        estado.area = a;
    }
    ui.add_space(Espaco::E8);

    let fuso = Fuso::BRASILIA;
    let linhas: Vec<_> = lido
        .acoes
        .iter()
        .filter(|a| estado.area.is_none_or(|x| a.area() == x))
        .collect();
    Grade::nova(vec![
        ColunaGrade::nova("Quando").largura(140.0),
        ColunaGrade::nova("Quem").largura(150.0),
        ColunaGrade::nova("Área").largura(150.0),
        ColunaGrade::nova("O que foi feito"),
    ])
    .id_salt("config-registro")
    .mostrar(ui, linhas.len(), |i, row| {
        let a = linhas[i];
        row.col(|ui| {
            ui.add(Rotulo::campo(a.quando.formatar(fuso)));
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(a.usuario.clone()));
        });
        row.col(|ui| {
            ui.add(Rotulo::campo(a.area()));
        });
        row.col(|ui| {
            ui.add(Rotulo::interface(a.descricao()));
        });
    });
    atualizar
}
