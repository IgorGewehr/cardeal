//! O aplicativo desktop do Cardeal. Ver `docs/12-ui-ux.md`.
//!
//! Shell com sidebar agrupada sobre o design system Rubro — login real
//! (`cardeal_cliente::Motor`, monoposto). Navegação: Comercial (Vendas, Clientes),
//! Suprimentos (Estoque, Compras), Serviços (OS), Financeiro. Cada tela abre na lista
//! inteira; criar/ver um item acontece num `Dialogo` (regra de UI do projeto). Telas com UI:
//! Ordens de Serviço e Estoque; as demais mostram `tela_em_construcao` (backend já responde).

// No Windows, o build de release é um app de janela: sem isso, abrir o Cardeal pelo atalho
// abria junto uma janela preta de console. O build de desenvolvimento continua de console, para
// os logs aparecerem no terminal do `cargo run`.
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

#[cfg(test)]
mod aceite_equipe;
mod assistente;
mod aviso_defasados;
mod backup_local;
mod central_relatorios;
mod compras_fundo;
mod comprovante;
mod consultor;
mod danfce;
mod danfe;
mod danfse;
mod decomposicao;
#[cfg(feature = "demo")]
mod demo_app;
mod diagnostico;
mod fiscal_fundo;
mod fundo;
mod importacao_planilha;
mod impressora;
mod login;
mod maquina;
mod pagamento;
mod pessoa;
mod primeiros_passos;
mod recorte_estrutura;
mod relatorio;
mod sped;
mod tela_agenda;
mod tela_clientes;
mod tela_compras;
mod tela_estoque;
mod tela_financeiro;
mod tela_fiscal;
mod tela_notas;
mod tela_notas_nfse;
mod tela_orcamentos;
mod tela_os;
mod tela_pdv;
mod tela_settings;
mod tela_vendas;
mod telefone;
#[cfg(test)]
mod testes_comum;
#[cfg(test)]
mod testes_glifos;

use std::path::PathBuf;

use cardeal_cliente::atualizador::{self, ResultadoAplicacao, VersaoDisponivel};
use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::Id;
use cardeal_modkit::Icone;
use cardeal_ui::atoms::{Botao, BotaoChevron, Divisor, Rotulo};
use cardeal_ui::molecules::Campo;
use cardeal_ui::organisms::{
    dialogo_confirmacao_primaria, notificar, AcaoDaBarra, Cartao, Dialogo, ItemComando,
    ItemSidebar, Janela, Notificacao, Notificacoes, PaletaComandos, Sidebar,
};
use cardeal_ui::tokens::{instalar_estilo, instalar_fontes, Espaco, Tema};
use eframe::egui;

/// Diretório de dados persistente do app, por plataforma.
///
/// Antes disto caía em `std::env::temp_dir()` fora do Windows (a variável `APPDATA` só
/// existe lá) — no Linux isso é tipicamente `/tmp`, que `systemd-tmpfiles` limpa
/// periodicamente e sempre no reboot. Resultado: toda OS/venda/financeiro do usuário seria
/// apagada no próximo reinício da máquina. Escrito à mão (em vez de puxar a crate `dirs`)
/// porque são só três `cfg` e o projeto evita dependência nova quando ~15 linhas resolvem.
fn diretorio_de_dados() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        // Convenção do Windows: dados de app não-roaming ficam sob `%APPDATA%\<App>`.
        let base = std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
        pasta_do_app(&base, "Lunno", "Cardeal")
    }
    #[cfg(target_os = "macos")]
    {
        // Convenção do macOS: `~/Library/Application Support/<App>`.
        let base = dirs_home().unwrap_or_else(std::env::temp_dir);
        pasta_do_app(
            &base.join("Library/Application Support"),
            "Lunno",
            "Cardeal",
        )
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        // XDG Base Directory: `$XDG_DATA_HOME/cardeal`, ou `~/.local/share/cardeal` se a
        // variável não estiver definida — sobrevive a reboot, não é limpo por tmpfiles.
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs_home().map(|h| h.join(".local/share")))
            .unwrap_or_else(std::env::temp_dir);
        base.join("cardeal")
    }
}

/// A pasta do app dentro de `base`: a do nome atual (`nova`), salvo quando só existe a base de
/// antes da troca de nome (`antiga`, com `cardeal.db` dentro) — quem já usava o app como
/// Cardeal continua com os mesmos dados depois que ele passou a se chamar Lunno.
#[cfg(any(target_os = "windows", target_os = "macos"))]
fn pasta_do_app(base: &std::path::Path, nova: &str, antiga: &str) -> PathBuf {
    let (nova, antiga) = (base.join(nova), base.join(antiga));
    if !nova.exists() && antiga.join("cardeal.db").exists() {
        antiga
    } else {
        nova
    }
}

/// `$HOME` do usuário atual, quando definido.
#[cfg(not(target_os = "windows"))]
fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

fn caminho_da_base() -> PathBuf {
    let dir = diretorio_de_dados();
    let _ = std::fs::create_dir_all(&dir);
    dir.join("cardeal.db")
}

/// Bytes do PNG mestre da marca (a lua do Lunno, ver `assets/marca/`) — embutidos no binário,
/// decodificados uma vez no boot: ícone da janela, barra de título e login.
pub(crate) const LOGO_PNG: &[u8] = include_bytes!("../../../assets/marca/lunno-icone-256.png");

fn icone_janela() -> egui::IconData {
    let img = image::load_from_memory(LOGO_PNG)
        .expect("assets/marca/lunno-icone-256.png deve ser um PNG válido")
        .to_rgba8();
    let (largura, altura) = img.dimensions();
    egui::IconData {
        rgba: img.into_raw(),
        width: largura,
        height: altura,
    }
}

fn main() -> eframe::Result<()> {
    // `--versao`: imprime a versão e sai, sem abrir janela nem a base. É o que o ensaio do
    // instalador (CI) e o suporte usam para conferir o que está instalado.
    if std::env::args().any(|a| a == "--versao") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let pasta_logs = diagnostico::iniciar(&diretorio_de_dados());
    atualizador::limpar_sobras_da_atualizacao();
    #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
    let mut opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Lunno")
            // Wayland identifica a janela pelo `app_id` (não por WM_CLASS, coisa de X11) —
            // sem isso o GNOME Shell não acha o `.desktop` correspondente e mostra a janela
            // como "Desconhecido" com um ícone genérico na barra/dash, em vez do nome e ícone
            // do Cardeal. Precisa bater com `StartupWMClass`/o nome do arquivo em
            // `packaging/linux/cardeal-desktop.desktop` (ver docs/build/empacotamento.md).
            .with_app_id("cardeal-desktop")
            .with_inner_size([1200.0, 800.0])
            .with_min_inner_size([800.0, 480.0])
            .with_icon(icone_janela())
            // Sem decoração nativa: `barra_titulo` desenha a própria barra (arrastar,
            // minimizar/maximizar/fechar) e a janela ganha cantos arredondados de verdade —
            // precisa de `with_transparent` para a curva do canto virar recorte real (o
            // compositor mostra o que está atrás em vez de um canto quadrado preto).
            .with_decorations(false)
            .with_transparent(true),
        ..eframe::NativeOptions::default()
    };
    // Windows: Vulkan ou DirectX 12, nunca o OpenGL. Num notebook com Intel
    // UHD 630 (driver OpenGL de 2019) e NVIDIA: o wgpu, ao procurar placas, inicializa também o
    // OpenGL, e o `ig9icd64.dll` da Intel derruba o app na partida (0xC0000005) — antes de
    // qualquer tela. `WGPU_BACKEND` continua valendo para forçar outro numa máquina específica.
    #[cfg(target_os = "windows")]
    {
        use eframe::egui_wgpu::wgpu;
        opcoes.wgpu_options.supported_backends = wgpu::util::backend_bits_from_env()
            .unwrap_or(wgpu::Backends::VULKAN | wgpu::Backends::DX12);
    }
    let resultado = eframe::run_native(
        "Lunno",
        opcoes,
        Box::new(|cc| {
            instalar_fontes(&cc.egui_ctx);
            instalar_estilo(&cc.egui_ctx, Tema::Claro);
            egui_extras::install_image_loaders(&cc.egui_ctx);
            Ok(Box::new(App::novo(&cc.egui_ctx)))
        }),
    );
    if let Err(erro) = &resultado {
        diagnostico::avisar_falha_na_partida(&pasta_logs, &erro.to_string());
    }
    resultado
}

/// O aviso de disco quase cheio já saiu nesta sessão.
static AVISOU_DISCO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Altura da barra de título desenhada à mão (ver [`barra_titulo`]).
const ALTURA_BARRA_TITULO: f32 = 40.0;
/// Raio dos cantos da janela — aplicado na barra de título (topo) e no rodapé da sidebar/
/// painel central (ver `update`), já que a janela roda sem decoração nativa.
const RAIO_JANELA: f32 = 10.0;

/// O shell da janela sem decoração nativa (barra de título e molduras): `cardeal-ui::Janela`.
const JANELA: Janela = Janela::nova(RAIO_JANELA, ALTURA_BARRA_TITULO);
/// Faixa nas bordas em que o cursor vira seta de redimensionar e arrastar inicia
/// `ViewportCommand::BeginResize` — sem decoração nativa, o compositor não oferece isso mais
/// de graça (`docs/12-ui-ux.md`).
const FAIXA_REDIMENSIONAR: f32 = 6.0;

/// Detecta a borda/canto sob o cursor, a até [`FAIXA_REDIMENSIONAR`] px, e inicia o resize
/// nativo da janela (`ViewportCommand::BeginResize`) se o botão esquerdo acabou de ser
/// pressionado ali — chamado uma vez por quadro, antes de qualquer painel reivindicar o
/// ponteiro, senão um clique dentro da sidebar/conteúdo perto da borda seria interpretado
/// como redimensionar.
fn tratar_redimensionar_pela_borda(ctx: &egui::Context) {
    use egui::{CursorIcon, ResizeDirection as Dir};

    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let rect = ctx.screen_rect();
    let (perto_e, perto_d) = (
        pos.x - rect.left() < FAIXA_REDIMENSIONAR,
        rect.right() - pos.x < FAIXA_REDIMENSIONAR,
    );
    let (perto_c, perto_b) = (
        pos.y - rect.top() < FAIXA_REDIMENSIONAR,
        rect.bottom() - pos.y < FAIXA_REDIMENSIONAR,
    );

    let direcao = match (perto_e, perto_d, perto_c, perto_b) {
        (true, _, true, _) => Some(Dir::NorthWest),
        (_, true, true, _) => Some(Dir::NorthEast),
        (true, _, _, true) => Some(Dir::SouthWest),
        (_, true, _, true) => Some(Dir::SouthEast),
        (true, ..) => Some(Dir::West),
        (_, true, ..) => Some(Dir::East),
        (_, _, true, _) => Some(Dir::North),
        (_, _, _, true) => Some(Dir::South),
        _ => None,
    };
    let Some(direcao) = direcao else { return };

    let cursor = match direcao {
        Dir::North | Dir::South => CursorIcon::ResizeVertical,
        Dir::East | Dir::West => CursorIcon::ResizeHorizontal,
        Dir::NorthEast | Dir::SouthWest => CursorIcon::ResizeNeSw,
        Dir::NorthWest | Dir::SouthEast => CursorIcon::ResizeNwSe,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary)) {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direcao));
    }
}

/// A área selecionada na sidebar, quando autenticado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Area {
    Inicio,
    Pdv,
    Vendas,
    Clientes,
    Estoque,
    Compras,
    Os,
    Agenda,
    Financeiro,
    Fiscal,
    Configuracoes,
}

impl Area {
    /// A área de relatórios que o cabeçalho desta tela abre (nem toda tela tem).
    const fn relatorios(self) -> Option<central_relatorios::AreaRelatorio> {
        use central_relatorios::AreaRelatorio as R;
        match self {
            Self::Vendas => Some(R::Vendas),
            Self::Estoque => Some(R::Estoque),
            Self::Compras => Some(R::Compras),
            Self::Os => Some(R::Os),
            Self::Financeiro => Some(R::Financeiro),
            _ => None,
        }
    }

    const fn id(self) -> &'static str {
        match self {
            Self::Inicio => "inicio",
            Self::Pdv => "pdv",
            Self::Vendas => "vendas",
            Self::Clientes => "clientes",
            Self::Estoque => "estoque",
            Self::Compras => "compras",
            Self::Os => "os",
            Self::Agenda => "agenda",
            Self::Financeiro => "financeiro",
            Self::Fiscal => "fiscal",
            Self::Configuracoes => "configuracoes",
        }
    }

    fn de_id(id: &str) -> Self {
        match id {
            "inicio" => Self::Inicio,
            "pdv" => Self::Pdv,
            "vendas" => Self::Vendas,
            "clientes" => Self::Clientes,
            "compras" => Self::Compras,
            "os" => Self::Os,
            "agenda" => Self::Agenda,
            "financeiro" => Self::Financeiro,
            "fiscal" => Self::Fiscal,
            "configuracoes" => Self::Configuracoes,
            _ => Self::Estoque,
        }
    }
}

const ITENS_PALETA: &[ItemComando] = &[
    ItemComando {
        id: "pdv",
        rotulo: "PDV — Frente de caixa",
        grupo: "Ir para",
    },
    ItemComando {
        id: "vendas",
        rotulo: "Vendas",
        grupo: "Ir para",
    },
    ItemComando {
        id: "clientes",
        rotulo: "Pessoas",
        grupo: "Ir para",
    },
    ItemComando {
        id: "estoque",
        rotulo: "Estoque",
        grupo: "Ir para",
    },
    ItemComando {
        id: "compras",
        rotulo: "Compras",
        grupo: "Ir para",
    },
    ItemComando {
        id: "os",
        rotulo: "Ordens de Serviço",
        grupo: "Ir para",
    },
    ItemComando {
        id: "agenda",
        rotulo: "Agenda",
        grupo: "Ir para",
    },
    ItemComando {
        id: "financeiro",
        rotulo: "Financeiro",
        grupo: "Ir para",
    },
    ItemComando {
        id: "fiscal",
        rotulo: "Notas fiscais",
        grupo: "Ir para",
    },
    ItemComando {
        id: "primeiros-passos",
        rotulo: "Primeiros passos — o que falta para operar",
        grupo: "Ação",
    },
    ItemComando {
        id: "tema",
        rotulo: "Alternar tema (claro/escuro)",
        grupo: "Ação",
    },
    ItemComando {
        id: "verificar-atualizacoes",
        rotulo: "Verificar atualizações",
        grupo: "Ação",
    },
    ItemComando {
        id: "instalar-atualizacao",
        rotulo: "Baixar e instalar atualização",
        grupo: "Ação",
    },
    ItemComando {
        id: "pasta-registros",
        rotulo: "Abrir a pasta de registros (para o suporte)",
        grupo: "Ação",
    },
];

const GRUPOS_SIDEBAR: &[cardeal_ui::organisms::GrupoSidebar<'static>] = &[
    cardeal_ui::organisms::GrupoSidebar {
        titulo: None,
        itens: &[ItemSidebar {
            id: "inicio",
            icone: Icone::Pulso,
            rotulo: "Visão geral",
            badge: None,
        }],
    },
    cardeal_ui::organisms::GrupoSidebar {
        titulo: Some("Comercial"),
        itens: &[
            ItemSidebar {
                id: "pdv",
                icone: Icone::Caixa,
                rotulo: "PDV",
                badge: None,
            },
            ItemSidebar {
                id: "vendas",
                icone: Icone::Carrinho,
                rotulo: "Vendas",
                badge: None,
            },
            ItemSidebar {
                id: "clientes",
                icone: Icone::Pessoas,
                rotulo: "Pessoas",
                badge: None,
            },
        ],
    },
    cardeal_ui::organisms::GrupoSidebar {
        titulo: Some("Suprimentos"),
        itens: &[
            ItemSidebar {
                id: "estoque",
                icone: Icone::Estoque,
                rotulo: "Estoque",
                badge: None,
            },
            ItemSidebar {
                id: "compras",
                icone: Icone::Nota,
                rotulo: "Compras",
                badge: None,
            },
        ],
    },
    cardeal_ui::organisms::GrupoSidebar {
        titulo: Some("Serviços"),
        itens: &[
            ItemSidebar {
                id: "os",
                icone: Icone::Ferramenta,
                rotulo: "Ordens de Serviço",
                badge: None,
            },
            ItemSidebar {
                id: "agenda",
                icone: Icone::Agenda,
                rotulo: "Agenda",
                badge: None,
            },
        ],
    },
    cardeal_ui::organisms::GrupoSidebar {
        titulo: Some("Financeiro"),
        itens: &[
            ItemSidebar {
                id: "financeiro",
                icone: Icone::Dinheiro,
                rotulo: "Financeiro",
                badge: None,
            },
            ItemSidebar {
                id: "fiscal",
                icone: Icone::Nota,
                rotulo: "Notas fiscais",
                badge: None,
            },
        ],
    },
];

/// Tudo que a sessão autenticada carrega.
struct EstadoAutenticado {
    sessao: Sessao,
    area: Area,
    pdv: tela_pdv::EstadoTelaPdv,
    settings: tela_settings::EstadoTelaSettings,
    os: tela_os::EstadoTelaOs,
    estoque: tela_estoque::EstadoTelaEstoque,
    clientes: tela_clientes::EstadoTelaClientes,
    financeiro: tela_financeiro::EstadoTelaFinanceiro,
    vendas: tela_vendas::EstadoTelaVendas,
    compras: tela_compras::EstadoTelaCompras,
    agenda: tela_agenda::EstadoTelaAgenda,
    notas: tela_notas::EstadoNotas,
    /// Os CNPJs do grupo em que a pessoa entra (com mais de um, a barra lateral troca).
    empresas: Vec<cardeal_cliente::EmpresaDoGrupo>,
    /// A configuração inicial em andamento (a faixa no alto das Configurações).
    assistente: Option<assistente::EstadoAssistente>,
    /// O diálogo de relatórios da área aberta (botão "Relatórios" do cabeçalho).
    relatorios: Option<central_relatorios::CentralRelatorios>,
    consultor: Option<consultor::Consultor>,
}

impl EstadoAutenticado {
    /// O nome do CNPJ da sessão.
    fn nome_da_empresa(&self, motor: &Motor) -> Option<String> {
        let atual = motor.empresa_da_sessao(&self.sessao)?;
        self.empresas
            .iter()
            .find(|e| e.id == atual)
            .map(|e| e.nome.clone())
    }

    /// Leva o app à cena pedida pela demo (`demo_app`).
    #[cfg(feature = "demo")]
    fn preparar_demo(&mut self, motor: &Motor, cena: &str) {
        let s = &self.sessao;
        if cena == "cliente" {
            self.area = Area::Clientes;
            self.clientes.preparar_demo(motor, s);
            return;
        }
        if cena == "vendas-nfe" {
            self.area = Area::Vendas;
            tela_vendas::exemplo::preparar_demo_nfe(&mut self.vendas, motor, s);
            return;
        }
        if cena == "vendas-nova" {
            self.area = Area::Vendas;
            self.vendas.preparar_demo_nova(motor, s);
            return;
        }
        if cena == "vendas" {
            self.area = Area::Vendas;
            self.vendas.carregar(motor, s);
            return;
        }
        // `compras-devolucoes`, e com um diálogo aberto: `-ficha`, `-nova`.
        if let Some(abrir) = cena.strip_prefix("compras-devolucoes") {
            self.area = Area::Compras;
            self.compras
                .preparar_demo_devolucoes(motor, s, abrir.trim_start_matches('-'));
            return;
        }
        if cena == "compras-fornecedores" {
            self.area = Area::Compras;
            self.compras.preparar_demo_fornecedores(motor, s);
            return;
        }
        if cena == "compras-pedidos" {
            self.area = Area::Compras;
            self.compras.preparar_demo_pedidos(motor, s);
            return;
        }
        if cena == "compras" {
            self.area = Area::Compras;
            self.compras.carregar(motor, s);
            return;
        }
        if cena == "notas-devolucao" {
            self.compras.preparar_demo_devolucoes(motor, s, "");
            if let Some(doc) = self.compras.primeira_nfe_de_devolucao() {
                self.area = Area::Fiscal;
                self.notas.abrir_documento(motor, s, doc);
            }
            return;
        }
        if cena == "notas" {
            // As devoluções de compra semeiam uma NF-e rejeitada: a lista tem o que mostrar.
            self.compras.preparar_demo_devolucoes(motor, s, "");
            self.area = Area::Fiscal;
            self.notas.carregar(motor, s);
            return;
        }
        if cena == "notas-nfse" {
            tela_notas_nfse::preparar_demo(motor, s);
            self.area = Area::Fiscal;
            self.notas.tipo = tela_notas::TipoDeNota::Servico;
            self.notas.carregar(motor, s);
            return;
        }
        // `pdv-venda`, `pdv-pagamento-troco`…: os cenários fictícios de `tela_pdv::demo`.
        if let Some(e) = cena.strip_prefix("pdv-").and_then(tela_pdv::demo::estado) {
            self.area = Area::Pdv;
            self.pdv = e;
            return;
        }
        if cena == "pdv" {
            self.area = Area::Pdv;
            self.pdv.carregar(motor, s);
            return;
        }
        if cena == "assistente" || cena == "assistente-certificado" {
            self.area = Area::Configuracoes;
            let mut a = assistente::EstadoAssistente::default();
            if cena == "assistente-certificado" {
                a.responder_notas(true);
            }
            abrir_passo(self, motor, a.passo);
            self.assistente = Some(a);
            return;
        }
        // `relatorios-vendas`, `relatorios-os-2`…: o diálogo de relatórios da área, no relatório n.
        if let Some(resto) = cena.strip_prefix("relatorios-") {
            let (nome, n) = resto
                .rsplit_once('-')
                .and_then(|(a, n)| n.parse::<usize>().ok().map(|n| (a, n)))
                .unwrap_or((resto, 0));
            let (area, rel) = match nome {
                "vendas" => (Area::Vendas, central_relatorios::AreaRelatorio::Vendas),
                "estoque" => (Area::Estoque, central_relatorios::AreaRelatorio::Estoque),
                "compras" => (Area::Compras, central_relatorios::AreaRelatorio::Compras),
                "os" => (Area::Os, central_relatorios::AreaRelatorio::Os),
                _ => (
                    Area::Financeiro,
                    central_relatorios::AreaRelatorio::Financeiro,
                ),
            };
            self.area = area;
            let mut r = central_relatorios::CentralRelatorios::abrir(rel, motor, s);
            r.escolher(n);
            self.relatorios = Some(r);
            return;
        }
        if cena == "inicio" {
            self.area = Area::Inicio;
            self.financeiro.gerar_recorrencias_e_carregar(motor, s);
            return;
        }
        if cena == "agenda" {
            self.area = Area::Agenda;
            self.agenda.carregar(motor, s);
            return;
        }
        if cena == "configuracoes" {
            self.area = Area::Configuracoes;
            self.settings.carregar(motor, s);
            return;
        }
        if cena == "config-acesso" || cena == "config-papel-novo" {
            self.area = Area::Configuracoes;
            self.settings.abrir_acesso(motor, s);
            if cena == "config-papel-novo" {
                self.settings.abrir_papel_novo();
            }
            return;
        }
        if cena == "config-impressao" {
            self.area = Area::Configuracoes;
            self.settings.abrir_impressao(motor, s);
            return;
        }
        if cena == "config-registro" {
            self.area = Area::Configuracoes;
            self.settings.abrir_registro(motor, s);
            return;
        }
        if cena == "config-fiscal" {
            self.area = Area::Configuracoes;
            self.settings.abrir_fiscal(motor, s);
            return;
        }
        if cena == "config-fiscal-regra-nova" {
            self.area = Area::Configuracoes;
            self.settings.abrir_regra_nova(motor, s);
            return;
        }
        if cena == "config-fiscal-tributos" {
            self.area = Area::Configuracoes;
            let csv = "codigo;ex;tipo;descricao;nacionalfederal;importadosfederal;estadual;\
                       municipal;vigenciainicio;vigenciafim;chave;versao;fonte\n\
                       39269090;;0;Outras obras de plástico;13.45;17.95;18.00;0.00;01/12/2026;\
                       31/05/2027;A1B2C3;26.1.A;IBPTax\n";
            let _ = motor.executar(
                s,
                "fiscal.importar_tabela_ibpt.v1",
                &mod_fiscal::tributos_aproximados::ImportarTabelaIbpt { csv: csv.into() },
            );
            self.settings
                .abrir_fiscal_em(motor, s, tela_fiscal::SecaoFiscal::Tributos);
            return;
        }
        if cena == "config-fiscal-ibs-cbs" {
            self.area = Area::Configuracoes;
            self.settings
                .abrir_fiscal_em(motor, s, tela_fiscal::SecaoFiscal::IbsCbs);
            return;
        }
        if cena == "config-fiscal-regras" {
            self.area = Area::Configuracoes;
            self.settings
                .abrir_fiscal_em(motor, s, tela_fiscal::SecaoFiscal::Regras);
            return;
        }
        if cena.starts_with("estoque") {
            self.area = Area::Estoque;
            self.estoque.preparar_demo(motor, s, cena);
        } else if cena.starts_with("financeiro") {
            self.area = Area::Financeiro;
            self.financeiro.preparar_demo(motor, s, cena);
        } else {
            self.area = Area::Os;
            self.os.preparar_demo(motor, s, cena);
        }
    }

    /// Recarrega a área ativa — F5, e o ponto único caso outra coisa precise forçar refresh.
    fn recarregar_area(&mut self, motor: &Motor) {
        let s = &self.sessao;
        match self.area {
            Area::Inicio => self.financeiro.gerar_recorrencias_e_carregar(motor, s),
            Area::Pdv => self.pdv.carregar(motor, s),
            Area::Configuracoes => self.settings.carregar(motor, s),
            Area::Fiscal => self.notas.carregar(motor, s),
            Area::Os => self.os.carregar(motor, s),
            Area::Estoque => self.estoque.carregar(motor, s),
            Area::Clientes => self.clientes.carregar(motor, s),
            Area::Financeiro => self.financeiro.gerar_recorrencias_e_carregar(motor, s),
            Area::Vendas => self.vendas.carregar(motor, s),
            Area::Compras => self.compras.carregar(motor, s),
            Area::Agenda => self.agenda.carregar(motor, s),
        }
    }
}

/// O que a tela mostra agora.
enum Tela {
    Carregando,
    /// A base não pôde ser aberta — beco sem saída, mas com mensagem (nunca trava em branco).
    FalhaAoAbrir(String),
    PrimeiroAcesso {
        razao_social: String,
        cnpj: String,
        admin_nome: String,
        admin_login: String,
        admin_senha: String,
        admin_senha2: String,
        erro: Option<String>,
    },
    Login(Box<login::EstadoLogin>),
    Autenticado(Box<EstadoAutenticado>),
}

/// Um efeito colateral decidido durante o desenho do quadro, aplicado só depois.
enum Acao {
    Nenhuma,
    AlternarTema,
    AdminCriado(String),
    LoginOk(Box<login::Entrada>),
    MudarArea(Area),
    AlternarSidebar,
    /// Abrir a escolha de CNPJ do grupo.
    EscolherEmpresa,
    /// Entrar noutro CNPJ do grupo (sem novo login).
    TrocarEmpresa(Id),
    /// Cadastrar um CNPJ no grupo (razão social, CNPJ).
    NovoCnpj(String, String),
    /// Abrir os primeiros passos.
    PrimeirosPassos,
    /// Ir à tela de um dos primeiros passos.
    IrPara(primeiros_passos::Destino),
    Assistente(assistente::Pedido),
    TentarNovamente,
    VerificarAtualizacoes,
    InstalarAtualizacao,
    AbrirPastaDeRegistros,
}

/// O que a verificação/aplicação de atualização (rodando numa thread à parte — são chamadas
/// de rede/disco bloqueantes, não podem travar o quadro do egui) manda de volta para a UI.
/// Ver `cardeal_cliente::atualizador`.
enum MsgAtualizador {
    Encontrada(VersaoDisponivel),
    Nenhuma,
    /// A verificação falhou (rede).
    Erro(String),
    /// A instalação falhou; o executável ficou como estava.
    FalhaAoInstalar(String),
    /// O executável foi trocado: relançar este caminho.
    Aplicada(std::path::PathBuf),
    RequerPermissao(std::path::PathBuf),
}

/// Dispara a verificação de atualização numa thread separada — `verificar_atualizacao` é uma
/// chamada HTTP bloqueante (`docs/build/atualizacao.md`).
fn verificar_atualizacoes_em_segundo_plano(
    envia: std::sync::mpsc::Sender<MsgAtualizador>,
    ctx: egui::Context,
) {
    std::thread::spawn(move || {
        let msg = match atualizador::verificar_atualizacao(env!("CARGO_PKG_VERSION")) {
            Ok(Some(v)) => MsgAtualizador::Encontrada(v),
            Ok(None) => MsgAtualizador::Nenhuma,
            Err(e) => MsgAtualizador::Erro(e.mensagem),
        };
        let _ = envia.send(msg);
        ctx.request_repaint();
    });
}

/// Baixa e aplica a atualização já encontrada, numa thread separada.
fn instalar_atualizacao_em_segundo_plano(
    disponivel: VersaoDisponivel,
    envia: std::sync::mpsc::Sender<MsgAtualizador>,
    ctx: egui::Context,
) {
    std::thread::spawn(move || {
        let msg = match atualizador::instalar_atualizacao(&disponivel) {
            Ok(ResultadoAplicacao::Aplicada { executavel }) => MsgAtualizador::Aplicada(executavel),
            Ok(ResultadoAplicacao::RequerPermissaoDoSistema { caminho }) => {
                MsgAtualizador::RequerPermissao(caminho)
            }
            Err(e) => MsgAtualizador::FalhaAoInstalar(e.mensagem),
        };
        let _ = envia.send(msg);
        ctx.request_repaint();
    });
}

struct App {
    motor: Option<Motor>,
    tema: Tema,
    tema_aplicado: Option<Tema>,
    sidebar_expandida: bool,
    paleta_aberta: bool,
    paleta_busca: String,
    tela: Tela,
    // Autoatualização (`docs/build/atualizacao.md`) — verificada uma vez ao abrir, e sob
    // demanda pela paleta de comandos (Ctrl+K).
    canal_atualizacao: (
        std::sync::mpsc::Sender<MsgAtualizador>,
        std::sync::mpsc::Receiver<MsgAtualizador>,
    ),
    atualizacao_disponivel: Option<VersaoDisponivel>,
    /// A pílula "Atualizar para vX" da barra de título foi clicada: falta o "sim".
    confirmando_atualizacao: bool,
    /// O download da versão nova está em andamento (a pílula mostra o spinner).
    instalando_atualizacao: bool,
    /// Captura de demonstração (`--features demo`, ver `demo_app`).
    #[cfg(feature = "demo")]
    demo: Option<demo_app::Captura>,
    verificando_atualizacao: bool,
    /// A escolha de CNPJ do grupo está aberta.
    escolhendo_empresa: bool,
    /// Os primeiros passos, quando abertos.
    passos: Option<Vec<primeiros_passos::Passo>>,
    /// A empresa acabou de ser criada: o login seguinte abre a configuração inicial.
    assistente_na_entrada: bool,
    /// O resultado da restauração aplicada na partida, para avisar uma vez (onde a base de
    /// antes ficou, ou o erro).
    aviso_restauracao: Option<Result<PathBuf, String>>,
}

/// Onde a preferência de tema fica gravada (ao lado da base).
fn caminho_preferencias() -> PathBuf {
    caminho_da_base().with_file_name("preferencias.txt")
}

/// Lê o tema salvo; `Claro` se não houver arquivo.
fn tema_salvo() -> Tema {
    match std::fs::read_to_string(caminho_preferencias()) {
        Ok(s) if s.trim() == "escuro" => Tema::Escuro,
        _ => Tema::Claro,
    }
}

/// Grava a preferência de tema (best-effort).
fn salvar_tema(tema: Tema) {
    let _ = std::fs::write(
        caminho_preferencias(),
        if tema.e_escuro() { "escuro" } else { "claro" },
    );
}

impl App {
    fn novo(ctx: &egui::Context) -> Self {
        let tema = tema_salvo();
        let canal = std::sync::mpsc::channel();
        verificar_atualizacoes_em_segundo_plano(canal.0.clone(), ctx.clone());
        // Demonstração (`CARDEAL_DEMO_ATUALIZACAO=v0.3.0`): uma versão nova de mentira, para
        // capturar a pílula da barra de título e a confirmação sem publicar uma release.
        #[cfg(feature = "demo")]
        let atualizacao_disponivel = demo_app::atualizacao_simulada();
        #[cfg(not(feature = "demo"))]
        let atualizacao_disponivel = None;
        Self {
            motor: None,
            tema,
            tema_aplicado: None,
            sidebar_expandida: true,
            paleta_aberta: false,
            paleta_busca: String::new(),
            tela: Tela::Carregando,
            canal_atualizacao: canal,
            atualizacao_disponivel,
            confirmando_atualizacao: false,
            instalando_atualizacao: false,
            verificando_atualizacao: true,
            escolhendo_empresa: false,
            passos: None,
            assistente_na_entrada: false,
            aviso_restauracao: None,
            #[cfg(feature = "demo")]
            demo: demo_app::Captura::do_ambiente(),
        }
    }

    fn carregar(&mut self) {
        #[cfg(feature = "demo")]
        if let Some(demo) = &self.demo {
            let motor = Motor::abrir(
                &demo.base,
                &cardeal_distribuicao::modulos(),
                &cardeal_distribuicao::pedido_ativacao(),
            )
            .expect("abrir a base da demo")
            .com_recursos(cardeal_distribuicao::recursos_simulados());
            let sessao = demo_app::semear(&motor);
            let cena = demo.cena.clone();
            if cena == "primeiro-acesso" {
                self.motor = Some(motor);
                self.tela = Tela::PrimeiroAcesso {
                    razao_social: String::new(),
                    cnpj: String::new(),
                    admin_nome: String::new(),
                    admin_login: String::new(),
                    admin_senha: String::new(),
                    admin_senha2: String::new(),
                    erro: None,
                };
                return;
            }
            if cena.starts_with("login") {
                self.motor = Some(motor);
                self.tela = Tela::Login(Box::new(if cena == "login-servidor" {
                    login::EstadoLogin::no_servidor("app.cardeal.com.br", "dono@loja.com.br")
                } else {
                    login::EstadoLogin::default()
                }));
                return;
            }
            self.motor = Some(motor);
            self.entrar(sessao);
            if let (Tela::Autenticado(estado), Some(motor)) = (&mut self.tela, &self.motor) {
                estado.preparar_demo(motor, &cena);
            }
            return;
        }
        // Uma restauração agendada em Configurações › Cópia de segurança entra aqui, antes de
        // qualquer conexão abrir a base (`backup_local::aplicar_restauracao_pendente`).
        self.aviso_restauracao =
            backup_local::aplicar_restauracao_pendente(&diretorio_de_dados(), &caminho_da_base())
                .transpose();
        // Versão nova do programa: a base é copiada antes de o esquema migrar (uma cópia por
        // versão, fora da rotação do backup periódico).
        if let Some(aviso) = backup_local::copia_antes_de_atualizar(
            &diretorio_de_dados(),
            &caminho_da_base(),
            env!("CARGO_PKG_VERSION"),
        ) {
            tracing::info!("{aviso}");
        }
        let aberto = Motor::abrir(
            &caminho_da_base(),
            &cardeal_distribuicao::modulos(),
            &cardeal_distribuicao::pedido_ativacao(),
        )
        .and_then(|m| Ok(m.com_recursos(cardeal_distribuicao::recursos(&diretorio_de_dados())?)));
        match aberto {
            Ok(motor) => {
                backup_local::registrar_versao(&diretorio_de_dados(), env!("CARGO_PKG_VERSION"));
                backup_local::iniciar(caminho_da_base(), diretorio_de_dados());
                let precisa_config = motor.precisa_de_configuracao_inicial().unwrap_or(true);
                self.motor = Some(motor);
                self.tela = if precisa_config {
                    Tela::PrimeiroAcesso {
                        razao_social: String::new(),
                        cnpj: String::new(),
                        admin_nome: String::new(),
                        admin_login: String::new(),
                        admin_senha: String::new(),
                        admin_senha2: String::new(),
                        erro: None,
                    }
                } else {
                    Tela::Login(Box::new(login::EstadoLogin::lembrado()))
                };
            }
            Err(e) => {
                tracing::error!("falha ao abrir a base: {e}");
                self.tela = Tela::FalhaAoAbrir(e.to_string());
            }
        }
    }

    /// Depois do login: os primeiros passos, para quem administra, enquanto falta algum (e a
    /// pessoa não pediu para não mostrar mais).
    fn abrir_primeiros_passos(&mut self) {
        let (Tela::Autenticado(estado), Some(motor)) = (&self.tela, &self.motor) else {
            return;
        };
        if !estado.sessao.concede("empresa.usuarios.gerenciar") || primeiros_passos::ocultos() {
            return;
        }
        let passos = primeiros_passos::avaliar(motor, &estado.sessao);
        if passos.iter().any(|p| !p.feito) {
            self.passos = Some(passos);
        }
    }

    /// A configuração inicial: a faixa de passos nas Configurações, a partir da Empresa.
    fn abrir_assistente(&mut self) {
        let (Tela::Autenticado(estado), Some(motor)) = (&mut self.tela, &self.motor) else {
            return;
        };
        self.passos = None;
        let a = assistente::EstadoAssistente::default();
        estado.area = Area::Configuracoes;
        abrir_passo(estado, motor, a.passo);
        estado.assistente = Some(a);
    }

    fn entrar(&mut self, sessao: Sessao) {
        let Some(motor) = &self.motor else { return };
        // Só a área inicial carrega agora; as outras carregam ao serem abertas (`MudarArea`
        // sempre recarrega). Com o motor local isso é só um login mais rápido; com o servidor
        // é a diferença entre um login instantâneo e dezenas de idas e voltas pela rede.
        // O administrador (quem vê o resultado financeiro) abre na Visão geral; os demais, na OS.
        let abre_no_inicio = sessao.concede("financeiro.dre.ver");
        let mut os = tela_os::EstadoTelaOs::default();
        if !abre_no_inicio {
            os.carregar(motor, &sessao);
        }
        let mut financeiro = tela_financeiro::EstadoTelaFinanceiro::default();
        if abre_no_inicio {
            financeiro.gerar_recorrencias_e_carregar(motor, &sessao);
        } else if let Some(e) = financeiro.gerar_recorrencias(motor, &sessao) {
            // A tela repete a geração (e mostra o erro) quando o Financeiro for aberto.
            tracing::warn!("recorrências não geradas no login: {e}");
        }
        tela_estoque::carregar_nomes_dos_niveis(motor, &sessao);
        let (estoque, clientes, vendas, compras, agenda, pdv, settings) = Default::default();
        let empresas = motor.empresas_do_grupo(&sessao).unwrap_or_default();
        self.tela = Tela::Autenticado(Box::new(EstadoAutenticado {
            empresas,
            sessao,
            area: if abre_no_inicio {
                Area::Inicio
            } else {
                Area::Os
            },
            pdv,
            settings,
            os,
            estoque,
            clientes,
            financeiro,
            vendas,
            compras,
            agenda,
            notas: tela_notas::EstadoNotas::default(),
            assistente: None,
            relatorios: None,
            consultor: None,
        }));
    }
}

/// Na primeira vez em que o monitor é conhecido, encolhe a janela se ela não cabe nele (notebook
/// de 1366×768, ou Windows com zoom de 125–150%): a janela é sem decoração nativa, e um rodapé
/// fora da tela não tem como ser alcançado. Só encolhe — nunca aumenta nem mexe se já cabe.
fn ajustar_janela_ao_monitor(ctx: &egui::Context) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static FEITO: AtomicBool = AtomicBool::new(false);
    if FEITO.load(Ordering::Relaxed) {
        return;
    }
    let (monitor, janela) = ctx.input(|i| {
        let v = i.viewport();
        (v.monitor_size, v.inner_rect.map(|r| r.size()))
    });
    let (Some(monitor), Some(janela)) = (monitor, janela) else {
        return;
    };
    FEITO.store(true, Ordering::Relaxed);
    // Sobra para a barra de tarefas (Windows) e para a moldura.
    let max = egui::vec2(monitor.x * 0.94, monitor.y * 0.86);
    if janela.x > max.x || janela.y > max.y {
        let alvo = egui::vec2(
            janela.x.min(max.x).max(800.0),
            janela.y.min(max.y).max(480.0),
        );
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(alvo));
    }
}

impl eframe::App for App {
    /// A demo (base temporária) não deixa rastro na memória do egui que o eframe grava em
    /// `%APPDATA%\cardeal-desktop\data\app.ron`: o zoom de uma captura (`CARDEAL_DEMO_ZOOM`)
    /// ficava gravado e a abertura seguinte do app — demo ou não — vinha ampliada.
    fn persist_egui_memory(&self) -> bool {
        #[cfg(feature = "demo")]
        if self.demo.is_some() {
            return false;
        }
        true
    }

    /// A captura da demo pode simular cliques e teclas (`CARDEAL_DEMO_GESTOS`).
    #[cfg(feature = "demo")]
    fn raw_input_hook(&mut self, _ctx: &egui::Context, entrada: &mut egui::RawInput) {
        if let Some(demo) = &mut self.demo {
            demo.injetar(entrada);
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ajustar_janela_ao_monitor(ctx);
        if self.motor.is_none() && !matches!(self.tela, Tela::FalhaAoAbrir(_)) {
            self.carregar();
        }
        // Disco quase cheio (medido pela cópia de segurança, a cada meia hora): um aviso por
        // sessão — com o disco cheio a base não grava.
        if let Some(livre) = backup_local::situacao().pouco_espaco {
            if !AVISOU_DISCO.swap(true, std::sync::atomic::Ordering::Relaxed) {
                notificar(
                    ctx,
                    Notificacao::erro(format!(
                        "Pouco espaço no disco: {} livres",
                        backup_local::em_gb(livre)
                    ))
                    .detalhe(
                        "Libere espaço no computador. Com o disco cheio o Lunno não consegue \
                         gravar vendas, OS e notas, nem fazer a cópia de segurança.",
                    ),
                );
            }
        }
        match self.aviso_restauracao.take() {
            Some(Ok(antiga)) => notificar(
                ctx,
                Notificacao::sucesso("Cópia de segurança restaurada").detalhe(format!(
                    "A base de antes da restauração ficou guardada em {}.",
                    antiga.display()
                )),
            ),
            Some(Err(e)) => notificar(
                ctx,
                Notificacao::erro("A restauração não foi feita; a base continua a de antes")
                    .detalhe(e),
            ),
            None => {}
        }
        if self.tema_aplicado != Some(self.tema) {
            instalar_estilo(ctx, self.tema);
            if self.tema_aplicado.is_some() {
                salvar_tema(self.tema);
            }
            self.tema_aplicado = Some(self.tema);
        }

        // Sem decoração nativa (`main`): a borda de redimensionar e a barra de título são
        // nossas. A borda vai primeiro — antes de qualquer painel reivindicar o ponteiro,
        // senão um clique perto da borda dentro da sidebar nunca chegaria aqui.
        tratar_redimensionar_pela_borda(ctx);
        // A empresa aberta ao lado do nome: com mais de um CNPJ, é o que diz onde se está.
        let empresa = match (&self.tela, &self.motor) {
            (Tela::Autenticado(estado), Some(motor)) => estado.nome_da_empresa(motor),
            _ => None,
        };
        // A versão nova fica à vista na barra de título até ser instalada — o aviso que chega
        // por notificação some sozinho e quase ninguém abre a paleta para procurar.
        let rotulo_atualizacao = self.atualizacao_disponivel.as_ref().map(|v| {
            if self.instalando_atualizacao {
                format!("Baixando {}…", v.versao)
            } else {
                format!("Atualizar para {}", v.versao)
            }
        });
        let clicou_atualizar = JANELA.barra_titulo(
            ctx,
            self.tema,
            ("bytes://lunno-logo.png", LOGO_PNG),
            "Lunno",
            empresa.as_deref(),
            rotulo_atualizacao.as_deref().map(|rotulo| {
                AcaoDaBarra::nova(rotulo)
                    .dica("Baixa a versão nova e reabre o Lunno")
                    .ocupada(self.instalando_atualizacao)
            }),
        );
        if clicou_atualizar {
            self.confirmando_atualizacao = true;
        }

        if ctx.input(|i| i.modifiers.command && i.modifiers.shift && i.key_pressed(egui::Key::D)) {
            self.tema = self.tema.alternado();
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::B)) {
            self.sidebar_expandida = !self.sidebar_expandida;
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::K)) {
            self.paleta_aberta = !self.paleta_aberta;
        }
        // No PDV `F5` é "desconto no item" (`docs/modulos/pdv.md` §5) — a tela de venda trata
        // a tecla; recarregar o catálogo por baixo dela no meio de uma venda seria pior que inútil.
        if let (Tela::Autenticado(estado), Some(motor)) = (&mut self.tela, &self.motor) {
            if estado.area != Area::Pdv && ctx.input(|i| i.key_pressed(egui::Key::F5)) {
                estado.recarregar_area(motor);
            }
        }

        // Drena o canal de atualização — a verificação/instalação roda em outra thread
        // (chamada HTTP bloqueante) e manda o resultado de volta por aqui.
        while let Ok(msg) = self.canal_atualizacao.1.try_recv() {
            self.verificando_atualizacao = false;
            match msg {
                MsgAtualizador::Encontrada(v) => {
                    notificar(
                        ctx,
                        Notificacao::info(format!("Nova versão {} disponível", v.versao)).detalhe(
                            format!(
                                "Para instalar, clique em “Atualizar para {}”, no alto da janela.",
                                v.versao
                            ),
                        ),
                    );
                    self.atualizacao_disponivel = Some(v);
                }
                MsgAtualizador::Nenhuma => {}
                MsgAtualizador::Erro(msg) => {
                    notificar(
                        ctx,
                        Notificacao::aviso("Não foi possível verificar atualizações").detalhe(msg),
                    );
                }
                MsgAtualizador::FalhaAoInstalar(msg) => {
                    self.instalando_atualizacao = false;
                    notificar(
                        ctx,
                        Notificacao::erro("A atualização não foi instalada").detalhe(msg),
                    );
                }
                MsgAtualizador::Aplicada(executavel) => {
                    // Sai do processo atual e sobe o executável já trocado. Se não subir, o
                    // atual segue aberto e a versão nova vale na próxima vez que abrirem — e a
                    // pílula some, porque não há mais nada a baixar.
                    self.instalando_atualizacao = false;
                    self.atualizacao_disponivel = None;
                    if let Err(e) = atualizador::reiniciar_no_novo_binario(&executavel) {
                        notificar(
                            ctx,
                            Notificacao::aviso("Atualizado, mas o Lunno não reabriu sozinho")
                                .detalhe(format!(
                                    "Feche e abra o Lunno para usar a versão nova. ({})",
                                    e.mensagem
                                )),
                        );
                    }
                }
                MsgAtualizador::RequerPermissao(caminho) => {
                    self.instalando_atualizacao = false;
                    let pagina = self.atualizacao_disponivel.as_ref().map_or(
                        "https://github.com/IgorGewehr/cardeal/releases/latest",
                        |v| v.url_release.as_str(),
                    );
                    let como = if cfg!(windows) {
                        format!(
                            "O Lunno está numa pasta protegida do Windows ({}). Baixe e rode o \
                             instalador novo em {pagina}.",
                            caminho.display()
                        )
                    } else {
                        format!(
                            "{} pertence ao sistema (instalado pelo pacote). Baixe o \
                             pacote `.rpm` novo em {pagina} e abra-o (ou rode \
                             `sudo dnf install ./cardeal-*.rpm`).",
                            caminho.display()
                        )
                    };
                    notificar(
                        ctx,
                        Notificacao::aviso("Esta instalação não se atualiza sozinha").detalhe(como),
                    );
                }
            }
        }

        let mut acao = Acao::Nenhuma;

        if self.confirmando_atualizacao {
            let versao = self
                .atualizacao_disponivel
                .as_ref()
                .map_or("nova", |v| v.versao.trim_start_matches('v'));
            let resposta = dialogo_confirmacao_primaria(
                ctx,
                &format!("Atualizar o Lunno para a versão {versao}?"),
                "O Lunno baixa a versão nova, confere o arquivo e reabre sozinho. Salve o que \
                 estiver digitando antes.",
                "Atualizar e reabrir",
            );
            if resposta.confirmado {
                acao = Acao::InstalarAtualizacao;
            }
            if resposta.fechar {
                self.confirmando_atualizacao = false;
            }
        }

        if matches!(self.tela, Tela::Autenticado(_)) {
            if let Some(id) = PaletaComandos::nova(ITENS_PALETA).mostrar(
                ctx,
                &mut self.paleta_aberta,
                &mut self.paleta_busca,
            ) {
                acao = match id {
                    "tema" => Acao::AlternarTema,
                    "primeiros-passos" => Acao::PrimeirosPassos,
                    "verificar-atualizacoes" => Acao::VerificarAtualizacoes,
                    "instalar-atualizacao" => Acao::InstalarAtualizacao,
                    "pasta-registros" => Acao::AbrirPastaDeRegistros,
                    _ => Acao::MudarArea(Area::de_id(id)),
                };
            }
        }

        // Ctrl+1..6 salta para a n-ésima entrada da sidebar (`docs/12-ui-ux.md` §8).
        if matches!(self.tela, Tela::Autenticado(_)) {
            const TECLAS: [egui::Key; 6] = [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
                egui::Key::Num5,
                egui::Key::Num6,
            ];
            let ordem: Vec<&str> = GRUPOS_SIDEBAR
                .iter()
                .flat_map(|g| g.itens.iter().map(|i| i.id))
                .collect();
            for (i, tecla) in TECLAS.iter().enumerate() {
                if ctx.input(|inp| inp.modifiers.command && inp.key_pressed(*tecla)) {
                    if let Some(id) = ordem.get(i) {
                        acao = Acao::MudarArea(Area::de_id(id));
                    }
                }
            }
        }

        if let Tela::Autenticado(estado) = &self.tela {
            // Largura animada com easing (a do Aevo: ~260 ms, entra e sai suave; volta a dormir
            // ao terminar).
            let t = ctx.animate_bool_with_time_and_easing(
                egui::Id::new("sidebar-largura"),
                self.sidebar_expandida,
                0.26,
                egui::emath::easing::cubic_in_out,
            );
            let largura = 60.0 + (244.0 - 60.0) * t;
            let mostra_rotulos = largura > 150.0;
            egui::SidePanel::left("sidebar")
                .resizable(false)
                .exact_width(largura)
                .frame(JANELA.moldura_sidebar(self.tema))
                .show(ctx, |ui| {
                    // A logo já está na barra de título (`barra_titulo`) — repeti-la aqui só
                    // comia espaço vertical sem motivo, mas deixar a sidebar sem cabeçalho
                    // nenhum (nem a logo, nem o chevron) parecia órfã, cortada no meio do
                    // nada. A navegação agora começa quase colada no topo (respiro mínimo);
                    // o chevron de recolher desceu pro rodapé, ao lado de "Configurações" —
                    // os dois controles fixos da sidebar moram juntos, em vez de um sozinho
                    // lá em cima e outro lá embaixo.
                    ui.add_space(Espaco::E4);

                    // A navegação rola quando não cabe acima do rodapé: numa tela de notebook
                    // (720 px lógicos, Windows a 150%) os últimos itens — o Financeiro — ficavam
                    // por baixo de "Configurações". A altura do rodapé é a do quadro anterior.
                    let id_rodape = egui::Id::new("sidebar-rodape-altura");
                    let altura_rodape = ctx.data(|d| d.get_temp::<f32>(id_rodape)).unwrap_or(120.0);
                    egui::ScrollArea::vertical()
                        .id_salt("sidebar-navegacao")
                        .max_height((ui.available_height() - altura_rodape - Espaco::E8).max(0.0))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            if let Some(id) =
                                Sidebar::nova(GRUPOS_SIDEBAR, estado.area.id(), mostra_rotulos)
                                    .mostrar(ui)
                            {
                                acao = Acao::MudarArea(Area::de_id(id));
                            }
                        });

                    // Rodapé fixo: chevron de recolher + Configurações, separados do resto
                    // da navegação por uma linha fina.
                    let rodape = ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                        ui.add_space(Espaco::E8);
                        if estado.empresas.len() > 1 {
                            let nome = self
                                .motor
                                .as_ref()
                                .and_then(|m| estado.nome_da_empresa(m))
                                .unwrap_or_default();
                            let cor = self.tema.cores().texto_medio;
                            let clic = cardeal_ui::atoms::superficie_clicavel(
                                ui,
                                false,
                                cardeal_ui::atoms::altura_navegacao(),
                                |ui| {
                                    cardeal_ui::atoms::desenhar_icone(ui, Icone::Banco, 18.0, cor);
                                    if mostra_rotulos {
                                        ui.add_space(Espaco::E12);
                                        ui.add(Rotulo::interface(nome.clone()).cor(cor));
                                    }
                                },
                            );
                            if clic
                                .on_hover_text(format!("{nome} — trocar de empresa"))
                                .clicked()
                            {
                                acao = Acao::EscolherEmpresa;
                            }
                        }
                        let sel = matches!(estado.area, Area::Configuracoes);
                        let configuracoes = |ui: &mut egui::Ui| {
                            cardeal_ui::atoms::superficie_pilula(
                                ui,
                                "sidebar-configuracoes",
                                sel,
                                cardeal_ui::atoms::altura_navegacao(),
                                true,
                                |ui, t| {
                                    let cor = cardeal_ui::atoms::cor_de_navegacao(ui, t);
                                    cardeal_ui::atoms::desenhar_icone(ui, Icone::Config, 18.0, cor);
                                    if mostra_rotulos {
                                        ui.add_space(Espaco::E12);
                                        ui.add(Rotulo::interface("Configurações").cor(cor));
                                    }
                                },
                            )
                        };
                        let expandida = self.sidebar_expandida;
                        let mut chevron = |ui: &mut egui::Ui| {
                            if ui.add(BotaoChevron::novo(expandida)).clicked() {
                                acao = Acao::AlternarSidebar;
                            }
                        };
                        let mut abrir_configuracoes = false;
                        if mostra_rotulos {
                            // Expandida, o chevron de recolher fica na linha de Configurações: uma
                            // linha a menos no rodapé é o que faz o Financeiro caber sem rolar
                            // numa tela de 720 px lógicos.
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        chevron(ui);
                                        abrir_configuracoes = configuracoes(ui).clicked();
                                    },
                                );
                            });
                        } else {
                            abrir_configuracoes = configuracoes(ui).clicked();
                            ui.add_space(Espaco::E4);
                            ui.horizontal(|ui| {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| chevron(ui),
                                );
                            });
                        }
                        if abrir_configuracoes {
                            acao = Acao::MudarArea(Area::Configuracoes);
                        }
                        ui.add_space(Espaco::E8);
                        ui.add(Divisor::novo());
                    });
                    let altura = rodape.response.rect.height();
                    ctx.data_mut(|d| d.insert_temp(id_rodape, altura));
                });
        }

        // Sem decoração nativa (`main`): o canto inferior direito é sempre deste painel; o
        // esquerdo também é, exceto quando a sidebar já o desenhou (telas autenticadas).
        let tem_sidebar = matches!(self.tela, Tela::Autenticado(_));
        egui::CentralPanel::default()
            .frame(JANELA.moldura_conteudo(self.tema, tem_sidebar))
            .show(ctx, |ui| match &mut self.tela {
                Tela::Carregando => {
                    ui.centered_and_justified(|ui| {
                        ui.add(Rotulo::interface("Abrindo a base..."));
                    });
                }
                Tela::FalhaAoAbrir(erro) => {
                    ui.add_space(96.0);
                    Cartao::novo().mostrar(ui, |ui| {
                        ui.add(Rotulo::titulo_secao("Não foi possível abrir a base"));
                        ui.add_space(Espaco::E8);
                        ui.add(cardeal_ui::molecules::MensagemErro::nova(erro.clone()));
                        ui.add_space(Espaco::E16);
                        if ui.add(Botao::primario("Tentar de novo")).clicked() {
                            acao = Acao::TentarNovamente;
                        }
                    });
                }
                Tela::PrimeiroAcesso {
                    razao_social,
                    cnpj,
                    admin_nome,
                    admin_login,
                    admin_senha,
                    admin_senha2,
                    erro,
                } => {
                    let marca = egui::ImageSource::Bytes {
                        uri: "bytes://lunno-logo.png".into(),
                        bytes: LOGO_PNG.into(),
                    };
                    cardeal_ui::organisms::TelaEntrada::nova("Lunno")
                        .marca(marca)
                        .mostrar(ui, |ui| {
                            ui.add(Rotulo::titulo_tela("Bem-vindo ao Lunno"));
                            ui.add_space(Espaco::E4);
                            ui.add(
                                Rotulo::apoio(
                                    "Vamos preparar o sistema para a sua empresa. Leva um minuto — \
                                     o resto você completa depois, em Configurações.",
                                )
                                .quebravel(),
                            );
                            ui.add_space(Espaco::E24);

                            ui.add(Rotulo::titulo_secao("Sua empresa"));
                            ui.add_space(Espaco::E8);
                            ui.add(
                                Campo::novo("Razão social", razao_social)
                                    .marcador("Ex.: Minha Loja LTDA"),
                            );
                            ui.add_space(Espaco::E12);
                            ui.add(Campo::novo("CNPJ", cnpj).marcador("00.000.000/0000-00"));
                            ui.add_space(Espaco::E24);

                            ui.add(Rotulo::titulo_secao("Seu acesso de administrador"));
                            ui.add_space(Espaco::E8);
                            ui.add(Campo::novo("Seu nome", admin_nome));
                            ui.add_space(Espaco::E12);
                            ui.add(Campo::novo("Login", admin_login).marcador("Ex.: maria"));
                            ui.add_space(Espaco::E12);
                            ui.add(
                                Campo::novo("Senha (mínimo 8 caracteres)", admin_senha).senha(true),
                            );
                            ui.add_space(Espaco::E12);
                            ui.add(Campo::novo("Repita a senha", admin_senha2).senha(true));

                            if let Some(e) = erro.as_ref() {
                                ui.add_space(Espaco::E12);
                                ui.add(cardeal_ui::molecules::MensagemErro::nova(e.clone()));
                            }
                            ui.add_space(Espaco::E16);
                            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let clicou = ui
                                .add(
                                    Botao::primario("Criar e continuar")
                                        .atalho("Enter")
                                        .preenche_largura(),
                                )
                                .clicked();
                            if !(clicou || enter) {
                                return;
                            }
                            if admin_senha != admin_senha2 {
                                *erro = Some("As duas senhas não são iguais.".into());
                                return;
                            }
                            if let Some(motor) = &self.motor {
                                match motor.configurar_inicial(
                                    razao_social,
                                    cnpj,
                                    admin_login,
                                    admin_nome,
                                    admin_senha,
                                ) {
                                    Ok(_) => acao = Acao::AdminCriado(admin_login.clone()),
                                    Err(e) => *erro = Some(e.mensagem),
                                }
                            }
                        });
                }
                Tela::Login(estado) => {
                    if let Some(entrada) = login::mostrar(ui, self.motor.as_ref(), estado) {
                        acao = Acao::LoginOk(Box::new(entrada));
                    }
                }
                Tela::Autenticado(estado) => {
                    let Some(motor) = &self.motor else { return };
                    // As NFC-e que ficaram na fila saem sozinhas, em segundo plano.
                    fiscal_fundo::vigiar(ui.ctx(), motor, &estado.sessao);
                    compras_fundo::vigiar(ui.ctx(), motor, &estado.sessao);
                    // O botão "Relatórios" do cabeçalho existe nas áreas que têm relatórios.
                    let area_de_relatorios = estado.area.relatorios();
                    cardeal_ui::organisms::habilitar_relatorios(
                        ui.ctx(),
                        area_de_relatorios.is_some(),
                    );
                    // O Consultor (IA) é do dono/financeiro: quem vê o resultado do mês.
                    cardeal_ui::organisms::habilitar_consultor(
                        ui.ctx(),
                        estado.sessao.concede("financeiro.receber.ver"),
                    );
                    match estado.area {
                        Area::Fiscal => {
                            tela_notas::mostrar(ui, motor, &estado.sessao, &mut estado.notas);
                        }
                        Area::Pdv => {
                            tela_pdv::mostrar(ui, motor, &estado.sessao, &mut estado.pdv);
                        }
                        Area::Configuracoes => {
                            if let Some(a) = &mut estado.assistente {
                                if let Some(p) = assistente::faixa(ui, a) {
                                    acao = Acao::Assistente(p);
                                }
                            }
                            tela_settings::mostrar(
                                ui,
                                motor,
                                &estado.sessao,
                                &mut estado.settings,
                                &mut self.tema,
                            );
                            // O cadastro de um CNPJ do grupo precisa do motor por inteiro.
                            if let Some((razao, cnpj)) = estado.settings.pedido_cnpj.take() {
                                acao = Acao::NovoCnpj(razao, cnpj);
                            }
                        }
                        Area::Os => {
                            tela_os::mostrar(ui, motor, &estado.sessao, &mut estado.os);
                            // "Encomendar peças em falta" na OS: vai a Compras › Pedidos.
                            if let Some(pecas) = estado.os.pedido_encomenda.take() {
                                estado.area = Area::Compras;
                                estado
                                    .compras
                                    .encomendar_da_os(motor, &estado.sessao, pecas);
                            }
                        }
                        Area::Estoque => {
                            tela_estoque::mostrar(ui, motor, &estado.sessao, &mut estado.estoque);
                        }
                        Area::Clientes => {
                            tela_clientes::mostrar(ui, motor, &estado.sessao, &mut estado.clientes);
                            // A ficha do cliente pediu uma OS: troca de área e atende.
                            if let Some(pedido) = estado.clientes.pedido_os.take() {
                                estado.area = Area::Os;
                                estado.os.carregar(motor, &estado.sessao);
                                match pedido {
                                    tela_clientes::PedidoParaOs::Nova(cliente) => {
                                        estado.os.nova_para_cliente(cliente);
                                    }
                                    tela_clientes::PedidoParaOs::Abrir(ordem) => {
                                        estado.os.abrir_ordem(motor, &estado.sessao, ordem);
                                    }
                                }
                            }
                        }
                        Area::Inicio => {
                            if let Some(d) = tela_financeiro::mostrar_inicio(
                                ui,
                                motor,
                                &estado.sessao,
                                &mut estado.financeiro,
                            ) {
                                d.preparar(&mut estado.financeiro);
                                estado.area = Area::Financeiro;
                                estado.recarregar_area(motor);
                            }
                        }
                        Area::Financeiro => {
                            tela_financeiro::mostrar(
                                ui,
                                motor,
                                &estado.sessao,
                                &mut estado.financeiro,
                            );
                            if std::mem::take(&mut estado.financeiro.pedido_pessoas) {
                                estado.area = Area::Clientes;
                                estado.clientes.carregar(motor, &estado.sessao);
                            }
                            // O aviso do certificado pediu a configuração fiscal.
                            if std::mem::take(&mut estado.financeiro.pedido_config_fiscal) {
                                estado.area = Area::Configuracoes;
                                estado.settings.abrir_fiscal(motor, &estado.sessao);
                            }
                        }
                        Area::Vendas => {
                            tela_vendas::mostrar(ui, motor, &estado.sessao, &mut estado.vendas);
                        }
                        Area::Compras => {
                            tela_compras::mostrar(ui, motor, &estado.sessao, &mut estado.compras);
                            // A ficha da devolução pediu a NF-e em Notas fiscais.
                            if let Some(doc) = estado.compras.tomar_pedido_nota_fiscal() {
                                estado.area = Area::Fiscal;
                                estado.notas.abrir_documento(motor, &estado.sessao, doc);
                            }
                        }
                        Area::Agenda => {
                            tela_agenda::mostrar(ui, motor, &estado.sessao, &mut estado.agenda);
                        }
                    }
                    if cardeal_ui::organisms::pedido_de_relatorios(ui.ctx()) {
                        if let Some(area) = area_de_relatorios {
                            estado.relatorios = Some(central_relatorios::CentralRelatorios::abrir(
                                area,
                                motor,
                                &estado.sessao,
                            ));
                        }
                    }
                    if cardeal_ui::organisms::pedido_de_consultor(ui.ctx()) {
                        estado.consultor = Some(consultor::Consultor::abrir(
                            ui.ctx(),
                            motor,
                            &estado.sessao,
                            diretorio_de_dados(),
                        ));
                    }
                    if let Some(c) = &mut estado.consultor {
                        if c.mostrar(ui.ctx(), motor, &estado.sessao) {
                            estado.consultor = None;
                        }
                    }
                    if let Some(r) = &mut estado.relatorios {
                        if r.mostrar(ui.ctx(), motor, &estado.sessao) {
                            estado.relatorios = None;
                        }
                    }
                }
            });

        // Os primeiros passos.
        if let Some(passos) = &self.passos {
            let mut aberto = true;
            if let Some(d) = primeiros_passos::dialogo(ctx, passos, &mut aberto) {
                acao = Acao::IrPara(d);
            }
            if !aberto {
                self.passos = None;
            }
        }

        // A escolha do CNPJ do grupo.
        if self.escolhendo_empresa {
            if let (Tela::Autenticado(estado), Some(motor)) = (&self.tela, &self.motor) {
                let atual = motor.empresa_da_sessao(&estado.sessao);
                let mut escolhida = None;
                let fechar = Dialogo::nova("Trocar de empresa").largura(420.0).mostrar(
                    ctx,
                    &mut escolhida,
                    |ui, escolhida| {
                        ui.add(Rotulo::apoio(
                            "Os dados de cada CNPJ (estoque, financeiro, fiscal) são dele; clientes, \
                             fornecedores e o catálogo de produtos são do grupo.",
                        ).quebravel());
                        ui.add_space(Espaco::E12);
                        for e in &estado.empresas {
                            let rotulo = match (&e.cnpj, e.matriz) {
                                (Some(c), true) => format!("{} · {c} · matriz", e.nome),
                                (Some(c), false) => format!("{} · {c}", e.nome),
                                (None, _) => e.nome.clone(),
                            };
                            let b = if Some(e.id) == atual {
                                Botao::primario(rotulo).habilitado(false)
                            } else {
                                Botao::secundario(rotulo)
                            };
                            if ui.add(b.preenche_largura()).clicked() {
                                *escolhida = Some(e.id);
                            }
                            ui.add_space(Espaco::E8);
                        }
                    },
                    |ui, _| {
                        let _ = ui;
                    },
                );
                if let Some(id) = escolhida {
                    acao = Acao::TrocarEmpresa(id);
                    self.escolhendo_empresa = false;
                } else if fechar {
                    self.escolhendo_empresa = false;
                }
            } else {
                self.escolhendo_empresa = false;
            }
        }

        match acao {
            Acao::Nenhuma => {}
            Acao::EscolherEmpresa => self.escolhendo_empresa = true,
            Acao::PrimeirosPassos => {
                if let (Tela::Autenticado(estado), Some(motor)) = (&self.tela, &self.motor) {
                    self.passos = Some(primeiros_passos::avaliar(motor, &estado.sessao));
                }
            }
            Acao::Assistente(pedido) => match pedido {
                assistente::Pedido::Ir(passo) => {
                    if let (Tela::Autenticado(estado), Some(motor)) = (&mut self.tela, &self.motor)
                    {
                        estado.area = Area::Configuracoes;
                        abrir_passo(estado, motor, passo);
                        if passo == assistente::Passo::PlanoDeContas {
                            if let Some(frase) =
                                tela_financeiro::montar_plano_padrao(motor, &estado.sessao)
                            {
                                notificar(ctx, Notificacao::sucesso(frase));
                            }
                        }
                    }
                }
                assistente::Pedido::Modelo(id) => {
                    if let (Tela::Autenticado(estado), Some(motor)) = (&mut self.tela, &self.motor)
                    {
                        let r: Result<mod_estoque::EstruturaImportada, _> = motor.executar(
                            &estado.sessao,
                            "estoque.aplicar_modelo_de_estrutura.v1",
                            &mod_estoque::AplicarModeloDeEstrutura {
                                modelo: id.to_owned(),
                            },
                        );
                        match r {
                            Ok(r) => {
                                tela_estoque::carregar_nomes_dos_niveis(motor, &estado.sessao);
                                estado.estoque = tela_estoque::EstadoTelaEstoque::default();
                                notificar(
                                    ctx,
                                    Notificacao::sucesso(cardeal_kernel::contagem(
                                        r.criados,
                                        "grupo de produtos criado",
                                        "grupos de produtos criados",
                                    )),
                                );
                                if let Some(a) = &mut estado.assistente {
                                    let proximo = a.avancar();
                                    abrir_passo(estado, motor, proximo);
                                }
                            }
                            Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
                        }
                    }
                }
                assistente::Pedido::Sair | assistente::Pedido::PrimeirosPassos => {
                    if let Tela::Autenticado(estado) = &mut self.tela {
                        estado.assistente = None;
                    }
                    if pedido == assistente::Pedido::PrimeirosPassos {
                        if let (Tela::Autenticado(estado), Some(motor)) = (&self.tela, &self.motor)
                        {
                            self.passos = Some(primeiros_passos::avaliar(motor, &estado.sessao));
                        }
                    }
                }
            },
            Acao::IrPara(primeiros_passos::Destino::Assistente) => self.abrir_assistente(),
            Acao::IrPara(destino) => {
                if let (Tela::Autenticado(estado), Some(motor)) = (&mut self.tela, &self.motor) {
                    use primeiros_passos::Destino;
                    let s = &estado.sessao;
                    match destino {
                        Destino::Empresa => {
                            estado.area = Area::Configuracoes;
                            estado.settings.abrir_empresa(motor, s);
                        }
                        Destino::Fiscal => {
                            estado.area = Area::Configuracoes;
                            estado.settings.abrir_fiscal(motor, s);
                        }
                        Destino::Acesso => {
                            estado.area = Area::Configuracoes;
                            estado.settings.abrir_acesso(motor, s);
                        }
                        Destino::Bancos => {
                            estado.area = Area::Financeiro;
                            estado.financeiro.abrir_bancos(motor, s);
                        }
                        Destino::Assistente => {}
                        Destino::Estoque | Destino::Clientes | Destino::Pdv => {
                            estado.area = match destino {
                                Destino::Estoque => Area::Estoque,
                                Destino::Clientes => Area::Clientes,
                                _ => Area::Pdv,
                            };
                            estado.recarregar_area(motor);
                        }
                    }
                }
            }
            Acao::TrocarEmpresa(empresa) => {
                let r = match (&self.tela, &mut self.motor) {
                    (Tela::Autenticado(estado), Some(motor)) => {
                        Some(motor.trocar_empresa(&estado.sessao, empresa))
                    }
                    _ => None,
                };
                match r {
                    Some(Ok(sessao)) => {
                        self.entrar(sessao);
                        if let (Tela::Autenticado(estado), Some(motor)) = (&self.tela, &self.motor)
                        {
                            if let Some(nome) = estado.nome_da_empresa(motor) {
                                notificar(ctx, Notificacao::sucesso(format!("Agora em {nome}")));
                            }
                        }
                    }
                    Some(Err(e)) => notificar(ctx, Notificacao::erro(e.mensagem)),
                    None => {}
                }
            }
            Acao::NovoCnpj(razao, cnpj) => {
                let r = match (&self.tela, &mut self.motor) {
                    (Tela::Autenticado(estado), Some(motor)) => {
                        Some(motor.adicionar_empresa(&estado.sessao, &razao, &cnpj))
                    }
                    _ => None,
                };
                match r {
                    Some(Ok(_)) => {
                        notificar(
                            ctx,
                            Notificacao::sucesso(format!("{razao} entrou no grupo")).detalhe(
                                "Troque de empresa pelo nome dela, no rodapé da barra lateral.",
                            ),
                        );
                        if let (Tela::Autenticado(estado), Some(motor)) =
                            (&mut self.tela, &self.motor)
                        {
                            estado.empresas =
                                motor.empresas_do_grupo(&estado.sessao).unwrap_or_default();
                            estado.settings.cnpj_adicionado(motor, &estado.sessao);
                        }
                    }
                    Some(Err(e)) => notificar(ctx, Notificacao::erro(e.mensagem)),
                    None => {}
                }
            }
            Acao::AlternarTema => self.tema = self.tema.alternado(),
            Acao::AlternarSidebar => self.sidebar_expandida = !self.sidebar_expandida,
            Acao::TentarNovamente => self.tela = Tela::Carregando,
            Acao::VerificarAtualizacoes => {
                if self.verificando_atualizacao {
                    notificar(ctx, Notificacao::info("Já verificando..."));
                } else {
                    self.verificando_atualizacao = true;
                    notificar(ctx, Notificacao::carregando("Verificando atualizações..."));
                    verificar_atualizacoes_em_segundo_plano(
                        self.canal_atualizacao.0.clone(),
                        ctx.clone(),
                    );
                }
            }
            Acao::AbrirPastaDeRegistros => {
                let pasta = diagnostico::pasta_de_logs(&diretorio_de_dados());
                if let Err(e) = open::that_detached(&pasta) {
                    notificar(
                        ctx,
                        Notificacao::erro("Não foi possível abrir a pasta de registros")
                            .detalhe(format!("{}: {e}", pasta.display())),
                    );
                }
            }
            Acao::InstalarAtualizacao => match self.atualizacao_disponivel.clone() {
                // A pílula da barra de título já mostra o andamento ("Baixando v0.3.0…").
                Some(_) if self.instalando_atualizacao => {}
                Some(v) => {
                    self.instalando_atualizacao = true;
                    instalar_atualizacao_em_segundo_plano(
                        v,
                        self.canal_atualizacao.0.clone(),
                        ctx.clone(),
                    );
                }
                None => notificar(
                    ctx,
                    Notificacao::info("Nenhuma atualização disponível")
                        .detalhe("Verifique com \"Verificar atualizações\" primeiro."),
                ),
            },
            Acao::AdminCriado(login) => {
                self.assistente_na_entrada = true;
                self.tela = Tela::Login(Box::new(login::EstadoLogin::com_login(login)));
            }
            Acao::LoginOk(entrada) => match *entrada {
                login::Entrada::Local(sessao) => {
                    self.entrar(sessao);
                    if std::mem::take(&mut self.assistente_na_entrada) {
                        self.abrir_assistente();
                    } else {
                        self.abrir_primeiros_passos();
                    }
                }
                login::Entrada::Remota(motor, sessao) => {
                    // A partir daqui todas as telas falam com o servidor.
                    self.motor = Some(*motor);
                    self.entrar(sessao);
                    self.abrir_primeiros_passos();
                }
            },
            Acao::MudarArea(area) => {
                if let (Tela::Autenticado(estado), Some(motor)) = (&mut self.tela, &self.motor) {
                    if estado.area != area {
                        estado.area = area;
                        // Entrar numa área sempre traz dados frescos — sem depender de um botão.
                        estado.recarregar_area(motor);
                    }
                }
            }
        }

        // Toasts — por último, para ficar acima de tudo (inclusive de qualquer dialog).
        Notificacoes::mostrar(ctx);

        #[cfg(feature = "demo")]
        if let Some(demo) = &mut self.demo {
            demo.quadro(ctx);
        }

        // Linux: o egui liga o IME (set_ime_allowed) assim que um campo de texto ganha foco, e
        // então o Wayland/ibus passa a entregar o texto composto (á, ã, ç) como `Ime::Commit`
        // — que o egui-winit ignora no Linux (emilk/egui#5008). Resultado: tecla morta não
        // escrevia nada. Zerado aqui, no fim do quadro (o campo de texto o marca durante o
        // `update`), o egui não pede IME e o winit compõe as teclas mortas sozinho (xkb).
        #[cfg(target_os = "linux")]
        ctx.output_mut(|o| o.ime = None);
    }
}

#[cfg(all(test, not(target_os = "windows")))]
mod testes_caminho_da_base {
    use super::diretorio_de_dados;

    // Um teste só, sequencial: `env::set_var` é global ao processo e `cargo test` roda
    // testes em paralelo por padrão — dois testes mexendo em XDG_DATA_HOME/HOME ao mesmo
    // tempo se atropelariam.
    #[test]
    fn resolve_por_xdg_e_por_home() {
        // SAFETY: só este teste mexe nessas duas variáveis, e o faz sequencialmente.
        unsafe {
            std::env::set_var("XDG_DATA_HOME", "/tmp/cardeal-teste-xdg");
            std::env::remove_var("HOME");
        }
        assert_eq!(
            diretorio_de_dados(),
            std::path::PathBuf::from("/tmp/cardeal-teste-xdg/cardeal")
        );

        // SAFETY: idem — sequencial dentro do mesmo teste.
        unsafe {
            std::env::remove_var("XDG_DATA_HOME");
            std::env::set_var("HOME", "/tmp/cardeal-teste-home");
        }
        assert_eq!(
            diretorio_de_dados(),
            std::path::PathBuf::from("/tmp/cardeal-teste-home/.local/share/cardeal")
        );
    }
}

/// Abre nas Configurações a tela do passo do assistente.
fn abrir_passo(estado: &mut EstadoAutenticado, motor: &Motor, passo: assistente::Passo) {
    let s = &estado.sessao;
    match passo.tela() {
        assistente::Tela::Empresa => estado.settings.abrir_empresa(motor, s),
        assistente::Tela::Fiscal(None) => estado.settings.abrir_fiscal(motor, s),
        assistente::Tela::Fiscal(Some(secao)) => estado.settings.abrir_fiscal_em(motor, s, secao),
        assistente::Tela::Acesso => estado.settings.abrir_acesso(motor, s),
    }
}
