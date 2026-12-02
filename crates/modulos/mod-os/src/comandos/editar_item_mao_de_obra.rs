//! Corrige um serviço (mão de obra) já lançado na OS: descrição, valor e horas previstas —
//! pedido do usuário (2026-12-02): um serviço lançado errado não se editava, só se removia
//! (e nem isso durante a execução). O total da OS acompanha o novo valor.

use cardeal_kernel::{Dinheiro, Id, Quantidade};
#[cfg(feature = "sqlite")]
use cardeal_kernel::{Erro, Resultado};
use cardeal_modkit::Comando;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::Risco;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use crate::comandos::carregar_ordem;
#[cfg(feature = "sqlite")]
use crate::repositorio::RepositorioOs;

/// A correção de um item de mão de obra.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EditarItemMaoDeObra {
    /// A ordem de serviço.
    pub ordem_servico: Id,
    /// O item de mão de obra.
    pub item: Id,
    /// A descrição do serviço.
    pub descricao: String,
    /// O valor cobrado.
    pub valor: Dinheiro,
    /// Horas previstas (`None` = sem horas).
    pub horas: Option<Quantidade>,
}

impl Comando for EditarItemMaoDeObra {
    type Saida = ();
    const PERMISSAO: &'static str = "os.orcamento.montar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, _ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        // 1. Carregar.
        let mut os = carregar_ordem(uow, self.ordem_servico)?;
        let mut item = RepositorioOs::novo(uow)
            .buscar_item_mao_de_obra(self.item)?
            .filter(|i| i.ordem_servico == os.id)
            .ok_or_else(|| Erro::nao_encontrado("item de mão de obra"))?;

        // 2. Validar (domínio puro) e 3. calcular o novo total.
        let antes = item.valor;
        item.corrigir(self.descricao, self.valor, self.horas)
            .map_err(|e| Erro::de_dominio(&e))?;
        os.trocar_valor_de_item(antes, item.valor)
            .map_err(|e| Erro::de_dominio(&e))?;

        // 4. Persistir.
        let mut repo = RepositorioOs::novo(uow);
        repo.atualizar_item_mao_de_obra(&item)?;
        repo.atualizar_ordem(&os)?;
        Ok(())
    }
}
