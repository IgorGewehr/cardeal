//! O **plano de contas financeiro**: a árvore 01–06 do modelo de planilha do escritório, que já
//! é a estrutura do DFC. As categorias em que se lança são as contas dela; o Razão continua com o
//! plano contábil (1–5), e cada categoria aponta a conta contábil onde o lançamento cai.

mod arvore;
mod comandos;
#[cfg(feature = "sqlite")]
pub(crate) mod garantir;

pub use arvore::{
    grupo_de, grupo_por_codigo, lugar_da_conta, proximo_codigo, ContaDoModelo, GrupoDoPlano,
    CONTAS, GRUPOS,
};
pub use comandos::{
    CategoriaNoPlanoCriada, CriarCategoriaNoPlano, ItemDoPlanoFinanceiro, MoverCategoriaNoPlano,
    PlanoFinanceiro,
};
