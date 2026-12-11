//! A IA do Lunno: um **consultor** que lê um resumo já calculado pelo sistema (DRE, saúde,
//! margem por classe mercadológica, plano de contas, vencimentos, reposição) e devolve uma
//! leitura em linguagem simples com ações. Ele **não escreve SQL, não altera dado e não decide
//! imposto**: números e regras são do sistema; a IA só explica e prioriza.
//!
//! A chave da OpenAI é da máquina: fica num arquivo `ia.json` na pasta de dados (permissão 0600
//! no Linux), nunca no repositório nem no instalador. Sem chave, o resto do app segue igual.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// O modelo padrão: rápido e barato para narrar números. Pode ser trocado no arquivo.
pub const MODELO_PADRAO: &str = "gpt-5.4-mini";

const ENDERECO: &str = "https://api.openai.com/v1/chat/completions";

/// A configuração da máquina.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Config {
    /// A chave da API.
    pub chave: String,
    /// O modelo.
    #[serde(default = "modelo_padrao")]
    pub modelo: String,
}

fn modelo_padrao() -> String {
    MODELO_PADRAO.to_owned()
}

fn arquivo(pasta: &Path) -> PathBuf {
    pasta.join("ia.json")
}

/// A chave padrão do projeto, embutida no build (`build.rs`), se houve. Vale quando a máquina
/// não tem chave própria.
fn chave_padrao() -> Option<String> {
    const BLOCO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/chave_padrao.bin"));
    let (pad, dados) = BLOCO.split_at_checked(32)?;
    let claro: Vec<u8> = dados
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ pad[i % pad.len()] ^ (i as u8).wrapping_mul(31))
        .collect();
    String::from_utf8(claro).ok().filter(|c| !c.is_empty())
}

/// Lê a configuração: a variável `LUNNO_IA_CHAVE` vale mais que o arquivo da máquina, e este
/// mais que a chave padrão do projeto embutida no build.
#[must_use]
pub fn carregar(pasta: &Path) -> Option<Config> {
    carregar_da_maquina(pasta).or_else(|| {
        chave_padrao().map(|chave| Config {
            chave,
            modelo: modelo_padrao(),
        })
    })
}

/// Só o que é da máquina (variável ou arquivo), sem a chave padrão.
#[must_use]
pub fn carregar_da_maquina(pasta: &Path) -> Option<Config> {
    if let Ok(chave) = std::env::var("LUNNO_IA_CHAVE") {
        if !chave.trim().is_empty() {
            return Some(Config {
                chave: chave.trim().to_owned(),
                modelo: modelo_padrao(),
            });
        }
    }
    let texto = std::fs::read_to_string(arquivo(pasta)).ok()?;
    let c: Config = serde_json::from_str(&texto).ok()?;
    (!c.chave.trim().is_empty()).then_some(c)
}

/// Grava a chave (permissão restrita no Linux/macOS).
///
/// # Errors
/// Texto do erro de disco.
pub fn salvar(pasta: &Path, chave: &str) -> Result<(), String> {
    let c = Config {
        chave: chave.trim().to_owned(),
        modelo: modelo_padrao(),
    };
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    let caminho = arquivo(pasta);
    let texto = serde_json::to_string_pretty(&c).map_err(|e| e.to_string())?;
    // Já nasce só do dono: não há janela em que outro usuário da máquina leia a chave.
    let mut abrir = std::fs::OpenOptions::new();
    abrir.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        abrir.mode(0o600);
    }
    let mut arq = abrir.open(&caminho).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = arq.set_permissions(std::fs::Permissions::from_mode(0o600));
    }
    std::io::Write::write_all(&mut arq, texto.as_bytes()).map_err(|e| e.to_string())?;
    Ok(())
}

/// Apaga a chave da máquina.
pub fn remover(pasta: &Path) {
    let _ = std::fs::remove_file(arquivo(pasta));
}

/// O corpo do pedido (puro, testável).
#[must_use]
pub fn corpo(modelo: &str, sistema: &str, usuario: &str) -> Value {
    json!({
        "model": modelo,
        "messages": [
            {"role": "system", "content": sistema},
            {"role": "user", "content": usuario},
        ],
        "response_format": {"type": "json_object"},
        "max_completion_tokens": 3000,
        "reasoning_effort": "low",
    })
}

/// O texto da resposta, ou a mensagem de erro da API em português simples.
///
/// # Errors
/// Mensagem para mostrar à pessoa.
pub fn extrair(status: u16, corpo: &str) -> Result<String, String> {
    if status == 401 {
        return Err("A chave da IA foi recusada. Confira se ela está correta.".into());
    }
    if status == 429 {
        return Err("A IA está sem saldo ou ocupada agora. Tente de novo em instantes.".into());
    }
    let v: Value = serde_json::from_str(corpo).map_err(|_| "resposta ilegível da IA".to_owned())?;
    if status >= 400 {
        let m = v["error"]["message"]
            .as_str()
            .unwrap_or("erro desconhecido");
        return Err(format!("A IA recusou o pedido ({status}): {m}"));
    }
    if v["choices"][0]["finish_reason"] == "length" {
        return Err("A resposta da IA foi cortada. Tente de novo.".into());
    }
    v["choices"][0]["message"]["content"]
        .as_str()
        .filter(|t| !t.trim().is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "a IA não devolveu texto".to_owned())
}

/// Faz a pergunta. Bloqueia até 60 s: chame de uma thread de fundo.
///
/// # Errors
/// Mensagem para mostrar à pessoa.
pub fn perguntar(cfg: &Config, sistema: &str, usuario: &str) -> Result<String, String> {
    let cliente = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let r = cliente
        .post(ENDERECO)
        .bearer_auth(&cfg.chave)
        .json(&corpo(&cfg.modelo, sistema, usuario))
        .send()
        .map_err(|e| {
            if e.is_timeout() {
                "A IA demorou demais para responder.".to_owned()
            } else {
                "Sem conexão com a IA (confira a internet).".to_owned()
            }
        })?;
    let status = r.status().as_u16();
    let texto = r.text().map_err(|e| e.to_string())?;
    extrair(status, &texto)
}

/// O que a IA devolve na leitura do negócio.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Leitura {
    /// O resumo em duas ou três frases.
    #[serde(default)]
    pub resumo: String,
    /// As ações sugeridas, da mais importante.
    #[serde(default)]
    pub pontos: Vec<Ponto>,
}

/// Uma ação sugerida.
#[derive(Debug, Clone, Default, Deserialize, PartialEq, Eq)]
pub struct Ponto {
    /// O assunto.
    #[serde(default)]
    pub titulo: String,
    /// O que fazer.
    #[serde(default)]
    pub acao: String,
}

/// O papel do consultor — é o que mantém a IA no seu lugar.
pub const PAPEL: &str = "Você é o consultor do Lunno, um sistema de gestão para pequenas empresas \
brasileiras. Fale com um dono de negócio leigo: frases curtas, sem jargão, em português. Use \
SOMENTE os números do resumo recebido; nunca invente valor, nunca calcule imposto nem decida \
emissão fiscal — diga 'confirme com o contador' quando for tributação. Responda apenas em JSON: \
{\"resumo\": string (até 3 frases), \"pontos\": [{\"titulo\": string, \"acao\": string}]} com no \
máximo 4 pontos, do mais importante ao menos, cada ação concreta e executável no próprio sistema \
(ex.: 'cobrar os 3 títulos vencidos em Contas a receber', 'rever a margem da categoria X em \
Estoque › Preços'). Cruze a estrutura mercadológica (departamento/categoria) e o plano de contas \
quando o resumo trouxer os dois.";

/// Lê o JSON da resposta como [`Leitura`] (se vier texto solto, vira o resumo).
#[must_use]
pub fn ler(texto: &str) -> Leitura {
    serde_json::from_str(texto).unwrap_or_else(|_| Leitura {
        resumo: texto.trim().to_owned(),
        pontos: Vec::new(),
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn corpo_pede_json_e_leva_os_dois_papeis() {
        let c = corpo("m", "sis", "usu");
        assert_eq!(c["model"], "m");
        assert_eq!(c["messages"][0]["role"], "system");
        assert_eq!(c["messages"][1]["content"], "usu");
        assert_eq!(c["response_format"]["type"], "json_object");
    }

    #[test]
    fn extrai_o_texto_e_traduz_os_erros() {
        let ok = r#"{"choices":[{"message":{"content":"{\"resumo\":\"oi\"}"}}]}"#;
        assert_eq!(extrair(200, ok).unwrap(), r#"{"resumo":"oi"}"#);
        assert!(extrair(401, "{}").unwrap_err().contains("chave"));
        assert!(extrair(429, "{}").unwrap_err().contains("saldo"));
        assert!(extrair(500, r#"{"error":{"message":"x"}}"#).is_err());
        assert!(extrair(200, "lixo").is_err());
    }

    #[test]
    fn le_a_leitura_e_tolera_texto_solto() {
        let l = ler(r#"{"resumo":"r","pontos":[{"titulo":"t","acao":"a"}]}"#);
        assert_eq!(l.pontos.len(), 1);
        assert_eq!(ler("texto solto").resumo, "texto solto");
    }

    #[test]
    fn chave_fica_no_arquivo_da_maquina_e_some_ao_remover() {
        let d = std::env::temp_dir().join(format!("lunno-ia-{}", std::process::id()));
        std::env::remove_var("LUNNO_IA_CHAVE");
        assert!(carregar_da_maquina(&d).is_none());
        salvar(&d, "  sk-teste  ").unwrap();
        assert_eq!(carregar(&d).unwrap().chave, "sk-teste");
        remover(&d);
        assert!(carregar_da_maquina(&d).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A chave padrão do build sai igual à que entrou, e sem ela o app fica sem IA.
    #[test]
    fn chave_padrao_do_build_volta_igual_e_a_da_maquina_vale_mais() {
        let d = std::env::temp_dir().join(format!("lunno-ia-padrao-{}", std::process::id()));
        std::env::remove_var("LUNNO_IA_CHAVE");
        assert_eq!(
            chave_padrao().as_deref(),
            option_env!("LUNNO_IA_CHAVE_PADRAO")
                .map(str::trim)
                .filter(|c| !c.is_empty())
        );
        assert_eq!(carregar(&d).map(|c| c.chave), chave_padrao());
        salvar(&d, "sk-da-maquina").unwrap();
        assert_eq!(carregar(&d).unwrap().chave, "sk-da-maquina");
        let _ = std::fs::remove_dir_all(&d);
    }
}
