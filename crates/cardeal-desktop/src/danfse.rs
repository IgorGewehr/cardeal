//! O `DANFSe` (o PDF da NFS-e para o cliente) a partir do **XML autorizado** da NFS-e — a NT
//! 008/2026 manda representar as tags do XML, nada além. Cada campo segue o caminho da tabela
//! do item 2.4.5; os códigos viram a descrição do leiaute; o que não veio vira "-".

use cardeal_fiscal::xml_arvore::No;
use cardeal_kernel::Dinheiro;
use cardeal_pdf::{
    DanfsePdf, DestinatarioDanfse, FederalDanfse, IbsCbsDanfse, IssqnDanfse, MarcaDanfse,
    PessoaDanfse, TotaisNfse,
};

/// O texto ou vazio.
fn t(no: &No, caminho: &str) -> String {
    no.texto(caminho).unwrap_or_default()
}

/// "AAAA-MM-DD..." → "DD/MM/AAAA".
fn data(s: &str) -> String {
    match (s.get(0..4), s.get(5..7), s.get(8..10)) {
        (Some(a), Some(m), Some(d)) => format!("{d}/{m}/{a}"),
        _ => s.to_owned(),
    }
}

/// "AAAA-MM-DDThh:mm:ss..." → "DD/MM/AAAA hh:mm:ss" (como está no XML, no fuso dele).
fn data_hora(s: &str) -> String {
    match s.get(11..19) {
        Some(h) => format!("{} {h}", data(s)),
        None => data(s),
    }
}

/// O valor do XML ("1234.50") em reais ("R$ 1.234,50"); vazio fica vazio.
fn reais(s: &str) -> String {
    Dinheiro::de_str(s.trim())
        .map(Dinheiro::formatar_com_simbolo)
        .unwrap_or_default()
}

/// O percentual do XML ("2.00") como "2,00%".
fn pct(s: &str) -> String {
    if s.trim().is_empty() {
        String::new()
    } else {
        format!("{}%", s.trim().replace('.', ","))
    }
}

fn digitos(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

fn documento(no: &No) -> String {
    if let Some(c) = no.texto("CNPJ") {
        let d = digitos(&c);
        if d.len() == 14 {
            return format!(
                "{}.{}.{}/{}-{}",
                &d[0..2],
                &d[2..5],
                &d[5..8],
                &d[8..12],
                &d[12..14]
            );
        }
        return c;
    }
    if let Some(c) = no.texto("CPF") {
        let d = digitos(&c);
        if d.len() == 11 {
            return format!("{}.{}.{}-{}", &d[0..3], &d[3..6], &d[6..9], &d[9..11]);
        }
        return c;
    }
    t(no, "NIF")
}

fn telefone(f: &str) -> String {
    let d = digitos(f);
    match d.len() {
        10 => format!("({}) {}-{}", &d[0..2], &d[2..6], &d[6..10]),
        11 => format!("({}) {}-{}", &d[0..2], &d[2..7], &d[7..11]),
        _ => f.to_owned(),
    }
}

fn cep(c: &str) -> String {
    let d = digitos(c);
    if d.len() == 8 {
        format!("{}.{}-{}", &d[0..2], &d[2..5], &d[5..8])
    } else {
        c.to_owned()
    }
}

/// "Nome / UF" do código IBGE (a tabela do kernel); sem o código na tabela, o código.
fn municipio(codigo: &str) -> String {
    digitos(codigo)
        .parse::<u32>()
        .ok()
        .and_then(cardeal_kernel::municipio::municipio)
        .map_or_else(
            || codigo.to_owned(),
            |(uf, nome)| format!("{nome} / {}", uf.sigla()),
        )
}

/// A UF do código IBGE.
fn uf_de(codigo: &str) -> String {
    digitos(codigo)
        .parse::<u32>()
        .ok()
        .and_then(cardeal_kernel::municipio::municipio)
        .map(|(uf, _)| uf.sigla().to_owned())
        .unwrap_or_default()
}

/// Uma pessoa a partir do grupo (`prest`, `toma`, `interm`, `dest`) — o endereço em `end`
/// (nacional ou exterior). `emit`, o do cadastro nacional, completa o que o grupo não traz.
fn pessoa(no: &No, emit: Option<&No>) -> PessoaDanfse {
    let get = |c: &str| no.texto(c).or_else(|| emit.and_then(|e| e.texto(c)));
    let end = no.em("end").or_else(|| emit.and_then(|e| e.em("enderNac")));
    let (mun, ibge_cep) = match end {
        Some(e) => {
            let nac = e.em("endNac").unwrap_or(e);
            match nac.texto("cMun") {
                Some(cmun) => (
                    municipio(&cmun),
                    format!("{cmun} / {}", cep(&t(nac, "CEP"))),
                ),
                None => (
                    format!(
                        "{} / {}",
                        t(e, "endExt/xCidade"),
                        t(e, "endExt/xEstProvReg")
                    ),
                    format!("- / {}", t(e, "endExt/cEndPost")),
                ),
            }
        }
        None => (String::new(), String::new()),
    };
    let endereco = end.map_or_else(String::new, |e| {
        ["xLgr", "nro", "xCpl", "xBairro"]
            .iter()
            .filter_map(|c| e.texto(c))
            .collect::<Vec<_>>()
            .join(", ")
    });
    PessoaDanfse {
        documento: {
            let d = documento(no);
            if d.is_empty() {
                emit.map(documento).unwrap_or_default()
            } else {
                d
            }
        },
        inscricao_municipal: get("IM").unwrap_or_default(),
        telefone: get("fone").map(|f| telefone(&f)).unwrap_or_default(),
        nome: get("xNome").unwrap_or_default(),
        municipio: mun,
        ibge_cep,
        endereco,
        email: get("email").unwrap_or_default(),
    }
}

fn descricao<'a>(codigo: &str, opcoes: &[(&str, &'a str)]) -> &'a str {
    opcoes
        .iter()
        .find(|(c, _)| *c == codigo)
        .map_or("", |(_, d)| d)
}

/// "nnnnnn" → "nn.nn.nn".
fn trib_nacional(c: &str) -> String {
    let d = digitos(c);
    if d.len() == 6 {
        format!("{}.{}.{}", &d[0..2], &d[2..4], &d[4..6])
    } else {
        c.to_owned()
    }
}

/// A linha dos totais aproximados dos tributos (Lei 12.741/2012), sempre presente (nota 10).
fn totais_aproximados(tot: Option<&No>) -> String {
    let prefixo = "Totais Aproximados dos Tributos cfe. Lei nº 12.741/2012:";
    let Some(tot) = tot else {
        return format!("{prefixo} Federais: - ; Estaduais: - ; Municipais: -");
    };
    if let Some(v) = tot.em("vTotTrib") {
        return format!(
            "{prefixo} Federais: {} ; Estaduais: {} ; Municipais: {}",
            reais(&t(v, "vTotTribFed")),
            reais(&t(v, "vTotTribEst")),
            reais(&t(v, "vTotTribMun"))
        );
    }
    if let Some(p) = tot.em("pTotTrib") {
        return format!(
            "{prefixo} Federais: {} ; Estaduais: {} ; Municipais: {}",
            pct(&t(p, "pTotTribFed")),
            pct(&t(p, "pTotTribEst")),
            pct(&t(p, "pTotTribMun"))
        );
    }
    if let Some(sn) = tot.texto("pTotTribSN") {
        return format!("{prefixo} Simples Nacional: {}", pct(&sn));
    }
    format!("{prefixo} Federais: - ; Estaduais: - ; Municipais: -")
}

/// O `DANFSe` da NFS-e autorizada (`xml`), com a marca d'água da situação.
///
/// # Errors
/// O XML não é de uma NFS-e (sem `infNFSe` ou sem a DPS).
#[allow(clippy::too_many_lines)]
pub fn montar(xml: &str, cancelada: bool) -> Result<DanfsePdf, String> {
    let raiz = No::ler(xml).map_err(|e| format!("XML da NFS-e ilegível: {e}"))?;
    let inf = if raiz.nome == "infNFSe" {
        &raiz
    } else {
        raiz.em("infNFSe")
            .ok_or_else(|| "o XML não é de uma NFS-e (sem infNFSe)".to_owned())?
    };
    let dps = inf
        .em("DPS/infDPS")
        .ok_or_else(|| "o XML da NFS-e não traz a DPS".to_owned())?;
    let emit = inf.em("emit");
    let chave = inf
        .atributo("Id")
        .map(|i| i.trim_start_matches("NFS").to_owned())
        .unwrap_or_default();
    let tp_amb = t(dps, "tpAmb");
    let ctrib = t(dps, "serv/cServ/cTribNac");

    let prest = dps.em("prest").cloned().unwrap_or_default();
    let prestador = pessoa(&prest, emit);
    let tomador = dps.em("toma").map(|n| pessoa(n, None));
    let ibscbs_dps = dps.em("IBSCBS");
    let destinatario = match ibscbs_dps.and_then(|g| g.em("dest")) {
        Some(d) => DestinatarioDanfse::Pessoa(pessoa(d, None)),
        None if tomador.is_some() => DestinatarioDanfse::ProprioTomador,
        None => DestinatarioDanfse::NaoIdentificado,
    };
    let intermediario = dps.em("interm").map(|n| pessoa(n, None));

    let municipio_emissor = if ctrib.starts_with("99") {
        String::new()
    } else {
        format!(
            "Município: {} / {}",
            t(inf, "xLocEmi"),
            emit.map(|e| t(e, "enderNac/UF")).unwrap_or_default()
        )
    };

    let trib_mun = dps.em("valores/trib/tribMun");
    let issqn = trib_mun.and_then(|m| {
        let tipo = t(m, "tribISSQN");
        if tipo.is_empty() {
            return None;
        }
        Some(IssqnDanfse {
            tipo: descricao(
                &tipo,
                &[
                    ("1", "Operação Tributável"),
                    ("2", "Imunidade"),
                    ("3", "Exportação de Serviço"),
                    ("4", "Não Incidência"),
                ],
            )
            .to_owned(),
            incidencia: inf.texto("xLocIncid").map_or_else(String::new, |x| {
                format!(
                    "{x} / {} / {}",
                    uf_de(&t(inf, "cLocIncid")),
                    m.texto("cPaisResult").unwrap_or_else(|| "BR".into())
                )
            }),
            regime_especial: descricao(
                &t(&prest, "regTrib/regEspTrib"),
                &[
                    ("0", "Nenhum"),
                    ("1", "Ato Cooperado (Cooperativa)"),
                    ("2", "Estimativa"),
                    ("3", "Microempresa Municipal"),
                    ("4", "Notário ou Registrador"),
                    ("5", "Profissional Autônomo"),
                    ("6", "Sociedade de Profissionais"),
                    ("9", "Outros"),
                ],
            )
            .to_owned(),
            imunidade: descricao(
                &t(m, "tpImunidade"),
                &[
                    ("0", "Imunidade (tipo não informado)"),
                    ("1", "Patrimônio, renda ou serviços uns dos outros"),
                    ("2", "Templos de qualquer culto"),
                    (
                        "3",
                        "Patrimônio, renda ou serviços dos partidos políticos...",
                    ),
                    ("4", "Livros, jornais, periódicos e o papel..."),
                    ("5", "Fonogramas e videofonogramas musicais..."),
                ],
            )
            .to_owned(),
            suspensao: descricao(
                &t(m, "exigSusp/tpSusp"),
                &[
                    ("1", "Exigibilidade Suspensa por Decisão Judicial"),
                    ("2", "Exigibilidade Suspensa por Processo Administrativo"),
                ],
            )
            .to_owned(),
            processo: t(m, "exigSusp/nProcesso"),
            beneficio: descricao(
                &t(inf, "valores/tpBM"),
                &[
                    ("1", "Isenção"),
                    ("2", "Redução da BC em 'ppBM' %"),
                    ("3", "Redução da BC em R$ 'vInfoBM'"),
                    ("4", "Alíquota Diferenciada de 'aliqDifBM' %"),
                ],
            )
            .to_owned(),
            calculo_bm: reais(
                &inf.texto("valores/vCalcBM")
                    .or_else(|| m.texto("BM/vRedBCBM"))
                    .unwrap_or_default(),
            ),
            deducoes: reais(
                &dps.texto("valores/vDedRed/vDR")
                    .or_else(|| inf.texto("valores/vCalcDR"))
                    .unwrap_or_default(),
            ),
            desconto_incondicionado: reais(&t(dps, "valores/vDescCondIncond/vDescIncond")),
            base: reais(&t(inf, "valores/vBC")),
            aliquota: pct(&t(inf, "valores/pAliqAplic")),
            retencao: descricao(
                &t(m, "tpRetISSQN"),
                &[
                    ("1", "Não Retido"),
                    ("2", "Retido pelo Tomador"),
                    ("3", "Retido pelo Intermediário"),
                ],
            )
            .to_owned(),
            apurado: reais(&t(inf, "valores/vISSQN")),
        })
    });

    let fed = dps.em("valores/trib/tribFed");
    let competencia = t(dps, "dCompet");
    let federal = {
        let f = |c: &str| fed.map(|n| t(n, c)).unwrap_or_default();
        let retido = f("piscofins/tpRetPisCofins") == "1";
        let soma = |v: &[String]| -> String {
            let total: Dinheiro = v
                .iter()
                .filter_map(|s| Dinheiro::de_str(s.trim()).ok())
                .sum();
            if v.iter().all(|s| s.trim().is_empty()) {
                String::new()
            } else {
                total.formatar_com_simbolo()
            }
        };
        FederalDanfse {
            irrf: reais(&f("vRetIRRF")),
            cp_retida: reais(&f("vRetCP")),
            contribuicoes_retidas: if retido {
                soma(&[f("vRetCSLL"), f("piscofins/vPis"), f("piscofins/vCofins")])
            } else {
                reais(&f("vRetCSLL"))
            },
            pis: if retido {
                "R$ 0,00".into()
            } else {
                reais(&f("piscofins/vPis"))
            },
            cofins: if retido {
                "R$ 0,00".into()
            } else {
                reais(&f("piscofins/vCofins"))
            },
            descricao_retidas: match f("piscofins/tpRetPisCofins").as_str() {
                "" => String::new(),
                "1" => "PIS/COFINS Retido".into(),
                "2" => "PIS/COFINS Não Retido".into(),
                outro => format!("Retenção tipo {outro}"),
            },
            com_pis_cofins: competencia
                .get(0..4)
                .and_then(|a| a.parse::<i32>().ok())
                .is_none_or(|a| a <= 2026),
        }
    };

    let g = inf.em("IBSCBS");
    let gv = |c: &str| g.map(|n| t(n, c)).unwrap_or_default();
    let trib_ibs = ibscbs_dps.and_then(|n| n.em("valores/trib/gIBSCBS"));
    let ibs_cbs = IbsCbsDanfse {
        cst: trib_ibs.map_or_else(String::new, |n| {
            format!("{} / {}", t(n, "CST"), t(n, "cClassTrib"))
        }),
        incidencia: if g.is_some() {
            format!(
                "{} / {} / {} / {}",
                ibscbs_dps.map(|n| t(n, "cIndOp")).unwrap_or_default(),
                gv("cLocalidadeIncid"),
                gv("xLocalidadeIncid"),
                uf_de(&gv("cLocalidadeIncid"))
            )
        } else {
            String::new()
        },
        exclusoes: String::new(),
        base: reais(&gv("valores/vBC")),
        reducoes: if g.is_some() {
            format!(
                "{} / {} / {}",
                pct(&gv("valores/uf/pRedAliqUF")),
                pct(&gv("valores/mun/pRedAliqMun")),
                pct(&gv("valores/fed/pRedAliqCBS"))
            )
        } else {
            String::new()
        },
        aliquotas_ibs: if g.is_some() {
            format!(
                "{} / {}",
                pct(&gv("valores/uf/pIBSUF")),
                pct(&gv("valores/mun/pIBSMun"))
            )
        } else {
            String::new()
        },
        efetiva_mun: pct(&gv("valores/mun/pAliqEfetMun")),
        valor_mun: reais(&gv("totCIBS/gIBS/gIBSMunTot/vIBSMun")),
        efetiva_uf: pct(&gv("valores/uf/pAliqEfetUF")),
        valor_uf: reais(&gv("totCIBS/gIBS/gIBSUFTot/vIBSUF")),
        total_ibs: reais(&gv("totCIBS/gIBS/vIBSTot")),
        aliquota_cbs: pct(&gv("valores/fed/pCBS")),
        efetiva_cbs: pct(&gv("valores/fed/pAliqEfetCBS")),
        total_cbs: reais(&gv("totCIBS/gCBS/vCBS")),
    };
    let total_ibs_cbs = {
        let (i, c) = (gv("totCIBS/gIBS/vIBSTot"), gv("totCIBS/gCBS/vCBS"));
        if i.is_empty() && c.is_empty() {
            String::new()
        } else {
            [i, c]
                .iter()
                .filter_map(|s| Dinheiro::de_str(s.trim()).ok())
                .sum::<Dinheiro>()
                .formatar_com_simbolo()
        }
    };

    let totais = TotaisNfse {
        servico: reais(&t(dps, "valores/vServPrest/vServ")),
        desconto_incondicionado: reais(&t(dps, "valores/vDescCondIncond/vDescIncond")),
        desconto_condicionado: reais(&t(dps, "valores/vDescCondIncond/vDescCond")),
        retencoes: reais(&t(inf, "valores/vTotalRet")),
        liquido: reais(&t(inf, "valores/vLiq")),
        ibs_cbs: total_ibs_cbs,
        liquido_com_ibs_cbs: reais(&gv("totCIBS/vTotNF")),
    };

    // Informações complementares, na ordem da NT, separadas por "|"; os totais sempre.
    let mut partes = Vec::new();
    let mut junta = |rotulo: &str, v: Option<String>| {
        if let Some(v) = v {
            partes.push(format!("{rotulo} {v}"));
        }
    };
    junta("Inf. Cont.:", dps.texto("serv/infoCompl/xInfComp"));
    junta("NFS-e Subst.:", dps.texto("subst/chSubstda"));
    junta("Doc. Ref.:", dps.texto("serv/infoCompl/docRef"));
    junta("Cod. Obra:", dps.texto("serv/obra/cObra"));
    junta("Insc. Imob.:", dps.texto("serv/obra/inscImobFisc"));
    junta("Cod. Evt.:", dps.texto("serv/atvEvento/idAtvEvt"));
    junta("Núm. Ped.:", dps.texto("serv/infoCompl/xPed"));
    junta("Inf. A. T. Mun.:", inf.texto("xOutInf"));
    let mut informacoes = Vec::new();
    if !partes.is_empty() {
        informacoes.push(partes.join(" | "));
    }
    informacoes.push(totais_aproximados(dps.em("valores/trib/totTrib")));

    Ok(DanfsePdf {
        municipio_emissor,
        ambiente_gerador: format!(
            "Ambiente Gerador: {}",
            descricao(
                &t(inf, "ambGer"),
                &[("1", "Prefeitura"), ("2", "Sistema Nacional NFS-e")]
            )
        ),
        tipo_ambiente: format!(
            "Tipo de Ambiente: {}",
            descricao(&tp_amb, &[("1", "Produção"), ("2", "Homologação")])
        ),
        homologacao: tp_amb == "2",
        chave,
        numero: t(inf, "nNFSe"),
        competencia: data(&competencia),
        emissao_nfse: data_hora(&t(inf, "dhProc")),
        numero_dps: t(dps, "nDPS"),
        serie_dps: t(dps, "serie"),
        emissao_dps: data_hora(&t(dps, "dhEmi")),
        emitente: descricao(
            &t(dps, "tpEmit"),
            &[("1", "Prestador"), ("2", "Tomador"), ("3", "Intermediário")],
        )
        .to_owned(),
        situacao: descricao(
            &t(inf, "cStat"),
            &[
                ("100", "NFS-e Gerada"),
                ("101", "NFS-e de Substituição Gerada"),
                ("102", "NFS-e de Decisão Judicial"),
                ("103", "NFS-e Avulsa"),
            ],
        )
        .to_owned(),
        finalidade: descricao(
            &ibscbs_dps
                .and_then(|n| n.texto("finNFSe"))
                .or_else(|| dps.texto("finNFSe"))
                .unwrap_or_default(),
            &[("0", "NFS-e regular")],
        )
        .to_owned(),
        prestador,
        simples_nacional: descricao(
            &t(&prest, "regTrib/opSimpNac"),
            &[
                ("1", "Não Optante"),
                ("2", "Optante - Microempreendedor Individual (MEI)"),
                (
                    "3",
                    "Optante - Microempresa ou Empresa de Pequeno Porte (ME/EPP)",
                ),
            ],
        )
        .to_owned(),
        regime_sn: descricao(
            &t(&prest, "regTrib/regApTribSN"),
            &[
                (
                    "1",
                    "Regime de apuração dos tributos federais e municipal pelo Simples Nacional",
                ),
                (
                    "2",
                    "Regime de apuração dos tributos federais pelo SN e o ISSQN pela NFS-e \
                     conforme respectiva legislação municipal do tributo",
                ),
                (
                    "3",
                    "Regime de apuração dos tributos federais e municipal pela NFS-e conforme \
                     respectivas legislações federal e municipal de cada tributo",
                ),
            ],
        )
        .to_owned(),
        tomador,
        destinatario,
        intermediario,
        codigo_tributacao: format!(
            "{} / {}",
            trib_nacional(&ctrib),
            dps.texto("serv/cServ/cTribMun")
                .unwrap_or_else(|| "-".into())
        ),
        nbs: t(dps, "serv/cServ/cNBS"),
        local_prestacao: inf.texto("xLocPrestacao").map_or_else(String::new, |x| {
            format!(
                "{x} / {} / {}",
                uf_de(&t(dps, "serv/locPrest/cLocPrestacao")),
                dps.texto("serv/locPrest/cPaisPrestacao")
                    .unwrap_or_else(|| "BR".into())
            )
        }),
        descricao_codigo: inf
            .texto("xTribMun")
            .or_else(|| inf.texto("xTribNac"))
            .unwrap_or_default(),
        descricao_servico: t(dps, "serv/cServ/xDescServ"),
        issqn,
        federal,
        ibs_cbs,
        totais,
        informacoes,
        marca: if cancelada {
            MarcaDanfse::Cancelada
        } else {
            MarcaDanfse::Nenhuma
        },
    })
}

/// O nome do arquivo do PDF.
#[must_use]
pub fn nome_do_arquivo(numero: &str) -> String {
    format!("NFS-e-{numero}.pdf")
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;

    /// Uma NFS-e autorizada como a Sefin devolve (estrutura do `NFSe_v1.01.xsd`), com a DPS
    /// que o Cardeal monta (Simples, tomador CPF, desconto).
    pub(crate) const NFSE: &str = r#"<?xml version="1.0" encoding="UTF-8"?><NFSe versao="1.01" xmlns="http://www.sped.fazenda.gov.br/nfse"><infNFSe Id="NFS43051082211222333000181000000000004226115801234567"><xLocEmi>Caxias do Sul</xLocEmi><xLocPrestacao>Caxias do Sul</xLocPrestacao><nNFSe>42</nNFSe><cLocIncid>4305108</cLocIncid><xLocIncid>Caxias do Sul</xLocIncid><xTribNac>Lubrificação, limpeza, lustração, revisão, carga e recarga, conserto, restauração, blindagem, manutenção e conservação de máquinas, veículos, aparelhos, equipamentos, motores, elevadores ou de qualquer objeto.</xTribNac><verAplic>SefinNac_1.0</verAplic><ambGer>2</ambGer><tpEmis>1</tpEmis><procEmi>1</procEmi><cStat>100</cStat><dhProc>2026-11-23T10:15:07-03:00</dhProc><nDFSe>1234</nDFSe><emit><CNPJ>11222333000181</CNPJ><IM>12345</IM><xNome>EMPRESA TESTE LTDA</xNome><enderNac><xLgr>Rua Sinimbu</xLgr><nro>1500</nro><xCpl>Sala 2</xCpl><xBairro>Centro</xBairro><cMun>4305108</cMun><UF>RS</UF><CEP>95020002</CEP></enderNac><fone>5433334444</fone><email>contato@empresa.com.br</email></emit><valores><vBC>400.00</vBC><vLiq>400.00</vLiq></valores><DPS versao="1.01"><infDPS Id="DPS430510821122233300018100001000000000000042"><tpAmb>2</tpAmb><dhEmi>2026-11-23T10:15:00-03:00</dhEmi><verAplic>Lunno</verAplic><serie>1</serie><nDPS>42</nDPS><dCompet>2026-11-23</dCompet><tpEmit>1</tpEmit><cLocEmi>4305108</cLocEmi><prest><CNPJ>11222333000181</CNPJ><IM>12345</IM><regTrib><opSimpNac>3</opSimpNac><regApTribSN>1</regApTribSN><regEspTrib>0</regEspTrib></regTrib></prest><toma><CPF>52998224725</CPF><xNome>Maria da Silva &amp; Filhos</xNome><end><endNac><cMun>4305108</cMun><CEP>95020002</CEP></endNac><xLgr>Rua A</xLgr><nro>10</nro><xBairro>Centro</xBairro></end><email>maria@exemplo.com.br</email></toma><serv><locPrest><cLocPrestacao>4305108</cLocPrestacao></locPrest><cServ><cTribNac>140101</cTribNac><xDescServ>OS 42 - iPhone 13: troca de tela (R$ 450,00)</xDescServ><cNBS>105011000</cNBS></cServ><infoCompl><xInfComp>Atendimento no balcão</xInfComp></infoCompl></serv><valores><vServPrest><vServ>450.00</vServ></vServPrest><vDescCondIncond><vDescIncond>50.00</vDescIncond></vDescCondIncond><trib><tribMun><tribISSQN>1</tribISSQN><tpRetISSQN>1</tpRetISSQN></tribMun><totTrib><pTotTribSN>6.00</pTotTribSN></totTrib></trib></valores></infDPS></DPS></infNFSe></NFSe>"#;

    #[test]
    fn le_a_nfse_autorizada_campo_a_campo() {
        let d = montar(NFSE, false).unwrap();
        assert_eq!(
            d.chave,
            "43051082211222333000181000000000004226115801234567"
        );
        assert_eq!(d.chave.len(), 50);
        assert_eq!(d.numero, "42");
        assert_eq!(d.competencia, "23/11/2026");
        assert_eq!(d.emissao_nfse, "23/11/2026 10:15:07");
        assert_eq!(d.situacao, "NFS-e Gerada");
        assert_eq!(d.emitente, "Prestador");
        assert!(d.homologacao);
        assert_eq!(
            d.ambiente_gerador,
            "Ambiente Gerador: Sistema Nacional NFS-e"
        );
        assert_eq!(d.municipio_emissor, "Município: Caxias do Sul / RS");
        // O prestador: documento e regime da DPS, nome e endereço do cadastro (emit).
        assert_eq!(d.prestador.documento, "11.222.333/0001-81");
        assert_eq!(d.prestador.nome, "EMPRESA TESTE LTDA");
        assert_eq!(d.prestador.ibge_cep, "4305108 / 95.020-002");
        assert_eq!(d.prestador.telefone, "(54) 3333-4444");
        assert_eq!(d.prestador.municipio, "Caxias do Sul / RS");
        assert_eq!(d.prestador.endereco, "Rua Sinimbu, 1500, Sala 2, Centro");
        assert!(d.simples_nacional.contains("ME/EPP"));
        let toma = d.tomador.as_ref().unwrap();
        assert_eq!(toma.documento, "529.982.247-25");
        assert_eq!(toma.nome, "Maria da Silva & Filhos");
        assert_eq!(d.destinatario, DestinatarioDanfse::ProprioTomador);
        assert_eq!(d.codigo_tributacao, "14.01.01 / -");
        assert_eq!(d.local_prestacao, "Caxias do Sul / RS / BR");
        let iss = d.issqn.as_ref().unwrap();
        assert_eq!(iss.tipo, "Operação Tributável");
        assert_eq!(iss.retencao, "Não Retido");
        assert_eq!(iss.base, "R$ 400,00");
        assert_eq!(d.totais.servico, "R$ 450,00");
        assert_eq!(d.totais.desconto_incondicionado, "R$ 50,00");
        assert_eq!(d.totais.liquido, "R$ 400,00");
        assert!(d.informacoes[0].contains("Inf. Cont.: Atendimento no balcão"));
        assert!(d.informacoes[1].contains("Simples Nacional: 6,00%"));
        assert_eq!(d.marca, MarcaDanfse::Nenhuma);
        // E vira um PDF de uma página.
        let pdf = cardeal_pdf::gerar_danfse(&d).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        if let Ok(pasta) = std::env::var("CARDEAL_DANFSE_SAIDA") {
            std::fs::write(std::path::Path::new(&pasta).join("do-xml.pdf"), &pdf).unwrap();
        }
    }

    #[test]
    fn cancelada_ganha_a_marca_e_xml_que_nao_e_nfse_e_recusado() {
        assert_eq!(montar(NFSE, true).unwrap().marca, MarcaDanfse::Cancelada);
        assert!(montar("<NFe/>", false).is_err());
        assert!(montar("isso não é xml <", false).is_err());
    }
}
