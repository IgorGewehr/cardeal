//! O disjuntor do cliente remoto: depois que o servidor não respondeu, os pedidos seguintes
//! falham na hora em vez de esperar o prazo de rede de novo.
//!
//! O desktop chama o servidor da thread da tela. Sem o disjuntor, cada consulta de uma tela
//! esperaria o `connect_timeout` três vezes, e a janela congelaria por um minuto ou mais. Com
//! ele, só o primeiro pedido espera; os outros devolvem `SEM_CONEXAO` em seguida, até passar
//! a pausa (dez segundos) ou até o fluxo de tempo real reconectar.

#[cfg(not(target_arch = "wasm32"))]
mod nativo {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    /// Quanto tempo os pedidos falham sem tentar, depois de uma queda.
    pub const PAUSA: Duration = Duration::from_secs(10);

    /// Aberto (fora do ar) até um instante, ou fechado.
    #[derive(Debug, Default)]
    pub struct Disjuntor {
        aberto_ate: Mutex<Option<Instant>>,
    }

    impl Disjuntor {
        /// Verdadeiro enquanto os pedidos devem falhar sem tentar.
        pub fn aberto(&self) -> bool {
            let mut ate = self
                .aberto_ate
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match *ate {
                Some(t) if Instant::now() < t => true,
                Some(_) => {
                    *ate = None;
                    false
                }
                None => false,
            }
        }

        /// O servidor não respondeu: abre por [`PAUSA`].
        pub fn abrir(&self) {
            *self
                .aberto_ate
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Instant::now() + PAUSA);
        }

        /// O servidor respondeu: fecha.
        pub fn fechar(&self) {
            *self
                .aberto_ate
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use nativo::Disjuntor;

/// No navegador o pedido não bloqueia a tela: o disjuntor nunca abre.
#[cfg(target_arch = "wasm32")]
#[derive(Debug, Default)]
pub struct Disjuntor;

#[cfg(target_arch = "wasm32")]
impl Disjuntor {
    /// Nunca aberto.
    pub fn aberto(&self) -> bool {
        false
    }
    /// Nada a fazer.
    pub fn abrir(&self) {}
    /// Nada a fazer.
    pub fn fechar(&self) {}
}
