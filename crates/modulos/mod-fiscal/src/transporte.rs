//! O transporte da NF-e de venda: quem paga o frete, a transportadora (do cadastro único, papel
//! Transportadora) e os volumes. Fica guardado por pedido (`fiscal_transporte`), para a nota
//! montada e a remontada no reenvio saírem iguais. A transportadora vem do cadastro na hora de
//! montar: CNPJ/CPF, IE e endereço corrigidos lá valem no reenvio.

use cardeal_fiscal::{ModalidadeFrete, Volume};
use cardeal_kernel::Id;
use cardeal_modkit::{Comando, Consulta, Risco};
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use cardeal_kernel::{CodigoErro, Erro, Resultado};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::Connection;

/// O transporte escolhido na tela (a transportadora é a pessoa do cadastro).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransporteDaNota {
    /// Quem paga o frete.
    pub modalidade: ModalidadeFrete,
    /// A transportadora (pessoa com o papel Transportadora).
    pub transportadora: Option<Id>,
    /// Os volumes.
    pub volumes: Vec<Volume>,
}

/// Define o transporte da NF-e de um pedido (antes de emitir, ou antes de reenviar a rejeitada).
/// Devolve o que ainda falta para a nota sair (vazio = pronto).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefinirTransporteDoPedido {
    /// O pedido.
    pub pedido: Id,
    /// O transporte.
    pub transporte: TransporteDaNota,
}

impl Comando for DefinirTransporteDoPedido {
    type Saida = Vec<String>;
    const PERMISSAO: &'static str = "fiscal.emitir";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Vec<String>> {
        let c = uow.conexao();
        let origem = crate::nfe_venda::ORIGEM_VENDAS;
        if let Some(d) =
            crate::sql_documento::documento_da_origem(c, ctx.empresa, origem, self.pedido)?
        {
            if d.estado != crate::EstadoDocumento::Rejeitada {
                return Err(Erro::novo(
                    CodigoErro::ESTADO_INVALIDO,
                    "a NF-e deste pedido já foi para a SEFAZ: o transporte não muda mais",
                ));
            }
        }
        sqlite::gravar(
            c,
            ctx.empresa,
            origem,
            self.pedido,
            &self.transporte,
            ctx.agora,
        )?;
        Ok(
            match sqlite::resolver(c, ctx.organizacao, &self.transporte)? {
                Ok(_) => Vec::new(),
                Err(p) => p,
            },
        )
    }
}

/// O transporte guardado da NF-e de um pedido (`None` = sem frete).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct TransporteDoPedido {
    /// O pedido.
    pub pedido: Id,
}

impl Consulta for TransporteDoPedido {
    type Saida = Option<TransporteDaNota>;
    const PERMISSAO: &'static str = "fiscal.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, c: &Connection) -> Resultado<Option<TransporteDaNota>> {
        sqlite::ler(c, ctx.empresa, crate::nfe_venda::ORIGEM_VENDAS, self.pedido)
    }
}

#[cfg(feature = "sqlite")]
pub(crate) mod sqlite {
    use super::TransporteDaNota;
    use cardeal_fiscal::{DocumentoTransportadora, Transportadora, Transporte};
    use cardeal_kernel::{Cnpj, CodigoErro, Cpf, Erro, Id, Instante, Resultado};
    use rusqlite::{params, Connection, OptionalExtension};

    fn falha(e: impl std::fmt::Display) -> Erro {
        Erro::novo(CodigoErro::FALHA_INTERNA, e.to_string())
    }

    /// Grava (ou troca) o transporte da origem.
    pub(crate) fn gravar(
        c: &Connection,
        empresa: Id,
        origem_modulo: &str,
        origem: Id,
        t: &TransporteDaNota,
        agora: Instante,
    ) -> Resultado<()> {
        let dados = postcard::to_stdvec(t).map_err(falha)?;
        c.execute(
            "INSERT INTO fiscal_transporte (empresa, origem_modulo, origem_id, dados, atualizado_em)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (empresa, origem_modulo, origem_id)
             DO UPDATE SET dados = excluded.dados, atualizado_em = excluded.atualizado_em",
            params![
                empresa.em_bytes().as_slice(),
                origem_modulo,
                origem.em_bytes().as_slice(),
                dados,
                agora.em_micros()
            ],
        )
        .map(|_| ())
        .map_err(falha)
    }

    /// O transporte guardado da origem.
    pub(crate) fn ler(
        c: &Connection,
        empresa: Id,
        origem_modulo: &str,
        origem: Id,
    ) -> Resultado<Option<TransporteDaNota>> {
        let dados: Option<Vec<u8>> = c
            .query_row(
                "SELECT dados FROM fiscal_transporte
                 WHERE empresa = ?1 AND origem_modulo = ?2 AND origem_id = ?3",
                params![
                    empresa.em_bytes().as_slice(),
                    origem_modulo,
                    origem.em_bytes().as_slice()
                ],
                |r| r.get(0),
            )
            .optional()
            .map_err(falha)?;
        dados
            .map(|d| postcard::from_bytes(&d).map_err(falha))
            .transpose()
    }

    /// O transporte como a nota leva: a transportadora lida do cadastro. `Err` com o que falta.
    pub(crate) fn resolver(
        c: &Connection,
        organizacao: Id,
        t: &TransporteDaNota,
    ) -> Resultado<Result<Transporte, Vec<String>>> {
        let mut problemas = Vec::new();
        let transportadora = match t
            .transportadora
            .filter(|_| t.modalidade.com_transportadora())
        {
            Some(id) => match transportadora(c, organizacao, id)? {
                Ok(tr) => Some(tr),
                Err(mut p) => {
                    problemas.append(&mut p);
                    None
                }
            },
            None => None,
        };
        let nota = Transporte {
            modalidade: t.modalidade,
            // Sem transportadora escolhida, `problemas()` avisa (se a modalidade pede uma).
            transportadora,
            volumes: t.volumes.clone(),
        };
        if problemas.is_empty() {
            problemas = nota.problemas();
        } else {
            // A transportadora já tem o seu problema; os outros (volumes) somam.
            problemas.extend(
                nota.problemas()
                    .into_iter()
                    .filter(|p| !p.starts_with("escolha a transportadora")),
            );
        }
        Ok(if problemas.is_empty() {
            Ok(nota)
        } else {
            Err(problemas)
        })
    }

    /// A transportadora do cadastro: o documento (CNPJ ou CPF), a IE, o endereço principal.
    fn transportadora(
        c: &Connection,
        organizacao: Id,
        id: Id,
    ) -> Resultado<Result<Transportadora, Vec<String>>> {
        let Some(pessoa) = mod_clientes::pessoa_por_id(c, organizacao, id)? else {
            return Ok(Err(vec![
                "a transportadora escolhida não existe mais".into()
            ]));
        };
        let nome = pessoa.nome.trim().to_string();
        let documentos = mod_clientes::documentos_da_pessoa(c, id)?;
        let documento = documentos.iter().find_map(|d| match d.tipo {
            mod_clientes::TipoDocumento::Cnpj => Cnpj::novo(&d.numero)
                .ok()
                .map(DocumentoTransportadora::Cnpj),
            mod_clientes::TipoDocumento::Cpf => {
                Cpf::novo(&d.numero).ok().map(DocumentoTransportadora::Cpf)
            }
            _ => None,
        });
        let inscricao_estadual = documentos
            .iter()
            .find(|d| d.tipo == mod_clientes::TipoDocumento::Ie)
            .map(|d| {
                d.numero
                    .chars()
                    .filter(char::is_ascii_digit)
                    .collect::<String>()
            })
            .filter(|ie| ie.len() >= 2);
        let enderecos = mod_clientes::enderecos_da_pessoa(c, id)?;
        let endereco = enderecos
            .iter()
            .find(|e| e.principal)
            .or_else(|| enderecos.first());
        let mut problemas = Vec::new();
        if documento.is_none() {
            problemas.push(format!(
                "a transportadora {nome} está sem CNPJ/CPF no cadastro (Clientes)"
            ));
        }
        if endereco.is_none() {
            problemas.push(format!(
                "a transportadora {nome} está sem endereço no cadastro (o município e a UF vão na nota)"
            ));
        }
        match (documento, endereco) {
            (Some(documento), Some(e)) if problemas.is_empty() => {
                let rua = [e.logradouro.trim(), e.numero.trim()]
                    .into_iter()
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(", ");
                let linha = if e.bairro.trim().is_empty() {
                    rua
                } else {
                    format!("{rua} - {}", e.bairro.trim())
                };
                Ok(Ok(Transportadora {
                    documento,
                    nome,
                    inscricao_estadual,
                    endereco: Some(linha).filter(|l| !l.is_empty()),
                    municipio: e.cidade.trim().to_string(),
                    uf: e.uf,
                }))
            }
            _ => Ok(Err(problemas)),
        }
    }
}
