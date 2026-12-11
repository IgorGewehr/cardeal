//! Modelos prontos de estrutura mercadológica: a empresa nova escolhe um e já começa com a
//! árvore montada (departamentos › categorias › subcategorias), em vez de cadastrar centenas de
//! grupos à mão. Aplicar é idempotente (só cria o que falta, por nome sob o mesmo pai) e leva os
//! **nomes dos níveis** do modelo ("Departamento", "Categoria"…), para o sistema falar como o
//! setor fala.
//!
//! Os modelos são planilhas embutidas no programa (a mesma que a pessoa importaria à mão) e
//! passam pelo mesmo planejador de [`crate::importacao_estrutura`]: um caminho por linha.

#[cfg(feature = "sqlite")]
use cardeal_kernel::{CodigoErro, Erro, Id, Resultado};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::{Comando, Consulta, Risco};
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::hierarquia::NOMES_NIVEL;
#[cfg(feature = "sqlite")]
use crate::importacao_estrutura::planejar;
#[cfg(feature = "sqlite")]
use crate::importacao_estrutura::NoExistente;

/// A chave de `nucleo_configuracao` com os nomes dos níveis (separados por `|`).
pub const CHAVE_NOMES_DOS_NIVEIS: &str = "estoque.nomes_dos_niveis";

/// Um modelo embutido.
#[derive(Debug, Clone, Copy)]
pub struct ModeloDeEstrutura {
    /// O identificador estável.
    pub id: &'static str,
    /// O nome para o usuário.
    pub nome: &'static str,
    /// Para quem serve.
    pub descricao: &'static str,
    /// O nome de cada nível.
    pub niveis: [&'static str; 4],
    /// A planilha: um caminho por linha, separado por `;`.
    pub csv: &'static str,
}

/// Os modelos que o programa traz.
pub const MODELOS: [ModeloDeEstrutura; 2] = [
    ModeloDeEstrutura {
        id: "supermercado",
        nome: "Supermercado e varejo alimentar",
        descricao: "13 departamentos (açougue, bebidas, mercearia, hortifrúti, padaria, limpeza, \
                    higiene, pet shop…) já com as categorias e subcategorias.",
        niveis: ["Departamento", "Categoria", "Subcategoria", "Detalhe"],
        csv: include_str!("modelos_estrutura/supermercado.csv"),
    },
    ModeloDeEstrutura {
        id: "assistencia",
        nome: "Assistência técnica e eletrônicos",
        descricao: "Peças, acessórios, aparelhos, consumíveis e serviços de bancada.",
        niveis: NOMES_NIVEL,
        csv: include_str!("modelos_estrutura/assistencia.csv"),
    },
];

/// O modelo de um identificador.
#[must_use]
pub fn modelo(id: &str) -> Option<&'static ModeloDeEstrutura> {
    MODELOS.iter().find(|m| m.id == id)
}

/// O que a tela mostra de um modelo antes de aplicar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResumoDeModelo {
    /// O identificador.
    pub id: String,
    /// O nome.
    pub nome: String,
    /// Para quem serve.
    pub descricao: String,
    /// Os nomes dos níveis.
    pub niveis: Vec<String>,
    /// Quantos grupos o modelo cria numa árvore vazia.
    pub grupos: u32,
    /// Os nomes do primeiro nível (uma amostra para reconhecer o modelo).
    pub primeiro_nivel: Vec<String>,
}

#[cfg(feature = "sqlite")]
fn resumir(m: &ModeloDeEstrutura) -> ResumoDeModelo {
    let plano = planejar(m.csv, &[]);
    ResumoDeModelo {
        id: m.id.to_owned(),
        nome: m.nome.to_owned(),
        descricao: m.descricao.to_owned(),
        niveis: m.niveis.iter().map(|n| (*n).to_owned()).collect(),
        grupos: u32::try_from(plano.nos.len()).unwrap_or(u32::MAX),
        primeiro_nivel: plano
            .nos
            .iter()
            .filter(|n| n.nivel == 1)
            .map(|n| n.nome.clone())
            .collect(),
    }
}

/// Os modelos disponíveis.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ModelosDeEstrutura;

impl Consulta for ModelosDeEstrutura {
    type Saida = Vec<ResumoDeModelo>;
    const PERMISSAO: &'static str = "estoque.produto.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, _ctx: &Ctx, _conexao: &Connection) -> Resultado<Self::Saida> {
        Ok(MODELOS.iter().map(resumir).collect())
    }
}

/// Os nomes que a empresa dá aos quatro níveis (os padrões, se nunca mudou).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct NomesDosNiveis;

impl Consulta for NomesDosNiveis {
    type Saida = Vec<String>;
    const PERMISSAO: &'static str = "estoque.produto.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        nomes_da_empresa(conexao, ctx.organizacao)
    }
}

#[cfg(feature = "sqlite")]
fn nomes_da_empresa(conexao: &Connection, empresa: Id) -> Resultado<Vec<String>> {
    let guardado: Option<String> = conexao
        .query_row(
            "SELECT valor FROM nucleo_configuracao WHERE empresa = ?1 AND chave = ?2",
            params![empresa.em_bytes().as_slice(), CHAVE_NOMES_DOS_NIVEIS],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| Erro::novo(CodigoErro::FALHA_DE_DISCO, e.to_string()))?;
    let mut nomes: Vec<String> = NOMES_NIVEL.iter().map(|n| (*n).to_owned()).collect();
    if let Some(g) = guardado {
        for (i, parte) in g.split('|').take(nomes.len()).enumerate() {
            if !parte.trim().is_empty() {
                parte.trim().clone_into(&mut nomes[i]);
            }
        }
    }
    Ok(nomes)
}

/// Cria a árvore do modelo (o que ainda não existe) e adota os nomes dos níveis dele.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AplicarModeloDeEstrutura {
    /// O identificador do modelo ([`MODELOS`]).
    pub modelo: String,
}

impl Comando for AplicarModeloDeEstrutura {
    type Saida = crate::EstruturaImportada;
    const PERMISSAO: &'static str = "estoque.produto.criar";
    const RISCO: Risco = Risco::Medio;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        let Some(m) = modelo(&self.modelo) else {
            return Err(Erro::novo(
                CodigoErro::NAO_ENCONTRADO,
                format!("modelo de estrutura desconhecido: {}", self.modelo),
            ));
        };
        let existentes: Vec<NoExistente> =
            crate::consultas_importacao::nos_existentes(uow.conexao(), ctx.organizacao)?;
        let plano = planejar(m.csv, &existentes);
        if let Some(e) = plano.erros.first() {
            // Um modelo embutido nunca deveria errar: o teste do crate garante.
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                format!("o modelo tem erro na linha {}: {}", e.linha, e.mensagem),
            ));
        }
        let ids = crate::comandos::criar_grupos_planejados(
            &plano.nos,
            &existentes,
            ctx.organizacao,
            uow,
        )?;
        // Os rótulos acompanham o catálogo (a organização) e só mudam numa árvore que era vazia:
        // quem já tem a sua não vê o app trocar de vocabulário.
        if existentes.is_empty() {
            uow.conexao()
                .execute(
                    "INSERT INTO nucleo_configuracao (empresa, chave, valor) VALUES (?1, ?2, ?3)
                     ON CONFLICT(empresa, chave) DO UPDATE SET valor = ?3",
                    params![
                        ctx.organizacao.em_bytes().as_slice(),
                        CHAVE_NOMES_DOS_NIVEIS,
                        m.niveis.join("|")
                    ],
                )
                .map_err(|e| Erro::novo(CodigoErro::FALHA_DE_DISCO, e.to_string()))?;
        }
        Ok(crate::EstruturaImportada {
            criados: u32::try_from(ids.len()).unwrap_or(u32::MAX),
            ja_existiam: plano.ja_existiam,
        })
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn todo_modelo_embutido_e_uma_planilha_valida() {
        for m in &MODELOS {
            let plano = planejar(m.csv, &[]);
            assert!(
                plano.erros.is_empty(),
                "{}: {:?}",
                m.id,
                plano.erros.first()
            );
            assert!(!plano.nos.is_empty(), "{} vazio", m.id);
        }
    }

    #[test]
    fn o_modelo_de_supermercado_tem_os_13_departamentos_da_equipe() {
        let r = resumir(modelo("supermercado").unwrap());
        assert_eq!(r.primeiro_nivel.len(), 13, "{:?}", r.primeiro_nivel);
        for d in [
            "AÇOUGUE",
            "BAZAR",
            "BEBIDAS",
            "HORTIFRUTI",
            "HIGIENE PESSOAL",
            "LIMPEZA",
            "MERCEARIA ALTO GIRO",
            "MERCEARIA FRIOS",
            "MERCEARIA SECA",
            "PADARIA",
            "PET SHOP",
            "TABACARIA",
            "MATERIAIS DE CONSUMO",
        ] {
            assert!(r.primeiro_nivel.iter().any(|n| n == d), "falta {d}");
        }
        assert!(r.grupos > 600, "{} grupos", r.grupos);
        assert_eq!(r.niveis[0], "Departamento");
    }
}
