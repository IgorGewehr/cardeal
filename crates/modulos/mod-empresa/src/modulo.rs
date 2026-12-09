//! O `impl Modulo` — só amarração. Sem migração própria: as tabelas são do núcleo.

use cardeal_kernel::Resultado;
use cardeal_modkit::{Manifesto, Modulo, Registro};
use cardeal_storage::ConjuntoMigracoes;

use crate::comandos::{AtualizarDadosEmpresa, DefinirContatoEmpresa, DefinirLogoEmpresa};
use crate::consultas::{
    DadosDaEmpresa, IdentidadeDaEmpresa, PapeisDaEmpresa, TetosDeDesconto, UsuariosDaEmpresa,
};
use crate::fiscal::{DadosFiscaisDaEmpresa, DefinirDadosFiscaisEmpresa};
use crate::manifesto::MANIFESTO;
use crate::membros::{AdicionarUsuario, DefinirTetoDeDesconto, DesativarUsuario};

/// O módulo, para registrar no [`Despachante`](cardeal_modkit::Despachante).
pub struct ModuloEmpresa;

impl Modulo for ModuloEmpresa {
    fn manifesto(&self) -> &'static Manifesto {
        &MANIFESTO
    }

    fn migracoes(&self) -> ConjuntoMigracoes {
        ConjuntoMigracoes {
            modulo: "empresa",
            depende_de: &["nucleo"],
            migracoes: &[],
        }
    }

    fn registrar(&self, registro: &mut Registro) -> Resultado<()> {
        registro
            .comando::<AtualizarDadosEmpresa>("empresa.atualizar_dados.v1")
            .comando::<DefinirContatoEmpresa>("empresa.definir_contato.v1")
            .comando::<DefinirLogoEmpresa>("empresa.definir_logo.v1")
            .comando::<DefinirDadosFiscaisEmpresa>("empresa.definir_dados_fiscais.v1")
            .comando::<AdicionarUsuario>("empresa.adicionar_usuario.v1")
            .comando::<DesativarUsuario>("empresa.desativar_usuario.v1")
            .comando::<crate::CadastrarUsuario>("empresa.cadastrar_usuario.v1")
            .comando::<crate::DefinirPapelDoUsuario>("empresa.definir_papel_do_usuario.v1")
            .comando::<crate::RedefinirSenhaDoUsuario>("empresa.redefinir_senha_do_usuario.v1")
            .comando::<crate::ReativarUsuario>("empresa.reativar_usuario.v1")
            .comando::<DefinirTetoDeDesconto>("empresa.definir_teto_desconto.v1")
            .comando::<crate::CriarPapel>("empresa.criar_papel.v1")
            .comando::<crate::EditarPapel>("empresa.editar_papel.v1")
            .comando::<crate::ExcluirPapel>("empresa.excluir_papel.v1")
            .comando::<crate::DefinirTetoDoPapel>("empresa.definir_teto_do_papel.v1")
            .comando::<crate::AtribuirPapelPersonalizado>("empresa.atribuir_papel_personalizado.v1")
            .consulta::<crate::PapeisComPermissoes>("empresa.papeis_com_permissoes.v1")
            .consulta::<DadosDaEmpresa>("empresa.dados.v1")
            .consulta::<IdentidadeDaEmpresa>("empresa.identidade_visual.v1")
            .consulta::<DadosFiscaisDaEmpresa>("empresa.dados_fiscais.v1")
            .consulta::<UsuariosDaEmpresa>("empresa.usuarios.v1")
            .consulta::<PapeisDaEmpresa>("empresa.papeis.v1")
            .consulta::<TetosDeDesconto>("empresa.tetos_desconto.v1")
            .consulta::<crate::RegistroDeAcoes>("empresa.registro_acoes.v1");
        Ok(())
    }
}
