//! **Operações e regras fiscais da empresa** (ADR-0023). A biblioteca padrão vem de
//! `cardeal-regras-fiscais`, no código; aqui fica o que é da empresa: as regras que ela grava
//! (novas, versões, as que substituem uma da biblioteca, as encerradas), os ajustes das
//! operações e a trilha de decisão de cada nota.
//!
//! [`ConjuntoDeRegras`] é o conjunto efetivo de uma empresa, que os montadores das notas
//! recebem pronto (eles continuam puros).

use cardeal_kernel::{Data, Id};
use cardeal_modkit::{Comando, Consulta, Risco};
use cardeal_regras_fiscais::{
    biblioteca, descrever, resolver, Condicoes, Contexto, Decisao, IbsCbs, ItemDoContexto,
    Operacao, Regra, TipoOperacao, Tributo,
};
use serde::{Deserialize, Serialize};

/// O conjunto efetivo de uma empresa: a biblioteca, com o que a empresa mudou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConjuntoDeRegras {
    /// As operações (ativas e inativas), pelo código.
    pub operacoes: Vec<Operacao>,
    /// As regras (todas as versões; a resolução escolhe pela vigência e pelo estado).
    pub regras: Vec<Regra>,
}

impl ConjuntoDeRegras {
    /// Só a biblioteca (a empresa que não mudou nada).
    #[must_use]
    pub fn da_biblioteca() -> Self {
        Self {
            operacoes: biblioteca::operacoes_padrao(),
            regras: biblioteca::regras_padrao(),
        }
    }

    /// A operação da biblioteca com a `chave`, ativa.
    ///
    /// # Errors
    /// A frase, se não existe ou está desativada.
    pub fn operacao(&self, chave: &str) -> Result<&Operacao, String> {
        let op = self
            .operacoes
            .iter()
            .find(|o| o.chave.as_deref() == Some(chave))
            .ok_or_else(|| format!("A operação fiscal \"{chave}\" não existe"))?;
        if op.ativa {
            Ok(op)
        } else {
            Err(format!(
                "A operação {} — {} está desativada: ative em Configurações › Fiscal › Operações e regras",
                op.codigo, op.nome
            ))
        }
    }

    /// A operação pelo id.
    #[must_use]
    pub fn operacao_por_id(&self, id: Id) -> Option<&Operacao> {
        self.operacoes.iter().find(|o| o.id == id)
    }

    /// O CFOP do item, com `extras` (as regras do cadastro do produto) somadas às da empresa.
    ///
    /// # Errors
    /// A frase do que falta (sem regra ou empate).
    pub fn cfop(
        &self,
        operacao: &Operacao,
        ctx: &Contexto,
        item: &ItemDoContexto,
        extras: &[Regra],
    ) -> Result<Decisao, String> {
        let resultado = if extras.is_empty() {
            resolver(&self.regras, Tributo::Cfop, ctx, item, &operacao.nome)
        } else {
            let mut todas = self.regras.clone();
            todas.extend_from_slice(extras);
            resolver(&todas, Tributo::Cfop, ctx, item, &operacao.nome)
        };
        resultado.map_err(|f| f.to_string())
    }
}

/// O que o montador de uma nota precisa para pedir a tributação: o conjunto da empresa e a
/// data da nota (a vigência das regras).
#[derive(Debug, Clone)]
pub struct MotorDaNota {
    /// As operações e as regras da empresa.
    pub regras: ConjuntoDeRegras,
    /// A data da nota.
    pub data: Data,
}

impl MotorDaNota {
    /// A operação pela chave da biblioteca (ativa), ou a frase do que impede.
    ///
    /// # Errors
    /// A operação não existe ou está desativada.
    pub fn operacao(&self, chave: &str) -> Result<&Operacao, String> {
        self.regras.operacao(chave)
    }

    /// Pede ao motor o CFOP do item `n` (1, 2…) e anota a decisão na trilha.
    ///
    /// # Errors
    /// A frase do motor: sem regra, ou regras empatadas.
    pub fn cfop_do_item(
        &self,
        operacao: &Operacao,
        contexto: &Contexto,
        item: &ItemDoContexto,
        extras: &[Regra],
        n: usize,
        trilha: &mut Trilha,
    ) -> Result<String, String> {
        let d = self.regras.cfop(operacao, contexto, item, extras)?;
        let cfop = d.resultado.valor().to_string();
        trilha
            .itens
            .push((u32::try_from(n).unwrap_or(u32::MAX), d, MOTIVO_REGRA));
        Ok(cfop)
    }

    /// O grupo IBS/CBS do item (Reforma Tributária), pela regra vigente na data da nota, com a
    /// decisão anotada na trilha. `liquido` é o valor do item (bruto − desconto) e `impostos` o
    /// que a nota já destaca dele: a base é o líquido sem o ICMS, o PIS e a COFINS e, de 2027
    /// em diante, sem o próprio IBS e a própria CBS, que estão dentro do preço.
    ///
    /// `Ok(None)` — a nota sai **sem** o grupo — quando o emitente é do Simples (o grupo ainda
    /// não é exigido dele) ou quando não há regra vigente (a biblioteca traz 2026 e 2027). A obrigatoriedade de rejeição ainda não tem data na
    /// NT 2025.002; ver ADR-0024.
    ///
    /// # Errors
    /// Regras empatadas ou uma regra mal formada (CST ou `cClassTrib` fora do tamanho).
    #[allow(clippy::too_many_arguments)] // a operação, o contexto e o item, e o que a nota já tem
    pub fn ibs_cbs_do_item(
        &self,
        operacao: &Operacao,
        contexto: &Contexto,
        item: &ItemDoContexto,
        liquido: cardeal_kernel::Dinheiro,
        impostos: &cardeal_fiscal::ImpostosItem,
        n: usize,
        trilha: &mut Trilha,
    ) -> Result<Option<cardeal_fiscal::IbsCbsItem>, String> {
        if contexto.regime_emitente != cardeal_regras_fiscais::Regime::Normal {
            return Ok(None);
        }
        let d = match resolver(
            &self.regras.regras,
            Tributo::IbsCbs,
            contexto,
            item,
            &operacao.nome,
        ) {
            Ok(d) => d,
            Err(cardeal_regras_fiscais::Falta::SemRegra { .. }) => return Ok(None),
            Err(f) => return Err(f.to_string()),
        };
        let cardeal_regras_fiscais::Resultado::IbsCbs(g) = &d.resultado else {
            return Ok(None);
        };
        g.conferir()?;
        let abatido =
            |v: Option<cardeal_kernel::Dinheiro>| v.unwrap_or(cardeal_kernel::Dinheiro::ZERO);
        let mut base = (liquido
            - abatido(impostos.icms.valor)
            - abatido(impostos.pis.valor)
            - abatido(impostos.cofins.valor))
        .max(cardeal_kernel::Dinheiro::ZERO);
        if self.data >= crate::tributacao::inicio_da_cbs() {
            base = sem_o_proprio_ibs_cbs(base, g);
        }
        let calculado = cardeal_fiscal::IbsCbsItem::calcular(
            &g.cst,
            &g.cclass_trib,
            base,
            g.aliquota_ibs_uf,
            g.aliquota_ibs_mun,
            g.aliquota_cbs,
        );
        trilha
            .itens
            .push((u32::try_from(n).unwrap_or(u32::MAX), d, MOTIVO_REGRA));
        Ok(Some(calculado))
    }

    /// Anota na trilha um CFOP copiado da nota de origem (devolução de produção própria).
    pub fn copiado_da_origem(cfop: &str, n: usize, trilha: &mut Trilha) {
        trilha.itens.push((
            u32::try_from(n).unwrap_or(u32::MAX),
            Decisao {
                regra: "origem".into(),
                versao: 1,
                resultado: cardeal_regras_fiscais::Resultado::Cfop(cfop.into()),
                fonte: cardeal_regras_fiscais::FonteRegra::Biblioteca,
            },
            MOTIVO_COPIA_DA_ORIGEM,
        ));
    }
}

/// De 2027 em diante o IBS e a CBS estão dentro do preço (o `vProd` os contém, NT 2025.002) e
/// ficam fora da própria base (LC 214, art. 12, § 2º, I): `base = valor ÷ (1 + alíquotas)`.
fn sem_o_proprio_ibs_cbs(valor: cardeal_kernel::Dinheiro, g: &IbsCbs) -> cardeal_kernel::Dinheiro {
    let cem = i128::from(cardeal_kernel::Percentual::CEM.unidades_internas());
    let soma = [g.aliquota_ibs_uf, g.aliquota_ibs_mun, g.aliquota_cbs]
        .iter()
        .map(|p| i128::from(p.unidades_internas()))
        .sum::<i128>();
    let divisor = cem + soma;
    let centavos = (i128::from(valor.em_centavos()) * cem + divisor / 2) / divisor;
    cardeal_kernel::Dinheiro::centavos(i64::try_from(centavos).unwrap_or(i64::MAX))
}

#[cfg(feature = "sqlite")]
impl MotorDaNota {
    /// O motor da empresa da sessão, na data de hoje.
    ///
    /// # Errors
    /// Falha do SQLite.
    pub fn da_sessao(
        c: &rusqlite::Connection,
        ctx: &cardeal_modkit::Ctx,
    ) -> cardeal_kernel::Resultado<Self> {
        Ok(Self {
            regras: sqlite::conjunto_da_empresa(c, ctx.empresa)?,
            data: ctx.agora.data(ctx.fuso),
        })
    }
}

/// O primeiro dígito do CFOP combina com o tipo da operação.
///
/// # Errors
/// A frase.
pub fn conferir_cfop(cfop: &str, tipo: TipoOperacao) -> Result<(), String> {
    if cfop.len() != 4 || !cfop.chars().all(|c| c.is_ascii_digit()) {
        return Err("O CFOP tem 4 dígitos".into());
    }
    let ok = match tipo {
        TipoOperacao::Saida => matches!(&cfop[..1], "5" | "6" | "7"),
        TipoOperacao::Entrada => matches!(&cfop[..1], "1" | "2" | "3"),
        TipoOperacao::Interna => false,
    };
    if ok {
        Ok(())
    } else {
        Err(match tipo {
            TipoOperacao::Saida => {
                format!("O CFOP {cfop} é de entrada; numa saída ele começa com 5, 6 ou 7")
            }
            TipoOperacao::Entrada => {
                format!("O CFOP {cfop} é de saída; numa entrada ele começa com 1, 2 ou 3")
            }
            TipoOperacao::Interna => "Operação interna não emite nota: não tem CFOP".into(),
        })
    }
}

/// Grava uma regra de CFOP. `id`: `None` = nova; o id de uma regra da empresa = nova versão
/// dela; o id de uma regra da biblioteca = uma regra da empresa que a substitui.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GravarRegraDeCfop {
    /// A regra que muda (ou `None`).
    pub id: Option<String>,
    /// Quando vale (a operação é obrigatória).
    pub condicoes: Condicoes,
    /// O CFOP.
    pub cfop: String,
    /// Desempate.
    pub prioridade: i32,
    /// A partir de quando.
    pub vigencia_inicio: Data,
}

/// Grava a regra de IBS/CBS da empresa — só do regime normal; o NCM, se vier, restringe. `id`:
/// `None` = nova; o id de uma regra da empresa = nova versão dela; o id de uma regra da
/// biblioteca = uma regra da empresa que a substitui. A de 2027 em diante é por aqui: a
/// biblioteca só traz a de 2026.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GravarRegraDeIbsCbs {
    /// A regra que muda (ou `None`).
    pub id: Option<String>,
    /// O começo do NCM, se a regra vale só para ele ("8544"); `None`: todos.
    pub ncm_prefixo: Option<String>,
    /// A classificação e as alíquotas.
    pub ibs_cbs: IbsCbs,
    /// A partir de quando.
    pub vigencia_inicio: Data,
}

/// As regras de IBS/CBS da empresa e a que vale hoje (Configurações › Fiscal › IBS e CBS).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SituacaoIbsCbs;

/// O que a tela de IBS/CBS mostra.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SituacaoDoIbsCbs {
    /// A empresa é do regime normal (`None`: o cadastro fiscal ainda não permite saber). No
    /// Simples a nota sai sem o grupo, e as regras abaixo não se aplicam.
    pub regime_normal: Option<bool>,
    /// A regra geral (sem NCM) que vale hoje; `None` = as notas saem sem o grupo.
    pub vigente: Option<RegraNaLista>,
    /// Todas, da vigência mais recente para a mais antiga.
    pub regras: Vec<RegraNaLista>,
}

/// A regra gravada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegraGravada {
    /// O id.
    pub id: String,
    /// A versão.
    pub versao: u32,
}

/// Encerra uma regra a partir de `em` (a da biblioteca ganha uma substituta inativa).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncerrarRegra {
    /// A regra.
    pub id: String,
    /// A partir de quando deixa de valer.
    pub em: Data,
}

/// Ativa/desativa uma operação e troca a natureza impressa na nota.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AjustarOperacao {
    /// A operação.
    pub id: Id,
    /// Ativa.
    pub ativa: bool,
    /// A natureza da operação (`natOp`).
    pub natureza: String,
}

/// Copia para esta empresa uma regra de outra empresa da mesma base (grupo de CNPJs). Roda na
/// empresa de destino: quem copia precisa poder editar as regras dela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CopiarRegraDeOutraEmpresa {
    /// A empresa de onde vem.
    pub empresa: Id,
    /// A regra (a versão mais nova).
    pub regra: String,
}

/// As operações da empresa.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct OperacoesFiscais;

/// Uma regra na lista, com as condições em português.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegraNaLista {
    /// A regra (a versão mais nova).
    pub regra: Regra,
    /// "interestadual, com ST, para contribuinte".
    pub descricao: String,
}

/// As regras (vigentes e encerradas, a versão mais nova de cada) de uma operação.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RegrasDaOperacao {
    /// A operação.
    pub operacao: Id,
}

/// As regras de CFOP de outra empresa da base, para copiar.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RegrasDeOutraEmpresa {
    /// A empresa.
    pub empresa: Id,
}

/// "Que CFOP sai?" para uma operação, um produto e um destinatário.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimularCfop {
    /// A operação.
    pub operacao: Id,
    /// O produto.
    pub produto: Id,
    /// O cliente ou fornecedor (`None`: consumidor final na UF da empresa).
    pub pessoa: Option<Id>,
}

/// O resultado da simulação.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SimulacaoCfop {
    /// O CFOP, se há regra.
    pub cfop: Option<String>,
    /// Por quê (a regra e de onde veio), ou o que falta.
    pub explicacao: String,
}

/// A trilha de um documento: de onde veio o CFOP de cada item.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct TrilhaDoDocumento {
    /// O documento.
    pub documento: Id,
}

/// Uma linha da trilha.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinhaDaTrilha {
    /// O item (1, 2…).
    pub item: u32,
    /// O CFOP.
    pub cfop: String,
    /// "CFOP 6202 pela regra `bib:devolucao_compra:inter` (versão 1) — Biblioteca padrão do Lunno".
    pub explicacao: String,
    /// O IBS/CBS do item, quando a nota o destacou: "IBS/CBS: CST 000 · cClassTrib 000001 · … pela
    /// regra `bib:ibs_cbs:2026` (versão 1) — Biblioteca padrão do Lunno".
    pub ibs_cbs: Option<String>,
}

/// A operação fiscal com que um documento foi montado (`None` nos documentos de antes do motor).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct OperacaoDoDocumento {
    /// O documento.
    pub documento: Id,
}

/// A operação de um documento, para a tela: "120 — Devolução de compra".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OperacaoNoDocumento {
    /// O código (120).
    pub codigo: u32,
    /// O nome ("Devolução de compra").
    pub nome: String,
}

impl OperacaoNoDocumento {
    /// "120 — Devolução de compra".
    #[must_use]
    pub fn rotulo(&self) -> String {
        format!("{} — {}", self.codigo, self.nome)
    }
}

/// A explicação de uma decisão, para a pessoa.
#[must_use]
pub fn explicar_decisao(d: &Decisao, motivo: &str) -> String {
    if motivo == MOTIVO_COPIA_DA_ORIGEM {
        return format!("CFOP {} copiado da nota de origem", d.resultado.valor());
    }
    format!(
        "CFOP {} pela regra {} (versão {}) — {}",
        d.resultado.valor(),
        d.regra,
        d.versao,
        d.fonte.nome()
    )
}

/// O motivo da trilha quando o CFOP veio da regra.
pub const MOTIVO_REGRA: &str = "regra";
/// O motivo da trilha quando o CFOP foi copiado da nota de origem (devolução de venda de
/// produção própria).
pub const MOTIVO_COPIA_DA_ORIGEM: &str = "copiado da nota de origem";

/// A trilha que o montador vai juntando: a operação da nota e, por item, (nº do item,
/// decisão, motivo). Quem grava o documento grava a trilha junto.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trilha {
    /// A operação da nota.
    pub operacao: Option<Id>,
    /// As decisões, item a item.
    pub itens: Vec<(u32, Decisao, &'static str)>,
}

/// A descrição de uma regra na lista.
#[must_use]
pub fn na_lista(regra: Regra) -> RegraNaLista {
    RegraNaLista {
        descricao: descrever(&regra.condicoes),
        regra,
    }
}

const PERM_VER: &str = "fiscal.regras.ver";
const PERM_EDITAR: &str = "fiscal.regras.editar";

impl Comando for GravarRegraDeCfop {
    type Saida = RegraGravada;
    const PERMISSAO: &'static str = PERM_EDITAR;
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        uow: &mut cardeal_storage::UnidadeDeTrabalho,
    ) -> cardeal_kernel::Resultado<RegraGravada> {
        sqlite::gravar(&self, ctx, uow)
    }
}

impl Comando for GravarRegraDeIbsCbs {
    type Saida = RegraGravada;
    const PERMISSAO: &'static str = PERM_EDITAR;
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        uow: &mut cardeal_storage::UnidadeDeTrabalho,
    ) -> cardeal_kernel::Resultado<RegraGravada> {
        sqlite::gravar_ibs_cbs(&self, ctx, uow)
    }
}

impl Consulta for SituacaoIbsCbs {
    type Saida = SituacaoDoIbsCbs;
    const PERMISSAO: &'static str = PERM_VER;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        c: &rusqlite::Connection,
    ) -> cardeal_kernel::Resultado<SituacaoDoIbsCbs> {
        sqlite::situacao_ibs_cbs(c, ctx)
    }
}

impl Comando for EncerrarRegra {
    type Saida = ();
    const PERMISSAO: &'static str = PERM_EDITAR;
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        uow: &mut cardeal_storage::UnidadeDeTrabalho,
    ) -> cardeal_kernel::Resultado<()> {
        sqlite::encerrar(&self, ctx, uow)
    }
}

impl Comando for AjustarOperacao {
    type Saida = ();
    const PERMISSAO: &'static str = PERM_EDITAR;
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        uow: &mut cardeal_storage::UnidadeDeTrabalho,
    ) -> cardeal_kernel::Resultado<()> {
        sqlite::ajustar_operacao(&self, ctx, uow)
    }
}

impl Comando for CopiarRegraDeOutraEmpresa {
    type Saida = RegraGravada;
    const PERMISSAO: &'static str = PERM_EDITAR;
    const RISCO: Risco = Risco::Alto;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        uow: &mut cardeal_storage::UnidadeDeTrabalho,
    ) -> cardeal_kernel::Resultado<RegraGravada> {
        sqlite::copiar(&self, ctx, uow)
    }
}

impl Consulta for OperacoesFiscais {
    type Saida = Vec<Operacao>;
    const PERMISSAO: &'static str = PERM_VER;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        c: &rusqlite::Connection,
    ) -> cardeal_kernel::Resultado<Vec<Operacao>> {
        Ok(sqlite::conjunto_da_empresa(c, ctx.empresa)?.operacoes)
    }
}

impl Consulta for RegrasDaOperacao {
    type Saida = Vec<RegraNaLista>;
    const PERMISSAO: &'static str = PERM_VER;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        c: &rusqlite::Connection,
    ) -> cardeal_kernel::Resultado<Vec<RegraNaLista>> {
        sqlite::regras_da_operacao(c, ctx.empresa, self.operacao)
    }
}

impl Consulta for RegrasDeOutraEmpresa {
    type Saida = Vec<RegraNaLista>;
    const PERMISSAO: &'static str = PERM_VER;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        _ctx: &cardeal_modkit::Ctx,
        c: &rusqlite::Connection,
    ) -> cardeal_kernel::Resultado<Vec<RegraNaLista>> {
        Ok(sqlite::regras_gravadas(c, self.empresa)?
            .into_iter()
            .map(na_lista)
            .collect())
    }
}

impl Consulta for SimularCfop {
    type Saida = SimulacaoCfop;
    const PERMISSAO: &'static str = PERM_VER;

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        c: &rusqlite::Connection,
    ) -> cardeal_kernel::Resultado<SimulacaoCfop> {
        sqlite::simular(&self, ctx, c)
    }
}

impl Consulta for TrilhaDoDocumento {
    type Saida = Vec<LinhaDaTrilha>;
    const PERMISSAO: &'static str = "fiscal.ver";

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        c: &rusqlite::Connection,
    ) -> cardeal_kernel::Resultado<Vec<LinhaDaTrilha>> {
        sqlite::trilha(c, ctx.empresa, self.documento)
    }
}

impl Consulta for OperacaoDoDocumento {
    type Saida = Option<OperacaoNoDocumento>;
    const PERMISSAO: &'static str = "fiscal.ver";

    #[cfg(feature = "sqlite")]
    fn executar(
        self,
        ctx: &cardeal_modkit::Ctx,
        c: &rusqlite::Connection,
    ) -> cardeal_kernel::Resultado<Option<OperacaoNoDocumento>> {
        sqlite::operacao_do_documento(c, ctx.empresa, self.documento)
    }
}

#[cfg(feature = "sqlite")]
pub(crate) mod sqlite;

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cfop_coerente_com_o_tipo() {
        assert!(conferir_cfop("5102", TipoOperacao::Saida).is_ok());
        assert!(conferir_cfop("6202", TipoOperacao::Saida).is_ok());
        assert!(conferir_cfop("1202", TipoOperacao::Entrada).is_ok());
        assert!(conferir_cfop("1102", TipoOperacao::Saida)
            .unwrap_err()
            .contains("é de entrada"));
        assert!(conferir_cfop("5102", TipoOperacao::Entrada)
            .unwrap_err()
            .contains("é de saída"));
        assert!(conferir_cfop("510", TipoOperacao::Saida).is_err());
        assert!(conferir_cfop("5a02", TipoOperacao::Saida).is_err());
    }

    #[test]
    fn operacao_desativada_diz_onde_ativar() {
        let mut c = ConjuntoDeRegras::da_biblioteca();
        assert!(c.operacao(biblioteca::chave::DEVOLUCAO_COMPRA).is_ok());
        for o in &mut c.operacoes {
            o.ativa = false;
        }
        let e = c.operacao(biblioteca::chave::DEVOLUCAO_COMPRA).unwrap_err();
        assert!(
            e.contains("120 — Devolução de compra está desativada"),
            "{e}"
        );
    }
}
