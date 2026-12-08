//! A trilha de auditoria encadeada por hash (`docs/06-modelo-de-dados.md` §2.1): o cálculo do
//! hash de cada linha e a conferência da corrente inteira.
//!
//! Cada linha guarda o hash da anterior e o próprio, calculado sobre a anterior, a posição,
//! o instante, o usuário, a ação, a entidade e o antes/depois. Mudar, apagar ou inserir uma
//! linha no meio pelo SQLite quebra a corrente dali em diante — e [`conferir_trilha`] aponta
//! onde.

use rusqlite::Connection;

use crate::ErroArmazenamento;

/// O que entra no hash de uma linha da trilha.
pub(crate) struct LinhaParaHash<'a> {
    pub anterior: &'a [u8],
    pub seq: i64,
    pub quando_micros: i64,
    pub usuario: &'a [u8],
    pub acao: &'a str,
    pub entidade_id: Option<&'a [u8]>,
    pub antes: Option<&'a [u8]>,
    pub depois: Option<&'a [u8]>,
}

impl LinhaParaHash<'_> {
    /// O hash BLAKE3 da linha.
    pub(crate) fn hash(&self) -> [u8; 32] {
        let mut h = blake3::Hasher::new();
        h.update(self.anterior);
        h.update(&self.seq.to_le_bytes());
        h.update(&self.quando_micros.to_le_bytes());
        h.update(self.usuario);
        h.update(self.acao.as_bytes());
        if let Some(id) = self.entidade_id {
            h.update(id);
        }
        if let Some(a) = self.antes {
            h.update(a);
        }
        if let Some(d) = self.depois {
            h.update(d);
        }
        *h.finalize().as_bytes()
    }
}

/// Confere a corrente inteira da trilha. `Ok(None)` = íntegra; `Ok(Some(seq))` = a primeira
/// linha cujo encadeamento ou hash não confere (adulterada, ou alguma antes dela sumiu).
///
/// # Errors
/// Falha do SQLite.
pub fn conferir_trilha(c: &Connection) -> Result<Option<i64>, ErroArmazenamento> {
    let mut stmt = c
        .prepare(
            "SELECT seq, quando, usuario, acao, entidade_id, antes, depois, hash_anterior, hash
               FROM nucleo_auditoria ORDER BY seq",
        )
        .map_err(ErroArmazenamento::sqlite)?;
    let mut linhas = stmt.query([]).map_err(ErroArmazenamento::sqlite)?;
    let mut anterior = vec![0u8; 32];
    while let Some(r) = linhas.next().map_err(ErroArmazenamento::sqlite)? {
        let seq: i64 = r.get(0).map_err(ErroArmazenamento::sqlite)?;
        let quando: i64 = r.get(1).map_err(ErroArmazenamento::sqlite)?;
        let usuario: Vec<u8> = r.get(2).map_err(ErroArmazenamento::sqlite)?;
        let acao: String = r.get(3).map_err(ErroArmazenamento::sqlite)?;
        let entidade_id: Option<Vec<u8>> = r.get(4).map_err(ErroArmazenamento::sqlite)?;
        let antes: Option<Vec<u8>> = r.get(5).map_err(ErroArmazenamento::sqlite)?;
        let depois: Option<Vec<u8>> = r.get(6).map_err(ErroArmazenamento::sqlite)?;
        let hash_anterior: Vec<u8> = r.get(7).map_err(ErroArmazenamento::sqlite)?;
        let hash: Vec<u8> = r.get(8).map_err(ErroArmazenamento::sqlite)?;
        let esperado = LinhaParaHash {
            anterior: &anterior,
            seq,
            quando_micros: quando,
            usuario: &usuario,
            acao: &acao,
            entidade_id: entidade_id.as_deref(),
            antes: antes.as_deref(),
            depois: depois.as_deref(),
        }
        .hash();
        if hash_anterior != anterior || hash != esperado {
            return Ok(Some(seq));
        }
        anterior = hash;
    }
    Ok(None)
}
