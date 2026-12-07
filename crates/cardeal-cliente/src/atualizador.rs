//! Verificação, download, conferência e aplicação de atualização, via GitHub Releases
//! (`https://github.com/IgorGewehr/cardeal`), sem servidor de update próprio.
//!
//! Cada release anexa, por plataforma, um binário puro e o SHA-256 dele
//! (`<binário>.sha256`). [`instalar_atualizacao`] só troca o executável depois de conferir os
//! dois; a troca muda entre Linux (renomear por cima) e Windows (um `.exe` em execução não pode
//! ser sobrescrito, só renomeado). Passo a passo em `docs/build/atualizacao.md`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use cardeal_kernel::{CodigoErro, Erro, Resultado};
use reqwest::blocking::Client;
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// O repositório onde as releases são publicadas.
const REPOSITORIO: &str = "IgorGewehr/cardeal";

/// O binário puro desta plataforma numa release. `None` onde não há (macOS): a versão nova é
/// avisada, mas não se instala sozinha.
const ASSET_DESTA_PLATAFORMA: Option<&str> = if cfg!(target_os = "windows") {
    Some("cardeal-desktop-windows-x86_64.exe")
} else if cfg!(target_os = "linux") {
    Some("cardeal-desktop-linux-x86_64")
} else {
    None
};

/// O hash de um binário vem no asset `<binário>.sha256`, no formato do `sha256sum`.
const SUFIXO_HASH: &str = ".sha256";

/// Prazo das consultas e do download do hash.
const PRAZO_CONSULTA: Duration = Duration::from_secs(30);

/// Prazo do download do binário (~30 MB): folgado para a conexão de uma loja.
const PRAZO_DOWNLOAD: Duration = Duration::from_secs(600);

#[derive(Debug, Deserialize)]
struct RespostaGithub {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<AssetGithub>,
}

#[derive(Debug, Deserialize)]
struct AssetGithub {
    name: String,
    browser_download_url: String,
}

/// Uma versão mais nova encontrada.
#[derive(Debug, Clone)]
pub struct VersaoDisponivel {
    /// A tag da release (ex.: `v0.3.0`).
    pub versao: String,
    /// As notas da release (markdown), para mostrar ao usuário.
    pub notas: String,
    /// A página da release no GitHub, para quando não dá para instalar sozinho.
    pub url_release: String,
    /// De onde baixar o binário desta plataforma e o hash dele. `None` quando a release não
    /// trouxe os dois: a versão é avisada, mas não se instala sozinha.
    pub download: Option<Download>,
}

/// Os dois arquivos que [`instalar_atualizacao`] baixa.
#[derive(Debug, Clone)]
pub struct Download {
    /// O binário puro desta plataforma.
    pub url_binario: String,
    /// O `.sha256` publicado ao lado dele.
    pub url_hash: String,
}

/// O que aconteceu ao tentar instalar uma atualização.
#[derive(Debug)]
pub enum ResultadoAplicacao {
    /// O executável foi trocado: relance com [`reiniciar_no_novo_binario`], passando este
    /// caminho.
    Aplicada {
        /// O executável, agora na versão nova.
        executavel: PathBuf,
    },
    /// Este processo não pode trocar o executável (instalado pelo pacote do sistema, ou numa
    /// pasta protegida). Nada foi baixado nem escrito.
    RequerPermissaoDoSistema {
        /// Onde o executável atual está, para a mensagem de instrução.
        caminho: PathBuf,
    },
}

fn cliente_http(prazo: Duration) -> Resultado<Client> {
    Client::builder()
        .connect_timeout(PRAZO_CONSULTA)
        .timeout(prazo)
        .user_agent("cardeal-desktop")
        .build()
        .map_err(|e| erro_http(&e))
}

fn erro_http(e: &reqwest::Error) -> Erro {
    let codigo = if e.is_timeout() {
        CodigoErro::TEMPO_ESGOTADO
    } else {
        CodigoErro::SEM_CONEXAO
    };
    Erro::novo(codigo, format!("não foi possível falar com o GitHub: {e}"))
}

/// Compara `a.b.c` (aceita prefixo `v`, ignora sufixo tipo `-rc1`). `None` se não é
/// reconhecível como semver: o chamador não oferece a atualização em vez de arriscar um falso
/// positivo.
fn versao_semver(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().trim_start_matches('v');
    let base = s.split('-').next().unwrap_or(s);
    let mut partes = base.split('.');
    let major = partes.next()?.parse().ok()?;
    let minor = partes.next()?.parse().ok()?;
    let patch = partes.next()?.parse().ok()?;
    Some((major, minor, patch))
}

/// Consulta a release mais recente do GitHub e diz se é mais nova que `versao_atual`
/// (`env!("CARGO_PKG_VERSION")` do chamador). Sem release, com limite de taxa ou qualquer
/// resposta que não seja 200, devolve `Ok(None)` em silêncio: abrir o app sem internet não
/// deve incomodar ninguém.
///
/// # Errors
/// Erro de rede (DNS, conexão recusada, prazo esgotado).
pub fn verificar_atualizacao(versao_atual: &str) -> Resultado<Option<VersaoDisponivel>> {
    let resp = cliente_http(PRAZO_CONSULTA)?
        .get(format!(
            "https://api.github.com/repos/{REPOSITORIO}/releases/latest"
        ))
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .map_err(|e| erro_http(&e))?;

    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        // Repositório sem nenhuma release publicada.
        return Ok(None);
    }
    if !resp.status().is_success() {
        tracing::warn!(status = %resp.status(), "verificação de atualização: GitHub não respondeu OK");
        return Ok(None);
    }

    let corpo: RespostaGithub = resp.json().map_err(|e| erro_http(&e))?;
    Ok(decidir_se_ha_atualizacao(
        corpo,
        versao_atual,
        ASSET_DESTA_PLATAFORMA,
    ))
}

/// A parte pura de [`verificar_atualizacao`]: compara a versão e escolhe os assets de `asset`
/// (o binário desta plataforma), sem rede.
fn decidir_se_ha_atualizacao(
    corpo: RespostaGithub,
    versao_atual: &str,
    asset: Option<&str>,
) -> Option<VersaoDisponivel> {
    let remota = versao_semver(&corpo.tag_name)?;
    let atual = versao_semver(versao_atual)?;
    if remota <= atual {
        return None;
    }

    let url_de = |nome: &str| {
        corpo
            .assets
            .iter()
            .find(|a| a.name == nome)
            .map(|a| a.browser_download_url.clone())
    };
    let download = asset.and_then(|nome| {
        Some(Download {
            url_binario: url_de(nome)?,
            url_hash: url_de(&format!("{nome}{SUFIXO_HASH}"))?,
        })
    });

    Some(VersaoDisponivel {
        url_release: format!(
            "https://github.com/{REPOSITORIO}/releases/tag/{}",
            corpo.tag_name
        ),
        versao: corpo.tag_name,
        notas: corpo.body.unwrap_or_default(),
        download,
    })
}

/// Instala a versão encontrada: confere se pode trocar o executável (antes de baixar), baixa o
/// hash e o binário, confere os dois e troca o executável.
///
/// # Errors
/// Release sem o binário desta plataforma ou sem o hash, erro de rede, arquivo que não confere
/// com o hash publicado ou que não é um executável desta plataforma, ou falha de disco na
/// troca. Em qualquer erro o executável atual fica como estava.
pub fn instalar_atualizacao(versao: &VersaoDisponivel) -> Resultado<ResultadoAplicacao> {
    let atual = std::env::current_exe()
        .map_err(|e| Erro::novo(CodigoErro::FALHA_INTERNA, format!("current_exe: {e}")))?;
    instalar_em(atual, versao)
}

/// [`instalar_atualizacao`] sobre um executável dado (nos testes, uma cópia).
fn instalar_em(atual: PathBuf, versao: &VersaoDisponivel) -> Resultado<ResultadoAplicacao> {
    if !pode_trocar(&atual) {
        return Ok(ResultadoAplicacao::RequerPermissaoDoSistema { caminho: atual });
    }
    let Some(download) = &versao.download else {
        return Err(Erro::novo(
            CodigoErro::ESTADO_INVALIDO,
            format!(
                "a versão {} não trouxe a atualização para este sistema — baixe em {}",
                versao.versao, versao.url_release
            ),
        ));
    };

    let hash = baixar(&download.url_hash, PRAZO_CONSULTA)?;
    let bytes = baixar(&download.url_binario, PRAZO_DOWNLOAD)?;
    conferir(&bytes, &String::from_utf8_lossy(&hash))?;
    trocar_executavel(&atual, &bytes)?;
    Ok(ResultadoAplicacao::Aplicada { executavel: atual })
}

fn baixar(url: &str, prazo: Duration) -> Resultado<Vec<u8>> {
    let resp = cliente_http(prazo)?
        .get(url)
        .send()
        .map_err(|e| erro_http(&e))?;
    if !resp.status().is_success() {
        return Err(Erro::novo(
            CodigoErro::SEM_CONEXAO,
            format!("download da atualização falhou: HTTP {}", resp.status()),
        ));
    }
    resp.bytes().map(|b| b.to_vec()).map_err(|e| erro_http(&e))
}

/// Confere o binário baixado contra o `.sha256` publicado (`<hex>  <nome>`) e contra a cara de
/// um executável desta plataforma: o hash garante que o arquivo é o da release, e o cabeçalho
/// pega uma release montada com o arquivo errado.
fn conferir(bytes: &[u8], arquivo_hash: &str) -> Resultado<()> {
    let esperado = arquivo_hash
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if esperado.len() != 64 || !esperado.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(Erro::novo(
            CodigoErro::VALOR_INVALIDO,
            "o hash publicado com a atualização não é um SHA-256 — nada foi trocado",
        ));
    }
    if sha256_hex(bytes) != esperado {
        return Err(Erro::novo(
            CodigoErro::VALOR_INVALIDO,
            "o arquivo baixado não confere com o publicado — nada foi trocado; tente de novo",
        ));
    }
    if !parece_executavel(bytes) {
        return Err(Erro::novo(
            CodigoErro::VALOR_INVALIDO,
            "o arquivo da atualização não é um programa deste sistema — nada foi trocado",
        ));
    }
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    Sha256::digest(bytes)
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// O começo de todo executável desta plataforma (`MZ` no Windows, `ELF` no Linux).
const CABECALHO_EXECUTAVEL: &[u8] = if cfg!(target_os = "windows") {
    b"MZ"
} else {
    b"\x7fELF"
};

fn parece_executavel(bytes: &[u8]) -> bool {
    bytes.starts_with(CABECALHO_EXECUTAVEL)
}

/// Se este processo consegue trocar o executável. No Windows um `.exe` em execução nunca
/// aceita escrita; o que conta é a pasta aceitar arquivo novo (a instalação por usuário aceita,
/// `Program Files` não). No Linux, o próprio arquivo tem que aceitar escrita (o do `.rpm`, em
/// `/usr/bin`, não aceita).
fn pode_trocar(atual: &Path) -> bool {
    if cfg!(target_os = "windows") {
        let Some(pasta) = atual.parent() else {
            return false;
        };
        let teste = pasta.join(".lunno-teste-de-escrita");
        let aceita = fs::write(&teste, b"").is_ok();
        let _ = fs::remove_file(&teste);
        aceita
    } else {
        fs::OpenOptions::new().write(true).open(atual).is_ok()
    }
}

fn caminho_novo(atual: &Path) -> PathBuf {
    atual.with_extension("novo")
}

fn caminho_antigo(atual: &Path) -> PathBuf {
    atual.with_extension("antigo")
}

/// Grava os bytes ao lado do executável (`<exe>.novo`) e põe no lugar dele. Se a troca falha,
/// apaga o `.novo` e o executável atual fica como estava.
fn trocar_executavel(atual: &Path, bytes: &[u8]) -> Resultado<()> {
    let falha = |e: io::Error| {
        Erro::novo(
            CodigoErro::FALHA_DE_DISCO,
            format!("aplicando a atualização: {e}"),
        )
    };
    let novo = caminho_novo(atual);
    fs::write(&novo, bytes).map_err(falha)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&novo, fs::Permissions::from_mode(0o755)).map_err(falha)?;
    }

    substituir(atual, &novo).map_err(|e| {
        let _ = fs::remove_file(&novo);
        falha(e)
    })
}

/// Põe `novo` no lugar de `atual`, que está em execução. Um `.exe` em execução não pode ser
/// sobrescrito nem apagado, mas pode ser renomeado: vira `<exe>.antigo`, que
/// [`limpar_sobras_da_atualizacao`] apaga na próxima abertura.
#[cfg(windows)]
fn substituir(atual: &Path, novo: &Path) -> io::Result<()> {
    let antigo = caminho_antigo(atual);
    let _ = fs::remove_file(&antigo);
    fs::rename(atual, &antigo)?;
    fs::rename(novo, atual).inspect_err(|_| {
        let _ = fs::rename(&antigo, atual);
    })
}

/// Põe `novo` no lugar de `atual`: o processo em execução segue com o arquivo antigo aberto, e a
/// próxima execução usa o novo.
#[cfg(not(windows))]
fn substituir(atual: &Path, novo: &Path) -> io::Result<()> {
    fs::rename(novo, atual)
}

/// Apaga as sobras de uma atualização (`<exe>.antigo` e `<exe>.novo`). Chame ao abrir o app.
/// Roda numa thread e tenta por alguns segundos: logo depois de uma atualização, o processo
/// antigo pode ainda estar saindo e segurando o `.antigo`.
pub fn limpar_sobras_da_atualizacao() {
    let Ok(atual) = std::env::current_exe() else {
        return;
    };
    let sobras = [caminho_antigo(&atual), caminho_novo(&atual)];
    if !sobras.iter().any(|s| s.exists()) {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..20 {
            for sobra in &sobras {
                let _ = fs::remove_file(sobra);
            }
            if !sobras.iter().any(|s| s.exists()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        tracing::warn!("as sobras da última atualização não puderam ser apagadas");
    });
}

/// Sobe o executável já trocado num processo novo e encerra o atual, sem rodar destrutores:
/// seguro pelo mesmo motivo que um encerramento abrupto qualquer, o WAL do SQLite
/// (`docs/03-pilar-resiliencia.md`). Recebe o caminho de [`ResultadoAplicacao::Aplicada`]
/// porque, depois da troca, o `current_exe()` do Linux aponta para `"<exe> (deleted)"`.
///
/// # Errors
/// Se não conseguir iniciar o processo novo (o atual continua rodando).
pub fn reiniciar_no_novo_binario(executavel: &Path) -> Resultado<()> {
    std::process::Command::new(executavel)
        .spawn()
        .map_err(|e| Erro::novo(CodigoErro::FALHA_INTERNA, format!("relançando: {e}")))?;
    std::process::exit(0);
}

#[cfg(test)]
mod testes {
    use super::*;

    const WINDOWS: &str = "cardeal-desktop-windows-x86_64.exe";
    const LINUX: &str = "cardeal-desktop-linux-x86_64";

    fn asset(nome: &str) -> AssetGithub {
        AssetGithub {
            name: nome.to_string(),
            browser_download_url: format!("https://example.invalid/{nome}"),
        }
    }

    fn corpo(tag: &str, assets: &[&str]) -> RespostaGithub {
        RespostaGithub {
            tag_name: tag.to_string(),
            body: Some("notas da release".to_string()),
            assets: assets.iter().map(|n| asset(n)).collect(),
        }
    }

    fn completo() -> Vec<&'static str> {
        vec![
            WINDOWS,
            "cardeal-desktop-windows-x86_64.exe.sha256",
            LINUX,
            "cardeal-desktop-linux-x86_64.sha256",
            "Lunno-Instalador.exe",
        ]
    }

    #[test]
    fn compara_semver_com_e_sem_prefixo_v() {
        assert_eq!(versao_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(versao_semver("1.2.3"), Some((1, 2, 3)));
        assert_eq!(versao_semver("1.2.3-rc1"), Some((1, 2, 3)));
        assert_eq!(versao_semver("nao-e-versao"), None);
        assert!(versao_semver("2.0.0") > versao_semver("1.9.9"));
        assert!(versao_semver("0.10.0") > versao_semver("0.9.0"));
    }

    #[test]
    fn cada_plataforma_baixa_o_seu_binario_e_o_hash_dele() {
        for nome in [WINDOWS, LINUX] {
            let v = decidir_se_ha_atualizacao(corpo("v0.3.0", &completo()), "0.2.0", Some(nome))
                .expect("0.3.0 > 0.2.0");
            let download = v.download.expect("a release tem binário e hash");
            assert!(download.url_binario.ends_with(nome));
            assert!(download.url_hash.ends_with(&format!("{nome}.sha256")));
            assert!(v.url_release.ends_with("/v0.3.0"));
        }
    }

    #[test]
    fn versao_igual_ou_mais_velha_nao_e_atualizacao() {
        let mesma = decidir_se_ha_atualizacao(corpo("v0.2.0", &completo()), "0.2.0", Some(LINUX));
        let velha = decidir_se_ha_atualizacao(corpo("v0.1.0", &completo()), "0.2.0", Some(LINUX));
        assert!(mesma.is_none());
        assert!(velha.is_none());
    }

    #[test]
    fn versao_nova_sem_binario_ou_sem_hash_e_avisada_mas_nao_instala() {
        let sem_binario = decidir_se_ha_atualizacao(corpo("v0.3.0", &[]), "0.2.0", Some(LINUX))
            .expect("a versão nova é avisada mesmo sem asset");
        assert!(sem_binario.download.is_none());

        let sem_hash = decidir_se_ha_atualizacao(corpo("v0.3.0", &[LINUX]), "0.2.0", Some(LINUX))
            .expect("a versão nova é avisada mesmo sem hash");
        assert!(sem_hash.download.is_none());

        let sem_plataforma = decidir_se_ha_atualizacao(corpo("v0.3.0", &completo()), "0.2.0", None)
            .expect("sistema sem asset ainda é avisado");
        assert!(sem_plataforma.download.is_none());
    }

    fn executavel_falso() -> Vec<u8> {
        let mut bytes = CABECALHO_EXECUTAVEL.to_vec();
        bytes.extend_from_slice(b" versao nova");
        bytes
    }

    #[test]
    fn confere_o_hash_no_formato_do_sha256sum() {
        let bytes = executavel_falso();
        let publicado = format!("{}  {LINUX}\n", sha256_hex(&bytes));
        assert!(conferir(&bytes, &publicado).is_ok());
        assert!(conferir(&bytes, &publicado.to_uppercase()).is_ok());
    }

    #[test]
    fn recusa_arquivo_que_nao_confere_com_o_hash() {
        let bytes = executavel_falso();
        let de_outro = format!("{}  {LINUX}\n", sha256_hex(b"outro arquivo"));
        let erro = conferir(&bytes, &de_outro).expect_err("hash de outro arquivo");
        assert!(erro.mensagem.contains("não confere"), "{}", erro.mensagem);
    }

    #[test]
    fn recusa_hash_que_nao_e_sha256() {
        let bytes = executavel_falso();
        for publicado in ["", "abc", "<html>Not Found</html>", &"z".repeat(64)] {
            assert!(
                conferir(&bytes, publicado).is_err(),
                "aceitou {publicado:?}"
            );
        }
    }

    #[test]
    fn recusa_arquivo_certo_que_nao_e_executavel() {
        let instalador_zipado = b"PK\x03\x04 nao e executavel".to_vec();
        let publicado = sha256_hex(&instalador_zipado);
        let erro = conferir(&instalador_zipado, &publicado).expect_err("não é executável");
        assert!(
            erro.mensagem.contains("não é um programa"),
            "{}",
            erro.mensagem
        );
    }

    /// Um servidor HTTP local com um binário e dois hashes: o dele (`/certo.sha256`) e o de
    /// outro arquivo (`/errado.sha256`). Devolve a URL base.
    fn servidor_de_release(binario: Vec<u8>) -> String {
        use axum::routing::get;
        let hash_certo = format!("{}  {LINUX}\n", sha256_hex(&binario));
        let hash_errado = format!("{}  {LINUX}\n", sha256_hex(b"outro arquivo"));
        let app = axum::Router::new()
            .route("/binario", get(move || async move { binario }))
            .route("/certo.sha256", get(move || async move { hash_certo }))
            .route("/errado.sha256", get(move || async move { hash_errado }));
        let ouvinte = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endereco = ouvinte.local_addr().unwrap();
        ouvinte.set_nonblocking(true).unwrap();
        std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async move {
                    let ouvinte = tokio::net::TcpListener::from_std(ouvinte).unwrap();
                    axum::serve(ouvinte, app).await.unwrap();
                });
        });
        format!("http://{endereco}")
    }

    fn versao_em(base: &str, hash: &str) -> VersaoDisponivel {
        VersaoDisponivel {
            versao: "v9.9.9".to_string(),
            notas: String::new(),
            url_release: format!("{base}/release"),
            download: Some(Download {
                url_binario: format!("{base}/binario"),
                url_hash: format!("{base}/{hash}"),
            }),
        }
    }

    /// O caminho inteiro, com rede de verdade: baixa o hash e o binário, confere e troca.
    #[test]
    fn instala_baixando_e_conferindo_o_hash() {
        let base = servidor_de_release(executavel_falso());
        let pasta = tempfile::tempdir().unwrap();
        let alvo = pasta.path().join("Lunno.exe");
        fs::write(&alvo, b"versao velha").unwrap();

        let resultado = instalar_em(alvo.clone(), &versao_em(&base, "certo.sha256")).unwrap();

        assert!(matches!(
            resultado,
            ResultadoAplicacao::Aplicada { ref executavel } if *executavel == alvo
        ));
        assert_eq!(fs::read(&alvo).unwrap(), executavel_falso());
    }

    /// Um binário que não bate com o hash publicado não chega a ser gravado.
    #[test]
    fn hash_que_nao_confere_deixa_o_executavel_como_estava() {
        let base = servidor_de_release(executavel_falso());
        let pasta = tempfile::tempdir().unwrap();
        let alvo = pasta.path().join("Lunno.exe");
        fs::write(&alvo, b"versao velha").unwrap();

        let erro = instalar_em(alvo.clone(), &versao_em(&base, "errado.sha256"))
            .expect_err("hash de outro arquivo");

        assert!(erro.mensagem.contains("não confere"), "{}", erro.mensagem);
        assert_eq!(fs::read(&alvo).unwrap(), b"versao velha");
        assert!(!caminho_novo(&alvo).exists());
    }

    /// Release sem o arquivo desta plataforma: erro com o link, nada trocado.
    #[test]
    fn release_sem_o_arquivo_desta_plataforma_nao_troca_nada() {
        let pasta = tempfile::tempdir().unwrap();
        let alvo = pasta.path().join("Lunno.exe");
        fs::write(&alvo, b"versao velha").unwrap();
        let mut versao = versao_em("http://127.0.0.1:9", "certo.sha256");
        versao.download = None;

        let erro = instalar_em(alvo.clone(), &versao).expect_err("sem download");

        assert!(erro.mensagem.contains("/release"), "{}", erro.mensagem);
        assert_eq!(fs::read(&alvo).unwrap(), b"versao velha");
    }

    #[test]
    fn pasta_comum_permite_trocar() {
        let pasta = tempfile::tempdir().unwrap();
        let exe = pasta.path().join("Lunno.exe");
        fs::write(&exe, b"x").unwrap();
        assert!(pode_trocar(&exe));
    }

    /// Fica rodando para o teste abaixo trocar o executável enquanto ele roda.
    #[test]
    #[ignore = "processo auxiliar de troca_o_executavel_em_execucao"]
    fn auxiliar_fica_rodando() {
        std::thread::sleep(Duration::from_secs(20));
    }

    /// O caso real: o executável está aberto (no Windows, travado) quando a atualização chega.
    /// Copia o binário destes testes, deixa a cópia rodando e troca por cima dela.
    #[test]
    fn troca_o_executavel_em_execucao() {
        let pasta = tempfile::tempdir().unwrap();
        let alvo = pasta
            .path()
            .join(if cfg!(windows) { "Lunno.exe" } else { "lunno" });
        fs::copy(std::env::current_exe().unwrap(), &alvo).unwrap();
        let mut rodando = std::process::Command::new(&alvo)
            .args([
                "--ignored",
                "--exact",
                "atualizador::testes::auxiliar_fica_rodando",
            ])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        // Prova de que a troca vai pegar o caso difícil: a cópia está rodando e, no Windows,
        // travada contra escrita (sobrescrever direto falharia).
        assert!(rodando.try_wait().unwrap().is_none(), "a cópia já saiu");
        if cfg!(windows) {
            assert!(fs::OpenOptions::new().write(true).open(&alvo).is_err());
        }

        let resultado = trocar_executavel(&alvo, &executavel_falso());
        let _ = rodando.kill();
        let _ = rodando.wait();

        resultado.expect("troca com o executável em execução");
        assert_eq!(fs::read(&alvo).unwrap(), executavel_falso());
        assert!(!caminho_novo(&alvo).exists(), "o .novo virou o executável");
        if cfg!(windows) {
            assert!(
                caminho_antigo(&alvo).exists(),
                "o .exe aberto foi renomeado"
            );
        }
    }
}
