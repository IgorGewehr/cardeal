//! `Cofre` — segredos em repouso (o certificado A1 e a senha dele, o token do CSC da NFC-e)
//! cifrados com AES-256-GCM por uma chave que **não** mora na base.
//!
//! A base vai para backup e réplica (`docs/07` §8, `ConfigReplicacao`); a chave do cofre não
//! vai. Quem copia o `.db` leva só texto cifrado.
//!
//! No Windows, o arquivo da chave (`cofre.chave`) é protegido pelo DPAPI do usuário: quem
//! copia a pasta de dados para outra máquina, ou lê o disco de um notebook roubado sem a senha
//! do Windows, não abre a chave. Um arquivo antigo, em texto, é protegido na primeira
//! abertura. A cópia de segurança da chave ([`Cofre::chave_em_texto`]) sai em texto, porque é
//! ela que restaura a chave noutra máquina; colocada de volta na pasta, é protegida de novo.
//! No Linux (servidor e desktop), o arquivo fica em texto com permissão `0600`.
//!
//! Formato do selado: `[versão = 1][impressão da chave, 8 bytes][nonce, 12][cifrado + tag]`.
//! A impressão diz, ao abrir, se o segredo foi guardado com **outra** chave (outra instalação)
//! — o que pede reenviar o arquivo, não investigar corrupção.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;

use aes_gcm::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use cardeal_kernel::{CodigoErro, Detalhes, ErroDominio};

use crate::segredo::Segredo;

const VERSAO: u8 = 1;
const TAMANHO_IMPRESSAO: usize = 8;
const TAMANHO_NONCE: usize = 12;
const CABECALHO: usize = 1 + TAMANHO_IMPRESSAO + TAMANHO_NONCE;

/// O que pode dar errado com o cofre.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ErroCofre {
    /// A chave informada não tem 64 dígitos hexadecimais (32 bytes).
    #[error("A chave do cofre precisa ter 64 dígitos hexadecimais")]
    ChaveInvalida,

    /// O segredo foi guardado com a chave de outra instalação.
    #[error(
        "Este segredo foi guardado em outra instalação e não pode ser lido aqui — envie de novo"
    )]
    OutraChave,

    /// O selado foi alterado ou está truncado.
    #[error("O segredo guardado está corrompido")]
    Corrompido,

    /// Falha ao ler ou criar o arquivo da chave.
    #[error("Não foi possível ler ou criar a chave do cofre: {0}")]
    Arquivo(String),

    /// A chave foi protegida por outro usuário ou computador (DPAPI), ou o arquivo veio de um
    /// Windows para um sistema sem DPAPI.
    #[error(
        "A chave do cofre foi protegida em outro usuário ou computador — coloque na pasta de \
         dados a cópia salva em Configurações › Backup"
    )]
    ChaveDeOutroUsuario,
}

impl ErroDominio for ErroCofre {
    fn codigo(&self) -> CodigoErro {
        match self {
            Self::ChaveInvalida => CodigoErro::VALOR_INVALIDO,
            Self::OutraChave | Self::ChaveDeOutroUsuario => CodigoErro::REGRA_VIOLADA,
            Self::Corrompido => CodigoErro::FALHA_INTERNA,
            Self::Arquivo(_) => CodigoErro::FALHA_DE_DISCO,
        }
    }

    fn detalhes(&self) -> Option<Detalhes> {
        None
    }
}

/// O cofre de uma instalação (o desktop monoposto ou o servidor): uma chave de 256 bits.
pub struct Cofre {
    chave: Segredo<[u8; 32]>,
    impressao: [u8; TAMANHO_IMPRESSAO],
}

impl std::fmt::Debug for Cofre {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Cofre([oculto])")
    }
}

impl Cofre {
    /// Um cofre sobre uma chave dada.
    #[must_use]
    pub fn novo(chave: [u8; 32]) -> Self {
        let mut impressao = [0u8; TAMANHO_IMPRESSAO];
        let resumo = blake3::derive_key("cardeal cofre impressao v1", &chave);
        impressao.copy_from_slice(&resumo[..TAMANHO_IMPRESSAO]);
        Self {
            chave: Segredo::novo(chave),
            impressao,
        }
    }

    /// Um cofre com uma chave aleatória — para testes e para a primeira abertura.
    #[must_use]
    pub fn aleatorio() -> Self {
        Self::novo(Aes256Gcm::generate_key(OsRng).into())
    }

    /// Um cofre a partir da chave em hexadecimal (a variável de ambiente do servidor).
    ///
    /// # Errors
    /// [`ErroCofre::ChaveInvalida`] se o texto não tiver 64 dígitos hexadecimais.
    pub fn da_chave_hex(hex: &str) -> Result<Self, ErroCofre> {
        let hex = hex.trim();
        if hex.len() != 64 || !hex.is_ascii() {
            return Err(ErroCofre::ChaveInvalida);
        }
        let mut chave = [0u8; 32];
        for (i, byte) in chave.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16)
                .map_err(|_| ErroCofre::ChaveInvalida)?;
        }
        Ok(Self::novo(chave))
    }

    /// O cofre da chave guardada em `caminho`; na primeira vez, gera a chave e cria o arquivo
    /// (só o dono do processo lê, no Unix).
    ///
    /// # Errors
    /// [`ErroCofre::Arquivo`] se o arquivo não puder ser lido/criado;
    /// [`ErroCofre::ChaveInvalida`] se o conteúdo não for uma chave.
    pub fn do_arquivo(caminho: &Path) -> Result<Self, ErroCofre> {
        Self::do_arquivo_com(caminho, protecao::DO_SISTEMA)
    }

    /// A chave guardada em `caminho`, em hexadecimal e sem proteção — a cópia de segurança
    /// que restaura o cofre noutra máquina.
    ///
    /// # Errors
    /// Os de [`Self::do_arquivo`]; o arquivo precisa existir.
    pub fn chave_em_texto(caminho: &Path) -> Result<String, ErroCofre> {
        let texto =
            std::fs::read_to_string(caminho).map_err(|e| ErroCofre::Arquivo(e.to_string()))?;
        let (cofre, _) = Self::ler_arquivo(&texto, protecao::DO_SISTEMA)?;
        Ok(para_hex(cofre.chave.expor()))
    }

    fn do_arquivo_com(caminho: &Path, protecao: Option<&Protecao>) -> Result<Self, ErroCofre> {
        match std::fs::read_to_string(caminho) {
            Ok(texto) => {
                let (cofre, protegido) = Self::ler_arquivo(&texto, protecao)?;
                if let (false, Some(p)) = (protegido, protecao) {
                    cofre.proteger_arquivo(caminho, p);
                }
                return Ok(cofre);
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(ErroCofre::Arquivo(e.to_string()));
            }
            Err(_) => {}
        }
        let cofre = Self::aleatorio();
        let conteudo = cofre.conteudo_do_arquivo(protecao)?;
        let mut opcoes = std::fs::OpenOptions::new();
        opcoes.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opcoes, 0o600);
        match opcoes.open(caminho) {
            Ok(mut arquivo) => {
                arquivo
                    .write_all(conteudo.as_bytes())
                    .and_then(|()| arquivo.sync_all())
                    .map_err(|e| ErroCofre::Arquivo(e.to_string()))?;
                Ok(cofre)
            }
            // Outro processo criou ao mesmo tempo: vale a dele.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let texto = std::fs::read_to_string(caminho)
                    .map_err(|e| ErroCofre::Arquivo(e.to_string()))?;
                Self::ler_arquivo(&texto, protecao).map(|(c, _)| c)
            }
            Err(e) => Err(ErroCofre::Arquivo(e.to_string())),
        }
    }

    /// O cofre do conteúdo do arquivo e se ele já estava protegido.
    fn ler_arquivo(texto: &str, protecao: Option<&Protecao>) -> Result<(Self, bool), ErroCofre> {
        let texto = texto.trim();
        let Some(resto) = texto.strip_prefix(PREFIXO_PROTEGIDA) else {
            return Ok((Self::da_chave_hex(texto)?, false));
        };
        let protecao = protecao.ok_or(ErroCofre::ChaveDeOutroUsuario)?;
        let protegida = de_hex(resto).ok_or(ErroCofre::ChaveInvalida)?;
        let clara = Segredo::novo(
            (protecao.desproteger)(&protegida).map_err(|_| ErroCofre::ChaveDeOutroUsuario)?,
        );
        let chave: [u8; 32] = clara
            .expor()
            .as_slice()
            .try_into()
            .map_err(|_| ErroCofre::ChaveInvalida)?;
        Ok((Self::novo(chave), true))
    }

    fn conteudo_do_arquivo(&self, protecao: Option<&Protecao>) -> Result<String, ErroCofre> {
        match protecao {
            None => Ok(format!("{}\n", para_hex(self.chave.expor()))),
            Some(p) => {
                let protegida = (p.proteger)(self.chave.expor()).map_err(ErroCofre::Arquivo)?;
                Ok(format!("{PREFIXO_PROTEGIDA}{}\n", para_hex(&protegida)))
            }
        }
    }

    /// Troca o arquivo em texto pelo protegido. Só troca depois de conferir que o novo abre
    /// com a mesma chave; qualquer falha deixa o arquivo como estava (perder a chave seria
    /// perder o certificado A1).
    fn proteger_arquivo(&self, caminho: &Path, protecao: &Protecao) {
        let resultado = (|| -> Result<(), ErroCofre> {
            let conteudo = self.conteudo_do_arquivo(Some(protecao))?;
            let (relido, _) = Self::ler_arquivo(&conteudo, Some(protecao))?;
            if relido.impressao != self.impressao {
                return Err(ErroCofre::Corrompido);
            }
            let novo = caminho.with_extension("chave.protegida");
            let mut arquivo =
                std::fs::File::create(&novo).map_err(|e| ErroCofre::Arquivo(e.to_string()))?;
            arquivo
                .write_all(conteudo.as_bytes())
                .and_then(|()| arquivo.sync_all())
                .map_err(|e| ErroCofre::Arquivo(e.to_string()))?;
            drop(arquivo);
            std::fs::rename(&novo, caminho).map_err(|e| ErroCofre::Arquivo(e.to_string()))
        })();
        if let Err(e) = resultado {
            tracing::warn!(erro = %e, "a chave do cofre segue sem a proteção do sistema");
        }
    }

    /// Cifra `claro`, amarrado a `contexto` (ex.: empresa + finalidade) — um selado copiado
    /// para outro contexto não abre.
    #[must_use]
    pub fn selar(&self, claro: &[u8], contexto: &[u8]) -> Vec<u8> {
        let cifra = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(self.chave.expor()));
        let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
        let aad = self.aad(contexto);
        let cifrado = cifra
            .encrypt(
                &nonce,
                Payload {
                    msg: claro,
                    aad: &aad,
                },
            )
            .unwrap_or_else(|_| unreachable!("AES-GCM só falha acima de 64 GiB"));
        let mut selado = Vec::with_capacity(CABECALHO + cifrado.len());
        selado.push(VERSAO);
        selado.extend_from_slice(&self.impressao);
        selado.extend_from_slice(&nonce);
        selado.extend_from_slice(&cifrado);
        selado
    }

    /// Decifra o que [`Self::selar`] produziu com o mesmo `contexto`.
    ///
    /// # Errors
    /// [`ErroCofre::OutraChave`] se foi selado com outra chave; [`ErroCofre::Corrompido`] se
    /// foi alterado, truncado ou selado em outro contexto.
    pub fn abrir(&self, selado: &[u8], contexto: &[u8]) -> Result<Segredo<Vec<u8>>, ErroCofre> {
        if selado.len() < CABECALHO || selado[0] != VERSAO {
            return Err(ErroCofre::Corrompido);
        }
        if selado[1..=TAMANHO_IMPRESSAO] != self.impressao {
            return Err(ErroCofre::OutraChave);
        }
        let nonce = Nonce::from_slice(&selado[1 + TAMANHO_IMPRESSAO..CABECALHO]);
        let cifra = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(self.chave.expor()));
        let aad = self.aad(contexto);
        cifra
            .decrypt(
                nonce,
                Payload {
                    msg: &selado[CABECALHO..],
                    aad: &aad,
                },
            )
            .map(Segredo::novo)
            .map_err(|_| ErroCofre::Corrompido)
    }

    fn aad(&self, contexto: &[u8]) -> Vec<u8> {
        let mut aad = Vec::with_capacity(1 + TAMANHO_IMPRESSAO + contexto.len());
        aad.push(VERSAO);
        aad.extend_from_slice(&self.impressao);
        aad.extend_from_slice(contexto);
        aad
    }
}

/// O começo do arquivo de uma chave protegida pelo sistema (o resto é o hexadecimal do que o
/// DPAPI devolveu).
const PREFIXO_PROTEGIDA: &str = "protegida-v1:";

fn para_hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut hex, b| {
        let _ = write!(hex, "{b:02x}");
        hex
    })
}

fn de_hex(hex: &str) -> Option<Vec<u8>> {
    if hex.len() % 2 != 0 || !hex.is_ascii() {
        return None;
    }
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect()
}

/// Como o sistema protege a chave em repouso.
struct Protecao {
    proteger: fn(&[u8]) -> Result<Vec<u8>, String>,
    desproteger: fn(&[u8]) -> Result<Vec<u8>, String>,
}

mod protecao {
    use super::Protecao;

    /// A proteção do sistema: o DPAPI no Windows; nenhuma nos outros.
    #[cfg(windows)]
    pub(super) const DO_SISTEMA: Option<&Protecao> = Some(&Protecao {
        proteger: dpapi::proteger,
        desproteger: dpapi::desproteger,
    });

    #[cfg(not(windows))]
    pub(super) const DO_SISTEMA: Option<&Protecao> = None;

    /// O DPAPI do usuário (`CryptProtectData`): só o mesmo usuário, no mesmo computador, abre.
    #[cfg(windows)]
    #[allow(unsafe_code)] // FFI do Windows; o resto do crate segue sem `unsafe`.
    mod dpapi {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        };

        /// Amarra a proteção a este uso: outro programa do mesmo usuário que chame o DPAPI sem
        /// este valor não abre a chave.
        const ENTROPIA: &[u8] = b"cardeal cofre v1";

        fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, String> {
            Ok(CRYPT_INTEGER_BLOB {
                cbData: u32::try_from(bytes.len()).map_err(|_| "dado grande demais".to_owned())?,
                pbData: bytes.as_ptr().cast_mut(),
            })
        }

        /// Copia a saída do DPAPI, zera a memória dela e a devolve ao sistema.
        fn tomar(saida: &CRYPT_INTEGER_BLOB) -> Vec<u8> {
            // SAFETY: em caso de sucesso o DPAPI devolve `cbData` bytes válidos em `pbData`,
            // alocados com `LocalAlloc`; são lidos, zerados e liberados uma única vez.
            unsafe {
                let tamanho = saida.cbData as usize;
                let copia = std::slice::from_raw_parts(saida.pbData, tamanho).to_vec();
                std::ptr::write_bytes(saida.pbData, 0, tamanho);
                LocalFree(saida.pbData.cast());
                copia
            }
        }

        pub(super) fn proteger(clara: &[u8]) -> Result<Vec<u8>, String> {
            let entrada = blob(clara)?;
            let entropia = blob(ENTROPIA)?;
            let mut saida = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            };
            // SAFETY: as estruturas de entrada apontam para fatias vivas durante a chamada;
            // `saida` é preenchida pelo sistema e liberada em `tomar`.
            let ok = unsafe {
                CryptProtectData(
                    &raw const entrada,
                    std::ptr::null(),
                    &raw const entropia,
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &raw mut saida,
                )
            };
            if ok == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            Ok(tomar(&saida))
        }

        pub(super) fn desproteger(protegida: &[u8]) -> Result<Vec<u8>, String> {
            let entrada = blob(protegida)?;
            let entropia = blob(ENTROPIA)?;
            let mut saida = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: std::ptr::null_mut(),
            };
            // SAFETY: como em `proteger`.
            let ok = unsafe {
                CryptUnprotectData(
                    &raw const entrada,
                    std::ptr::null_mut(),
                    &raw const entropia,
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &raw mut saida,
                )
            };
            if ok == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            Ok(tomar(&saida))
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sela_e_abre_no_mesmo_contexto() {
        let cofre = Cofre::aleatorio();
        let selado = cofre.selar(b"senha do certificado", b"empresa-1/certificado");
        assert!(!selado.windows(5).any(|w| w == b"senha"));
        let aberto = cofre.abrir(&selado, b"empresa-1/certificado").unwrap();
        assert_eq!(aberto.expor(), b"senha do certificado");
        // Nonce novo a cada selagem.
        assert_ne!(
            selado,
            cofre.selar(b"senha do certificado", b"empresa-1/certificado")
        );
    }

    #[test]
    fn recusa_outro_contexto_outra_chave_e_alteracao() {
        let cofre = Cofre::aleatorio();
        let selado = cofre.selar(b"x", b"empresa-1");
        assert_eq!(
            cofre.abrir(&selado, b"empresa-2").unwrap_err(),
            ErroCofre::Corrompido
        );
        assert_eq!(
            Cofre::aleatorio().abrir(&selado, b"empresa-1").unwrap_err(),
            ErroCofre::OutraChave
        );
        let mut alterado = selado.clone();
        *alterado.last_mut().unwrap() ^= 1;
        assert_eq!(
            cofre.abrir(&alterado, b"empresa-1").unwrap_err(),
            ErroCofre::Corrompido
        );
        assert_eq!(
            cofre.abrir(&selado[..10], b"empresa-1").unwrap_err(),
            ErroCofre::Corrompido
        );
    }

    #[test]
    fn chave_em_hex_e_em_arquivo() {
        let hex = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        let a = Cofre::da_chave_hex(hex).unwrap();
        let b = Cofre::da_chave_hex(&hex.to_uppercase()).unwrap();
        assert_eq!(a.abrir(&b.selar(b"ok", b""), b"").unwrap().expor(), b"ok");
        assert_eq!(
            Cofre::da_chave_hex("curta").unwrap_err(),
            ErroCofre::ChaveInvalida
        );
        assert_eq!(
            Cofre::da_chave_hex(&"zz".repeat(32)).unwrap_err(),
            ErroCofre::ChaveInvalida
        );

        let dir = tempfile::tempdir().unwrap();
        let caminho = dir.path().join("cofre.chave");
        let primeiro = Cofre::do_arquivo(&caminho).unwrap();
        let selado = primeiro.selar(b"guardado", b"c");
        // Reabrir lê a mesma chave.
        let segundo = Cofre::do_arquivo(&caminho).unwrap();
        assert_eq!(segundo.abrir(&selado, b"c").unwrap().expor(), b"guardado");
        assert_eq!(format!("{segundo:?}"), "Cofre([oculto])");
    }

    /// Uma proteção de mentira (inverte os bytes) para exercitar o formato e a migração.
    const INVERTE: Protecao = Protecao {
        proteger: |b| Ok(b.iter().map(|x| !x).collect()),
        desproteger: |b| Ok(b.iter().map(|x| !x).collect()),
    };
    const RECUSA: Protecao = Protecao {
        proteger: |_| Err("sem DPAPI".into()),
        desproteger: |_| Err("outro usuário".into()),
    };

    #[test]
    fn chave_nova_ja_nasce_protegida_e_reabre() {
        let dir = tempfile::tempdir().unwrap();
        let caminho = dir.path().join("cofre.chave");
        let cofre = Cofre::do_arquivo_com(&caminho, Some(&INVERTE)).unwrap();
        let texto = std::fs::read_to_string(&caminho).unwrap();
        assert!(texto.starts_with(PREFIXO_PROTEGIDA));
        assert!(!texto.contains(&para_hex(cofre.chave.expor())));
        let selado = cofre.selar(b"a1", b"c");
        let reaberto = Cofre::do_arquivo_com(&caminho, Some(&INVERTE)).unwrap();
        assert_eq!(reaberto.abrir(&selado, b"c").unwrap().expor(), b"a1");
    }

    #[test]
    fn chave_antiga_em_texto_e_protegida_na_abertura() {
        let dir = tempfile::tempdir().unwrap();
        let caminho = dir.path().join("cofre.chave");
        let antigo = Cofre::do_arquivo_com(&caminho, None).unwrap();
        let hex = para_hex(antigo.chave.expor());
        assert_eq!(std::fs::read_to_string(&caminho).unwrap().trim(), hex);

        let migrado = Cofre::do_arquivo_com(&caminho, Some(&INVERTE)).unwrap();
        assert_eq!(migrado.impressao, antigo.impressao);
        let texto = std::fs::read_to_string(&caminho).unwrap();
        assert!(texto.starts_with(PREFIXO_PROTEGIDA) && !texto.contains(&hex));
        assert!(!dir.path().join("cofre.chave.protegida").exists());
    }

    #[test]
    fn sem_conseguir_proteger_a_chave_continua_em_texto() {
        let dir = tempfile::tempdir().unwrap();
        let caminho = dir.path().join("cofre.chave");
        let antigo = Cofre::do_arquivo_com(&caminho, None).unwrap();
        let aberto = Cofre::do_arquivo_com(&caminho, Some(&RECUSA)).unwrap();
        assert_eq!(aberto.impressao, antigo.impressao);
        assert_eq!(
            std::fs::read_to_string(&caminho).unwrap().trim(),
            para_hex(antigo.chave.expor())
        );
    }

    #[test]
    fn chave_protegida_por_outro_usuario_pede_a_copia_salva() {
        let dir = tempfile::tempdir().unwrap();
        let caminho = dir.path().join("cofre.chave");
        Cofre::do_arquivo_com(&caminho, Some(&INVERTE)).unwrap();
        assert_eq!(
            Cofre::do_arquivo_com(&caminho, Some(&RECUSA)).unwrap_err(),
            ErroCofre::ChaveDeOutroUsuario
        );
        assert_eq!(
            Cofre::do_arquivo_com(&caminho, None).unwrap_err(),
            ErroCofre::ChaveDeOutroUsuario
        );
    }

    #[test]
    fn hex_ida_e_volta() {
        assert_eq!(
            de_hex(&para_hex(&[0, 1, 0xab, 0xff])).unwrap(),
            vec![0, 1, 0xab, 0xff]
        );
        assert!(de_hex("abc").is_none());
        assert!(de_hex("zz").is_none());
    }
}
