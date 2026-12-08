//! O registro de ações: a trilha de auditoria (`nucleo_auditoria`) lida para quem administra
//! a empresa — quem fez o quê e quando, e se a corrente de hash está íntegra.
//!
//! O despacho grava uma linha por comando marcado `AUDITA` (baixas, estornos, cancelamentos,
//! notas, usuários...), só com o nome do comando e a permissão — nunca a carga.

use cardeal_kernel::Instante;
#[cfg(feature = "sqlite")]
use cardeal_kernel::{CodigoErro, Erro, Resultado};
use cardeal_modkit::Consulta;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
#[cfg(feature = "sqlite")]
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

/// As últimas ações registradas da empresa, da mais recente para a mais antiga.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RegistroDeAcoes {
    /// Quantas linhas, no máximo.
    pub limite: u32,
}

impl Default for RegistroDeAcoes {
    fn default() -> Self {
        Self { limite: 500 }
    }
}

/// Uma ação registrada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcaoRegistrada {
    /// A posição na corrente.
    pub seq: i64,
    /// Quando.
    pub quando: Instante,
    /// Quem (o nome; o login, se não houver nome).
    pub usuario: String,
    /// O nome do comando, ex.: `"financeiro.baixar_recebimento.v1"`.
    pub acao: String,
}

impl AcaoRegistrada {
    /// A área do sistema ("Financeiro", "Notas fiscais"...).
    #[must_use]
    pub fn area(&self) -> &'static str {
        match self.acao.split('.').next().unwrap_or_default() {
            "financeiro" => "Financeiro",
            "fiscal" => "Notas fiscais",
            "os" => "Ordens de serviço",
            "pdv" => "PDV",
            "vendas" => "Vendas",
            "compras" => "Compras",
            "estoque" => "Estoque",
            "empresa" => "Empresa e usuários",
            "clientes" => "Clientes",
            _ => "Outros",
        }
    }

    /// O que foi feito, em português corrido: `financeiro.baixar_recebimento.v1` →
    /// "Baixar recebimento".
    #[must_use]
    pub fn descricao(&self) -> String {
        let mut partes: Vec<&str> = self.acao.split('.').collect();
        if partes.last().is_some_and(|p| {
            p.len() > 1 && p.starts_with('v') && p[1..].bytes().all(|b| b.is_ascii_digit())
        }) {
            partes.pop();
        }
        let miolo = if partes.len() > 1 {
            partes[1..].join(" ")
        } else {
            partes.concat()
        };
        let texto = miolo
            .split('_')
            .map(com_acento)
            .collect::<Vec<_>>()
            .join(" ");
        let mut letras = texto.chars();
        letras.next().map_or_else(String::new, |p| {
            p.to_uppercase().chain(letras).collect::<String>()
        })
    }
}

/// Os nomes de comando são ASCII (`aprovar_orcamento`); para ler, a palavra volta a ter
/// acento e as siglas voltam a ser siglas.
fn com_acento(palavra: &str) -> &str {
    match palavra {
        "alteracao" => "alteração",
        "aprovacao" => "aprovação",
        "apuracao" => "apuração",
        "balcao" => "balcão",
        "bancaria" => "bancária",
        "cobranca" => "cobrança",
        "comissao" => "comissão",
        "comissoes" => "comissões",
        "correcao" => "correção",
        "cotacao" => "cotação",
        "credito" => "crédito",
        "decisao" => "decisão",
        "devolucao" => "devolução",
        "dicionario" => "dicionário",
        "endereco" => "endereço",
        "execucao" => "execução",
        "impressao" => "impressão",
        "inventario" => "inventário",
        "lancar" => "lançar",
        "mao" => "mão",
        "numero" => "número",
        "orcamento" => "orçamento",
        "orcamentos" => "orçamentos",
        "parametros" => "parâmetros",
        "peca" => "peça",
        "pecas" => "peças",
        "preco" => "preço",
        "preferencias" => "preferências",
        "rapida" => "rápida",
        "recorrencia" => "recorrência",
        "recorrencias" => "recorrências",
        "regua" => "régua",
        "saida" => "saída",
        "serie" => "série",
        "servico" => "serviço",
        "tecnicos" => "técnicos",
        "titulo" => "título",
        "transferencia" => "transferência",
        "usuario" => "usuário",
        "nfce" => "NFC-e",
        "nfe" => "NF-e",
        "nfse" => "NFS-e",
        "efd" => "EFD",
        "icms" => "ICMS",
        "os" => "OS",
        "pdv" => "PDV",
        "xml" => "XML",
        "xmls" => "XMLs",
        "sefaz" => "Sefaz",
        outra => outra,
    }
}

/// O registro e a conferência da corrente.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistroLido {
    /// As ações, da mais recente para a mais antiga.
    pub acoes: Vec<AcaoRegistrada>,
    /// A primeira linha da corrente que não confere (`None` = íntegra).
    pub quebra_em: Option<i64>,
}

impl Consulta for RegistroDeAcoes {
    type Saida = RegistroLido;
    const PERMISSAO: &'static str = "empresa.usuarios.gerenciar";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, c: &Connection) -> Resultado<Self::Saida> {
        let falha =
            |e: &dyn std::fmt::Display| Erro::novo(CodigoErro::FALHA_INTERNA, e.to_string());
        let mut stmt = c
            .prepare_cached(
                "SELECT a.seq, a.quando, COALESCE(NULLIF(u.nome, ''), u.login, '—'), a.acao
                   FROM nucleo_auditoria a
                   LEFT JOIN nucleo_usuario u ON u.id = a.usuario
                  WHERE a.empresa = ?1
                  ORDER BY a.seq DESC
                  LIMIT ?2",
            )
            .map_err(|e| falha(&e))?;
        let acoes = stmt
            .query_map(
                rusqlite::params![ctx.empresa.em_bytes().as_slice(), self.limite.min(5_000)],
                |r| {
                    Ok(AcaoRegistrada {
                        seq: r.get(0)?,
                        quando: Instante::de_micros(r.get(1)?),
                        usuario: r.get(2)?,
                        acao: r.get(3)?,
                    })
                },
            )
            .map_err(|e| falha(&e))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| falha(&e))?;
        let quebra_em = cardeal_storage::conferir_trilha(c).map_err(|e| falha(&e))?;
        Ok(RegistroLido { acoes, quebra_em })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn acao(nome: &str) -> AcaoRegistrada {
        AcaoRegistrada {
            seq: 1,
            quando: Instante::EPOCA,
            usuario: "Ana".into(),
            acao: nome.into(),
        }
    }

    #[test]
    fn descreve_o_comando_em_portugues() {
        let a = acao("financeiro.baixar_recebimento.v1");
        assert_eq!(a.area(), "Financeiro");
        assert_eq!(a.descricao(), "Baixar recebimento");
        assert_eq!(
            acao("os.reabrir_ordem_servico.v2").descricao(),
            "Reabrir ordem serviço"
        );
        assert_eq!(acao("fiscal.emitir_nfce.v1").descricao(), "Emitir NFC-e");
        assert_eq!(
            acao("os.aprovar_orcamento_os.v1").descricao(),
            "Aprovar orçamento OS"
        );
        assert_eq!(acao("sozinho").descricao(), "Sozinho");
        assert_eq!(acao("x.y").area(), "Outros");
    }
}
