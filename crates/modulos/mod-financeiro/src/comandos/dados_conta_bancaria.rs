//! O tipo e os dados de uma conta do Disponível (`docs/modulos/financeiro.md`): conta corrente,
//! poupança, investimento ou caixa físico, e o banco, a agência e o número.
//!
//! Ficam ao lado da conta do Razão (`financeiro_conta_bancaria_dados`), não nela: o plano de
//! contas não sabe de agência. Conta sem linha ainda tem um tipo deduzido do papel (Caixa →
//! caixa físico, Aplicações → investimento, o resto → conta corrente).

use cardeal_kernel::Id;
#[cfg(feature = "sqlite")]
use cardeal_kernel::{Erro, Resultado};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::{Comando, Consulta, Risco};
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use crate::repositorio::{blob, id_de, persist};

/// O tipo de uma conta do Disponível.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TipoContaBancaria {
    /// Conta corrente.
    #[default]
    Corrente,
    /// Poupança.
    Poupanca,
    /// Aplicação, investimento.
    Investimento,
    /// Dinheiro em espécie (gaveta, cofre).
    CaixaFisico,
}

impl TipoContaBancaria {
    /// Todos, na ordem dos seletores.
    pub const TODOS: [Self; 4] = [
        Self::Corrente,
        Self::Poupanca,
        Self::Investimento,
        Self::CaixaFisico,
    ];

    /// Como aparece na tela.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::Corrente => "Conta corrente",
            Self::Poupanca => "Poupança",
            Self::Investimento => "Investimento",
            Self::CaixaFisico => "Caixa físico",
        }
    }

    #[cfg(feature = "sqlite")]
    const fn chave(self) -> &'static str {
        match self {
            Self::Corrente => "Corrente",
            Self::Poupanca => "Poupanca",
            Self::Investimento => "Investimento",
            Self::CaixaFisico => "CaixaFisico",
        }
    }

    #[cfg(feature = "sqlite")]
    fn da_chave(s: &str) -> Self {
        match s {
            "Poupanca" => Self::Poupanca,
            "Investimento" => Self::Investimento,
            "CaixaFisico" => Self::CaixaFisico,
            _ => Self::Corrente,
        }
    }

    /// O tipo de uma conta que ainda não teve os dados informados, pelo papel dela no plano.
    #[cfg(feature = "sqlite")]
    fn pelo_papel(papel: Option<&str>) -> Self {
        match papel {
            Some("Caixa") => Self::CaixaFisico,
            Some("Aplicacoes") => Self::Investimento,
            _ => Self::Corrente,
        }
    }
}

/// O tipo e os dados de uma conta do Disponível.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DadosContaBancaria {
    /// A conta do Razão.
    pub conta: Id,
    /// O tipo.
    pub tipo: TipoContaBancaria,
    /// O banco ("Nubank", "Banco do Brasil"); vazio no caixa físico.
    pub banco: String,
    /// A agência.
    pub agencia: String,
    /// O número da conta, com o dígito.
    pub numero: String,
}

/// Grava (ou troca) o tipo e os dados de uma conta do Disponível.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefinirDadosContaBancaria {
    /// Os dados; `conta` diz qual.
    pub dados: DadosContaBancaria,
}

impl Comando for DefinirDadosContaBancaria {
    type Saida = ();
    const PERMISSAO: &'static str = "financeiro.banco.editar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        let d = self.dados;
        let c = uow.conexao();
        // A conta tem de ser do Disponível (1.1.*) desta empresa.
        let ok: bool = c
            .query_row(
                "SELECT COUNT(*) FROM razao_conta
                  WHERE id = ?1 AND empresa = ?2 AND codigo LIKE '1.1.%' AND tipo = 'Analitica'",
                params![blob(d.conta), blob(ctx.empresa)],
                |r| r.get::<_, i64>(0),
            )
            .map_err(persist)?
            > 0;
        if !ok {
            return Err(Erro::nao_encontrado("conta de caixa ou banco"));
        }
        let limpo = |s: &str| s.trim().chars().take(80).collect::<String>();
        c.execute(
            "INSERT INTO financeiro_conta_bancaria_dados (empresa, conta, tipo, banco, agencia, numero)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (conta) DO UPDATE SET
                tipo = excluded.tipo, banco = excluded.banco,
                agencia = excluded.agencia, numero = excluded.numero",
            params![
                blob(ctx.empresa),
                blob(d.conta),
                d.tipo.chave(),
                limpo(&d.banco),
                limpo(&d.agencia),
                limpo(&d.numero),
            ],
        )
        .map_err(persist)?;
        Ok(())
    }
}

/// O tipo e os dados de cada conta do Disponível (analíticas, ativas), na ordem do código.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct DadosContasBancarias;

impl Consulta for DadosContasBancarias {
    type Saida = Vec<DadosContaBancaria>;
    const PERMISSAO: &'static str = "financeiro.banco.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, c: &Connection) -> Resultado<Self::Saida> {
        let mut stmt = c
            .prepare_cached(
                "SELECT rc.id, rc.papel_padrao, d.tipo, d.banco, d.agencia, d.numero
                   FROM razao_conta rc
                   LEFT JOIN financeiro_conta_bancaria_dados d ON d.conta = rc.id
                  WHERE rc.empresa = ?1 AND rc.tipo = 'Analitica' AND rc.ativa = 1
                    AND rc.codigo LIKE '1.1.%'
                  ORDER BY rc.codigo",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map([blob(ctx.empresa)], |r| {
                let papel: Option<String> = r.get(1)?;
                let tipo: Option<String> = r.get(2)?;
                Ok(DadosContaBancaria {
                    conta: id_de(r.get(0)?),
                    tipo: tipo.map_or_else(
                        || TipoContaBancaria::pelo_papel(papel.as_deref()),
                        |t| TipoContaBancaria::da_chave(&t),
                    ),
                    banco: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    agencia: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                    numero: r.get::<_, Option<String>>(5)?.unwrap_or_default(),
                })
            })
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }
}
