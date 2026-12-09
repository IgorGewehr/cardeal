//! Todo caractere que as telas e os componentes escrevem existe na fonte do app.
//!
//! O egui não avisa quando falta um glifo: desenha um quadradinho no lugar. O "limpar a busca"
//! da `BarraFiltros` e quatro botões de remover saíram assim por meses, com um "✕" (U+2715)
//! que nem a Inter nem as reservas do egui têm. Este teste lê o código de `cardeal-desktop` e de
//! `cardeal-ui` (comentários de fora) e cobra cada caractere fora do ASCII.
//!
//! Fica no binário, e não em `tests/`: um teste de integração faz o `cargo test` recompilar o
//! `cardeal-desktop.exe` sem a feature `demo`, e a captura de tela seguinte abria o app de verdade.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, FontId};

/// Os `.rs` de uma pasta, recursivamente.
fn fontes_rust(pasta: &Path, saida: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(pasta) else {
        return;
    };
    for entrada in entradas.flatten() {
        let caminho = entrada.path();
        if caminho.is_dir() {
            fontes_rust(&caminho, saida);
        } else if caminho.extension().is_some_and(|e| e == "rs") {
            saida.push(caminho);
        }
    }
}

/// A linha sem o comentário: corta no primeiro `//` fora de aspas.
fn sem_comentario(linha: &str) -> &str {
    let mut em_texto = false;
    let mut anterior = ' ';
    for (i, c) in linha.char_indices() {
        match c {
            '"' if anterior != '\\' => em_texto = !em_texto,
            '/' if !em_texto && anterior == '/' => return &linha[..i - 1],
            _ => {}
        }
        anterior = c;
    }
    linha
}

#[test]
fn todo_caractere_das_telas_existe_na_fonte() {
    let raiz = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut arquivos = Vec::new();
    fontes_rust(&raiz.join("src"), &mut arquivos);
    fontes_rust(&raiz.join("../cardeal-ui/src"), &mut arquivos);
    fontes_rust(&raiz.join("../cardeal-ui/examples"), &mut arquivos);
    assert!(
        arquivos.len() > 50,
        "não achou o código ({})",
        arquivos.len()
    );

    // Caractere → um lugar onde aparece.
    let mut usados: BTreeMap<char, String> = BTreeMap::new();
    for arquivo in &arquivos {
        let texto = std::fs::read_to_string(arquivo).unwrap_or_default();
        for (n, linha) in texto.lines().enumerate() {
            for c in sem_comentario(linha).chars().filter(|c| !c.is_ascii()) {
                usados
                    .entry(c)
                    .or_insert_with(|| format!("{}:{}", arquivo.display(), n + 1));
            }
        }
    }

    let ctx = egui::Context::default();
    cardeal_ui::tokens::instalar_fontes(&ctx);
    let _ = ctx.run(egui::RawInput::default(), |_| {});
    let fonte = FontId::proportional(14.0);
    let faltam: Vec<String> = usados
        .iter()
        .filter(|(c, _)| !ctx.fonts(|f| f.has_glyph(&fonte, **c)))
        .map(|(c, onde)| format!("{c} (U+{:04X}) em {onde}", u32::from(*c)))
        .collect();
    assert!(
        faltam.is_empty(),
        "a fonte do app não tem estes caracteres (sairiam como quadradinho):\n{}",
        faltam.join("\n")
    );
}
