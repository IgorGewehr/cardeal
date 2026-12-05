//! As consultas de clientes: leitura autorizada sobre `clientes_pessoa`/`clientes_papel`/
//! `clientes_documento`/`clientes_limite_credito` — `docs/modulos/clientes.md` §10 (a ficha
//! de pessoa e a busca por papel, para o seletor de cliente/fornecedor de OS/compras/vendas).

use cardeal_kernel::Id;
#[cfg(feature = "sqlite")]
use cardeal_kernel::{Instante, Resultado};
use cardeal_modkit::Consulta;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
#[cfg(feature = "sqlite")]
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
#[cfg(feature = "sqlite")]
use smallvec::SmallVec;

use crate::cadastro::{Contato, DocumentoPessoa, Endereco};
use crate::credito::LimiteCredito;
#[cfg(feature = "sqlite")]
use crate::pessoa::PapelPessoa;
use crate::pessoa::{Papel, Pessoa};
#[cfg(feature = "sqlite")]
use crate::repositorio::{
    blob, contato_de_linha, data_de, documento_de_linha, endereco_de_linha, estado_pessoa_de,
    id_de, limite_credito_de_linha, papel_de, papel_txt, persist, tipo_pessoa_de,
};

/// Busca uma pessoa (com seus papéis) pelo id. `Ok(None)` = não existe.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn pessoa_por_id(conexao: &Connection, organizacao: Id, id: Id) -> Resultado<Option<Pessoa>> {
    let cabecalho = conexao
        .query_row(
            "SELECT id, empresa, tipo, nome, nome_fantasia, data_nascimento_abertura,
                    estado, anonimizado_em, observacao, versao, criado_em
             FROM clientes_pessoa WHERE id = ?1 AND empresa = ?2",
            [blob(id), blob(organizacao)],
            |r| {
                Ok((
                    r.get::<_, Vec<u8>>(0)?,
                    r.get::<_, Vec<u8>>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, Option<String>>(4)?,
                    r.get::<_, Option<i64>>(5)?,
                    r.get::<_, String>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                    r.get::<_, Option<String>>(8)?,
                    r.get::<_, i64>(9)?,
                    r.get::<_, i64>(10)?,
                ))
            },
        )
        .optional()
        .map_err(persist)?;

    let Some(c) = cabecalho else {
        return Ok(None);
    };
    let papeis = papeis_da_pessoa(conexao, id)?;

    Ok(Some(Pessoa {
        id: id_de(c.0),
        empresa: id_de(c.1),
        tipo: tipo_pessoa_de(&c.2),
        nome: c.3,
        nome_fantasia: c.4,
        data_nascimento_abertura: c.5.map(data_de),
        estado: estado_pessoa_de(&c.6),
        anonimizado_em: c.7.map(Instante::de_micros),
        observacao: c.8,
        papeis,
        versao: cardeal_kernel::Versao::nova(u64::try_from(c.9).unwrap_or(1)),
        criado_em: Instante::de_micros(c.10),
    }))
}

/// Os papéis de uma pessoa.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn papeis_da_pessoa(conexao: &Connection, pessoa: Id) -> Resultado<SmallVec<[PapelPessoa; 2]>> {
    let mut stmt = conexao
        .prepare(
            "SELECT papel, ativo_desde, ativo FROM clientes_papel WHERE pessoa = ?1 ORDER BY rowid",
        )
        .map_err(persist)?;
    let linhas = stmt
        .query_map([blob(pessoa)], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })
        .map_err(persist)?;
    let mut papeis = SmallVec::new();
    for linha in linhas {
        let (papel, ativo_desde, ativo) = linha.map_err(persist)?;
        papeis.push(PapelPessoa {
            papel: papel_de(&papel),
            ativo_desde: data_de(ativo_desde),
            ativo: ativo != 0,
        });
    }
    Ok(papeis)
}

/// Os documentos de uma pessoa.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn documentos_da_pessoa(conexao: &Connection, pessoa: Id) -> Resultado<Vec<DocumentoPessoa>> {
    let mut stmt = conexao
        .prepare("SELECT id, empresa, pessoa, tipo, numero, orgao_emissor, validado_sefaz_em FROM clientes_documento WHERE pessoa = ?1 ORDER BY rowid")
        .map_err(persist)?;
    let linhas = stmt
        .query_map([blob(pessoa)], documento_de_linha)
        .map_err(persist)?;
    linhas
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(persist)
}

/// O limite de crédito de uma pessoa, se já definido.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn limite_credito_da_pessoa(
    conexao: &Connection,
    pessoa: Id,
) -> Resultado<Option<LimiteCredito>> {
    conexao
        .query_row(
            "SELECT id, pessoa, limite, situacao, motivo_bloqueio, bloqueado_em, liberado_por, revisado_em, versao
             FROM clientes_limite_credito WHERE pessoa = ?1",
            [blob(pessoa)],
            limite_credito_de_linha,
        )
        .optional()
        .map_err(persist)
}

/// Os contatos de uma pessoa.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn contatos_da_pessoa(conexao: &Connection, pessoa: Id) -> Resultado<Vec<Contato>> {
    let mut stmt = conexao
        .prepare(
            "SELECT id, pessoa, tipo, valor, principal FROM clientes_contato
             WHERE pessoa = ?1 ORDER BY principal DESC, rowid",
        )
        .map_err(persist)?;
    let linhas = stmt
        .query_map([blob(pessoa)], contato_de_linha)
        .map_err(persist)?;
    linhas
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(persist)
}

/// Os endereços de uma pessoa.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn enderecos_da_pessoa(conexao: &Connection, pessoa: Id) -> Resultado<Vec<Endereco>> {
    let mut stmt = conexao
        .prepare(
            "SELECT id, pessoa, tipo, logradouro, numero, complemento, bairro, cidade, uf, cep, principal
             FROM clientes_endereco WHERE pessoa = ?1 ORDER BY principal DESC, rowid",
        )
        .map_err(persist)?;
    let linhas = stmt
        .query_map([blob(pessoa)], endereco_de_linha)
        .map_err(persist)?;
    linhas
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(persist)
}

/// O que a ficha de pessoa mostra de uma vez: a pessoa (com papéis), os documentos, os
/// contatos, os endereços e o limite de crédito, se houver.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PessoaDetalhada {
    /// A pessoa.
    pub pessoa: Pessoa,
    /// Os documentos cadastrados.
    pub documentos: Vec<DocumentoPessoa>,
    /// Os contatos cadastrados (telefone, celular, e-mail, `WhatsApp`).
    pub contatos: Vec<Contato>,
    /// Os endereços cadastrados.
    pub enderecos: Vec<Endereco>,
    /// O limite de crédito, quando já definido (normalmente só para o papel `Cliente`).
    pub limite_credito: Option<LimiteCredito>,
}

/// Busca a ficha completa de uma pessoa pelo id.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetalhePessoa {
    /// A pessoa.
    pub pessoa: Id,
}

impl Consulta for DetalhePessoa {
    type Saida = Option<PessoaDetalhada>;
    const PERMISSAO: &'static str = "clientes.pessoa.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let Some(pessoa) = pessoa_por_id(conexao, ctx.organizacao, self.pessoa)? else {
            return Ok(None);
        };
        let documentos = documentos_da_pessoa(conexao, self.pessoa)?;
        let contatos = contatos_da_pessoa(conexao, self.pessoa)?;
        let enderecos = enderecos_da_pessoa(conexao, self.pessoa)?;
        let limite_credito = limite_credito_da_pessoa(conexao, self.pessoa)?;
        Ok(Some(PessoaDetalhada {
            pessoa,
            documentos,
            contatos,
            enderecos,
            limite_credito,
        }))
    }
}

/// Uma pessoa na lista/busca — o suficiente para um seletor ou uma grade.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ItemPessoa {
    /// A pessoa.
    pub pessoa: Id,
    /// O nome (civil ou razão social).
    pub nome: String,
    /// O documento principal, se houver mais de um; senão o único cadastrado.
    pub documento: Option<String>,
    /// O telefone/`WhatsApp` de contato: o principal entre `Whatsapp`/`Celular`/`Telefone`,
    /// senão o primeiro desses cadastrado — mesmo critério de `Form::de_detalhe` na tela.
    pub telefone: Option<String>,
}

/// Lista pessoas ativas com um papel específico, por nome — opcionalmente filtradas por um
/// termo de busca (nome, documento ou telefone, `LIKE`; o telefone casa pelos dígitos,
/// então "98888 7777" acha "(31) 98888-7777"). É o que sustenta tanto a tela de Clientes
/// quanto qualquer seletor de cliente/fornecedor em OS, compras e vendas — uma única
/// consulta reaproveitada por todos.
///
/// Com termo, devolve até 200 (é uma busca). Sem termo é o **catálogo** que as telas de OS e
/// Financeiro carregam para dar nome a cada registro — antes também parava em 200, e do
/// cliente 201 em diante o nome sumia da lista de OS e a busca por nome não achava.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PessoasPorPapel {
    /// O papel a filtrar (`Cliente`, `Fornecedor`, ...).
    pub papel: Papel,
    /// Um termo opcional — casa por nome ou documento.
    pub busca: Option<String>,
}

impl Consulta for PessoasPorPapel {
    type Saida = Vec<ItemPessoa>;
    const PERMISSAO: &'static str = "clientes.pessoa.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let bruto = self
            .busca
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty());
        let termo = bruto.map(|t| format!("%{t}%"));
        let digitos = bruto
            .map(cardeal_kernel::texto::somente_digitos)
            .filter(|d| d.len() >= 4)
            .map(|d| format!("%{d}%"));
        let limite: i64 = if termo.is_some() { 200 } else { 50_000 };
        let mut stmt = conexao
            .prepare(
                "SELECT p.id, p.nome,
                        (SELECT d.numero FROM clientes_documento d WHERE d.pessoa = p.id ORDER BY d.rowid LIMIT 1),
                        (SELECT c.valor FROM clientes_contato c
                          WHERE c.pessoa = p.id AND c.tipo IN ('Whatsapp', 'Celular', 'Telefone')
                          ORDER BY c.principal DESC, c.rowid LIMIT 1)
                 FROM clientes_pessoa p
                 JOIN clientes_papel cp ON cp.pessoa = p.id
                 WHERE p.empresa = ?1 AND cp.papel = ?2 AND cp.ativo = 1 AND p.estado = 'Ativa'
                   AND (?3 IS NULL OR p.nome LIKE ?3 OR EXISTS (
                        SELECT 1 FROM clientes_documento d WHERE d.pessoa = p.id AND d.numero LIKE ?3)
                        OR (?4 IS NOT NULL AND EXISTS (
                        SELECT 1 FROM clientes_contato c WHERE c.pessoa = p.id AND c.valor LIKE ?4)))
                 ORDER BY p.nome ASC
                 LIMIT ?5",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map(
                params![
                    blob(ctx.organizacao),
                    papel_txt(self.papel),
                    termo,
                    digitos,
                    limite
                ],
                |r| {
                    Ok(ItemPessoa {
                        pessoa: id_de(r.get::<_, Vec<u8>>(0)?),
                        nome: r.get(1)?,
                        documento: r.get(2)?,
                        telefone: r.get(3)?,
                    })
                },
            )
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }
}

/// Quem já está no cadastro, por CPF/CNPJ e por nome — o que as importações por planilha
/// (esta e a de contas em aberto do financeiro) usam para não duplicar e para achar a pessoa.
/// Pessoa anonimizada fica de fora (o nome dela não é mais o nome dela).
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn indice_de_pessoas(
    conexao: &Connection,
    organizacao: Id,
) -> Resultado<crate::importacao::IndicePessoas> {
    let mut indice = crate::importacao::IndicePessoas::default();
    let mut stmt = conexao
        .prepare(
            "SELECT id, nome FROM clientes_pessoa WHERE empresa = ?1 AND estado <> 'Anonimizada'",
        )
        .map_err(persist)?;
    let linhas = stmt
        .query_map([blob(organizacao)], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(persist)?;
    for linha in linhas {
        let (id, nome) = linha.map_err(persist)?;
        indice
            .por_nome
            .entry(cardeal_kernel::texto::chave_busca(&nome))
            .or_default()
            .push(id_de(id));
    }
    let mut stmt = conexao
        .prepare(
            "SELECT numero, pessoa FROM clientes_documento
             WHERE empresa = ?1 AND tipo IN ('Cpf', 'Cnpj')",
        )
        .map_err(persist)?;
    let linhas = stmt
        .query_map([blob(organizacao)], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
        })
        .map_err(persist)?;
    for linha in linhas {
        let (numero, pessoa) = linha.map_err(persist)?;
        indice.por_documento.insert(numero, id_de(pessoa));
    }
    Ok(indice)
}

/// A prévia da importação de clientes por planilha: o que seria criado, quem já existe e os
/// erros por linha — sem gravar nada.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviaDaImportacaoDePessoas {
    /// O conteúdo do CSV.
    pub texto: String,
}

impl Consulta for PreviaDaImportacaoDePessoas {
    type Saida = crate::importacao::PreviaImportacaoClientes;
    const PERMISSAO: &'static str = "clientes.pessoa.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        let existentes = indice_de_pessoas(conexao, ctx.organizacao)?;
        Ok(crate::importacao::planejar(&self.texto, &existentes).previa())
    }
}
