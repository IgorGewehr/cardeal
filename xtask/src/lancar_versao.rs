//! `cargo xtask lancar-versao X.Y.Z [--publicar]`: o jeito único de marcar uma versão nova.
//!
//! O autoatualizador do app compara a versão do `Cargo.toml` com a da última release do GitHub
//! (`docs/build/atualizacao.md`); por isso a versão é uma só, a do workspace, e a tag é ela
//! com um `v` na frente. Este comando muda as três coisas que têm de andar juntas — o
//! `Cargo.toml`, o `Cargo.lock` e o `Release:` do `.spec` (volta a 1) — e, com `--publicar`,
//! commita, cria a tag e envia: é o envio da tag que dispara `.github/workflows/release.yml` e
//! publica os instaladores.
//!
//! Sem `--publicar` só edita e mostra o que falta; nada sai da máquina.

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{bail, Context, Result};

use crate::{rodar, versao_do_workspace};

/// `X.Y.Z` com três números, sem prefixo `v` nem sufixo.
pub(crate) fn ler_versao(texto: &str) -> Result<[u64; 3]> {
    let partes: Vec<&str> = texto.split('.').collect();
    let [a, b, c] = partes.as_slice() else {
        bail!("a versão tem a forma X.Y.Z (ex.: 0.3.0), recebi `{texto}`");
    };
    let n = |p: &str| {
        p.parse::<u64>()
            .with_context(|| format!("`{p}` não é um número em `{texto}`"))
    };
    Ok([n(a)?, n(b)?, n(c)?])
}

/// Troca `version = "<atual>"` do `[workspace.package]` pela nova, sem mexer no resto do
/// arquivo (comentários e alinhamento ficam).
pub(crate) fn trocar_versao_no_cargo_toml(
    conteudo: &str,
    atual: &str,
    nova: &str,
) -> Result<String> {
    let mut trocou = false;
    let linhas: Vec<String> = conteudo
        .lines()
        .map(|l| {
            let t = l.trim_start();
            if !trocou && t.starts_with("version") && l.contains(&format!("\"{atual}\"")) {
                trocou = true;
                l.replacen(&format!("\"{atual}\""), &format!("\"{nova}\""), 1)
            } else {
                l.to_owned()
            }
        })
        .collect();
    if !trocou {
        bail!("não achei `version = \"{atual}\"` no Cargo.toml raiz");
    }
    let mut saida = linhas.join("\n");
    if conteudo.ends_with('\n') {
        saida.push('\n');
    }
    Ok(saida)
}

/// Volta o `Release:` do `.spec` a 1: uma versão nova começa do primeiro pacote.
pub(crate) fn zerar_release_do_spec(spec: &str) -> Result<String> {
    let mut trocou = false;
    let linhas: Vec<String> = spec
        .lines()
        .map(|l| {
            if !trocou && l.starts_with("Release:") {
                trocou = true;
                "Release:        1%{?dist}".to_owned()
            } else {
                l.to_owned()
            }
        })
        .collect();
    if !trocou {
        bail!("não achei a linha `Release:` em packaging/rpm/cardeal.spec");
    }
    let mut saida = linhas.join("\n");
    if spec.ends_with('\n') {
        saida.push('\n');
    }
    Ok(saida)
}

fn git(raiz: &Path, args: &[&str]) -> Result<String> {
    let saida = Command::new("git")
        .args(args)
        .current_dir(raiz)
        .output()
        .context("executando `git`")?;
    if !saida.status.success() {
        bail!(
            "`git {}` falhou: {}",
            args.join(" "),
            String::from_utf8_lossy(&saida.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&saida.stdout).trim().to_owned())
}

pub fn executar(raiz: &Path, nova: &str, publicar: bool) -> Result<()> {
    let nova = nova.trim_start_matches('v');
    let n = ler_versao(nova)?;
    let atual = versao_do_workspace(raiz)?;
    if n <= ler_versao(&atual)? {
        bail!("a versão nova ({nova}) tem que ser maior que a atual ({atual})");
    }
    let tag = format!("v{nova}");

    // Só marca versão de uma árvore limpa e em dia com o remoto: a tag tem que apontar para
    // código que está no GitHub, senão o workflow constrói outra coisa.
    if !git(raiz, &["status", "--porcelain"])?.is_empty() {
        bail!("há alterações não commitadas: commite ou guarde antes de marcar a versão");
    }
    git(raiz, &["fetch", "--tags", "--quiet"])?;
    if !git(raiz, &["tag", "--list", &tag])?.is_empty() {
        bail!("a tag {tag} já existe");
    }
    let ramo = git(raiz, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let atras = git(
        raiz,
        &["rev-list", "--count", &format!("HEAD..origin/{ramo}")],
    )
    .unwrap_or_else(|_| "0".into());
    if atras != "0" {
        bail!("o ramo {ramo} está {atras} commit(s) atrás do remoto: `git pull --rebase` antes");
    }

    println!("Versão {atual} → {nova} (tag {tag}, ramo {ramo})");
    let cargo_toml = raiz.join("Cargo.toml");
    let texto = fs::read_to_string(&cargo_toml).context("lendo Cargo.toml")?;
    fs::write(
        &cargo_toml,
        trocar_versao_no_cargo_toml(&texto, &atual, nova)?,
    )
    .context("gravando Cargo.toml")?;
    let spec = raiz.join("packaging/rpm/cardeal.spec");
    let texto = fs::read_to_string(&spec).context("lendo o .spec")?;
    fs::write(&spec, zerar_release_do_spec(&texto)?).context("gravando o .spec")?;
    // O Cargo.lock guarda a versão de cada crate do workspace.
    rodar("cargo", &["update", "--workspace", "--offline"], raiz)?;

    if !publicar {
        println!(
            "\nPronto, só local. Falta:\n\
             1. Rodar o ensaio no GitHub (Actions › release › Run workflow): constrói os dois \
             instaladores e instala de verdade, sem publicar.\n\
             2. `cargo xtask lancar-versao {nova} --publicar` (desfaça antes com \
             `git checkout -- .` se for repetir) — commita, marca {tag} e envia; o envio da \
             tag publica a release."
        );
        return Ok(());
    }
    git(
        raiz,
        &[
            "add",
            "Cargo.toml",
            "Cargo.lock",
            "packaging/rpm/cardeal.spec",
        ],
    )?;
    git(raiz, &["commit", "-m", &format!("versão {nova}")])?;
    git(raiz, &["tag", "-a", &tag, "-m", &format!("Lunno {nova}")])?;
    rodar("git", &["push", "origin", &ramo], raiz)?;
    rodar("git", &["push", "origin", &tag], raiz)?;
    println!(
        "\n{tag} enviada. O GitHub constrói e publica em alguns minutos \
         (https://github.com/IgorGewehr/cardeal/actions); quem já tem o Lunno vê a pílula \
         \"Atualizar para {tag}\" na próxima abertura."
    );
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_versoes_e_recusa_o_que_nao_e_x_y_z() {
        assert_eq!(ler_versao("0.3.0").unwrap(), [0, 3, 0]);
        assert_eq!(ler_versao("10.0.12").unwrap(), [10, 0, 12]);
        assert!(ler_versao("1.2").is_err());
        assert!(ler_versao("1.2.3.4").is_err());
        assert!(ler_versao("1.2.x").is_err());
        assert!(ler_versao("v1.2.3").is_err());
        // Comparação por número, não por texto: 0.10.0 > 0.9.0.
        assert!(ler_versao("0.10.0").unwrap() > ler_versao("0.9.0").unwrap());
    }

    #[test]
    fn troca_so_a_versao_do_workspace_e_guarda_o_resto() {
        let cargo = "[workspace.package]\nversion      = \"0.2.0\"\nedition      = \"2021\"\n\
                     [dependencies]\nserde = { version = \"1\" }\n";
        let novo = trocar_versao_no_cargo_toml(cargo, "0.2.0", "0.3.0").unwrap();
        assert!(novo.contains("version      = \"0.3.0\""));
        assert!(novo.contains("serde = { version = \"1\" }"));
        assert!(novo.ends_with('\n'));
        assert!(trocar_versao_no_cargo_toml(cargo, "9.9.9", "0.3.0").is_err());
    }

    #[test]
    fn o_release_do_spec_volta_a_1() {
        let spec = "Name:           cardeal\nRelease:        15%{?dist}\nSummary: x\n";
        let novo = zerar_release_do_spec(spec).unwrap();
        assert!(novo.contains("Release:        1%{?dist}"));
        assert!(novo.contains("Summary: x"));
        assert!(zerar_release_do_spec("sem release\n").is_err());
    }
}
