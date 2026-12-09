//! Configurações › Fiscal › **Tributos aproximados** (Lei 12.741/2012): a tabela do IBPT por
//! NCM e as alíquotas aproximadas padrão (para o NCM fora da tabela, ou sem ela). O texto
//! "Trib. aprox.: R$ … Federal, R$ … Estadual e R$ … Municipal" vai nas informações da NFC-e e
//! da NF-e ao consumidor final, e o DANFCE/DANFE o imprimem.

use cardeal_cliente::{Motor, Sessao};
use cardeal_kernel::{CodigoErro, Data, Erro, Fuso, Percentual};
use cardeal_ui::atoms::{Botao, Etiqueta, Rotulo};
use cardeal_ui::molecules::{dado, Campo};
use cardeal_ui::organisms::{notificar, Notificacao};
use cardeal_ui::tokens::Espaco;
use eframe::egui;
use mod_fiscal::tributos_aproximados::{
    decodificar, Aliquotas, DefinirTributosPadrao, ImportarTabelaIbpt, Situacao,
    SituacaoTributosAproximados,
};

/// O estado da seção.
#[derive(Default, Clone)]
pub struct FormTributos {
    pub situacao: Situacao,
    pub nacional: String,
    pub importado: String,
    pub estadual: String,
    pub municipal: String,
    pub erro: Option<(String, String)>,
}

fn texto(p: Percentual) -> String {
    p.formatar(2)
}

impl FormTributos {
    /// Lê o que a empresa tem.
    pub fn carregar(&mut self, motor: &Motor, sessao: &Sessao) {
        if let Ok(s) = motor.consultar(
            sessao,
            "fiscal.tributos_aproximados.v1",
            &SituacaoTributosAproximados,
        ) {
            self.de(s);
        }
    }

    fn de(&mut self, s: Situacao) {
        let (n, i, e, m) = s.padrao.map_or_else(Default::default, |a| {
            (
                texto(a.federal_nacional),
                texto(a.federal_importado),
                texto(a.estadual),
                texto(a.municipal),
            )
        });
        (self.nacional, self.importado, self.estadual, self.municipal) = (n, i, e, m);
        self.situacao = s;
        self.erro = None;
    }

    fn erro_em(&self, campo: &str) -> Option<String> {
        self.erro
            .as_ref()
            .filter(|(c, _)| c == campo)
            .map(|(_, m)| m.clone())
    }

    /// A tabela venceu (o IBPT publica uma nova a cada seis meses, mais ou menos).
    pub fn vencida(&self, hoje: Data) -> bool {
        self.situacao.vigencia_fim.is_some_and(|f| f < hoje)
    }

    /// A empresa tem de onde tirar o valor (a tabela ou o padrão).
    pub fn configurado(&self) -> bool {
        self.situacao.versao.is_some() || self.situacao.padrao.is_some()
    }

    /// As alíquotas digitadas: todas vazias = sem padrão; o importado vazio = o nacional.
    fn padrao(&self) -> Result<Option<Aliquotas>, Erro> {
        let campos = [
            &self.nacional,
            &self.importado,
            &self.estadual,
            &self.municipal,
        ];
        if campos.iter().all(|c| c.trim().is_empty()) {
            return Ok(None);
        }
        let ler = |t: &str, campo: &str| -> Result<Percentual, Erro> {
            if t.trim().is_empty() {
                return Ok(Percentual::ZERO);
            }
            Percentual::de_str(t).map_err(|_| {
                Erro::novo(CodigoErro::VALOR_INVALIDO, "Percentual inválido (ex.: 4,5)")
                    .no_campo(campo)
            })
        };
        let nacional = ler(&self.nacional, "nacional")?;
        let importado = if self.importado.trim().is_empty() {
            nacional
        } else {
            ler(&self.importado, "importado")?
        };
        Ok(Some(Aliquotas {
            federal_nacional: nacional,
            federal_importado: importado,
            estadual: ler(&self.estadual, "estadual")?,
            municipal: ler(&self.municipal, "municipal")?,
        }))
    }
}

/// Grava as alíquotas padrão do formulário.
///
/// # Errors
/// Percentual inválido (com o campo marcado) ou o erro do comando.
pub fn salvar(motor: &Motor, sessao: &Sessao, f: &mut FormTributos) -> Result<(), Erro> {
    let r = f.padrao().and_then(|padrao| {
        motor.executar(
            sessao,
            "fiscal.definir_tributos_padrao.v1",
            &DefinirTributosPadrao { padrao },
        )
    });
    match r {
        Ok(()) => {
            f.carregar(motor, sessao);
            Ok(())
        }
        Err(e) => {
            f.erro = e.campo.clone().map(|c| (c, e.mensagem.clone()));
            Err(e)
        }
    }
}

/// Importa o CSV do IBPT (os bytes do arquivo).
///
/// # Errors
/// O arquivo não é a tabela do IBPT.
pub fn importar(
    motor: &Motor,
    sessao: &Sessao,
    f: &mut FormTributos,
    bytes: &[u8],
) -> Result<(String, u32), Erro> {
    let r = motor.executar(
        sessao,
        "fiscal.importar_tabela_ibpt.v1",
        &ImportarTabelaIbpt {
            csv: decodificar(bytes),
        },
    )?;
    f.carregar(motor, sessao);
    Ok(r)
}

fn escolher_e_importar(ctx: &egui::Context, motor: &Motor, sessao: &Sessao, f: &mut FormTributos) {
    let Some(caminho) = rfd::FileDialog::new()
        .add_filter("Tabela do IBPT (CSV)", &["csv", "CSV"])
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
    match importar(motor, sessao, f, &bytes) {
        Ok((versao, n)) => notificar(
            ctx,
            Notificacao::sucesso(format!("Tabela do IBPT {versao} importada: {n} NCMs")),
        ),
        Err(e) => notificar(ctx, Notificacao::erro(e.mensagem)),
    }
}

pub fn secao(ui: &mut egui::Ui, motor: &Motor, sessao: &Sessao, f: &mut FormTributos, pode: bool) {
    let erros = ["nacional", "importado", "estadual", "municipal"].map(|c| f.erro_em(c));
    let hoje = Data::hoje(Fuso::BRASILIA);
    let (mut importar_agora, mut salvar_agora) = (false, false);
    super::cartao(ui, |ui| {
        ui.add(cardeal_ui::molecules::TituloComAjuda::novo(
            "Tributos aproximados (Lei 12.741)",
            "A venda ao consumidor informa o valor aproximado dos tributos — federais, \
             estaduais e municipais. O Cardeal calcula item a item e põe o texto nas \
             informações da NFC-e e da NF-e ao consumidor final; o cupom e o DANFE imprimem. \
             A fonte é a tabela do IBPT: baixe o arquivo da sua UF em ibpt.org.br (De Olho no \
             Imposto, gratuito com o CNPJ) e importe aqui; ela vale uns seis meses. Para o \
             produto cujo NCM não está na tabela — ou enquanto não houver tabela — valem as \
             alíquotas padrão abaixo (a contabilidade informa; no Simples, costuma ser a \
             alíquota efetiva). Sem nenhuma das duas, a nota sai sem o texto.",
        ));
        ui.add_space(Espaco::E12);
        ui.add(Rotulo::sobrelinha("Tabela do IBPT"));
        ui.add_space(Espaco::E4);
        match &f.situacao.versao {
            Some(versao) => {
                ui.columns(3, |c| {
                    dado(&mut c[0], "Versão", versao);
                    dado(&mut c[1], "NCMs", &f.situacao.linhas.to_string());
                    dado(
                        &mut c[2],
                        "Vale até",
                        &f.situacao
                            .vigencia_fim
                            .map_or_else(|| "—".into(), Data::formatar),
                    );
                });
                if f.vencida(hoje) {
                    ui.add_space(Espaco::E8);
                    ui.add(Etiqueta::atencao("Tabela vencida: baixe e importe a nova").com_ponto());
                }
            }
            None => {
                ui.add(Rotulo::apoio(
                    "Nenhuma tabela importada ainda. Enquanto isso, valem as alíquotas padrão.",
                ));
            }
        }
        ui.add_space(Espaco::E8);
        let rotulo = if f.situacao.versao.is_some() {
            "Importar tabela nova…"
        } else {
            "Importar tabela do IBPT…"
        };
        importar_agora = pode && ui.add(Botao::secundario(rotulo)).clicked();

        ui.add_space(Espaco::E16);
        ui.add(Rotulo::sobrelinha("Alíquotas padrão (NCM fora da tabela)"));
        ui.add_space(Espaco::E4);
        let [e_nac, e_imp, e_est, e_mun] = erros;
        // Duas por linha: quatro lado a lado cortavam os rótulos a 1280.
        ui.columns(2, |c| {
            c[0].add(
                Campo::novo("Federal, nacional (%)", &mut f.nacional)
                    .marcador("ex.: 4,5")
                    .erro(e_nac),
            );
            c[1].add(
                Campo::novo("Federal, importado (%)", &mut f.importado)
                    .marcador("igual ao nacional")
                    .erro(e_imp),
            );
        });
        ui.columns(2, |c| {
            c[0].add(
                Campo::novo("Estadual (%)", &mut f.estadual)
                    .marcador("0")
                    .erro(e_est),
            );
            c[1].add(
                Campo::novo("Municipal (%)", &mut f.municipal)
                    .marcador("0")
                    .erro(e_mun),
            );
        });
        ui.add_space(Espaco::E4);
        ui.add(Rotulo::apoio("Deixe tudo vazio para não usar padrão."));
        ui.add_space(Espaco::E12);
        salvar_agora = pode && ui.add(Botao::primario("Salvar alíquotas")).clicked();
    });
    if importar_agora {
        escolher_e_importar(ui.ctx(), motor, sessao, f);
    }
    if salvar_agora {
        match salvar(motor, sessao, f) {
            Ok(()) => notificar(ui.ctx(), Notificacao::sucesso("Alíquotas padrão salvas")),
            Err(e) => notificar(ui.ctx(), Notificacao::erro(e.mensagem)),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn importado_vazio_e_o_nacional_e_tudo_vazio_e_sem_padrao() {
        let mut f = FormTributos::default();
        assert_eq!(f.padrao().unwrap(), None);
        f.nacional = "4,5".into();
        f.estadual = "2".into();
        let a = f.padrao().unwrap().unwrap();
        assert_eq!(a.federal_importado, a.federal_nacional);
        assert_eq!(a.estadual, Percentual::pontos(2));
        f.municipal = "abc".into();
        assert_eq!(f.padrao().unwrap_err().campo.as_deref(), Some("municipal"));
    }
}
