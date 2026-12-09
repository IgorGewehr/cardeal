//! Configurações › Fiscal — o que precisa existir antes da primeira nota: os dados fiscais do
//! emitente (IE, IM, endereço com código IBGE), o certificado digital A1 (guardado cifrado no
//! cofre da instalação), o ambiente (homologação/produção) e o teste de conexão com a SEFAZ
//! pelo `sefaz-api` (`docs/modulos/fiscal.md`).

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Erro, Fuso, Uf};
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo, Tom};
use cardeal_ui::molecules::{dado, Abas, Campo, ItemDeLista, SeletorOpcao};
use cardeal_ui::organisms::{notificar, Notificacao, Painel};
use cardeal_ui::tokens::{Espaco, TemaUi};
use eframe::egui;
use mod_empresa::{
    DadosFiscais, DadosFiscaisDaEmpresa, DefinirDadosFiscaisEmpresa, EnderecoFiscal,
};
use mod_fiscal::{
    AmbienteFiscal, CertificadoResumo, ConfiguracaoDaNfce, ConfiguracaoNfce, ConfigurarNfce,
    DefinirAmbienteFiscal, InstalarCertificado, ModeloFiscal, RemoverCertificado, SituacaoFiscal,
    SituacaoFiscalDaEmpresa, StatusDaSefaz, StatusSefaz, ALERTA_VENCIMENTO_DIAS,
};

mod caixa;
mod ibs_cbs;
mod nfe;
mod nfse;
pub mod regras;
mod sped;
mod tributos;

const FUSO: Fuso = Fuso::BRASILIA;

/// O formulário dos dados fiscais (texto livre; o comando normaliza e confere).
#[derive(Default, Clone)]
pub struct FormDadosFiscais {
    pub ie: String,
    pub im: String,
    pub cep: String,
    pub uf: Option<Uf>,
    pub logradouro: String,
    pub numero: String,
    pub complemento: String,
    pub bairro: String,
    pub municipio: String,
    pub codigo_municipio: String,
}

impl FormDadosFiscais {
    fn de(d: &DadosFiscais) -> Self {
        let e = &d.endereco;
        Self {
            ie: d.inscricao_estadual.clone(),
            im: d.inscricao_municipal.clone(),
            cep: e.cep.clone(),
            uf: Uf::de_sigla(&e.uf).ok(),
            logradouro: e.logradouro.clone(),
            numero: e.numero.clone(),
            complemento: e.complemento.clone(),
            bairro: e.bairro.clone(),
            municipio: e.municipio.clone(),
            codigo_municipio: e.codigo_municipio.clone(),
        }
    }

    fn em_dados(&self) -> DadosFiscais {
        DadosFiscais {
            inscricao_estadual: self.ie.clone(),
            inscricao_municipal: self.im.clone(),
            endereco: EnderecoFiscal {
                logradouro: self.logradouro.clone(),
                numero: self.numero.clone(),
                complemento: self.complemento.clone(),
                bairro: self.bairro.clone(),
                municipio: self.municipio.clone(),
                codigo_municipio: self.codigo_municipio.clone(),
                uf: self.uf.map(|u| u.sigla().to_string()).unwrap_or_default(),
                cep: self.cep.clone(),
            },
        }
    }
}

/// O estado da aba Fiscal.
#[derive(Default)]
pub struct EstadoFiscal {
    pub situacao: Option<SituacaoFiscalDaEmpresa>,
    pub form: FormDadosFiscais,
    /// O campo com erro na última gravação, e a mensagem.
    pub erro_dados: Option<(String, String)>,
    /// O arquivo escolhido para instalar: nome e bytes.
    pub arquivo: Option<(String, Vec<u8>)>,
    pub senha: String,
    /// Mostrar o formulário de instalação mesmo com um certificado já instalado (trocar).
    pub trocando: bool,
    /// O último teste de conexão, por modelo.
    pub teste: Vec<(ModeloFiscal, Result<StatusSefaz, String>)>,
    /// A chave do `sefaz-api` digitada (nunca volta da base: vazio = manter a guardada).
    pub chave_api: String,
    pub erro: Option<String>,
    /// O formulário da NFC-e.
    pub nfce: FormNfce,
    /// A série deste caixa e a lista dos caixas com série.
    pub caixa: caixa::EstadoCaixa,
    /// A série e a numeração da NF-e.
    pub nfe: nfe::FormNfe,
    pub nfse: nfse::FormNfse,
    /// O SPED (EFD ICMS/IPI): a configuração e a geração do mês.
    pub sped: sped::FormSped,
    /// As operações fiscais e as regras de CFOP.
    pub regras: regras::EstadoRegras,
    /// Os tributos aproximados (Lei 12.741).
    pub tributos: tributos::FormTributos,
    /// O IBS e a CBS (reforma tributária).
    pub ibs_cbs: ibs_cbs::FormIbsCbs,
    /// O passo aberto à direita; `None` = abrir no primeiro que falta.
    pub secao: Option<SecaoFiscal>,
}

/// Os passos da configuração fiscal, na ordem em que se fazem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecaoFiscal {
    Certificado,
    Dados,
    Conexao,
    Nfce,
    Nfe,
    Nfse,
    Sped,
    Tributos,
    IbsCbs,
    Regras,
}

impl SecaoFiscal {
    const TODAS: [Self; 10] = [
        Self::Certificado,
        Self::Dados,
        Self::Conexao,
        Self::Nfce,
        Self::Nfe,
        Self::Nfse,
        Self::Sped,
        Self::Tributos,
        Self::IbsCbs,
        Self::Regras,
    ];

    const fn titulo(self) -> &'static str {
        match self {
            Self::Certificado => "Certificado digital",
            Self::Dados => "Dados da empresa",
            Self::Conexao => "Conexão com a SEFAZ",
            Self::Nfce => "NFC-e (cupom do caixa)",
            Self::Nfe => "NF-e (nota de venda)",
            Self::Nfse => "NFS-e (nota de serviço)",
            Self::Sped => "SPED fiscal",
            Self::Tributos => "Tributos aproximados",
            Self::IbsCbs => "IBS e CBS (reforma)",
            Self::Regras => "Operações e regras",
        }
    }

    const fn descricao(self) -> &'static str {
        match self {
            Self::Certificado => "O arquivo A1 (.pfx) e a senha",
            Self::Dados => "Inscrição estadual e endereço",
            Self::Conexao => "Teste ou produção, chave e teste",
            Self::Nfce => "Série, último número e CSC",
            Self::Nfe => "Série e último número",
            Self::Nfse => "Código do serviço e alíquota",
            Self::Sped => "Contabilista e arquivo do mês",
            Self::Tributos => "Lei 12.741: a tabela do IBPT",
            Self::IbsCbs => "CST, classificação e alíquotas",
            Self::Regras => "O CFOP de cada nota sai daqui",
        }
    }
}

/// O formulário da NFC-e. O token do CSC nunca volta da base: vazio = manter o guardado.
#[derive(Default, Clone)]
pub struct FormNfce {
    pub emitir: bool,
    /// Ao faturar a OS, a NFC-e das peças já vem marcada.
    pub emitir_nas_os: bool,
    pub serie: String,
    pub proximo: String,
    pub csc_id: String,
    pub csc_token: String,
    pub csc_cadastrado: bool,
    /// O maior número já usado na série (no ambiente atual).
    pub ultimo: Option<u64>,
    pub erro: Option<(String, String)>,
}

impl FormNfce {
    fn de(c: &ConfiguracaoNfce) -> Self {
        Self {
            emitir: c.emitir_nas_vendas,
            emitir_nas_os: c.emitir_nas_os,
            serie: c.serie.to_string(),
            proximo: c.proximo_numero.to_string(),
            csc_id: c.csc_id.clone(),
            csc_token: String::new(),
            csc_cadastrado: c.csc_cadastrado,
            ultimo: c.ultimo_emitido,
            erro: None,
        }
    }

    fn erro_em(&self, campo: &str) -> Option<String> {
        self.erro
            .as_ref()
            .filter(|(c, _)| c == campo)
            .map(|(_, m)| m.clone())
    }
}

/// Grava a configuração da NFC-e do formulário.
///
/// # Errors
/// Número inválido no formulário ou o erro do comando (com o campo marcado).
pub fn salvar_nfce(motor: &Motor, sessao: &Sessao, estado: &mut EstadoFiscal) -> Result<(), Erro> {
    let f = &mut estado.nfce;
    let numero = |texto: &str, campo: &str, nome: &str| {
        texto.trim().replace('.', "").parse::<u64>().map_err(|_| {
            Erro::novo(
                cardeal_kernel::CodigoErro::VALOR_INVALIDO,
                format!("{nome}: só números"),
            )
            .no_campo(campo)
        })
    };
    let resultado = numero(&f.serie, "serie", "Série")
        .and_then(|s| {
            u32::try_from(s).map_err(|_| {
                Erro::novo(
                    cardeal_kernel::CodigoErro::FORA_DA_FAIXA,
                    "Série grande demais",
                )
                .no_campo("serie")
            })
        })
        .and_then(|serie| {
            Ok((
                serie,
                numero(&f.proximo, "proximo_numero", "Próximo número")?,
            ))
        })
        .and_then(|(serie, proximo_numero)| {
            let comando = ConfigurarNfce {
                emitir_nas_vendas: f.emitir,
                emitir_nas_os: f.emitir_nas_os,
                serie,
                proximo_numero,
                csc_id: f.csc_id.trim().to_string(),
                csc_token: Some(f.csc_token.trim().to_string()).filter(|t| !t.is_empty()),
            };
            motor.executar(sessao, "fiscal.configurar_nfce.v1", &comando)
        });
    match resultado {
        Ok(c) => {
            estado.nfce = FormNfce::de(&c);
            estado.carregar(motor, sessao);
            Ok(())
        }
        Err(e) => {
            estado.nfce.erro = e.campo.clone().map(|c| (c, e.mensagem.clone()));
            Err(e)
        }
    }
}

impl EstadoFiscal {
    /// Carrega os dados fiscais e a situação.
    pub fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        self.erro = None;
        match motor.consultar(sessao, "empresa.dados_fiscais.v1", &DadosFiscaisDaEmpresa) {
            Ok(d) => self.form = FormDadosFiscais::de(&d),
            Err(e) => self.erro = Some(e.mensagem),
        }
        match motor.consultar(sessao, "fiscal.situacao.v1", &SituacaoFiscal) {
            Ok(s) => self.situacao = Some(s),
            Err(e) => self.erro = Some(e.mensagem),
        }
        if let Ok(c) = motor.consultar(sessao, "fiscal.configuracao_nfce.v1", &ConfiguracaoDaNfce) {
            self.nfce = FormNfce::de(&c);
        }
        self.caixa.carregar(motor, sessao);
        self.nfe.carregar(motor, sessao);
        self.nfse.carregar(motor, sessao);
        self.sped.carregar(motor, sessao);
        self.regras.carregar(motor, sessao);
        self.tributos.carregar(motor, sessao);
        self.ibs_cbs.carregar(motor, sessao);
    }

    fn erro_em(&self, campo: &str) -> Option<String> {
        self.erro_dados
            .as_ref()
            .filter(|(c, _)| c == campo)
            .map(|(_, m)| m.clone())
    }
}

/// Grava os dados fiscais do formulário.
///
/// # Errors
/// O erro do comando (com o campo marcado em `estado.erro_dados`).
pub fn salvar_dados(motor: &Motor, sessao: &Sessao, estado: &mut EstadoFiscal) -> Result<(), Erro> {
    let comando = DefinirDadosFiscaisEmpresa {
        dados: estado.form.em_dados(),
    };
    match motor.executar(sessao, "empresa.definir_dados_fiscais.v1", &comando) {
        Ok(d) => {
            estado.erro_dados = None;
            estado.form = FormDadosFiscais::de(&d);
            estado.carregar(motor, sessao);
            Ok(())
        }
        Err(e) => {
            estado.erro_dados = e.campo.clone().map(|c| (c, e.mensagem.clone()));
            Err(e)
        }
    }
}

/// Instala o arquivo escolhido com a senha digitada.
///
/// # Errors
/// Sem arquivo escolhido, ou o erro do comando (senha, validade, CNPJ).
pub fn instalar(
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoFiscal,
) -> Result<CertificadoResumo, Erro> {
    let Some((_, bytes)) = estado.arquivo.as_ref() else {
        return Err(Erro::obrigatorio("arquivo"));
    };
    let comando = InstalarCertificado {
        arquivo: bytes.clone(),
        senha: estado.senha.clone(),
    };
    let resumo = motor.executar(sessao, "fiscal.instalar_certificado.v1", &comando)?;
    estado.arquivo = None;
    estado.senha.clear();
    estado.trocando = false;
    estado.teste.clear();
    estado.carregar(motor, sessao);
    Ok(resumo)
}

/// Testa a conexão com a SEFAZ para NF-e e NFC-e. Bloqueia até a resposta (alguns
/// segundos no pior caso — o cliente HTTP tem tempo limite).
pub fn testar_conexao(motor: &Motor, sessao: &Sessao, estado: &mut EstadoFiscal) {
    estado.teste = [ModeloFiscal::Nfe, ModeloFiscal::Nfce]
        .into_iter()
        .map(|modelo| {
            let r = motor
                .consultar(sessao, "fiscal.status_sefaz.v1", &StatusDaSefaz { modelo })
                .map_err(|e| e.mensagem);
            (modelo, r)
        })
        .collect();
}

/// Troca o ambiente.
///
/// # Errors
/// O erro do comando (produção sem certificado).
pub fn definir_ambiente(
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoFiscal,
    ambiente: AmbienteFiscal,
) -> Result<(), Erro> {
    motor.executar(
        sessao,
        "fiscal.definir_ambiente.v1",
        &DefinirAmbienteFiscal { ambiente },
    )?;
    estado.teste.clear();
    estado.carregar(motor, sessao);
    Ok(())
}

/// A aba Fiscal: a situação no topo; à esquerda os passos com o estado de cada um; à direita
/// só o passo escolhido (de início, o primeiro que falta).
pub fn mostrar(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoFiscal) {
    let pode_configurar = sessao.concede("fiscal.configurar");
    if let Some(e) = &estado.erro {
        ui.add(cardeal_ui::molecules::MensagemErro::nova(e.clone()));
        ui.add_space(Espaco::E12);
    }
    let atual = estado.secao.unwrap_or_else(|| primeira_pendente(estado));
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            // 360 com folga; numa tela de 1280 cede até 300 para o passo à direita (a grade de
            // operações rolava de lado com 360 aqui).
            ui.set_width((ui.available_width() * 0.32).clamp(300.0, 360.0));
            for secao in SecaoFiscal::TODAS {
                let (tom, texto) = estado_da_secao(estado, secao);
                let clicou = ItemDeLista::novo(secao.titulo())
                    .subtitulo(secao.descricao())
                    .selecionado(secao == atual)
                    .mostrar(ui, |ui| {
                        ui.add(Etiqueta::nova(texto, tom).com_ponto());
                    })
                    .clicked();
                if clicou {
                    estado.secao = Some(secao);
                }
            }
        });
        ui.add_space(Espaco::E24);
        // O aviso do que falta fica em cima do cartão do passo, na mesma coluna (e largura).
        ui.vertical(|ui| {
            secao_situacao(ui, estado);
            ui.add_space(Espaco::E16);
            secao_atual(ui, motor, sessao, estado, atual, pode_configurar);
        });
    });
}

fn secao_atual(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoFiscal,
    atual: SecaoFiscal,
    pode_configurar: bool,
) {
    match atual {
        SecaoFiscal::Certificado => secao_certificado(ui, motor, sessao, estado, pode_configurar),
        SecaoFiscal::Dados => secao_dados(ui, motor, sessao, estado, pode_configurar),
        SecaoFiscal::Conexao => secao_conexao(ui, motor, sessao, estado, pode_configurar),
        SecaoFiscal::Nfce => {
            secao_nfce(ui, motor, sessao, estado, pode_configurar);
            ui.add_space(Espaco::E16);
            caixa::secao(ui, motor, sessao, &mut estado.caixa, pode_configurar);
        }
        SecaoFiscal::Nfe => nfe::secao(ui, motor, sessao, &mut estado.nfe, pode_configurar),
        SecaoFiscal::Nfse => nfse::secao(ui, motor, sessao, &mut estado.nfse, pode_configurar),
        SecaoFiscal::Sped => sped::secao(ui, motor, sessao, &mut estado.sped, pode_configurar),
        SecaoFiscal::Tributos => {
            tributos::secao(ui, motor, sessao, &mut estado.tributos, pode_configurar);
        }
        SecaoFiscal::IbsCbs => {
            ibs_cbs::secao(ui, motor, sessao, &mut estado.ibs_cbs, pode_configurar);
        }
        SecaoFiscal::Regras => regras::secao(ui, motor, sessao, &mut estado.regras),
    }
}

/// O primeiro passo que ainda falta (certificado, dados, conexão, CSC); tudo pronto = NFC-e.
fn primeira_pendente(estado: &EstadoFiscal) -> SecaoFiscal {
    SecaoFiscal::TODAS
        .into_iter()
        .find(|s| estado_da_secao(estado, *s).0 == Tom::Negativo)
        .unwrap_or(SecaoFiscal::Certificado)
}

/// A etiqueta de cada passo: o tom e a palavra.
fn estado_da_secao(estado: &EstadoFiscal, secao: SecaoFiscal) -> (Tom, String) {
    let situacao = estado.situacao.as_ref();
    let pendente = |p: &dyn Fn(&mod_fiscal::PendenciaFiscal) -> bool| {
        situacao.is_some_and(|s| s.pendencias.iter().any(p))
    };
    match secao {
        SecaoFiscal::Certificado => match situacao.and_then(|s| s.certificado.as_ref()) {
            None => (Tom::Negativo, "falta".into()),
            Some(c) => {
                let dias = c.dias_para_vencer(cardeal_kernel::Data::hoje(FUSO), FUSO);
                if dias < 0 {
                    (Tom::Negativo, "vencido".into())
                } else if dias <= ALERTA_VENCIMENTO_DIAS {
                    (Tom::Atencao, format!("vence em {dias} d"))
                } else {
                    (Tom::Positivo, "pronto".into())
                }
            }
        },
        SecaoFiscal::Dados => {
            if pendente(&|p| matches!(p, mod_fiscal::PendenciaFiscal::DadosFiscaisIncompletos)) {
                (Tom::Negativo, "falta".into())
            } else {
                (Tom::Positivo, "pronto".into())
            }
        }
        SecaoFiscal::Conexao => match situacao {
            Some(s) if !(s.api_fiscal || s.chave_da_empresa) => (Tom::Negativo, "sem chave".into()),
            Some(s) if s.ambiente == AmbienteFiscal::Producao => (Tom::Positivo, "produção".into()),
            _ => (Tom::Atencao, "teste".into()),
        },
        SecaoFiscal::Nfce => {
            let f = &estado.nfce;
            if !f.emitir {
                (Tom::Neutro, "desligada".into())
            } else if !f.csc_cadastrado {
                (Tom::Negativo, "falta CSC".into())
            } else {
                (Tom::Positivo, "ligada".into())
            }
        }
        SecaoFiscal::Nfe => (Tom::Neutro, format!("série {}", estado.nfe.serie)),
        SecaoFiscal::Nfse => {
            if estado.nfse.codigo.trim().is_empty() {
                (Tom::Neutro, "a configurar".into())
            } else {
                (Tom::Positivo, "pronta".into())
            }
        }
        // Só o regime normal entrega; configurado = o contabilista já está no cadastro.
        SecaoFiscal::Sped => {
            if estado.sped.contabilista.nome.trim().is_empty() {
                (Tom::Neutro, "regime normal".into())
            } else {
                (Tom::Positivo, "configurado".into())
            }
        }
        SecaoFiscal::Tributos => {
            let t = &estado.tributos;
            if t.vencida(cardeal_kernel::Data::hoje(FUSO)) {
                (Tom::Atencao, "tabela vencida".into())
            } else if let Some(v) = &t.situacao.versao {
                (Tom::Positivo, format!("IBPT {v}"))
            } else if t.configurado() {
                (Tom::Positivo, "padrão".into())
            } else {
                (Tom::Neutro, "a configurar".into())
            }
        }
        SecaoFiscal::IbsCbs => {
            let s = &estado.ibs_cbs;
            if s.sem_regra() {
                (Tom::Atencao, "sem regra".into())
            } else if s.situacao.regime_normal == Some(false) {
                (Tom::Neutro, "Simples".into())
            } else {
                (Tom::Positivo, "em vigor".into())
            }
        }
        SecaoFiscal::Regras => {
            let desativadas = estado
                .regras
                .operacoes
                .iter()
                .filter(|o| o.emite_documento && !o.ativa)
                .count();
            match desativadas {
                0 => (Tom::Neutro, "biblioteca".into()),
                1 => (Tom::Atencao, "1 desativada".into()),
                n => (Tom::Atencao, format!("{n} desativadas")),
            }
        }
    }
}

fn cartao(ui: &mut egui::Ui, conteudo: impl FnOnce(&mut egui::Ui)) {
    Painel::novo().amplo().largura(680.0).mostrar(ui, conteudo);
}

fn secao_situacao(ui: &mut egui::Ui, estado: &EstadoFiscal) {
    let Some(s) = &estado.situacao else { return };
    if s.pendencias.is_empty() {
        cartao(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add(Etiqueta::positiva("Pronto para emitir").com_ponto());
                ui.add_space(Espaco::E8);
                ui.add(Rotulo::campo(rotulo_ambiente(s.ambiente)));
            });
        });
        return;
    }
    let tom = if s.pronta_para_emitir() {
        Tom::Atencao
    } else {
        Tom::Negativo
    };
    Painel::novo()
        .amplo()
        .realce(tom)
        .largura(680.0)
        .mostrar(ui, |ui| {
            ui.add(Rotulo::titulo_secao("Antes de emitir notas"));
            ui.add_space(Espaco::E8);
            for p in &s.pendencias {
                ui.add(Rotulo::interface(format!("• {}", p.mensagem())).quebravel());
                ui.add_space(Espaco::E4);
            }
        });
}

const fn rotulo_ambiente(a: AmbienteFiscal) -> &'static str {
    match a {
        AmbienteFiscal::Homologacao => "Homologação — notas de teste, sem valor fiscal",
        AmbienteFiscal::Producao => "Produção — notas com valor fiscal",
    }
}

fn secao_dados(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoFiscal,
    pode_configurar: bool,
) {
    let e_ie = estado.erro_em("inscricao_estadual");
    let e_cep = estado.erro_em("cep");
    let e_uf = estado.erro_em("uf");
    let e_log = estado.erro_em("logradouro");
    let e_num = estado.erro_em("numero");
    let e_bairro = estado.erro_em("bairro");
    let e_mun = estado.erro_em("municipio");
    let e_ibge = estado.erro_em("codigo_municipio");
    cartao(ui, |ui| {
        ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
            "Dados fiscais do emitente",
            "Saem em toda nota. O código IBGE do município se preenche sozinho pela cidade e pela UF.",
        ));
        ui.add_space(Espaco::E12);
        let f = &mut estado.form;
        ui.columns(2, |c| {
            c[0].add(
                Campo::novo("Inscrição estadual", &mut f.ie)
                    .marcador("ou ISENTO")
                    .erro(e_ie),
            );
            c[1].add(Campo::novo("Inscrição municipal (NFS-e)", &mut f.im));
        });
        ui.add_space(Espaco::E12);
        ui.columns(2, |c| {
            c[0].add(Campo::novo("CEP", &mut f.cep).erro(e_cep));
            SeletorOpcao::novo("UF", &mut f.uf)
                .opcoes(
                    Uf::TODAS
                        .iter()
                        .map(|u| (*u, format!("{} — {}", u.sigla(), u.nome()))),
                )
                .mostrar(&mut c[1]);
            if let Some(m) = e_uf {
                c[1].add(Rotulo::apoio(m).cor(c[1].cores().negativo));
            }
        });
        ui.add_space(Espaco::E12);
        let (uf_antes, cidade_antes) = (f.uf, f.municipio.clone());
        ui.columns(2, |c| {
            c[0].add(
                Campo::novo("Município", &mut f.municipio)
                    .marcador("ex.: Porto Alegre")
                    .erro(e_mun),
            );
            c[1].add(
                Campo::novo("Código IBGE do município", &mut f.codigo_municipio)
                    .marcador("sai da cidade e da UF")
                    .erro(e_ibge),
            );
        });
        // A cidade ou a UF mudou (ou falta o código): ele vem da tabela embutida, sem internet.
        if f.uf != uf_antes || f.municipio != cidade_antes || f.codigo_municipio.trim().is_empty() {
            if let Some(codigo) =
                f.uf.and_then(|uf| cardeal_kernel::municipio::codigo_do_municipio(uf, &f.municipio))
            {
                f.codigo_municipio = codigo.to_string();
            }
        }
        if let Some((_, nome)) = f
            .codigo_municipio
            .trim()
            .parse::<u32>()
            .ok()
            .and_then(cardeal_kernel::municipio::municipio)
        {
            ui.add_space(Espaco::E4);
            ui.add(Rotulo::apoio(format!("Código IBGE de {nome}.")));
        }
        ui.add_space(Espaco::E12);
        ui.columns(2, |c| {
            c[0].add(Campo::novo("Logradouro", &mut f.logradouro).erro(e_log));
            c[1].add(
                Campo::novo("Número", &mut f.numero)
                    .marcador("ou S/N")
                    .erro(e_num),
            );
        });
        ui.add_space(Espaco::E12);
        ui.columns(2, |c| {
            c[0].add(Campo::novo("Bairro", &mut f.bairro).erro(e_bairro));
            c[1].add(Campo::novo("Complemento", &mut f.complemento));
        });
        ui.add_space(Espaco::E16);
        if pode_configurar && ui.add(Botao::primario("Salvar dados fiscais")).clicked() {
            match salvar_dados(motor, sessao, estado) {
                Ok(()) => notificar(ui.ctx(), Notificacao::sucesso("Dados fiscais salvos")),
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
    });
}

fn secao_certificado(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoFiscal,
    pode_configurar: bool,
) {
    let certificado = estado.situacao.as_ref().and_then(|s| s.certificado.clone());
    cartao(ui, |ui| {
        ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
            "Certificado digital A1",
            "O arquivo e a senha ficam cifrados nesta instalação: a base de dados e os backups guardam só o texto cifrado.",
        ));
        ui.add_space(Espaco::E12);
        if let Some(c) = &certificado {
            mostrar_certificado(ui, c);
            ui.add_space(Espaco::E12);
            if pode_configurar && !estado.trocando {
                ui.horizontal(|ui| {
                    if ui.add(Botao::secundario("Trocar certificado")).clicked() {
                        estado.trocando = true;
                    }
                    ui.add_space(Espaco::E8);
                    if ui.add(Botao::fantasma("Remover")).clicked() {
                        match motor.executar(
                            sessao,
                            "fiscal.remover_certificado.v1",
                            &RemoverCertificado,
                        ) {
                            Ok(_) => {
                                estado.teste.clear();
                                estado.carregar(motor, sessao);
                                notificar(ui.ctx(), Notificacao::sucesso("Certificado removido"));
                            }
                            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
                        }
                    }
                });
            }
        } else {
            ui.add(Rotulo::campo("Nenhum certificado instalado."));
            ui.add_space(Espaco::E12);
        }
        if pode_configurar && (certificado.is_none() || estado.trocando) {
            formulario_instalacao(ui, motor, sessao, estado);
        }
    });
}

fn mostrar_certificado(ui: &mut egui::Ui, c: &CertificadoResumo) {
    let hoje = cardeal_kernel::Data::hoje(FUSO);
    let dias = c.dias_para_vencer(hoje, FUSO);
    ui.horizontal(|ui| {
        ui.add(Rotulo::interface(c.titular.clone()));
        ui.add_space(Espaco::E8);
        let etiqueta = if dias < 0 {
            Etiqueta::negativa("vencido")
        } else if dias <= ALERTA_VENCIMENTO_DIAS {
            Etiqueta::atencao(format!(
                "vence em {}",
                cardeal_kernel::contagem(dias, "dia", "dias")
            ))
        } else {
            Etiqueta::positiva("válido")
        };
        ui.add(etiqueta.com_ponto());
    });
    ui.add_space(Espaco::E8);
    ui.columns(2, |col| {
        dado(&mut col[0], "CNPJ", &c.cnpj);
        dado(
            &mut col[1],
            "Válido até",
            &c.valido_ate.data(FUSO).formatar(),
        );
    });
    ui.add_space(Espaco::E8);
    ui.columns(2, |col| {
        dado(&mut col[0], "Certificadora", &c.emissor);
        dado(
            &mut col[1],
            "Instalado em",
            &c.instalado_em.data(FUSO).formatar(),
        );
    });
    if c.convertido {
        ui.add_space(Espaco::E8);
        ui.add(Rotulo::apoio(
            "O arquivo usava um formato antigo (RC2) e foi regravado na instalação para o emissor aceitar. A senha continua a mesma.",
        ));
    }
}

fn formulario_instalacao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoFiscal,
) {
    ui.horizontal(|ui| {
        if ui
            .add(Botao::secundario("Escolher arquivo (.pfx / .p12)…"))
            .clicked()
        {
            escolher_arquivo(ui.ctx(), estado);
        }
        ui.add_space(Espaco::E8);
        let nome = estado.arquivo.as_ref().map_or_else(
            || "nenhum arquivo escolhido".to_string(),
            |(n, _)| n.clone(),
        );
        ui.add(Rotulo::campo(nome));
    });
    ui.add_space(Espaco::E12);
    ui.add(Campo::novo("Senha do certificado", &mut estado.senha).senha(true));
    ui.add_space(Espaco::E12);
    ui.horizontal(|ui| {
        if ui.add(Botao::primario("Instalar certificado")).clicked() {
            match instalar(motor, sessao, estado) {
                Ok(c) => notificar(
                    ui.ctx(),
                    Notificacao::sucesso(format!("Certificado de {} instalado", c.titular)),
                ),
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
        if estado.trocando {
            ui.add_space(Espaco::E8);
            if ui.add(Botao::secundario("Cancelar")).clicked() {
                estado.trocando = false;
                estado.arquivo = None;
                estado.senha.clear();
            }
        }
    });
}

fn escolher_arquivo(ctx: &egui::Context, estado: &mut EstadoFiscal) {
    let Some(caminho) = rfd::FileDialog::new()
        .add_filter("Certificado A1", &["pfx", "p12"])
        .pick_file()
    else {
        return;
    };
    match std::fs::read(&caminho) {
        Ok(bytes) => {
            let nome = caminho
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            estado.arquivo = Some((nome, bytes));
        }
        Err(e) => notificar(ctx, Notificacao::erro(format!("Não foi possível ler: {e}"))),
    }
}

fn secao_nfce(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoFiscal,
    pode_configurar: bool,
) {
    let f = &mut estado.nfce;
    let (e_serie, e_proximo, e_csc) = (
        f.erro_em("serie"),
        f.erro_em("proximo_numero"),
        f.erro_em("csc_id"),
    );
    let mut salvar = false;
    cartao(ui, |ui| {
        ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
            "NFC-e",
            "Nas vendas do PDV: ligada, cada venda finalizada vira NFC-e na hora e vai para a SEFAZ em segundo plano — a venda não espera. Sem internet, a nota espera na fila.",
        ));
        ui.add_space(Espaco::E12);
        if let Some(v) = Abas::nova(&[(true, "Emitir a cada venda"), (false, "Não emitir")])
            .selecionada(f.emitir)
            .id_salt("nfce-emitir")
            .mostrar(ui)
            .filter(|_| pode_configurar)
        {
            f.emitir = v;
        }
        ui.add_space(Espaco::E12);
        ui.add(Rotulo::sobrelinha("Peças da ordem de serviço"));
        ui.add_space(Espaco::E4);
        ui.add(
            Rotulo::apoio(
                "Ligada, faturar a OS já vem marcado para emitir a NFC-e das peças cobradas (a mão \
                 de obra sai na NFS-e). Em cada OS dá para desmarcar, e emitir depois pela OS.",
            )
            .quebravel(),
        );
        ui.add_space(Espaco::E4);
        if let Some(v) = Abas::nova(&[
            (true, "Emitir ao faturar a OS"),
            (false, "Só quando eu pedir"),
        ])
        .selecionada(f.emitir_nas_os)
        .id_salt("nfce-nas-os")
        .mostrar(ui)
        .filter(|_| pode_configurar)
        {
            f.emitir_nas_os = v;
        }
        ui.add_space(Espaco::E12);
        ui.columns(2, |c| {
            c[0].add(
                Campo::novo("Série", &mut f.serie)
                    .marcador("1")
                    .erro(e_serie),
            );
            c[1].add(
                Campo::novo("Próximo número", &mut f.proximo)
                    .marcador("1")
                    .erro(e_proximo),
            );
        });
        ui.add_space(Espaco::E4);
        ui.add(Rotulo::apoio(ultima_emitida(f.ultimo, &f.serie)).quebravel());
        ui.add_space(Espaco::E12);
        ui.columns(2, |c| {
            c[0].add(
                Campo::novo("Identificador do CSC", &mut f.csc_id)
                    .marcador("000001")
                    .erro(e_csc),
            );
            c[1].add(
                Campo::novo("Token do CSC", &mut f.csc_token)
                    .senha(true)
                    .marcador(if f.csc_cadastrado {
                        "guardado — deixe em branco para manter"
                    } else {
                        "o código da SEFAZ"
                    }),
            );
        });
        ui.add_space(Espaco::E4);
        ui.add(Rotulo::apoio(
            "O CSC é gerado no portal da SEFAZ do seu estado (um para homologação, outro para produção). O token fica cifrado nesta instalação.",
        ));
        ui.add_space(Espaco::E16);
        salvar = pode_configurar && ui.add(Botao::primario("Salvar NFC-e")).clicked();
    });
    if salvar {
        match salvar_nfce(motor, sessao, estado) {
            Ok(()) => notificar(
                ui.ctx(),
                Notificacao::sucesso("Configuração da NFC-e salva"),
            ),
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
}

fn secao_conexao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoFiscal,
    pode_configurar: bool,
) {
    let atual = estado
        .situacao
        .as_ref()
        .map_or(AmbienteFiscal::Homologacao, |s| s.ambiente);
    cartao(ui, |ui| {
        ui.add(Rotulo::titulo_secao("Conexão com a SEFAZ"));
        ui.add_space(Espaco::E12);
        ui.add(Rotulo::sobrelinha("Ambiente"));
        ui.add_space(Espaco::E4);
        if let Some(ambiente) = Abas::nova(&[
            (AmbienteFiscal::Homologacao, "Homologação"),
            (AmbienteFiscal::Producao, "Produção"),
        ])
        .selecionada(atual)
        .id_salt("fiscal-ambiente")
        .mostrar(ui)
        .filter(|a| pode_configurar && *a != atual)
        {
            match definir_ambiente(motor, sessao, estado, ambiente) {
                Ok(()) => notificar(ui.ctx(), Notificacao::sucesso("Ambiente fiscal trocado")),
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
        ui.add_space(Espaco::E4);
        ui.add(Rotulo::apoio(
            "Em homologação as notas não têm valor fiscal. Passe para produção depois de emitir notas de teste.",
        ));
        ui.add_space(Espaco::E16);
        ui.add(Rotulo::sobrelinha("Chave da API fiscal (sefaz-api)"));
        ui.add_space(Espaco::E4);
        let (api, da_empresa) = estado
            .situacao
            .as_ref()
            .map_or((false, false), |s| (s.api_fiscal, s.chave_da_empresa));
        ui.add(
            Rotulo::apoio(match (api, da_empresa) {
                (_, true) => "Guardada nesta empresa (cifrada). Deixe em branco para manter.",
                (true, false) => "Esta instalação já tem a chave (variável de ambiente).",
                (false, false) => {
                    "Sem a chave, só a NFS-e do padrão nacional sai: NFC-e, NF-e e a busca das \
                     notas de compra precisam dela."
                }
            })
            .quebravel(),
        );
        ui.add_space(Espaco::E4);
        ui.add(
            Campo::novo("Chave", &mut estado.chave_api)
                .senha(true)
                .marcador(if da_empresa {
                    "guardada"
                } else {
                    "a chave recebida do suporte"
                }),
        );
        ui.add_space(Espaco::E4);
        let mut chave = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    pode_configurar && !estado.chave_api.trim().is_empty(),
                    Botao::primario("Salvar chave").pequeno(),
                )
                .clicked()
            {
                chave = Some(Some(estado.chave_api.trim().to_owned()));
            }
            if da_empresa
                && ui
                    .add_enabled(pode_configurar, Botao::fantasma("Remover chave").pequeno())
                    .clicked()
            {
                chave = Some(None);
            }
        });
        if let Some(chave) = chave {
            match motor.executar(
                sessao,
                "fiscal.definir_chave_da_api.v1",
                &mod_fiscal::DefinirChaveDaApiFiscal { chave },
            ) {
                Ok(guardada) => {
                    estado.chave_api.clear();
                    estado.carregar(motor, sessao);
                    notificar(
                        ui.ctx(),
                        Notificacao::sucesso(if guardada {
                            "Chave da API fiscal guardada — teste a conexão"
                        } else {
                            "Chave da API fiscal removida"
                        }),
                    );
                }
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
        ui.add_space(Espaco::E16);
        if ui.add(Botao::secundario("Testar conexão")).clicked() {
            testar_conexao(motor, sessao, estado);
        }
        for (modelo, resultado) in &estado.teste {
            ui.add_space(Espaco::E8);
            ui.horizontal(|ui| {
                let nome = match modelo {
                    ModeloFiscal::Nfe => "NF-e",
                    ModeloFiscal::Nfce => "NFC-e",
                };
                ui.add(Rotulo::interface(nome));
                ui.add_space(Espaco::E8);
                match resultado {
                    Ok(s) if s.em_operacao => {
                        ui.add(Etiqueta::positiva("em operação").com_ponto());
                        ui.add(Rotulo::campo(format!("{} {}", s.codigo, s.motivo)));
                    }
                    Ok(s) => {
                        ui.add(Etiqueta::atencao("instável").com_ponto());
                        ui.add(Rotulo::campo(format!("{} {}", s.codigo, s.motivo)).quebravel());
                    }
                    Err(m) => {
                        ui.add(Etiqueta::negativa("falhou").com_ponto());
                        ui.add(Rotulo::campo(m.clone()).quebravel());
                    }
                }
            });
        }
    });
}

/// "Última emitida: nº 1.234 (série 1)" — para conferir antes de continuar a numeração de outro
/// sistema. Sem nota ainda, diz o que o próximo número quer dizer.
pub(crate) fn ultima_emitida(ultimo: Option<u64>, serie: &str) -> String {
    match ultimo {
        Some(n) => format!(
            "Última emitida por aqui: nº {n} (série {serie}). O próximo número precisa ser maior."
        ),
        None => "Nenhuma nota emitida por aqui nesta série. Vindo de outro sistema, ponha no \
                 próximo número o seguinte ao último que ele emitiu."
            .to_owned(),
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes_comum::motor_de_teste;

    fn pfx(nome: &str) -> Vec<u8> {
        let caminho = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../cardeal-fiscal/tests/dados")
            .join(nome);
        std::fs::read(caminho).expect("certificado de teste")
    }

    fn desenhar(motor: &Motor, sessao: &Sessao, estado: &mut EstadoFiscal) {
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    mostrar(ui, motor, sessao, estado);
                });
            });
        }
    }

    #[test]
    fn aba_fiscal_dados_certificado_ambiente_e_conexao() {
        let t = motor_de_teste();
        let (m, s) = (&t.motor, &t.sessao);
        let mut estado = EstadoFiscal::default();
        estado.carregar(m, s);
        assert!(!estado.situacao.as_ref().unwrap().pronta_para_emitir());
        // Abre no primeiro passo que falta: o certificado.
        assert_eq!(primeira_pendente(&estado), SecaoFiscal::Certificado);
        assert_eq!(
            estado_da_secao(&estado, SecaoFiscal::Dados).0,
            Tom::Negativo
        );
        assert_eq!(estado.nfce.ultimo, None, "nenhuma NFC-e emitida ainda");
        desenhar(m, s, &mut estado);

        // O código IBGE sai da cidade e da UF, sem digitar.
        estado.secao = Some(SecaoFiscal::Dados);
        estado.form.uf = Some(Uf::Rs);
        estado.form.municipio = "porto alegre".into();
        desenhar(m, s, &mut estado);
        assert_eq!(estado.form.codigo_municipio, "4314902");

        // Dados fiscais: o erro volta marcado no campo; corrigido, grava normalizado.
        estado.form = FormDadosFiscais {
            ie: "255.123.456".into(),
            cep: "123".into(),
            uf: Some(Uf::Sc),
            logradouro: "Rua das Flores".into(),
            numero: "100".into(),
            bairro: "Centro".into(),
            municipio: "Piratuba".into(),
            codigo_municipio: "4213104".into(),
            ..FormDadosFiscais::default()
        };
        assert!(salvar_dados(m, s, &mut estado).is_err());
        assert!(estado.erro_em("cep").is_some());
        estado.form.cep = "89667-000".into();
        salvar_dados(m, s, &mut estado).unwrap();
        assert_eq!(estado.form.cep, "89667000");
        assert_eq!(estado.form.ie, "255123456");
        assert!(estado.erro_dados.is_none());

        // Certificado: sem arquivo não instala; o de RC2 instala regravado e a senha some
        // do formulário.
        assert!(instalar(m, s, &mut estado).is_err());
        estado.arquivo = Some(("legado.pfx".into(), pfx("legado.pfx")));
        estado.senha = "errada".into();
        assert!(instalar(m, s, &mut estado)
            .unwrap_err()
            .mensagem
            .contains("senha"));
        estado.senha = "cardeal-teste".into();
        let c = instalar(m, s, &mut estado).unwrap();
        assert!(c.convertido);
        assert!(estado.senha.is_empty() && estado.arquivo.is_none());
        assert!(estado.situacao.as_ref().unwrap().pronta_para_emitir());

        // Conexão (fiscal simulado nos testes) e ambiente.
        testar_conexao(m, s, &mut estado);
        assert_eq!(estado.teste.len(), 2);
        assert!(estado
            .teste
            .iter()
            .all(|(_, r)| r.as_ref().is_ok_and(|s| s.em_operacao)));
        definir_ambiente(m, s, &mut estado, AmbienteFiscal::Producao).unwrap();
        assert_eq!(
            estado.situacao.as_ref().unwrap().ambiente,
            AmbienteFiscal::Producao
        );

        // NFC-e: sem token não liga; com token, liga e guarda (o token não volta para a tela).
        estado.nfce.emitir = true;
        estado.nfce.csc_id = "000001".into();
        assert!(salvar_nfce(m, s, &mut estado).is_err());
        assert!(estado.nfce.erro_em("csc_id").is_some());
        estado.nfce.csc_token = "TOKEN".into();
        estado.nfce.proximo = "abc".into();
        assert!(salvar_nfce(m, s, &mut estado).is_err());
        assert!(estado.nfce.erro_em("proximo_numero").is_some());
        estado.nfce.proximo = "10".into();
        salvar_nfce(m, s, &mut estado).unwrap();
        assert!(estado.nfce.emitir && estado.nfce.csc_cadastrado);
        assert!(estado.nfce.csc_token.is_empty());
        assert_eq!(estado.nfce.proximo, "10");

        // Com certificado, dados e CSC, os passos ficam prontos; cada um desenha.
        assert_eq!(
            estado_da_secao(&estado, SecaoFiscal::Certificado).0,
            Tom::Positivo
        );
        assert_eq!(
            estado_da_secao(&estado, SecaoFiscal::Dados).0,
            Tom::Positivo
        );
        assert_eq!(estado_da_secao(&estado, SecaoFiscal::Nfce).0, Tom::Positivo);
        for secao in SecaoFiscal::TODAS {
            estado.secao = Some(secao);
            desenhar(m, s, &mut estado);
        }

        // A aba desenha com certificado, no modo de troca e com o resultado do teste.
        testar_conexao(m, s, &mut estado);
        estado.trocando = true;
        estado.secao = Some(SecaoFiscal::Certificado);
        desenhar(m, s, &mut estado);
    }
}
