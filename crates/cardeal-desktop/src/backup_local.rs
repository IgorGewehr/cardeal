//! A **cópia de segurança automática** da base local (`cardeal_storage::copiar_se_mudou`):
//! uma rodada ao abrir e a cada [`INTERVALO`], só quando a base mudou, em duas pastas:
//!
//! - `<dados>/backup` — no próprio computador: volta um erro ("apaguei sem querer", base
//!   corrompida), não um disco perdido;
//! - a **pasta externa** que o dono escolhe em Configurações › Cópia de segurança (um pendrive,
//!   um HD externo, a pasta do Google Drive/OneDrive) — essa sobrevive ao computador.
//!
//! A chave do cofre (`cofre.chave`) **não** vai junto: quem pegasse a pasta levaria o
//! certificado A1. Ela se guarda à parte ([`salvar_chave_do_cofre`]); sem ela, a base restaurada
//! em outro computador abre, mas o certificado, o CSC e a chave da API fiscal precisam ser
//! cadastrados de novo.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// De quanto em quanto tempo a rodada roda (pula se a base não mudou).
pub const INTERVALO: Duration = Duration::from_secs(30 * 60);
/// Cópias guardadas no computador (~1 dia de uso com uma cópia a cada meia hora).
pub const RETER_LOCAL: usize = 48;
/// Cópias guardadas na pasta externa.
pub const RETER_EXTERNA: usize = 60;

/// Abaixo disto livre no disco da base, o app avisa: com o disco cheio o SQLite não grava
/// (a venda, a OS e a nota falham) e a cópia de segurança não sai.
pub const ESPACO_MINIMO: u64 = 2 * 1024 * 1024 * 1024;

/// O resultado da última rodada, para a tela.
#[derive(Debug, Clone, Default)]
pub struct Situacao {
    /// Quando foi a última cópia feita (hora local, texto).
    pub ultima_copia: Option<String>,
    /// O erro da última rodada, se houve.
    pub erro: Option<String>,
    /// O espaço livre no disco da base, quando abaixo de [`ESPACO_MINIMO`].
    pub pouco_espaco: Option<u64>,
}

/// O espaço livre (em bytes) no disco de `pasta` — `None` onde não se sabe medir.
#[must_use]
pub fn espaco_livre(pasta: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        rustix::fs::statvfs(pasta)
            .ok()
            .map(|s| s.f_bavail.saturating_mul(s.f_frsize))
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt as _;
        let caminho: Vec<u16> = pasta.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut livre_para_o_usuario = 0u64;
        // SAFETY: `caminho` termina em zero e vive até o fim da chamada; os ponteiros de saída
        // são de variáveis locais ou nulos (o Windows aceita nulo nos dois totais que não
        // pedimos).
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                caminho.as_ptr(),
                &mut livre_para_o_usuario,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        (ok != 0).then_some(livre_para_o_usuario)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pasta;
        None
    }
}

/// "1,4 GB" — para o aviso.
#[must_use]
pub fn em_gb(bytes: u64) -> String {
    let decimos = bytes / (1024 * 1024 * 1024 / 10);
    format!("{},{} GB", decimos / 10, decimos % 10)
}

struct Estado {
    base: PathBuf,
    dados: PathBuf,
    situacao: Situacao,
}

fn estado() -> &'static Mutex<Option<Estado>> {
    static E: OnceLock<Mutex<Option<Estado>>> = OnceLock::new();
    E.get_or_init(|| Mutex::new(None))
}

/// A pasta do backup no computador.
#[must_use]
pub fn pasta_local(dados: &Path) -> PathBuf {
    dados.join("backup")
}

fn arquivo_da_pasta_externa(dados: &Path) -> PathBuf {
    dados.join("backup-externo.txt")
}

/// A pasta externa escolhida, se há.
#[must_use]
pub fn pasta_externa(dados: &Path) -> Option<PathBuf> {
    std::fs::read_to_string(arquivo_da_pasta_externa(dados))
        .ok()
        .map(|t| PathBuf::from(t.trim()))
        .filter(|p| !p.as_os_str().is_empty())
}

/// Grava (ou, com `None`, esquece) a pasta externa.
///
/// # Errors
/// Falha ao gravar o arquivo de configuração.
pub fn definir_pasta_externa(dados: &Path, pasta: Option<&Path>) -> std::io::Result<()> {
    let arquivo = arquivo_da_pasta_externa(dados);
    match pasta {
        Some(p) => std::fs::write(arquivo, p.to_string_lossy().as_bytes()),
        None => match std::fs::remove_file(arquivo) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

/// A situação da última rodada.
#[must_use]
pub fn situacao() -> Situacao {
    estado()
        .lock()
        .ok()
        .and_then(|e| e.as_ref().map(|e| e.situacao.clone()))
        .unwrap_or_default()
}

/// A pasta de dados (a do `cofre.chave`), quando ligado.
#[must_use]
pub fn pasta_de_dados() -> Option<PathBuf> {
    estado()
        .lock()
        .ok()
        .and_then(|e| e.as_ref().map(|e| e.dados.clone()))
}

/// Uma rodada: a pasta local e, se escolhida, a externa. Devolve a situação.
pub fn rodar_agora() -> Situacao {
    let Some((base, dados)) = estado()
        .lock()
        .ok()
        .and_then(|e| e.as_ref().map(|e| (e.base.clone(), e.dados.clone())))
    else {
        return Situacao::default();
    };
    let mut erros = Vec::new();
    let mut copiou = false;
    let pouco_espaco = espaco_livre(&dados).filter(|l| *l < ESPACO_MINIMO);
    match cardeal_storage::copiar_se_mudou(&base, &pasta_local(&dados), RETER_LOCAL) {
        Ok(Some(_)) => copiou = true,
        Ok(None) => {}
        Err(e) => erros.push(format!("no computador: {}", e.mensagem)),
    }
    if let Some(externa) = pasta_externa(&dados) {
        if externa.is_dir() {
            match cardeal_storage::copiar_se_mudou(&base, &externa.join("cardeal"), RETER_EXTERNA) {
                Ok(Some(_)) => copiou = true,
                Ok(None) => {}
                Err(e) => erros.push(format!("na pasta externa: {}", e.mensagem)),
            }
        } else {
            erros.push(format!(
                "a pasta externa {} não está disponível (pendrive ou HD desligado?)",
                externa.display()
            ));
        }
    }
    let agora = cardeal_kernel::Instante::agora();
    let fuso = cardeal_kernel::Fuso::BRASILIA;
    let mut guarda = estado().lock().ok();
    let Some(Some(e)) = guarda.as_deref_mut() else {
        return Situacao::default();
    };
    if copiou {
        e.situacao.ultima_copia = Some(format!(
            "{} {}",
            agora.data(fuso).formatar(),
            agora.hora(fuso).formatar()
        ));
    }
    e.situacao.erro = (!erros.is_empty()).then(|| erros.join("; "));
    e.situacao.pouco_espaco = pouco_espaco;
    if let Some(m) = &e.situacao.erro {
        tracing::warn!("backup: {m}");
    }
    e.situacao.clone()
}

/// Quantas cópias "antes de atualizar" ficam (uma por versão que abriu a base).
const RETER_ANTES_DE_ATUALIZAR: usize = 5;

fn arquivo_da_versao(dados: &Path) -> PathBuf {
    dados.join("versao-aberta.txt")
}

/// A versão do programa mudou desde a última vez que abriu esta base (ou nunca registrou uma:
/// a primeira abertura depois de ganhar este cuidado). É o momento de guardar a base **antes**
/// de a versão nova migrar o esquema.
#[must_use]
pub fn mudou_de_versao(dados: &Path, versao: &str) -> bool {
    std::fs::read_to_string(arquivo_da_versao(dados)).map_or(true, |v| v.trim() != versao)
}

/// Guarda a versão que acabou de abrir a base com sucesso.
pub fn registrar_versao(dados: &Path, versao: &str) {
    if let Err(e) = std::fs::write(arquivo_da_versao(dados), format!("{versao}\n")) {
        tracing::warn!("versão aberta não registrada: {e}");
    }
}

/// Antes de abrir a base com um programa de **versão diferente** (atualização), faz uma cópia
/// dela numa pasta própria, que o backup periódico não toca: se a versão nova der problema, é
/// por ela que se volta (Configurações › Cópia de segurança › Restaurar). Sem base ainda
/// (primeira instalação) ou sem mudança de versão, não faz nada. Devolve o aviso para o log
/// quando copiou ou quando a cópia falhou — falhar não impede de abrir.
pub fn copia_antes_de_atualizar(dados: &Path, base: &Path, versao: &str) -> Option<String> {
    if !base.is_file() || !mudou_de_versao(dados, versao) {
        return None;
    }
    let pasta = dados.join("copias-antes-de-atualizar");
    match cardeal_storage::copiar_se_mudou(base, &pasta, RETER_ANTES_DE_ATUALIZAR) {
        Ok(Some(_)) => Some(format!("cópia da base antes de abrir a versão {versao}")),
        Ok(None) => None,
        Err(e) => Some(format!("cópia antes de atualizar falhou: {}", e.mensagem)),
    }
}

/// Liga o backup automático da base local: uma rodada agora e a cada [`INTERVALO`], numa
/// linha de execução própria (a tela não espera).
pub fn iniciar(base: PathBuf, dados: PathBuf) {
    if let Ok(mut e) = estado().lock() {
        if e.is_some() {
            return;
        }
        *e = Some(Estado {
            base,
            dados,
            situacao: Situacao::default(),
        });
    }
    let _ = std::thread::Builder::new()
        .name("backup".into())
        .spawn(|| loop {
            rodar_agora();
            std::thread::sleep(INTERVALO);
        });
}

/// Salva uma cópia da chave do cofre em `destino` (guarde longe da pasta de backup).
///
/// A cópia sai em texto: no Windows o `cofre.chave` da pasta de dados é protegido pelo DPAPI
/// e só abre neste usuário e computador; a cópia é o que restaura o cofre noutra máquina
/// (colocada de volta na pasta de dados, ela é protegida de novo na abertura).
///
/// # Errors
/// A chave não existe (a chave vem da variável de ambiente), não abre ou a gravação falhou.
pub fn salvar_chave_do_cofre(dados: &Path, destino: &Path) -> std::io::Result<()> {
    let hex = cardeal_storage::Cofre::chave_em_texto(&dados.join("cofre.chave"))
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    std::fs::write(destino, format!("{hex}\n"))
}

/// Uma cópia que dá para restaurar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copia {
    /// O arquivo `.db.zst`.
    pub caminho: PathBuf,
    /// Quando foi feita (hora de Brasília, texto) e de onde ("computador"/"pasta externa").
    pub descricao: String,
}

fn quando(caminho: &Path) -> Option<String> {
    let micros = std::fs::metadata(caminho)
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_micros();
    let instante = cardeal_kernel::Instante::de_micros(i64::try_from(micros).ok()?);
    let fuso = cardeal_kernel::Fuso::BRASILIA;
    Some(format!(
        "{} {}",
        instante.data(fuso).formatar(),
        instante.hora(fuso).formatar()
    ))
}

fn copias_em(pasta: &Path, origem: &str) -> Vec<Copia> {
    let Ok(entradas) = std::fs::read_dir(pasta) else {
        return Vec::new();
    };
    entradas
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".db.zst"))
        .map(|caminho| Copia {
            descricao: format!(
                "{} — {origem}",
                quando(&caminho).unwrap_or_else(|| "data desconhecida".into())
            ),
            caminho,
        })
        .collect()
}

/// As cópias do computador e da pasta externa, da mais nova para a mais velha (o nome do
/// arquivo é o carimbo UTC, então ordena pelo nome).
#[must_use]
pub fn copias_disponiveis(dados: &Path) -> Vec<Copia> {
    let mut todas = copias_em(&pasta_local(dados), "neste computador");
    if let Some(externa) = pasta_externa(dados) {
        todas.extend(copias_em(&externa.join("cardeal"), "pasta externa"));
    }
    todas.sort_by(|a, b| b.caminho.file_name().cmp(&a.caminho.file_name()));
    todas
}

fn arquivo_pendente(dados: &Path) -> PathBuf {
    dados.join("restauracao-pendente.db")
}

/// Há uma restauração esperando o programa fechar.
#[must_use]
pub fn restauracao_agendada(dados: &Path) -> bool {
    arquivo_pendente(dados).exists()
}

/// Confere a cópia e deixa-a pronta para entrar no lugar da base na próxima partida. Antes,
/// tira uma cópia da base atual (a troca guarda a base inteira também, mas assim ela entra na
/// lista de cópias se for preciso voltar).
///
/// # Errors
/// A cópia não é uma base do Cardeal íntegra (mensagem para a tela).
pub fn agendar_restauracao(dados: &Path, copia: &Path) -> Result<(), String> {
    cardeal_storage::preparar_restauracao(copia, &arquivo_pendente(dados)).map_err(|e| e.mensagem)
}

/// Desiste de uma restauração agendada.
pub fn desistir_da_restauracao(dados: &Path) {
    let _ = std::fs::remove_file(arquivo_pendente(dados));
}

/// Na partida, **antes de abrir a base**: se há restauração agendada, troca a base por ela.
/// Devolve onde a base de antes ficou guardada.
///
/// # Errors
/// A troca não pôde ser feita (a base de antes continua no lugar).
pub fn aplicar_restauracao_pendente(dados: &Path, base: &Path) -> Result<Option<PathBuf>, String> {
    cardeal_storage::aplicar_restauracao(&arquivo_pendente(dados), base, &pasta_local(dados))
        .map_err(|e| e.mensagem)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn pasta_externa_grava_e_esquece() {
        let dir = tempfile::tempdir().unwrap();
        assert!(pasta_externa(dir.path()).is_none());
        definir_pasta_externa(dir.path(), Some(Path::new("/media/pendrive"))).unwrap();
        assert_eq!(
            pasta_externa(dir.path()),
            Some(PathBuf::from("/media/pendrive"))
        );
        definir_pasta_externa(dir.path(), None).unwrap();
        assert!(pasta_externa(dir.path()).is_none());
        definir_pasta_externa(dir.path(), None).unwrap();
    }

    #[test]
    fn mede_o_espaco_e_formata() {
        let dir = tempfile::tempdir().unwrap();
        assert!(espaco_livre(dir.path()).is_some_and(|b| b > 0));
        assert_eq!(em_gb(3 * 1024 * 1024 * 1024 / 2), "1,5 GB");
        assert_eq!(em_gb(0), "0,0 GB");
    }

    #[test]
    fn agenda_lista_e_aplica_a_restauracao() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("cardeal.db");
        rusqlite::Connection::open(&base)
            .unwrap()
            .execute_batch("CREATE TABLE nucleo_migracao (v INTEGER); CREATE TABLE t (x INTEGER);")
            .unwrap();
        cardeal_storage::copiar_se_mudou(&base, &pasta_local(dir.path()), 5).unwrap();
        let copias = copias_disponiveis(dir.path());
        assert_eq!(copias.len(), 1);
        assert!(copias[0].descricao.ends_with("neste computador"));
        assert!(!restauracao_agendada(dir.path()));
        agendar_restauracao(dir.path(), &copias[0].caminho).unwrap();
        assert!(restauracao_agendada(dir.path()));
        desistir_da_restauracao(dir.path());
        assert!(!restauracao_agendada(dir.path()));
        assert!(aplicar_restauracao_pendente(dir.path(), &base)
            .unwrap()
            .is_none());
        agendar_restauracao(dir.path(), &copias[0].caminho).unwrap();
        let guardada = aplicar_restauracao_pendente(dir.path(), &base)
            .unwrap()
            .unwrap();
        assert!(guardada.exists() && base.exists());
        assert!(!restauracao_agendada(dir.path()));
        assert_eq!(
            copias_disponiveis(dir.path()).len(),
            1,
            "a guardada não é .db.zst"
        );
    }

    #[test]
    fn so_copia_antes_de_atualizar_quando_a_versao_mudou() {
        let dir = tempfile::tempdir().unwrap();
        // Nunca registrou: conta como mudança (a primeira abertura depois deste cuidado).
        assert!(mudou_de_versao(dir.path(), "0.3.0"));
        registrar_versao(dir.path(), "0.3.0");
        assert!(!mudou_de_versao(dir.path(), "0.3.0"));
        assert!(mudou_de_versao(dir.path(), "0.4.0"));
        // Sem base (primeira instalação) não há o que copiar, mesmo com a versão nova.
        assert_eq!(
            copia_antes_de_atualizar(dir.path(), &dir.path().join("cardeal.db"), "0.4.0"),
            None
        );
    }
}
