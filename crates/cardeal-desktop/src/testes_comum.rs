//! Apoio aos testes das telas: um motor de verdade (SQLite num arquivo temporário), já
//! configurado e com o administrador logado — o mesmo caminho que o app percorre.

use cardeal_cliente::{Motor, Sessao};

/// O motor aberto, a sessão do admin e a pasta do banco. A pasta vem por último: os campos caem
/// na ordem em que são declarados, e o motor precisa fechar antes de a pasta (com o `-wal` e o
/// `-shm` do SQLite) ser apagada — senão sobram arquivos no /tmp a cada teste.
pub struct MotorDeTeste {
    pub motor: Motor,
    pub sessao: Sessao,
    pub _pasta: tempfile::TempDir,
}

/// Abre um motor novo com todos os módulos do app e faz login como administrador.
pub fn motor_de_teste() -> MotorDeTeste {
    let pasta = tempfile::tempdir().expect("pasta temporária");
    let motor = Motor::abrir(
        &pasta.path().join("cardeal.db"),
        &cardeal_distribuicao::modulos(),
        &cardeal_distribuicao::pedido_ativacao(),
    )
    .expect("abrir motor")
    .com_recursos(cardeal_distribuicao::recursos_simulados());
    motor
        .configurar_inicial(
            "Assistência Teste",
            "11.222.333/0001-81",
            "igor",
            "Igor",
            "senha-forte-123",
        )
        .expect("configuração inicial");
    let sessao = motor.autenticar("igor", "senha-forte-123").expect("login");
    MotorDeTeste {
        motor,
        sessao,
        _pasta: pasta,
    }
}
