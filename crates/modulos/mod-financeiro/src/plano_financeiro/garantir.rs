//! Põe o plano financeiro numa empresa: dá o código às categorias que ela já tem e cria as que
//! faltam do modelo. Só acrescenta — nada é renomeado, religado ou desativado.

use cardeal_kernel::texto::chave_busca;
use cardeal_kernel::{Erro, Id, Resultado};
use cardeal_storage::UnidadeDeTrabalho;
use rusqlite::{params, Connection, OptionalExtension};

use super::arvore::{grupo_de, lugar_da_conta, proximo_codigo, CONTAS};
use crate::categoria::CategoriaFinanceira;
use crate::repositorio::{blob, especie_de, id_de, persist, RepositorioFinanceiro};
use crate::titulo::EspecieTitulo;

/// Os códigos já dados a categorias ativas da empresa.
pub(crate) fn codigos_em_uso(c: &Connection, empresa: Id) -> Resultado<Vec<String>> {
    let mut stmt = c
        .prepare(
            "SELECT codigo_plano FROM financeiro_categoria
             WHERE empresa = ?1 AND ativa = 1 AND codigo_plano IS NOT NULL",
        )
        .map_err(persist)?;
    let v = stmt
        .query_map([blob(empresa)], |r| r.get::<_, String>(0))
        .map_err(persist)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(persist)?;
    Ok(v)
}

struct Sem {
    id: Id,
    nome: String,
    especie: Option<EspecieTitulo>,
    razao: Option<String>,
}

fn sem_codigo(c: &Connection, empresa: Id) -> Resultado<Vec<Sem>> {
    let mut stmt = c
        .prepare(
            "SELECT c.id, c.nome, c.especie, r.codigo
             FROM financeiro_categoria c LEFT JOIN razao_conta r ON r.id = c.conta
             WHERE c.empresa = ?1 AND c.ativa = 1 AND c.codigo_plano IS NULL
             ORDER BY LENGTH(COALESCE(r.codigo, '')), r.codigo, c.nome",
        )
        .map_err(persist)?;
    let v = stmt
        .query_map([blob(empresa)], |r| {
            Ok(Sem {
                id: id_de(r.get::<_, Vec<u8>>(0)?),
                nome: r.get(1)?,
                especie: r.get::<_, Option<String>>(2)?.map(|e| especie_de(&e)),
                razao: r.get(3)?,
            })
        })
        .map_err(persist)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(persist)?;
    Ok(v)
}

/// O código que uma categoria já existente recebe: a conta do modelo de mesmo nome ou da mesma
/// conta contábil, se estiver livre; senão o próximo da agrupadora. `None` = não dá para saber
/// (fica em "Sem grupo", para a pessoa escolher).
fn codigo_para(sem: &Sem, em_uso: &[String]) -> Option<String> {
    let livre = |codigo: &str| !em_uso.iter().any(|u| u == codigo);
    let serve = |e: EspecieTitulo| sem.especie.is_none_or(|x| x == e);
    let chave = chave_busca(&sem.nome);
    if let Some(m) = CONTAS
        .iter()
        .find(|m| serve(m.especie) && chave_busca(m.nome) == chave)
    {
        if livre(m.codigo) {
            return Some(m.codigo.to_owned());
        }
    }
    let razao = sem.razao.as_deref()?;
    let entrou = sem.especie == Some(EspecieTitulo::Receber);
    let lugar = lugar_da_conta(razao, None, None, entrou)?;
    if let Some(m) = CONTAS.iter().find(|m| m.codigo == lugar) {
        return Some(if livre(m.codigo) {
            m.codigo.to_owned()
        } else {
            proximo_codigo(grupo_de(m.codigo), em_uso.iter().map(String::as_str))
        });
    }
    Some(proximo_codigo(lugar, em_uso.iter().map(String::as_str)))
}

fn conta_analitica(c: &Connection, empresa: Id, codigo: &str) -> Resultado<Option<Id>> {
    c.query_row(
        "SELECT id FROM razao_conta
         WHERE empresa = ?1 AND codigo = ?2 AND tipo = 'Analitica' AND ativa = 1",
        params![blob(empresa), codigo],
        |r| r.get::<_, Vec<u8>>(0),
    )
    .optional()
    .map(|o| o.map(id_de))
    .map_err(persist)
}

/// Dá o código às categorias ativas que ainda não têm e cria, ligadas à conta contábil, as do
/// modelo que faltam. Devolve `(criadas, classificadas)`. Idempotente.
///
/// Uma categoria do modelo que a empresa desativou não renasce.
pub(crate) fn garantir_categorias(
    uow: &mut UnidadeDeTrabalho,
    empresa: Id,
) -> Resultado<(u32, u32)> {
    let mut em_uso = codigos_em_uso(uow.conexao(), empresa)?;
    let mut classificadas = 0;
    for sem in sem_codigo(uow.conexao(), empresa)? {
        let Some(codigo) = codigo_para(&sem, &em_uso) else {
            continue;
        };
        uow.conexao()
            .execute(
                "UPDATE financeiro_categoria SET codigo_plano = ?2 WHERE id = ?1",
                params![blob(sem.id), codigo],
            )
            .map_err(persist)?;
        em_uso.push(codigo);
        classificadas += 1;
    }
    let mut criadas = 0;
    for m in CONTAS {
        let existe: bool = uow
            .conexao()
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM financeiro_categoria
                 WHERE empresa = ?1 AND codigo_plano = ?2)",
                params![blob(empresa), m.codigo],
                |r| r.get(0),
            )
            .map_err(persist)?;
        if existe {
            continue;
        }
        let Some(conta) = conta_analitica(uow.conexao(), empresa, m.razao)? else {
            continue;
        };
        let cat = CategoriaFinanceira::nova(empresa, m.nome, Some(m.especie))
            .map_err(|e| Erro::de_dominio(&e))?;
        RepositorioFinanceiro::novo(uow).inserir_categoria(&cat)?;
        uow.conexao()
            .execute(
                "UPDATE financeiro_categoria SET conta = ?2, codigo_plano = ?3 WHERE id = ?1",
                params![blob(cat.id), blob(conta), m.codigo],
            )
            .map_err(persist)?;
        criadas += 1;
    }
    Ok((criadas, classificadas))
}
