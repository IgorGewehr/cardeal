//! **Tributos aproximados** (Lei 12.741/2012, a "Lei da Transparência"): a venda ao consumidor
//! final informa o valor aproximado dos tributos federais, estaduais e municipais — na NFC-e
//! sempre, na NF-e quando o destinatário é consumidor final.
//!
//! - **Fonte:** a tabela do IBPT (o arquivo `TabelaIBPTax{UF}…csv` que a empresa baixa no site
//!   do IBPT e importa em Configurações › Fiscal › Tributos aproximados), por NCM: o federal de
//!   produto nacional ou importado (pela origem do item), o estadual e o municipal.
//! - **Sem a tabela, ou NCM fora dela:** as alíquotas aproximadas que a empresa informar (a
//!   contabilidade sabe: no Simples, a alíquota efetiva). Sem nenhuma das duas, a nota sai sem o
//!   texto (Configurações › Fiscal mostra "a configurar").
//! - **Onde sai:** nas informações complementares (`infCpl`), que a lei aceita e que o DANFCE e
//!   o DANFE imprimem: "Trib. aprox.: R$ x Federal, R$ y Estadual e R$ z Municipal. Fonte: IBPT
//!   {versão}". O XML é o mesmo pelo `sefaz-api` e na contingência off-line.

use std::collections::HashMap;

use cardeal_fiscal::ItemDocumento;
use cardeal_kernel::{Arredondamento, Data, Dinheiro, Percentual};
use serde::{Deserialize, Serialize};

/// As alíquotas aproximadas de um NCM (ou as padrão da empresa).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Aliquotas {
    /// Federal, produto nacional.
    pub federal_nacional: Percentual,
    /// Federal, produto importado.
    pub federal_importado: Percentual,
    /// Estadual.
    pub estadual: Percentual,
    /// Municipal.
    pub municipal: Percentual,
}

/// Uma linha da tabela do IBPT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinhaIbpt {
    /// O NCM (8 dígitos).
    pub ncm: String,
    /// As alíquotas.
    pub aliquotas: Aliquotas,
}

/// A tabela do IBPT lida do arquivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabelaIbpt {
    /// A versão ("25.2.F").
    pub versao: String,
    /// A chave da versão (vai no texto da nota).
    pub chave: String,
    /// Até quando vale.
    pub vigencia_fim: Option<Data>,
    /// As linhas de NCM (sem as de serviço).
    pub linhas: Vec<LinhaIbpt>,
}

/// O valor aproximado dos tributos de uma nota.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Valores {
    /// Federal.
    pub federal: Dinheiro,
    /// Estadual.
    pub estadual: Dinheiro,
    /// Municipal.
    pub municipal: Dinheiro,
}

impl Valores {
    /// A soma.
    #[must_use]
    pub fn total(&self) -> Dinheiro {
        self.federal + self.estadual + self.municipal
    }
}

/// "13.45" (o formato do IBPT) ou "13,45" em percentual.
fn percentual(campo: &str) -> Option<Percentual> {
    let t = campo.trim();
    if t.is_empty() {
        return Some(Percentual::ZERO);
    }
    Percentual::de_str(t).ok()
}

/// Lê o CSV do IBPT (separado por `;`, com cabeçalho; latin-1 ou UTF-8 — o chamador decodifica).
/// Ficam só as linhas de NCM (tipo 0) sem exceção da TIPI.
///
/// # Errors
/// O arquivo não é a tabela do IBPT (sem as colunas esperadas, ou sem nenhuma linha de NCM).
pub fn ler_tabela_ibpt(texto: &str) -> Result<TabelaIbpt, String> {
    let mut linhas = texto.lines();
    let cabecalho: Vec<String> = linhas
        .next()
        .ok_or("o arquivo está vazio")?
        .trim_start_matches('\u{feff}')
        .split(';')
        .map(|c| c.trim().to_lowercase())
        .collect();
    let col = |nome: &str| {
        cabecalho
            .iter()
            .position(|c| c == nome)
            .ok_or_else(|| format!("não é a tabela do IBPT: falta a coluna \"{nome}\""))
    };
    let (codigo, ex, tipo) = (col("codigo")?, col("ex")?, col("tipo")?);
    let (nac, imp, est, mun) = (
        col("nacionalfederal")?,
        col("importadosfederal")?,
        col("estadual")?,
        col("municipal")?,
    );
    let (fim, chave, versao) = (col("vigenciafim")?, col("chave")?, col("versao")?);
    let mut tabela = TabelaIbpt {
        versao: String::new(),
        chave: String::new(),
        vigencia_fim: None,
        linhas: Vec::new(),
    };
    for (n, linha) in linhas.enumerate() {
        if linha.trim().is_empty() {
            continue;
        }
        let c: Vec<&str> = linha.split(';').collect();
        let campo = |i: usize| c.get(i).map_or("", |s| s.trim().trim_matches('"'));
        if campo(tipo) != "0" || !campo(ex).is_empty() {
            continue;
        }
        let ncm: String = campo(codigo).chars().filter(char::is_ascii_digit).collect();
        if ncm.len() != 8 {
            continue;
        }
        let ler = |i: usize| {
            percentual(campo(i)).ok_or_else(|| format!("linha {}: percentual inválido", n + 2))
        };
        tabela.linhas.push(LinhaIbpt {
            ncm,
            aliquotas: Aliquotas {
                federal_nacional: ler(nac)?,
                federal_importado: ler(imp)?,
                estadual: ler(est)?,
                municipal: ler(mun)?,
            },
        });
        if tabela.versao.is_empty() {
            campo(versao).clone_into(&mut tabela.versao);
            campo(chave).clone_into(&mut tabela.chave);
            tabela.vigencia_fim = Data::de_str(campo(fim)).ok();
        }
    }
    if tabela.linhas.is_empty() {
        return Err("não é a tabela do IBPT: nenhuma linha de NCM".into());
    }
    Ok(tabela)
}

/// O arquivo como texto: UTF-8, ou latin-1 (o IBPT costuma mandar assim).
#[must_use]
pub fn decodificar(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(t) => t.to_owned(),
        Err(_) => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

/// A origem do produto é importada? (1, 2, 6 e 7 — a tabela de origem do ICMS.)
const fn importado(origem: u8) -> bool {
    matches!(origem, 1 | 2 | 6 | 7)
}

/// Os valores aproximados da nota: cada item pelo NCM da tabela, ou pelas padrão. `None` se
/// algum item não tem de onde tirar (a nota sai sem o texto, em vez de com um valor errado).
#[must_use]
pub fn calcular<S: std::hash::BuildHasher>(
    itens: &[ItemDocumento],
    tabela: &HashMap<String, Aliquotas, S>,
    padrao: Option<Aliquotas>,
) -> Option<Valores> {
    let mut v = Valores::default();
    for item in itens {
        let a = tabela.get(&item.ncm).copied().or(padrao)?;
        let base = item.valor_liquido();
        let federal = if importado(item.impostos.icms.origem) {
            a.federal_importado
        } else {
            a.federal_nacional
        };
        let parte = |p: Percentual| base.aplicar(p, Arredondamento::MeioAcima);
        v.federal += parte(federal);
        v.estadual += parte(a.estadual);
        v.municipal += parte(a.municipal);
    }
    Some(v)
}

/// O texto das informações complementares.
#[must_use]
pub fn texto(v: &Valores, fonte: &str) -> String {
    format!(
        "Trib. aprox.: {} Federal, {} Estadual e {} Municipal (total {}). Fonte: {fonte}.",
        v.federal.formatar_com_simbolo(),
        v.estadual.formatar_com_simbolo(),
        v.municipal.formatar_com_simbolo(),
        v.total().formatar_com_simbolo(),
    )
}

/// Junta o texto às informações que a nota já tem (o do Simples, a referência…).
pub fn anexar(informacoes: &mut Option<String>, texto: String) {
    *informacoes = Some(match informacoes.take() {
        Some(i) if !i.trim().is_empty() => format!("{} {texto}", i.trim_end()),
        _ => texto,
    });
}

#[cfg(feature = "sqlite")]
pub(crate) mod sqlite {
    use std::collections::HashMap;

    use cardeal_kernel::{CodigoErro, Data, Erro, Id, Instante, Percentual, Resultado};
    use rusqlite::{params, Connection, OptionalExtension};

    use super::{Aliquotas, TabelaIbpt};

    fn falha(e: &rusqlite::Error) -> Erro {
        Erro::novo(CodigoErro::FALHA_INTERNA, e.to_string())
    }

    /// O banco guarda em milésimos de ponto (13,45% = 13450).
    fn pct(v: i64) -> Percentual {
        Percentual::milesimos(v)
    }

    fn mil(p: Percentual) -> i64 {
        p.unidades_internas() / 1_000
    }

    /// Troca a tabela da empresa pela nova.
    pub(crate) fn gravar_tabela(
        c: &Connection,
        empresa: Id,
        t: &TabelaIbpt,
        agora: Instante,
    ) -> Resultado<()> {
        let e = empresa.em_bytes();
        c.execute("DELETE FROM fiscal_ibpt WHERE empresa = ?1", [e.as_slice()])
            .map_err(|x| falha(&x))?;
        let mut ins = c
            .prepare_cached(
                "INSERT OR REPLACE INTO fiscal_ibpt
                   (empresa, ncm, nacional, importado, estadual, municipal)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )
            .map_err(|x| falha(&x))?;
        for l in &t.linhas {
            let a = &l.aliquotas;
            ins.execute(params![
                e.as_slice(),
                l.ncm,
                mil(a.federal_nacional),
                mil(a.federal_importado),
                mil(a.estadual),
                mil(a.municipal)
            ])
            .map_err(|x| falha(&x))?;
        }
        c.execute(
            "INSERT INTO fiscal_tributos_aproximados (empresa, versao, chave, vigencia_fim, linhas, importada_em)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(empresa) DO UPDATE SET versao = excluded.versao, chave = excluded.chave,
               vigencia_fim = excluded.vigencia_fim, linhas = excluded.linhas,
               importada_em = excluded.importada_em",
            params![
                e.as_slice(),
                t.versao,
                t.chave,
                t.vigencia_fim.map(Data::em_dias),
                i64::try_from(t.linhas.len()).unwrap_or(i64::MAX),
                agora.em_micros()
            ],
        )
        .map_err(|x| falha(&x))?;
        Ok(())
    }

    /// Grava as alíquotas padrão (`None` tira).
    pub(crate) fn gravar_padrao(
        c: &Connection,
        empresa: Id,
        padrao: Option<Aliquotas>,
    ) -> Resultado<()> {
        let e = empresa.em_bytes();
        c.execute(
            "INSERT INTO fiscal_tributos_aproximados (empresa) VALUES (?1)
             ON CONFLICT(empresa) DO NOTHING",
            [e.as_slice()],
        )
        .map_err(|x| falha(&x))?;
        let v = |f: fn(&Aliquotas) -> Percentual| padrao.as_ref().map(|a| mil(f(a)));
        c.execute(
            "UPDATE fiscal_tributos_aproximados
             SET padrao_nacional = ?2, padrao_importado = ?3, padrao_estadual = ?4,
                 padrao_municipal = ?5
             WHERE empresa = ?1",
            params![
                e.as_slice(),
                v(|a| a.federal_nacional),
                v(|a| a.federal_importado),
                v(|a| a.estadual),
                v(|a| a.municipal)
            ],
        )
        .map_err(|x| falha(&x))?;
        Ok(())
    }

    /// O que a empresa tem: (versão, chave, vigência até, linhas, padrão).
    pub(crate) fn situacao(c: &Connection, empresa: Id) -> Resultado<super::Situacao> {
        let linha = c
            .query_row(
                "SELECT versao, chave, vigencia_fim, linhas, padrao_nacional, padrao_importado,
                        padrao_estadual, padrao_municipal
                 FROM fiscal_tributos_aproximados WHERE empresa = ?1",
                [empresa.em_bytes().as_slice()],
                |r| {
                    let n: Option<i64> = r.get(4)?;
                    let padrao = match n {
                        Some(n) => Some(Aliquotas {
                            federal_nacional: pct(n),
                            federal_importado: pct(r.get::<_, Option<i64>>(5)?.unwrap_or(n)),
                            estadual: pct(r.get::<_, Option<i64>>(6)?.unwrap_or(0)),
                            municipal: pct(r.get::<_, Option<i64>>(7)?.unwrap_or(0)),
                        }),
                        None => None,
                    };
                    Ok(super::Situacao {
                        versao: r.get::<_, Option<String>>(0)?,
                        chave: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        vigencia_fim: r.get::<_, Option<i32>>(2)?.map(Data::de_dias),
                        linhas: u32::try_from(r.get::<_, Option<i64>>(3)?.unwrap_or(0))
                            .unwrap_or(0),
                        padrao,
                    })
                },
            )
            .optional()
            .map_err(|x| falha(&x))?;
        Ok(linha.unwrap_or_default())
    }

    /// As alíquotas dos NCMs pedidos.
    pub(crate) fn aliquotas(
        c: &Connection,
        empresa: Id,
        ncms: &[&str],
    ) -> Resultado<HashMap<String, Aliquotas>> {
        let mut stmt = c
            .prepare_cached(
                "SELECT nacional, importado, estadual, municipal FROM fiscal_ibpt
                 WHERE empresa = ?1 AND ncm = ?2",
            )
            .map_err(|x| falha(&x))?;
        let mut m = HashMap::new();
        for ncm in ncms {
            if m.contains_key(*ncm) {
                continue;
            }
            let a = stmt
                .query_row(params![empresa.em_bytes().as_slice(), ncm], |r| {
                    Ok(Aliquotas {
                        federal_nacional: pct(r.get(0)?),
                        federal_importado: pct(r.get(1)?),
                        estadual: pct(r.get(2)?),
                        municipal: pct(r.get(3)?),
                    })
                })
                .optional()
                .map_err(|x| falha(&x))?;
            if let Some(a) = a {
                m.insert((*ncm).to_owned(), a);
            }
        }
        Ok(m)
    }

    /// Na NF-e, só ao consumidor final (Lei 12.741).
    pub(crate) fn na_nfe(
        c: &Connection,
        empresa: Id,
        n: &mut cardeal_fiscal::Nfe,
    ) -> Resultado<()> {
        if n.consumidor_final {
            aplicar(c, empresa, &n.itens, &mut n.informacoes)?;
        }
        Ok(())
    }

    /// Põe o texto dos tributos aproximados nas informações da nota, se a empresa tem de onde
    /// tirar. Devolve se pôs.
    pub(crate) fn aplicar(
        c: &Connection,
        empresa: Id,
        itens: &[cardeal_fiscal::ItemDocumento],
        informacoes: &mut Option<String>,
    ) -> Resultado<bool> {
        let s = situacao(c, empresa)?;
        let ncms: Vec<&str> = itens.iter().map(|i| i.ncm.as_str()).collect();
        let tabela = if s.versao.is_some() {
            aliquotas(c, empresa, &ncms)?
        } else {
            HashMap::new()
        };
        let Some(v) = super::calcular(itens, &tabela, s.padrao) else {
            return Ok(false);
        };
        let fonte = match (&s.versao, tabela.is_empty()) {
            (Some(versao), false) => format!("IBPT {versao} {}", s.chave).trim().to_owned(),
            _ => "estimativa da empresa".to_owned(),
        };
        super::anexar(informacoes, super::texto(&v, &fonte));
        Ok(true)
    }
}

/// Importa a tabela do IBPT (o conteúdo do CSV, já como texto): troca a anterior.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportarTabelaIbpt {
    /// O CSV.
    pub csv: String,
}

impl cardeal_modkit::Comando for ImportarTabelaIbpt {
    /// A versão importada e quantos NCMs.
    type Saida = (String, u32);
    const PERMISSAO: &'static str = "fiscal.configurar";
    const RISCO: cardeal_modkit::Risco = cardeal_modkit::Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        uow: &mut cardeal_storage::UnidadeDeTrabalho,
    ) -> cardeal_kernel::Resultado<Self::Saida> {
        use cardeal_kernel::{CodigoErro, Erro};
        let t =
            ler_tabela_ibpt(&self.csv).map_err(|e| Erro::novo(CodigoErro::ENTRADA_INVALIDA, e))?;
        sqlite::gravar_tabela(uow.conexao(), ctx.empresa, &t, ctx.agora)?;
        Ok((t.versao, u32::try_from(t.linhas.len()).unwrap_or(u32::MAX)))
    }
}

/// As alíquotas aproximadas padrão da empresa (`None` tira).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DefinirTributosPadrao {
    /// As alíquotas.
    pub padrao: Option<Aliquotas>,
}

impl cardeal_modkit::Comando for DefinirTributosPadrao {
    type Saida = ();
    const PERMISSAO: &'static str = "fiscal.configurar";
    const RISCO: cardeal_modkit::Risco = cardeal_modkit::Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        uow: &mut cardeal_storage::UnidadeDeTrabalho,
    ) -> cardeal_kernel::Resultado<()> {
        use cardeal_kernel::{CodigoErro, Erro};
        if let Some(a) = &self.padrao {
            let todas = [
                a.federal_nacional,
                a.federal_importado,
                a.estadual,
                a.municipal,
            ];
            if todas.iter().any(|p| !p.e_fracao_valida()) {
                return Err(Erro::novo(
                    CodigoErro::FORA_DA_FAIXA,
                    "cada alíquota vai de 0% a 100%",
                ));
            }
        }
        sqlite::gravar_padrao(uow.conexao(), ctx.empresa, self.padrao)
    }
}

/// O que a empresa tem para os tributos aproximados.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct SituacaoTributosAproximados;

impl cardeal_modkit::Consulta for SituacaoTributosAproximados {
    type Saida = Situacao;
    const PERMISSAO: &'static str = "fiscal.ver";

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        c: &rusqlite::Connection,
    ) -> cardeal_kernel::Resultado<Situacao> {
        sqlite::situacao(c, ctx.empresa)
    }
}

/// O que a empresa configurou.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Situacao {
    /// A versão da tabela do IBPT importada.
    pub versao: Option<String>,
    /// A chave da versão.
    pub chave: String,
    /// Até quando a tabela vale.
    pub vigencia_fim: Option<Data>,
    /// Quantos NCMs.
    pub linhas: u32,
    /// As alíquotas padrão (sem a tabela, ou NCM fora dela).
    pub padrao: Option<Aliquotas>,
}

#[cfg(test)]
mod testes {
    use super::*;
    use cardeal_fiscal::{ContribuicaoItem, IcmsItem, ImpostosItem};

    fn zero() -> ContribuicaoItem {
        ContribuicaoItem {
            cst: "49".into(),
            base: None,
            aliquota: None,
            valor: None,
        }
    }
    use cardeal_kernel::{Preco, Quantidade};

    const CSV: &str = "codigo;ex;tipo;descricao;nacionalfederal;importadosfederal;estadual;municipal;vigenciainicio;vigenciafim;chave;versao;fonte\n\
        85171231;;0;Telefones celulares;13.45;17.95;18.00;0.00;01/12/2026;31/01/2027;A1B2C3;26.1.A;IBPTax\n\
        85171231;01;0;Exceção;1.00;1.00;1.00;0.00;01/12/2026;31/01/2027;A1B2C3;26.1.A;IBPTax\n\
        01012100;;0;Cavalos;4.20;4.20;12.00;0.00;01/12/2026;31/01/2027;A1B2C3;26.1.A;IBPTax\n\
        0101;;1;Serviço;5.00;5.00;0.00;2.00;01/12/2026;31/01/2027;A1B2C3;26.1.A;IBPTax\n";

    fn item(ncm: &str, reais: i64, origem: u8) -> ItemDocumento {
        ItemDocumento {
            codigo: "1".into(),
            gtin: None,
            descricao: "x".into(),
            ncm: ncm.into(),
            cest: None,
            cfop: "5102".into(),
            unidade: "UN".into(),
            quantidade: Quantidade::unidades(1),
            valor_unitario: Preco::de_str(&reais.to_string()).unwrap(),
            valor_bruto: Dinheiro::reais(reais),
            desconto: Dinheiro::ZERO,
            impostos: ImpostosItem {
                icms: IcmsItem {
                    origem,
                    cst: None,
                    csosn: Some("102".into()),
                    base: None,
                    aliquota: None,
                    valor: None,
                    reducao_base: None,
                },
                pis: zero(),
                cofins: zero(),
                ibs_cbs: None,
            },
        }
    }

    #[test]
    fn le_a_tabela_do_ibpt_so_com_os_ncm_sem_excecao() {
        let t = ler_tabela_ibpt(CSV).unwrap();
        assert_eq!(t.versao, "26.1.A");
        assert_eq!(t.chave, "A1B2C3");
        assert_eq!(t.vigencia_fim, Data::de_ymd(2027, 1, 31).ok());
        assert_eq!(t.linhas.len(), 2);
        assert_eq!(t.linhas[0].ncm, "85171231");
        assert_eq!(
            t.linhas[0].aliquotas.federal_nacional,
            Percentual::milesimos(13_450)
        );
        assert!(ler_tabela_ibpt("a;b\n1;2").unwrap_err().contains("IBPT"));
        assert_eq!(decodificar(b"Exce\xe7\xe3o"), "Exceção");
    }

    #[test]
    fn calcula_por_ncm_e_origem_e_cai_no_padrao_ou_em_nada() {
        let t = ler_tabela_ibpt(CSV).unwrap();
        let tabela: HashMap<_, _> = t.linhas.into_iter().map(|l| (l.ncm, l.aliquotas)).collect();
        // R$ 100 nacional + R$ 100 importado.
        let v = calcular(
            &[item("85171231", 100, 0), item("85171231", 100, 1)],
            &tabela,
            None,
        )
        .unwrap();
        assert_eq!(v.federal, Dinheiro::centavos(1_345 + 1_795));
        assert_eq!(v.estadual, Dinheiro::reais(36));
        assert_eq!(v.municipal, Dinheiro::ZERO);
        // NCM fora da tabela e sem padrão: nada (em vez de um valor errado).
        assert_eq!(calcular(&[item("99999999", 10, 0)], &tabela, None), None);
        let padrao = Aliquotas {
            federal_nacional: Percentual::pontos(4),
            federal_importado: Percentual::pontos(4),
            estadual: Percentual::pontos(2),
            municipal: Percentual::ZERO,
        };
        let v = calcular(&[item("99999999", 50, 0)], &tabela, Some(padrao)).unwrap();
        assert_eq!(
            (v.federal, v.estadual),
            (Dinheiro::reais(2), Dinheiro::reais(1))
        );
        let mut info =
            Some("Documento emitido por ME ou EPP optante pelo Simples Nacional.".into());
        anexar(&mut info, texto(&v, "IBPT 26.1.A"));
        assert_eq!(
            info.unwrap(),
            "Documento emitido por ME ou EPP optante pelo Simples Nacional. Trib. aprox.: \
             R$ 2,00 Federal, R$ 1,00 Estadual e R$ 0,00 Municipal (total R$ 3,00). Fonte: \
             IBPT 26.1.A."
        );
    }
}
