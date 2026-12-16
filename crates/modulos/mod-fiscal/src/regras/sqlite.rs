//! O SQL das operações, das regras e da trilha.

use cardeal_kernel::{CodigoErro, Data, Erro, Id, Resultado};
use cardeal_modkit::Ctx;
use cardeal_regras_fiscais::biblioteca::{operacoes_padrao, regras_padrao};
use cardeal_regras_fiscais::{
    com_st, conflita, Condicoes, Destino, EstadoRegra, FonteRegra, Regime, Regra,
    Resultado as ResultadoRegra, TipoDestinatario, Tributo,
};
use cardeal_storage::UnidadeDeTrabalho;
use rusqlite::{params, Connection, OptionalExtension, Row};

use super::{
    conferir_cfop, explicar_decisao, na_lista, AjustarOperacao, ConjuntoDeRegras,
    CopiarRegraDeOutraEmpresa, EncerrarRegra, GravarRegraDeCfop, LinhaDaTrilha, RegraGravada,
    RegraNaLista, SimulacaoCfop, SimularCfop, Trilha,
};

#[allow(clippy::needless_pass_by_value)]
fn falha(e: rusqlite::Error) -> Erro {
    Erro::novo(CodigoErro::FALHA_INTERNA, e.to_string())
}

fn recusa(frase: impl Into<String>) -> Erro {
    Erro::novo(CodigoErro::REGRA_VIOLADA, frase)
}

fn id_de(b: &[u8]) -> rusqlite::Result<Id> {
    <[u8; 16]>::try_from(b).map(Id::de_bytes).map_err(|_| {
        rusqlite::Error::InvalidColumnType(0, "id".into(), rusqlite::types::Type::Blob)
    })
}

fn id_opcional(r: &Row<'_>, i: usize) -> rusqlite::Result<Option<Id>> {
    r.get::<_, Option<Vec<u8>>>(i)?
        .map(|b| id_de(&b))
        .transpose()
}

const fn destino_txt(d: Destino) -> &'static str {
    match d {
        Destino::Interna => "interna",
        Destino::Interestadual => "interestadual",
        Destino::Exterior => "exterior",
    }
}

fn destino_de(t: &str) -> Option<Destino> {
    Some(match t {
        "interna" => Destino::Interna,
        "interestadual" => Destino::Interestadual,
        "exterior" => Destino::Exterior,
        _ => return None,
    })
}

const fn destinatario_txt(d: TipoDestinatario) -> &'static str {
    match d {
        TipoDestinatario::Contribuinte => "contribuinte",
        TipoDestinatario::NaoContribuinte => "nao_contribuinte",
        TipoDestinatario::ConsumidorFinal => "consumidor_final",
    }
}

fn destinatario_de(t: &str) -> Option<TipoDestinatario> {
    Some(match t {
        "contribuinte" => TipoDestinatario::Contribuinte,
        "nao_contribuinte" => TipoDestinatario::NaoContribuinte,
        "consumidor_final" => TipoDestinatario::ConsumidorFinal,
        _ => return None,
    })
}

const fn regime_txt(r: Regime) -> &'static str {
    match r {
        Regime::Simples => "simples",
        Regime::Normal => "normal",
    }
}

fn regime_de(t: &str) -> Option<Regime> {
    Some(match t {
        "simples" => Regime::Simples,
        "normal" => Regime::Normal,
        _ => return None,
    })
}

const fn estado_txt(e: EstadoRegra) -> &'static str {
    match e {
        EstadoRegra::Rascunho => "rascunho",
        EstadoRegra::Aprovada => "aprovada",
        EstadoRegra::Inativa => "inativa",
    }
}

fn estado_de(t: &str) -> EstadoRegra {
    match t {
        "rascunho" => EstadoRegra::Rascunho,
        "aprovada" => EstadoRegra::Aprovada,
        _ => EstadoRegra::Inativa,
    }
}

const COLUNAS: &str = "id, versao, operacao, grupo_produto, produto, ncm_prefixo, origem,
    uf_origem, uf_destino, destino, destinatario, regime_emitente, regime_destinatario, com_st,
    resultado, prioridade, vigencia_inicio, vigencia_fim, estado, substitui, origem_regra,
    criada_por, aprovada_por";

fn regra_da_linha(r: &Row<'_>) -> rusqlite::Result<Regra> {
    let texto = |i: usize| r.get::<_, Option<String>>(i);
    let resultado: Vec<u8> = r.get(14)?;
    let resultado: ResultadoRegra = postcard::from_bytes(&resultado).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(14, rusqlite::types::Type::Blob, Box::new(e))
    })?;
    let criada_por = id_de(&r.get::<_, Vec<u8>>(21)?)?;
    let fonte = if r.get::<_, String>(20)? == "replicada" {
        FonteRegra::Replicada { criada_por }
    } else {
        FonteRegra::Empresa {
            criada_por,
            aprovada_por: id_opcional(r, 22)?,
        }
    };
    Ok(Regra {
        id: r.get(0)?,
        versao: r.get(1)?,
        condicoes: Condicoes {
            operacao: id_opcional(r, 2)?,
            grupo_produto: id_opcional(r, 3)?,
            produto: id_opcional(r, 4)?,
            ncm_prefixo: texto(5)?,
            origem: r.get(6)?,
            uf_origem: texto(7)?,
            uf_destino: texto(8)?,
            destino: texto(9)?.as_deref().and_then(destino_de),
            destinatario: texto(10)?.as_deref().and_then(destinatario_de),
            regime_emitente: texto(11)?.as_deref().and_then(regime_de),
            regime_destinatario: texto(12)?.as_deref().and_then(regime_de),
            com_st: r.get(13)?,
        },
        resultado,
        prioridade: r.get(15)?,
        vigencia: (
            Data::de_dias(r.get(16)?),
            r.get::<_, Option<i32>>(17)?.map(Data::de_dias),
        ),
        estado: estado_de(&r.get::<_, String>(18)?),
        substitui: texto(19)?,
        fonte,
    })
}

/// Todas as regras gravadas da empresa (todas as versões).
pub(crate) fn regras_gravadas(c: &Connection, empresa: Id) -> Resultado<Vec<Regra>> {
    let mut stmt = c
        .prepare_cached(&format!(
            "SELECT {COLUNAS} FROM fiscal_regra WHERE empresa = ?1 ORDER BY id, versao"
        ))
        .map_err(falha)?;
    let linhas = stmt
        .query_map([empresa.em_bytes().as_slice()], regra_da_linha)
        .map_err(falha)?;
    linhas.collect::<rusqlite::Result<Vec<_>>>().map_err(falha)
}

/// O conjunto efetivo: a biblioteca, as operações ajustadas e as regras da empresa.
///
/// # Errors
/// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
pub fn conjunto_da_empresa(c: &Connection, empresa: Id) -> Resultado<ConjuntoDeRegras> {
    let mut operacoes = operacoes_padrao();
    let mut stmt = c
        .prepare_cached("SELECT id, ativa, natureza FROM fiscal_operacao_ajuste WHERE empresa = ?1")
        .map_err(falha)?;
    let ajustes = stmt
        .query_map([empresa.em_bytes().as_slice()], |r| {
            Ok((
                r.get::<_, Vec<u8>>(0)?,
                r.get::<_, bool>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(falha)?;
    for ajuste in ajustes {
        let (id, ativa, natureza) = ajuste.map_err(falha)?;
        let Ok(id) = <[u8; 16]>::try_from(id.as_slice()) else {
            continue;
        };
        if let Some(o) = operacoes.iter_mut().find(|o| o.id == Id::de_bytes(id)) {
            o.ativa = ativa;
            o.natureza = natureza;
        }
    }
    operacoes.sort_by_key(|o| o.codigo);
    let mut regras = regras_padrao();
    regras.extend(regras_gravadas(c, empresa)?);
    Ok(ConjuntoDeRegras { operacoes, regras })
}

fn inserir(c: &Connection, empresa: Id, r: &Regra, ctx: &Ctx) -> Resultado<()> {
    let cond = &r.condicoes;
    let b = |i: Option<Id>| i.map(|i| i.em_bytes().to_vec());
    let (origem_regra, criada_por, aprovada_por) = match &r.fonte {
        FonteRegra::Replicada { criada_por } => ("replicada", *criada_por, None),
        FonteRegra::Empresa {
            criada_por,
            aprovada_por,
        } => ("usuario", *criada_por, *aprovada_por),
        FonteRegra::Biblioteca | FonteRegra::CadastroDoProduto => ("usuario", ctx.usuario, None),
    };
    let resultado = postcard::to_stdvec(&r.resultado)
        .map_err(|e| Erro::novo(CodigoErro::FALHA_INTERNA, e.to_string()))?;
    c.execute(
        &format!(
            "INSERT INTO fiscal_regra (empresa, {COLUNAS}, tributo, criada_em, aprovada_em)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,
                     ?22,?23,?24,?25,?26,?27)"
        ),
        params![
            empresa.em_bytes().as_slice(),
            r.id,
            r.versao,
            b(cond.operacao),
            b(cond.grupo_produto),
            b(cond.produto),
            cond.ncm_prefixo,
            cond.origem,
            cond.uf_origem,
            cond.uf_destino,
            cond.destino.map(destino_txt),
            cond.destinatario.map(destinatario_txt),
            cond.regime_emitente.map(regime_txt),
            cond.regime_destinatario.map(regime_txt),
            cond.com_st,
            resultado,
            r.prioridade,
            r.vigencia.0.em_dias(),
            r.vigencia.1.map(Data::em_dias),
            estado_txt(r.estado),
            r.substitui,
            origem_regra,
            criada_por.em_bytes().as_slice(),
            aprovada_por.map(|a| a.em_bytes().to_vec()),
            r.tributo().codigo(),
            ctx.agora.em_micros(),
            aprovada_por.map(|_| ctx.agora.em_micros()),
        ],
    )
    .map_err(falha)?;
    Ok(())
}

/// A versão mais nova de cada regra.
fn mais_novas(regras: &[Regra]) -> Vec<&Regra> {
    let mut saida: Vec<&Regra> = Vec::new();
    for r in regras {
        match saida.iter_mut().find(|x| x.id == r.id) {
            Some(x) if x.versao < r.versao => *x = r,
            Some(_) => {}
            None => saida.push(r),
        }
    }
    saida
}

fn hoje(ctx: &Ctx) -> Data {
    ctx.agora.data(ctx.fuso)
}

pub(crate) fn gravar(
    cmd: &GravarRegraDeCfop,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<RegraGravada> {
    let c = uow.conexao();
    let conjunto = conjunto_da_empresa(c, ctx.empresa)?;
    let Some(op_id) = cmd.condicoes.operacao else {
        return Err(recusa("Escolha a operação da regra"));
    };
    let Some(operacao) = conjunto.operacao_por_id(op_id) else {
        return Err(recusa("A operação da regra não existe"));
    };
    let cfop = cmd.cfop.trim().to_string();
    conferir_cfop(&cfop, operacao.tipo).map_err(recusa)?;
    gravar_resultado(
        c,
        ctx,
        &conjunto,
        cmd.id.as_deref(),
        NovaRegra {
            condicoes: cmd.condicoes.clone(),
            resultado: ResultadoRegra::Cfop(cfop),
            prioridade: cmd.prioridade,
            vigencia_inicio: cmd.vigencia_inicio,
        },
    )
}

/// Grava a regra de IBS/CBS da empresa (nova, nova versão ou a que substitui a da biblioteca).
/// Vale só para o regime normal; o NCM, se vier, restringe.
pub(crate) fn gravar_ibs_cbs(
    cmd: &super::GravarRegraDeIbsCbs,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<RegraGravada> {
    let c = uow.conexao();
    cmd.ibs_cbs.conferir().map_err(recusa)?;
    for (nome, p) in [
        ("IBS da UF", cmd.ibs_cbs.aliquota_ibs_uf),
        ("IBS do município", cmd.ibs_cbs.aliquota_ibs_mun),
        ("CBS", cmd.ibs_cbs.aliquota_cbs),
    ] {
        if p < cardeal_kernel::Percentual::ZERO || p > cardeal_kernel::Percentual::CEM {
            return Err(recusa(format!("A alíquota do {nome} fica entre 0% e 100%")));
        }
    }
    let ncm = match cmd.ncm_prefixo.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(n) if n.len() <= 8 && n.bytes().all(|b| b.is_ascii_digit()) => Some(n.to_owned()),
        Some(_) => return Err(recusa("O NCM tem até 8 dígitos, só números (ex.: 8544)")),
    };
    let conjunto = conjunto_da_empresa(c, ctx.empresa)?;
    gravar_resultado(
        c,
        ctx,
        &conjunto,
        cmd.id.as_deref(),
        NovaRegra {
            condicoes: Condicoes {
                regime_emitente: Some(cardeal_regras_fiscais::Regime::Normal),
                ncm_prefixo: ncm,
                ..Condicoes::default()
            },
            resultado: ResultadoRegra::IbsCbs(cmd.ibs_cbs.clone()),
            prioridade: 0,
            vigencia_inicio: cmd.vigencia_inicio,
        },
    )
}

/// O que uma regra nova ou editada traz (o resto — identidade, versão, fonte — o gravar decide).
struct NovaRegra {
    condicoes: Condicoes,
    resultado: ResultadoRegra,
    prioridade: i32,
    vigencia_inicio: Data,
}

/// A regra de IBS/CBS que vale hoje para um item sem regra por NCM, e as de todas as vigências
/// (a versão mais nova de cada), da mais recente para a mais antiga.
pub(crate) fn situacao_ibs_cbs(c: &Connection, ctx: &Ctx) -> Resultado<super::SituacaoDoIbsCbs> {
    let conjunto = conjunto_da_empresa(c, ctx.empresa)?;
    let substituidas: Vec<&str> = conjunto
        .regras
        .iter()
        .filter_map(|r| r.substitui.as_deref())
        .collect();
    let mut regras: Vec<RegraNaLista> = mais_novas(&conjunto.regras)
        .into_iter()
        .filter(|r| r.tributo() == Tributo::IbsCbs && !substituidas.contains(&r.id.as_str()))
        .cloned()
        .map(na_lista)
        .collect();
    regras.sort_by_key(|r| std::cmp::Reverse(r.regra.vigencia.0));
    let hoje = hoje(ctx);
    // A mesma precedência da emissão: a da empresa vale por cima da da biblioteca.
    let vigente = regras
        .iter()
        .filter(|r| {
            r.regra.condicoes.ncm_prefixo.is_none()
                && r.regra.estado == EstadoRegra::Aprovada
                && r.regra.vigente_em(hoje)
        })
        .max_by_key(|r| (r.regra.fonte != FonteRegra::Biblioteca, r.regra.vigencia.0))
        .cloned();
    let regime_normal = crate::nfce::sqlite::emitente(c, ctx.empresa)?
        .ok()
        .map(|e| !e.crt.e_simples());
    Ok(super::SituacaoDoIbsCbs {
        regime_normal,
        vigente,
        regras,
    })
}

/// A parte que as duas gravações (CFOP e IBS/CBS) têm em comum: a identidade e a versão, o
/// conflito com as outras regras, o fechamento da versão anterior e a inserção.
fn gravar_resultado(
    c: &Connection,
    ctx: &Ctx,
    conjunto: &ConjuntoDeRegras,
    id: Option<&str>,
    nova: NovaRegra,
) -> Resultado<RegraGravada> {
    let anteriores = mais_novas(&conjunto.regras);
    let (id, versao, substitui, anterior) = match id {
        None => (format!("emp:{}", Id::novo()), 1, None, None),
        Some(id) if id.starts_with("bib:") => {
            if !anteriores.iter().any(|r| r.id == id) {
                return Err(recusa(format!("A regra {id} não existe")));
            }
            (format!("emp:{}", Id::novo()), 1, Some(id.to_string()), None)
        }
        Some(id) => {
            let Some(r) = anteriores.iter().find(|r| r.id == id) else {
                return Err(recusa(format!("A regra {id} não existe")));
            };
            if !matches!(
                r.fonte,
                FonteRegra::Empresa { .. } | FonteRegra::Replicada { .. }
            ) {
                return Err(recusa(format!("A regra {id} não pode ser editada aqui")));
            }
            (id.to_string(), r.versao + 1, r.substitui.clone(), Some(*r))
        }
    };
    let regra = Regra {
        id: id.clone(),
        versao,
        condicoes: nova.condicoes,
        resultado: nova.resultado,
        prioridade: nova.prioridade,
        vigencia: (nova.vigencia_inicio, None),
        estado: EstadoRegra::Aprovada,
        substitui,
        fonte: FonteRegra::Empresa {
            criada_por: ctx.usuario,
            aprovada_por: Some(ctx.usuario),
        },
    };
    if let Some(outra) = conflita(&regra, &conjunto.regras) {
        return Err(recusa(format!(
            "Já existe a regra {outra} com as mesmas condições e a mesma prioridade: mude a prioridade ou edite a outra"
        )));
    }
    if let Some(a) = anterior {
        fechar(c, ctx.empresa, &a.id, a.versao, nova.vigencia_inicio, false)?;
    }
    inserir(c, ctx.empresa, &regra, ctx)?;
    Ok(RegraGravada { id, versao })
}

fn fechar(
    c: &Connection,
    empresa: Id,
    id: &str,
    versao: u32,
    em: Data,
    inativa: bool,
) -> Resultado<()> {
    c.execute(
        "UPDATE fiscal_regra SET vigencia_fim = ?4,
             estado = CASE WHEN ?5 THEN 'inativa' ELSE estado END
         WHERE empresa = ?1 AND id = ?2 AND versao = ?3",
        params![
            empresa.em_bytes().as_slice(),
            id,
            versao,
            em.em_dias(),
            inativa
        ],
    )
    .map_err(falha)?;
    Ok(())
}

pub(crate) fn encerrar(
    cmd: &EncerrarRegra,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<()> {
    let c = uow.conexao();
    if cmd.id.starts_with("cad:") {
        return Err(recusa(
            "Este CFOP vem do cadastro do produto: remova-o lá (Estoque › produto › Fiscal)",
        ));
    }
    let conjunto = conjunto_da_empresa(c, ctx.empresa)?;
    let novas = mais_novas(&conjunto.regras);
    let Some(r) = novas.iter().find(|r| r.id == cmd.id) else {
        return Err(recusa(format!("A regra {} não existe", cmd.id)));
    };
    if matches!(r.fonte, FonteRegra::Biblioteca) {
        // A da biblioteca não muda: ganha uma substituta já encerrada.
        let mut substituta = (*r).clone();
        substituta.id = format!("emp:{}", Id::novo());
        substituta.versao = 1;
        substituta.substitui = Some(r.id.clone());
        substituta.estado = EstadoRegra::Inativa;
        // Inativa a partir de `em`: até lá a da biblioteca segue valendo.
        substituta.vigencia = (cmd.em, None);
        substituta.fonte = FonteRegra::Empresa {
            criada_por: ctx.usuario,
            aprovada_por: Some(ctx.usuario),
        };
        return inserir(c, ctx.empresa, &substituta, ctx);
    }
    fechar(c, ctx.empresa, &r.id, r.versao, cmd.em, cmd.em <= hoje(ctx))
}

pub(crate) fn ajustar_operacao(
    cmd: &AjustarOperacao,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<()> {
    let c = uow.conexao();
    let conjunto = conjunto_da_empresa(c, ctx.empresa)?;
    let Some(op) = conjunto.operacao_por_id(cmd.id) else {
        return Err(recusa("A operação não existe"));
    };
    let natureza = cmd.natureza.trim();
    if natureza.is_empty() || natureza.chars().count() > 60 {
        return Err(recusa("A natureza da operação tem de 1 a 60 caracteres"));
    }
    c.execute(
        "INSERT INTO fiscal_operacao_ajuste (empresa, id, ativa, natureza) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(empresa, id) DO UPDATE SET ativa = excluded.ativa,
                                                natureza = excluded.natureza",
        params![
            ctx.empresa.em_bytes().as_slice(),
            op.id.em_bytes().as_slice(),
            cmd.ativa,
            natureza
        ],
    )
    .map_err(falha)?;
    Ok(())
}

pub(crate) fn copiar(
    cmd: &CopiarRegraDeOutraEmpresa,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<RegraGravada> {
    let c = uow.conexao();
    if cmd.empresa == ctx.empresa {
        return Err(recusa("A regra já é desta empresa"));
    }
    let existe: Option<i64> = c
        .query_row(
            "SELECT 1 FROM nucleo_empresa WHERE id = ?1",
            [cmd.empresa.em_bytes().as_slice()],
            |r| r.get(0),
        )
        .optional()
        .map_err(falha)?;
    if existe.is_none() {
        return Err(recusa("A empresa de origem não existe nesta base"));
    }
    let delas = regras_gravadas(c, cmd.empresa)?;
    let Some(origem) = mais_novas(&delas)
        .into_iter()
        .find(|r| r.id == cmd.regra)
        .cloned()
    else {
        return Err(recusa(format!(
            "A regra {} não existe na outra empresa",
            cmd.regra
        )));
    };
    let conjunto = conjunto_da_empresa(c, ctx.empresa)?;
    let copia = Regra {
        id: format!("emp:{}", Id::novo()),
        versao: 1,
        estado: EstadoRegra::Aprovada,
        vigencia: (origem.vigencia.0.max(hoje(ctx)), None),
        fonte: FonteRegra::Replicada {
            criada_por: ctx.usuario,
        },
        ..origem
    };
    if let Some(outra) = conflita(&copia, &conjunto.regras) {
        return Err(recusa(format!(
            "Esta empresa já tem a regra {outra} com as mesmas condições e a mesma prioridade"
        )));
    }
    inserir(c, ctx.empresa, &copia, ctx)?;
    Ok(RegraGravada {
        id: copia.id,
        versao: 1,
    })
}

pub(crate) fn regras_da_operacao(
    c: &Connection,
    empresa: Id,
    operacao: Id,
) -> Resultado<Vec<RegraNaLista>> {
    let conjunto = conjunto_da_empresa(c, empresa)?;
    let substituidas: Vec<&str> = conjunto
        .regras
        .iter()
        .filter_map(|r| r.substitui.as_deref())
        .collect();
    let mut lista: Vec<RegraNaLista> = mais_novas(&conjunto.regras)
        .into_iter()
        .filter(|r| {
            r.condicoes.operacao == Some(operacao) && !substituidas.contains(&r.id.as_str())
        })
        .cloned()
        .map(na_lista)
        .collect();
    lista.sort_by(|a, b| {
        (a.regra.estado != EstadoRegra::Aprovada, &a.descricao)
            .cmp(&(b.regra.estado != EstadoRegra::Aprovada, &b.descricao))
    });
    Ok(lista)
}

pub(crate) fn simular(cmd: &SimularCfop, ctx: &Ctx, c: &Connection) -> Resultado<SimulacaoCfop> {
    let falta = |explicacao: String| SimulacaoCfop {
        cfop: None,
        explicacao,
    };
    let conjunto = conjunto_da_empresa(c, ctx.empresa)?;
    let Some(operacao) = conjunto.operacao_por_id(cmd.operacao) else {
        return Ok(falta("A operação não existe".into()));
    };
    let emitente = match crate::nfce::sqlite::emitente(c, ctx.empresa)? {
        Ok(e) => e,
        Err(p) => return Ok(falta(p.join("; "))),
    };
    let destinatario = match cmd.pessoa {
        None => None,
        Some(p) => match crate::nfe_venda::sqlite::destinatario(c, ctx.organizacao, p)? {
            Ok(d) => Some(d),
            Err(p) => return Ok(falta(p.join("; "))),
        },
    };
    let produtos = mod_estoque::produtos_para_nota(c, ctx.organizacao, &[cmd.produto])?;
    let Some(p) = produtos.get(&cmd.produto) else {
        return Ok(falta("O produto não existe".into()));
    };
    let ctx_regra = crate::cfop::contexto(&emitente, destinatario.as_ref(), operacao, hoje(ctx));
    let item = crate::cfop::item_do_contexto(p, &p.ncm, com_st(p.fiscal.cst_icms.as_deref()));
    Ok(
        match conjunto.cfop(
            operacao,
            &ctx_regra,
            &item,
            &crate::cfop::regras_do_cadastro(p, operacao),
        ) {
            Ok(d) => SimulacaoCfop {
                cfop: Some(d.resultado.valor().to_string()),
                explicacao: explicar_decisao(&d, super::MOTIVO_REGRA),
            },
            Err(frase) => falta(frase),
        },
    )
}

/// Grava a trilha do documento (substitui a anterior: a nota remontada ganha a trilha nova).
///
/// # Errors
/// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
pub fn gravar_trilha(c: &Connection, documento: Id, trilha: &Trilha) -> Resultado<()> {
    c.execute(
        "DELETE FROM fiscal_documento_trilha WHERE documento = ?1",
        [documento.em_bytes().as_slice()],
    )
    .map_err(falha)?;
    c.execute(
        "UPDATE fiscal_documento SET operacao = ?2 WHERE id = ?1",
        params![
            documento.em_bytes().as_slice(),
            trilha.operacao.map(|o| o.em_bytes().to_vec())
        ],
    )
    .map_err(falha)?;
    let mut stmt = c
        .prepare_cached(
            "INSERT INTO fiscal_documento_trilha
               (documento, item, tributo, regra, versao, valor, motivo, fonte)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        )
        .map_err(falha)?;
    for (item, d, motivo) in &trilha.itens {
        stmt.execute(params![
            documento.em_bytes().as_slice(),
            item,
            d.resultado.tributo().codigo(),
            d.regra,
            d.versao,
            d.resultado.valor(),
            motivo,
            d.fonte.nome(),
        ])
        .map_err(falha)?;
    }
    Ok(())
}

pub(crate) fn trilha(c: &Connection, empresa: Id, documento: Id) -> Resultado<Vec<LinhaDaTrilha>> {
    let mut stmt = c
        .prepare_cached(
            "SELECT t.item, t.tributo, t.regra, t.versao, t.valor, t.motivo, t.fonte
             FROM fiscal_documento_trilha t
             JOIN fiscal_documento d ON d.id = t.documento AND d.empresa = ?2
             WHERE t.documento = ?1 ORDER BY t.item, t.tributo",
        )
        .map_err(falha)?;
    let linhas = stmt
        .query_map(
            params![
                documento.em_bytes().as_slice(),
                empresa.em_bytes().as_slice()
            ],
            |r| {
                Ok((
                    r.get::<_, u32>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, u32>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                    r.get::<_, String>(6)?,
                ))
            },
        )
        .map_err(falha)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(falha)?;
    // Uma linha por item (CFOP); o IBS/CBS do item, quando houve, vai junto.
    let mut saida: Vec<LinhaDaTrilha> = Vec::new();
    for (item, tributo, regra, versao, valor, motivo, fonte) in linhas {
        match tributo.as_str() {
            "cfop" => {
                let explicacao = if motivo == super::MOTIVO_COPIA_DA_ORIGEM {
                    format!("CFOP {valor} copiado da nota de origem")
                } else {
                    format!("CFOP {valor} pela regra {regra} (versão {versao}) — {fonte}")
                };
                saida.push(LinhaDaTrilha {
                    item,
                    cfop: valor,
                    explicacao,
                    ibs_cbs: None,
                });
            }
            "ibs_cbs" => {
                if let Some(l) = saida.iter_mut().find(|l| l.item == item) {
                    l.ibs_cbs = Some(format!(
                        "IBS/CBS: {valor} pela regra {regra} (versão {versao}) — {fonte}"
                    ));
                }
            }
            _ => {}
        }
    }
    Ok(saida)
}

pub(crate) fn operacao_do_documento(
    c: &Connection,
    empresa: Id,
    documento: Id,
) -> Resultado<Option<super::OperacaoNoDocumento>> {
    use rusqlite::OptionalExtension;
    let op: Option<Vec<u8>> = c
        .query_row(
            "SELECT operacao FROM fiscal_documento WHERE id = ?1 AND empresa = ?2",
            params![
                documento.em_bytes().as_slice(),
                empresa.em_bytes().as_slice()
            ],
            |r| r.get(0),
        )
        .optional()
        .map_err(falha)?
        .flatten();
    let Some(op) = op.and_then(|b| <[u8; 16]>::try_from(b.as_slice()).ok()) else {
        return Ok(None);
    };
    let conjunto = conjunto_da_empresa(c, empresa)?;
    Ok(conjunto
        .operacao_por_id(Id::de_bytes(op))
        .map(|o| super::OperacaoNoDocumento {
            codigo: o.codigo,
            nome: o.nome.clone(),
        }))
}

/// Copia a trilha de um documento para outro (a substituta da NFC-e é a mesma nota).
///
/// # Errors
/// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
pub fn copiar_trilha(c: &Connection, de: Id, para: Id) -> Resultado<()> {
    c.execute(
        "INSERT INTO fiscal_documento_trilha
           (documento, item, tributo, regra, versao, valor, motivo, fonte)
         SELECT ?2, item, tributo, regra, versao, valor, motivo, fonte
         FROM fiscal_documento_trilha WHERE documento = ?1",
        params![de.em_bytes().as_slice(), para.em_bytes().as_slice()],
    )
    .map_err(falha)?;
    c.execute(
        "UPDATE fiscal_documento SET operacao = (SELECT operacao FROM fiscal_documento WHERE id = ?1)
         WHERE id = ?2",
        params![de.em_bytes().as_slice(), para.em_bytes().as_slice()],
    )
    .map_err(falha)?;
    Ok(())
}
