//! A cópia de segurança de uma base SQLite: um snapshot consistente com a base em uso,
//! comprimido, só quando ela mudou, com retenção — o servidor (todas as bases, para o R2) e o
//! desktop (a base local, numa pasta do computador e numa pasta externa) usam a mesma.
//!
//! - **Consistente com a base em uso.** `VACUUM INTO` numa conexão só de leitura: o snapshot
//!   é uma transação de leitura do WAL — a empresa continua vendendo enquanto ele é tirado,
//!   e o arquivo sai compacto, pronto para abrir.
//! - **Só o que mudou.** A assinatura (tamanho + data de modificação da base e do `-wal`) da
//!   última cópia fica ao lado dela; base sem escrita desde então é pulada.
//! - **zstd** (nível 9): uma base de ERP comprime ~5–10×.
//! - **Retenção**: as `reter` cópias mais novas; as mais velhas são apagadas.
//!
//! Restaurar (o desktop faz isso pela tela, em dois passos — ver [`preparar_restauracao`] e
//! [`aplicar_restauracao`]): a cópia é descomprimida e conferida **com o programa aberto**, e
//! só troca de lugar com a base na próxima partida, antes de qualquer conexão abrir. A base que
//! estava em uso nunca é apagada: vai para a pasta de guarda, com o `-wal` junto.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use cardeal_kernel::{CodigoErro, Erro, Resultado};
use rusqlite::{Connection, OpenFlags};

fn disco(e: &std::io::Error, onde: &Path) -> Erro {
    Erro::novo(
        CodigoErro::FALHA_DE_DISCO,
        format!("{}: {e}", onde.display()),
    )
}

/// Assinatura de mudança: tamanho + mtime da base e do `-wal`.
fn assinatura(base: &Path) -> String {
    let parte = |p: &Path| {
        fs::metadata(p).map_or_else(
            |_| "-".to_owned(),
            |m| {
                let t = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                format!("{}:{t}", m.len())
            },
        )
    };
    let mut wal = base.as_os_str().to_owned();
    wal.push("-wal");
    let wal = Path::new(&wal);
    // Abrir uma base WAL fechada — até só para ler, como o próprio snapshot faz — cria um
    // `-wal` vazio: ausente e vazio são o mesmo estado, senão toda base fechada pareceria
    // "mudada" na rodada seguinte. A assinatura é sempre tirada ANTES do snapshot: uma
    // escrita que chegue durante a cópia muda o `-wal` e entra na próxima rodada.
    let parte_wal = if fs::metadata(wal).map_or(true, |m| m.len() == 0) {
        "-".to_owned()
    } else {
        parte(wal)
    };
    format!("{}|{parte_wal}", parte(base))
}

/// Copia a base para `pasta` se ela mudou desde a última cópia ali. `Some(bytes)` quando
/// copiou (o arquivo `AAAAMMDDTHHMMSSmmmZ.db.zst`, já comprimido); `None` sem mudança.
///
/// # Errors
/// A pasta não pôde ser criada, a base não abriu, ou a gravação falhou.
pub fn copiar_se_mudou(base: &Path, pasta: &Path, reter: usize) -> Resultado<Option<u64>> {
    fs::create_dir_all(pasta).map_err(|e| disco(&e, pasta))?;
    let marcador = pasta.join("ultima-assinatura");
    let atual = assinatura(base);
    if fs::read_to_string(&marcador).is_ok_and(|a| a == atual) {
        return Ok(None);
    }

    let carimbo = carimbo_utc();
    let cru = pasta.join(format!(".{carimbo}.db.tmp"));
    let final_ = pasta.join(format!("{carimbo}.db.zst"));
    let _ = fs::remove_file(&cru);

    let conn = Connection::open_with_flags(
        base,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| Erro::novo(CodigoErro::BANCO_INDISPONIVEL, e.to_string()))?;
    conn.execute("VACUUM INTO ?1", [cru.to_string_lossy()])
        .map_err(|e| Erro::novo(CodigoErro::BANCO_INDISPONIVEL, format!("VACUUM INTO: {e}")))?;
    drop(conn);

    let bytes = comprimir(&cru, &final_)?;
    let _ = fs::remove_file(&cru);
    fs::write(&marcador, atual).map_err(|e| disco(&e, &marcador))?;
    aplicar_retencao(pasta, reter);
    Ok(Some(bytes))
}

fn comprimir(origem: &Path, destino: &Path) -> Resultado<u64> {
    let tmp: PathBuf = destino.with_extension("zst.tmp");
    let mut entrada = fs::File::open(origem).map_err(|e| disco(&e, origem))?;
    let saida = fs::File::create(&tmp).map_err(|e| disco(&e, &tmp))?;
    let mut z = zstd::Encoder::new(saida, 9).map_err(|e| disco(&e, &tmp))?;
    std::io::copy(&mut entrada, &mut z).map_err(|e| disco(&e, &tmp))?;
    let mut saida = z.finish().map_err(|e| disco(&e, &tmp))?;
    saida.flush().map_err(|e| disco(&e, &tmp))?;
    saida.sync_all().map_err(|e| disco(&e, &tmp))?;
    // Renomear por último: um arquivo `.db.zst` nunca existe pela metade.
    fs::rename(&tmp, destino).map_err(|e| disco(&e, destino))?;
    Ok(fs::metadata(destino).map_or(0, |m| m.len()))
}

fn aplicar_retencao(pasta: &Path, reter: usize) {
    let Ok(entradas) = fs::read_dir(pasta) else {
        return;
    };
    let mut copias: Vec<PathBuf> = entradas
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".db.zst"))
        .collect();
    // O carimbo UTC no nome ordena cronologicamente.
    copias.sort();
    let excedentes = copias.len().saturating_sub(reter.max(1));
    for velha in copias.into_iter().take(excedentes) {
        let _ = fs::remove_file(velha);
    }
}

/// Descomprime a cópia `copia` (`.db.zst`, ou um `.db` cru) em `pendente` e confere que ela é
/// uma base do Cardeal íntegra (`PRAGMA integrity_check` e a tabela de migrações do núcleo).
/// Nada da base em uso é tocado: a troca é [`aplicar_restauracao`], na próxima partida.
///
/// # Errors
/// A cópia não abre, não é SQLite, está corrompida ou não é uma base do Cardeal — nesses
/// casos `pendente` não fica para trás.
pub fn preparar_restauracao(copia: &Path, pendente: &Path) -> Resultado<()> {
    let tmp = pendente.with_extension("tmp");
    let _ = fs::remove_file(&tmp);
    let resultado = (|| {
        let mut entrada = fs::File::open(copia).map_err(|e| disco(&e, copia))?;
        let mut saida = fs::File::create(&tmp).map_err(|e| disco(&e, &tmp))?;
        if copia.to_string_lossy().ends_with(".zst") {
            zstd::stream::copy_decode(&mut entrada, &mut saida).map_err(|e| {
                Erro::novo(
                    CodigoErro::REGRA_VIOLADA,
                    format!(
                        "a cópia {} não pôde ser descomprimida: {e}",
                        copia.display()
                    ),
                )
            })?;
        } else {
            std::io::copy(&mut entrada, &mut saida).map_err(|e| disco(&e, &tmp))?;
        }
        saida.sync_all().map_err(|e| disco(&e, &tmp))?;
        drop(saida);
        conferir_base(&tmp)?;
        fs::rename(&tmp, pendente).map_err(|e| disco(&e, pendente))
    })();
    if resultado.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    resultado
}

fn conferir_base(arquivo: &Path) -> Resultado<()> {
    let invalida = |m: String| Erro::novo(CodigoErro::REGRA_VIOLADA, m);
    let conn = Connection::open_with_flags(arquivo, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| invalida(format!("a cópia não abre: {e}")))?;
    let integridade: String = conn
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(|e| invalida(format!("a cópia não é uma base SQLite: {e}")))?;
    if integridade != "ok" {
        return Err(invalida(format!("a cópia está corrompida: {integridade}")));
    }
    let do_cardeal: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'nucleo_migracao')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| invalida(e.to_string()))?;
    if !do_cardeal {
        return Err(invalida("o arquivo não é uma base do Cardeal".into()));
    }
    Ok(())
}

/// Se há uma restauração `pendente` (de [`preparar_restauracao`]), põe-na no lugar de `base`.
/// A base que estava em uso (com `-wal` e `-shm`) vai para `guarda/antes-da-restauracao-<carimbo>.db`
/// — fora do padrão `.db.zst`, a retenção não a apaga. Chamar **antes** de abrir a base.
/// Devolve onde a base antiga foi guardada; `None` sem restauração pendente.
///
/// # Errors
/// Falha ao mover os arquivos; a base antiga é devolvida ao lugar se a troca não terminou.
pub fn aplicar_restauracao(
    pendente: &Path,
    base: &Path,
    guarda: &Path,
) -> Resultado<Option<PathBuf>> {
    if !pendente.exists() {
        return Ok(None);
    }
    fs::create_dir_all(guarda).map_err(|e| disco(&e, guarda))?;
    let antiga = guarda.join(format!("antes-da-restauracao-{}.db", carimbo_utc()));
    let com_sufixo = |p: &Path, sufixo: &str| {
        let mut s = p.as_os_str().to_owned();
        s.push(sufixo);
        PathBuf::from(s)
    };
    if base.exists() {
        fs::rename(base, &antiga).map_err(|e| disco(&e, base))?;
    }
    for sufixo in ["-wal", "-shm"] {
        let de = com_sufixo(base, sufixo);
        if de.exists() {
            if let Err(e) = fs::rename(&de, com_sufixo(&antiga, sufixo)) {
                // Sem o `-wal` junto, a base antiga perderia o que não passou por checkpoint:
                // desfaz e não restaura.
                let _ = fs::rename(&antiga, base);
                return Err(disco(&e, &de));
            }
        }
    }
    if let Err(e) = fs::rename(pendente, base) {
        let _ = fs::rename(&antiga, base);
        for sufixo in ["-wal", "-shm"] {
            let _ = fs::rename(com_sufixo(&antiga, sufixo), com_sufixo(base, sufixo));
        }
        return Err(disco(&e, base));
    }
    Ok(Some(antiga))
}

/// `AAAAMMDDTHHMMSSmmmZ` — ordena como texto e não colide em rodadas no mesmo segundo.
fn carimbo_utc() -> String {
    let agora = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let segs = i64::try_from(agora.as_secs()).unwrap_or(0);
    let (dias, resto) = (segs.div_euclid(86_400), segs.rem_euclid(86_400));
    let (a, m, d) = civil_de_dias(dias);
    format!(
        "{a:04}{m:02}{d:02}T{:02}{:02}{:02}{:03}Z",
        resto / 3600,
        (resto % 3600) / 60,
        resto % 60,
        agora.subsec_millis()
    )
}

/// Dias desde 1970-01-01 → (ano, mês, dia), pelo algoritmo de Howard Hinnant.
fn civil_de_dias(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let a = yoe + era * 400 + i64::from(m <= 2);
    (a, m, d)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn calendario_de_dias() {
        assert_eq!(civil_de_dias(0), (1970, 1, 1));
        assert_eq!(civil_de_dias(19_723), (2024, 1, 1));
        assert_eq!(civil_de_dias(20_727), (2026, 10, 1));
    }

    #[test]
    fn retencao_fica_com_as_mais_novas() {
        let p = tempfile::tempdir().unwrap();
        for n in [
            "20260101T000000000Z",
            "20260102T000000000Z",
            "20260103T000000000Z",
        ] {
            fs::write(p.path().join(format!("{n}.db.zst")), b"x").unwrap();
        }
        aplicar_retencao(p.path(), 2);
        let mut sobrou: Vec<_> = fs::read_dir(p.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        sobrou.sort();
        assert_eq!(
            sobrou,
            ["20260102T000000000Z.db.zst", "20260103T000000000Z.db.zst"]
        );
    }

    #[test]
    fn copia_so_quando_muda_e_a_copia_abre() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("cardeal.db");
        let pasta = dir.path().join("backup");
        let c = Connection::open(&base).unwrap();
        c.execute_batch(
            "PRAGMA journal_mode=WAL; CREATE TABLE t (x INTEGER); INSERT INTO t VALUES (1);",
        )
        .unwrap();
        assert!(copiar_se_mudou(&base, &pasta, 5).unwrap().is_some());
        assert!(
            copiar_se_mudou(&base, &pasta, 5).unwrap().is_none(),
            "sem mudança, pula"
        );
        c.execute("INSERT INTO t VALUES (2)", []).unwrap();
        assert!(copiar_se_mudou(&base, &pasta, 5).unwrap().is_some());
        let mut copias: Vec<PathBuf> = fs::read_dir(&pasta)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().ends_with(".db.zst"))
            .collect();
        copias.sort();
        assert_eq!(copias.len(), 2);
        let restaurada = dir.path().join("restaurada.db");
        let bytes = zstd::decode_all(fs::File::open(copias.last().unwrap()).unwrap()).unwrap();
        fs::write(&restaurada, bytes).unwrap();
        let n: i64 = Connection::open(&restaurada)
            .unwrap()
            .query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 2, "a cópia traz o que estava no WAL");
    }
    #[test]
    fn restauracao_confere_troca_e_guarda_a_antiga() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("cardeal.db");
        let pasta = dir.path().join("backup");
        let pendente = dir.path().join("restauracao-pendente.db");
        let c = Connection::open(&base).unwrap();
        c.execute_batch(
            "PRAGMA journal_mode=WAL; CREATE TABLE nucleo_migracao (v INTEGER); \
             CREATE TABLE t (x INTEGER); INSERT INTO t VALUES (1);",
        )
        .unwrap();
        copiar_se_mudou(&base, &pasta, 5).unwrap();
        c.execute("INSERT INTO t VALUES (2)", []).unwrap();
        let copia = fs::read_dir(&pasta)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| p.to_string_lossy().ends_with(".db.zst"))
            .unwrap();

        // Lixo e uma base que não é do Cardeal são recusados sem deixar nada para trás.
        let lixo = dir.path().join("lixo.db.zst");
        fs::write(&lixo, b"nao sou zstd").unwrap();
        assert!(preparar_restauracao(&lixo, &pendente).is_err());
        let alheia = dir.path().join("alheia.db");
        Connection::open(&alheia)
            .unwrap()
            .execute_batch("CREATE TABLE x (y INTEGER);")
            .unwrap();
        assert!(preparar_restauracao(&alheia, &pendente).is_err());
        assert!(!pendente.exists());
        assert!(aplicar_restauracao(&pendente, &base, &pasta)
            .unwrap()
            .is_none());

        preparar_restauracao(&copia, &pendente).unwrap();
        drop(c);
        let guardada = aplicar_restauracao(&pendente, &base, &pasta)
            .unwrap()
            .unwrap();
        assert!(!pendente.exists());
        let conta = |p: &Path| -> i64 {
            Connection::open(p)
                .unwrap()
                .query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(conta(&base), 1, "a base voltou ao que estava na cópia");
        assert_eq!(
            conta(&guardada),
            2,
            "a base de antes ficou guardada, com o WAL"
        );
    }
}
