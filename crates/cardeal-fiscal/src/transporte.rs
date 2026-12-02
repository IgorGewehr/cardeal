//! O transporte da NF-e (grupo `<transp>`): quem paga o frete, a transportadora e os volumes.
//!
//! Quando uma transportadora leva a mercadoria, a nota a identifica (razão social, CNPJ/CPF,
//! IE, endereço, município, UF) e traz os volumes (quantidade, espécie, marca, numeração, pesos):
//! é o quadro "Transportador / volumes transportados" do Convênio SINIEF s/n.º de 1970 (art. 19)
//! e do MOC da NF-e. A placa do veículo não vai: na operação interestadual a SEFAZ a recusa e, com
//! transportadora, o veículo é dela (o CT-e/MDF-e são dela).

use cardeal_kernel::{Cnpj, Cpf, Quantidade, Uf};
use serde::{Deserialize, Serialize};

/// Quem paga o frete (`modFrete`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModalidadeFrete {
    /// 0 — por conta do emitente (CIF): a empresa contrata e paga.
    PorContaDoEmitente,
    /// 1 — por conta do destinatário (FOB): o cliente paga; a transportadora retira.
    PorContaDoDestinatario,
    /// 2 — por conta de terceiros.
    PorContaDeTerceiros,
    /// 3 — transporte próprio do remetente (o veículo da empresa).
    ProprioDoRemetente,
    /// 4 — transporte próprio do destinatário (o cliente busca).
    ProprioDoDestinatario,
    /// 9 — sem transporte (entrega no balcão, serviço).
    #[default]
    SemFrete,
}

impl ModalidadeFrete {
    /// Todas, na ordem da tabela.
    pub const TODAS: [Self; 6] = [
        Self::SemFrete,
        Self::PorContaDoDestinatario,
        Self::PorContaDoEmitente,
        Self::PorContaDeTerceiros,
        Self::ProprioDoRemetente,
        Self::ProprioDoDestinatario,
    ];

    /// O código do leiaute (`modFrete`).
    #[must_use]
    pub const fn codigo(self) -> &'static str {
        match self {
            Self::PorContaDoEmitente => "0",
            Self::PorContaDoDestinatario => "1",
            Self::PorContaDeTerceiros => "2",
            Self::ProprioDoRemetente => "3",
            Self::ProprioDoDestinatario => "4",
            Self::SemFrete => "9",
        }
    }

    /// Como o DANFE escreve ("1-Destinatário (FOB)").
    #[must_use]
    pub const fn no_danfe(self) -> &'static str {
        match self {
            Self::PorContaDoEmitente => "0-Emitente (CIF)",
            Self::PorContaDoDestinatario => "1-Destinatário (FOB)",
            Self::PorContaDeTerceiros => "2-Terceiros",
            Self::ProprioDoRemetente => "3-Próprio Remetente",
            Self::ProprioDoDestinatario => "4-Próprio Destinatário",
            Self::SemFrete => "9-Sem Ocorrência de Transporte",
        }
    }

    /// Para quem não é do ramo.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::PorContaDoEmitente => "Transportadora, frete pago por nós (CIF)",
            Self::PorContaDoDestinatario => "Transportadora, frete pago pelo cliente (FOB)",
            Self::PorContaDeTerceiros => "Transportadora, frete pago por terceiros",
            Self::ProprioDoRemetente => "Entrega com veículo próprio",
            Self::ProprioDoDestinatario => "O cliente busca com veículo dele",
            Self::SemFrete => "Sem transporte (retira no balcão)",
        }
    }

    /// Esta modalidade usa uma transportadora (que a nota precisa identificar).
    #[must_use]
    pub const fn com_transportadora(self) -> bool {
        matches!(
            self,
            Self::PorContaDoEmitente | Self::PorContaDoDestinatario | Self::PorContaDeTerceiros
        )
    }
}

/// O documento da transportadora.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DocumentoTransportadora {
    /// Pessoa jurídica.
    Cnpj(Cnpj),
    /// Pessoa física (o caminhoneiro autônomo).
    Cpf(Cpf),
}

/// A transportadora, como a nota a identifica (`transporta`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transportadora {
    /// CNPJ ou CPF.
    pub documento: DocumentoTransportadora,
    /// Razão social ou nome.
    pub nome: String,
    /// A inscrição estadual (só dígitos). Isenta ou sem IE: `None` (a tag fica de fora).
    pub inscricao_estadual: Option<String>,
    /// O endereço completo numa linha ("Rua X, 100 - Centro").
    pub endereco: Option<String>,
    /// O município.
    pub municipio: String,
    /// A UF.
    pub uf: Uf,
}

/// Os volumes transportados (`vol`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Volume {
    /// Quantos volumes.
    pub quantidade: u32,
    /// A espécie ("CAIXA", "FARDO").
    pub especie: String,
    /// A marca.
    pub marca: Option<String>,
    /// A numeração ("1 a 12").
    pub numeracao: Option<String>,
    /// O peso líquido, em kg.
    pub peso_liquido: Option<Quantidade>,
    /// O peso bruto, em kg.
    pub peso_bruto: Option<Quantidade>,
}

/// O grupo `<transp>` da NF-e.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transporte {
    /// Quem paga o frete.
    pub modalidade: ModalidadeFrete,
    /// A transportadora (só nas modalidades com transportadora).
    pub transportadora: Option<Transportadora>,
    /// Os volumes (vazio = sem frete).
    pub volumes: Vec<Volume>,
}

impl Transporte {
    /// O que falta para a nota sair dentro da lei, numa frase por problema.
    #[must_use]
    pub fn problemas(&self) -> Vec<String> {
        let mut p = Vec::new();
        if self.modalidade == ModalidadeFrete::SemFrete {
            return p;
        }
        if self.modalidade.com_transportadora() {
            match &self.transportadora {
                None => p.push("escolha a transportadora (frete com transportadora)".to_string()),
                Some(t) if t.municipio.trim().is_empty() => p.push(format!(
                    "a transportadora {} está sem município no cadastro",
                    t.nome
                )),
                Some(_) => {}
            }
        }
        if !self
            .volumes
            .iter()
            .any(|v| v.quantidade > 0 && !v.especie.trim().is_empty())
        {
            p.push("informe os volumes: a quantidade e a espécie (ex.: 3 CAIXA)".to_string());
        }
        p
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn transportadora() -> Transportadora {
        Transportadora {
            documento: DocumentoTransportadora::Cnpj(Cnpj::novo("11444777000161").unwrap()),
            nome: "Transportes Exemplo".into(),
            inscricao_estadual: Some("254101410".into()),
            endereco: Some("Rua A, 1".into()),
            municipio: "Chapecó".into(),
            uf: Uf::Sc,
        }
    }

    #[test]
    fn sem_frete_nao_pede_nada_e_com_transportadora_pede_a_transportadora_e_volumes() {
        assert!(Transporte::default().problemas().is_empty());
        let fob = Transporte {
            modalidade: ModalidadeFrete::PorContaDoDestinatario,
            ..Transporte::default()
        };
        assert_eq!(fob.problemas().len(), 2);
        let pronto = Transporte {
            transportadora: Some(transportadora()),
            volumes: vec![Volume {
                quantidade: 3,
                especie: "CAIXA".into(),
                ..Volume::default()
            }],
            ..fob
        };
        assert!(pronto.problemas().is_empty());
        // Veículo próprio: sem transportadora, mas com volumes.
        let proprio = Transporte {
            modalidade: ModalidadeFrete::ProprioDoRemetente,
            volumes: pronto.volumes.clone(),
            ..Transporte::default()
        };
        assert!(proprio.problemas().is_empty());
    }
}
