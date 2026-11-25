//! Backup: um snapshot consistente de cada base (empresas + diretório), comprimido, com
//! retenção — pronto para um `rclone sync` levar ao Cloudflare R2 (ver
//! `packaging/servidor/compose.yaml`).
//!
//! - **Consistente com a base em uso.** `VACUUM INTO` numa conexão só de leitura: o snapshot
//!   é uma transação de leitura do WAL — a empresa continua vendendo enquanto ele é tirado,
//!   e o arquivo sai compacto (sem páginas livres), pronto para abrir.
//! - **Só o que mudou.** A assinatura (tamanho + data de modificação da base e do `-wal`) da
//!   última cópia fica ao lado dela; base sem escrita desde então é pulada — com centenas de
//!   empresas pequenas, a maioria dos ciclos não copia quase nada.
//! - **zstd** (nível 9): uma base de ERP comprime ~5–10×.
//! - **Retenção**: as `reter` cópias mais novas de cada base; as mais velhas são apagadas.
//!
//! Restaurar: parar o servidor (ou esperar a empresa sair da memória), `zstd -d` a cópia para
//! `empresas/<id>.db` e apagar `-wal`/`-shm` velhos.

use std::fs;
use std::path::Path;

use cardeal_kernel::{CodigoErro, Erro, Resultado};

use crate::config::ConfigServidor;

/// O resultado de uma rodada.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RelatorioBackup {
    /// Bases copiadas nesta rodada.
    pub copiadas: usize,
    /// Bases puladas por não terem mudado desde a última cópia.
    pub sem_mudanca: usize,
    /// Bases que falharam (o erro vai para o log; as outras seguem).
    pub falhas: usize,
    /// Bytes gravados (já comprimidos).
    pub bytes: u64,
}

fn disco(e: &std::io::Error, onde: &Path) -> Erro {
    Erro::novo(
        CodigoErro::FALHA_DE_DISCO,
        format!("{}: {e}", onde.display()),
    )
}

/// Faz uma rodada de backup de todas as bases. **Bloqueante.**
///
/// # Errors
/// Só se a pasta de backup não puder ser criada; falhas de uma base não param as outras.
pub fn executar(config: &ConfigServidor, reter: usize) -> Resultado<RelatorioBackup> {
    let destino = config.pasta_backup();
    fs::create_dir_all(&destino).map_err(|e| disco(&e, &destino))?;

    let mut bases = vec![("diretorio".to_owned(), config.caminho_diretorio())];
    if let Ok(entradas) = fs::read_dir(config.pasta_empresas()) {
        for e in entradas.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "db") {
                if let Some(nome) = p.file_stem().and_then(|s| s.to_str()) {
                    bases.push((nome.to_owned(), p.clone()));
                }
            }
        }
    }

    let mut rel = RelatorioBackup::default();
    for (nome, base) in bases {
        match cardeal_storage::copiar_se_mudou(&base, &destino.join(&nome), reter) {
            Ok(Some(bytes)) => {
                rel.copiadas += 1;
                rel.bytes += bytes;
            }
            Ok(None) => rel.sem_mudanca += 1,
            Err(e) => {
                rel.falhas += 1;
                tracing::error!(base = %base.display(), erro = %e.mensagem, "backup falhou");
            }
        }
    }
    if rel.copiadas > 0 || rel.falhas > 0 {
        tracing::info!(
            copiadas = rel.copiadas,
            sem_mudanca = rel.sem_mudanca,
            falhas = rel.falhas,
            kib = rel.bytes / 1024,
            "backup"
        );
    }
    Ok(rel)
}
