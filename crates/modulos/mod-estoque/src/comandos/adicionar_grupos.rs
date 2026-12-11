//! Criar e duplicar grupos da estrutura mercadológica do jeito que o dono da loja pensa: digitar
//! (ou colar) os nomes, um por linha, com o recuo dizendo o nível — sem inventar código — e
//! duplicar um grupo inteiro com tudo que há dentro.
//!
//! Os dois comandos usam o mesmo resolvedor da importação de planilha: o que já existe com o
//! mesmo nome no mesmo lugar é reaproveitado (nunca duplica sem querer) e o código é gerado.

use cardeal_kernel::Id;
#[cfg(feature = "sqlite")]
use cardeal_kernel::{CodigoErro, Erro, Resultado};
use cardeal_modkit::Comando;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::Risco;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
use serde::{Deserialize, Serialize};

/// Cria os grupos escritos em `texto` dentro de `pai` (`None` = primeiro nível).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdicionarGrupos {
    /// Onde entram; `None` = primeiro nível.
    pub pai: Option<Id>,
    /// Um nome por linha; recuar a linha (espaços ou TAB) cria o nível de baixo.
    pub texto: String,
}

/// Duplica um grupo com os subgrupos dele (e a margem, a comissão e o perfil fiscal de cada um).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicarGrupo {
    /// O grupo a copiar.
    pub origem: Id,
    /// O nome da cópia.
    pub nome: String,
}

/// Quantos grupos o comando criou.
#[derive(Debug, Serialize, Deserialize)]
pub struct GruposCriados {
    /// Novos.
    pub criados: u32,
    /// Já existiam (mesmo nome no mesmo lugar) e foram reaproveitados.
    pub ja_existiam: u32,
    /// O primeiro grupo criado (o de cima), para a tela selecionar.
    pub primeiro: Option<Id>,
}

/// Os caminhos (relativos ao pai) que o texto descreve. O nível de cada linha vem do recuo em
/// relação às anteriores, como numa lista: qualquer recuo consistente serve (2 ou 4 espaços,
/// TAB), e marcadores de lista (`-`, `*`, `•`) são ignorados.
#[cfg(any(feature = "sqlite", test))]
#[cfg(any(feature = "sqlite", test))]
pub(crate) fn caminhos_do_texto(texto: &str) -> Vec<Vec<String>> {
    let mut pilha: Vec<(usize, String)> = Vec::new();
    let mut caminhos = Vec::new();
    for linha in texto.lines() {
        let largura: usize = linha
            .chars()
            .take_while(|c| c.is_whitespace())
            .map(|c| if c == '\t' { 4 } else { 1 })
            .sum();
        let nome = linha
            .trim()
            .trim_start_matches(['-', '*', '•', '·', '›', '>'])
            .trim();
        if nome.is_empty() {
            continue;
        }
        while pilha.last().is_some_and(|(l, _)| *l >= largura) {
            pilha.pop();
        }
        pilha.push((largura, nome.to_owned()));
        caminhos.push(pilha.iter().map(|(_, n)| n.clone()).collect());
    }
    caminhos
}

impl Comando for AdicionarGrupos {
    type Saida = GruposCriados;
    const PERMISSAO: &'static str = "estoque.produto.criar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        let existentes =
            crate::consultas_importacao::nos_existentes(uow.conexao(), ctx.organizacao)?;
        let base = caminho_ate(&existentes, self.pai)?;
        let caminhos = caminhos_do_texto(&self.texto);
        if caminhos.is_empty() {
            return Err(Erro::novo(
                CodigoErro::CAMPO_OBRIGATORIO,
                "escreva pelo menos um nome",
            ));
        }
        let mut resolvedor = crate::importacao_estrutura::ResolvedorDeCaminhos::novo(&existentes);
        for rel in caminhos {
            let mut cels = base.clone();
            cels.extend(rel);
            crate::importacao_estrutura::validar_caminho(&cels)
                .map_err(|m| Erro::novo(CodigoErro::REGRA_VIOLADA, m))?;
            resolvedor.resolver(&cels);
        }
        gravar(resolvedor, &existentes, ctx, uow).map(|(s, _)| s)
    }
}

impl Comando for DuplicarGrupo {
    type Saida = GruposCriados;
    const PERMISSAO: &'static str = "estoque.produto.criar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        let nome = self.nome.trim();
        if nome.is_empty() {
            return Err(Erro::novo(
                CodigoErro::CAMPO_OBRIGATORIO,
                "dê um nome à cópia",
            ));
        }
        let existentes =
            crate::consultas_importacao::nos_existentes(uow.conexao(), ctx.organizacao)?;
        let origem = existentes
            .iter()
            .find(|e| e.id == self.origem)
            .ok_or_else(|| Erro::novo(CodigoErro::NAO_ENCONTRADO, "grupo não encontrado"))?;
        let mut acima = caminho_ate(&existentes, origem.pai)?;
        acima.push(nome.to_owned());
        // O dono da cópia + cada descendente, de cima para baixo, com o nome de sempre.
        let mut ordem: Vec<(Id, Vec<String>)> = vec![(origem.id, acima)];
        let mut i = 0;
        while i < ordem.len() {
            let (id, caminho) = ordem[i].clone();
            let mut filhos: Vec<&crate::importacao_estrutura::NoExistente> =
                existentes.iter().filter(|e| e.pai == Some(id)).collect();
            filhos.sort_by(|a, b| a.nome.cmp(&b.nome));
            for f in filhos {
                let mut c = caminho.clone();
                c.push(f.nome.clone());
                ordem.push((f.id, c));
            }
            i += 1;
        }
        let mut resolvedor = crate::importacao_estrutura::ResolvedorDeCaminhos::novo(&existentes);
        for (_, c) in &ordem {
            crate::importacao_estrutura::validar_caminho(c)
                .map_err(|m| Erro::novo(CodigoErro::REGRA_VIOLADA, m))?;
            resolvedor.resolver(c);
        }
        if resolvedor.quantos_novos() != ordem.len() {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "já existe um grupo com esse nome neste lugar",
            ));
        }
        let (saida, novos) = gravar(resolvedor, &existentes, ctx, uow)?;
        // A cópia nasce com a margem, a comissão e o fiscal de cada original.
        for ((velho, _), novo) in ordem.iter().zip(&novos) {
            uow.conexao()
                .execute(
                    "UPDATE estoque_grupo_produto SET
                       margem_desejada = (SELECT margem_desejada FROM estoque_grupo_produto WHERE id = ?1),
                       comissao = (SELECT comissao FROM estoque_grupo_produto WHERE id = ?1),
                       icms_st = (SELECT icms_st FROM estoque_grupo_produto WHERE id = ?1),
                       monofasico = (SELECT monofasico FROM estoque_grupo_produto WHERE id = ?1),
                       perfil_fiscal = (SELECT perfil_fiscal FROM estoque_grupo_produto WHERE id = ?1)
                     WHERE id = ?2",
                    rusqlite::params![
                        crate::repositorio::blob(*velho),
                        crate::repositorio::blob(*novo)
                    ],
                )
                .map_err(crate::repositorio::persist)?;
        }
        Ok(saida)
    }
}

/// O caminho (nomes, do primeiro nível até o grupo) de `ate`; vazio na raiz.
#[cfg(feature = "sqlite")]
fn caminho_ate(
    existentes: &[crate::importacao_estrutura::NoExistente],
    ate: Option<Id>,
) -> Resultado<Vec<String>> {
    let mut v = Vec::new();
    let mut atual = ate;
    while let Some(id) = atual {
        let n = existentes
            .iter()
            .find(|e| e.id == id)
            .ok_or_else(|| Erro::novo(CodigoErro::NAO_ENCONTRADO, "grupo não encontrado"))?;
        v.push(n.nome.clone());
        atual = n.pai;
        if v.len() > 8 {
            break;
        }
    }
    v.reverse();
    Ok(v)
}

#[cfg(feature = "sqlite")]
fn gravar(
    resolvedor: crate::importacao_estrutura::ResolvedorDeCaminhos,
    existentes: &[crate::importacao_estrutura::NoExistente],
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<(GruposCriados, Vec<Id>)> {
    let (nos, ja_existiam) = resolvedor.concluir();
    let ids = crate::comandos::criar_grupos_planejados(&nos, existentes, ctx.organizacao, uow)?;
    Ok((
        GruposCriados {
            criados: u32::try_from(ids.len()).unwrap_or(u32::MAX),
            ja_existiam,
            primeiro: ids.first().copied(),
        },
        ids,
    ))
}

#[cfg(test)]
mod testes {
    use super::caminhos_do_texto;

    fn c(t: &str) -> Vec<String> {
        t.split('/').map(str::to_owned).collect()
    }

    #[test]
    fn o_recuo_define_o_nivel_com_qualquer_largura_e_ignora_marcadores() {
        let t = "BEBIDAS\n  Refrigerantes\n    Lata\n    Garrafa\n  Sucos\n- Padaria\n\t* Pães\n";
        assert_eq!(
            caminhos_do_texto(t),
            vec![
                c("BEBIDAS"),
                c("BEBIDAS/Refrigerantes"),
                c("BEBIDAS/Refrigerantes/Lata"),
                c("BEBIDAS/Refrigerantes/Garrafa"),
                c("BEBIDAS/Sucos"),
                c("Padaria"),
                c("Padaria/Pães"),
            ]
        );
    }

    #[test]
    fn linhas_sem_recuo_sao_irmas_e_linhas_vazias_somem() {
        assert_eq!(
            caminhos_do_texto("A\n\n  \nB\nC"),
            vec![c("A"), c("B"), c("C")]
        );
    }
}
