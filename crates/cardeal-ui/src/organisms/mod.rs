//! Camada 3 (organisms): peças de tela inteiras, montadas só a partir de átomos/moléculas.
//! `docs/12-ui-ux.md` §7.

mod abas_em_grupos;
mod agenda_calendario;
mod agenda_mes;
mod arvore_hierarquia;
mod cartao;
mod colunas_cartoes;
mod colunas_dialogo;
mod confirmacao;
mod decomposicao_preco;
mod dialogo;
mod faixa_kpi;
mod gaveta;
mod grade;
mod grafico;
mod grafico_linha;
mod janela;
mod layout_tela;
mod notificacoes;
mod painel;
mod painel_margem;
mod paleta_comandos;
mod previa_relatorio;
mod seletor_em_arvore;
mod seletor_pagamento;
mod sidebar;
mod tela_entrada;

pub use abas_em_grupos::{AbasEmGrupos, Grupo};
pub use agenda_calendario::{AcaoAgenda, AgendaCalendario, BlocoAgenda, ModoCalendario, TagAgenda};
pub use agenda_mes::AgendaMes;
pub use arvore_hierarquia::{ArvoreHierarquia, NoArvore, RespostaArvore};
pub use cartao::Cartao;
pub use colunas_cartoes::ColunasCartoes;
pub use colunas_dialogo::ColunasDialogo;
pub use confirmacao::{dialogo_confirmacao, dialogo_confirmacao_primaria, RespostaConfirmacao};
pub use decomposicao_preco::{DecomposicaoDePreco, LinhaDecomposicao};
pub use dialogo::Dialogo;
pub use faixa_kpi::FaixaKpi;
pub use gaveta::Gaveta;
pub use grade::{ColunaGrade, Direcao, Grade, LinhaGrade, Ordenacao, RespostaGrade};
pub use grafico::{GraficoBarras, GraficoBarrasHorizontais, ItemBarraHorizontal, SerieBarras};
pub use grafico_linha::GraficoLinha;
pub use janela::{AcaoDaBarra, Janela};
pub use layout_tela::{
    colunas_com_pesos, habilitar_consultor, habilitar_relatorios, pedido_de_consultor,
    pedido_de_relatorios, pedir_consultor, LayoutTela,
};
pub use notificacoes::{notificar, Notificacao, Notificacoes, Tom};
pub use painel::Painel;
pub use painel_margem::PainelMargem;
pub use paleta_comandos::{ItemComando, PaletaComandos};
pub use previa_relatorio::{ColunaPrevia, LinhaPrevia, PreviaRelatorio};
pub use seletor_em_arvore::{caminho_do_no, filtrar_nos, EstadoSeletorArvore, SeletorEmArvore};
pub use seletor_pagamento::{CondicaoPagamento, RespostaPagamento, SeletorPagamento};
pub use sidebar::{GrupoSidebar, ItemSidebar, Sidebar};
pub use tela_entrada::TelaEntrada;
