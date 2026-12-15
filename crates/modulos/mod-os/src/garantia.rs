//! **Garantia da OS faturada**: o aparelho volta dias depois
//! do faturamento, a peça precisa ser trocada sem cobrar, a peça com defeito volta para o
//! fornecedor (que ainda precisa aceitar: vira crédito, dinheiro ou peça nova — ou não vira
//! nada, e a perda fica na OS), às vezes outras peças e custos entram sem o cliente pagar, e o
//! prazo de entrega muda. Tudo isso com o financeiro certo e sem a tela da OS virar um cockpit.
//!
//! **Desenho:** a garantia é um *atendimento dentro da OS* (`os_garantia`), não um estado novo
//! da OS nem uma OS nova. O faturamento original (título, NFS-e, NFC-e das peças) **não muda**:
//! a OS continua `Faturada`; a lista e o detalhe mostram "Em garantia" enquanto houver um
//! atendimento em andamento. Uma OS pode ter vários atendimentos ao longo do tempo (um de cada
//! vez).
//!
//! **O que entra em cada atendimento:**
//! - **Peça trocada** ([`TrocarPecaNaGarantia`]): sai do estoque (chamada direta a
//!   `mod-estoque`, mesma transação) e o custo vai para o Razão na hora — D Custo de serviço /
//!   C Estoque — com origem própria (`os`/`garantia_peca`), para o desfaturar da OS nunca
//!   estorná-lo junto. Trocada por engano? [`EstornarPecaDaGarantia`] devolve ao estoque e
//!   estorna o lançamento.
//! - **Devolução ao fornecedor** ([`RegistrarDevolucaoNaGarantia`]): fica *aguardando* até o
//!   fornecedor responder ([`ResponderDevolucao`]). **Aceita** vira crédito/dinheiro (título a
//!   receber do fornecedor, D Clientes a receber / C Custo de serviço) ou peça nova (entrada no
//!   estoque, D Estoque / C Custo de serviço): nos três casos o valor recuperado *abate* o custo
//!   da garantia. **Recusada**: nada volta, e o custo da troca fica como perda da OS (ele já
//!   está no custo desde a troca — a recusa só o torna definitivo). Respondida por engano?
//!   [`DesfazerRespostaDaDevolucao`] volta para "aguardando" desfazendo título/entrada.
//! - **Custo extra** ([`LancarCustoNaGarantia`]): o mesmo `os_custo_interno` dos custos
//!   internos, marcado com o atendimento — motoboy até o fornecedor, frete, terceirizado.
//!
//! **Lucro da OS:** o custo líquido da garantia (peças trocadas − valor recuperado) entra em
//! [`crate::MargemDaOrdem`], [`crate::MargemDasOrdensNoPeriodo`] e no
//! [`crate::RendimentoDasOrdens`]; os custos extras já entram pelos custos internos.
//!
//! **Prazo:** acionar compara hoje com o vencimento vigente (data do faturamento + prazo da OS,
//! ou a garantia renovada no encerramento de um atendimento anterior). Fora do prazo ainda
//! aciona — vira cortesia, marcada como fora do prazo — porque quem decide é o balcão.

use cardeal_kernel::{Data, Dinheiro, Id, Quantidade};
use cardeal_modkit::{Comando, Consulta, Risco};
use serde::{Deserialize, Serialize};

use crate::custo_interno::{CategoriaCustoInterno, CustoInterno};

#[cfg(feature = "sqlite")]
use cardeal_kernel::{Arredondamento, CodigoErro, Erro, Preco, Resultado};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;
#[cfg(feature = "sqlite")]
use rusqlite::{Connection, OptionalExtension};

/// O módulo de origem dos movimentos de estoque e dos títulos da garantia — separado de `os`
/// para nenhuma rotina da OS (cancelar, desfaturar, receita por produto) confundir os dois.
pub const ORIGEM_GARANTIA: &str = "os_garantia";

/// O limite de texto livre (motivo, descrição, observação).
#[cfg(feature = "sqlite")]
const MAX_TEXTO: usize = 300;

// ───────────────────────────────────────────────────────────────────────── tipos

/// Em que pé está o atendimento de garantia.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EstadoGarantia {
    /// O aparelho está com a assistência: a OS aparece "Em garantia".
    EmAndamento,
    /// Devolvido ao cliente. Devoluções ao fornecedor ainda podem ser respondidas.
    Encerrada,
}

/// Como o fornecedor aceitou a devolução.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FormaRecuperacao {
    /// Crédito para abater numa próxima compra (fica a receber do fornecedor).
    Credito,
    /// Dinheiro / Pix / depósito (fica a receber do fornecedor até cair).
    Dinheiro,
    /// Mandou uma peça nova (entra no estoque).
    PecaNova,
}

impl FormaRecuperacao {
    /// Todas, na ordem da tela.
    pub const TODAS: [Self; 3] = [Self::Credito, Self::Dinheiro, Self::PecaNova];

    /// O nome para a tela.
    #[must_use]
    pub const fn rotulo(self) -> &'static str {
        match self {
            Self::Credito => "Crédito na próxima compra",
            Self::Dinheiro => "Dinheiro / Pix",
            Self::PecaNova => "Peça nova",
        }
    }

    #[cfg(feature = "sqlite")]
    const fn chave(self) -> &'static str {
        match self {
            Self::Credito => "Credito",
            Self::Dinheiro => "Dinheiro",
            Self::PecaNova => "PecaNova",
        }
    }

    #[cfg(feature = "sqlite")]
    fn de_chave(s: &str) -> Option<Self> {
        Self::TODAS.into_iter().find(|f| f.chave() == s)
    }
}

/// A resposta do fornecedor a uma devolução.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SituacaoDevolucao {
    /// Enviada, sem resposta ainda: o valor está "a recuperar".
    Aguardando,
    /// Aceita: `valor` voltou na `forma`.
    Aceita {
        /// Como voltou.
        forma: FormaRecuperacao,
        /// Quanto voltou (pode ser menos que o valor da peça).
        valor: Dinheiro,
    },
    /// Recusada: nada volta; o custo da troca fica como perda da OS.
    Recusada,
}

/// Um atendimento de garantia de uma OS.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Garantia {
    /// O id.
    pub id: Id,
    /// A OS (faturada).
    pub ordem_servico: Id,
    /// 1, 2, 3… — o atendimento da OS.
    pub sequencia: u32,
    /// O que o cliente relatou na volta.
    pub motivo: String,
    /// Quando o aparelho voltou.
    pub acionada_em: Data,
    /// A garantia vigente vencia em (`None` = sem data de faturamento conhecida).
    pub vencia_em: Option<Data>,
    /// Se foi acionada dentro do prazo (fora = cortesia).
    pub dentro_do_prazo: bool,
    /// A nova previsão de entrega ao cliente.
    pub previsao_entrega: Option<Data>,
    /// Em andamento ou encerrada.
    pub estado: EstadoGarantia,
    /// Quando foi encerrada.
    pub encerrada_em: Option<Data>,
    /// A garantia renovada no encerramento vale até (`None` = manteve a original).
    pub nova_garantia_ate: Option<Data>,
}

/// Uma peça trocada na garantia (saiu do estoque sem cobrar do cliente).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PecaDaGarantia {
    /// O id.
    pub id: Id,
    /// O produto.
    pub produto: Id,
    /// O nome da peça, como estava no cadastro na hora.
    pub descricao: String,
    /// Quantas.
    pub quantidade: Quantidade,
    /// O custo real (do estoque) de todas.
    pub custo: Dinheiro,
    /// O dia da troca.
    pub data: Data,
    /// Estornada (devolvida ao estoque) — fora do custo.
    pub estornada: bool,
}

/// Uma peça devolvida ao fornecedor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevolucaoDaGarantia {
    /// O id.
    pub id: Id,
    /// A peça ("Tela iPhone 13 com defeito").
    pub descricao: String,
    /// O produto, quando é do cadastro (necessário para "peça nova").
    pub produto: Option<Id>,
    /// Quantas.
    pub quantidade: Quantidade,
    /// O fornecedor (necessário para crédito/dinheiro: o título é dele).
    pub fornecedor: Option<Id>,
    /// O que se espera recuperar (o custo da peça).
    pub valor_peca: Dinheiro,
    /// Quando foi enviada.
    pub enviada_em: Data,
    /// A resposta.
    pub situacao: SituacaoDevolucao,
    /// Quando o fornecedor respondeu.
    pub respondida_em: Option<Data>,
    /// Observação (código da RMA, rastreio, motivo da recusa).
    pub observacao: String,
}

/// Um atendimento com tudo o que entrou nele.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtendimentoDeGarantia {
    /// O atendimento.
    pub garantia: Garantia,
    /// As peças trocadas.
    pub pecas: Vec<PecaDaGarantia>,
    /// As devoluções ao fornecedor.
    pub devolucoes: Vec<DevolucaoDaGarantia>,
    /// Os custos extras (motoboy, frete…).
    pub custos: Vec<CustoInterno>,
}

/// Os números de garantia de uma OS (todos os atendimentos).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TotaisDaGarantia {
    /// Custo das peças trocadas (não estornadas).
    pub pecas: Dinheiro,
    /// Custos extras lançados nos atendimentos.
    pub custos_extras: Dinheiro,
    /// O que os fornecedores devolveram (crédito, dinheiro, peça nova).
    pub recuperado: Dinheiro,
    /// O que ainda espera resposta do fornecedor.
    pub a_recuperar: Dinheiro,
    /// O que os fornecedores recusaram (já está no custo: é a perda).
    pub recusado: Dinheiro,
}

impl TotaisDaGarantia {
    /// O que a garantia custou à OS até agora: peças + extras − recuperado.
    #[must_use]
    pub fn custo_liquido(&self) -> Dinheiro {
        self.pecas + self.custos_extras - self.recuperado
    }
}

/// A garantia de uma OS: os atendimentos (o mais recente primeiro), os totais e o prazo.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GarantiaDaOrdem {
    /// Os atendimentos, do mais recente para o mais antigo.
    pub atendimentos: Vec<AtendimentoDeGarantia>,
    /// Os totais de todos os atendimentos.
    pub totais: TotaisDaGarantia,
    /// A garantia vigente vence em (faturamento + prazo, ou a renovada). `None` sem faturamento.
    pub vence_em: Option<Data>,
}

impl GarantiaDaOrdem {
    /// O atendimento em andamento, se houver.
    #[must_use]
    pub fn em_andamento(&self) -> Option<&AtendimentoDeGarantia> {
        self.atendimentos
            .iter()
            .find(|a| a.garantia.estado == EstadoGarantia::EmAndamento)
    }
}

// ───────────────────────────────────────────────────────────────────────── comandos

/// Aciona a garantia de uma OS faturada: abre um atendimento (a OS passa a aparecer "Em
/// garantia"). Fora do prazo também aciona — fica marcado como cortesia.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcionarGarantia {
    /// A OS.
    pub ordem_servico: Id,
    /// O que o cliente relatou na volta.
    pub motivo: String,
    /// A previsão de entrega, se já combinada.
    pub previsao_entrega: Option<Data>,
}

/// O atendimento aberto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GarantiaAcionada {
    /// O id do atendimento.
    pub garantia: Id,
    /// Se estava dentro do prazo.
    pub dentro_do_prazo: bool,
    /// Quando a garantia vigente vencia.
    pub vencia_em: Option<Data>,
}

/// Corrige o motivo e a previsão de entrega de um atendimento em andamento.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AjustarGarantia {
    /// O atendimento.
    pub garantia: Id,
    /// O motivo.
    pub motivo: String,
    /// A previsão de entrega.
    pub previsao_entrega: Option<Data>,
}

/// Troca uma peça na garantia: sai do estoque, sem cobrar do cliente, e o custo vai para a OS.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrocarPecaNaGarantia {
    /// O atendimento (em andamento).
    pub garantia: Id,
    /// O produto.
    pub produto: Id,
    /// O nome da peça (para a lista; o cadastro pode mudar depois).
    pub descricao: String,
    /// Quantas.
    pub quantidade: Quantidade,
    /// De que local do estoque sai.
    pub local: Id,
}

/// A peça trocada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PecaTrocada {
    /// O id da linha.
    pub peca: Id,
    /// O custo real que saiu do estoque.
    pub custo: Dinheiro,
}

/// Desfaz uma troca lançada por engano: a peça volta ao estoque e o custo sai da OS.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EstornarPecaDaGarantia {
    /// O atendimento (em andamento).
    pub garantia: Id,
    /// A peça trocada.
    pub peca: Id,
}

/// Registra uma peça enviada ao fornecedor (fica aguardando a resposta dele).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegistrarDevolucaoNaGarantia {
    /// O atendimento (em andamento ou encerrado).
    pub garantia: Id,
    /// A peça.
    pub descricao: String,
    /// O produto, quando é do cadastro.
    pub produto: Option<Id>,
    /// Quantas.
    pub quantidade: Quantidade,
    /// O fornecedor.
    pub fornecedor: Option<Id>,
    /// O valor que se espera recuperar (o custo da peça).
    pub valor_peca: Dinheiro,
    /// Código da RMA, rastreio…
    pub observacao: String,
}

/// A devolução registrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevolucaoRegistrada {
    /// O id.
    pub devolucao: Id,
}

/// A resposta do fornecedor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RespostaDoFornecedor {
    /// Aceitou: `valor` volta como `forma`.
    Aceita {
        /// Crédito, dinheiro ou peça nova.
        forma: FormaRecuperacao,
        /// Quanto volta (maior que zero).
        valor: Dinheiro,
        /// Para peça nova: o local do estoque onde ela entra.
        local: Option<Id>,
    },
    /// Recusou.
    Recusada,
}

/// Registra a resposta do fornecedor a uma devolução aguardando.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponderDevolucao {
    /// A devolução.
    pub devolucao: Id,
    /// A resposta.
    pub resposta: RespostaDoFornecedor,
    /// Observação (o motivo da recusa, o número do crédito…), somada à que já existe.
    pub observacao: String,
}

/// Volta uma devolução respondida por engano para "aguardando", desfazendo o título ou a
/// entrada de estoque que a resposta criou.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct DesfazerRespostaDaDevolucao {
    /// A devolução.
    pub devolucao: Id,
}

/// Tira uma devolução registrada por engano (só enquanto aguarda resposta).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RemoverDevolucao {
    /// A devolução.
    pub devolucao: Id,
}

/// Lança um custo extra no atendimento (motoboy até o fornecedor, frete, terceirizado).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LancarCustoNaGarantia {
    /// O atendimento.
    pub garantia: Id,
    /// A categoria.
    pub categoria: CategoriaCustoInterno,
    /// O que foi.
    pub descricao: String,
    /// Quanto custou.
    pub valor: Dinheiro,
}

/// Encerra o atendimento (aparelho devolvido ao cliente), renovando a garantia se pedido.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EncerrarGarantia {
    /// O atendimento.
    pub garantia: Id,
    /// Nova garantia a partir de hoje, em dias (`0` = mantém o vencimento que já valia).
    pub nova_garantia_dias: u16,
}

/// Reabre o atendimento mais recente encerrado por engano.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ReabrirGarantia {
    /// O atendimento.
    pub garantia: Id,
}

// ───────────────────────────────────────────────────────────────────────── consultas

/// A garantia de uma OS: atendimentos, totais e vencimento.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct GarantiaDaOrdemServico {
    /// A OS.
    pub ordem_servico: Id,
}

/// As OS com atendimento de garantia em andamento (para a lista mostrar "Em garantia").
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct OrdensEmGarantia;

/// Uma OS em garantia, para a lista.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrdemEmGarantia {
    /// A OS.
    pub ordem_servico: Id,
    /// A previsão de entrega do atendimento.
    pub previsao_entrega: Option<Data>,
    /// Quantas devoluções da OS ainda aguardam o fornecedor.
    pub devolucoes_aguardando: u32,
}

// ───────────────────────────────────────────────────────────────────────── execução

#[cfg(feature = "sqlite")]
mod sql {
    use super::{
        AtendimentoDeGarantia, DevolucaoDaGarantia, EstadoGarantia, FormaRecuperacao, Garantia,
        PecaDaGarantia, SituacaoDevolucao, TotaisDaGarantia, MAX_TEXTO,
    };
    use crate::repositorio::{blob, data_de, id_de, persist};
    use cardeal_kernel::{CodigoErro, Data, Dinheiro, Erro, Id, Quantidade, Resultado};
    use rusqlite::{Connection, OptionalExtension};

    pub(super) fn texto(campo: &str, valor: &str, obrigatorio: bool) -> Resultado<String> {
        let t = valor.trim();
        if obrigatorio && t.is_empty() {
            return Err(Erro::novo(
                CodigoErro::CAMPO_OBRIGATORIO,
                format!("informe {campo}"),
            ));
        }
        if t.chars().count() > MAX_TEXTO {
            return Err(Erro::novo(
                CodigoErro::FORA_DA_FAIXA,
                format!("{campo} passa de {MAX_TEXTO} caracteres"),
            ));
        }
        Ok(t.to_owned())
    }

    pub(super) fn dia(d: Data) -> i64 {
        i64::from(d.em_dias())
    }

    fn estado_de(s: &str) -> EstadoGarantia {
        if s == "Encerrada" {
            EstadoGarantia::Encerrada
        } else {
            EstadoGarantia::EmAndamento
        }
    }

    pub(super) const fn estado_txt(e: EstadoGarantia) -> &'static str {
        match e {
            EstadoGarantia::EmAndamento => "EmAndamento",
            EstadoGarantia::Encerrada => "Encerrada",
        }
    }

    const COLUNAS_GARANTIA: &str = "id, ordem_servico, sequencia, motivo, acionada_em, vencia_em,
        dentro_do_prazo, previsao_entrega, estado, encerrada_em, nova_garantia_ate";

    fn garantia_de_linha(r: &rusqlite::Row<'_>) -> rusqlite::Result<Garantia> {
        Ok(Garantia {
            id: id_de(r.get(0)?),
            ordem_servico: id_de(r.get(1)?),
            sequencia: u32::try_from(r.get::<_, i64>(2)?).unwrap_or(1),
            motivo: r.get(3)?,
            acionada_em: data_de(r.get(4)?),
            vencia_em: r.get::<_, Option<i64>>(5)?.map(data_de),
            dentro_do_prazo: r.get::<_, i64>(6)? != 0,
            previsao_entrega: r.get::<_, Option<i64>>(7)?.map(data_de),
            estado: estado_de(&r.get::<_, String>(8)?),
            encerrada_em: r.get::<_, Option<i64>>(9)?.map(data_de),
            nova_garantia_ate: r.get::<_, Option<i64>>(10)?.map(data_de),
        })
    }

    /// O atendimento, conferindo a empresa.
    pub(super) fn garantia(conexao: &Connection, empresa: Id, id: Id) -> Resultado<Garantia> {
        conexao
            .prepare_cached(&format!(
                "SELECT {COLUNAS_GARANTIA} FROM os_garantia WHERE id = ?1 AND empresa = ?2"
            ))
            .map_err(persist)?
            .query_row([blob(id), blob(empresa)], garantia_de_linha)
            .optional()
            .map_err(persist)?
            .ok_or_else(|| Erro::nao_encontrado("atendimento de garantia"))
    }

    pub(super) fn garantias_da_ordem(
        conexao: &Connection,
        empresa: Id,
        ordem: Id,
    ) -> Resultado<Vec<Garantia>> {
        let mut stmt = conexao
            .prepare_cached(&format!(
                "SELECT {COLUNAS_GARANTIA} FROM os_garantia
                 WHERE empresa = ?1 AND ordem_servico = ?2 ORDER BY sequencia DESC"
            ))
            .map_err(persist)?;
        let linhas = stmt
            .query_map([blob(empresa), blob(ordem)], garantia_de_linha)
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }

    pub(super) fn pecas(conexao: &Connection, garantia: Id) -> Resultado<Vec<PecaDaGarantia>> {
        let mut stmt = conexao
            .prepare_cached(
                "SELECT id, produto, descricao, quantidade, custo, data, estornada
                 FROM os_garantia_peca WHERE garantia = ?1 ORDER BY criado_em, rowid",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map([blob(garantia)], |r| {
                Ok(PecaDaGarantia {
                    id: id_de(r.get(0)?),
                    produto: id_de(r.get(1)?),
                    descricao: r.get(2)?,
                    quantidade: Quantidade::interna(r.get(3)?),
                    custo: Dinheiro::centavos(r.get(4)?),
                    data: data_de(r.get(5)?),
                    estornada: r.get::<_, i64>(6)? != 0,
                })
            })
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }

    const COLUNAS_DEVOLUCAO: &str = "id, descricao, produto, quantidade, fornecedor, valor_peca,
        enviada_em, situacao, forma, valor_recuperado, respondida_em, observacao";

    fn devolucao_de_linha(r: &rusqlite::Row<'_>) -> rusqlite::Result<DevolucaoDaGarantia> {
        let situacao = match r.get::<_, String>(7)?.as_str() {
            "Aceita" => SituacaoDevolucao::Aceita {
                forma: r
                    .get::<_, Option<String>>(8)?
                    .and_then(|f| FormaRecuperacao::de_chave(&f))
                    .unwrap_or(FormaRecuperacao::Credito),
                valor: Dinheiro::centavos(r.get::<_, Option<i64>>(9)?.unwrap_or(0)),
            },
            "Recusada" => SituacaoDevolucao::Recusada,
            _ => SituacaoDevolucao::Aguardando,
        };
        Ok(DevolucaoDaGarantia {
            id: id_de(r.get(0)?),
            descricao: r.get(1)?,
            produto: r.get::<_, Option<Vec<u8>>>(2)?.map(id_de),
            quantidade: Quantidade::interna(r.get(3)?),
            fornecedor: r.get::<_, Option<Vec<u8>>>(4)?.map(id_de),
            valor_peca: Dinheiro::centavos(r.get(5)?),
            enviada_em: data_de(r.get(6)?),
            situacao,
            respondida_em: r.get::<_, Option<i64>>(10)?.map(data_de),
            observacao: r.get(11)?,
        })
    }

    pub(super) fn devolucoes(
        conexao: &Connection,
        garantia: Id,
    ) -> Resultado<Vec<DevolucaoDaGarantia>> {
        let mut stmt = conexao
            .prepare_cached(&format!(
                "SELECT {COLUNAS_DEVOLUCAO} FROM os_garantia_devolucao
                 WHERE garantia = ?1 ORDER BY criado_em, rowid"
            ))
            .map_err(persist)?;
        let linhas = stmt
            .query_map([blob(garantia)], devolucao_de_linha)
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }

    /// A devolução e o atendimento dela, conferindo a empresa.
    pub(super) fn devolucao(
        conexao: &Connection,
        empresa: Id,
        id: Id,
    ) -> Resultado<(DevolucaoDaGarantia, Garantia)> {
        let (dev, garantia_id) = conexao
            .prepare_cached(&format!(
                "SELECT {COLUNAS_DEVOLUCAO}, garantia FROM os_garantia_devolucao
                 WHERE id = ?1 AND empresa = ?2"
            ))
            .map_err(persist)?
            .query_row([blob(id), blob(empresa)], |r| {
                Ok((devolucao_de_linha(r)?, id_de(r.get(12)?)))
            })
            .optional()
            .map_err(persist)?
            .ok_or_else(|| Erro::nao_encontrado("devolução ao fornecedor"))?;
        Ok((dev, garantia(conexao, empresa, garantia_id)?))
    }

    pub(super) fn custos(
        conexao: &Connection,
        empresa: Id,
        ordem: Id,
        garantia: Id,
    ) -> Resultado<Vec<crate::CustoInterno>> {
        Ok(
            crate::custo_interno::custos_internos(conexao, empresa, ordem)?
                .into_iter()
                .filter(|c| c.garantia == Some(garantia))
                .collect(),
        )
    }

    pub(super) fn atendimento(
        conexao: &Connection,
        empresa: Id,
        g: Garantia,
    ) -> Resultado<AtendimentoDeGarantia> {
        Ok(AtendimentoDeGarantia {
            pecas: pecas(conexao, g.id)?,
            devolucoes: devolucoes(conexao, g.id)?,
            custos: custos(conexao, empresa, g.ordem_servico, g.id)?,
            garantia: g,
        })
    }

    pub(super) fn somar(atendimentos: &[AtendimentoDeGarantia]) -> TotaisDaGarantia {
        let mut t = TotaisDaGarantia::default();
        for a in atendimentos {
            for p in a.pecas.iter().filter(|p| !p.estornada) {
                t.pecas += p.custo;
            }
            for c in &a.custos {
                t.custos_extras += c.valor;
            }
            for d in &a.devolucoes {
                match d.situacao {
                    SituacaoDevolucao::Aguardando => t.a_recuperar += d.valor_peca,
                    SituacaoDevolucao::Aceita { valor, .. } => t.recuperado += valor,
                    SituacaoDevolucao::Recusada => t.recusado += d.valor_peca,
                }
            }
        }
        t
    }

    /// O dia em que a OS foi faturada (o último passo `Faturada` da linha do tempo).
    pub(super) fn faturada_em(
        conexao: &Connection,
        ordem: Id,
        fuso: cardeal_kernel::Fuso,
    ) -> Resultado<Option<Data>> {
        let momento: Option<i64> = conexao
            .prepare_cached(
                "SELECT MAX(momento) FROM os_historico
                 WHERE ordem_servico = ?1 AND estado = 'Faturada'",
            )
            .map_err(persist)?
            .query_row([blob(ordem)], |r| r.get(0))
            .map_err(persist)?;
        Ok(momento.map(|m| cardeal_kernel::Instante::de_micros(m).data(fuso)))
    }
}

/// O vencimento vigente da garantia de `os`: o maior entre faturamento + prazo e a última
/// garantia renovada num encerramento.
#[cfg(feature = "sqlite")]
fn vencimento_vigente(
    conexao: &Connection,
    os: &crate::OrdemServico,
    anteriores: &[Garantia],
    fuso: cardeal_kernel::Fuso,
) -> Resultado<Option<Data>> {
    let base =
        sql::faturada_em(conexao, os.id, fuso)?.map(|d| d.mais_dias(i32::from(os.garantia_dias)));
    let renovada = anteriores.iter().filter_map(|g| g.nova_garantia_ate).max();
    Ok(match (base, renovada) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    })
}

#[cfg(feature = "sqlite")]
fn exigir_em_andamento(g: &Garantia) -> Resultado<()> {
    if g.estado == EstadoGarantia::EmAndamento {
        Ok(())
    } else {
        Err(Erro::novo(
            CodigoErro::ESTADO_INVALIDO,
            "o atendimento de garantia já foi encerrado — reabra para mexer nele",
        ))
    }
}

#[cfg(feature = "sqlite")]
fn contas(
    uow: &mut UnidadeDeTrabalho,
    empresa: Id,
    papeis: [cardeal_ledger::PapelConta; 2],
) -> Resultado<[Id; 2]> {
    let repo = cardeal_ledger::RepositorioRazao::novo(uow);
    let c = cardeal_ledger::Contas::nova(&repo, empresa);
    Ok([
        c.papel(papeis[0]).map_err(|e| Erro::de_dominio(&e))?,
        c.papel(papeis[1]).map_err(|e| Erro::de_dominio(&e))?,
    ])
}

/// Grava D `debito` / C `credito` por `valor`, com origem própria da garantia.
#[cfg(feature = "sqlite")]
#[allow(clippy::too_many_arguments)]
fn lancar(
    uow: &mut UnidadeDeTrabalho,
    ctx: &Ctx,
    tipo: &'static str,
    agregado: Id,
    historico: String,
    debito: Id,
    credito: Id,
    valor: Dinheiro,
) -> Resultado<Id> {
    use cardeal_ledger::{ConstrutorLancamento, Origem, Razao, RepositorioRazao};
    let lb = ConstrutorLancamento::novo(ctx.empresa, ctx.hoje(), historico)
        .origem(Origem::modulo("os").tipo(tipo).agregado(agregado))
        .criado_por(ctx.usuario, ctx.dispositivo)
        .agora(ctx.agora)
        .debitar(debito, valor)
        .creditar(credito, valor)
        .construir()
        .map_err(|e| Erro::de_dominio(&e))?;
    let mut repo = RepositorioRazao::novo(uow);
    Razao::registrar(&mut repo, lb).map_err(|e| Erro::de_dominio(&e))
}

#[cfg(feature = "sqlite")]
fn estornar(uow: &mut UnidadeDeTrabalho, ctx: &Ctx, lancamento: Id, motivo: &str) -> Resultado<()> {
    let mut repo = cardeal_ledger::RepositorioRazao::novo(uow);
    cardeal_ledger::Razao::estornar(&mut repo, lancamento, motivo, ctx.hoje())
        .map(|_| ())
        .map_err(|e| Erro::de_dominio(&e))
}

#[cfg(feature = "sqlite")]
fn ordem_da_empresa(
    uow: &mut UnidadeDeTrabalho,
    ctx: &Ctx,
    ordem: Id,
) -> Resultado<crate::OrdemServico> {
    let os = crate::comandos::carregar_ordem(uow, ordem)?;
    if os.empresa != ctx.empresa {
        return Err(Erro::nao_encontrado("ordem de serviço"));
    }
    Ok(os)
}

impl Comando for AcionarGarantia {
    type Saida = GarantiaAcionada;
    const PERMISSAO: &'static str = "os.garantia.acionar";
    const RISCO: Risco = Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, persist};

        let motivo = sql::texto("o que o cliente relatou na volta", &self.motivo, true)?;
        let os = ordem_da_empresa(uow, ctx, self.ordem_servico)?;
        if os.estado != crate::EstadoOs::Faturada {
            return Err(Erro::novo(
                CodigoErro::ESTADO_INVALIDO,
                "só OS faturada aciona garantia — esta ainda está em andamento",
            ));
        }
        let anteriores = sql::garantias_da_ordem(uow.conexao(), ctx.empresa, os.id)?;
        if anteriores
            .iter()
            .any(|g| g.estado == EstadoGarantia::EmAndamento)
        {
            return Err(Erro::novo(
                CodigoErro::ESTADO_INVALIDO,
                "esta OS já está em garantia — use o atendimento aberto",
            ));
        }
        let hoje = ctx.hoje();
        let vencia_em = vencimento_vigente(uow.conexao(), &os, &anteriores, ctx.fuso)?;
        let dentro_do_prazo = vencia_em.is_some_and(|v| hoje <= v);
        let sequencia = anteriores.iter().map(|g| g.sequencia).max().unwrap_or(0) + 1;
        let id = Id::novo();
        uow.conexao()
            .execute(
                "INSERT INTO os_garantia
                   (id, empresa, ordem_servico, sequencia, motivo, acionada_em, vencia_em,
                    dentro_do_prazo, previsao_entrega, estado, criado_em, criado_por)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,'EmAndamento',?10,?11)",
                rusqlite::params![
                    blob(id),
                    blob(ctx.empresa),
                    blob(os.id),
                    i64::from(sequencia),
                    motivo,
                    sql::dia(hoje),
                    vencia_em.map(sql::dia),
                    i64::from(dentro_do_prazo),
                    self.previsao_entrega.map(sql::dia),
                    ctx.agora.em_micros(),
                    blob(ctx.usuario),
                ],
            )
            .map_err(persist)?;
        Ok(GarantiaAcionada {
            garantia: id,
            dentro_do_prazo,
            vencia_em,
        })
    }
}

impl Comando for AjustarGarantia {
    type Saida = ();
    const PERMISSAO: &'static str = "os.garantia.acionar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, persist};

        let motivo = sql::texto("o que o cliente relatou na volta", &self.motivo, true)?;
        let g = sql::garantia(uow.conexao(), ctx.empresa, self.garantia)?;
        exigir_em_andamento(&g)?;
        uow.conexao()
            .execute(
                "UPDATE os_garantia SET motivo = ?2, previsao_entrega = ?3 WHERE id = ?1",
                rusqlite::params![blob(g.id), motivo, self.previsao_entrega.map(sql::dia)],
            )
            .map_err(persist)?;
        Ok(())
    }
}

impl Comando for TrocarPecaNaGarantia {
    type Saida = PecaTrocada;
    const PERMISSAO: &'static str = "os.garantia.acionar";
    const RISCO: Risco = Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, persist};
        use cardeal_ledger::PapelConta;

        let descricao = sql::texto("a peça", &self.descricao, true)?;
        if !self.quantidade.e_positiva() {
            return Err(Erro::novo(
                CodigoErro::FORA_DA_FAIXA,
                "a quantidade precisa ser maior que zero",
            ));
        }
        let g = sql::garantia(uow.conexao(), ctx.empresa, self.garantia)?;
        exigir_em_andamento(&g)?;
        let os = ordem_da_empresa(uow, ctx, g.ordem_servico)?;
        let id = Id::novo();
        let saida = mod_estoque::registrar_saida_comum(
            mod_estoque::DadosSaida {
                produto: self.produto,
                local: self.local,
                quantidade: self.quantidade,
                origem_modulo: ORIGEM_GARANTIA,
                origem_id: Some(id),
            },
            ctx,
            uow,
        )?;
        let custo = Dinheiro::de_total(
            self.quantidade,
            saida.aplicada.custo_unitario,
            Arredondamento::MeioAcima,
        );
        let lancamento = if custo.e_positivo() {
            let [custo_servico, estoque] = contas(
                uow,
                ctx.empresa,
                [PapelConta::CustoServico, PapelConta::EstoqueMercadorias],
            )?;
            Some(lancar(
                uow,
                ctx,
                "garantia_peca",
                id,
                format!("Garantia da OS #{} — peça trocada: {descricao}", os.numero),
                custo_servico,
                estoque,
                custo,
            )?)
        } else {
            None
        };
        uow.conexao()
            .execute(
                "INSERT INTO os_garantia_peca
                   (id, empresa, garantia, produto, descricao, quantidade, custo, local, data,
                    lancamento, estornada, criado_em, criado_por)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,0,?11,?12)",
                rusqlite::params![
                    blob(id),
                    blob(ctx.empresa),
                    blob(g.id),
                    blob(self.produto),
                    descricao,
                    self.quantidade.unidades_internas(),
                    custo.em_centavos(),
                    blob(self.local),
                    sql::dia(ctx.hoje()),
                    lancamento.map(blob),
                    ctx.agora.em_micros(),
                    blob(ctx.usuario),
                ],
            )
            .map_err(persist)?;
        Ok(PecaTrocada { peca: id, custo })
    }
}

impl Comando for EstornarPecaDaGarantia {
    type Saida = ();
    const PERMISSAO: &'static str = "os.garantia.acionar";
    const RISCO: Risco = Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, id_de, persist};

        let g = sql::garantia(uow.conexao(), ctx.empresa, self.garantia)?;
        exigir_em_andamento(&g)?;
        let linha: Option<(i64, Option<Vec<u8>>)> = uow
            .conexao()
            .query_row(
                "SELECT estornada, lancamento FROM os_garantia_peca
                 WHERE id = ?1 AND garantia = ?2 AND empresa = ?3",
                [blob(self.peca), blob(g.id), blob(ctx.empresa)],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(persist)?;
        let Some((estornada, lancamento)) = linha else {
            return Err(Erro::nao_encontrado("peça trocada"));
        };
        if estornada != 0 {
            return Err(Erro::novo(
                CodigoErro::ESTADO_INVALIDO,
                "essa troca já foi desfeita",
            ));
        }
        mod_estoque::devolver_saidas_da_origem(ORIGEM_GARANTIA, self.peca, ctx, uow)?;
        if let Some(l) = lancamento {
            estornar(uow, ctx, id_de(l), "Troca de peça na garantia desfeita")?;
        }
        uow.conexao()
            .execute(
                "UPDATE os_garantia_peca SET estornada = 1 WHERE id = ?1",
                [blob(self.peca)],
            )
            .map_err(persist)?;
        Ok(())
    }
}

impl Comando for RegistrarDevolucaoNaGarantia {
    type Saida = DevolucaoRegistrada;
    const PERMISSAO: &'static str = "os.garantia.acionar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, persist};

        let descricao = sql::texto("a peça devolvida", &self.descricao, true)?;
        let observacao = sql::texto("a observação", &self.observacao, false)?;
        if !self.quantidade.e_positiva() {
            return Err(Erro::novo(
                CodigoErro::FORA_DA_FAIXA,
                "a quantidade precisa ser maior que zero",
            ));
        }
        if self.valor_peca.e_negativo() {
            return Err(Erro::novo(
                CodigoErro::FORA_DA_FAIXA,
                "o valor da peça não pode ser negativo",
            ));
        }
        let g = sql::garantia(uow.conexao(), ctx.empresa, self.garantia)?;
        let id = Id::novo();
        uow.conexao()
            .execute(
                "INSERT INTO os_garantia_devolucao
                   (id, empresa, garantia, ordem_servico, descricao, produto, quantidade,
                    fornecedor, valor_peca, enviada_em, situacao, observacao, criado_em,
                    criado_por)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,'Aguardando',?11,?12,?13)",
                rusqlite::params![
                    blob(id),
                    blob(ctx.empresa),
                    blob(g.id),
                    blob(g.ordem_servico),
                    descricao,
                    self.produto.map(blob),
                    self.quantidade.unidades_internas(),
                    self.fornecedor.map(blob),
                    self.valor_peca.em_centavos(),
                    sql::dia(ctx.hoje()),
                    observacao,
                    ctx.agora.em_micros(),
                    blob(ctx.usuario),
                ],
            )
            .map_err(persist)?;
        Ok(DevolucaoRegistrada { devolucao: id })
    }
}

#[cfg(feature = "sqlite")]
fn juntar_observacao(antes: &str, nova: &str) -> Resultado<String> {
    let nova = sql::texto("a observação", nova, false)?;
    let junta = match (antes.trim().is_empty(), nova.is_empty()) {
        (_, true) => antes.trim().to_owned(),
        (true, false) => nova,
        (false, false) => format!("{} · {nova}", antes.trim()),
    };
    Ok(junta.chars().take(MAX_TEXTO * 2).collect())
}

impl Comando for ResponderDevolucao {
    type Saida = ();
    const PERMISSAO: &'static str = "os.garantia.acionar";
    const RISCO: Risco = Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    #[allow(clippy::too_many_lines)]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, persist};
        use cardeal_ledger::PapelConta;

        let (dev, g) = sql::devolucao(uow.conexao(), ctx.empresa, self.devolucao)?;
        if dev.situacao != SituacaoDevolucao::Aguardando {
            return Err(Erro::novo(
                CodigoErro::ESTADO_INVALIDO,
                "essa devolução já foi respondida — desfaça a resposta para mudar",
            ));
        }
        let os = ordem_da_empresa(uow, ctx, g.ordem_servico)?;
        let observacao = juntar_observacao(&dev.observacao, &self.observacao)?;
        let historico = format!(
            "Garantia da OS #{} — fornecedor aceitou a devolução: {}",
            os.numero, dev.descricao
        );
        let (situacao, forma, valor, lancamento) = match self.resposta {
            RespostaDoFornecedor::Recusada => ("Recusada", None, None, None),
            RespostaDoFornecedor::Aceita {
                forma,
                valor,
                local,
            } => {
                if !valor.e_positivo() {
                    return Err(Erro::novo(
                        CodigoErro::FORA_DA_FAIXA,
                        "informe quanto o fornecedor devolveu (maior que zero)",
                    ));
                }
                let lancamento = match forma {
                    FormaRecuperacao::Credito | FormaRecuperacao::Dinheiro => {
                        let Some(fornecedor) = dev.fornecedor else {
                            return Err(Erro::novo(
                                CodigoErro::CAMPO_OBRIGATORIO,
                                "informe o fornecedor da devolução: o valor fica a receber dele",
                            ));
                        };
                        let observacao_titulo = match forma {
                            FormaRecuperacao::Credito => format!(
                                "Crédito do fornecedor (garantia da OS #{}): abater numa próxima compra",
                                os.numero
                            ),
                            _ => format!("Devolução de garantia da OS #{}", os.numero),
                        };
                        mod_financeiro::lancar_titulo_comum(
                            mod_financeiro::DadosLancamentoTitulo {
                                especie: mod_financeiro::EspecieTitulo::Receber,
                                contraparte: Some(cardeal_ledger::Contraparte::Fornecedor(
                                    fornecedor,
                                )),
                                valor_total: valor,
                                emissao: ctx.hoje(),
                                parcelas: 1,
                                primeiro_vencimento: ctx.hoje(),
                                intervalo_dias: 0,
                                cronograma: None,
                                centro_custo: None,
                                observacao: Some(observacao_titulo),
                                categoria: None,
                                origem_modulo: ORIGEM_GARANTIA,
                                origem_id: Some(dev.id),
                                papel_contraparte: PapelConta::ClientesAReceber,
                                papel_resultado: PapelConta::CustoServico,
                            },
                            ctx,
                            uow,
                        )?;
                        None
                    }
                    FormaRecuperacao::PecaNova => {
                        let (Some(produto), Some(local)) = (dev.produto, local) else {
                            return Err(Erro::novo(
                                CodigoErro::CAMPO_OBRIGATORIO,
                                "peça nova precisa da peça do cadastro e do local onde ela entra",
                            ));
                        };
                        // Peça é coisa inteira: o custo unitário é o valor ÷ as unidades.
                        let por_unidade = Quantidade::unidades(1).unidades_internas();
                        let unidades = (dev.quantidade.unidades_internas() / por_unidade).max(1);
                        let custo_unitario = Preco::interna(
                            Preco::centavos(valor.em_centavos()).unidades_internas() / unidades,
                        );
                        mod_estoque::registrar_entrada_comum(
                            mod_estoque::DadosEntrada {
                                produto,
                                local,
                                quantidade: dev.quantidade,
                                custo_unitario,
                                origem_modulo: ORIGEM_GARANTIA,
                                origem_id: Some(dev.id),
                            },
                            ctx,
                            uow,
                        )?;
                        let [estoque, custo_servico] = contas(
                            uow,
                            ctx.empresa,
                            [PapelConta::EstoqueMercadorias, PapelConta::CustoServico],
                        )?;
                        Some(lancar(
                            uow,
                            ctx,
                            "garantia_devolucao",
                            dev.id,
                            historico,
                            estoque,
                            custo_servico,
                            valor,
                        )?)
                    }
                };
                ("Aceita", Some(forma), Some(valor), lancamento)
            }
        };
        uow.conexao()
            .execute(
                "UPDATE os_garantia_devolucao
                 SET situacao = ?2, forma = ?3, valor_recuperado = ?4, respondida_em = ?5,
                     observacao = ?6, lancamento = ?7
                 WHERE id = ?1",
                rusqlite::params![
                    blob(dev.id),
                    situacao,
                    forma.map(FormaRecuperacao::chave),
                    valor.map(Dinheiro::em_centavos),
                    sql::dia(ctx.hoje()),
                    observacao,
                    lancamento.map(blob),
                ],
            )
            .map_err(persist)?;
        Ok(())
    }
}

impl Comando for DesfazerRespostaDaDevolucao {
    type Saida = ();
    const PERMISSAO: &'static str = "os.garantia.acionar";
    const RISCO: Risco = Risco::Medio;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, id_de, persist};

        let (dev, _g) = sql::devolucao(uow.conexao(), ctx.empresa, self.devolucao)?;
        match dev.situacao {
            SituacaoDevolucao::Aguardando => {
                return Err(Erro::novo(
                    CodigoErro::ESTADO_INVALIDO,
                    "essa devolução ainda aguarda resposta",
                ))
            }
            SituacaoDevolucao::Recusada => {}
            SituacaoDevolucao::Aceita { forma, .. } => match forma {
                FormaRecuperacao::Credito | FormaRecuperacao::Dinheiro => {
                    mod_financeiro::desfazer_titulo_da_origem_comum(
                        ORIGEM_GARANTIA,
                        dev.id,
                        "Resposta do fornecedor desfeita",
                        ctx,
                        uow,
                    )?;
                }
                FormaRecuperacao::PecaNova => {
                    mod_estoque::retirar_entradas_da_origem(ORIGEM_GARANTIA, dev.id, ctx, uow)?;
                    let lancamento: Option<Vec<u8>> = uow
                        .conexao()
                        .query_row(
                            "SELECT lancamento FROM os_garantia_devolucao WHERE id = ?1",
                            [blob(dev.id)],
                            |r| r.get(0),
                        )
                        .map_err(persist)?;
                    if let Some(l) = lancamento {
                        estornar(uow, ctx, id_de(l), "Resposta do fornecedor desfeita")?;
                    }
                }
            },
        }
        uow.conexao()
            .execute(
                "UPDATE os_garantia_devolucao
                 SET situacao = 'Aguardando', forma = NULL, valor_recuperado = NULL,
                     respondida_em = NULL, lancamento = NULL
                 WHERE id = ?1",
                [blob(dev.id)],
            )
            .map_err(persist)?;
        Ok(())
    }
}

impl Comando for RemoverDevolucao {
    type Saida = ();
    const PERMISSAO: &'static str = "os.garantia.acionar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, persist};

        let (dev, _g) = sql::devolucao(uow.conexao(), ctx.empresa, self.devolucao)?;
        if dev.situacao != SituacaoDevolucao::Aguardando {
            return Err(Erro::novo(
                CodigoErro::ESTADO_INVALIDO,
                "essa devolução já foi respondida — desfaça a resposta antes",
            ));
        }
        uow.conexao()
            .execute(
                "DELETE FROM os_garantia_devolucao WHERE id = ?1",
                [blob(dev.id)],
            )
            .map_err(persist)?;
        Ok(())
    }
}

impl Comando for LancarCustoNaGarantia {
    type Saida = crate::CustoInternoRegistrado;
    const PERMISSAO: &'static str = "os.garantia.acionar";
    const RISCO: Risco = Risco::Baixo;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        let g = sql::garantia(uow.conexao(), ctx.empresa, self.garantia)?;
        crate::custo_interno::inserir_custo(
            uow,
            ctx,
            g.ordem_servico,
            self.categoria,
            &self.descricao,
            self.valor,
            Some(g.id),
        )
    }
}

impl Comando for EncerrarGarantia {
    type Saida = ();
    const PERMISSAO: &'static str = "os.garantia.acionar";
    const RISCO: Risco = Risco::Baixo;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, persist};

        let g = sql::garantia(uow.conexao(), ctx.empresa, self.garantia)?;
        exigir_em_andamento(&g)?;
        let hoje = ctx.hoje();
        let nova = (self.nova_garantia_dias > 0)
            .then(|| hoje.mais_dias(i32::from(self.nova_garantia_dias)));
        uow.conexao()
            .execute(
                "UPDATE os_garantia
                 SET estado = 'Encerrada', encerrada_em = ?2, nova_garantia_ate = ?3
                 WHERE id = ?1",
                rusqlite::params![blob(g.id), sql::dia(hoje), nova.map(sql::dia)],
            )
            .map_err(persist)?;
        Ok(())
    }
}

impl Comando for ReabrirGarantia {
    type Saida = ();
    const PERMISSAO: &'static str = "os.garantia.acionar";
    const RISCO: Risco = Risco::Baixo;
    const AUDITA: bool = true;

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, uow: &mut UnidadeDeTrabalho) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, persist};

        let g = sql::garantia(uow.conexao(), ctx.empresa, self.garantia)?;
        if g.estado == EstadoGarantia::EmAndamento {
            return Ok(());
        }
        let todas = sql::garantias_da_ordem(uow.conexao(), ctx.empresa, g.ordem_servico)?;
        if todas.first().map(|u| u.id) != Some(g.id) {
            return Err(Erro::novo(
                CodigoErro::REGRA_VIOLADA,
                "só o atendimento mais recente pode ser reaberto",
            ));
        }
        uow.conexao()
            .execute(
                "UPDATE os_garantia
                 SET estado = ?2, encerrada_em = NULL, nova_garantia_ate = NULL
                 WHERE id = ?1",
                rusqlite::params![blob(g.id), sql::estado_txt(EstadoGarantia::EmAndamento)],
            )
            .map_err(persist)?;
        Ok(())
    }
}

impl Consulta for GarantiaDaOrdemServico {
    type Saida = GarantiaDaOrdem;
    const PERMISSAO: &'static str = "os.ordem.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        garantia_da_ordem(conexao, ctx.empresa, self.ordem_servico, ctx.fuso)
    }
}

/// A garantia de uma OS (atendimentos, totais e vencimento vigente).
///
/// # Errors
/// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite; `NAO_ENCONTRADO` para OS de outra empresa.
#[cfg(feature = "sqlite")]
pub fn garantia_da_ordem(
    conexao: &Connection,
    empresa: Id,
    ordem: Id,
    fuso: cardeal_kernel::Fuso,
) -> Resultado<GarantiaDaOrdem> {
    let os = crate::consultas::buscar_ordem(conexao, empresa, ordem)?
        .filter(|o| o.empresa == empresa)
        .ok_or_else(|| Erro::nao_encontrado("ordem de serviço"))?;
    let garantias = sql::garantias_da_ordem(conexao, empresa, ordem)?;
    let vence_em = vencimento_vigente(conexao, &os, &garantias, fuso)?;
    let atendimentos = garantias
        .into_iter()
        .map(|g| sql::atendimento(conexao, empresa, g))
        .collect::<Resultado<Vec<_>>>()?;
    Ok(GarantiaDaOrdem {
        totais: sql::somar(&atendimentos),
        atendimentos,
        vence_em,
    })
}

/// O custo líquido das peças da garantia de uma OS (trocadas − recuperado) — o que a margem e
/// o Rendimento descontam além dos custos internos (os extras da garantia já estão neles).
///
/// # Errors
/// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn custo_pecas_da_garantia(
    conexao: &Connection,
    empresa: Id,
    ordem: Id,
) -> Resultado<Dinheiro> {
    use crate::repositorio::{blob, persist};
    let pecas: i64 = conexao
        .prepare_cached(
            "SELECT COALESCE(SUM(p.custo), 0) FROM os_garantia_peca p
             JOIN os_garantia g ON g.id = p.garantia
             WHERE g.empresa = ?1 AND g.ordem_servico = ?2 AND p.estornada = 0",
        )
        .map_err(persist)?
        .query_row([blob(empresa), blob(ordem)], |r| r.get(0))
        .map_err(persist)?;
    let recuperado: i64 = conexao
        .prepare_cached(
            "SELECT COALESCE(SUM(valor_recuperado), 0) FROM os_garantia_devolucao
             WHERE empresa = ?1 AND ordem_servico = ?2 AND situacao = 'Aceita'",
        )
        .map_err(persist)?
        .query_row([blob(empresa), blob(ordem)], |r| r.get(0))
        .map_err(persist)?;
    Ok(Dinheiro::centavos(pecas - recuperado))
}

/// Se a OS tem algum atendimento de garantia (o desfaturar recusa: a garantia é da OS faturada).
///
/// # Errors
/// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
#[cfg(feature = "sqlite")]
pub fn tem_garantia(conexao: &Connection, empresa: Id, ordem: Id) -> Resultado<bool> {
    use crate::repositorio::{blob, persist};
    conexao
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM os_garantia WHERE empresa = ?1 AND ordem_servico = ?2)",
        )
        .map_err(persist)?
        .query_row([blob(empresa), blob(ordem)], |r| r.get::<_, i64>(0))
        .map(|n| n != 0)
        .map_err(persist)
}

impl Consulta for OrdensEmGarantia {
    type Saida = Vec<OrdemEmGarantia>;
    const PERMISSAO: &'static str = "os.ordem.ver";

    #[cfg(feature = "sqlite")]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        use crate::repositorio::{blob, data_de, id_de, persist};
        let mut stmt = conexao
            .prepare_cached(
                "SELECT g.ordem_servico, g.previsao_entrega,
                        (SELECT COUNT(*) FROM os_garantia_devolucao d
                         WHERE d.ordem_servico = g.ordem_servico AND d.situacao = 'Aguardando')
                 FROM os_garantia g
                 WHERE g.empresa = ?1 AND g.estado = 'EmAndamento'",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map([blob(ctx.empresa)], |r| {
                Ok(OrdemEmGarantia {
                    ordem_servico: id_de(r.get(0)?),
                    previsao_entrega: r.get::<_, Option<i64>>(1)?.map(data_de),
                    devolucoes_aguardando: u32::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
                })
            })
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn custo_liquido_desconta_o_recuperado() {
        let t = TotaisDaGarantia {
            pecas: Dinheiro::reais(180),
            custos_extras: Dinheiro::reais(15),
            recuperado: Dinheiro::reais(150),
            a_recuperar: Dinheiro::ZERO,
            recusado: Dinheiro::ZERO,
        };
        assert_eq!(t.custo_liquido(), Dinheiro::reais(45));
    }

    #[test]
    fn formas_tem_rotulo() {
        for f in FormaRecuperacao::TODAS {
            assert!(!f.rotulo().is_empty());
            #[cfg(feature = "sqlite")]
            assert_eq!(FormaRecuperacao::de_chave(f.chave()), Some(f));
        }
    }
}
