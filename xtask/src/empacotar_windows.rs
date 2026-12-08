//! `cargo xtask empacotar-windows`: o instalador do Windows e o executável puro que o
//! autoatualizador baixa, com o hash. Ver `docs/build/empacotamento.md` §5.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};

/// O executável puro que o autoatualizador procura na release (`cardeal_cliente::atualizador`).
const ASSET: &str = "cardeal-desktop-windows-x86_64.exe";

pub fn executar(raiz: &Path, pular_build: bool) -> Result<()> {
    if !cfg!(windows) {
        bail!(
            "o instalador do Windows é gerado no Windows: o ícone do .exe usa o compilador de \
             recursos do SDK do Windows"
        );
    }
    let iscc = encontrar_iscc().context(
        "Inno Setup 6 não encontrado (ISCC.exe). Instale com \
         `winget install JRSoftware.InnoSetup` ou `choco install innosetup`.",
    )?;

    if pular_build {
        println!("(--pular-build) usando o executável que já está em target/release");
    } else {
        // O que vai para o cliente não sai sem ícone (ver o build.rs do cardeal-desktop).
        let status = Command::new("cargo")
            .args(["build", "--release", "--bin", "cardeal-desktop"])
            .env("LUNNO_EXIGIR_ICONE", "1")
            .current_dir(raiz)
            .status()
            .context("executando cargo build")?;
        if !status.success() {
            bail!("cargo build --release saiu com {status}");
        }
    }
    let exe = raiz.join("target/release/cardeal-desktop.exe");
    if !exe.is_file() {
        bail!("{} não existe — rode sem --pular-build", exe.display());
    }

    let versao = super::versao_do_workspace(raiz)?;
    let dist = raiz.join("dist");
    fs::create_dir_all(&dist)?;

    let puro = dist.join(ASSET);
    fs::copy(&exe, &puro).with_context(|| format!("copiando para {}", puro.display()))?;
    let hash = sha256_hex(&fs::read(&puro)?);
    let arquivo_hash = dist.join(format!("{ASSET}.sha256"));
    fs::write(&arquivo_hash, format!("{hash}  {ASSET}\n"))?;

    let roteiro = raiz.join("packaging/windows/lunno.iss");
    let icone = raiz.join("assets/marca/lunno.ico");
    let args = [
        format!("/DVersao={versao}"),
        format!("/DExe={}", exe.display()),
        format!("/DIcone={}", icone.display()),
        format!("/DSaida={}", dist.display()),
        roteiro.display().to_string(),
    ];
    println!("$ {} {}", iscc.display(), args.join(" "));
    let status = Command::new(&iscc)
        .args(&args)
        .current_dir(raiz)
        .status()
        .context("executando o ISCC")?;
    if !status.success() {
        bail!("o ISCC saiu com {status}");
    }

    println!("\nPronto (versão {versao}):");
    println!(
        "  instalador:  {}",
        dist.join("Lunno-Instalador.exe").display()
    );
    println!("  atualização: {}", puro.display());
    println!("  hash:        {} ({hash})", arquivo_hash.display());
    Ok(())
}

/// O `ISCC.exe`: no `PATH` ou numa das pastas onde o instalador do Inno Setup 6 o põe (por
/// usuário ou para todos).
fn encontrar_iscc() -> Option<PathBuf> {
    if Command::new("ISCC").arg("/?").output().is_ok() {
        return Some(PathBuf::from("ISCC"));
    }
    [
        ("LOCALAPPDATA", r"Programs\Inno Setup 6\ISCC.exe"),
        ("ProgramFiles(x86)", r"Inno Setup 6\ISCC.exe"),
        ("ProgramFiles", r"Inno Setup 6\ISCC.exe"),
    ]
    .iter()
    .filter_map(|(var, resto)| Some(PathBuf::from(std::env::var_os(var)?).join(resto)))
    .find(|p| p.is_file())
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

#[cfg(test)]
mod testes {
    use super::sha256_hex;

    #[test]
    fn hash_no_formato_do_sha256sum() {
        // `printf abc | sha256sum`
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
