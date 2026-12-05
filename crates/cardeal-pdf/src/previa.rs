//! A prévia de um PDF na tela: as páginas rasterizadas (`hayro`, Rust puro — o mesmo no Linux e
//! no Windows, sem visualizador externo). A tela mostra o próprio PDF que vai para o papel.

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::RenderSettings;

use crate::ErroPdf;

/// Uma página como imagem: RGBA (pré-multiplicado, fundo branco), linha a linha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaginaRenderizada {
    /// Largura em pixels.
    pub largura: u32,
    /// Altura em pixels.
    pub altura: u32,
    /// Os pixels, 4 bytes cada.
    pub rgba: Vec<u8>,
}

/// As páginas do PDF em imagens. `escala` 1,0 = 72 pontos por polegada (A4 ≈ 595×842 px).
///
/// # Errors
/// [`ErroPdf::Previa`] se o PDF não abrir.
pub fn renderizar(pdf: &[u8], escala: f32) -> Result<Vec<PaginaRenderizada>, ErroPdf> {
    let doc = Pdf::new(pdf.to_vec()).map_err(|e| ErroPdf::Previa(format!("{e:?}")))?;
    let paginas = hayro::render_pdf(
        &doc,
        escala,
        InterpreterSettings::default(),
        &RenderSettings::default(),
        None,
    )
    .ok_or_else(|| ErroPdf::Previa("o PDF não tem páginas".into()))?;
    Ok(paginas
        .into_iter()
        .map(|p| PaginaRenderizada {
            largura: u32::from(p.width()),
            altura: u32::from(p.height()),
            rgba: p.data_as_u8_slice().to_vec(),
        })
        .collect())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_danfe_vira_uma_imagem_a4_com_conteudo() {
        let pdf = crate::gerar_danfe(&crate::danfe::testes::exemplo(3));
        let inicio = std::time::Instant::now();
        let paginas = renderizar(&pdf, 2.0).unwrap();
        let tempo = inicio.elapsed();
        assert_eq!(paginas.len(), 1);
        let p = &paginas[0];
        // 595,28 × 841,89 pt em 2× = 1190,56 × 1683,78 px: o arredondamento é do renderizador.
        assert_eq!(p.largura, 1190, "A4 em 2×");
        assert!(
            (1683..=1684).contains(&p.altura),
            "A4 em 2×: altura {}",
            p.altura
        );
        assert_eq!(p.rgba.len(), (p.largura * p.altura * 4) as usize);
        // Tinta na página (texto, linhas): nem tudo branco.
        assert!(
            p.rgba.chunks(4).any(|px| px[0] < 100),
            "a página tem conteúdo"
        );
        if let Ok(destino) = std::env::var("CARDEAL_PREVIA_SAIDA") {
            image::RgbaImage::from_raw(p.largura, p.altura, p.rgba.clone())
                .unwrap()
                .save(destino)
                .unwrap();
            eprintln!("renderizado em {tempo:?}");
        }
        assert!(renderizar(b"nao e pdf", 1.0).is_err());
    }
}
