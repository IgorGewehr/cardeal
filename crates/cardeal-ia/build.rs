//! Embute a chave **padrão** da IA do projeto (uma só para todos os clientes), se o build a
//! receber em `LUNNO_IA_CHAVE_PADRAO` — no CI ela vem de um segredo do GitHub; nunca fica no
//! repositório. O que vai no binário é a chave mascarada por um bloco aleatório de cada build:
//! isso a tira do `strings` e do olhar casual, mas **não é segurança** contra quem decide
//! extraí-la (a chave tem de estar legível para o app em algum momento). Por isso o teto de
//! gasto fica na conta da OpenAI, e o caminho definitivo é um serviço do projeto que guarde a
//! chave (o app só carregaria um endereço).

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

fn main() {
    println!("cargo:rerun-if-env-changed=LUNNO_IA_CHAVE_PADRAO");
    let chave = std::env::var("LUNNO_IA_CHAVE_PADRAO").unwrap_or_default();
    let chave = chave.trim();
    let saida = std::path::Path::new(&std::env::var("OUT_DIR").unwrap_or_default())
        .join("chave_padrao.bin");
    let mut bytes = Vec::new();
    if !chave.is_empty() {
        let estado = RandomState::new();
        let bloco: Vec<u8> = (0_u64..32)
            .flat_map(|i| {
                let mut h = estado.build_hasher();
                h.write_u64(i);
                h.finish().to_le_bytes()
            })
            .take(32)
            .collect();
        bytes.extend_from_slice(&bloco);
        bytes.extend(
            chave
                .bytes()
                .enumerate()
                .map(|(i, b)| b ^ bloco[i % bloco.len()] ^ (i as u8).wrapping_mul(31)),
        );
    }
    std::fs::write(saida, bytes).expect("grava chave_padrao.bin");
}
