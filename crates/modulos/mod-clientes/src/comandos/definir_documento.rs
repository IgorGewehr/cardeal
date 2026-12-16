//! Informa ou corrige o CPF, o CNPJ ou a inscrição estadual de uma pessoa já cadastrada — o
//! cadastro de balcão nasce só com nome e telefone, e a NF-e precisa do resto depois.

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

#[cfg(feature = "sqlite")]
use crate::cadastro::DocumentoPessoa;
use crate::cadastro::TipoDocumento;
#[cfg(feature = "sqlite")]
use crate::erros::ErroClientes;
#[cfg(feature = "sqlite")]
use crate::repositorio::RepositorioClientes;

/// Grava o documento de um tipo, no lugar do que houver. Número vazio apaga.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefinirDocumento {
    /// A pessoa.
    pub pessoa: Id,
    /// CPF, CNPJ ou IE.
    pub tipo: TipoDocumento,
    /// O número, com ou sem máscara. Na IE vale também `ISENTO`.
    pub numero: String,
}

impl Comando for DefinirDocumento {
    type Saida = ();
    const PERMISSAO: &'static str = "clientes.pessoa.editar";
    const RISCO: Risco = Risco::Baixo;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<()> {
        let pessoa = RepositorioClientes::novo(uow)
            .buscar_pessoa(self.pessoa)?
            .ok_or_else(|| Erro::nao_encontrado("pessoa"))?;
        if !pessoa.editavel() {
            return Err(Erro::de_dominio(&ErroClientes::PessoaAnonimizada));
        }
        let texto = self.numero.trim();
        let novo = if texto.is_empty() {
            None
        } else if self.tipo == TipoDocumento::Ie {
            let ie: String = texto
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .collect::<String>()
                .to_uppercase();
            let digitos = ie.chars().filter(char::is_ascii_digit).count();
            if ie != "ISENTO" && !(2..=14).contains(&digitos) {
                return Err(Erro::novo(
                    CodigoErro::VALOR_INVALIDO,
                    "Inscrição estadual: de 2 a 14 dígitos, ou ISENTO.",
                )
                .no_campo("ie"));
            }
            let mut d = DocumentoPessoa::novo(ctx.organizacao, pessoa.id, self.tipo, &ie)
                .map_err(|e| Erro::de_dominio(&e))?;
            d.numero = ie;
            Some(d)
        } else {
            Some(
                DocumentoPessoa::novo(ctx.organizacao, pessoa.id, self.tipo, texto)
                    .map_err(|e| Erro::de_dominio(&e))?,
            )
        };
        let repo = RepositorioClientes::novo(uow);
        // CPF e CNPJ identificam uma pessoa só; "ISENTO" e IEs de UFs diferentes, não.
        if let Some(d) = novo.as_ref().filter(|d| d.tipo != TipoDocumento::Ie) {
            if let Some(dono) = repo.buscar_documento(ctx.organizacao, d.tipo, &d.numero)? {
                if dono != pessoa.id {
                    return Err(Erro::de_dominio(&ErroClientes::DocumentoDuplicado));
                }
            }
        }
        let mut repo = RepositorioClientes::novo(uow);
        repo.apagar_documentos_do_tipo(pessoa.id, self.tipo)?;
        if let Some(d) = novo {
            repo.inserir_documento(&d)?;
        }
        Ok(())
    }
}
