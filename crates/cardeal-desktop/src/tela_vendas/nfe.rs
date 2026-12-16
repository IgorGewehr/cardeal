//! Vendas › pedido faturado › **NF-e**: emitir a nota do pedido, a situação dela e, rejeitada, o
//! que corrigir (no cadastro do cliente ou do produto) e reenviar. A transmissão é a mesma fila da
//! NFC-e, em segundo plano.
//!
//! O **transporte** fica numa linha só ("Sem transporte" por padrão); escolhido um frete, aparecem
//! a transportadora (do cadastro, papel Transportadora) e os volumes — o que a nota precisa levar
//! quando uma transportadora retira o pedido.

use cardeal_cliente::{Motor, Sessao};
use cardeal_fiscal::{ModalidadeFrete, Volume};
use cardeal_kernel::{Id, Quantidade};
use cardeal_ui::atoms::{Botao, Rotulo};
use cardeal_ui::molecules::{Campo, MensagemErro, SeletorOpcao};
use cardeal_ui::organisms::{notificar, Notificacao};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_fiscal::{
    DefinirTransporteDoPedido, DocumentoDoPedido, DocumentoResumo, EmitirNfeDoPedido,
    EstadoDocumento, ReenviarDocumento, TransporteDaNota, TransporteDoPedido,
};

/// A NF-e do pedido aberto (relida quando a fila roda).
#[derive(Default)]
pub(super) struct NfeDoPedido {
    pedido: Option<Id>,
    geracao: u64,
    doc: Option<DocumentoResumo>,
    transporte: FormTransporte,
}

/// O transporte como o usuário digita.
#[derive(Default)]
struct FormTransporte {
    modalidade: Option<ModalidadeFrete>,
    transportadora: Option<Id>,
    quantidade: String,
    especie: String,
    marca: String,
    numeracao: String,
    peso_bruto: String,
    peso_liquido: String,
    /// As transportadoras do cadastro.
    transportadoras: Vec<(Id, String)>,
    /// O que ainda falta (a última tentativa de emitir).
    problemas: Vec<String>,
}

impl FormTransporte {
    fn carregar(&mut self, motor: &Motor, sessao: &Sessao, pedido: Id) {
        *self = Self::default();
        if let Ok(lista) = motor.consultar(
            sessao,
            "clientes.pessoas_por_papel.v1",
            &mod_clientes::PessoasPorPapel {
                papel: mod_clientes::Papel::Transportadora,
                busca: None,
            },
        ) {
            let lista: Vec<mod_clientes::ItemPessoa> = lista;
            self.transportadoras = lista.into_iter().map(|p| (p.pessoa, p.nome)).collect();
        }
        let guardado: Option<TransporteDaNota> = motor
            .consultar(
                sessao,
                "fiscal.transporte_do_pedido.v1",
                &TransporteDoPedido { pedido },
            )
            .ok()
            .flatten();
        let Some(t) = guardado else {
            return;
        };
        self.modalidade = Some(t.modalidade);
        self.transportadora = t.transportadora;
        if let Some(v) = t.volumes.first() {
            self.quantidade = v.quantidade.to_string();
            self.especie.clone_from(&v.especie);
            self.marca = v.marca.clone().unwrap_or_default();
            self.numeracao = v.numeracao.clone().unwrap_or_default();
            let peso = |p: Option<Quantidade>| p.map(|p| p.formatar(3)).unwrap_or_default();
            self.peso_bruto = peso(v.peso_bruto);
            self.peso_liquido = peso(v.peso_liquido);
        }
    }

    fn modalidade(&self) -> ModalidadeFrete {
        self.modalidade.unwrap_or_default()
    }

    /// O transporte para o comando, ou o campo digitado errado.
    fn para_nota(&self) -> Result<TransporteDaNota, String> {
        let modalidade = self.modalidade();
        if modalidade == ModalidadeFrete::SemFrete {
            return Ok(TransporteDaNota::default());
        }
        let peso = |texto: &str, nome: &str| -> Result<Option<Quantidade>, String> {
            let t = texto.trim();
            if t.is_empty() {
                return Ok(None);
            }
            Quantidade::de_str(t)
                .map(Some)
                .map_err(|_| format!("o {nome} não é um número (ex.: 52,750)"))
        };
        let quantidade = match self.quantidade.trim() {
            "" => 0,
            q => q
                .parse::<u32>()
                .map_err(|_| "a quantidade de volumes é um número inteiro".to_string())?,
        };
        let opcional = |s: &str| Some(s.trim().to_owned()).filter(|s| !s.is_empty());
        Ok(TransporteDaNota {
            modalidade,
            transportadora: self
                .transportadora
                .filter(|_| modalidade.com_transportadora()),
            volumes: vec![Volume {
                quantidade,
                especie: self.especie.trim().to_uppercase(),
                marca: opcional(&self.marca),
                numeracao: opcional(&self.numeracao),
                peso_liquido: peso(&self.peso_liquido, "peso líquido")?,
                peso_bruto: peso(&self.peso_bruto, "peso bruto")?,
            }],
        })
    }

    /// Grava o transporte do pedido; `false` (com os problemas na tela) se a nota não pode sair.
    fn gravar(&mut self, ctx: &egui::Context, motor: &Motor, sessao: &Sessao, pedido: Id) -> bool {
        let transporte = match self.para_nota() {
            Ok(t) => t,
            Err(e) => {
                self.problemas = vec![e];
                return false;
            }
        };
        let r: Result<Vec<String>, _> = motor.executar(
            sessao,
            "fiscal.definir_transporte_do_pedido.v1",
            &DefinirTransporteDoPedido { pedido, transporte },
        );
        match r {
            Ok(p) => {
                // Frase de tela: a primeira letra em maiúscula.
                self.problemas = p
                    .into_iter()
                    .map(|t| {
                        let mut c = t.chars();
                        c.next()
                            .map(|l| l.to_uppercase().chain(c).collect())
                            .unwrap_or_default()
                    })
                    .collect();
                if !self.problemas.is_empty() {
                    notificar(ctx, Notificacao::erro("Falta completar o transporte"));
                }
                self.problemas.is_empty()
            }
            Err(e) => {
                notificar(ctx, Notificacao::erro(e.mensagem));
                false
            }
        }
    }

    /// A linha do transporte e, com frete, a transportadora e os volumes.
    fn mostrar(&mut self, ui: &mut egui::Ui) {
        let mut opcao = self.modalidade.or(Some(ModalidadeFrete::SemFrete));
        let mut seletor = SeletorOpcao::novo("Transporte", &mut opcao);
        for m in ModalidadeFrete::TODAS {
            seletor = seletor.opcao(m, m.rotulo());
        }
        seletor.mostrar(ui);
        if opcao != self.modalidade.or(Some(ModalidadeFrete::SemFrete)) {
            self.modalidade = opcao;
            self.problemas.clear();
        }
        let m = self.modalidade();
        if m.com_transportadora() {
            ui.add_space(Espaco::E8);
            if self.transportadoras.is_empty() {
                ui.add(
                    Rotulo::apoio(
                        "Nenhuma transportadora cadastrada: cadastre em Pessoas, no grupo Transportadoras \
                         (CNPJ, IE e endereço vão na nota).",
                    )
                    .quebravel(),
                );
            } else {
                SeletorOpcao::novo("Transportadora", &mut self.transportadora)
                    .opcoes(self.transportadoras.clone())
                    .placeholder("Escolha a transportadora")
                    .mostrar(ui);
            }
        }
        if m != ModalidadeFrete::SemFrete {
            ui.add_space(Espaco::E8);
            ui.columns(3, |c| {
                c[0].add(Campo::novo("Volumes", &mut self.quantidade).marcador("12"));
                c[1].add(Campo::novo("Espécie", &mut self.especie).marcador("CAIXA"));
                c[2].add(Campo::novo("Marca", &mut self.marca));
            });
            ui.add_space(Espaco::E8);
            ui.columns(3, |c| {
                c[0].add(Campo::novo("Numeração", &mut self.numeracao).marcador("1 a 12"));
                c[1].add(Campo::novo("Peso bruto (kg)", &mut self.peso_bruto).marcador("52,750"));
                c[2].add(
                    Campo::novo("Peso líquido (kg)", &mut self.peso_liquido).marcador("48,500"),
                );
            });
        }
        for p in &self.problemas {
            ui.add_space(Espaco::E4);
            ui.add(MensagemErro::nova(p.clone()));
        }
    }
}

impl NfeDoPedido {
    fn atualizar(&mut self, motor: &Motor, sessao: &Sessao, pedido: Id) {
        let geracao = crate::fiscal_fundo::geracao();
        if self.pedido == Some(pedido) && self.geracao == geracao {
            return;
        }
        if self.pedido != Some(pedido) {
            self.transporte.carregar(motor, sessao, pedido);
        }
        self.pedido = Some(pedido);
        self.geracao = geracao;
        self.doc = motor
            .consultar(
                sessao,
                "fiscal.documento_do_pedido.v1",
                &DocumentoDoPedido { pedido },
            )
            .ok()
            .flatten();
    }

    /// Guarda o documento que voltou de um comando.
    fn guardar(&mut self, ctx: &egui::Context, motor: &Motor, sessao: &Sessao, d: DocumentoResumo) {
        if d.estado == EstadoDocumento::Pendente {
            crate::fiscal_fundo::disparar(ctx, motor, sessao);
            notificar(
                ctx,
                Notificacao::sucesso("NF-e na fila — vai para a SEFAZ agora"),
            );
        } else {
            notificar(
                ctx,
                Notificacao::erro("A NF-e não saiu")
                    .detalhe(d.motivo.clone().unwrap_or_else(|| d.estado.rotulo().into())),
            );
        }
        self.doc = Some(d);
    }
}

/// O "Emitir NF-e" do rodapé do pedido faturado, enquanto ele não tem nota.
pub(super) fn botao_emitir(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    nfe: &mut NfeDoPedido,
    pedido: Id,
) {
    if !sessao.concede("fiscal.ver") || !sessao.concede("fiscal.emitir") {
        return;
    }
    if nfe.pedido != Some(pedido) || nfe.doc.is_some() {
        return;
    }
    if ui.add(Botao::primario("Emitir NF-e")).clicked()
        && nfe.transporte.gravar(ui.ctx(), motor, sessao, pedido)
    {
        let r: Result<DocumentoResumo, _> = motor.executar(
            sessao,
            "fiscal.emitir_nfe_do_pedido.v1",
            &EmitirNfeDoPedido { pedido },
        );
        match r {
            Ok(d) => nfe.guardar(ui.ctx(), motor, sessao, d),
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
}

/// A seção da NF-e no pedido faturado.
pub(super) fn secao(
    ui: &mut egui::Ui,
    motor: &Motor,
    sessao: &Sessao,
    nfe: &mut NfeDoPedido,
    pedido: Id,
) {
    if !sessao.concede("fiscal.ver") {
        return;
    }
    nfe.atualizar(motor, sessao, pedido);
    let pode = sessao.concede("fiscal.emitir");
    ui.add_space(Espaco::E12);
    let Some(d) = nfe.doc.clone() else {
        if !pode {
            return;
        }
        // O botão de emitir fica no rodapé do diálogo ([`botao_emitir`]): aqui só o transporte.
        nfe.transporte.mostrar(ui);
        return;
    };
    // Rejeitada: o transporte ainda se corrige antes de reenviar.
    let rejeitada = d.estado == EstadoDocumento::Rejeitada && pode && d.pedido.is_none();
    if rejeitada {
        nfe.transporte.mostrar(ui);
        ui.add_space(Espaco::E12);
    }
    ui.horizontal(|ui| {
        ui.add(Rotulo::campo(format!("NF-e {}-{}", d.serie, d.numero)));
        ui.add(crate::tela_notas::etiqueta(&d).com_ponto());
        if rejeitada
            && ui.add(Botao::secundario("Reenviar").pequeno()).clicked()
            && nfe.transporte.gravar(ui.ctx(), motor, sessao, pedido)
        {
            let r: Result<DocumentoResumo, _> = motor.executar(
                sessao,
                "fiscal.reenviar_documento.v1",
                &ReenviarDocumento { documento: d.id },
            );
            match r {
                Ok(novo) => nfe.guardar(ui.ctx(), motor, sessao, novo),
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
            }
        }
        if d.estado == EstadoDocumento::Autorizada
            && ui
                .add(Botao::secundario("Imprimir DANFE").pequeno())
                .clicked()
        {
            match crate::danfe::imprimir(motor, sessao, d.id) {
                Ok(_) => notificar(ui.ctx(), Notificacao::sucesso("DANFE aberto para imprimir")),
                Err(e) => notificar(ui.ctx(), Notificacao::erro(e)),
            }
        }
    });
    if d.estado != EstadoDocumento::Autorizada {
        if let Some(m) = &d.motivo {
            ui.add(Rotulo::apoio(m.clone()).quebravel());
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::testes_comum::motor_de_teste;

    #[test]
    fn sem_nota_desenha_o_transporte() {
        let t = motor_de_teste();
        let mut nfe = NfeDoPedido::default();
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        let pedido = Id::novo();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                secao(ui, &t.motor, &t.sessao, &mut nfe, pedido);
            });
        });
        assert_eq!(nfe.pedido, Some(pedido));
        assert!(nfe.doc.is_none());
        // Emitir num pedido que não existe: o erro do motor, sem nota.
        let r: Result<DocumentoResumo, _> = t.motor.executar(
            &t.sessao,
            "fiscal.emitir_nfe_do_pedido.v1",
            &EmitirNfeDoPedido { pedido },
        );
        assert!(r.is_err());
    }

    #[test]
    fn o_formulario_do_transporte_vira_o_transporte_da_nota() {
        let mut f = FormTransporte::default();
        assert_eq!(f.para_nota().unwrap(), TransporteDaNota::default());
        f.modalidade = Some(ModalidadeFrete::PorContaDoDestinatario);
        let id = Id::novo();
        f.transportadora = Some(id);
        f.quantidade = "12".into();
        f.especie = "caixa".into();
        f.peso_bruto = "52,75".into();
        let t = f.para_nota().unwrap();
        assert_eq!(t.transportadora, Some(id));
        assert_eq!(t.volumes[0].especie, "CAIXA");
        assert_eq!(t.volumes[0].peso_bruto.unwrap().formatar(3), "52,750");
        assert!(t.volumes[0].peso_liquido.is_none());
        // Veículo próprio: a transportadora escolhida antes não vai.
        f.modalidade = Some(ModalidadeFrete::ProprioDoRemetente);
        assert_eq!(f.para_nota().unwrap().transportadora, None);
        f.quantidade = "doze".into();
        assert!(f.para_nota().is_err());
    }
}
