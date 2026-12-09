//! A **NF-e de entrada da devolução de venda** (finalidade 4, `tpNF` 0): a mercadoria que o
//! cliente devolveu (`docs/modulos/vendas.md`, `ConcluirDevolucao`) entra numa NF-e emitida pela
//! própria empresa, referenciando a NF-e de venda. Os itens são os da venda, na quantidade que
//! voltou (o valor e o desconto na proporção); o CFOP vem da operação 210 (Devolução de venda:
//! 1202/2202, ou 1411/2411 na mercadoria com ST) — só a produção própria (vendida com x101/x401)
//! copia o de entrada da venda (1201/2201, 1410/2410); CSOSN 900.
//!
//! Só quando o cliente **não** é contribuinte do ICMS: o contribuinte emite ele mesmo a NF-e de
//! devolução (a empresa a recebe como qualquer nota). Só no Simples Nacional (no regime normal a
//! devolução recupera o ICMS da venda, que ainda não está no cálculo) e só da venda que saiu em
//! NF-e autorizada — a da NFC-e do PDV fica para a devolução do PDV.

use cardeal_fiscal::{ContribuicaoItem, FinalidadeNfe, IcmsItem, IndicadorIe, ItemDocumento, Nfe};
#[cfg(feature = "sqlite")]
use cardeal_kernel::Resultado;
use cardeal_kernel::{Arredondamento, Data, Dinheiro, Id, Percentual, Quantidade};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
use cardeal_modkit::{Comando, Risco};
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
use serde::{Deserialize, Serialize};

use cardeal_regras_fiscais::biblioteca::chave;
use cardeal_regras_fiscais::{Contexto, ItemDoContexto, Operacao};

use crate::montagem::TEXTO_DO_SIMPLES;
use crate::regras::{MotorDaNota, Trilha};

/// A origem do documento fiscal (o id é o da devolução de venda).
pub const ORIGEM_DEVOLUCAO_VENDA: &str = "vendas_devolucao";

/// O CFOP de entrada da devolução de uma venda com `cfop`: 5102 → 1202, 6102 → 2202, 5101 →
/// 1201, 5405 → 1411, 6404 → 2411, 5401/5403 → 1410 (e 2410 de fora). `None`: sem devolução
/// conhecida. A nota só usa a tabela na produção própria ([`cfop_de_entrada`]).
#[must_use]
pub fn cfop_da_devolucao_de_venda(cfop: &str) -> Option<String> {
    let (dentro, resto) = match cfop.get(..1)? {
        "5" => ('1', cfop.get(1..)?),
        "6" => ('2', cfop.get(1..)?),
        _ => return None,
    };
    let fim = match resto {
        "101" => "201",
        "102" => "202",
        "405" | "404" | "403" => "411",
        "401" => "410",
        _ => return None,
    };
    Some(format!("{dentro}{fim}"))
}

/// Um item que voltou: o índice do item na NF-e de venda, a quantidade, o produto e a cadeia de
/// grupos dele (para as regras por produto e por grupo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemQueVoltou {
    /// A posição do item na NF-e de venda (a mesma do pedido).
    pub indice: usize,
    /// Quanto voltou.
    pub quantidade: Quantidade,
    /// O produto.
    pub produto: Id,
    /// Os grupos do produto, do dele até a raiz.
    pub grupos: Vec<Id>,
}

/// O CFOP de entrada do item `n` da devolução, vendido com `cfop_da_venda`: a produção própria
/// (x101/x401) copia o da tabela de devolução; o resto pergunta à operação 210. A decisão vai
/// para a `trilha`.
///
/// # Errors
/// A frase do motor (sem regra, empate), ou a venda sem devolução conhecida.
pub fn cfop_de_entrada(
    cfop_da_venda: &str,
    motor: &MotorDaNota,
    operacao: &Operacao,
    contexto: &Contexto,
    item: &ItemDoContexto,
    n: usize,
    trilha: &mut Trilha,
) -> Result<String, String> {
    let producao_propria = matches!(cfop_da_venda.get(1..), Some("101" | "401"));
    if producao_propria {
        let cfop = cfop_da_devolucao_de_venda(cfop_da_venda).ok_or_else(|| {
            format!("a venda saiu com o CFOP {cfop_da_venda}, sem devolução conhecida")
        })?;
        MotorDaNota::copiado_da_origem(&cfop, n, trilha);
        return Ok(cfop);
    }
    // A venda com CFOP de ST (x403/x404/x405, inclusive o do cadastro do produto sem CST de ST)
    // volta com ST: o CFOP da venda é o que a nota de origem disse.
    if matches!(cfop_da_venda.get(1..), Some("403" | "404" | "405")) && !item.com_st {
        let com_st = ItemDoContexto {
            com_st: true,
            ..item.clone()
        };
        return motor.cfop_do_item(operacao, contexto, &com_st, &[], n, trilha);
    }
    motor.cfop_do_item(operacao, contexto, item, &[], n, trilha)
}

/// Monta a NF-e de entrada da devolução a partir da NF-e de venda — ou o que impede.
///
/// # Errors
/// O que impede: cliente contribuinte, regime normal, CFOP sem regra, item fora da venda, a
/// operação 210 desativada.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)] // um passo por parte da nota
pub fn montar_nfe_de_devolucao_de_venda(
    venda: &Nfe,
    chave_da_venda: &str,
    emissao_da_venda: Data,
    emitente: cardeal_fiscal::Emitente,
    itens: &[ItemQueVoltou],
    motivo: &str,
    serie: u32,
    numero: u64,
    motor: &MotorDaNota,
    trilha: &mut Trilha,
) -> Result<Nfe, Vec<String>> {
    let operacao = motor
        .operacao(chave::DEVOLUCAO_VENDA)
        .map_err(|e| vec![e])?;
    trilha.operacao = Some(operacao.id);
    let contexto =
        crate::cfop::contexto(&emitente, Some(&venda.destinatario), operacao, motor.data);
    let mut problemas = Vec::new();
    if venda.destinatario.indicador_ie == IndicadorIe::Contribuinte {
        problemas.push(
            "o cliente é contribuinte do ICMS: a NF-e de devolução é ele quem emite".to_string(),
        );
    }
    if !emitente.crt.e_simples() {
        problemas.push(
            "a devolução de venda no regime normal ainda não sai em NF-e — a recuperação do ICMS \
             da venda não está no cálculo"
                .to_string(),
        );
    }
    let mut saida = Vec::with_capacity(itens.len());
    for (n, v) in itens.iter().enumerate() {
        let Some(i) = venda.itens.get(v.indice) else {
            problemas.push(format!("o item {} não está na NF-e de venda", v.indice + 1));
            continue;
        };
        let icms = &i.impostos.icms;
        let item = ItemDoContexto {
            produto: v.produto,
            grupos: v.grupos.clone(),
            ncm: i.ncm.clone(),
            origem: icms.origem,
            com_st: cardeal_regras_fiscais::com_st(icms.csosn.as_deref().or(icms.cst.as_deref())),
        };
        let cfop = match cfop_de_entrada(&i.cfop, motor, operacao, &contexto, &item, n + 1, trilha)
        {
            Ok(c) => c,
            Err(e) => {
                problemas.push(format!("{}: {e}", i.descricao));
                continue;
            }
        };
        let parte = |d: Dinheiro| {
            d.fracao(
                v.quantidade.unidades_internas(),
                i.quantidade.unidades_internas().max(1),
                Arredondamento::MeioAcima,
            )
        };
        let outras = || ContribuicaoItem {
            cst: "98".into(),
            base: Some(Dinheiro::ZERO),
            aliquota: Some(Percentual::ZERO),
            valor: Some(Dinheiro::ZERO),
        };
        saida.push(ItemDocumento {
            cfop,
            quantidade: v.quantidade,
            valor_bruto: Dinheiro::de_total(
                v.quantidade,
                i.valor_unitario,
                Arredondamento::MeioAcima,
            ),
            desconto: parte(i.desconto),
            impostos: cardeal_fiscal::ImpostosItem {
                icms: IcmsItem {
                    origem: i.impostos.icms.origem,
                    cst: None,
                    csosn: Some("900".into()),
                    base: None,
                    aliquota: None,
                    valor: None,
                    reducao_base: None,
                },
                pis: outras(),
                cofins: outras(),
                // O IBS/CBS da devolução é o da venda de origem, na parte devolvida: mesma
                // classificação e mesmas alíquotas, recalculado sobre a base proporcional.
                ibs_cbs: i.impostos.ibs_cbs.as_ref().map(|g| {
                    cardeal_fiscal::IbsCbsItem::calcular(
                        &g.cst,
                        &g.cclass_trib,
                        parte(g.base),
                        g.aliquota_ibs_uf,
                        g.aliquota_ibs_mun,
                        g.aliquota_cbs,
                    )
                }),
            },
            ..i.clone()
        });
    }
    if itens.is_empty() {
        problemas.push("a devolução não tem itens".into());
    }
    if !problemas.is_empty() {
        return Err(problemas);
    }
    let informacoes = format!(
        "Devolucao referente a NF-e {} serie {} de {}, chave {}. Motivo: {}. {TEXTO_DO_SIMPLES}",
        venda.numero,
        venda.serie,
        emissao_da_venda.formatar(),
        chave_da_venda,
        motivo.trim()
    );
    Ok(Nfe {
        emitente,
        destinatario: venda.destinatario.clone(),
        itens: saida,
        natureza: operacao.natureza.clone(),
        saida: false,
        finalidade: FinalidadeNfe::Devolucao,
        referencias: vec![chave_da_venda.to_owned()],
        consumidor_final: venda.consumidor_final,
        presencial: false,
        pagamentos: Vec::new(),
        a_prazo: false,
        duplicatas: Vec::new(),
        serie,
        numero,
        informacoes: Some(informacoes),
        devolvidos: Vec::new(),
        transporte: cardeal_fiscal::Transporte::default(),
    })
}

/// Cria (ou, rejeitada, remonta) a NF-e de entrada da devolução de venda e a põe na fila.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EmitirNfeDaDevolucaoDeVenda {
    /// A devolução (concluída).
    pub devolucao: Id,
}

impl Comando for EmitirNfeDaDevolucaoDeVenda {
    type Saida = crate::DocumentoResumo;
    const PERMISSAO: &'static str = "fiscal.emitir";
    const RISCO: Risco = Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<crate::DocumentoResumo> {
        sqlite::emitir(self.devolucao, ctx, uow)
    }
}

/// A NF-e de entrada de uma devolução de venda, se já foi criada.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DocumentoDaDevolucaoDeVenda {
    /// A devolução.
    pub devolucao: Id,
}

impl cardeal_modkit::Consulta for DocumentoDaDevolucaoDeVenda {
    type Saida = Option<crate::DocumentoResumo>;
    const PERMISSAO: &'static str = "fiscal.ver";

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &Ctx,
        c: &rusqlite::Connection,
    ) -> Resultado<Option<crate::DocumentoResumo>> {
        crate::sql_documento::documento_da_origem(
            c,
            ctx.empresa,
            ORIGEM_DEVOLUCAO_VENDA,
            self.devolucao,
        )
    }
}

#[cfg(feature = "sqlite")]
pub(crate) mod sqlite {
    use cardeal_fiscal::Nfe;
    use cardeal_kernel::{CodigoErro, Erro, Id, Resultado};
    use cardeal_modkit::Ctx;
    use cardeal_storage::UnidadeDeTrabalho;

    use super::{montar_nfe_de_devolucao_de_venda, ItemQueVoltou, ORIGEM_DEVOLUCAO_VENDA};
    use crate::documento::{DocumentoResumo, EstadoDocumento};
    use crate::sql_documento as sqld;

    /// A NF-e da devolução com a série/número dados — ou o que impede.
    pub(crate) fn montar(
        ctx: &Ctx,
        uow: &mut UnidadeDeTrabalho,
        devolucao: Id,
        serie: u32,
        numero: u64,
    ) -> Resultado<(Result<Nfe, Vec<String>>, crate::regras::Trilha)> {
        let d = mod_vendas::devolucao_por_id(uow.conexao(), ctx.empresa, devolucao)?;
        if d.estado != mod_vendas::EstadoDevolucao::Concluida {
            return Err(Erro::novo(
                CodigoErro::ESTADO_INVALIDO,
                "A NF-e de devolução sai da devolução concluída",
            ));
        }
        let pedido = mod_vendas::RepositorioVendas::novo(uow)
            .buscar_pedido(d.pedido_origem)?
            .ok_or_else(|| Erro::nao_encontrado("pedido"))?;
        let c = uow.conexao();
        let Some(venda) =
            sqld::documento_da_origem(c, ctx.empresa, crate::nfe_venda::ORIGEM_VENDAS, pedido.id)?
                .filter(|v| v.estado == EstadoDocumento::Autorizada)
        else {
            return Ok((
                Err(vec![
                    "a venda não saiu em NF-e autorizada: sem ela não há NF-e de devolução".into(),
                ]),
                crate::regras::Trilha::default(),
            ));
        };
        let guardada = sqld::documento(c, ctx.empresa, venda.id)?
            .ok_or_else(|| Erro::nao_encontrado("NF-e de venda"))?;
        let Some(nfe) = guardada
            .nota
            .as_deref()
            .and_then(|b| Nfe::de_postcard(b).ok())
        else {
            return Ok((
                Err(vec!["a NF-e de venda guardada não está legível".into()]),
                crate::regras::Trilha::default(),
            ));
        };
        let emissao = crate::fechamento::dia_da_emissao(
            guardada.xml.as_deref(),
            venda.autorizado_em.unwrap_or(venda.criado_em),
            ctx.fuso,
        );
        let ids: Vec<Id> = pedido.itens.iter().map(|p| p.produto).collect();
        let produtos = mod_estoque::produtos_para_nota(c, ctx.organizacao, &ids)?;
        let itens: Vec<ItemQueVoltou> = d
            .itens
            .iter()
            .filter_map(|i| {
                let indice = pedido.itens.iter().position(|p| p.id == i.item_pedido)?;
                let produto = pedido.itens[indice].produto;
                Some(ItemQueVoltou {
                    indice,
                    quantidade: i.quantidade,
                    produto,
                    grupos: produtos
                        .get(&produto)
                        .map(|p| p.grupos.clone())
                        .unwrap_or_default(),
                })
            })
            .collect();
        let emitente = match crate::nfce::sqlite::emitente(c, ctx.empresa)? {
            Ok(e) => e,
            Err(p) => return Ok((Err(p), crate::regras::Trilha::default())),
        };
        let mut problemas = Vec::new();
        if crate::sql::certificado(c, ctx.empresa)?.is_none() {
            problemas.push(
                "o certificado digital A1 não está instalado (Configurações › Fiscal)".to_string(),
            );
        }
        let motor = crate::regras::MotorDaNota::da_sessao(c, ctx)?;
        let mut trilha = crate::regras::Trilha::default();
        let nota = montar_nfe_de_devolucao_de_venda(
            &nfe,
            venda.chave.as_deref().unwrap_or_default(),
            emissao,
            emitente,
            &itens,
            &d.motivo,
            serie,
            numero,
            &motor,
            &mut trilha,
        );
        Ok((
            match nota {
                Ok(n) if problemas.is_empty() => Ok(n),
                Ok(_) => Err(problemas),
                Err(mut p) => {
                    problemas.append(&mut p);
                    Err(problemas)
                }
            },
            trilha,
        ))
    }

    pub(super) fn emitir(
        devolucao: Id,
        ctx: &Ctx,
        uow: &mut UnidadeDeTrabalho,
    ) -> Resultado<DocumentoResumo> {
        let total =
            mod_vendas::devolucao_por_id(uow.conexao(), ctx.empresa, devolucao)?.valor_total;
        crate::devolucao_compra::sqlite::criar_ou_remontar(
            ORIGEM_DEVOLUCAO_VENDA,
            devolucao,
            total,
            ctx,
            uow,
            |ctx, uow, serie, numero| montar(ctx, uow, devolucao, serie, numero),
        )
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn o_cfop_de_entrada_da_devolucao() {
        assert_eq!(cfop_da_devolucao_de_venda("5102").as_deref(), Some("1202"));
        assert_eq!(cfop_da_devolucao_de_venda("6102").as_deref(), Some("2202"));
        assert_eq!(cfop_da_devolucao_de_venda("5405").as_deref(), Some("1411"));
        assert_eq!(cfop_da_devolucao_de_venda("6404").as_deref(), Some("2411"));
        assert_eq!(cfop_da_devolucao_de_venda("5101").as_deref(), Some("1201"));
        assert_eq!(cfop_da_devolucao_de_venda("5933"), None);
        assert_eq!(cfop_da_devolucao_de_venda("1202"), None);
    }

    fn motor() -> MotorDaNota {
        MotorDaNota {
            regras: crate::regras::ConjuntoDeRegras::da_biblioteca(),
            data: Data::de_ymd(2026, 12, 8).unwrap(),
        }
    }

    fn entrada(cfop_da_venda: &str, uf_cliente: &str, com_st: bool) -> (String, Trilha) {
        let m = motor();
        let op = m.operacao(chave::DEVOLUCAO_VENDA).unwrap().clone();
        let contexto = Contexto {
            operacao: op.id,
            data: m.data,
            uf_emitente: "RS".into(),
            regime_emitente: cardeal_regras_fiscais::Regime::Simples,
            uf_destinatario: Some(uf_cliente.into()),
            exterior: false,
            destinatario: cardeal_regras_fiscais::TipoDestinatario::NaoContribuinte,
            regime_destinatario: None,
        };
        let item = ItemDoContexto {
            produto: Id::de_bytes([7; 16]),
            grupos: vec![],
            ncm: "85444200".into(),
            origem: 0,
            com_st,
        };
        let mut trilha = Trilha::default();
        let cfop =
            cfop_de_entrada(cfop_da_venda, &m, &op, &contexto, &item, 1, &mut trilha).unwrap();
        (cfop, trilha)
    }

    #[test]
    fn devolucao_de_producao_propria_copia_a_origem() {
        let (cfop, trilha) = entrada("5101", "RS", false);
        assert_eq!(cfop, "1201");
        assert_eq!(trilha.itens[0].2, crate::regras::MOTIVO_COPIA_DA_ORIGEM);
        assert_eq!(entrada("6401", "SC", true).0, "2410");
    }

    #[test]
    fn revenda_volta_pela_operacao_210() {
        for (venda, uf, st, esperado) in [
            ("5102", "RS", false, "1202"),
            ("6102", "SC", false, "2202"),
            ("6108", "SC", false, "2202"),
            ("5405", "RS", true, "1411"),
            ("6404", "SC", true, "2411"),
        ] {
            let (cfop, trilha) = entrada(venda, uf, st);
            assert_eq!(cfop, esperado, "{venda}");
            assert_eq!(trilha.itens[0].2, crate::regras::MOTIVO_REGRA);
        }
    }

    #[test]
    fn venda_com_cfop_de_st_volta_com_st_mesmo_sem_cst_de_st() {
        // O 5405 do cadastro do produto, sem CST de ST no perfil: a venda foi com ST.
        assert_eq!(entrada("5405", "RS", false).0, "1411");
        assert_eq!(entrada("6404", "SC", false).0, "2411");
    }
}
