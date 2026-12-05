//! Todo nome de comando, consulta ou tarefa que o desktop e o cliente web escrevem
//! (`"os.abrir_ordem_servico.v1"`) existe no registro dos módulos distribuídos. Um nome errado
//! só apareceria na tela, quando alguém clicasse.

use std::path::{Path, PathBuf};

use cardeal_modkit::Despachante;

/// Os nomes de contrato no código: `"modulo.acao.vN"` (pode ter subníveis com ponto).
fn nomes_em(texto: &str) -> Vec<String> {
    let mut nomes = Vec::new();
    for trecho in texto.split('"').skip(1).step_by(2) {
        let partes: Vec<&str> = trecho.split('.').collect();
        let versao = partes.last().is_some_and(|v| {
            v.len() > 1 && v.starts_with('v') && v[1..].bytes().all(|b| b.is_ascii_digit())
        });
        let identificadores = partes.len() >= 3
            && partes[..partes.len() - 1]
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        if versao && identificadores {
            nomes.push(trecho.to_owned());
        }
    }
    nomes
}

fn arquivos_rs(dir: &Path, saida: &mut Vec<PathBuf>) {
    for entrada in std::fs::read_dir(dir).unwrap() {
        let caminho = entrada.unwrap().path();
        if caminho.is_dir() {
            arquivos_rs(&caminho, saida);
        } else if caminho.extension().is_some_and(|e| e == "rs") {
            saida.push(caminho);
        }
    }
}

#[test]
fn todo_contrato_chamado_pelas_telas_esta_registrado() {
    let despachante = Despachante::construir(&cardeal_distribuicao::modulos()).unwrap();
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut arquivos = Vec::new();
    for cliente in [
        "cardeal-desktop/src",
        "cardeal-web/src",
        "cardeal-cliente/src",
    ] {
        arquivos_rs(&crates.join(cliente), &mut arquivos);
    }

    let mut conferidos = 0;
    let mut faltando = Vec::new();
    for arquivo in &arquivos {
        // Os testes usam nomes de mentira de propósito (montar caminho, recusar o desconhecido).
        let nome_do_arquivo = arquivo.file_name().unwrap().to_string_lossy();
        if nome_do_arquivo.starts_with("teste") {
            continue;
        }
        let texto = std::fs::read_to_string(arquivo).unwrap();
        let producao = texto.split("#[cfg(test)]").next().unwrap_or_default();
        for nome in nomes_em(producao) {
            conferidos += 1;
            if !(despachante.tem_comando(&nome)
                || despachante.tem_consulta(&nome)
                || despachante.tem_tarefa(&nome))
            {
                faltando.push(format!("{}: {nome}", arquivo.display()));
            }
        }
    }
    assert!(
        conferidos > 300,
        "a busca deixou de achar os nomes ({conferidos})"
    );
    assert!(
        faltando.is_empty(),
        "nomes sem registro:\n{}",
        faltando.join("\n")
    );
}

#[test]
fn reconhece_so_nomes_versionados() {
    let nomes = nomes_em(r#"x("os.abrir.v1", "a.b", "fiscal.nfse.emitir.v12", "Versão v1.2")"#);
    assert_eq!(nomes, ["os.abrir.v1", "fiscal.nfse.emitir.v12"]);
}
