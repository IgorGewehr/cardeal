//! # cardeal-regras-fiscais
//!
//! O **motor fiscal por operações** (`docs/especificacoes/2026-12-05-motor-fiscal-por-operacoes.md`,
//! ADR-0023). A pessoa escolhe o que está fazendo (uma [`Operacao`]: vender, devolver ao
//! fornecedor, transferir); o motor acha a tributação pelas [`Regra`]s.
//!
//! - **Uma regra vale para um tributo só** ([`Tributo`]). Hoje só o CFOP tem resultado; ICMS,
//!   PIS/COFINS, IPI e IBS/CBS entram como mais um [`Resultado`], sem mudar a resolução.
//! - **Vence a mais específica** ([`especificidade`]); a prioridade desempata; empate total é
//!   erro de configuração ([`conflita`] barra no cadastro, [`resolver`] recusa na nota).
//! - **Tudo tem vigência** e nada é apagado: editar é uma versão nova, encerrar é fechar a
//!   vigência.
//! - A **biblioteca padrão** ([`biblioteca`]) vive aqui, no código, com versão. A empresa guarda
//!   só o que é dela (regras próprias e as que substituem uma da biblioteca).
//!
//! Domínio puro: sem banco, sem I/O. Quem guarda é o `mod-fiscal`.

#![forbid(unsafe_code)]
#![warn(missing_docs, clippy::pedantic)]
#![allow(clippy::module_name_repetitions, clippy::must_use_candidate)]

pub mod biblioteca;
mod modelo;
mod resolucao;

pub use modelo::{
    Condicoes, Contexto, Decisao, Destino, EfeitoEstoque, EfeitoFinanceiro, EstadoRegra, Falta,
    Finalidade, FonteRegra, IbsCbs, ItemDoContexto, Operacao, Regime, Regra, Resultado,
    TipoDestinatario, TipoOperacao, Tributo,
};
pub use resolucao::{com_st, conflita, descrever, destino, especificidade, resolver};
