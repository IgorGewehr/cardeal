//! **Rendimento das OS** no período — o relatório de "quanto cada OS deu": a receita das peças
//! e da mão de obra, o custo das peças (o custo real em que saíram do estoque, que vem das
//! notas de compra — custo médio com ST, IPI, frete e desconto), o custo da mão de obra
//! (horas apontadas × custo-hora), os encargos sobre a receita (imposto, comissão, taxa de
//! pagamento e custo operacional, os mesmos do preço sugerido), o lucro, a margem e o markup.
//! Somas prontas e o resumo por peça (com o custo da última nota de compra, para ver se o
//! preço acompanha o fornecedor).

#[cfg(feature = "sqlite")]
use std::collections::BTreeMap;

use cardeal_kernel::{Data, Dinheiro, Id, Percentual, Periodo, Quantidade};
use cardeal_modkit::Consulta;
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
#[cfg(feature = "sqlite")]
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

#[cfg(feature = "sqlite")]
use cardeal_kernel::Resultado;

/// O rendimento das OS faturadas no período (a data do faturamento).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct RendimentoDasOrdens {
    /// O período (inclusive).
    pub periodo: Periodo,
}

/// Uma OS do relatório.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RendimentoDaOs {
    /// A OS.
    pub id: Id,
    /// O número.
    pub numero: u64,
    /// O dia em que foi faturada.
    pub faturada_em: Data,
    /// O cliente.
    pub cliente: String,
    /// O aparelho.
    pub equipamento: String,
    /// O técnico responsável.
    #[serde(default)]
    pub tecnico: Option<Id>,
    /// Dias corridos da abertura ao faturamento (o tempo de atendimento).
    #[serde(default)]
    pub dias_de_atendimento: u32,
    /// Receita das peças (preço × quantidade; a de garantia é zero).
    pub receita_pecas: Dinheiro,
    /// Custo das peças (o custo em que saíram do estoque).
    pub custo_pecas: Dinheiro,
    /// Receita da mão de obra.
    pub receita_mao_de_obra: Dinheiro,
    /// Custo da mão de obra apontada (horas × custo-hora).
    pub custo_mao_de_obra: Dinheiro,
    /// Houve tempo apontado de técnico sem custo-hora (ficou fora do custo).
    pub mao_de_obra_sem_custo: bool,
    /// Peça cobrada que saiu do estoque sem custo (entrada sem nota) — o lucro dela está inflado.
    pub peca_sem_custo: bool,
    /// Encargos sobre a receita (imposto, comissão, taxa, operação).
    pub encargos: Dinheiro,
    /// Os custos internos (o que o cliente não vê, [`crate::custo_interno`]).
    #[serde(default)]
    pub custos_internos: Dinheiro,
    /// O custo líquido das peças trocadas na garantia (trocadas − recuperado do fornecedor).
    #[serde(default)]
    pub custo_garantia: Dinheiro,
}

impl RendimentoDaOs {
    /// Receita total.
    #[must_use]
    pub fn receita(&self) -> Dinheiro {
        self.receita_pecas + self.receita_mao_de_obra
    }

    /// Custo direto (peças + mão de obra + custos internos + garantia).
    #[must_use]
    pub fn custo(&self) -> Dinheiro {
        self.custo_pecas + self.custo_mao_de_obra + self.custos_internos + self.custo_garantia
    }

    /// Lucro bruto: receita − custo direto.
    #[must_use]
    pub fn lucro_bruto(&self) -> Dinheiro {
        self.receita() - self.custo()
    }

    /// Lucro líquido: o bruto − os encargos.
    #[must_use]
    pub fn lucro(&self) -> Dinheiro {
        self.lucro_bruto() - self.encargos
    }

    /// A margem líquida sobre a receita.
    #[must_use]
    pub fn margem(&self) -> Option<Percentual> {
        margem(self.lucro(), self.receita())
    }

    /// O markup das peças (preço ÷ custo), como multiplicador.
    #[must_use]
    pub fn markup_pecas(&self) -> Option<Percentual> {
        markup(self.receita_pecas, self.custo_pecas)
    }
}

/// Uma peça (produto) do relatório.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RendimentoDaPeca {
    /// O produto.
    pub produto: Id,
    /// O nome.
    pub nome: String,
    /// Quantas saíram nas OS do período.
    pub quantidade: Quantidade,
    /// Receita.
    pub receita: Dinheiro,
    /// Custo (o de saída do estoque).
    pub custo: Dinheiro,
    /// O custo unitário da última nota de compra (`None`: nunca entrou por nota).
    pub ultimo_custo_de_compra: Option<Dinheiro>,
}

impl RendimentoDaPeca {
    /// Lucro (receita − custo).
    #[must_use]
    pub fn lucro(&self) -> Dinheiro {
        self.receita - self.custo
    }

    /// O markup realizado (preço ÷ custo).
    #[must_use]
    pub fn markup(&self) -> Option<Percentual> {
        markup(self.receita, self.custo)
    }
}

/// As somas do período.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TotaisDoRendimento {
    /// Quantas OS.
    pub ordens: u32,
    /// Receita das peças.
    pub receita_pecas: Dinheiro,
    /// Custo das peças.
    pub custo_pecas: Dinheiro,
    /// Receita da mão de obra.
    pub receita_mao_de_obra: Dinheiro,
    /// Custo da mão de obra.
    pub custo_mao_de_obra: Dinheiro,
    /// Encargos.
    pub encargos: Dinheiro,
    /// Os custos internos.
    #[serde(default)]
    pub custos_internos: Dinheiro,
    /// O custo líquido das peças trocadas nas garantias.
    #[serde(default)]
    pub custo_garantia: Dinheiro,
}

impl TotaisDoRendimento {
    /// Receita total.
    #[must_use]
    pub fn receita(&self) -> Dinheiro {
        self.receita_pecas + self.receita_mao_de_obra
    }

    /// Lucro bruto.
    #[must_use]
    pub fn lucro_bruto(&self) -> Dinheiro {
        self.receita()
            - self.custo_pecas
            - self.custo_mao_de_obra
            - self.custos_internos
            - self.custo_garantia
    }

    /// Lucro líquido.
    #[must_use]
    pub fn lucro(&self) -> Dinheiro {
        self.lucro_bruto() - self.encargos
    }

    /// A margem líquida.
    #[must_use]
    pub fn margem(&self) -> Option<Percentual> {
        margem(self.lucro(), self.receita())
    }

    /// O markup das peças.
    #[must_use]
    pub fn markup_pecas(&self) -> Option<Percentual> {
        markup(self.receita_pecas, self.custo_pecas)
    }

    /// O ticket médio (receita por OS).
    #[must_use]
    pub fn ticket_medio(&self) -> Option<Dinheiro> {
        (self.ordens > 0)
            .then(|| Dinheiro::centavos(self.receita().em_centavos() / i64::from(self.ordens)))
    }
}

/// O relatório.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RendimentoDoPeriodo {
    /// As OS, da mais recente para a mais antiga.
    pub ordens: Vec<RendimentoDaOs>,
    /// As peças, da que mais lucrou para a que menos.
    pub pecas: Vec<RendimentoDaPeca>,
    /// As somas.
    pub totais: TotaisDoRendimento,
    /// O percentual de encargos aplicado sobre a receita.
    pub encargos_pct: Percentual,
    /// Os custos internos do período somados por categoria (a maior primeiro).
    #[serde(default)]
    pub custos_internos_por_categoria: Vec<(crate::CategoriaCustoInterno, Dinheiro)>,
}

/// Lucro ÷ receita.
fn margem(lucro: Dinheiro, receita: Dinheiro) -> Option<Percentual> {
    receita
        .e_positivo()
        .then(|| Percentual::da_razao(lucro.em_centavos(), receita.em_centavos()))
}

/// Preço ÷ custo, como percentual (250% = markup 2,5).
fn markup(receita: Dinheiro, custo: Dinheiro) -> Option<Percentual> {
    custo
        .e_positivo()
        .then(|| Percentual::da_razao(receita.em_centavos(), custo.em_centavos()))
}

impl Consulta for RendimentoDasOrdens {
    type Saida = RendimentoDoPeriodo;
    const PERMISSAO: &'static str = "os.margem.ver";

    #[cfg(feature = "sqlite")]
    #[allow(clippy::too_many_lines)]
    fn executar(self, ctx: &Ctx, conexao: &Connection) -> Resultado<Self::Saida> {
        use cardeal_kernel::{Arredondamento, Hora, Instante};
        use rusqlite::OptionalExtension;

        use super::margem::{segundos_por_tecnico, tabela_custo_hora};
        use super::{blob, id_de, itens_mao_de_obra_da_ordem, itens_peca_da_ordem, persist};

        let inicio = |d| Instante::de_data_hora(d, Hora::MEIA_NOITE, ctx.fuso).em_micros();
        let (de, ate) = (
            inicio(self.periodo.de),
            inicio(self.periodo.ate.mais_dias(1)),
        );
        let mut stmt = conexao
            .prepare(
                "SELECT o.id, o.numero, o.cliente, o.equipamento,
                        (SELECT MAX(h.momento) FROM os_historico h
                         WHERE h.ordem_servico = o.id AND h.estado = 'Faturada') AS faturada,
                        o.tecnico_responsavel, o.data_abertura
                 FROM os_ordem_servico o
                 WHERE o.empresa = ?1 AND o.estado = 'Faturada' AND faturada BETWEEN ?2 AND ?3 - 1
                 ORDER BY faturada DESC",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map(rusqlite::params![blob(ctx.empresa), de, ate], |r| {
                Ok((
                    id_de(r.get::<_, Vec<u8>>(0)?),
                    r.get::<_, i64>(1)?,
                    id_de(r.get::<_, Vec<u8>>(2)?),
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                    id_de(r.get::<_, Vec<u8>>(5)?),
                    r.get::<_, i64>(6)?,
                ))
            })
            .map_err(persist)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)?;

        let encargos = mod_estoque::encargos_da_empresa(conexao, ctx)?.total();
        let tabela = tabela_custo_hora(conexao, ctx.empresa)?;
        let clientes: Vec<Id> = linhas.iter().map(|l| l.2).collect();
        let nomes = mod_clientes::nomes_das_pessoas(conexao, &clientes)?;

        let mut relatorio = RendimentoDoPeriodo {
            encargos_pct: encargos,
            ..RendimentoDoPeriodo::default()
        };
        let mut por_peca: BTreeMap<Id, (Quantidade, Dinheiro, Dinheiro)> = BTreeMap::new();
        let mut por_categoria: BTreeMap<crate::CategoriaCustoInterno, Dinheiro> = BTreeMap::new();
        for (id, numero, cliente, equipamento, faturada, tecnico, aberta) in linhas {
            let faturada_em = Instante::de_micros(faturada).data(ctx.fuso);
            let mut os = RendimentoDaOs {
                id,
                numero: u64::try_from(numero).unwrap_or_default(),
                faturada_em,
                cliente: nomes.get(&cliente).cloned().unwrap_or_default(),
                equipamento,
                tecnico: Some(tecnico),
                dias_de_atendimento: u32::try_from(i64::from(faturada_em.em_dias()) - aberta)
                    .unwrap_or_default(),
                receita_pecas: Dinheiro::ZERO,
                custo_pecas: Dinheiro::ZERO,
                receita_mao_de_obra: Dinheiro::ZERO,
                custo_mao_de_obra: Dinheiro::ZERO,
                mao_de_obra_sem_custo: false,
                peca_sem_custo: false,
                encargos: Dinheiro::ZERO,
                custos_internos: Dinheiro::ZERO,
                custo_garantia: crate::garantia::custo_pecas_da_garantia(conexao, ctx.empresa, id)?,
            };
            for c in crate::custo_interno::custos_internos(conexao, ctx.empresa, id)? {
                os.custos_internos += c.valor;
                *por_categoria.entry(c.categoria).or_insert(Dinheiro::ZERO) += c.valor;
            }
            for p in itens_peca_da_ordem(conexao, id)? {
                if p.estornada {
                    continue;
                }
                let receita = p.total_cobrado();
                let custo = p.total_custo();
                os.receita_pecas += receita;
                os.custo_pecas += custo;
                os.peca_sem_custo |= p.aplicada && receita.e_positivo() && !custo.e_positivo();
                let e = por_peca.entry(p.produto).or_insert((
                    Quantidade::ZERO,
                    Dinheiro::ZERO,
                    Dinheiro::ZERO,
                ));
                e.0 += p.quantidade;
                e.1 += receita;
                e.2 += custo;
            }
            for m in itens_mao_de_obra_da_ordem(conexao, id)? {
                os.receita_mao_de_obra += m.valor;
            }
            (os.custo_mao_de_obra, os.mao_de_obra_sem_custo) =
                tabela.custo_apontado(&segundos_por_tecnico(conexao, id)?);
            os.encargos = os.receita().aplicar(encargos, Arredondamento::MeioAcima);

            let t = &mut relatorio.totais;
            t.ordens += 1;
            t.receita_pecas += os.receita_pecas;
            t.custo_pecas += os.custo_pecas;
            t.receita_mao_de_obra += os.receita_mao_de_obra;
            t.custo_mao_de_obra += os.custo_mao_de_obra;
            t.encargos += os.encargos;
            t.custos_internos += os.custos_internos;
            t.custo_garantia += os.custo_garantia;
            relatorio.ordens.push(os);
        }
        relatorio.custos_internos_por_categoria = por_categoria.into_iter().collect();
        relatorio
            .custos_internos_por_categoria
            .sort_by_key(|a| std::cmp::Reverse(a.1));

        let mut nome = conexao
            .prepare_cached("SELECT nome FROM estoque_produto WHERE id = ?1")
            .map_err(persist)?;
        let mut ultima_compra = conexao
            .prepare_cached(
                "SELECT custo_unitario FROM estoque_movimento
                 WHERE produto = ?1 AND empresa = ?2 AND tipo = 'Entrada'
                   AND origem_modulo = 'compras' AND custo_unitario > 0
                 ORDER BY criado_em DESC, id DESC LIMIT 1",
            )
            .map_err(persist)?;
        for (produto, (quantidade, receita, custo)) in por_peca {
            let ultimo: Option<i64> = ultima_compra
                .query_row(rusqlite::params![blob(produto), blob(ctx.empresa)], |r| {
                    r.get(0)
                })
                .optional()
                .map_err(persist)?;
            relatorio.pecas.push(RendimentoDaPeca {
                produto,
                nome: nome
                    .query_row([blob(produto)], |r| r.get::<_, String>(0))
                    .optional()
                    .map_err(persist)?
                    .unwrap_or_default(),
                quantidade,
                receita,
                custo,
                ultimo_custo_de_compra: ultimo.map(|c| {
                    Dinheiro::de_total(
                        Quantidade::unidades(1),
                        cardeal_kernel::Preco::interna(c),
                        Arredondamento::MeioAcima,
                    )
                }),
            });
        }
        relatorio
            .pecas
            .sort_by(|a, b| b.lucro().cmp(&a.lucro()).then(a.nome.cmp(&b.nome)));
        Ok(relatorio)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn somas_margem_markup_e_ticket() {
        let os = RendimentoDaOs {
            id: Id::novo(),
            numero: 1,
            faturada_em: Data::de_dias(20_000),
            cliente: "Ana".into(),
            equipamento: "Celular".into(),
            tecnico: None,
            dias_de_atendimento: 3,
            receita_pecas: Dinheiro::reais(300),
            custo_pecas: Dinheiro::reais(100),
            receita_mao_de_obra: Dinheiro::reais(100),
            custo_mao_de_obra: Dinheiro::reais(20),
            mao_de_obra_sem_custo: false,
            peca_sem_custo: false,
            encargos: Dinheiro::reais(40),
            custos_internos: Dinheiro::ZERO,
            custo_garantia: Dinheiro::ZERO,
        };
        assert_eq!(os.receita(), Dinheiro::reais(400));
        assert_eq!(os.lucro_bruto(), Dinheiro::reais(280));
        assert_eq!(os.lucro(), Dinheiro::reais(240));
        assert_eq!(os.margem(), Some(Percentual::de_str("60").unwrap()));
        assert_eq!(os.markup_pecas(), Some(Percentual::de_str("300").unwrap()));
        let t = TotaisDoRendimento {
            ordens: 2,
            receita_pecas: Dinheiro::reais(300),
            receita_mao_de_obra: Dinheiro::reais(100),
            ..TotaisDoRendimento::default()
        };
        assert_eq!(t.ticket_medio(), Some(Dinheiro::reais(200)));
        assert_eq!(t.markup_pecas(), None, "sem custo, sem markup");
        assert_eq!(TotaisDoRendimento::default().margem(), None);
        let com_interno = RendimentoDaOs {
            custos_internos: Dinheiro::reais(30),
            ..os
        };
        assert_eq!(com_interno.custo(), Dinheiro::reais(150));
        assert_eq!(
            com_interno.lucro(),
            Dinheiro::reais(210),
            "o custo interno sai do lucro"
        );
    }
}
