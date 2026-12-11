//! Tela de Configurações — empresa, fiscal, aparência e acesso.
//!
//! `nucleo`/`auth` não são módulos de despacho; esta tela fala com o motor direto
//! (`Motor::empresa_resumo`/`atualizar_empresa`/`usuarios`/`papeis`), como já fazem o
//! primeiro acesso e o login.

use cardeal_cliente::{EmpresaResumo, IdentidadeVisual, Motor, Sessao, UsuarioResumo};
use cardeal_ui::atoms::{Botao, Caixa, Rotulo};
use cardeal_ui::molecules::{dado, Abas, Campo, SeletorOpcao};
use cardeal_ui::organisms::{
    dialogo_confirmacao, notificar, ColunasCartoes, LayoutTela, Notificacao, Painel,
};
use cardeal_ui::tokens::{Espaco, Tema, TemaUi};
use eframe::egui;

mod grupo;
mod impressora;
mod papeis;
mod registro;
mod segundo_fator;
mod tetos;
mod usuarios;

const REGIMES: [&str; 4] = ["MEI", "SimplesNacional", "LucroPresumido", "LucroReal"];
const REGIME_ROTULO: [&str; 4] = ["MEI", "Simples Nacional", "Lucro Presumido", "Lucro Real"];

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Aba {
    #[default]
    Empresa,
    Fiscal,
    Impressao,
    Aparencia,
    Acesso,
    Registro,
    Backup,
}

/// Estado local da tela de Configurações.
#[derive(Default)]
pub struct EstadoTelaSettings {
    aba: Aba,
    empresa: Option<EmpresaResumo>,
    usuarios: Vec<UsuarioResumo>,
    papeis: papeis::EstadoPapeis,
    /// O teto de desconto de cada papel que vende.
    tetos: Vec<tetos::LinhaTeto>,
    razao: String,
    fantasia: String,
    regime: usize,
    erro: Option<String>,
    // Identidade para documentos (PDF de orçamento etc.).
    identidade: Option<IdentidadeVisual>,
    id_telefone: String,
    id_email: String,
    id_site: String,
    id_endereco: String,
    logo_tex: Option<egui::TextureHandle>,
    fiscal: crate::tela_fiscal::EstadoFiscal,
    /// A impressão do PDV, como gravada (`None` = sem o PDV ou sem permissão).
    impressao: Option<mod_pdv::ImpressaoPdv>,
    bobina: Option<mod_pdv::LarguraBobina>,
    imprimir_auto: bool,
    rodape: String,
    /// A impressora deste computador (não da empresa).
    impressora_local: impressora::EstadoImpressora,
    /// A verificação em duas etapas da pessoa da sessão.
    segundo_fator: segundo_fator::EstadoSegundoFator,
    /// Cadastrar, editar e a própria senha.
    equipe: usuarios::EstadoUsuarios,
    /// Os CNPJs do grupo.
    cnpjs: grupo::EstadoCnpjs,
    /// O cadastro de um CNPJ pedido no cartão (razão social, CNPJ) — quem é dono do motor o
    /// executa e chama [`EstadoTelaSettings::cnpj_adicionado`].
    pub pedido_cnpj: Option<(String, String)>,
    /// A restauração de uma cópia de segurança.
    restauracao: EstadoRestauracao,
    /// O registro de ações (a trilha de auditoria).
    registro: registro::EstadoRegistro,
    /// Se a sessão pode ver o registro de ações.
    ve_registro: bool,
}

/// Restaurar uma cópia: a escolha e a confirmação.
#[derive(Default)]
struct EstadoRestauracao {
    /// As cópias encontradas (lidas ao abrir a aba e depois de cada ação).
    copias: Option<Vec<crate::backup_local::Copia>>,
    escolhida: Option<usize>,
    /// Um arquivo escolhido fora da lista (outra pasta, outro computador).
    arquivo: Option<std::path::PathBuf>,
    /// O "tem certeza?" aberto, com a cópia que vai entrar.
    confirmar: Option<std::path::PathBuf>,
}

impl EstadoTelaSettings {
    /// Carrega empresa, usuários e papéis.
    pub fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        self.erro = None;
        match motor.empresa_resumo() {
            Ok(e) => {
                self.razao = e.razao_social.clone();
                self.fantasia = e.nome_fantasia.clone();
                self.regime = REGIMES.iter().position(|r| *r == e.regime).unwrap_or(1);
                self.empresa = Some(e);
            }
            Err(e) => self.erro = Some(e.mensagem),
        }
        self.usuarios = motor.usuarios().unwrap_or_default();
        self.papeis.carregar(motor, sessao);
        self.equipe.personalizados = self.papeis.personalizados();
        self.segundo_fator = segundo_fator::EstadoSegundoFator::carregar(motor, sessao);
        self.cnpjs = grupo::EstadoCnpjs::carregar(motor, sessao);
        self.tetos = tetos::carregar(motor, sessao);
        self.ve_registro = sessao.concede(registro::PERMISSAO);
        self.registro = registro::EstadoRegistro::carregar(motor, sessao);

        match motor.identidade_visual() {
            Ok(id) => {
                self.id_telefone = id.telefone.clone();
                self.id_email = id.email.clone();
                self.id_site = id.site.clone();
                self.id_endereco = id.endereco.clone();
                self.identidade = Some(id);
                self.logo_tex = None; // recarrega a textura no próximo desenho
            }
            Err(e) => self.erro = Some(e.mensagem),
        }
        if sessao.concede("fiscal.ver") {
            self.fiscal.carregar(motor, sessao);
        }
        self.impressao = motor
            .consultar(sessao, "pdv.impressao.v1", &mod_pdv::ImpressaoDoPdv)
            .ok();
        if let Some(i) = &self.impressao {
            self.bobina = Some(i.bobina);
            self.imprimir_auto = i.imprimir_ao_finalizar;
            self.rodape = i.rodape.clone().unwrap_or_default();
        }
    }

    /// O CNPJ pedido entrou no grupo: a lista se atualiza e o formulário fecha.
    pub fn cnpj_adicionado(&mut self, motor: &Motor, sessao: &Sessao) {
        self.cnpjs = grupo::EstadoCnpjs::carregar(motor, sessao);
    }

    /// Abre direto na aba Empresa (os primeiros passos levam para cá).
    pub fn abrir_empresa(&mut self, motor: &Motor, sessao: &Sessao) {
        self.aba = Aba::Empresa;
        self.carregar(motor, sessao);
    }

    /// Abre o diálogo de papel novo (a cena de demonstração `config-papel-novo`).
    #[cfg(feature = "demo")]
    pub fn abrir_papel_novo(&mut self) {
        self.papeis.abrir_novo();
    }

    /// Abre direto na aba Acesso (usuários e papéis).
    pub fn abrir_acesso(&mut self, motor: &Motor, sessao: &Sessao) {
        self.aba = Aba::Acesso;
        self.carregar(motor, sessao);
    }

    /// Abre direto na aba Impressão (a cena de demonstração `config-impressao`).
    #[cfg(feature = "demo")]
    pub fn abrir_impressao(&mut self, motor: &Motor, sessao: &Sessao) {
        self.aba = Aba::Impressao;
        self.carregar(motor, sessao);
    }

    /// Abre direto no Registro de ações (a cena de demonstração `config-registro`).
    #[cfg(feature = "demo")]
    pub fn abrir_registro(&mut self, motor: &Motor, sessao: &Sessao) {
        self.carregar(motor, sessao);
        if self.ve_registro {
            self.aba = Aba::Registro;
        }
    }

    /// Abre direto na aba Fiscal (o aviso do certificado na Visão geral leva para cá).
    pub fn abrir_fiscal(&mut self, motor: &Motor, sessao: &Sessao) {
        self.aba = Aba::Fiscal;
        self.carregar(motor, sessao);
    }

    /// Abre a aba Fiscal num passo (o assistente e a cena de demonstração das regras).
    pub fn abrir_fiscal_em(
        &mut self,
        motor: &Motor,
        sessao: &Sessao,
        secao: crate::tela_fiscal::SecaoFiscal,
    ) {
        self.abrir_fiscal(motor, sessao);
        self.fiscal.secao = Some(secao);
    }

    /// A cena com o diálogo de regra nova aberto.
    #[cfg_attr(not(feature = "demo"), allow(dead_code))]
    pub fn abrir_regra_nova(&mut self, motor: &Motor, sessao: &Sessao) {
        self.abrir_fiscal_em(motor, sessao, crate::tela_fiscal::SecaoFiscal::Regras);
        self.fiscal.regras.abrir_nova();
    }
}

/// Desenha a tela.
pub fn mostrar(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaSettings,
    tema: &mut Tema,
) {
    LayoutTela::nova("Configurações").mostrar_com_abas(
        ui,
        estado,
        abas,
        |_ui, _estado| {},
        |ui, estado| {
            if let Some(e) = &estado.erro {
                ui.add(cardeal_ui::molecules::MensagemErro::nova(e.clone()));
                ui.add_space(Espaco::E12);
            }
            match estado.aba {
                Aba::Empresa => secao_empresa(ui, motor, sessao, estado),
                Aba::Fiscal => crate::tela_fiscal::mostrar(ui, motor, sessao, &mut estado.fiscal),
                Aba::Impressao => secao_impressao(ui, motor, sessao, estado),
                Aba::Aparencia => secao_aparencia(ui, tema),
                Aba::Acesso => secao_acesso(ui, motor, sessao, estado),
                Aba::Registro => {
                    let mut atualizar = false;
                    Painel::novo().amplo().mostrar(ui, |ui| {
                        atualizar = registro::secao(ui, &mut estado.registro);
                    });
                    if atualizar {
                        estado.registro = registro::EstadoRegistro::carregar(motor, sessao);
                    }
                }
                Aba::Backup => secao_backup(ui, sessao, &mut estado.restauracao),
            }
        },
    );
}

fn abas(ui: &mut egui::Ui, estado: &mut EstadoTelaSettings) {
    let mut itens = vec![
        (Aba::Empresa, "Empresa"),
        (Aba::Fiscal, "Fiscal"),
        (Aba::Impressao, "Impressão"),
        (Aba::Aparencia, "Aparência"),
        (Aba::Acesso, "Usuários e acesso"),
    ];
    if estado.ve_registro {
        itens.push((Aba::Registro, "Registro de ações"));
    }
    itens.push((Aba::Backup, "Cópia de segurança"));
    if let Some(nova) = Abas::nova(&itens)
        .navegacao()
        .selecionada(estado.aba)
        .mostrar(ui)
    {
        estado.aba = nova;
    }
}

fn secao_empresa(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaSettings,
) {
    ColunasCartoes::nova(LARGURA_CARTAO).mostrar(
        ui,
        estado,
        |ui, estado| secao_dados_da_empresa(ui, motor, sessao, estado),
        |ui, estado| secao_identidade(ui, motor, sessao, estado),
    );
}

/// Os dados cadastrais da empresa e, depois, o grupo de CNPJs.
fn secao_dados_da_empresa(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaSettings,
) {
    let cnpj = estado
        .empresa
        .as_ref()
        .map_or_else(String::new, |e| e.cnpj.clone());

    cartao(ui, |ui| {
        ui.add(Rotulo::titulo_secao("Dados da empresa"));
        ui.add_space(Espaco::E12);
        ui.add(Campo::novo("Razão social", &mut estado.razao));
        ui.add_space(Espaco::E12);
        ui.add(Campo::novo("Nome fantasia", &mut estado.fantasia));
        ui.add_space(Espaco::E12);
        dado(ui, "CNPJ", &cnpj);
        ui.add_space(Espaco::E12);

        ui.add(Rotulo::campo("Regime tributário"));
        ui.add_space(Espaco::E4);
        let opcoes: Vec<(usize, &str)> = REGIME_ROTULO.iter().copied().enumerate().collect();
        if let Some(i) = Abas::nova(&opcoes)
            .selecionada(estado.regime)
            .id_salt("empresa-regime")
            .mostrar(ui)
        {
            estado.regime = i;
        }
        ui.add_space(Espaco::E16);
        if ui.add(Botao::primario("Salvar")).clicked() {
            match motor.atualizar_empresa(
                estado.razao.trim(),
                estado.fantasia.trim(),
                REGIMES[estado.regime],
            ) {
                Ok(()) => {
                    estado.carregar(motor, sessao);
                    notificar(
                        ui.ctx(),
                        Notificacao::sucesso("Dados da empresa atualizados"),
                    );
                }
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
    });
    // Os dados da empresa vêm primeiro (é o que se preenche); o grupo de CNPJs é raro.
    ui.add_space(Espaco::E16);
    let mut pedido = None;
    cartao(ui, |ui| {
        pedido = grupo::secao(ui, sessao, &mut estado.cnpjs);
    });
    if pedido.is_some() {
        estado.pedido_cnpj = pedido;
    }
}

fn secao_identidade(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaSettings,
) {
    garantir_textura_logo(ui, estado);

    cartao(ui, |ui| {
        ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
            "Identidade para documentos",
            "Aparece no cabeçalho do PDF de orçamento — e de qualquer documento futuro.",
        ));
        ui.add_space(Espaco::E12);

        ui.horizontal(|ui| {
            Painel::novo()
                .plano()
                .compacto()
                .largura(180.0)
                .mostrar(ui, |ui| {
                    ui.set_min_height(72.0);
                    ui.centered_and_justified(|ui| {
                        if let Some(tex) = &estado.logo_tex {
                            let size = tex.size_vec2();
                            let escala = (160.0 / size.x).min(64.0 / size.y).min(1.0);
                            ui.image((tex.id(), size * escala));
                        } else {
                            ui.add(Rotulo::campo("sem logo"));
                        }
                    });
                });
            ui.add_space(Espaco::E12);
            ui.vertical(|ui| {
                if ui.add(Botao::secundario("Escolher logo (PNG)…")).clicked() {
                    escolher_logo(ui.ctx(), motor, sessao, estado);
                }
                ui.add_space(Espaco::E4);
                if estado
                    .identidade
                    .as_ref()
                    .is_some_and(|i| i.logo_png.is_some())
                    && ui.add(Botao::fantasma("Remover logo")).clicked()
                {
                    match motor.definir_logo_empresa(None) {
                        Ok(()) => {
                            estado.carregar(motor, sessao);
                            notificar(ui.ctx(), Notificacao::sucesso("Logo removida"));
                        }
                        Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
                    }
                }
            });
        });

        ui.add_space(Espaco::E16);
        ui.columns(2, |c| {
            c[0].add(Campo::novo("Telefone", &mut estado.id_telefone).marcador("(31) 3333-4444"));
            c[1].add(Campo::novo("E-mail", &mut estado.id_email).marcador("contato@empresa.com"));
        });
        ui.add_space(Espaco::E12);
        ui.add(Campo::novo("Site", &mut estado.id_site).marcador("empresa.com.br"));
        ui.add_space(Espaco::E12);
        ui.add(
            Campo::novo(
                "Endereço (uma linha, para o documento)",
                &mut estado.id_endereco,
            )
            .marcador("Rua Exemplo, 100 — Centro, Cidade/UF"),
        );
        ui.add_space(Espaco::E16);
        if ui.add(Botao::primario("Salvar identidade")).clicked() {
            match motor.definir_contato_empresa(
                estado.id_telefone.trim(),
                estado.id_email.trim(),
                estado.id_site.trim(),
                estado.id_endereco.trim(),
            ) {
                Ok(()) => {
                    estado.carregar(motor, sessao);
                    notificar(ui.ctx(), Notificacao::sucesso("Identidade atualizada"));
                }
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
    });
}

fn escolher_logo(
    ctx: &egui::Context,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaSettings,
) {
    let Some(caminho) = rfd::FileDialog::new()
        .add_filter("Imagem PNG", &["png"])
        .pick_file()
    else {
        return;
    };
    let bytes = match std::fs::read(&caminho) {
        Ok(b) => b,
        Err(e) => {
            notificar(ctx, Notificacao::erro(format!("Não foi possível ler: {e}")));
            return;
        }
    };
    match motor.definir_logo_empresa(Some(&bytes)) {
        Ok(()) => {
            estado.carregar(motor, sessao);
            notificar(ctx, Notificacao::sucesso("Logo atualizada"));
        }
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

fn garantir_textura_logo(ui: &egui::Ui, estado: &mut EstadoTelaSettings) {
    if estado.logo_tex.is_some() {
        return;
    }
    let Some(bytes) = estado.identidade.as_ref().and_then(|i| i.logo_png.as_ref()) else {
        return;
    };
    let Ok(img) = image::load_from_memory(bytes) else {
        return;
    };
    let rgba = img.to_rgba8();
    let (w, h) = (rgba.width() as usize, rgba.height() as usize);
    let cor = egui::ColorImage::from_rgba_unmultiplied([w, h], rgba.as_raw());
    estado.logo_tex = Some(ui.ctx().load_texture(
        "logo-empresa",
        cor,
        egui::TextureOptions::LINEAR,
    ));
}

/// A impressão do PDV: a bobina, o comprovante automático e o rodapé.
fn secao_impressao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaSettings,
) {
    ColunasCartoes::nova(LARGURA_CARTAO).mostrar(
        ui,
        estado,
        |ui, estado| secao_impressao_pdv(ui, motor, sessao, estado),
        |ui, estado| {
            if estado.impressao.is_some() {
                let pode = sessao.concede("pdv.impressao.configurar");
                let bobina = crate::comprovante::bobina(estado.bobina.unwrap_or_default());
                cartao(ui, |ui| {
                    impressora::secao(ui, pode, bobina, &mut estado.impressora_local);
                });
            }
        },
    );
}

/// A bobina, a impressão automática e o rodapé do comprovante do PDV.
fn secao_impressao_pdv(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaSettings,
) {
    cartao(ui, |ui| {
        // A explicação fica no "?" (e o título alinha com o do cartão da impressora, ao lado).
        ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
            "Impressão do PDV",
            "O cupom fiscal (DANFCE) e o comprovante de venda saem nesta bobina. O comprovante \
             não é documento fiscal: serve de recibo para quem não emite NFC-e ou quer uma via \
             a mais.",
        ));
        ui.add_space(Espaco::E12);
        if estado.impressao.is_none() {
            ui.add(Rotulo::campo(
                "O PDV não está ativo para esta empresa (ou você não tem acesso a ele).",
            ));
            return;
        }
        ui.columns(2, |c| {
            SeletorOpcao::novo("Bobina", &mut estado.bobina)
                .opcao(mod_pdv::LarguraBobina::Mm80, "80 mm (a padrão)")
                .opcao(mod_pdv::LarguraBobina::Mm58, "58 mm (a mini)")
                .mostrar(&mut c[0]);
        });
        ui.add_space(Espaco::E8);
        ui.add(Caixa::nova(
            &mut estado.imprimir_auto,
            "Imprimir sozinho ao finalizar cada venda — o cupom fiscal quando a NFC-e sai; sem \
             NFC-e, o comprovante",
        ));
        ui.add_space(Espaco::E8);
        ui.add(
            Campo::novo("Rodapé do comprovante (opcional)", &mut estado.rodape)
                .marcador("Trocas em até 7 dias com este comprovante"),
        );
        ui.add_space(Espaco::E12);
        let pode = sessao.concede("pdv.impressao.configurar");
        if ui.add(Botao::primario("Salvar").habilitado(pode)).clicked() {
            let impressao = mod_pdv::ImpressaoPdv {
                bobina: estado.bobina.unwrap_or_default(),
                imprimir_ao_finalizar: estado.imprimir_auto,
                rodape: Some(estado.rodape.clone()),
            };
            let r: Result<(), _> = motor.executar(
                sessao,
                "pdv.definir_impressao.v1",
                &mod_pdv::DefinirImpressaoPdv { impressao },
            );
            match r {
                Ok(()) => {
                    estado.carregar(motor, sessao);
                    notificar(ui.ctx(), Notificacao::sucesso("Impressão salva"));
                }
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
    });
}

/// A cópia de segurança automática da base local ([`crate::backup_local`]).
fn secao_backup(ui: &mut egui::Ui, sessao: &Sessao, restauracao: &mut EstadoRestauracao) {
    cartao(ui, |ui| {
        ui.add(Rotulo::titulo_secao("Cópia de segurança"));
        ui.add_space(Espaco::E8);
        let Some(dados) = crate::backup_local::pasta_de_dados() else {
            ui.add(
                Rotulo::campo(
                    "Esta instalação usa o servidor: a cópia de segurança é feita por ele.",
                )
                .quebravel(),
            );
            return;
        };
        ui.add(
            Rotulo::apoio(
                "A base é copiada sozinha ao abrir o programa e a cada meia hora, quando algo \
                 mudou. A cópia no computador volta um erro; a da pasta externa (pendrive, HD \
                 externo ou a pasta do Google Drive) sobrevive se o computador estragar.",
            )
            .quebravel(),
        );
        ui.add_space(Espaco::E12);
        let situacao = crate::backup_local::situacao();
        dado(
            ui,
            "Última cópia",
            situacao
                .ultima_copia
                .as_deref()
                .unwrap_or("nenhuma nesta sessão (a base não mudou desde a anterior)"),
        );
        if let Some(e) = &situacao.erro {
            ui.add(cardeal_ui::molecules::MensagemErro::nova(e.clone()));
        }
        if let Some(livre) = situacao.pouco_espaco {
            ui.add(
                Rotulo::interface(format!(
                    "Pouco espaço no disco ({} livres): libere espaço — com o disco cheio a base \
                     não grava e a cópia não sai.",
                    crate::backup_local::em_gb(livre)
                ))
                .quebravel()
                .cor(ui.cores().negativo),
            );
        }
        dado(
            ui,
            "No computador",
            &crate::backup_local::pasta_local(&dados)
                .display()
                .to_string(),
        );
        let externa = crate::backup_local::pasta_externa(&dados);
        dado(
            ui,
            "Pasta externa",
            &externa.as_ref().map_or_else(
                || "nenhuma — escolha uma".to_owned(),
                |p| p.display().to_string(),
            ),
        );
        ui.add_space(Espaco::E12);
        let pode = sessao.concede("empresa.usuarios.gerenciar");
        ui.horizontal(|ui| {
            if ui
                .add(Botao::primario("Escolher pasta externa").habilitado(pode))
                .clicked()
            {
                if let Some(pasta) = rfd::FileDialog::new().pick_folder() {
                    match crate::backup_local::definir_pasta_externa(&dados, Some(&pasta)) {
                        Ok(()) => {
                            crate::backup_local::rodar_agora();
                            notificar(ui.ctx(), Notificacao::sucesso("Pasta externa escolhida"));
                        }
                        Err(e) => notificar(ui.ctx(), Notificacao::erro(e.to_string())),
                    }
                }
            }
            if externa.is_some()
                && ui
                    .add(Botao::fantasma("Parar de copiar para ela").habilitado(pode))
                    .clicked()
            {
                if let Err(e) = crate::backup_local::definir_pasta_externa(&dados, None) {
                    notificar(ui.ctx(), Notificacao::erro(e.to_string()));
                }
            }
            if ui.add(Botao::secundario("Copiar agora")).clicked() {
                let s = crate::backup_local::rodar_agora();
                match s.erro {
                    Some(e) => notificar(ui.ctx(), Notificacao::aviso(e)),
                    None => notificar(ui.ctx(), Notificacao::sucesso("Cópia em dia")),
                }
            }
        });
        ui.add_space(Espaco::E16);
        ui.add(Rotulo::sobrelinha("Chave do cofre"));
        ui.add_space(Espaco::E4);
        ui.add(
            Rotulo::apoio(
                "O certificado digital, o CSC e a chave da API fiscal ficam cifrados com a chave \
                 do cofre, que não vai na cópia (quem pegasse a pasta levaria o certificado). \
                 Guarde uma cópia dela num lugar separado — sem ela, a base restaurada em outro \
                 computador abre, mas esses três precisam ser cadastrados de novo.",
            )
            .quebravel(),
        );
        ui.add_space(Espaco::E8);
        if ui
            .add(Botao::secundario("Salvar a chave do cofre…").habilitado(pode))
            .clicked()
        {
            if let Some(destino) = rfd::FileDialog::new()
                .set_file_name("cofre.chave")
                .save_file()
            {
                match crate::backup_local::salvar_chave_do_cofre(&dados, &destino) {
                    Ok(()) => notificar(ui.ctx(), Notificacao::sucesso("Chave do cofre salva")),
                    Err(e) => notificar(
                        ui.ctx(),
                        Notificacao::erro("Não deu para salvar a chave").detalhe(e.to_string()),
                    ),
                }
            }
        }
        ui.add_space(Espaco::E16);
        secao_restaurar(ui, &dados, pode, restauracao);
    });
}

/// Voltar a base a uma cópia: confere a cópia agora e troca na próxima vez que o programa
/// abrir (`backup_local::agendar_restauracao`) — a base em uso fica guardada, não é apagada.
fn secao_restaurar(
    ui: &mut egui::Ui,
    dados: &std::path::Path,
    pode: bool,
    estado: &mut EstadoRestauracao,
) {
    ui.add(Rotulo::sobrelinha("Restaurar uma cópia"));
    ui.add_space(Espaco::E4);
    if crate::backup_local::restauracao_agendada(dados) {
        ui.add(
            Rotulo::interface(
                "Restauração agendada: feche o programa e abra de novo para a cópia entrar no \
                 lugar da base. O que for feito até lá se perde (a base de agora fica guardada \
                 na pasta do backup).",
            )
            .quebravel()
            .cor(ui.cores().atencao),
        );
        ui.add_space(Espaco::E8);
        ui.horizontal(|ui| {
            if ui.add(Botao::primario("Fechar o programa agora")).clicked() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if ui.add(Botao::fantasma("Desistir da restauração")).clicked() {
                crate::backup_local::desistir_da_restauracao(dados);
                notificar(ui.ctx(), Notificacao::info("Restauração cancelada"));
            }
        });
        return;
    }
    ui.add(
        Rotulo::apoio(
            "Volta a base inteira ao momento da cópia — tudo o que foi feito depois dela some. \
             A cópia é conferida antes e a base de agora fica guardada na pasta do backup.",
        )
        .quebravel(),
    );
    ui.add_space(Espaco::E8);
    let copias = estado
        .copias
        .get_or_insert_with(|| crate::backup_local::copias_disponiveis(dados));
    if copias.is_empty() && estado.arquivo.is_none() {
        ui.add(Rotulo::apoio("Nenhuma cópia encontrada ainda.").quebravel());
    } else if !copias.is_empty() {
        SeletorOpcao::novo("Cópia", &mut estado.escolhida)
            .placeholder("Escolha a cópia")
            .opcoes(
                copias
                    .iter()
                    .enumerate()
                    .map(|(i, c)| (i, c.descricao.clone())),
            )
            .mostrar(ui);
    }
    if let Some(a) = &estado.arquivo {
        dado(ui, "Arquivo escolhido", &a.display().to_string());
    }
    ui.add_space(Espaco::E8);
    let alvo = estado.arquivo.clone().or_else(|| {
        estado
            .escolhida
            .and_then(|i| copias.get(i))
            .map(|c| c.caminho.clone())
    });
    ui.horizontal(|ui| {
        if ui
            .add(Botao::destrutivo("Restaurar esta cópia…").habilitado(pode && alvo.is_some()))
            .clicked()
        {
            estado.confirmar.clone_from(&alvo);
        }
        if ui
            .add(Botao::secundario("Outro arquivo…").habilitado(pode))
            .clicked()
        {
            if let Some(f) = rfd::FileDialog::new()
                .add_filter("Cópia do Lunno", &["zst", "db"])
                .pick_file()
            {
                estado.arquivo = Some(f);
            }
        }
        if ui.add(Botao::fantasma("Atualizar a lista")).clicked() {
            estado.copias = None;
        }
    });
    if let Some(copia) = estado.confirmar.clone() {
        let r = dialogo_confirmacao(
            ui.ctx(),
            "Restaurar a cópia?",
            "A base volta ao momento desta cópia: o que foi feito depois dela some. A base de \
             agora fica guardada na pasta do backup. A troca acontece ao fechar e abrir o \
             programa.",
            "Restaurar",
        );
        if r.confirmado {
            match crate::backup_local::agendar_restauracao(dados, &copia) {
                Ok(()) => notificar(
                    ui.ctx(),
                    Notificacao::sucesso("Cópia conferida e pronta")
                        .detalhe("Feche o programa e abra de novo para ela entrar."),
                ),
                Err(e) => notificar(
                    ui.ctx(),
                    Notificacao::erro("Esta cópia não pode ser restaurada").detalhe(e),
                ),
            }
        }
        if r.fechar {
            estado.confirmar = None;
        }
    }
}

fn secao_aparencia(ui: &mut egui::Ui, tema: &mut Tema) {
    cartao(ui, |ui| {
        ui.add(Rotulo::titulo_secao("Tema"));
        ui.add_space(Espaco::E12);
        for (opcao, rot, desc) in [
            (Tema::Claro, "Claro", "Padrão — ambientes bem iluminados."),
            (
                Tema::Escuro,
                "Escuro",
                "Recomendado para terminais de PDV em baixa luz.",
            ),
        ] {
            let sel = *tema == opcao;
            ui.horizontal(|ui| {
                let b = if sel {
                    Botao::primario(rot)
                } else {
                    Botao::secundario(rot)
                };
                if ui.add(b).clicked() {
                    *tema = opcao;
                }
                ui.add_space(Espaco::E12);
                ui.add(Rotulo::campo(desc));
            });
            ui.add_space(Espaco::E8);
        }
        ui.add_space(Espaco::E4);
        ui.add(Rotulo::apoio(
            "A escolha vale para este computador e é lembrada entre sessões (Ctrl+Shift+D alterna rápido).",
        ));
    });
}

fn secao_acesso(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaSettings,
) {
    ColunasCartoes::nova(LARGURA_CARTAO).mostrar(
        ui,
        estado,
        |ui, estado| secao_equipe(ui, motor, sessao, estado),
        |ui, estado| {
            cartao(ui, |ui| {
                segundo_fator::secao(ui, motor, sessao, &mut estado.segundo_fator);
            });
            ui.add_space(Espaco::E16);
            cartao(ui, |ui| {
                usuarios::secao_minha_senha(ui, motor, sessao, &mut estado.equipe);
            });
        },
    );
}

/// Quem usa o sistema, os papéis e o teto de desconto de cada papel.
fn secao_equipe(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    estado: &mut EstadoTelaSettings,
) {
    let mut recarregar = false;
    cartao(ui, |ui| {
        recarregar = usuarios::secao(ui, motor, sessao, &mut estado.equipe, &estado.usuarios);
    });
    if recarregar {
        estado.usuarios = motor.usuarios().unwrap_or_default();
    }
    ui.add_space(Espaco::E16);
    let mut papeis_mudaram = false;
    cartao(ui, |ui| {
        papeis_mudaram = papeis::secao(ui, motor, sessao, &mut estado.papeis);
    });
    if papeis_mudaram {
        estado.equipe.personalizados = estado.papeis.personalizados();
        estado.usuarios = motor.usuarios().unwrap_or_default();
        estado.tetos = tetos::carregar(motor, sessao);
    }
    ui.add_space(Espaco::E16);
    let mut gravou = false;
    cartao(ui, |ui| {
        gravou = tetos::secao(ui, motor, sessao, &mut estado.tetos)
    });
    if gravou {
        estado.tetos = tetos::carregar(motor, sessao);
    }
    ui.add_space(Espaco::E12);
    ui.add(Rotulo::apoio(
        "O teto de desconto de cada papel se ajusta acima; um papel novo começa com o do papel de fábrica de onde veio.",
    ));
}

/// A largura de um cartão de ajustes: confortável para um formulário, sem esticar o campo.
const LARGURA_CARTAO: f32 = 680.0;

fn cartao(ui: &mut egui::Ui, conteudo: impl FnOnce(&mut egui::Ui)) {
    Painel::novo()
        .amplo()
        .largura(LARGURA_CARTAO)
        .mostrar(ui, conteudo);
}
