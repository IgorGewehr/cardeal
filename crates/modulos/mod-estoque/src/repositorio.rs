//! Todo o SQL do módulo de estoque (`docs/15-convencoes-codigo.md` §5): um único lugar com
//! strings SQL, sempre colunas explícitas, sempre parâmetros posicionais.
//!
//! [`RepositorioEstoque`] grava e lê `estoque_grupo_produto`/`estoque_unidade`/
//! `estoque_produto`/`estoque_local`/`estoque_saldo_local`/`estoque_movimento` sobre a
//! [`UnidadeDeTrabalho`](cardeal_storage::UnidadeDeTrabalho) do escritor único — mesmo
//! padrão do `RepositorioFinanceiro`.

use cardeal_kernel::{
    CodigoErro, Data, Dinheiro, Erro, Id, Instante, Preco, Quantidade, Resultado, Versao,
};
use cardeal_storage::UnidadeDeTrabalho;
use rusqlite::{params, Connection, OptionalExtension};

use crate::aparelho_origem::AparelhoOrigem;
use crate::produto::{EstadoLote, Lote, OrigemLote, Produto, Unidade};
use crate::saldo::{Movimento, SaldoLocal, TipoMovimento};

#[allow(clippy::needless_pass_by_value)] // usado como `.map_err(persist)`
pub(crate) fn persist(e: rusqlite::Error) -> Erro {
    Erro::novo(CodigoErro::FALHA_INTERNA, format!("estoque/SQL: {e}"))
}

pub(crate) fn blob(id: Id) -> Vec<u8> {
    id.em_bytes().to_vec()
}

fn blob_opt(id: Option<Id>) -> Option<Vec<u8>> {
    id.map(blob)
}

/// Sentinela de blob vazio para "sem variação" — mantém `UNIQUE(produto, variacao, local)`
/// estável, porque SQLite trata `NULL` como distinto em toda comparação.
fn variacao_blob(id: Option<Id>) -> Vec<u8> {
    id.map_or_else(Vec::new, |v| v.em_bytes().to_vec())
}

fn variacao_de(bytes: Vec<u8>) -> Option<Id> {
    if bytes.is_empty() {
        None
    } else {
        Some(id_de(bytes))
    }
}

pub(crate) fn id_de(bytes: Vec<u8>) -> Id {
    <[u8; 16]>::try_from(bytes).map_or(Id::NULO, Id::de_bytes)
}

fn versao_de(n: i64) -> Versao {
    Versao::nova(u64::try_from(n).unwrap_or(1))
}

fn versao_i64(v: Versao) -> i64 {
    i64::try_from(v.numero()).unwrap_or(i64::MAX)
}

fn tipo_movimento_txt(t: TipoMovimento) -> &'static str {
    match t {
        TipoMovimento::Entrada => "Entrada",
        TipoMovimento::Saida => "Saida",
        TipoMovimento::TransferenciaSaida => "TransferenciaSaida",
        TipoMovimento::TransferenciaEntrada => "TransferenciaEntrada",
        TipoMovimento::AjustePositivo => "AjustePositivo",
        TipoMovimento::AjusteNegativo => "AjusteNegativo",
        TipoMovimento::Reserva => "Reserva",
        TipoMovimento::LiberacaoReserva => "LiberacaoReserva",
        TipoMovimento::Producao => "Producao",
        TipoMovimento::Perda => "Perda",
    }
}

/// Grava e lê grupos, unidades, produtos, locais, saldos e movimentos do estoque.
pub struct RepositorioEstoque<'a, 'b> {
    uow: &'a mut UnidadeDeTrabalho<'b>,
}

impl<'a, 'b> RepositorioEstoque<'a, 'b> {
    /// Cria o repositório sobre a unidade de trabalho corrente.
    pub fn novo(uow: &'a mut UnidadeDeTrabalho<'b>) -> Self {
        Self { uow }
    }

    pub(crate) fn conn(&self) -> &Connection {
        self.uow.conexao()
    }

    /// Cria um grupo de produto (fatia mínima: sem perfil tributário ainda).
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite (inclusive código duplicado).
    pub fn inserir_grupo_produto(
        &mut self,
        empresa: Id,
        id: Id,
        codigo: &str,
        nome: &str,
        pai: Option<Id>,
    ) -> Resultado<()> {
        self.conn()
            .execute(
                "INSERT INTO estoque_grupo_produto (id, empresa, codigo, nome, pai, versao)
                 VALUES (?1,?2,?3,?4,?5,1)",
                params![blob(id), blob(empresa), codigo, nome, blob_opt(pai)],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Todos os nós (id, pai) da árvore de grupos da empresa — o insumo de
    /// [`crate::hierarquia::Arvore`].
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn nos_dos_grupos(&self, empresa: Id) -> Resultado<Vec<crate::hierarquia::NoGrupo>> {
        let mut stmt = self
            .conn()
            .prepare("SELECT id, pai FROM estoque_grupo_produto WHERE empresa = ?1")
            .map_err(persist)?;
        let linhas = stmt
            .query_map([blob(empresa)], |r| {
                Ok(crate::hierarquia::NoGrupo {
                    id: id_de(r.get::<_, Vec<u8>>(0)?),
                    pai: r.get::<_, Option<Vec<u8>>>(1)?.map(id_de),
                })
            })
            .map_err(persist)?;
        linhas
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }

    /// Renomeia um grupo (e, se informado, troca o código). `false` se o grupo não existe.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite (inclusive código duplicado).
    pub fn renomear_grupo(
        &mut self,
        empresa: Id,
        grupo: Id,
        codigo: &str,
        nome: &str,
    ) -> Resultado<bool> {
        let n = self
            .conn()
            .execute(
                "UPDATE estoque_grupo_produto SET codigo = ?3, nome = ?4, versao = versao + 1
                 WHERE empresa = ?1 AND id = ?2",
                params![blob(empresa), blob(grupo), codigo, nome],
            )
            .map_err(persist)?;
        Ok(n > 0)
    }

    /// Troca o pai de um grupo. A validação de profundidade/ciclo é do comando.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn mover_grupo(&mut self, empresa: Id, grupo: Id, novo_pai: Option<Id>) -> Resultado<()> {
        self.conn()
            .execute(
                "UPDATE estoque_grupo_produto SET pai = ?3, versao = versao + 1
                 WHERE empresa = ?1 AND id = ?2",
                params![blob(empresa), blob(grupo), blob_opt(novo_pai)],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Passa os produtos para outro grupo; devolve quantos mudaram.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn mover_produtos_de_grupo(
        &mut self,
        empresa: Id,
        produtos: &[Id],
        grupo: Id,
    ) -> Resultado<usize> {
        let mut total = 0;
        for p in produtos {
            total += self
                .conn()
                .execute(
                    "UPDATE estoque_produto SET grupo_produto = ?3, versao = versao + 1
                     WHERE empresa = ?1 AND id = ?2 AND grupo_produto <> ?3",
                    params![blob(empresa), blob(*p), blob(grupo)],
                )
                .map_err(persist)?;
        }
        Ok(total)
    }

    /// O grupo existe na empresa?
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn grupo_existe(&self, empresa: Id, grupo: Id) -> Resultado<bool> {
        self.conn()
            .query_row(
                "SELECT 1 FROM estoque_grupo_produto WHERE empresa = ?1 AND id = ?2",
                params![blob(empresa), blob(grupo)],
                |_| Ok(()),
            )
            .optional()
            .map(|o| o.is_some())
            .map_err(persist)
    }

    /// Cria uma unidade de medida.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite (inclusive sigla duplicada).
    pub fn inserir_unidade(&mut self, u: &Unidade) -> Resultado<()> {
        self.conn()
            .execute(
                "INSERT INTO estoque_unidade (id, empresa, sigla, nome, fracionavel)
                 VALUES (?1,?2,?3,?4,?5)",
                params![
                    blob(u.id),
                    blob(u.empresa),
                    u.sigla,
                    u.nome,
                    i64::from(u.fracionavel),
                ],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Grava um produto recém-criado.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn inserir_produto(&mut self, p: &Produto) -> Resultado<()> {
        self.conn()
            .execute(
                "INSERT INTO estoque_produto
                   (id, empresa, grupo_produto, nome, ncm, cest, codigo_barras, fabricante,
                    codigo_fabricante, categoria_tecnica, especificacao_tecnica,
                    compatibilidade, garantia_fornecedor_dias, localizacao_fisica,
                    controla_grade, controla_lote, controla_validade, unidade_padrao,
                    ponto_pedido, estoque_minimo, estoque_maximo, ativo, versao)
                 VALUES
                   (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,
                    ?22,?23)",
                params![
                    blob(p.id),
                    blob(p.empresa),
                    blob(p.grupo_produto),
                    p.nome,
                    p.ncm,
                    p.cest,
                    p.codigo_barras,
                    p.fabricante,
                    p.codigo_fabricante,
                    p.categoria_tecnica,
                    p.especificacao_tecnica,
                    p.compatibilidade,
                    p.garantia_fornecedor_dias.map(i64::from),
                    p.localizacao_fisica,
                    i64::from(p.controla_grade),
                    i64::from(p.controla_lote),
                    i64::from(p.controla_validade),
                    blob(p.unidade_padrao),
                    p.ponto_pedido.map(Quantidade::unidades_internas),
                    p.estoque_minimo.map(Quantidade::unidades_internas),
                    p.estoque_maximo.map(Quantidade::unidades_internas),
                    i64::from(p.ativo),
                    versao_i64(p.versao),
                ],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Regrava só os detalhes técnicos de um produto já cadastrado (fabricante, MPN,
    /// categoria, especificação, compatibilidade, garantia do fornecedor, localização
    /// física) — nome/NCM/código de barras continuam sem comando de edição nesta fatia.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn atualizar_detalhes_tecnicos(&mut self, p: &Produto) -> Resultado<()> {
        self.conn()
            .execute(
                "UPDATE estoque_produto
                 SET fabricante = ?2, codigo_fabricante = ?3, categoria_tecnica = ?4,
                     especificacao_tecnica = ?5, compatibilidade = ?6,
                     garantia_fornecedor_dias = ?7, localizacao_fisica = ?8
                 WHERE id = ?1",
                params![
                    blob(p.id),
                    p.fabricante,
                    p.codigo_fabricante,
                    p.categoria_tecnica,
                    p.especificacao_tecnica,
                    p.compatibilidade,
                    p.garantia_fornecedor_dias.map(i64::from),
                    p.localizacao_fisica,
                ],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Regrava só o ponto de pedido e o estoque mínimo de um produto já cadastrado —
    /// o gatilho de reposição (`Produto::abaixo_do_ponto`).
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn atualizar_ponto_pedido(&mut self, p: &Produto) -> Resultado<()> {
        self.conn()
            .execute(
                "UPDATE estoque_produto SET ponto_pedido = ?2, estoque_minimo = ?3 WHERE id = ?1",
                params![
                    blob(p.id),
                    p.ponto_pedido.map(Quantidade::unidades_internas),
                    p.estoque_minimo.map(Quantidade::unidades_internas),
                ],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Ativa ou desativa um produto — desativado some das consultas padrão (que já filtram
    /// `ativo = 1`), mas saldo, lotes e histórico continuam intactos; reversível a qualquer
    /// momento.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn atualizar_ativo(&mut self, produto: Id, ativo: bool) -> Resultado<()> {
        self.conn()
            .execute(
                "UPDATE estoque_produto SET ativo = ?2 WHERE id = ?1",
                params![blob(produto), i64::from(ativo)],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Busca um produto pelo id. `Ok(None)` = não existe.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn buscar_produto(&self, id: Id) -> Resultado<Option<Produto>> {
        self.conn()
            .query_row(
                "SELECT id, empresa, grupo_produto, nome, ncm, cest, codigo_barras, fabricante,
                        codigo_fabricante, categoria_tecnica, especificacao_tecnica,
                        compatibilidade, garantia_fornecedor_dias, localizacao_fisica,
                        controla_grade, controla_lote, controla_validade, unidade_padrao,
                        ponto_pedido, estoque_minimo, estoque_maximo, ativo, versao
                 FROM estoque_produto WHERE id = ?1 AND empresa = ?2",
                [blob(id), blob(self.uow.organizacao())],
                produto_de_linha,
            )
            .optional()
            .map_err(persist)
    }

    /// Busca um produto pelo código de barras — o que sustenta o bipe no balcão/PDV.
    /// `Ok(None)` = não existe (ou nenhum produto tem esse código cadastrado).
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn buscar_produto_por_codigo_barras(
        &self,
        empresa: Id,
        codigo_barras: &str,
    ) -> Resultado<Option<Produto>> {
        crate::consultas::produto_por_codigo_barras(self.conn(), empresa, codigo_barras)
    }

    /// Cria um local de estoque.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn inserir_local(&mut self, empresa: Id, id: Id, nome: &str, tipo: &str) -> Resultado<()> {
        self.conn()
            .execute(
                "INSERT INTO estoque_local (id, empresa, nome, tipo, ativo)
                 VALUES (?1,?2,?3,?4,1)",
                params![blob(id), blob(empresa), nome, tipo],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Produtos ativos da empresa com o NCM informado — `(id, nome)`, usado por
    /// `mod-compras` na etapa de casamento por NCM + similaridade de descrição
    /// (`docs/modulos/compras.md` §5). Consulta pública, não SQL cru de outro módulo
    /// (`docs/contratos-internos.md` §7 regra 2) — o dono da tabela expõe a leitura. Inclui os
    /// produtos com NCM ainda pendente (peça cadastrada às pressas): a descrição decide, e o
    /// casamento continua só uma sugestão até alguém confirmar.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn produtos_por_ncm(&self, empresa: Id, ncm: &str) -> Resultado<Vec<(Id, String)>> {
        let mut stmt = self
            .conn()
            .prepare(
                "SELECT id, nome FROM estoque_produto
                 WHERE empresa = ?1 AND (ncm = ?2 OR ncm = '') AND ativo = 1",
            )
            .map_err(persist)?;
        let linhas = stmt
            .query_map(params![blob(empresa), ncm], |r| {
                Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?))
            })
            .map_err(persist)?;
        linhas
            .map(|l| l.map(|(id, nome)| (id_de(id), nome)))
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(persist)
    }

    /// Busca o saldo de um produto (sem variação) num local. `Ok(None)` = ainda não existe
    /// (o chamador cria um saldo zerado nesse caso).
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn buscar_saldo(&self, produto: Id, local: Id) -> Resultado<Option<SaldoLocal>> {
        self.conn()
            .query_row(
                "SELECT id, empresa, produto, variacao, local, quantidade_disponivel,
                        quantidade_reservada, custo_medio, atualizado_em, versao
                 FROM estoque_saldo_local WHERE produto = ?1 AND variacao = ?2 AND local = ?3",
                params![blob(produto), variacao_blob(None), blob(local)],
                saldo_de_linha,
            )
            .optional()
            .map_err(persist)
    }

    /// Grava um saldo recém-criado (primeiro movimento do produto naquele local).
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn inserir_saldo(&mut self, s: &SaldoLocal) -> Resultado<()> {
        self.conn()
            .execute(
                "INSERT INTO estoque_saldo_local
                   (id, empresa, produto, variacao, local, quantidade_disponivel,
                    quantidade_reservada, custo_medio, atualizado_em, versao)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![
                    blob(s.id),
                    blob(s.empresa),
                    blob(s.produto),
                    variacao_blob(s.variacao),
                    blob(s.local),
                    s.quantidade_disponivel.unidades_internas(),
                    s.quantidade_reservada.unidades_internas(),
                    s.custo_medio.unidades_internas(),
                    s.atualizado_em.em_micros(),
                    versao_i64(s.versao),
                ],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Regrava um saldo existente após uma entrada/saída/ajuste.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn atualizar_saldo(&mut self, s: &SaldoLocal) -> Resultado<()> {
        self.conn()
            .execute(
                "UPDATE estoque_saldo_local
                 SET quantidade_disponivel = ?2, quantidade_reservada = ?3, custo_medio = ?4,
                     atualizado_em = ?5, versao = ?6
                 WHERE id = ?1",
                params![
                    blob(s.id),
                    s.quantidade_disponivel.unidades_internas(),
                    s.quantidade_reservada.unidades_internas(),
                    s.custo_medio.unidades_internas(),
                    s.atualizado_em.em_micros(),
                    versao_i64(s.versao),
                ],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Grava um movimento de estoque.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn inserir_movimento(&mut self, m: &Movimento) -> Resultado<()> {
        self.conn()
            .execute(
                "INSERT INTO estoque_movimento
                   (id, empresa, produto, variacao, local, tipo, quantidade, custo_unitario,
                    lote, origem_modulo, origem_id, lancamento, criado_em, criado_por)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
                params![
                    blob(m.id),
                    blob(m.empresa),
                    blob(m.produto),
                    variacao_blob(m.variacao),
                    blob(m.local),
                    tipo_movimento_txt(m.tipo),
                    m.quantidade.unidades_internas(),
                    m.custo_unitario.map(Preco::unidades_internas),
                    blob_opt(m.lote),
                    m.origem_modulo,
                    blob_opt(m.origem_id),
                    blob_opt(m.lancamento),
                    m.criado_em.em_micros(),
                    blob(m.criado_por),
                ],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Grava um aparelho de origem (trade-in) recém-cadastrado.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn inserir_aparelho_origem(&mut self, a: &AparelhoOrigem) -> Resultado<()> {
        self.conn()
            .execute(
                "INSERT INTO estoque_aparelho_origem
                   (id, empresa, descricao, identificador, custo_aquisicao, adquirido_em,
                    fornecedor, observacoes)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
                params![
                    blob(a.id),
                    blob(a.empresa),
                    a.descricao,
                    a.identificador,
                    a.custo_aquisicao.em_centavos(),
                    i64::from(a.adquirido_em.em_dias()),
                    blob_opt(a.fornecedor),
                    a.observacoes,
                ],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Busca um aparelho de origem pelo id. `Ok(None)` = não existe.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn buscar_aparelho_origem(&self, id: Id) -> Resultado<Option<AparelhoOrigem>> {
        crate::consultas::buscar_aparelho_origem(self.conn(), id)
    }

    /// Grava um lote/peça rastreável recém-criado (por uma entrada com código).
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite (inclusive código duplicado na empresa).
    pub fn inserir_lote(&mut self, l: &Lote) -> Resultado<()> {
        self.conn()
            .execute(
                "INSERT INTO estoque_lote
                   (id, empresa, produto, local, codigo, origem, fornecedor, aparelho_origem,
                    fabricacao, validade, quantidade_inicial, custo_unitario, estado, criado_em)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
                params![
                    blob(l.id),
                    blob(l.empresa),
                    blob(l.produto),
                    blob(l.local),
                    l.codigo,
                    origem_lote_txt(l.origem),
                    blob_opt(l.fornecedor),
                    blob_opt(l.aparelho_origem),
                    l.fabricacao.map(|d| i64::from(d.em_dias())),
                    l.validade.map(|d| i64::from(d.em_dias())),
                    l.quantidade_inicial.unidades_internas(),
                    l.custo_unitario.unidades_internas(),
                    estado_lote_txt(l.estado),
                    l.criado_em.em_micros(),
                ],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Busca um lote pelo id. `Ok(None)` = não existe.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn buscar_lote(&self, id: Id) -> Resultado<Option<Lote>> {
        crate::consultas::buscar_lote(self.conn(), self.uow.empresa(), id)
    }

    /// Busca um lote pelo código digitado — o que sustenta a busca pelo post-it colado na
    /// peça. Único por empresa (não só por produto): o técnico digita sem saber de antemão a
    /// qual produto o código pertence.
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn buscar_lote_por_codigo(&self, empresa: Id, codigo: &str) -> Resultado<Option<Lote>> {
        crate::consultas::buscar_lote_por_codigo(self.conn(), empresa, codigo)
    }

    /// A quantidade ainda disponível de um lote específico — a soma das entradas menos as
    /// saídas registradas com este `lote` em `estoque_movimento` (o log é a própria fonte da
    /// verdade; não há coluna de saldo redundante no lote).
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn saldo_do_lote(&self, lote: Id) -> Resultado<Quantidade> {
        crate::consultas::saldo_do_lote(self.conn(), lote)
    }

    /// Regrava o estado de um lote (ex.: `Esgotado` depois de um consumo que zerou o saldo).
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn atualizar_estado_lote(&mut self, id: Id, estado: EstadoLote) -> Resultado<()> {
        self.conn()
            .execute(
                "UPDATE estoque_lote SET estado = ?2 WHERE id = ?1",
                params![blob(id), estado_lote_txt(estado)],
            )
            .map_err(persist)?;
        Ok(())
    }

    /// Os movimentos de um lote específico, mais recente primeiro — o histórico técnico
    /// completo da peça (entrada, e em qual OS/aparelho saiu, quando).
    ///
    /// # Errors
    /// [`CodigoErro::FALHA_INTERNA`] em erro do SQLite.
    pub fn movimentos_do_lote(&self, lote: Id) -> Resultado<Vec<Movimento>> {
        crate::consultas::movimentos_do_lote(self.conn(), lote)
    }
}

pub(crate) fn origem_lote_txt(o: OrigemLote) -> &'static str {
    match o {
        OrigemLote::Compra => "Compra",
        OrigemLote::AparelhoUsado => "AparelhoUsado",
    }
}

fn origem_lote_de(s: &str) -> OrigemLote {
    match s {
        "AparelhoUsado" => OrigemLote::AparelhoUsado,
        _ => OrigemLote::Compra,
    }
}

pub(crate) fn estado_lote_txt(e: EstadoLote) -> &'static str {
    match e {
        EstadoLote::Ativo => "Ativo",
        EstadoLote::Vencido => "Vencido",
        EstadoLote::Esgotado => "Esgotado",
    }
}

fn estado_lote_de(s: &str) -> EstadoLote {
    match s {
        "Vencido" => EstadoLote::Vencido,
        "Esgotado" => EstadoLote::Esgotado,
        _ => EstadoLote::Ativo,
    }
}

pub(crate) fn aparelho_origem_de_linha(r: &rusqlite::Row<'_>) -> rusqlite::Result<AparelhoOrigem> {
    Ok(AparelhoOrigem {
        id: id_de(r.get::<_, Vec<u8>>(0)?),
        empresa: id_de(r.get::<_, Vec<u8>>(1)?),
        descricao: r.get(2)?,
        identificador: r.get::<_, Option<String>>(3)?,
        custo_aquisicao: Dinheiro::centavos(r.get::<_, i64>(4)?),
        adquirido_em: Data::de_dias(i32::try_from(r.get::<_, i64>(5)?).unwrap_or(0)),
        fornecedor: r.get::<_, Option<Vec<u8>>>(6)?.map(id_de),
        observacoes: r.get::<_, Option<String>>(7)?,
    })
}

pub(crate) fn lote_de_linha(r: &rusqlite::Row<'_>) -> rusqlite::Result<Lote> {
    Ok(Lote {
        id: id_de(r.get::<_, Vec<u8>>(0)?),
        empresa: id_de(r.get::<_, Vec<u8>>(1)?),
        produto: id_de(r.get::<_, Vec<u8>>(2)?),
        local: id_de(r.get::<_, Vec<u8>>(3)?),
        codigo: r.get(4)?,
        origem: origem_lote_de(&r.get::<_, String>(5)?),
        fornecedor: r.get::<_, Option<Vec<u8>>>(6)?.map(id_de),
        aparelho_origem: r.get::<_, Option<Vec<u8>>>(7)?.map(id_de),
        fabricacao: r
            .get::<_, Option<i64>>(8)?
            .map(|d| Data::de_dias(i32::try_from(d).unwrap_or(0))),
        validade: r
            .get::<_, Option<i64>>(9)?
            .map(|d| Data::de_dias(i32::try_from(d).unwrap_or(0))),
        quantidade_inicial: Quantidade::interna(r.get::<_, i64>(10)?),
        custo_unitario: Preco::interna(r.get::<_, i64>(11)?),
        estado: estado_lote_de(&r.get::<_, String>(12)?),
        criado_em: Instante::de_micros(r.get::<_, i64>(13)?),
    })
}

pub(crate) fn produto_de_linha(r: &rusqlite::Row<'_>) -> rusqlite::Result<Produto> {
    Ok(Produto {
        id: id_de(r.get::<_, Vec<u8>>(0)?),
        empresa: id_de(r.get::<_, Vec<u8>>(1)?),
        grupo_produto: id_de(r.get::<_, Vec<u8>>(2)?),
        nome: r.get(3)?,
        ncm: r.get(4)?,
        cest: r.get::<_, Option<String>>(5)?,
        codigo_barras: r.get::<_, Option<String>>(6)?,
        fabricante: r.get::<_, Option<String>>(7)?,
        codigo_fabricante: r.get::<_, Option<String>>(8)?,
        categoria_tecnica: r.get::<_, Option<String>>(9)?,
        especificacao_tecnica: r.get::<_, Option<String>>(10)?,
        compatibilidade: r.get::<_, Option<String>>(11)?,
        garantia_fornecedor_dias: r
            .get::<_, Option<i64>>(12)?
            .map(|v| u16::try_from(v).unwrap_or(0)),
        localizacao_fisica: r.get::<_, Option<String>>(13)?,
        controla_grade: r.get::<_, i64>(14)? != 0,
        controla_lote: r.get::<_, i64>(15)? != 0,
        controla_validade: r.get::<_, i64>(16)? != 0,
        unidade_padrao: id_de(r.get::<_, Vec<u8>>(17)?),
        ponto_pedido: r.get::<_, Option<i64>>(18)?.map(Quantidade::interna),
        estoque_minimo: r.get::<_, Option<i64>>(19)?.map(Quantidade::interna),
        estoque_maximo: r.get::<_, Option<i64>>(20)?.map(Quantidade::interna),
        ativo: r.get::<_, i64>(21)? != 0,
        versao: versao_de(r.get::<_, i64>(22)?),
    })
}

fn saldo_de_linha(r: &rusqlite::Row<'_>) -> rusqlite::Result<SaldoLocal> {
    Ok(SaldoLocal {
        id: id_de(r.get::<_, Vec<u8>>(0)?),
        empresa: id_de(r.get::<_, Vec<u8>>(1)?),
        produto: id_de(r.get::<_, Vec<u8>>(2)?),
        variacao: variacao_de(r.get::<_, Vec<u8>>(3)?),
        local: id_de(r.get::<_, Vec<u8>>(4)?),
        quantidade_disponivel: Quantidade::interna(r.get::<_, i64>(5)?),
        quantidade_reservada: Quantidade::interna(r.get::<_, i64>(6)?),
        custo_medio: Preco::interna(r.get::<_, i64>(7)?),
        atualizado_em: Instante::de_micros(r.get::<_, i64>(8)?),
        versao: versao_de(r.get::<_, i64>(9)?),
    })
}

fn tipo_movimento_de(t: &str) -> TipoMovimento {
    match t {
        "Entrada" => TipoMovimento::Entrada,
        "TransferenciaSaida" => TipoMovimento::TransferenciaSaida,
        "TransferenciaEntrada" => TipoMovimento::TransferenciaEntrada,
        "AjustePositivo" => TipoMovimento::AjustePositivo,
        "AjusteNegativo" => TipoMovimento::AjusteNegativo,
        "Reserva" => TipoMovimento::Reserva,
        "LiberacaoReserva" => TipoMovimento::LiberacaoReserva,
        "Producao" => TipoMovimento::Producao,
        "Perda" => TipoMovimento::Perda,
        _ => TipoMovimento::Saida,
    }
}

/// Monta um [`Movimento`] a partir de uma linha de `estoque_movimento`, nas mesmas colunas
/// (e ordem) gravadas por [`RepositorioEstoque::inserir_movimento`] — usado por
/// [`crate::consultas::movimentos_do_produto`].
pub(crate) fn movimento_de_linha(r: &rusqlite::Row<'_>) -> rusqlite::Result<Movimento> {
    Ok(Movimento {
        id: id_de(r.get::<_, Vec<u8>>(0)?),
        empresa: id_de(r.get::<_, Vec<u8>>(1)?),
        produto: id_de(r.get::<_, Vec<u8>>(2)?),
        variacao: variacao_de(r.get::<_, Vec<u8>>(3)?),
        local: id_de(r.get::<_, Vec<u8>>(4)?),
        tipo: tipo_movimento_de(&r.get::<_, String>(5)?),
        quantidade: Quantidade::interna(r.get::<_, i64>(6)?),
        custo_unitario: r.get::<_, Option<i64>>(7)?.map(Preco::interna),
        lote: r.get::<_, Option<Vec<u8>>>(8)?.map(id_de),
        origem_modulo: r.get(9)?,
        origem_id: r.get::<_, Option<Vec<u8>>>(10)?.map(id_de),
        lancamento: r.get::<_, Option<Vec<u8>>>(11)?.map(id_de),
        criado_em: Instante::de_micros(r.get::<_, i64>(12)?),
        criado_por: id_de(r.get::<_, Vec<u8>>(13)?),
    })
}
