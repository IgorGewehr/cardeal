//! O formulário do perfil fiscal (origem, CST/CSOSN, CFOPs, alíquotas, MVA-ST, CEST,
//! benefício). Um só bloco, usado no grupo (aba Estrutura), no produto (editar) e na alteração
//! em lote — campo em branco significa "herda" (ou "não mexe", no lote).

use super::*;
use cardeal_kernel::Percentual;
use mod_estoque::fiscal::{CamposFiscais, LinhaFiscal};
use mod_estoque::tributacao_simples::{
    aliquota_interna, campos_da_opcao, opcao_dos_campos, OpcaoTributacao,
};

/// O que o seletor "Como este produto é tributado" precisa saber da empresa.
#[derive(Default, Clone)]
pub(super) struct ContextoTributacao {
    /// Simples ou MEI (CSOSN); senão regime normal (CST).
    pub(super) simples: bool,
    /// A UF da empresa (sugestão da alíquota interna de ICMS).
    pub(super) uf: String,
}

impl ContextoTributacao {
    pub(super) fn carregar(motor: &Motor, sessao: &Sessao) -> Self {
        // CSOSN ou CST pelo regime do cadastro (o que a emissão usa); sem acesso aos dados da
        // empresa, pelo parâmetro de preço.
        let simples = motor
            .consultar(sessao, "empresa.dados.v1", &mod_empresa::DadosDaEmpresa)
            .map(|d: mod_empresa::EmpresaResumo| {
                mod_estoque::tributacao_simples::simples_pelo_cadastro(&d.regime)
            })
            .or_else(|_| {
                motor
                    .consultar(
                        sessao,
                        "estoque.parametros_de_preco.v1",
                        &mod_estoque::ParametrosDePreco,
                    )
                    .map(|p: mod_estoque::ParametrosPreco| {
                        !matches!(
                            p.regime,
                            mod_estoque::precificacao::RegimeImposto::Manual(_)
                        )
                    })
            })
            .unwrap_or(true);
        let uf = motor
            .consultar(
                sessao,
                "empresa.dados_fiscais.v1",
                &mod_empresa::DadosFiscaisDaEmpresa,
            )
            .map(|d: mod_empresa::DadosFiscais| d.endereco.uf)
            .unwrap_or_default();
        Self { simples, uf }
    }
}

/// Os campos como o usuário digita: texto.
#[derive(Default, Clone)]
pub(super) struct FormFiscal {
    pub(super) origem: String,
    pub(super) cst_icms: String,
    pub(super) cfop_saida_dentro: String,
    pub(super) cfop_saida_fora: String,
    pub(super) cfop_entrada: String,
    pub(super) aliquota_icms: String,
    pub(super) reducao_base: String,
    pub(super) mva_st: String,
    pub(super) cst_pis: String,
    pub(super) cst_cofins: String,
    pub(super) aliquota_pis: String,
    pub(super) aliquota_cofins: String,
    pub(super) cest: String,
    pub(super) beneficio: String,
    pub(super) aliquota_fcp: String,
    pub(super) aliquota_ipi: String,
    /// As seções do perfil fiscal começam abertas (a demonstração).
    pub(super) abrir_secoes: bool,
}

fn pct(p: Option<Percentual>) -> String {
    p.map(|p| p.formatar(2)).unwrap_or_default()
}

fn le_pct(nome: &str, t: &str) -> Result<Option<Percentual>, String> {
    let t = t.trim();
    if t.is_empty() {
        return Ok(None);
    }
    Percentual::de_str(t)
        .map(Some)
        .map_err(|_| format!("{nome}: digite um número, como 18 ou 12,5"))
}

fn texto(t: &str) -> Option<String> {
    let t = t.trim();
    (!t.is_empty()).then(|| t.to_owned())
}

impl FormFiscal {
    pub(super) fn de(c: &CamposFiscais) -> Self {
        Self {
            origem: c.origem.map(|o| o.to_string()).unwrap_or_default(),
            cst_icms: c.cst_icms.clone().unwrap_or_default(),
            cfop_saida_dentro: c.cfop_saida_dentro_uf.clone().unwrap_or_default(),
            cfop_saida_fora: c.cfop_saida_fora_uf.clone().unwrap_or_default(),
            cfop_entrada: c.cfop_entrada.clone().unwrap_or_default(),
            aliquota_icms: pct(c.aliquota_icms),
            reducao_base: pct(c.reducao_base),
            mva_st: pct(c.mva_st),
            cst_pis: c.cst_pis.clone().unwrap_or_default(),
            cst_cofins: c.cst_cofins.clone().unwrap_or_default(),
            aliquota_pis: pct(c.aliquota_pis),
            aliquota_cofins: pct(c.aliquota_cofins),
            cest: c.cest.clone().unwrap_or_default(),
            beneficio: c.beneficio_fiscal.clone().unwrap_or_default(),
            aliquota_fcp: pct(c.aliquota_fcp),
            aliquota_ipi: pct(c.aliquota_ipi),
            abrir_secoes: false,
        }
    }

    /// Monta e valida os campos; erro com o nome do campo ruim.
    pub(super) fn para(&self) -> Result<CamposFiscais, String> {
        let origem = match self.origem.trim() {
            "" => None,
            t => Some(
                t.parse::<u8>()
                    .map_err(|_| "Origem da mercadoria: use um número de 0 a 8".to_owned())?,
            ),
        };
        let c = CamposFiscais {
            origem,
            cst_icms: texto(&self.cst_icms),
            cfop_saida_dentro_uf: texto(&self.cfop_saida_dentro),
            cfop_saida_fora_uf: texto(&self.cfop_saida_fora),
            cfop_entrada: texto(&self.cfop_entrada),
            aliquota_icms: le_pct("Alíquota de ICMS", &self.aliquota_icms)?,
            reducao_base: le_pct("Redução de base", &self.reducao_base)?,
            mva_st: le_pct("MVA da ST", &self.mva_st)?,
            cst_pis: texto(&self.cst_pis),
            cst_cofins: texto(&self.cst_cofins),
            aliquota_pis: le_pct("Alíquota de PIS", &self.aliquota_pis)?,
            aliquota_cofins: le_pct("Alíquota de COFINS", &self.aliquota_cofins)?,
            cest: texto(&self.cest),
            beneficio_fiscal: texto(&self.beneficio),
            aliquota_fcp: le_pct("FCP", &self.aliquota_fcp)?,
            aliquota_ipi: le_pct("IPI na venda", &self.aliquota_ipi)?,
        };
        c.validar()?;
        Ok(c)
    }

    /// A opção que os campos digitados representam (`Avancado` se não casam com nenhuma).
    pub(super) fn opcao(&self, simples: bool) -> OpcaoTributacao {
        self.para()
            .map_or(OpcaoTributacao::Avancado, |c| opcao_dos_campos(&c, simples))
    }

    /// Aplica uma opção pronta aos campos: CST/CSOSN do ICMS e do PIS/COFINS. No regime normal,
    /// a alíquota de ICMS vazia recebe a sugestão da UF (o usuário confere antes de salvar);
    /// os demais campos ficam como estão.
    pub(super) fn aplicar(&mut self, opcao: OpcaoTributacao, ctx: &ContextoTributacao) {
        if opcao == OpcaoTributacao::Avancado {
            return;
        }
        let c = campos_da_opcao(opcao, ctx.simples, None);
        let txt = |v: Option<String>| v.unwrap_or_default();
        self.cst_icms = txt(c.cst_icms);
        self.cst_pis = txt(c.cst_pis);
        self.cst_cofins = txt(c.cst_cofins);
        if opcao.pede_aliquota(ctx.simples) && self.aliquota_icms.trim().is_empty() {
            self.aliquota_icms = pct(aliquota_interna(&ctx.uf));
        }
    }

    /// O CFOP de saída que o cadastro ainda carrega, em texto ("na UF 5405 · fora da UF 6404");
    /// `None` sem nenhum.
    pub(super) fn cfop_de_saida_do_cadastro(&self) -> Option<String> {
        let dentro = self.cfop_saida_dentro.trim();
        let fora = self.cfop_saida_fora.trim();
        match (dentro.is_empty(), fora.is_empty()) {
            (true, true) => None,
            (false, true) => Some(format!("na UF {dentro} · fora da UF (do de dentro)")),
            (true, false) => Some(format!("fora da UF {fora}")),
            (false, false) => Some(format!("na UF {dentro} · fora da UF {fora}")),
        }
    }

    /// Tira o CFOP de saída do cadastro (vale ao salvar): as regras passam a decidir.
    pub(super) fn remover_cfop_de_saida(&mut self) {
        self.cfop_saida_dentro.clear();
        self.cfop_saida_fora.clear();
    }

    /// O seletor em palavras do dono, com os campos completos recolhidos embaixo.
    pub(super) fn mostrar_com_opcoes(&mut self, ui: &mut egui::Ui, ctx: &ContextoTributacao) {
        let atual = self.opcao(ctx.simples);
        let mut escolhida = Some(atual);
        SeletorOpcao::novo("Como este produto é tributado", &mut escolhida)
            .opcoes(OpcaoTributacao::TODAS.map(|o| (o, o.rotulo())))
            .mostrar(ui);
        if let Some(o) = escolhida.filter(|o| *o != atual) {
            self.aplicar(o, ctx);
        }
        let opcao = self.opcao(ctx.simples);
        if opcao.pede_aliquota(ctx.simples) {
            ui.add_space(Espaco::E4);
            ui.add(
                Rotulo::apoio(format!(
                    "Alíquota de ICMS: {}% — a interna de {} é a sugestão; produtos como cesta \
                     básica e bebidas têm alíquota própria. Confira antes de salvar.",
                    if self.aliquota_icms.trim().is_empty() {
                        "não informada"
                    } else {
                        self.aliquota_icms.trim()
                    },
                    if ctx.uf.is_empty() {
                        "sua UF"
                    } else {
                        ctx.uf.as_str()
                    }
                ))
                .quebravel(),
            );
            ui.add(Campo::novo("Alíquota de ICMS (%)", &mut self.aliquota_icms).marcador("18"));
        }
        ui.add_space(Espaco::E8);
        let abrir = self.abrir_secoes;
        SecaoExpansivel::nova("Campos fiscais completos")
            .aberta_por_padrao(abrir)
            .mostrar(ui, |ui| self.mostrar(ui));
    }

    /// Desenha os campos em três colunas.
    pub(super) fn mostrar(&mut self, ui: &mut egui::Ui) {
        ui.columns(4, |c| {
            c[0].add(Campo::novo("Origem (0 a 8)", &mut self.origem).marcador("0"));
            c[1].add(Campo::novo("CST/CSOSN do ICMS", &mut self.cst_icms).marcador("102"));
            c[2].add(Campo::novo("CEST", &mut self.cest).marcador("7 dígitos"));
            c[3].add(Campo::novo("CFOP de entrada", &mut self.cfop_entrada).marcador("1102"));
        });
        ui.add_space(Espaco::E8);
        // O CFOP de saída vem das regras da operação; o do cadastro antigo ainda vale (como
        // regra do produto) e só aparece para ser visto e removido.
        if let Some(t) = self.cfop_de_saida_do_cadastro() {
            ui.horizontal(|ui| {
                ui.add(Rotulo::campo(format!("CFOP de saída deste cadastro: {t}")));
                if ui.add(Botao::secundario("Remover").pequeno()).clicked() {
                    self.remover_cfop_de_saida();
                }
            });
            ui.add(
                Rotulo::apoio(
                    "Ele vence as regras nas vendas deste produto. Prefira uma regra em \
                     Configurações › Fiscal › Operações e regras.",
                )
                .quebravel(),
            );
            ui.add_space(Espaco::E8);
        }
        ui.columns(5, |c| {
            c[0].add(Campo::novo("Alíquota de ICMS (%)", &mut self.aliquota_icms).marcador("18"));
            c[1].add(Campo::novo("FCP (%)", &mut self.aliquota_fcp));
            c[2].add(Campo::novo("Redução de base (%)", &mut self.reducao_base));
            c[3].add(Campo::novo("MVA da ST (%)", &mut self.mva_st));
            c[4].add(Campo::novo("IPI na venda (%)", &mut self.aliquota_ipi));
        });
        ui.add_space(Espaco::E8);
        ui.columns(4, |c| {
            c[0].add(Campo::novo("CST do PIS", &mut self.cst_pis).marcador("01"));
            c[1].add(Campo::novo("CST da COFINS", &mut self.cst_cofins).marcador("01"));
            c[2].add(Campo::novo("Alíquota de PIS (%)", &mut self.aliquota_pis).marcador("0,65"));
            c[3].add(
                Campo::novo("Alíquota de COFINS (%)", &mut self.aliquota_cofins).marcador("3"),
            );
        });
        ui.add_space(Espaco::E8);
        ui.add(Campo::novo("Benefício fiscal", &mut self.beneficio));
    }
}

/// A tabela do perfil vigente: cada campo, o valor e de onde ele veio.
pub(super) fn tabela_efetiva(ui: &mut egui::Ui, linhas: &[LinhaFiscal]) {
    Grade::nova(vec![
        ColunaGrade::nova("Campo").largura(220.0),
        ColunaGrade::nova("Valor vigente").largura(160.0),
        ColunaGrade::nova("Definido em").largura(200.0),
    ])
    .id_salt("perfil-fiscal-efetivo")
    .mostrar(ui, linhas.len(), |i, row| {
        let l = &linhas[i];
        row.col(|ui| {
            ui.add(Rotulo::interface(l.campo.clone()));
        });
        row.col(|ui| match &l.valor {
            Some(v) => {
                ui.add(Rotulo::interface(v.clone()));
            }
            None => {
                ui.add(Rotulo::interface("—").cor(ui.cores().texto_fraco));
            }
        });
        row.col(|ui| match &l.origem {
            Some(o) if o == "Produto" => {
                ui.add(Etiqueta::info("neste produto"));
            }
            Some(o) => {
                ui.add(Etiqueta::neutra(o.clone()));
            }
            None => {
                ui.add(Rotulo::interface("não definido").cor(ui.cores().texto_fraco));
            }
        });
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn campos_em_branco_herdam_e_o_que_foi_digitado_e_validado() {
        let vazio = FormFiscal::default();
        assert!(vazio.para().unwrap().e_vazio());

        let mut f = FormFiscal {
            cst_icms: "102".into(),
            aliquota_icms: "18,5".into(),
            cfop_saida_dentro: "5102".into(),
            ..FormFiscal::default()
        };
        let c = f.para().unwrap();
        assert_eq!(c.aliquota_icms, Some(Percentual::milesimos(18_500)));
        // Ida e volta: o que foi lido volta ao mesmo texto digitável.
        assert_eq!(FormFiscal::de(&c).aliquota_icms, "18,50");

        f.cfop_saida_dentro = "6102".into();
        assert!(f.para().unwrap_err().contains("começar com 5"));
        f.cfop_saida_dentro.clear();
        f.aliquota_icms = "abc".into();
        assert!(f.para().unwrap_err().contains("ICMS"));
        f.aliquota_icms.clear();
        f.origem = "x".into();
        assert!(f.para().unwrap_err().contains("Origem"));
    }

    fn desenhar(f: &mut FormFiscal) {
        let ctx = egui::Context::default();
        cardeal_ui::tokens::instalar_fontes(&ctx);
        cardeal_ui::tokens::instalar_estilo(&ctx, cardeal_ui::tokens::Tema::Claro);
        for _ in 0..2 {
            let _ = ctx.run(egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| f.mostrar(ui));
            });
        }
    }

    #[test]
    fn perfil_fiscal_sem_cfop_nao_mostra_os_campos() {
        let mut f = FormFiscal {
            cfop_entrada: "1102".into(),
            ..FormFiscal::default()
        };
        assert_eq!(f.cfop_de_saida_do_cadastro(), None);
        desenhar(&mut f);
    }

    #[test]
    fn perfil_com_cfop_mostra_em_leitura_e_remove() {
        let mut f = FormFiscal {
            cfop_saida_dentro: "5405".into(),
            cfop_entrada: "1403".into(),
            ..FormFiscal::default()
        };
        assert_eq!(
            f.cfop_de_saida_do_cadastro().as_deref(),
            Some("na UF 5405 · fora da UF (do de dentro)")
        );
        desenhar(&mut f);
        f.remover_cfop_de_saida();
        assert_eq!(f.cfop_de_saida_do_cadastro(), None);
        let c = f.para().unwrap();
        assert_eq!(
            (
                c.cfop_saida_dentro_uf,
                c.cfop_saida_fora_uf,
                c.cfop_entrada.as_deref()
            ),
            (None, None, Some("1403")),
            "remove só os de saída"
        );
    }
}
