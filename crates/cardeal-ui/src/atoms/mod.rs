//! Camada 1 (atoms): as menores peças com aparência própria, todas construídas só a partir
//! dos tokens da Camada 0. `docs/12-ui-ux.md` §7.

mod ajuda;
mod botao;
mod botao_chevron;
mod botao_janela;
mod caixa;
mod campo_texto;
mod codigo_qr;
mod divisor;
mod etiqueta;
mod icone;
mod rotulo;
mod spinner;
mod superficie;
mod tecla;
mod valor_dinheiro;

pub use ajuda::Ajuda;
pub use botao::{Botao, VarianteBotao, ATALHO_NOVO};
pub use botao_chevron::BotaoChevron;
pub use botao_janela::{BotaoJanela, TipoBotaoJanela};
pub use caixa::Caixa;
pub use campo_texto::CampoTexto;
pub(crate) use campo_texto::{
    altura_campo, moldura_foco_campo, pintar_chevron, texto_numa_linha, MARGEM_CAMPO,
};
pub use codigo_qr::CodigoQr;
pub use divisor::Divisor;
pub use etiqueta::{Etiqueta, Tom};
pub use icone::desenhar as desenhar_icone;
pub use rotulo::Rotulo;
pub use spinner::Spinner;
pub use superficie::{
    altura_item_duplo, altura_navegacao, cor_de_navegacao, superficie_clicavel, superficie_pilula,
};
pub use tecla::Tecla;
pub use valor_dinheiro::ValorDinheiro;
