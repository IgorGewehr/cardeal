//! Tira uma pessoa de um grupo (cliente, fornecedor, funcionário…). O cadastro e o histórico
//! ficam; o papel é só desativado, e marcar o grupo de novo o reativa.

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

use crate::pessoa::Papel;
#[cfg(feature = "sqlite")]
use crate::repositorio::RepositorioClientes;

/// Desativa um papel de uma pessoa. Idempotente.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RemoverPapel {
    /// A pessoa.
    pub pessoa: Id,
    /// O papel a tirar.
    pub papel: Papel,
}

impl Comando for RemoverPapel {
    type Saida = ();
    const PERMISSAO: &'static str = "clientes.papel.gerenciar";
    const RISCO: Risco = Risco::Medio;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        let mut pessoa = RepositorioClientes::novo(uow)
            .buscar_pessoa(self.pessoa)?
            .ok_or_else(|| Erro::nao_encontrado("pessoa"))?;
        if !pessoa.tem_papel(self.papel) {
            return Ok(());
        }
        // Sem nenhum grupo a pessoa não apareceria em lista nenhuma.
        if pessoa.papeis.iter().filter(|p| p.ativo).count() == 1 {
            return Err(Erro::novo(
                CodigoErro::VALOR_INVALIDO,
                "A pessoa precisa ficar em pelo menos um grupo. Para tirá-la de uso, use Excluir.",
            ));
        }
        pessoa
            .remover_papel(self.papel, false)
            .map_err(|e| Erro::de_dominio(&e))?;
        let desativado = pessoa
            .papeis
            .iter()
            .find(|p| p.papel == self.papel)
            .copied()
            .expect("tinha o papel");
        let mut repo = RepositorioClientes::novo(uow);
        repo.inserir_papel(pessoa.id, ctx.organizacao, &desativado)?;
        repo.atualizar_pessoa(&pessoa)
    }
}
