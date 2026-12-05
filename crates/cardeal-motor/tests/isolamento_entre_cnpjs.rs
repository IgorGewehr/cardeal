//! Dois CNPJs na mesma base (ADR-0017): o que é de um CNPJ (a OS, o título, o pedido...) não
//! se lê nem se altera a partir do outro, mesmo com o id em mãos — o caso de uma tela que
//! guardou o id antes da troca de CNPJ. Os cadastros do grupo (clientes) valem nos dois.

use cardeal_kernel::{CodigoErro, Id};
use cardeal_modkit::{Modulo, PedidoAtivacao};
use cardeal_motor::{MotorLocal, SessaoLocal};
use mod_clientes::{CriarPessoa, Papel, PessoaCadastrada, TipoPessoa};
use mod_os::{
    AbrirOrdemServico, BuscarDetalheOrdem, CancelarOrdemServico, DetalheOrdem, FichaEntrada,
    OrdemServicoAberta, OrdemServicoCancelada,
};

const SENHA: &str = "senha-forte-123";

fn modulos() -> Vec<&'static dyn Modulo> {
    vec![
        &mod_empresa::ModuloEmpresa,
        &mod_financeiro::ModuloFinanceiro,
        &mod_clientes::ModuloClientes,
        &mod_estoque::ModuloEstoque,
        &mod_os::ModuloOs,
    ]
}

fn abrir(arquivo: &std::path::Path) -> MotorLocal {
    let mut pedido = PedidoAtivacao::nova();
    for m in modulos() {
        let manifesto = m.manifesto();
        let id = manifesto.id.como_str();
        pedido = pedido.com_modulo(id);
        for sub in manifesto.submodulos {
            pedido = pedido.com_submodulo(id, sub.id);
        }
    }
    MotorLocal::abrir(arquivo, &modulos(), &pedido).unwrap()
}

fn abrir_os(motor: &MotorLocal, s: &SessaoLocal, cliente: Id) -> Id {
    let aberta: OrdemServicoAberta = motor
        .executar(
            s,
            "os.abrir_ordem_servico.v1",
            &AbrirOrdemServico {
                cliente,
                equipamento: "Celular".into(),
                defeito_relatado: "Não liga".into(),
                tecnico_responsavel: s.usuario(),
                garantia_dias: 90,
                ficha: FichaEntrada::default(),
            },
        )
        .unwrap();
    aberta.ordem_servico
}

fn detalhe(motor: &MotorLocal, s: &SessaoLocal, os: Id) -> Option<DetalheOrdem> {
    motor
        .consultar(
            s,
            "os.buscar_detalhe_ordem.v1",
            &BuscarDetalheOrdem { ordem_servico: os },
        )
        .unwrap()
}

#[test]
fn a_os_de_um_cnpj_nao_se_le_nem_se_altera_pelo_outro() {
    let arquivo = tempfile::NamedTempFile::new().unwrap();
    let motor = abrir(arquivo.path());
    motor
        .configurar_inicial("Matriz Ltda", "11.222.333/0001-81", "dono", "Dono", SENHA)
        .unwrap();
    let na_matriz = motor.autenticar("dono", SENHA).unwrap();
    let filial = motor
        .adicionar_empresa(&na_matriz, "Filial Centro Ltda", "11.222.333/0002-62")
        .unwrap();
    let na_filial = motor.autenticar_em(filial, "dono", SENHA).unwrap();

    // O cliente é do grupo: cadastrado na filial, a matriz abre OS para ele.
    let cliente: PessoaCadastrada = motor
        .executar(
            &na_filial,
            "clientes.criar_pessoa.v1",
            &CriarPessoa {
                tipo: TipoPessoa::Fisica,
                nome: "Cliente do Grupo".into(),
                nome_fantasia: None,
                papel_inicial: Papel::Cliente,
                documento_tipo: None,
                documento_numero: None,
                data_nascimento: None,
                endereco: None,
                contato: None,
            },
        )
        .unwrap();
    let os = abrir_os(&motor, &na_matriz, cliente.pessoa);

    assert!(detalhe(&motor, &na_matriz, os).is_some());
    assert!(
        detalhe(&motor, &na_filial, os).is_none(),
        "a filial não vê a OS da matriz"
    );

    let erro = motor
        .executar::<CancelarOrdemServico>(
            &na_filial,
            "os.cancelar_ordem_servico.v1",
            &CancelarOrdemServico { ordem_servico: os },
        )
        .unwrap_err();
    assert_eq!(erro.codigo, CodigoErro::NAO_ENCONTRADO);

    // Na matriz, a mesma OS segue intacta e cancelável.
    let _: OrdemServicoCancelada = motor
        .executar(
            &na_matriz,
            "os.cancelar_ordem_servico.v1",
            &CancelarOrdemServico { ordem_servico: os },
        )
        .unwrap();
}
