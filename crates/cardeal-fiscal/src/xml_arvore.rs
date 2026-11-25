//! Uma árvore mínima de um XML já recebido (a NFS-e autorizada, por exemplo), para ler campos
//! por caminho — `no.texto("DPS/infDPS/prest/CNPJ")` — sem se importar com namespace nem com a
//! assinatura. Só leitura: quem escreve XML fiscal no Cardeal é o escritor canônico.

use quick_xml::events::Event;
use quick_xml::reader::Reader;

/// Um elemento: o nome local (sem prefixo), o texto direto e os filhos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct No {
    /// O nome local.
    pub nome: String,
    /// Os atributos (nome local, valor).
    pub atributos: Vec<(String, String)>,
    /// O texto direto (as entidades já resolvidas).
    pub texto: String,
    /// Os filhos, na ordem.
    pub filhos: Vec<No>,
}

fn local(nome: &[u8]) -> String {
    let s = String::from_utf8_lossy(nome);
    s.rsplit(':').next().unwrap_or_default().to_owned()
}

impl No {
    /// Lê o documento inteiro; devolve a raiz.
    ///
    /// # Errors
    /// O texto não é XML bem formado.
    pub fn ler(xml: &str) -> Result<Self, String> {
        let mut leitor = Reader::from_str(xml);
        let mut pilha: Vec<No> = vec![No::default()];
        loop {
            match leitor.read_event().map_err(|e| e.to_string())? {
                Event::Start(e) => {
                    let mut no = No {
                        nome: local(e.name().as_ref()),
                        ..No::default()
                    };
                    for a in e.attributes().flatten() {
                        no.atributos.push((
                            local(a.key.as_ref()),
                            a.unescape_value()
                                .map(std::borrow::Cow::into_owned)
                                .unwrap_or_default(),
                        ));
                    }
                    pilha.push(no);
                }
                Event::Empty(e) => {
                    let no = No {
                        nome: local(e.name().as_ref()),
                        ..No::default()
                    };
                    if let Some(pai) = pilha.last_mut() {
                        pai.filhos.push(no);
                    }
                }
                Event::Text(t) => {
                    if let Some(atual) = pilha.last_mut() {
                        atual.texto.push_str(
                            &t.unescape()
                                .map(std::borrow::Cow::into_owned)
                                .unwrap_or_default(),
                        );
                    }
                }
                Event::CData(t) => {
                    if let Some(atual) = pilha.last_mut() {
                        atual.texto.push_str(&String::from_utf8_lossy(&t));
                    }
                }
                Event::End(_) => {
                    let no = pilha.pop().ok_or("XML desbalanceado")?;
                    match pilha.last_mut() {
                        Some(pai) => pai.filhos.push(no),
                        None => return Err("XML desbalanceado".into()),
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
        let raiz = pilha.pop().ok_or("XML vazio")?;
        raiz.filhos
            .into_iter()
            .next()
            .ok_or_else(|| "XML vazio".to_owned())
    }

    /// O primeiro filho com o nome dado.
    #[must_use]
    pub fn filho(&self, nome: &str) -> Option<&No> {
        self.filhos.iter().find(|f| f.nome == nome)
    }

    /// O elemento no caminho (`a/b/c`, a partir deste).
    #[must_use]
    pub fn em(&self, caminho: &str) -> Option<&No> {
        caminho
            .split('/')
            .filter(|p| !p.is_empty())
            .try_fold(self, |no, parte| no.filho(parte))
    }

    /// O texto (aparado) no caminho, se existe e não é vazio.
    #[must_use]
    pub fn texto(&self, caminho: &str) -> Option<String> {
        self.em(caminho)
            .map(|n| n.texto.trim().to_owned())
            .filter(|t| !t.is_empty())
    }

    /// O valor de um atributo.
    #[must_use]
    pub fn atributo(&self, nome: &str) -> Option<&str> {
        self.atributos
            .iter()
            .find(|(n, _)| n == nome)
            .map(|(_, v)| v.as_str())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn le_caminhos_texto_e_atributos() {
        let x = No::ler(
            "<?xml version=\"1.0\"?><NFSe xmlns=\"http://www.sped.fazenda.gov.br/nfse\">\
             <infNFSe Id=\"NFS123\"><nNFSe>7</nNFSe><emit><xNome>A &amp; B</xNome></emit>\
             <vazio/></infNFSe></NFSe>",
        )
        .unwrap();
        assert_eq!(x.nome, "NFSe");
        assert_eq!(x.texto("infNFSe/nNFSe").as_deref(), Some("7"));
        assert_eq!(x.texto("infNFSe/emit/xNome").as_deref(), Some("A & B"));
        assert_eq!(x.em("infNFSe").unwrap().atributo("Id"), Some("NFS123"));
        assert!(x.texto("infNFSe/vazio").is_none());
        assert!(x.texto("infNFSe/nada").is_none());
        assert!(No::ler("<a><b></a>").is_err());
    }
}
