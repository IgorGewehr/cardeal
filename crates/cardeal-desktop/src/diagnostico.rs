//! Diagnóstico do app instalado (`docs/13-observabilidade.md` §1): o log vai para um arquivo
//! diário na pasta de dados, sem dado pessoal, e um travamento deixa um registro e um aviso.
//!
//! No Windows o executável de produção não tem console, então sem isso um erro some sem deixar
//! rastro e o suporte não tem o que pedir ao cliente. Com isso, o suporte pede a pasta `logs`.

use std::io;
use std::path::{Path, PathBuf};

use cardeal_kernel::texto::redigir_dados_pessoais;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{EnvFilter, Layer};

/// Quantos arquivos diários ficam guardados (um mês).
const DIAS_GUARDADOS: usize = 30;

/// `INFO` do nosso código (`cardeal_*`, `mod_*`); das bibliotecas, só avisos e erros. O driver
/// de vídeo sozinho (Vulkan, `wgpu`) escreve centenas de linhas `INFO` por abertura.
const FILTRO_PADRAO: &str = "warn,cardeal=info,mod_=info";

/// Nome do arquivo com o último travamento, sobrescrito a cada um.
const ARQUIVO_TRAVAMENTO: &str = "ultimo-travamento.txt";

/// A pasta dos arquivos de log dentro da pasta de dados.
pub fn pasta_de_logs(dados: &Path) -> PathBuf {
    dados.join("logs")
}

/// Liga o log (tela e arquivo) e o registro de travamento. Chame uma vez, no começo do `main`.
///
/// Devolve a pasta dos logs. Se o arquivo não puder ser criado (disco cheio, pasta sem
/// permissão), o app segue só com o log na saída padrão: não abrir por causa do log seria pior.
pub fn iniciar(dados: &Path) -> PathBuf {
    let pasta = pasta_de_logs(dados);
    let filtro =
        || EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(FILTRO_PADRAO));

    let arquivo = std::fs::create_dir_all(&pasta)
        .ok()
        .and_then(|()| {
            tracing_appender::rolling::RollingFileAppender::builder()
                .rotation(tracing_appender::rolling::Rotation::DAILY)
                .filename_prefix("lunno")
                .filename_suffix("log")
                .max_log_files(DIAS_GUARDADOS)
                .build(&pasta)
                .ok()
        })
        .map(|appender| {
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(SemDadosPessoais(appender))
                .with_filter(filtro())
        });

    let _ = tracing_subscriber::registry()
        .with(tracing_subscriber::fmt::layer().with_filter(filtro()))
        .with(arquivo)
        .try_init();

    instalar_registro_de_travamento(pasta.clone());
    tracing::info!(
        versao = env!("CARGO_PKG_VERSION"),
        sistema = std::env::consts::OS,
        "Lunno iniciado"
    );
    pasta
}

/// A janela não abriu (em geral, placa de vídeo sem Vulkan nem DirectX 12). Sem console, o
/// cliente só veria o clique não dar em nada: registra e explica numa caixa de mensagem.
pub fn avisar_falha_na_partida(pasta_logs: &Path, erro: &str) {
    tracing::error!("a janela não abriu: {erro}");
    mostrar_aviso(&format!(
        "O Lunno não conseguiu abrir a janela.\n\nDetalhe: {erro}\n\n\
         Atualizar o driver de vídeo costuma resolver. Se não resolver, envie ao suporte os \
         arquivos da pasta:\n{}",
        pasta_logs.display()
    ));
}

fn instalar_registro_de_travamento(pasta_logs: PathBuf) {
    let anterior = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let mensagem = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("(sem mensagem)");
        let thread = std::thread::current();
        let texto = texto_do_travamento(
            mensagem,
            info.location().map(ToString::to_string).as_deref(),
            thread.name(),
        );
        // O arquivo primeiro: se o pânico veio de dentro do log, o log pode não responder.
        let arquivo = pasta_logs.join(ARQUIVO_TRAVAMENTO);
        let _ = std::fs::write(&arquivo, &texto);
        tracing::error!("{texto}");
        anterior(info);
        // O app só fecha se o pânico aborta (o perfil de release, em qualquer thread) ou se foi
        // na thread da janela; num build de desenvolvimento, uma thread de fundo morre sozinha.
        if !cfg!(panic = "abort") && thread.name() != Some("main") {
            return;
        }
        mostrar_aviso(&format!(
            "O Lunno encontrou um erro e precisa fechar.\n\n\
             Abra o Lunno de novo para continuar. Se o erro se repetir, envie ao suporte o \
             arquivo:\n{}",
            arquivo.display()
        ));
    }));
}

/// O texto do registro de um travamento. A mensagem do pânico pode trazer dado do cliente
/// (um nome num `expect`, por exemplo) e é redigida; o local no código não.
fn texto_do_travamento(mensagem: &str, local: Option<&str>, thread: Option<&str>) -> String {
    format!(
        "Lunno {versao} ({sistema}) travou.\nLocal: {local}\nThread: {thread}\nMensagem: {mensagem}\n",
        versao = env!("CARGO_PKG_VERSION"),
        sistema = std::env::consts::OS,
        local = local.unwrap_or("desconhecido"),
        thread = thread.unwrap_or("sem nome"),
        mensagem = redigir_dados_pessoais(mensagem),
    )
}

fn mostrar_aviso(texto: &str) {
    let _ = rfd::MessageDialog::new()
        .set_title("Lunno")
        .set_description(texto)
        .set_level(rfd::MessageLevel::Error)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

/// Escreve no arquivo cada linha de log com os dados pessoais redigidos (CPF, CNPJ, telefone,
/// e-mail). A data no começo da linha fica intacta: o redator a confundiria com um telefone.
struct SemDadosPessoais<M>(M);

impl<'a, M: MakeWriter<'a>> MakeWriter<'a> for SemDadosPessoais<M> {
    type Writer = EscritorSemDadosPessoais<M::Writer>;

    fn make_writer(&'a self) -> Self::Writer {
        EscritorSemDadosPessoais(self.0.make_writer())
    }
}

struct EscritorSemDadosPessoais<W>(W);

impl<W: io::Write> io::Write for EscritorSemDadosPessoais<W> {
    /// O `fmt` do tracing escreve o evento inteiro de uma vez, então `buf` é uma linha completa.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .write_all(linha_sem_dados_pessoais(&String::from_utf8_lossy(buf)).as_bytes())?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// Redige tudo depois da data (o texto até o primeiro espaço).
fn linha_sem_dados_pessoais(linha: &str) -> String {
    match linha.split_once(' ') {
        Some((data, resto)) => format!("{data} {}", redigir_dados_pessoais(resto)),
        None => redigir_dados_pessoais(linha),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn linha_de_log_perde_o_cpf_e_guarda_a_data() {
        let linha = "2026-12-07T13:45:01.123456Z  INFO cardeal_desktop: cliente 529.982.247-25 \
                     fone (11) 98765-4321 salvo\n";
        let limpa = linha_sem_dados_pessoais(linha);
        assert!(limpa.starts_with("2026-12-07T13:45:01.123456Z "));
        assert!(!limpa.contains("529.982.247-25"));
        assert!(!limpa.contains("98765-4321"));
        assert!(limpa.contains("[cpf]"));
        assert!(limpa.ends_with("salvo\n"));
    }

    #[test]
    fn escritor_redige_o_que_passa_por_ele() {
        let mut destino = Vec::new();
        {
            let mut escritor = EscritorSemDadosPessoais(&mut destino);
            io::Write::write_all(
                &mut escritor,
                b"2026-12-07T10:00:00Z ERROR x: CNPJ 12.345.678/0001-95\n",
            )
            .unwrap();
        }
        let escrito = String::from_utf8(destino).unwrap();
        assert!(escrito.starts_with("2026-12-07T10:00:00Z ERROR x: CNPJ ["));
        assert!(!escrito.contains("12.345.678"), "vazou CNPJ: {escrito}");
    }

    #[test]
    fn travamento_guarda_o_local_e_redige_a_mensagem() {
        let texto = texto_do_travamento(
            "cliente 529.982.247-25 sem cadastro",
            Some("crates/cardeal-desktop/src/tela_os/mod.rs:120:9"),
            Some("main"),
        );
        assert!(texto.contains("tela_os/mod.rs:120:9"));
        assert!(texto.contains("Thread: main"));
        assert!(!texto.contains("529.982.247-25"));
        assert!(texto.contains(env!("CARGO_PKG_VERSION")));
    }
}
