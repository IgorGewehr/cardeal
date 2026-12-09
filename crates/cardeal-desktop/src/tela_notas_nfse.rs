//! Notas fiscais › **NFS-e (serviços)**: todas as NFS-e das OS num lugar só — a situação, a OS e
//! o cliente, o PDF (`DANFSe`) para reenviar ao cliente e o XML para o contador. A emissão e o
//! cancelamento continuam na OS (`tela_os::nfse`), onde está o contexto do serviço.

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{Data, Dinheiro, Fuso};
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo, Tom, ValorDinheiro};
use cardeal_ui::molecules::{Abas, BarraFiltros, CartaoKpi};
use cardeal_ui::organisms::{notificar, ColunaGrade, Direcao, FaixaKpi, Grade, Notificacao};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_fiscal::nfse::{EstadoNfse, NfseNaLista, XmlDaNfse};
use mod_fiscal::AmbienteFiscal;

use crate::tela_notas::{termo_de_busca, EstadoNotas};

const FUSO: Fuso = Fuso::BRASILIA;

fn etiqueta(e: EstadoNfse) -> Etiqueta {
    match e {
        EstadoNfse::Autorizada => Etiqueta::positiva(e.rotulo()),
        EstadoNfse::Pendente | EstadoNfse::Incerta => Etiqueta::info(e.rotulo()),
        EstadoNfse::Rejeitada => Etiqueta::negativa(e.rotulo()),
        EstadoNfse::Cancelada => Etiqueta::neutra(e.rotulo()),
    }
}

const fn pede_atencao(e: EstadoNfse) -> bool {
    matches!(
        e,
        EstadoNfse::Pendente | EstadoNfse::Incerta | EstadoNfse::Rejeitada
    )
}

/// A autorizada e a cancelada têm o PDF e o XML para baixar.
const fn tem_arquivos(e: EstadoNfse) -> bool {
    matches!(e, EstadoNfse::Autorizada | EstadoNfse::Cancelada)
}

/// O que a coluna Detalhe diz: o motivo da que pede atenção; a chave das outras.
fn detalhe(n: &NfseNaLista) -> String {
    let r = &n.resumo;
    let texto = if pede_atencao(r.estado) {
        r.motivo.as_deref()
    } else {
        r.chave.as_deref()
    };
    texto.map_or_else(|| "—".to_owned(), str::to_owned)
}

/// Onde a busca procura numa NFS-e: o número, a DPS ("900-12"), a OS ("#7"), o cliente, o
/// valor, a chave e o motivo.
fn texto_de_busca(n: &NfseNaLista) -> String {
    let r = &n.resumo;
    termo_de_busca(&format!(
        "{} {}-{} {} {} {} {} {}",
        r.numero_nfse.map(|x| x.to_string()).unwrap_or_default(),
        r.serie,
        r.numero,
        n.numero_os.map(|x| format!("#{x}")).unwrap_or_default(),
        n.tomador,
        r.total,
        r.chave.as_deref().unwrap_or_default(),
        r.motivo.as_deref().unwrap_or_default(),
    ))
}

/// A data que a lista mostra: a da autorização, ou a da emissão enquanto não autorizou.
fn data(r: &mod_fiscal::nfse::NfseResumo) -> cardeal_kernel::Instante {
    r.autorizado_em.unwrap_or(r.criado_em)
}

/// As NFS-e que a aba mostra: o filtro, a busca e a ordem escolhida. A ordem vale sobre os
/// visíveis, a cada quadro: a fila recarrega a lista e desfaria uma ordem guardada.
fn visiveis(estado: &EstadoNotas) -> Vec<&NfseNaLista> {
    let busca = termo_de_busca(&estado.nfse_busca);
    let mut linhas: Vec<&NfseNaLista> = estado
        .nfses
        .iter()
        .filter(|n| !estado.nfse_so_atencao || pede_atencao(n.resumo.estado))
        .filter(|n| busca.is_empty() || texto_de_busca(n).contains(&busca))
        .collect();
    if let Some((coluna, direcao)) = estado.nfse_ordenacao.atual() {
        ordenar(&mut linhas, coluna, direcao);
    }
    linhas
}

/// Ordena pela coluna clicada (NFS-e, DPS, OS, Data, Cliente, Valor, Situação). Sem número
/// (a NFS-e ainda não autorizada, a OS apagada) vai para o fim na ordem crescente.
fn ordenar(linhas: &mut [&NfseNaLista], coluna: usize, direcao: Direcao) {
    fn opcional(a: Option<u64>, b: Option<u64>) -> std::cmp::Ordering {
        match (a, b) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        }
    }
    linhas.sort_by(|a, b| {
        let (ra, rb) = (&a.resumo, &b.resumo);
        let ordem = match coluna {
            0 => opcional(ra.numero_nfse, rb.numero_nfse),
            1 => (ra.serie, ra.numero).cmp(&(rb.serie, rb.numero)),
            2 => opcional(a.numero_os, b.numero_os),
            3 => data(ra).cmp(&data(rb)),
            4 => termo_de_busca(&a.tomador).cmp(&termo_de_busca(&b.tomador)),
            5 => ra.total.cmp(&rb.total),
            6 => ra.estado.rotulo().cmp(rb.estado.rotulo()),
            _ => std::cmp::Ordering::Equal,
        };
        match direcao {
            Direcao::Ascendente => ordem,
            Direcao::Descendente => ordem.reverse(),
        }
    });
}

/// Cena `notas-nfse`: configura a NFS-e e emite a das OS já faturadas da demo. Sem certificado,
/// ela nasce rejeitada com o motivo — o caso que a lista mais precisa mostrar bem.
#[cfg(feature = "demo")]
pub(crate) fn preparar_demo(motor: &Motor, sessao: &Sessao) {
    let _ = motor
        .executar::<_>(
            sessao,
            "fiscal.configurar_nfse.v1",
            &mod_fiscal::nfse::ConfigurarNfse {
                codigo_tributacao_nacional: "14.01.01".into(),
                item_lc116: "14.01".into(),
                codigo_tributacao_municipal: None,
                nbs: None,
                aliquota: cardeal_kernel::Percentual::de_str("2").unwrap_or_default(),
                serie: 900,
                proximo_numero: None,
            },
        )
        .map(|_: mod_fiscal::nfse::ConfiguracaoNfse| ());
    let ordens: Vec<mod_os::OrdemServico> = motor
        .consultar(sessao, "os.todas_as_ordens.v1", &mod_os::TodasAsOrdens)
        .unwrap_or_default();
    for os in ordens
        .iter()
        .filter(|o| o.estado == mod_os::EstadoOs::Faturada)
    {
        let _ = motor
            .executar::<_>(
                sessao,
                "fiscal.emitir_nfse_da_os.v1",
                &mod_fiscal::nfse::EmitirNfseDaOs { ordem: os.id },
            )
            .map(|_: mod_fiscal::nfse::NfseResumo| ());
    }
}

/// Salva o XML autorizado da NFS-e onde o usuário escolher.
fn salvar_xml(ctx: &egui::Context, motor: &Motor, sessao: &Sessao, n: &NfseNaLista) {
    let xml = motor
        .consultar(
            sessao,
            "fiscal.xml_da_nfse.v1",
            &XmlDaNfse { nfse: n.resumo.id },
        )
        .ok()
        .flatten()
        .and_then(|c| c.xml);
    let Some(xml) = xml else {
        notificar(
            ctx,
            Notificacao::aviso(
                "O XML desta NFS-e não está guardado (ela ainda não foi autorizada?)",
            ),
        );
        return;
    };
    let nome = format!(
        "{}-nfse.xml",
        n.resumo
            .chave
            .clone()
            .unwrap_or_else(|| n.resumo.numero.to_string())
    );
    let Some(caminho) = rfd::FileDialog::new()
        .set_file_name(&nome)
        .add_filter("XML", &["xml"])
        .save_file()
    else {
        return;
    };
    match std::fs::write(&caminho, xml.as_bytes()) {
        Ok(()) => notificar(
            ctx,
            Notificacao::sucesso(format!("XML salvo em {}", caminho.display())),
        ),
        Err(e) => notificar(
            ctx,
            Notificacao::erro(format!("Não foi possível salvar: {e}")),
        ),
    }
}

/// A aba.
pub(crate) fn corpo(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, estado: &mut EstadoNotas) {
    let hoje = Data::hoje(FUSO);
    let do_mes = |n: &&NfseNaLista| {
        n.resumo.estado == EstadoNfse::Autorizada
            && n.resumo
                .autorizado_em
                .is_some_and(|a| a.data(FUSO) >= hoje.inicio_do_mes())
    };
    let autorizadas_mes: Vec<&NfseNaLista> = estado.nfses.iter().filter(do_mes).collect();
    let total_mes = autorizadas_mes
        .iter()
        .fold(Dinheiro::ZERO, |acc, n| acc + n.resumo.total);
    let na_fila = estado
        .nfses
        .iter()
        .filter(|n| matches!(n.resumo.estado, EstadoNfse::Pendente | EstadoNfse::Incerta))
        .count();
    let rejeitadas = estado
        .nfses
        .iter()
        .filter(|n| n.resumo.estado == EstadoNfse::Rejeitada)
        .count();
    let tom_se = |n: usize, tom: Tom| if n == 0 { Tom::Neutro } else { tom };
    FaixaKpi::nova(vec![
        CartaoKpi::novo("Serviços no mês", total_mes).variacao(cardeal_kernel::contagem(
            autorizadas_mes.len(),
            "NFS-e autorizada",
            "NFS-e autorizadas",
        )),
        CartaoKpi::contagem(
            "Na fila / conferindo",
            u32::try_from(na_fila).unwrap_or(u32::MAX),
        )
        .tom(tom_se(na_fila, Tom::Atencao)),
        CartaoKpi::contagem("Rejeitadas", u32::try_from(rejeitadas).unwrap_or(u32::MAX))
            .tom(tom_se(rejeitadas, Tom::Negativo)),
    ])
    .mostrar(ui);
    ui.add_space(Espaco::E12);
    BarraFiltros::nova(&mut estado.nfse_busca)
        .marcador("Buscar por número, OS ou cliente")
        .mostrar(ui);
    // O filtro e, ao lado, onde se emite: a NFS-e nasce na OS faturada.
    ui.horizontal(|ui| {
        if let Some(f) = Abas::nova(&[(false, "Todas"), (true, "Precisam de atenção")])
            .selecionada(estado.nfse_so_atencao)
            .id_salt("notas-nfse-filtro")
            .mostrar(ui)
        {
            estado.nfse_so_atencao = f;
        }
        ui.add_space(Espaco::E12);
        ui.add(Rotulo::apoio(
            "Emitir, reenviar ou cancelar: na própria OS (Ordens de serviço › a OS faturada › \
             NFS-e).",
        ));
    });
    ui.add_space(Espaco::E8);
    let linhas = visiveis(estado);
    let mut pdf = None;
    let mut xml = None;
    // Na mesma ordem da aba NFC-e (números, data, quem, valor, situação, detalhe). A coluna dos
    // arquivos só existe quando alguma nota os tem: sem ela, a sobra vai para o detalhe.
    let com_arquivos = linhas.iter().any(|n| tem_arquivos(n.resumo.estado));
    let mut colunas = vec![
        ColunaGrade::nova("NFS-e").largura(70.0),
        ColunaGrade::nova("DPS").largura(70.0),
        ColunaGrade::nova("OS").largura(60.0),
        ColunaGrade::nova("Data").largura(100.0),
        // Estreitas: o que sobra vai para o Detalhe, que diz o que corrigir na rejeitada.
        ColunaGrade::nova("Cliente").largura(160.0),
        ColunaGrade::nova("Valor").largura(110.0).numero(),
        // Cabe a situação e a etiqueta "teste" ao lado.
        ColunaGrade::nova("Situação").largura(150.0),
        ColunaGrade::nova("Detalhe"),
    ];
    if com_arquivos {
        colunas.push(ColunaGrade::nova("").largura(130.0));
    }
    let vazio = if !estado.nfse_busca.trim().is_empty() {
        "Nenhuma NFS-e para essa busca."
    } else if estado.nfse_so_atencao {
        "Nenhuma NFS-e precisa de atenção."
    } else {
        "Nenhuma NFS-e emitida ainda — ela sai da OS faturada."
    };
    let resposta = Grade::nova(colunas)
        .com_acoes()
        .id_salt("notas-nfse")
        .ordenacao(estado.nfse_ordenacao.atual())
        .vazio(vazio)
        .mostrar(ui, linhas.len(), |i, row| {
            let n = linhas[i];
            let r = &n.resumo;
            row.col(|ui| {
                ui.add(Rotulo::interface(
                    r.numero_nfse
                        .map_or_else(|| "—".to_owned(), |x| x.to_string()),
                ));
            });
            row.col(|ui| {
                ui.add(Rotulo::campo(format!("{}-{}", r.serie, r.numero)));
            });
            row.col(|ui| {
                ui.add(Rotulo::campo(
                    n.numero_os
                        .map_or_else(|| "—".to_owned(), |x| format!("#{x}")),
                ));
            });
            row.col(|ui| {
                ui.add(Rotulo::campo(data(r).data(FUSO).formatar()));
            });
            row.col(|ui| {
                ui.add(Rotulo::interface(n.tomador.clone()));
            });
            row.col(|ui| {
                ui.add(ValorDinheiro::novo(r.total).neutro());
            });
            row.col(|ui| {
                ui.horizontal(|ui| {
                    ui.add(etiqueta(r.estado));
                    if r.cancelamento_pedido {
                        ui.add(Etiqueta::atencao("cancelando"));
                    }
                    if r.ambiente == AmbienteFiscal::Homologacao {
                        ui.add(Etiqueta::neutra("teste"));
                    }
                });
            });
            row.col(|ui| {
                // Numa linha, terminando em "…"; inteiro sob o ponteiro.
                let texto = detalhe(n);
                let _ = ui.add(Rotulo::campo(texto.clone())).on_hover_text(texto);
            });
            if !com_arquivos {
                return;
            }
            row.col(|ui| {
                if tem_arquivos(r.estado) {
                    ui.horizontal(|ui| {
                        if ui.add(Botao::secundario("PDF").pequeno()).clicked() {
                            pdf = Some(r.id);
                        }
                        if ui.add(Botao::secundario("XML").pequeno()).clicked() {
                            xml = Some(i);
                        }
                    });
                }
            });
        });
    let xml = xml.map(|i| linhas[i].clone());
    // A ordem vale a partir do próximo quadro: `visiveis` ordena com ela.
    let _ = estado.nfse_ordenacao.clicar(&resposta);
    if let Some(id) = pdf {
        crate::tela_os::pdf_da_nfse(ui.ctx(), motor, sessao, id, None);
    }
    if let Some(n) = xml {
        salvar_xml(ui.ctx(), motor, sessao, &n);
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use cardeal_kernel::{Id, Instante};
    use cardeal_ui::organisms::RespostaGrade;
    use mod_fiscal::nfse::NfseResumo;

    fn nfse(numero: u64, nfse: Option<u64>, os: u64, tomador: &str, reais: i64) -> NfseNaLista {
        let autorizada = nfse.is_some();
        NfseNaLista {
            resumo: NfseResumo {
                id: Id::novo(),
                origem: Id::novo(),
                ambiente: AmbienteFiscal::Homologacao,
                serie: 900,
                numero,
                estado: if autorizada {
                    EstadoNfse::Autorizada
                } else {
                    EstadoNfse::Rejeitada
                },
                total: Dinheiro::reais(reais),
                numero_nfse: nfse,
                chave: None,
                codigo_verificacao: None,
                motivo: (!autorizada).then(|| "o município não está cadastrado".to_owned()),
                cancelamento_pedido: false,
                criado_em: Instante::agora(),
                autorizado_em: None,
            },
            numero_os: Some(os),
            tomador: tomador.to_owned(),
        }
    }

    fn estado() -> EstadoNotas {
        EstadoNotas {
            nfses: vec![
                nfse(1, Some(31), 7, "Maria Souza", 150),
                nfse(2, None, 12, "João Gonçalves", 90),
                nfse(3, Some(30), 9, "Ana Lima", 250),
            ],
            ..EstadoNotas::default()
        }
    }

    fn dps(e: &EstadoNotas) -> Vec<u64> {
        visiveis(e).iter().map(|n| n.resumo.numero).collect()
    }

    #[test]
    fn busca_por_cliente_sem_acento_os_dps_e_motivo() {
        let mut e = estado();
        e.nfse_busca = "joao goncalves".into();
        assert_eq!(dps(&e), [2]);
        e.nfse_busca = "#9".into();
        assert_eq!(dps(&e), [3]);
        e.nfse_busca = "900-1".into();
        assert_eq!(dps(&e), [1]);
        e.nfse_busca = "municipio".into();
        assert_eq!(dps(&e), [2], "pelo motivo da rejeitada");
        e.nfse_busca = "250,00".into();
        assert_eq!(dps(&e), [3]);
    }

    #[test]
    fn ordena_pelo_numero_com_a_sem_numero_no_fim_e_pelo_cliente() {
        let mut e = estado();
        let clicar = |e: &mut EstadoNotas, coluna| {
            let _ = e.nfse_ordenacao.clicar(&RespostaGrade {
                linha_clicada: None,
                coluna_clicada: Some(coluna),
            });
        };
        clicar(&mut e, 0);
        assert_eq!(dps(&e), [3, 1, 2], "NFS-e 30, 31 e a sem número no fim");
        clicar(&mut e, 4);
        assert_eq!(dps(&e), [3, 2, 1], "Ana, João, Maria");
        clicar(&mut e, 4);
        assert_eq!(dps(&e), [1, 2, 3]);
        // O filtro de atenção continua valendo com a ordem.
        e.nfse_so_atencao = true;
        assert_eq!(dps(&e), [2]);
    }

    #[test]
    fn desenha_com_e_sem_a_coluna_dos_arquivos() {
        let t = crate::testes_comum::motor_de_teste();
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        for so_atencao in [false, true] {
            let mut e = estado();
            // Só a rejeitada: nenhuma nota tem PDF/XML e a coluna some.
            e.nfse_so_atencao = so_atencao;
            for _ in 0..2 {
                let _ = ctx.run(egui::RawInput::default(), |ctx| {
                    cardeal_ui::tokens::instalar_estilo(ctx, cardeal_ui::tokens::Tema::Claro);
                    egui::CentralPanel::default().show(ctx, |ui| {
                        corpo(ui, &t.motor, &t.sessao, &mut e);
                    });
                });
            }
        }
    }
}
