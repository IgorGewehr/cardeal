//! Galeria viva do design system Rubro — `docs/12-ui-ux.md` §7.
//!
//! `cargo run -p cardeal-ui --example galeria`. Mostra cada camada já construída para
//! conferência visual — o mais próximo de um "teste" de pixels antes de screenshot-diff.

use cardeal_kernel::Dinheiro;
use cardeal_modkit::Icone;
use cardeal_ui::atoms::{
    desenhar_icone, superficie_clicavel, Botao, BotaoChevron, BotaoJanela, Caixa, CampoTexto,
    CodigoQr, Divisor, Etiqueta, Rotulo, Spinner, Tecla, TipoBotaoJanela, Tom, ValorDinheiro,
};
use cardeal_ui::molecules::{
    Abas, AcaoRegistro, AcoesLinha, AcoesRegistro, BarraFiltros, CabecalhoTela, Campo, CampoBusca,
    CartaoAtalho, CartaoKpi, EstadoVazio, IndicadorPassos, ItemDeLista, LinhaDeAcao, LinhaDoTempo,
    MenuAcoes, PassoLinhaDoTempo, SeletorMes, SeletorOpcao, Severidade, SituacaoPasso,
};
use cardeal_ui::organisms::{
    dialogo_confirmacao, dialogo_confirmacao_primaria, notificar, AbasEmGrupos, AcaoDaBarra,
    ArvoreHierarquia, ColunaGrade, ColunasCartoes, ColunasDialogo, CondicaoPagamento,
    DecomposicaoDePreco, Dialogo, Gaveta, Grade, Grupo, Janela, LinhaDecomposicao, Notificacao,
    Notificacoes, Ordenacao, Painel, PainelMargem, PreviaRelatorio, SeletorEmArvore,
    SeletorPagamento,
};
use cardeal_ui::organisms::{ColunaPrevia, LinhaPrevia};
use cardeal_ui::tokens::{instalar_estilo, instalar_fontes, Espaco, Rubro, Tema, TemaUi};
use eframe::egui;

/// `GALERIA_CAPTURA=/tmp/x.png` salva um PNG e sai (conferência visual sem abrir a mão);
/// `GALERIA_ROLAR=<px>` rola a galeria antes; `GALERIA_DIALOGO=pequeno|medio|grande|amplo|
/// gaveta|confirmacao|confirmacao-primaria` abre um diálogo; `GALERIA_TEMA=escuro` usa o
/// tema escuro.
fn main() -> eframe::Result<()> {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut opcoes = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1100.0, 1000.0]),
        ..Default::default()
    };
    // Windows: sem o OpenGL, como no `main` do cardeal-desktop — o driver OpenGL antigo da
    // Intel derruba qualquer app wgpu que o inicialize (0xC0000005 antes da primeira tela).
    // `WGPU_BACKEND` ainda força outro numa máquina sem Vulkan.
    #[cfg(windows)]
    {
        use eframe::egui_wgpu::wgpu;
        opcoes.wgpu_options.supported_backends =
            wgpu::util::backend_bits_from_env().unwrap_or(wgpu::Backends::VULKAN);
    }
    eframe::run_native(
        "Galeria Rubro",
        opcoes,
        Box::new(|cc| {
            let tema = if std::env::var("GALERIA_TEMA").is_ok_and(|t| t == "escuro") {
                Tema::Escuro
            } else {
                Tema::Claro
            };
            egui_extras::install_image_loaders(&cc.egui_ctx);
            instalar_fontes(&cc.egui_ctx);
            instalar_estilo(&cc.egui_ctx, tema);
            Ok(Box::new(Galeria {
                tema,
                dialogo: std::env::var("GALERIA_DIALOGO").ok(),
                janela: std::env::var("GALERIA_JANELA").is_ok(),
                captura: std::env::var("GALERIA_CAPTURA").ok().map(Into::into),
                rolar: std::env::var("GALERIA_ROLAR")
                    .ok()
                    .and_then(|v| v.parse().ok()),
                ..Galeria::default()
            }))
        }),
    )
}

#[derive(Default)]
struct Galeria {
    tema: Tema,
    campo: String,
    campo_erro: String,
    campo_multilinha: String,
    campo_data: String,
    celulas: [String; 3],
    busca: String,
    lista_busca: String,
    lista_filtro: Option<u8>,
    lista_ordenacao: Ordenacao,
    lista_ultima_acao: String,
    arvore_recolhidos: std::collections::HashSet<cardeal_kernel::Id>,
    arvore_selecionado: Option<cardeal_kernel::Id>,
    arvore_nos: Vec<cardeal_ui::organisms::NoArvore>,
    seletor_arvore: Option<cardeal_kernel::Id>,
    seletor_estado: cardeal_ui::organisms::EstadoSeletorArvore,
    motivo: String,
    marcada: bool,
    item_ativo: usize,
    opcao: Option<u8>,
    pagamento: CondicaoPagamento<u8, u8>,
    aba: u8,
    dialogo: Option<String>,
    captura: Option<std::path::PathBuf>,
    janela: bool,
    rolar: Option<f32>,
    quadros: u32,
    pediu_captura: bool,
}

/// Linhas fictícias da listagem de exemplo: (produto, disponível, situação).
const PRODUTOS_DEMO: [(&str, i64, &str); 4] = [
    ("Tela LCD 15.6\" Dell Latitude", 4, "ok"),
    ("Bateria Notebook Acer AS10D", 0, "sem estoque"),
    ("Memória DDR4 8GB Kingston", 12, "ok"),
    ("Cooler Notebook Lenovo G40", 1, "baixo"),
];

impl Galeria {
    fn arvore(&mut self, ui: &mut egui::Ui) {
        self.garantir_arvore();
        let resposta = ArvoreHierarquia::nova(&self.arvore_nos, &mut self.arvore_recolhidos)
            .selecionado(self.arvore_selecionado)
            .mostrar(ui, |ui, no| {
                ui.add(Etiqueta::neutra(
                    ["Grupo", "Subgrupo", "Categoria", "Subcategoria"][usize::from(no.nivel - 1)],
                ));
            });
        if resposta.clicado.is_some() {
            self.arvore_selecionado = resposta.clicado;
        }
    }

    /// O seletor em árvore do cadastro de produto: caminho no campo, painel com busca.
    /// `GALERIA_SELETOR=1` abre o painel no primeiro quadro (para a captura).
    fn seletor_em_arvore(&mut self, ui: &mut egui::Ui) {
        self.garantir_arvore();
        // Na lista de escolha o apoio (código, contagem) só pesa: nós enxutos.
        let nos: Vec<_> = self
            .arvore_nos
            .iter()
            .cloned()
            .map(|n| cardeal_ui::organisms::NoArvore { apoio: None, ..n })
            .collect();
        let abrir = self.quadros == 0 && std::env::var("GALERIA_SELETOR").is_ok();
        SeletorEmArvore::novo(
            "Grupo do produto",
            &mut self.seletor_arvore,
            &nos,
            &mut self.seletor_estado,
        )
        .marcador("Selecione o grupo…")
        .opcao_vazia("Todos os grupos")
        .abrir(abrir)
        .mostrar(ui);
    }

    fn garantir_arvore(&mut self) {
        use cardeal_ui::organisms::NoArvore;
        if self.arvore_nos.is_empty() {
            let no = |nivel: u8, rotulo: &str, apoio: &str, filhos: bool| NoArvore {
                id: cardeal_kernel::Id::novo(),
                nivel,
                rotulo: rotulo.to_owned(),
                apoio: Some(apoio.to_owned()),
                tem_filhos: filhos,
            };
            self.arvore_nos = vec![
                no(1, "Bebidas", "BEB · 18 produtos", true),
                no(2, "Refrigerantes", "REF · 12 produtos", true),
                no(3, "Garrafa PET", "PET · 7 produtos", true),
                no(4, "2 litros", "2L · 4 produtos", false),
                no(4, "600 ml", "600 · 3 produtos", false),
                no(3, "Lata", "LAT · 5 produtos", false),
                no(2, "Sucos", "SUC · 6 produtos", false),
                no(1, "Alimentos", "ALI · 40 produtos", false),
            ];
        }
    }

    /// A listagem-padrão de cadastro, do jeito que uma tela deve montá-la: só componentes,
    /// nenhum `egui` cru. É a referência para estoque, clientes e OS.
    fn listagem(&mut self, ui: &mut egui::Ui) {
        BarraFiltros::nova(&mut self.lista_busca)
            .marcador("Buscar por nome ou NCM")
            .filtro(|ui| {
                SeletorOpcao::novo("Situação", &mut self.lista_filtro)
                    .sem_rotulo()
                    .placeholder("Todas as situações")
                    .opcao(0, "Todas as situações")
                    .opcao(1, "Sem estoque")
                    .mostrar(ui);
            })
            .acao(|ui| {
                ui.add(Botao::secundario("Exportar").pequeno());
            })
            .mostrar(ui);

        let termo = self.lista_busca.trim().to_lowercase();
        let linhas: Vec<_> = PRODUTOS_DEMO
            .iter()
            .filter(|(nome, _, _)| termo.is_empty() || nome.to_lowercase().contains(&termo))
            .filter(|(_, _, sit)| self.lista_filtro != Some(1) || *sit == "sem estoque")
            .collect();
        let mut acao = None;
        let resposta = Grade::nova(vec![
            ColunaGrade::nova("Produto"),
            ColunaGrade::nova("Disponível").largura(130.0).numero(),
            ColunaGrade::nova("Situação").largura(140.0),
            ColunaGrade::nova("Ações").largura(AcoesRegistro::LARGURA_COLUNA),
        ])
        .id_salt("galeria-listagem")
        .com_acoes()
        .ordenacao(self.lista_ordenacao.atual())
        .vazio("Nenhum produto para essa busca.")
        .mostrar(ui, linhas.len(), |i, row| {
            let (nome, qtd, situacao) = linhas[i];
            row.col(|ui| {
                ui.add(Rotulo::interface((*nome).to_owned()));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(qtd.to_string()));
            });
            row.col(|ui| {
                ui.add(match *situacao {
                    "sem estoque" => Etiqueta::negativa("Sem estoque"),
                    "baixo" => Etiqueta::atencao("Abaixo do ponto"),
                    _ => Etiqueta::positiva("Em dia"),
                });
            });
            row.col(|ui| {
                acao = AcoesRegistro::novo().mostrar(ui).map(|a| (a, *nome));
            });
        });
        // A tela reordenaria os dados aqui; a galeria só registra o clique (a seta ▲/▼ já
        // mostra o resultado).
        self.lista_ordenacao.clicar(&resposta);
        if let Some((a, nome)) = acao {
            self.lista_ultima_acao = match a {
                AcaoRegistro::Editar => format!("Editar: {nome}"),
                AcaoRegistro::Excluir => format!("Excluir: {nome}"),
            };
        }
        if !self.lista_ultima_acao.is_empty() {
            ui.add(Rotulo::interface(self.lista_ultima_acao.clone()).cor(ui.cores().texto_medio));
        }

        // Ações que não são Editar · Excluir (uma conta bancária): AcoesLinha, mesmo
        // comportamento — cinza em repouso, cor na linha sob o ponteiro.
        ui.add_space(Espaco::E16);
        Grade::nova(vec![
            ColunaGrade::nova("Conta"),
            ColunaGrade::nova("").largura(300.0),
        ])
        .id_salt("galeria-acoes-linha")
        .com_acoes()
        .mostrar(ui, 2, |i, row| {
            row.col(|ui| {
                ui.add(Rotulo::interface(["Caixa", "Banco do Brasil"][i]));
            });
            row.col(|ui| {
                let _ = AcoesLinha::novas(&["Extrato", "Saldo inicial", "Desativar"])
                    .perigosa(2)
                    .mostrar(ui);
            });
        });

        // Central (a de relatórios do financeiro): cartões inteiros clicáveis, três por linha.
        ui.add_space(Espaco::E16);
        ui.columns(3, |colunas| {
            for (coluna, (t, d)) in colunas.iter_mut().zip([
                (
                    "Contas a pagar por vencimento",
                    "Vencidas, hoje, 7, 15 e 30 dias.",
                ),
                ("Recebimentos por dia", "O que entrou em cada dia, de quem."),
                ("DRE", "Receitas, custos e o lucro do período."),
            ]) {
                let _ = CartaoAtalho::novo(t, d).mostrar(coluna);
            }
        });

        // O mês em foco (DRE, comissões, SPED, finanças pessoais): sempre o mesmo seletor.
        ui.add_space(Espaco::E16);
        let _ = SeletorMes::novo(cardeal_kernel::Competencia::nova(2026, 11))
            .com_atual(cardeal_kernel::Competencia::nova(2026, 12))
            .mostrar(ui);
    }

    /// A grade de contas a receber: uma parcela quitada mantém o valor real e o quanto entrou;
    /// o saldo (que só existe em aberto) vira "—". Vencimento em vermelho só para o que está
    /// em aberto e atrasado.
    fn parcelas(ui: &mut egui::Ui) {
        let linhas: [(&str, &str, i64, i64, &str); 3] = [
            ("Maira", "14/09/2026", 16000, 16000, "quitada"),
            ("Amanda Martini", "15/09/2026", 8500, 3000, "parcial"),
            ("Oficina Silva", "30/09/2026", 42000, 0, "aberta"),
        ];
        Grade::nova(vec![
            ColunaGrade::nova("Contraparte"),
            ColunaGrade::nova("Vencimento").largura(120.0),
            ColunaGrade::nova("Valor").largura(120.0).numero(),
            ColunaGrade::nova("Recebido").largura(120.0).numero(),
            ColunaGrade::nova("Saldo").largura(120.0).numero(),
            ColunaGrade::nova("Estado").largura(120.0),
        ])
        .id_salt("galeria-parcelas")
        .selecionavel(None)
        .mostrar(ui, linhas.len(), |i, row| {
            let (nome, venc, original, baixado, estado) = linhas[i];
            let saldo = original - baixado;
            let em_aberto = estado != "quitada";
            row.col(|ui| {
                ui.add(Rotulo::interface(nome.to_owned()));
            });
            row.col(|ui| {
                let r = Rotulo::interface(venc.to_owned());
                ui.add(if em_aberto && i == 1 {
                    r.cor(ui.cores().negativo)
                } else {
                    r
                });
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(Dinheiro::centavos(original)).neutro());
            });
            row.col(|ui| {
                if baixado == 0 {
                    ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
                } else {
                    ui.add(ValorDinheiro::novo(Dinheiro::centavos(baixado)));
                }
            });
            row.col(|ui| {
                if em_aberto && saldo != 0 {
                    ui.add(ValorDinheiro::novo(Dinheiro::centavos(saldo)).neutro());
                } else {
                    ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
                }
            });
            row.col(|ui| {
                ui.add(match estado {
                    "quitada" => Etiqueta::positiva("Recebida"),
                    "parcial" => Etiqueta::negativa("Parcial · vencida"),
                    _ => Etiqueta::neutra("Aberta"),
                });
            });
        });
    }

    /// Salva a captura pedida por `GALERIA_CAPTURA` quando ela chega, e fecha.
    fn tratar_captura(&mut self, ctx: &egui::Context) {
        let Some(destino) = &self.captura else { return };
        self.quadros += 1;
        if self.quadros >= 12 && !self.pediu_captura {
            self.pediu_captura = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
        let imagem = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(img) = imagem {
            let [w, h] = img.size;
            image::save_buffer(
                destino,
                img.as_raw(),
                u32::try_from(w).unwrap_or(0),
                u32::try_from(h).unwrap_or(0),
                image::ColorType::Rgba8,
            )
            .expect("gravando o PNG");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else {
            ctx.request_repaint();
        }
    }

    /// O diálogo aberto por um dos botões da seção "Diálogo".
    fn dialogo_aberto(&mut self, ctx: &egui::Context) {
        let Some(tamanho) = self.dialogo.clone() else {
            return;
        };
        if tamanho == "confirmacao" || tamanho == "confirmacao-primaria" {
            let resposta = if tamanho == "confirmacao" {
                dialogo_confirmacao(
                    ctx,
                    "Excluir o cliente Maria Souza?",
                    "O cadastro sai das listas. As vendas e OS dela continuam no histórico.",
                    "Excluir",
                )
            } else {
                dialogo_confirmacao_primaria(
                    ctx,
                    "Atualizar o Lunno para a versão 0.3.0?",
                    "O Lunno baixa a versão nova, confere o arquivo e reabre sozinho. Salve \
                     o que estiver digitando antes.",
                    "Atualizar e reabrir",
                )
            };
            if resposta.fechar {
                self.dialogo = None;
            }
            return;
        }
        if tamanho == "amplo" {
            let passos = passos_demo();
            let fechar = Dialogo::nova("OS #2 · Samsung Galaxy A52")
                .descricao("Maria Souza · aguardando aprovação do orçamento")
                .selo("Aguardando aprovação", Tom::Atencao)
                .amplo()
                .mostrar(
                    ctx,
                    &mut self.motivo,
                    |ui, motivo| {
                        ColunasDialogo::nova("galeria-amplo").mostrar(
                            ui,
                            motivo,
                            |ui, _| {
                                Painel::novo()
                                    .plano()
                                    .compacto()
                                    .titulo("Andamento")
                                    .mostrar(ui, |ui| ui.add(LinhaDoTempo::nova(&passos)));
                            },
                            |ui, motivo| {
                                Painel::novo()
                                    .plano()
                                    .titulo("Laudo técnico")
                                    .mostrar(ui, |ui| {
                                        ui.add(
                                            Campo::novo("Problema relatado", motivo).multilinha(3),
                                        );
                                    });
                            },
                        );
                    },
                    |ui, _| {
                        ui.add(Botao::primario("Aprovar orçamento"));
                        ui.add(Botao::fantasma("Fechar"));
                    },
                );
            if fechar {
                self.dialogo = None;
            }
            return;
        }
        if tamanho == "gaveta" {
            let passos = passos_demo();
            let fechar = Gaveta::nova("OS #2 · Samsung Galaxy A52")
                .subtitulo("Maria Souza · aguardando aprovação")
                .mostrar(
                    ctx,
                    &mut self.motivo,
                    |ui, _| {
                        ui.add(Rotulo::titulo_secao("Linha do tempo"));
                        ui.add_space(Espaco::E8);
                        ui.add(LinhaDoTempo::nova(&passos));
                    },
                    |ui, _| {
                        ui.add(Botao::primario("Aprovar orçamento"));
                        ui.add(Botao::secundario("Fechar"));
                    },
                );
            if fechar {
                self.dialogo = None;
            }
            return;
        }
        let base = Dialogo::nova("Cancelar cupom nº 4087 — R$ 31,33")
            .descricao("A venda em andamento é encerrada e o cancelamento fica registrado.");
        let base = match tamanho.as_str() {
            "pequeno" => base.pequeno(),
            "medio" => base.medio(),
            _ => base,
        };
        let fechar = base.mostrar(
            ctx,
            &mut self.motivo,
            |ui, motivo| {
                ui.add(
                    Campo::novo("Motivo", motivo)
                        .obrigatorio()
                        .marcador("Cliente desistiu da compra"),
                );
            },
            |ui, _| {
                ui.add(Botao::destrutivo("Cancelar cupom").atalho("Enter"));
                ui.add(Botao::secundario("Voltar").atalho("Esc"));
            },
        );
        if fechar {
            self.dialogo = None;
        }
    }
}

impl eframe::App for Galeria {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.janela {
            let atualizar = Janela::nova(10.0, 40.0).barra_titulo(
                ctx,
                self.tema,
                (
                    "bytes://lunno-logo.png",
                    include_bytes!("../../../assets/marca/lunno-icone-256.png"),
                ),
                "Lunno",
                Some("Loja Exemplo LTDA"),
                Some(
                    AcaoDaBarra::nova("Atualizar para v0.3.0")
                        .dica("Baixa a versão nova e reabre o Lunno"),
                ),
            );
            if atualizar {
                self.dialogo = Some("confirmacao-primaria".to_owned());
            }
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            CabecalhoTela::novo("Galeria Rubro").mostrar(ui, |ui| {
                if ui
                    .add(Botao::secundario("Alternar tema").atalho("Ctrl+Shift+D"))
                    .clicked()
                {
                    self.tema = self.tema.alternado();
                    instalar_estilo(ui.ctx(), self.tema);
                }
            });

            let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
            if let Some(px) = self.rolar {
                area = area.vertical_scroll_offset(px);
            }
            area.show(ui, |ui| {
                ui.add(Rotulo::titulo_secao("Botões"));
                ui.horizontal_wrapped(|ui| {
                    ui.add(Botao::primario("Finalizar venda").atalho("F2"));
                    ui.add(Botao::secundario("Cancelar"));
                    ui.add(Botao::fantasma("Ver detalhes"));
                    ui.add(Botao::destrutivo("Excluir"));
                    ui.add(Botao::primario("Desabilitado").habilitado(false));
                });
                ui.add_space(Espaco::E8);
                // `.tom()`: a cor diz o lado do dinheiro (entra = positivo, sai = negativo).
                ui.horizontal_wrapped(|ui| {
                    ui.add(Botao::primario("+ A receber").tom(Tom::Positivo));
                    ui.add(Botao::secundario("+ A pagar").tom(Tom::Negativo));
                    ui.add(Botao::secundario("Aviso").tom(Tom::Atencao));
                    ui.add(Botao::fantasma("+ Nova categoria").pequeno().tom(Tom::Neutro));
                });
                ui.add_space(Espaco::E8);
                ui.add(Botao::primario("Botão de largura cheia").preenche_largura());

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Carregamento"));
                ui.horizontal(|ui| {
                    ui.add(Spinner::novo());
                    ui.add_space(Espaco::E16);
                    ui.add(Spinner::novo().pequeno());
                    ui.add_space(Espaco::E16);
                    ui.add(Botao::primario("Emitindo…").carregando(true));
                    ui.add(Botao::secundario("Salvando…").carregando(true));
                });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("QR Code (sempre escuro sobre claro)"));
                ui.add(CodigoQr::novo("otpauth://totp/Cardeal:demo?secret=GEZDGNBVGY3TQOJQ").lado(140.0));

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Notificações (toast)"));
                ui.horizontal_wrapped(|ui| {
                    if ui.add(Botao::primario("Sucesso")).clicked() {
                        notificar(ui.ctx(), Notificacao::sucesso("Cliente cadastrado"));
                    }
                    if ui.add(Botao::destrutivo("Erro")).clicked() {
                        notificar(
                            ui.ctx(),
                            Notificacao::erro("Documento inválido: dígito verificador não confere")
                                .detalhe("Confira o CPF informado e tente de novo."),
                        );
                    }
                    if ui.add(Botao::secundario("Aviso")).clicked() {
                        notificar(ui.ctx(), Notificacao::aviso("3 títulos vencem hoje"));
                    }
                    if ui.add(Botao::secundario("Info")).clicked() {
                        notificar(ui.ctx(), Notificacao::info("Backup concluído às 03:00"));
                    }
                    if ui.add(Botao::fantasma("NFC-e (loading → ok)")).clicked() {
                        let id = egui::Id::new("galeria-fiscal");
                        notificar(ui.ctx(), Notificacao::carregando("Emitindo NFC-e…").id(id));
                        let ctx = ui.ctx().clone();
                        // Simula a resposta chegando ~1,5s depois.
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_millis(1500));
                            notificar(
                                &ctx,
                                Notificacao::sucesso("NFC-e autorizada — venda #4821").id(id),
                            );
                        });
                    }
                });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Tipografia"));
                ui.add(Rotulo::titulo_tela("Título de tela"));
                ui.add(Rotulo::titulo_secao("Título de seção"));
                ui.add(Rotulo::sobrelinha("Sobrelinha — acima de valor ou grupo"));
                ui.add(Rotulo::campo("Rótulo de campo"));
                ui.add(Rotulo::interface("Texto de interface padrão"));
                ui.add(Rotulo::apoio(
                    "Texto de apoio: a explicação ou dica, um degrau abaixo do corpo.",
                ));
                ui.add(ValorDinheiro::novo(Dinheiro::reais(1234)).com_sinal());
                ui.add(ValorDinheiro::novo(Dinheiro::reais(-560)).com_sinal());
                ui.add(ValorDinheiro::novo(Dinheiro::reais(14_498)).neutro().forte());
                ui.add(Rotulo::codigo(
                    "35260912345678901234550010000123451987654321",
                ));

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Campos"));
                ui.add(
                    CampoTexto::novo(&mut self.campo)
                        .rotulo("Campo simples")
                        .marcador("digite algo"),
                );
                ui.add_space(Espaco::E8);
                ui.add(Rotulo::campo("Numérico e compacto (célula de grade)"));
                ui.columns(3, |cols| {
                    for (col, celula) in cols.iter_mut().zip(self.celulas.iter_mut()) {
                        col.add(CampoTexto::novo(celula).numerico().compacto().marcador("0,00"));
                    }
                });
                ui.add_space(Espaco::E8);
                ui.add(
                    Campo::novo("Campo com erro", &mut self.campo_erro)
                        .erro(Some("CNPJ inválido — 14 dígitos")),
                );
                ui.add_space(Espaco::E8);
                ui.add(
                    Campo::novo("Data (digite ou escolha no calendário)", &mut self.campo_data)
                        .mascara(cardeal_ui::molecules::Mascara::Data),
                );
                ui.add_space(Espaco::E12);
                ui.add(
                    Campo::novo("Campo de várias linhas", &mut self.campo_multilinha)
                        .multilinha(3)
                        .marcador("Olá, {nome}! Passando para lembrar…"),
                );
                ui.add_space(Espaco::E8);
                // As ações de vez em quando de um cabeçalho, atrás de um botão só.
                let _ = MenuAcoes::novo("Mais…")
                    .item("Recorrências")
                    .item_explicado("Importar contas em aberto…", "Planilha do sistema antigo")
                    .mostrar(ui);
                ui.add_space(Espaco::E8);
                SeletorOpcao::novo("Seletor de opção", &mut self.opcao)
                    .opcoes([(1_u8, "Dinheiro"), (2, "Pix"), (3, "Cartão de crédito")])
                    .mostrar(ui);
                ui.add_space(Espaco::E12);
                // Mais de LIMIAR_BUSCA opções: o painel abre com a busca focada.
                SeletorOpcao::novo("Seletor longo (com busca)", &mut self.opcao)
                    .opcoes(
                        [
                            "Água",
                            "Aluguel",
                            "Assessoria contábil",
                            "Energia elétrica",
                            "Internet",
                            "Impostos sobre vendas",
                            "Material de escritório",
                            "Pró-labore",
                            "Salários",
                            "Telefone",
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, t)| (u8::try_from(i).unwrap_or(0) + 10, t)),
                    )
                    .mostrar(ui);

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Seletor de pagamento (faturar OS, dar baixa)"));
                let resposta = SeletorPagamento::novo("galeria-pagamento", &mut self.pagamento)
                    .com_prazo()
                    .meio(1_u8, "Dinheiro", false)
                    .meio(2, "Pix", true)
                    .meio(3, "Cartão", true)
                    .contas([(1_u8, "Nubank (1.1.2.01)"), (2, "Banco do Brasil (1.1.2.02)")])
                    .com_pendente("Já pago")
                    .mostrar(ui);
                if resposta.pediu_nova_conta {
                    notificar(ui.ctx(), Notificacao::info("A tela abre o cadastro de conta"));
                }

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Abas (pílula deslizante)"));
                if let Some(n) = Abas::nova(&[
                    (0_u8, "Visão geral"),
                    (1, "A receber"),
                    (2, "A pagar"),
                    (3, "Fluxo"),
                ])
                .selecionada(self.aba)
                .mostrar(ui)
                {
                    self.aba = n;
                }
                ui.add_space(Espaco::E12);
                ui.add(Rotulo::apoio(
                    "Navegação (as abas de primeiro nível da tela): .navegacao()",
                ));
                if let Some(n) = Abas::nova(&[
                    (0_u8, "Visão geral"),
                    (1, "A receber"),
                    (2, "A pagar"),
                    (3, "Fluxo"),
                ])
                .navegacao()
                .selecionada(self.aba)
                .id_salt("abas-navegacao")
                .mostrar(ui)
                {
                    self.aba = n;
                }

                ui.add_space(Espaco::E12);
                ui.add(Rotulo::apoio(
                    "AbasEmGrupos (módulo com muitas telas): grupos no topo, subabas do grupo",
                ));
                let grupos = [
                    Grupo::novo("Visão geral", vec![(0_u8, "Visão geral")]),
                    Grupo::novo("A receber", vec![(1, "Contas a receber"), (4, "Cobrança")]),
                    Grupo::novo("Caixa e bancos", vec![(3, "Movimento"), (5, "Conciliação")]),
                ];
                if let Some(n) = AbasEmGrupos::novas(&grupos, self.aba)
                    .id_salt("abas-em-grupos-galeria")
                    .mostrar(ui)
                {
                    self.aba = n;
                }

                ui.add_space(Espaco::E12);
                ui.add(cardeal_ui::molecules::MensagemErro::nova(
                    "MensagemErro: a consulta falhou — tente de novo (F5).",
                ));

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Etiquetas de estado"));
                ui.horizontal_wrapped(|ui| {
                    ui.add(Etiqueta::nova("Rascunho", Tom::Neutro));
                    ui.add(Etiqueta::nova("Enviado", Tom::Info));
                    ui.add(Etiqueta::nova("Aprovado", Tom::Positivo));
                    ui.add(Etiqueta::nova("Vence hoje", Tom::Atencao));
                    ui.add(Etiqueta::nova("Recusado", Tom::Negativo));
                });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Cartões de KPI"));
                ui.columns(3, |cols| {
                    cols[0].add(
                        CartaoKpi::novo("A receber", Dinheiro::reais(12480)).variacao("7 títulos"),
                    );
                    cols[1].add(
                        CartaoKpi::novo("A pagar", Dinheiro::reais(-8420)).variacao("3 títulos"),
                    );
                    cols[2].add(
                        CartaoKpi::novo("Saldo", Dinheiro::reais(48230))
                            .variacao("▲ 4,2% vs ontem"),
                    );
                });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Linha de ação"));
                LinhaDeAcao::novo(Severidade::Critica, "3 títulos vencem hoje", "Cobrar")
                    .valor(Dinheiro::reais(8420))
                    .subtitulo("Fornecedor Alfa, Beta, Gama")
                    .mostrar(ui);

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Navegação (linha clicável)"));
                for (i, nome) in ["Pulso", "Ordens de Serviço", "Estoque"].iter().enumerate() {
                    if superficie_clicavel(ui, self.item_ativo == i, 40.0, |ui| {
                        desenhar_icone(ui, Icone::Estoque, 18.0, ui.cores().texto);
                        ui.add_space(Espaco::E12);
                        ui.add(Rotulo::interface(*nome));
                    })
                    .clicked()
                    {
                        self.item_ativo = i;
                    }
                }

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Painel (elevado · plano · realce)"));
                ui.columns(3, |cols| {
                    Painel::novo()
                        .titulo("Elevado")
                        .ajuda("A explicação da seção fica aqui, no \"?\": aparece com o mouse por cima.")
                        .mostrar(&mut cols[0], |ui| {
                            ui.add(Rotulo::interface("O cartão padrão, com sombra mínima."));
                        });
                    Painel::novo().plano().titulo("Plano").mostrar_com_acoes(
                        &mut cols[1],
                        |ui| {
                            ui.add(Etiqueta::info("3"));
                        },
                        |ui| {
                            ui.add(Rotulo::interface("Sem sombra, com ação no cabeçalho."));
                        },
                    );
                    Painel::novo()
                        .realce(Tom::Positivo)
                        .titulo("Realce")
                        .mostrar(&mut cols[2], |ui| {
                            ui.add(Rotulo::interface("Venda finalizada · troco R$ 19,00"));
                        });
                });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "Gráfico de linha (realizado cheio · projeção tracejada)",
                ));
                let rotulos: Vec<String> = (0..90).map(|d| format!("{:02}/{:02}", 1 + d % 28, 1 + d / 28)).collect();
                let valores: Vec<f64> = (0..90)
                    .map(|d| 120_000.0 + 18_000.0 * (f64::from(d) / 9.0).sin() + f64::from(d) * 300.0)
                    .collect();
                cardeal_ui::organisms::GraficoLinha::novo(
                    &rotulos,
                    &valores,
                    30,
                    ui.cores().rubro,
                )
                .mostrar(ui);

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "Colunas de cartões (Configurações: lado a lado na tela larga, empilhados na estreita)",
                ));
                ColunasCartoes::nova(420.0).mostrar(
                    ui,
                    &mut (),
                    |ui, ()| {
                        Painel::novo().titulo("Dados da empresa").mostrar(ui, |ui| {
                            ui.add(Rotulo::interface("O cartão que mais se usa vem à esquerda."));
                        });
                        ui.add_space(Espaco::E16);
                        Painel::novo().titulo("Grupo de CNPJs").mostrar(ui, |ui| {
                            ui.add(Rotulo::interface("Cada coluna desce por conta própria."));
                        });
                    },
                    |ui, ()| {
                        Painel::novo().titulo("Identidade").mostrar(ui, |ui| {
                            ui.add(Rotulo::interface("Empilhado, este vem depois."));
                        });
                    },
                );

                ui.add_space(Espaco::E24);
                ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
                    "Título com ajuda",
                    "Explicação da seção: aparece ao passar o mouse no \"?\".",
                ));
                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Divisor · Tecla · Etiqueta com ponto"));
                ui.add(Divisor::novo());
                ui.add_space(Espaco::E8);
                ui.horizontal(|ui| {
                    ui.add(Tecla::nova("F2"));
                    ui.add(Rotulo::campo("finaliza"));
                    ui.add_space(Espaco::E12);
                    // Tecla + legenda que quebram juntas numa fileira de dicas.
                    ui.add(cardeal_ui::molecules::DicaTecla::nova("Esc", "volta"));
                    ui.add_space(Espaco::E12);
                    ui.add(cardeal_ui::molecules::DicaTecla::nova("1–4", "escolhe a forma"));
                    ui.add_space(Espaco::E24);
                    ui.add(Etiqueta::nova("Caixa aberto", Tom::Positivo).com_ponto());
                    ui.add(Etiqueta::nova("Caixa fechado", Tom::Neutro).com_ponto());
                    ui.add(Etiqueta::nova("Contingência", Tom::Atencao).com_ponto());
                });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("KPI com tom e ícone"));
                ui.columns(3, |cols| {
                    cols[0].add(
                        CartaoKpi::novo("Vendas hoje", Dinheiro::reais(4820))
                            .variacao("38 cupons")
                            .tom(Tom::Positivo)
                            .icone(Icone::Caixa),
                    );
                    cols[1].add(
                        CartaoKpi::contagem("Vencem hoje", 3)
                            .variacao("R$ 8.420,00")
                            .tom(Tom::Atencao)
                            .icone(Icone::Alerta),
                    );
                    cols[2].add(
                        CartaoKpi::novo("Em atraso", Dinheiro::reais(1200))
                            .variacao("2 clientes")
                            .tom(Tom::Negativo)
                            .icone(Icone::Pessoas),
                    );
                });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "Campo de bipe · Item de lista com atalho",
                ));
                ui.add(
                    CampoBusca::novo(&mut self.busca)
                        .marcador("Bipe o código de barras ou digite o nome do produto"),
                );
                ui.add_space(Espaco::E8);
                for (i, (nome, esmaecido)) in [
                    ("Dinheiro", false),
                    ("Pix", false),
                    ("Cartão (indisponível)", true),
                ]
                .iter()
                .enumerate()
                {
                    ItemDeLista::novo(*nome)
                        .atalho((i + 1).to_string())
                        .selecionado(i == 1)
                        .esmaecido(*esmaecido)
                        .mostrar(ui, |ui| {
                            ui.add(Rotulo::novo(cardeal_ui::tokens::Papel::Numero, "R$ 50,00"));
                        });
                }
                ItemDeLista::novo("Refrigerante Cola 2L")
                    .subtitulo("saldo 48")
                    .mostrar(ui, |ui| {
                        ui.add(Etiqueta::atencao("sem saldo"));
                    });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "Janela: botões e chevron (GALERIA_JANELA=1 mostra a barra)",
                ));
                ui.horizontal(|ui| {
                    for tipo in [
                        TipoBotaoJanela::Minimizar,
                        TipoBotaoJanela::Maximizar,
                        TipoBotaoJanela::Restaurar,
                        TipoBotaoJanela::Fechar,
                    ] {
                        ui.add(BotaoJanela::novo(tipo));
                    }
                    ui.add_space(Espaco::E24);
                    ui.add(BotaoChevron::novo(true));
                    ui.add(BotaoChevron::novo(false));
                });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Caixa de seleção"));
                ui.add(Caixa::nova(&mut self.marcada, "Imprimir o cupom fiscal"));
                let mut sempre = true;
                ui.add(Caixa::nova(&mut sempre, "Marcada (só para ver)"));

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Prévia de relatório (antes do PDF)"));
                let colunas = [
                    ColunaPrevia { titulo: "Classe".into(), peso: 3.0, numero: false },
                    ColunaPrevia { titulo: "Receita".into(), peso: 1.4, numero: true },
                    ColunaPrevia { titulo: "%".into(), peso: 0.8, numero: true },
                ];
                let linha = |t: &str, v: &str, p: &str, destaque: bool, recuo: u8| LinhaPrevia {
                    celulas: vec![t.into(), v.into(), p.into()],
                    destaque,
                    recuo,
                };
                let linhas = [
                    linha("Peças", "R$ 8.420,00", "68,2%", true, 0),
                    linha("Telas", "R$ 5.100,00", "41,3%", false, 1),
                    linha("Baterias", "R$ 3.320,00", "26,9%", false, 1),
                    linha("Serviços", "R$ 3.930,00", "31,8%", true, 0),
                    linha("Total", "R$ 12.350,00", "", true, 0),
                ];
                PreviaRelatorio::nova(&colunas, &linhas, "galeria-previa")
                    .altura(220.0)
                    .mostrar(ui);

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Grade: vazia · carregando"));
                ui.columns(2, |cols| {
                    // Duas grades com a mesma estrutura no mesmo quadro: cada uma no seu `push_id`.
                    cols[0].push_id("grade-vazia", |ui| {
                        Grade::nova(vec![
                            ColunaGrade::nova("Cliente"),
                            ColunaGrade::nova("Total").largura(90.0).numero(),
                        ])
                        .vazio("Nenhuma conta a receber.")
                        .mostrar(ui, 0, |_, _| {});
                    });
                    cols[1].push_id("grade-carregando", |ui| {
                        Grade::nova(vec![
                            ColunaGrade::nova("Cliente"),
                            ColunaGrade::nova("Total").largura(90.0).numero(),
                        ])
                        .carregando(true)
                        .mostrar(ui, 0, |_, _| {});
                    });
                });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "Grade larga: rolagem_horizontal (12 meses, estreite a janela)",
                ));
                {
                    const MESES: [&str; 12] = [
                        "Jan", "Fev", "Mar", "Abr", "Mai", "Jun", "Jul", "Ago", "Set", "Out",
                        "Nov", "Dez",
                    ];
                    let mut colunas = vec![ColunaGrade::nova("Conta").largura(220.0)];
                    colunas.extend(MESES.iter().map(|m| ColunaGrade::nova(m).largura(96.0).numero()));
                    colunas.push(ColunaGrade::nova("Total").largura(110.0).numero());
                    let contas = [("Venda de mercadorias", 18_500), ("Aluguel", -2_400)];
                    Grade::nova(colunas)
                        .id_salt("galeria-grade-larga")
                        .rolagem_horizontal()
                        .mostrar(ui, contas.len(), |i, row| {
                            let (nome, reais) = contas[i];
                            row.col(|ui| {
                                ui.add(Rotulo::interface(nome));
                            });
                            for _ in MESES {
                                row.col(|ui| {
                                    ui.add(ValorDinheiro::novo(Dinheiro::reais(reais)));
                                });
                            }
                            row.col(|ui| {
                                ui.add(ValorDinheiro::novo(Dinheiro::reais(reais * 12)));
                            });
                        });
                }

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "Listagem de cadastro: BarraFiltros · Grade.com_acoes · AcoesRegistro · Ordenacao",
                ));
                self.listagem(ui);

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "Árvore: ArvoreHierarquia (estrutura mercadológica, 4 níveis)",
                ));
                self.arvore(ui);

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "SeletorEmArvore: caminho no campo, painel com árvore e busca",
                ));
                self.seletor_em_arvore(ui);

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "PainelMargem: saudável · abaixo do mínimo · prejuízo (semáforo com texto)",
                ));
                for (lucro, pct) in [(3_200_i64, 32_i64), (600, 6), (-900, -9)] {
                    PainelMargem::novo(
                        Dinheiro::reais(10_000),
                        Dinheiro::reais(5_000),
                        Dinheiro::reais(5_000),
                        Dinheiro::reais(lucro),
                        Some(cardeal_kernel::Percentual::pontos(pct)),
                    )
                    .minimo(cardeal_kernel::Percentual::pontos(15))
                    .mostrar(ui);
                    ui.add_space(Espaco::E8);
                }

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "DecomposicaoDePreco: para onde vai cada real (impostos com a frase)",
                ));
                let linhas = [
                    LinhaDecomposicao {
                        rotulo: "DAS".into(),
                        valor: Dinheiro::centavos(98),
                        explicacao: "DAS do Simples, Anexo I: alíquota efetiva 4,47%".into(),
                    },
                    LinhaDecomposicao {
                        rotulo: "Operação".into(),
                        valor: Dinheiro::centavos(220),
                        explicacao: "10% de custo operacional sobre o faturamento".into(),
                    },
                ];
                DecomposicaoDePreco::novo(
                    Dinheiro::centavos(2_197),
                    Dinheiro::reais(15),
                    Dinheiro::centavos(379),
                    &linhas,
                )
                .mostrar(ui);

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "Parcelas: Valor · Recebido · Saldo (quitada não vira R$ 0,00)",
                ));
                Self::parcelas(ui);

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Linha do tempo (OS, processos)"));
                ui.add(LinhaDoTempo::nova(&passos_demo()));

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao(
                    "Indicador de passos (assistente): com espaço · apertado (só o atual com nome)",
                ));
                let passos = [
                    "Empresa",
                    "Notas fiscais",
                    "Certificado",
                    "Inscrição e endereço",
                    "Teste ou produção",
                    "NFC-e",
                    "NF-e",
                    "Equipe",
                    "Pronto",
                ];
                ui.add(IndicadorPassos::novo(&passos, 3));
                ui.add_space(Espaco::E12);
                ui.scope(|ui| {
                    ui.set_max_width(520.0);
                    ui.add(IndicadorPassos::novo(&passos, 3));
                });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Diálogo (pequeno · médio · grande)"));
                ui.horizontal(|ui| {
                    for (rotulo, chave) in [
                        ("Pequeno", "pequeno"),
                        ("Médio", "medio"),
                        ("Grande", "grande"),
                        ("Amplo (OS)", "amplo"),
                        ("Gaveta lateral", "gaveta"),
                        ("Confirmar exclusão", "confirmacao"),
                        ("Confirmar (não destrói)", "confirmacao-primaria"),
                    ] {
                        if ui.add(Botao::secundario(rotulo)).clicked() {
                            self.dialogo = Some(chave.to_owned());
                        }
                    }
                });

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Estado vazio"));
                EstadoVazio::novo(Icone::Estoque, "Nenhum produto cadastrado ainda.")
                    .acao("Cadastrar produto")
                    .mostrar(ui);

                ui.add_space(Espaco::E24);
                ui.add(Rotulo::titulo_secao("Paleta Rubro"));
                ui.horizontal(|ui| {
                    for cor in [
                        Rubro::R50,
                        Rubro::R100,
                        Rubro::R200,
                        Rubro::R300,
                        Rubro::R400,
                        Rubro::R500,
                        Rubro::R600,
                        Rubro::R700,
                        Rubro::R800,
                        Rubro::R900,
                    ] {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::Vec2::splat(32.0), egui::Sense::hover());
                        ui.painter().rect_filled(rect, 4.0, cor);
                    }
                });
            });
        });

        self.dialogo_aberto(ctx);
        Notificacoes::mostrar(ctx);
        self.tratar_captura(ctx);
    }
}

/// Os passos de exemplo da linha do tempo (uma OS no meio do caminho).
fn passos_demo() -> Vec<PassoLinhaDoTempo> {
    let p = |titulo: &str, detalhe: &str, situacao| PassoLinhaDoTempo {
        titulo: titulo.to_owned(),
        detalhe: detalhe.to_owned(),
        situacao,
    };
    vec![
        p("Aberta", "24/09 09:12 · Igor", SituacaoPasso::Feito),
        p(
            "Orçamento enviado",
            "24/09 16:40 · Igor",
            SituacaoPasso::Feito,
        ),
        p("Aguardando aprovação", "há 1 dia", SituacaoPasso::Atual),
        p("Em execução", "", SituacaoPasso::Pendente),
        p("Pronta para retirada", "", SituacaoPasso::Pendente),
    ]
}
