//! Configurações › Fiscal › **IBS e CBS** (reforma tributária, NT 2025.002-RTC): a regra que
//! vale para a empresa. A biblioteca traz a de 2026 (teste: 0,1% de IBS e 0,9% de CBS) e a de
//! 2027 (0,1% de IBS e 10,4% de CBS); a empresa — com a contabilidade — pode gravar a sua. Só o regime normal
//! destaca o grupo na nota; sem regra vigente a nota sai sem ele, e isto aqui avisa.

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{CodigoErro, Data, Erro, Fuso, Percentual};
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo};
use cardeal_ui::molecules::{dado, Campo};
use cardeal_ui::organisms::{notificar, Notificacao};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_fiscal::motor::IbsCbs;
use mod_fiscal::{GravarRegraDeIbsCbs, RegraGravada, SituacaoDoIbsCbs, SituacaoIbsCbs};

/// O estado da seção.
#[derive(Default, Clone)]
pub struct FormIbsCbs {
    pub situacao: SituacaoDoIbsCbs,
    pub ncm: String,
    pub cst: String,
    pub classe: String,
    pub ibs_uf: String,
    pub ibs_mun: String,
    pub cbs: String,
    pub vigencia: String,
    pub erro: Option<(String, String)>,
}

impl FormIbsCbs {
    /// Lê as regras da empresa.
    pub fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        if let Ok(s) = motor.consultar(sessao, "fiscal.situacao_ibs_cbs.v1", &SituacaoIbsCbs) {
            self.situacao = s;
        }
        if self.vigencia.is_empty() {
            self.vigencia = Data::hoje(Fuso::BRASILIA).formatar();
        }
    }

    /// Regime normal sem regra vigente: as notas saem sem o grupo (e o contador precisa saber).
    pub fn sem_regra(&self) -> bool {
        self.situacao.regime_normal == Some(true) && self.situacao.vigente.is_none()
    }

    /// Uma regra geral gravada pela empresa que vale em 2027 com alíquota diferente da da lei
    /// (provavelmente chutada antes de o Senado fixar a CBS): o aviso, com os dois números.
    fn divergencia_em_2027(&self) -> Option<String> {
        let (inicio, fim) = (
            Data::de_ymd(2027, 1, 1).ok()?,
            Data::de_ymd(2028, 1, 1).ok()?,
        );
        let oficial = Percentual::milesimos(10_400);
        self.situacao.regras.iter().find_map(|r| {
            let regra = &r.regra;
            let mod_fiscal::motor::Resultado::IbsCbs(g) = &regra.resultado else {
                return None;
            };
            let da_empresa = !regra.id.starts_with("bib:");
            let vale_em_2027 =
                regra.vigencia.0 < fim && regra.vigencia.1.is_none_or(|f| f > inicio);
            (da_empresa
                && vale_em_2027
                && regra.condicoes.ncm_prefixo.is_none()
                && g.aliquota_cbs != oficial)
                .then(|| {
                    format!(
                        "A regra gravada por esta empresa usa CBS de {} e vale por cima da de \
                         2027 ({}). Confirme com a contabilidade antes de janeiro: alíquota \
                         errada faz a SEFAZ rejeitar a nota.",
                        g.aliquota_cbs.formatar_com_simbolo(),
                        oficial.formatar_com_simbolo()
                    )
                })
        })
    }

    fn erro_em(&self, campo: &str) -> Option<String> {
        self.erro
            .as_ref()
            .filter(|(c, _)| c == campo)
            .map(|(_, m)| m.clone())
    }

    fn comando(&self) -> Result<GravarRegraDeIbsCbs, Erro> {
        let aliq = |t: &str, campo: &str| -> Result<Percentual, Erro> {
            if t.trim().is_empty() {
                return Ok(Percentual::ZERO);
            }
            Percentual::de_str(t).map_err(|_| {
                Erro::novo(CodigoErro::VALOR_INVALIDO, "Percentual inválido (ex.: 0,9)")
                    .no_campo(campo)
            })
        };
        let vigencia_inicio = Data::de_str(self.vigencia.trim()).map_err(|_| {
            Erro::novo(
                CodigoErro::VALOR_INVALIDO,
                "Vale a partir de: uma data como 01/01/2027",
            )
            .no_campo("vigencia")
        })?;
        Ok(GravarRegraDeIbsCbs {
            id: None,
            ncm_prefixo: Some(self.ncm.trim().to_owned()).filter(|n| !n.is_empty()),
            ibs_cbs: IbsCbs {
                cst: self.cst.trim().to_owned(),
                cclass_trib: self.classe.trim().to_owned(),
                aliquota_ibs_uf: aliq(&self.ibs_uf, "ibs_uf")?,
                aliquota_ibs_mun: aliq(&self.ibs_mun, "ibs_mun")?,
                aliquota_cbs: aliq(&self.cbs, "cbs")?,
            },
            vigencia_inicio,
        })
    }
}

/// Grava a regra do formulário.
///
/// # Errors
/// Campo inválido (marcado) ou o erro do comando.
pub fn salvar(motor: &Motor, sessao: &Sessao, f: &mut FormIbsCbs) -> Result<RegraGravada, Erro> {
    let r = f
        .comando()
        .and_then(|c| motor.executar(sessao, "fiscal.gravar_regra_de_ibs_cbs.v1", &c));
    match r {
        Ok(g) => {
            f.erro = None;
            f.carregar(motor, sessao);
            Ok(g)
        }
        Err(e) => {
            f.erro = e.campo.clone().map(|c| (c, e.mensagem.clone()));
            Err(e)
        }
    }
}

pub fn secao(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, f: &mut FormIbsCbs, pode: bool) {
    let [e_uf, e_mun, e_cbs, e_vig] =
        ["ibs_uf", "ibs_mun", "cbs", "vigencia"].map(|c| f.erro_em(c));
    let mut salvar_agora = false;
    super::cartao(ui, |ui| {
        ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
            "IBS e CBS (reforma tributária)",
            "A NF-e e a NFC-e do regime normal passam a destacar o IBS e a CBS item a item. \
             A base é o valor do item sem o ICMS, o PIS e a COFINS — a contabilidade confirma. \
             Já vêm prontas as de 2026 (teste) e de 2027 (CBS 10,4% e IBS 0,1%), que trocam \
             sozinhas em 1º de janeiro. Grave uma regra aqui só se a contabilidade indicar outra, \
             por exemplo um NCM com alíquota reduzida. \
             O CST tem 3 dígitos e a classificação tributária (cClassTrib), 6. No Simples \
             Nacional a nota ainda sai sem o grupo.",
        ));
        ui.add_space(Espaco::E12);
        match (f.situacao.regime_normal, &f.situacao.vigente) {
            (Some(false), _) => {
                ui.add(Rotulo::apoio(
                    "Empresa do Simples Nacional: a nota sai sem o grupo de IBS e CBS por ora.",
                ));
            }
            (_, Some(r)) => {
                ui.add(Rotulo::sobrelinha("Regra em vigor"));
                ui.add_space(Espaco::E4);
                dado(ui, "Vale para", &r.descricao);
                ui.add_space(Espaco::E4);
                ui.add(Rotulo::campo(r.regra.resultado.valor().into_owned()).quebravel());
                ui.add_space(Espaco::E4);
                let fim = r.regra.vigencia.1.map_or_else(
                    || "sem data final".into(),
                    |d| format!("até {}", d.mais_dias(-1).formatar()),
                );
                ui.add(Rotulo::apoio(format!(
                    "Vale desde {} ({fim}). Regra {}, a validar com a contabilidade.",
                    r.regra.vigencia.0.formatar(),
                    r.regra.id
                )));
            }
            (_, None) => {
                ui.add(
                    Etiqueta::atencao("Sem regra em vigor: as notas saem sem IBS e CBS")
                        .com_ponto(),
                );
                ui.add_space(Espaco::E4);
                ui.add(Rotulo::apoio(
                    "Grave abaixo a regra desta empresa para voltar a destacar.",
                ));
            }
        }
        if let Some(aviso) = f.divergencia_em_2027() {
            ui.add_space(Espaco::E12);
            ui.add(Etiqueta::atencao("Confira a alíquota de 2027").com_ponto());
            ui.add_space(Espaco::E4);
            ui.add(Rotulo::apoio(aviso).quebravel());
        }
        if f.situacao.regras.len() > 1 {
            ui.add_space(Espaco::E12);
            ui.add(Rotulo::sobrelinha("Regras gravadas"));
            for r in &f.situacao.regras {
                let ncm = r
                    .regra
                    .condicoes
                    .ncm_prefixo
                    .as_deref()
                    .map_or_else(|| "todos os NCMs".into(), |n| format!("NCM {n}"));
                ui.add(Rotulo::apoio(format!(
                    "Desde {} · {ncm} · {}",
                    r.regra.vigencia.0.formatar(),
                    r.regra.resultado.valor()
                )));
            }
        }
        ui.add_space(Espaco::E16);
        ui.add(Rotulo::sobrelinha("Gravar uma regra nova"));
        ui.add_space(Espaco::E4);
        ui.columns(2, |c| {
            c[0].add(Campo::novo("CST (3 dígitos)", &mut f.cst).marcador("000"));
            c[1].add(Campo::novo("cClassTrib (6 dígitos)", &mut f.classe).marcador("000001"));
        });
        ui.columns(3, |c| {
            c[0].add(
                Campo::novo("IBS da UF (%)", &mut f.ibs_uf)
                    .marcador("0,1")
                    .erro(e_uf),
            );
            c[1].add(
                Campo::novo("IBS do município (%)", &mut f.ibs_mun)
                    .marcador("0")
                    .erro(e_mun),
            );
            c[2].add(
                Campo::novo("CBS (%)", &mut f.cbs)
                    .marcador("0,9")
                    .erro(e_cbs),
            );
        });
        ui.columns(2, |c| {
            c[0].add(
                Campo::novo("Vale a partir de", &mut f.vigencia)
                    .marcador("01/01/2027")
                    .erro(e_vig),
            );
            c[1].add(Campo::novo("Só para o NCM (opcional)", &mut f.ncm).marcador("ex.: 8544"));
        });
        ui.add_space(Espaco::E12);
        salvar_agora = pode && ui.add(Botao::primario("Gravar regra")).clicked();
    });
    if salvar_agora {
        match salvar(motor, sessao, f) {
            Ok(_) => notificar(ui.ctx(), Notificacao::sucesso("Regra de IBS e CBS gravada")),
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_formulario_vira_o_comando_e_marca_o_campo_errado() {
        let mut f = FormIbsCbs {
            vigencia: "01/01/2027".into(),
            cst: "000".into(),
            classe: "000001".into(),
            ibs_uf: "0,1".into(),
            cbs: "0,9".into(),
            ncm: "  ".into(),
            ..FormIbsCbs::default()
        };
        let c = f.comando().unwrap();
        assert_eq!(c.ncm_prefixo, None);
        assert_eq!(c.ibs_cbs.aliquota_cbs, Percentual::milesimos(900));
        assert_eq!(c.ibs_cbs.aliquota_ibs_mun, Percentual::ZERO);
        f.cbs = "x".into();
        assert_eq!(f.comando().unwrap_err().campo.as_deref(), Some("cbs"));
        f.cbs = "0,9".into();
        f.vigencia = "ontem".into();
        assert_eq!(f.comando().unwrap_err().campo.as_deref(), Some("vigencia"));
    }

    #[test]
    fn sem_regra_so_avisa_no_regime_normal() {
        let mut f = FormIbsCbs::default();
        assert!(!f.sem_regra());
        f.situacao.regime_normal = Some(false);
        assert!(!f.sem_regra());
        f.situacao.regime_normal = Some(true);
        assert!(f.sem_regra());
    }
}
