//! **Papéis personalizados**: além dos de fábrica, a empresa cria os seus ("Caixa da noite",
//! "Balcão sem desconto") escolhendo as permissões, e os atribui como qualquer outro.
//!
//! - Os de fábrica não mudam (acompanham a política do Lunno); o personalizado começa de um
//!   deles (as permissões e o teto de desconto) e é ajustado.
//! - **Sem escalada:** quem cria, edita ou atribui um papel só pode pôr nele o que a própria
//!   sessão tem — o Gerente não fabrica um papel com o que lhe falta.
//! - O papel do Administrador não é personalizável, e nenhum papel personalizado tem o nome de
//!   um de fábrica (o nome "Administrador" marca o dono da empresa).
//! - A permissão nova vale no próximo login de quem tem o papel.

use cardeal_auth::PapelDeFabrica;
use cardeal_kernel::{Id, Percentual};
use cardeal_modkit::{Comando, Consulta, Risco};
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use cardeal_kernel::Resultado;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::Connection;

/// Um papel da empresa, com as permissões, para a tela de papéis.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PapelDaEmpresa {
    /// O papel.
    pub id: Id,
    /// O nome.
    pub nome: String,
    /// A descrição.
    pub descricao: String,
    /// Criado pela empresa (editável); `false` para os de fábrica e o do Administrador.
    pub personalizado: bool,
    /// As chaves de permissão.
    pub permissoes: Vec<String>,
    /// Quantos usuários ativos têm o papel nesta empresa.
    pub usuarios: u32,
    /// O teto de desconto numa venda (`None` = sem teto; o papel sem teto gravado não dá
    /// desconto: 0%).
    pub teto: Option<Percentual>,
}

/// Os papéis da empresa com as permissões (de fábrica primeiro, depois os personalizados).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct PapeisComPermissoes;

impl Consulta for PapeisComPermissoes {
    type Saida = Vec<PapelDaEmpresa>;
    const PERMISSAO: &'static str = "empresa.usuarios.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, c: &Connection) -> Resultado<Self::Saida> {
        sqlite::listar(c, ctx)
    }
}

/// Cria um papel personalizado.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CriarPapel {
    /// O nome ("Caixa da noite").
    pub nome: String,
    /// Uma linha sobre para quem é.
    pub descricao: String,
    /// De qual papel de fábrica vem o teto de desconto.
    pub base: PapelDeFabrica,
    /// As permissões.
    pub permissoes: Vec<String>,
}

impl Comando for CriarPapel {
    type Saida = Id;
    const PERMISSAO: &'static str = "empresa.usuarios.gerenciar";
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Id> {
        sqlite::criar(&self, ctx, uow)
    }
}

/// Muda nome, descrição e permissões de um papel personalizado.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditarPapel {
    /// O papel.
    pub papel: Id,
    /// O nome.
    pub nome: String,
    /// A descrição.
    pub descricao: String,
    /// As permissões.
    pub permissoes: Vec<String>,
}

impl Comando for EditarPapel {
    type Saida = ();
    const PERMISSAO: &'static str = "empresa.usuarios.gerenciar";
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        sqlite::editar(&self, ctx, uow)
    }
}

/// Exclui um papel personalizado que ninguém usa.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ExcluirPapel {
    /// O papel.
    pub papel: Id,
}

impl Comando for ExcluirPapel {
    type Saida = ();
    const PERMISSAO: &'static str = "empresa.usuarios.gerenciar";
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        sqlite::excluir(self.papel, ctx, uow)
    }
}

/// O teto de desconto de um papel da empresa (o de fábrica vai por
/// [`crate::DefinirTetoDeDesconto`]). Ninguém dá a um papel mais desconto do que o próprio.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DefinirTetoDoPapel {
    /// O papel da empresa.
    pub papel: Id,
    /// De 0% a 100%; `None` = sem teto.
    pub teto: Option<Percentual>,
}

impl Comando for DefinirTetoDoPapel {
    type Saida = ();
    const PERMISSAO: &'static str = "empresa.usuarios.gerenciar";
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        sqlite::definir_teto(self, ctx, uow)
    }
}

/// Dá a um usuário um papel personalizado nesta empresa (os de fábrica vão por
/// [`crate::DefinirPapelDoUsuario`]).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct AtribuirPapelPersonalizado {
    /// O usuário.
    pub usuario: Id,
    /// O papel personalizado.
    pub papel: Id,
}

impl Comando for AtribuirPapelPersonalizado {
    type Saida = ();
    const PERMISSAO: &'static str = "empresa.usuarios.gerenciar";
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        sqlite::atribuir(self, ctx, uow)
    }
}

#[cfg(feature = "sqlite")]
mod sqlite {
    use std::collections::BTreeSet;

    use cardeal_auth::{
        Papel, PapelDeFabrica, RepositorioAuth, ValorLimite, CHAVE_DESCONTO_MAXIMO,
    };
    use cardeal_kernel::{CodigoErro, Erro, Id, Percentual, Resultado};
    use cardeal_modkit::Ctx;
    use cardeal_storage::UnidadeDeTrabalho;
    use rusqlite::{params, Connection, OptionalExtension};

    use super::{
        AtribuirPapelPersonalizado, CriarPapel, DefinirTetoDoPapel, EditarPapel, PapelDaEmpresa,
    };
    use crate::usuarios::sqlite::{
        e_administrador, exigir_administrador, outros_administradores, usuario, ADMINISTRADOR,
    };

    #[allow(clippy::needless_pass_by_value)] // usado como `map_err(falha)`
    fn falha(e: rusqlite::Error) -> Erro {
        Erro::novo(CodigoErro::FALHA_INTERNA, e.to_string())
    }

    fn id_de(b: Vec<u8>) -> Id {
        <[u8; 16]>::try_from(b).map_or(Id::NULO, Id::de_bytes)
    }

    pub(super) fn listar(c: &Connection, ctx: &Ctx) -> Resultado<Vec<PapelDaEmpresa>> {
        let e = ctx.empresa.em_bytes();
        let mut stmt = c
            .prepare_cached(
                "SELECT p.id, p.nome, COALESCE(p.descricao, ''), p.sistema,
                        (SELECT COUNT(DISTINCT up.usuario) FROM nucleo_usuario_papel up
                           JOIN nucleo_usuario u ON u.id = up.usuario
                          WHERE up.papel = p.id AND u.ativo = 1
                            AND (up.empresa = ?1 OR up.empresa IS NULL))
                 FROM nucleo_papel p
                 WHERE p.empresa = ?1 OR p.empresa IS NULL
                 ORDER BY p.sistema DESC, p.nome = ?2 DESC, p.nome",
            )
            .map_err(falha)?;
        let papeis = stmt
            .query_map(params![e.as_slice(), ADMINISTRADOR], |r| {
                let nome: String = r.get(1)?;
                let sistema = r.get::<_, i64>(3)? != 0;
                Ok(PapelDaEmpresa {
                    id: id_de(r.get(0)?),
                    personalizado: !sistema && !e_nome_de_fabrica(&nome),
                    nome,
                    descricao: r.get(2)?,
                    permissoes: Vec::new(),
                    usuarios: u32::try_from(r.get::<_, i64>(4)?).unwrap_or(0),
                    teto: Some(Percentual::ZERO),
                })
            })
            .map_err(falha)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(falha)?;
        let mut perm = c
            .prepare_cached(
                "SELECT permissao FROM nucleo_papel_permissao WHERE papel = ?1 ORDER BY permissao",
            )
            .map_err(falha)?;
        let gravados: Vec<PapelDaEmpresa> = papeis
            .into_iter()
            .map(|mut p| {
                p.permissoes = perm
                    .query_map([p.id.em_bytes().as_slice()], |r| r.get(0))
                    .map_err(falha)?
                    .collect::<rusqlite::Result<_>>()
                    .map_err(falha)?;
                let papel = cardeal_auth::consultas::papel_por_id(c, p.id)
                    .map_err(|e| Erro::novo(CodigoErro::FALHA_INTERNA, e.to_string()))?;
                p.teto = teto_de(papel.and_then(|p| p.limites.get(CHAVE_DESCONTO_MAXIMO).copied()));
                Ok(p)
            })
            .collect::<Resultado<_>>()?;
        // Os de fábrica na ordem deles — o que a empresa ainda não usou entra com as permissões
        // que ganharia —, depois os da empresa por nome.
        let mut lista: Vec<PapelDaEmpresa> = PapelDeFabrica::TODOS
            .into_iter()
            .map(|f| {
                gravados
                    .iter()
                    .find(|p| !p.personalizado && p.nome == f.nome())
                    .cloned()
                    .unwrap_or_else(|| {
                        let p = f.materializar(ctx.conjunto().permissoes.iter().copied());
                        PapelDaEmpresa {
                            id: Id::NULO,
                            nome: p.nome,
                            descricao: p.descricao,
                            personalizado: false,
                            teto: teto_de(p.limites.get(CHAVE_DESCONTO_MAXIMO).copied()),
                            permissoes: p.permissoes.into_iter().collect(),
                            usuarios: 0,
                        }
                    })
            })
            .collect();
        lista.extend(gravados.into_iter().filter(|p| p.personalizado));
        Ok(lista)
    }

    /// O teto como a tela mostra: sem limite gravado, o papel não dá desconto (0%).
    fn teto_de(limite: Option<ValorLimite>) -> Option<Percentual> {
        match limite {
            Some(ValorLimite::Ilimitado) => None,
            Some(ValorLimite::Percentual(p)) => Some(p),
            _ => Some(Percentual::ZERO),
        }
    }

    pub(super) fn definir_teto(
        cmd: DefinirTetoDoPapel,
        ctx: &Ctx,
        uow: &mut UnidadeDeTrabalho,
    ) -> Resultado<()> {
        let papel = personalizado(uow, ctx, cmd.papel)?;
        let valor = match cmd.teto {
            None => ValorLimite::Ilimitado,
            Some(p) if p.e_fracao_valida() => ValorLimite::Percentual(p),
            Some(_) => {
                return Err(Erro::novo(
                    CodigoErro::FORA_DA_FAIXA,
                    "o teto de desconto vai de 0% a 100%",
                )
                .no_campo("teto"))
            }
        };
        // Sem escalada: não passa do teto de quem grava.
        let acima = match (ctx.limite(CHAVE_DESCONTO_MAXIMO), cmd.teto) {
            (Some(ValorLimite::Ilimitado), _) => false,
            (Some(ValorLimite::Percentual(meu)), Some(t)) => t > meu,
            _ => true,
        };
        if acima {
            return Err(Erro::novo(
                CodigoErro::SEM_PERMISSAO,
                "você não pode dar a um papel mais desconto do que o seu",
            ));
        }
        RepositorioAuth::novo(uow)
            .definir_limite(papel.id, CHAVE_DESCONTO_MAXIMO, valor)
            .map_err(|e| Erro::de_dominio(&e))
    }

    fn e_nome_de_fabrica(nome: &str) -> bool {
        PapelDeFabrica::TODOS
            .iter()
            .any(|f| f.nome().eq_ignore_ascii_case(nome.trim()))
    }

    /// Confere nome e permissões: o nome não é de fábrica nem repetido; cada permissão existe
    /// nos módulos ativos e a sessão que grava a tem.
    fn conferir(
        c: &Connection,
        ctx: &Ctx,
        nome: &str,
        permissoes: &[String],
        exceto: Option<Id>,
    ) -> Resultado<BTreeSet<String>> {
        let nome = nome.trim();
        if nome.chars().count() < 2 || nome.chars().count() > 40 {
            return Err(Erro::novo(
                CodigoErro::ENTRADA_INVALIDA,
                "o nome do papel tem de 2 a 40 caracteres",
            )
            .no_campo("nome"));
        }
        if e_nome_de_fabrica(nome) {
            return Err(Erro::novo(
                CodigoErro::ENTRADA_INVALIDA,
                format!("\"{nome}\" é um papel de fábrica: escolha outro nome"),
            )
            .no_campo("nome"));
        }
        let repetido: Option<Vec<u8>> = c
            .query_row(
                "SELECT id FROM nucleo_papel
                 WHERE empresa = ?1 AND lower(nome) = lower(?2) AND id IS NOT ?3",
                params![
                    ctx.empresa.em_bytes().as_slice(),
                    nome,
                    exceto.map(|i| i.em_bytes().to_vec())
                ],
                |r| r.get(0),
            )
            .optional()
            .map_err(falha)?;
        if repetido.is_some() {
            return Err(Erro::novo(
                CodigoErro::ENTRADA_INVALIDA,
                format!("já existe um papel \"{nome}\""),
            )
            .no_campo("nome"));
        }
        let mut escolhidas = BTreeSet::new();
        for p in permissoes {
            if !ctx.conjunto().permissoes.contains(p.as_str()) {
                return Err(Erro::novo(
                    CodigoErro::ENTRADA_INVALIDA,
                    format!("a permissão {p} não existe nos módulos desta empresa"),
                ));
            }
            if !ctx.concede(p) {
                return Err(Erro::novo(
                    CodigoErro::SEM_PERMISSAO,
                    format!("você não pode dar uma permissão que não tem ({p})"),
                ));
            }
            escolhidas.insert(p.clone());
        }
        if escolhidas.is_empty() {
            return Err(Erro::novo(
                CodigoErro::ENTRADA_INVALIDA,
                "escolha ao menos uma permissão",
            ));
        }
        Ok(escolhidas)
    }

    /// O papel personalizado desta empresa (recusa os de fábrica e o do Administrador).
    fn personalizado(uow: &mut UnidadeDeTrabalho, ctx: &Ctx, id: Id) -> Resultado<Papel> {
        let p = RepositorioAuth::novo(uow)
            .papel_por_id(id)
            .map_err(|e| Erro::de_dominio(&e))?
            .filter(|p| p.empresa == Some(ctx.empresa))
            .ok_or_else(|| Erro::novo(CodigoErro::NAO_ENCONTRADO, "papel não encontrado"))?;
        if p.sistema || e_nome_de_fabrica(&p.nome) {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "os papéis de fábrica não mudam: crie um papel a partir dele",
            ));
        }
        Ok(p)
    }

    pub(super) fn criar(cmd: &CriarPapel, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Id> {
        if cmd.base == PapelDeFabrica::Administrador {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "o papel do Administrador não serve de base",
            ));
        }
        let permissoes = conferir(uow.conexao(), ctx, &cmd.nome, &cmd.permissoes, None)?;
        let mut papel = Papel::novo(ctx.empresa, cmd.nome.trim());
        cmd.descricao.trim().clone_into(&mut papel.descricao);
        papel.permissoes = permissoes;
        papel.limites = cmd.base.limites_padrao();
        RepositorioAuth::novo(uow)
            .inserir_papel(&papel)
            .map_err(|e| Erro::de_dominio(&e))?;
        Ok(papel.id)
    }

    pub(super) fn editar(
        cmd: &EditarPapel,
        ctx: &Ctx,
        uow: &mut UnidadeDeTrabalho,
    ) -> Resultado<()> {
        let mut papel = personalizado(uow, ctx, cmd.papel)?;
        // Quem não tem uma permissão que o papel já tinha não a tira (nem a vê sumir sem querer).
        let faltam: Vec<&String> = papel
            .permissoes
            .iter()
            .filter(|p| !ctx.concede(p))
            .collect();
        if !faltam.is_empty() {
            return Err(Erro::novo(
                CodigoErro::SEM_PERMISSAO,
                "este papel tem permissões que você não tem: só quem tem todas o edita",
            ));
        }
        papel.permissoes = conferir(
            uow.conexao(),
            ctx,
            &cmd.nome,
            &cmd.permissoes,
            Some(cmd.papel),
        )?;
        cmd.nome.trim().clone_into(&mut papel.nome);
        cmd.descricao.trim().clone_into(&mut papel.descricao);
        papel.versao = papel.versao.proxima();
        RepositorioAuth::novo(uow)
            .atualizar_papel(&papel)
            .map_err(|e| Erro::de_dominio(&e))
    }

    pub(super) fn excluir(id: Id, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        let _ = personalizado(uow, ctx, id)?;
        let c = uow.conexao();
        let em_uso: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM nucleo_usuario_papel WHERE papel = ?1",
                [id.em_bytes().as_slice()],
                |r| r.get(0),
            )
            .map_err(falha)?;
        if em_uso > 0 {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "há usuários com este papel: troque o papel deles antes de excluir",
            ));
        }
        for sql in [
            "DELETE FROM nucleo_papel_permissao WHERE papel = ?1",
            "DELETE FROM nucleo_papel_limite WHERE papel = ?1",
            "DELETE FROM nucleo_papel WHERE id = ?1",
        ] {
            c.execute(sql, [id.em_bytes().as_slice()]).map_err(falha)?;
        }
        Ok(())
    }

    pub(super) fn atribuir(
        cmd: AtribuirPapelPersonalizado,
        ctx: &Ctx,
        uow: &mut UnidadeDeTrabalho,
    ) -> Resultado<()> {
        if cmd.usuario == ctx.usuario {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "você não pode trocar o próprio papel",
            ));
        }
        let _ = usuario(uow, cmd.usuario)?;
        let papel = personalizado(uow, ctx, cmd.papel)?;
        if papel.permissoes.iter().any(|p| !ctx.concede(p)) {
            return Err(Erro::novo(
                CodigoErro::SEM_PERMISSAO,
                "este papel tem permissões que você não tem",
            ));
        }
        if e_administrador(uow, cmd.usuario, ctx.empresa)? {
            exigir_administrador(ctx, uow, "Tirar o papel de Administrador")?;
            if outros_administradores(uow, ctx.empresa, cmd.usuario)? == 0 {
                return Err(Erro::novo(
                    CodigoErro::REGRA_VIOLADA,
                    "a empresa ficaria sem administrador",
                ));
            }
        }
        uow.conexao()
            .execute(
                "DELETE FROM nucleo_usuario_papel WHERE usuario = ?1 AND empresa = ?2",
                params![
                    cmd.usuario.em_bytes().as_slice(),
                    ctx.empresa.em_bytes().as_slice()
                ],
            )
            .map_err(falha)?;
        RepositorioAuth::novo(uow)
            .atribuir_papel(cmd.usuario, papel.id, ctx.empresa)
            .map_err(|e| Erro::de_dominio(&e))
    }
}
