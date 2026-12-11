//! Os comandos do estoque (`docs/modulos/estoque.md` §5). Um arquivo, um comando.
//!
//! `registrar_entrada_comum`/`registrar_saida_comum` são o corpo compartilhado entre o
//! comando de despacho (`RegistrarEntrada`/`RegistrarSaida`, chamado com
//! `origem_modulo: "estoque"`) e a chamada direta de outro módulo já dependente
//! (`os.AplicarPeca` chama `registrar_saida_comum` com `origem_modulo: "os"`, mesma
//! transação — ver a decisão de arquitetura em `docs/contratos-internos.md` §7 regra 2 e o
//! precedente em `mod_financeiro::lancar_titulo_comum`). Fatia mínima desta primeira
//! versão: cadastro (grupo/unidade/produto/local) e entrada/saída simples — sem
//! grade/lote/validade/inventário/transferência (ver `src/lib.rs`).

mod adicionar_grupos;
mod ajustar_saldo;
mod aplicar_alteracao_em_lote;
mod criar_grupo_produto;
mod criar_local;
mod criar_peca_rapida;
mod criar_produto;
mod criar_unidade;
mod definir_ativo_produto;
mod definir_campos_fiscais_do_grupo;
mod definir_campos_fiscais_do_produto;
mod definir_comissao;
mod definir_margem_do_grupo;
mod definir_margem_do_produto;
mod definir_parametros_preco;
mod definir_perfil_fiscal_do_grupo;
mod definir_ponto_pedido;
mod desfazer_alteracao_em_lote;
mod dicionario;
mod duplicar_produto;
mod editar_detalhes_tecnicos_produto;
mod excluir_grupo_produto;
mod importar_estrutura;
mod importar_produtos;
mod inventario;
mod mover_grupo_produto;
mod mover_produtos_de_grupo;
mod registrar_aparelho_origem;
mod registrar_entrada;
mod registrar_entrada_com_lote;
mod registrar_perda;
mod registrar_saida;
mod renomear_grupo_produto;
mod transferir_entre_locais;

pub use adicionar_grupos::{AdicionarGrupos, DuplicarGrupo, GruposCriados};
pub use ajustar_saldo::{AjustarSaldo, SaldoAjustado};
pub use aplicar_alteracao_em_lote::{AlteracaoAplicada, AplicarAlteracaoEmLote};
pub use criar_grupo_produto::{CriarGrupoProduto, GrupoProdutoCriado};
#[cfg(feature = "sqlite")]
pub use criar_local::{completar_saldo_para_saida, local_de_saida_ou_padrao};
pub use criar_local::{CriarLocal, LocalCriado, TipoLocal};
#[cfg(feature = "sqlite")]
pub use criar_peca_rapida::{completar_ncm_se_vazio, criar_peca_rapida_comum};
pub use criar_peca_rapida::{CriarPecaRapida, PecaRapidaCriada};
pub use criar_produto::{CriarProduto, ProdutoCriado};
pub use criar_unidade::{CriarUnidade, UnidadeCriada};
pub use definir_ativo_produto::DefinirAtivoProduto;
pub use definir_campos_fiscais_do_grupo::DefinirCamposFiscaisDoGrupo;
pub use definir_campos_fiscais_do_produto::DefinirCamposFiscaisDoProduto;
pub use definir_comissao::{DefinirComissaoDoGrupo, DefinirComissaoDoProduto};
pub use definir_margem_do_grupo::DefinirMargemDoGrupo;
pub use definir_margem_do_produto::DefinirMargemDoProduto;
pub use definir_parametros_preco::DefinirParametrosPreco;
pub use definir_perfil_fiscal_do_grupo::DefinirPerfilFiscalDoGrupo;
pub use definir_ponto_pedido::DefinirPontoPedido;
pub use desfazer_alteracao_em_lote::{AlteracaoDesfeita, DesfazerAlteracaoEmLote};
#[cfg(feature = "sqlite")]
pub use dicionario::criar_produto_de_compra_comum;
pub use dicionario::{DefinirTermoDoDicionario, ProdutoDeCompraCriado, RemoverTermoDoDicionario};
pub use duplicar_produto::DuplicarProduto;
pub use editar_detalhes_tecnicos_produto::EditarDetalhesTecnicosProduto;
pub use excluir_grupo_produto::{ExcluirGrupoProduto, GrupoExcluido};
#[cfg(feature = "sqlite")]
pub(crate) use importar_estrutura::criar_grupos_planejados;
pub use importar_estrutura::{EstruturaImportada, ImportarEstrutura};
pub use importar_produtos::{ImportarProdutos, ProdutosImportados};
pub use inventario::{
    CancelarInventario, ContagemIniciada, ContagemRegistrada, CriarInventario, EncerrarInventario,
    IniciarContagem, InventarioCriado, InventarioEncerradoResumo, RegistrarContagem,
};
pub use mover_grupo_produto::MoverGrupoProduto;
pub use mover_produtos_de_grupo::{MoverProdutosDeGrupo, ProdutosMovidos};
pub use registrar_aparelho_origem::{AparelhoOrigemRegistrado, RegistrarAparelhoOrigem};
pub use registrar_entrada::{EntradaRegistrada, RegistrarEntrada};
pub use registrar_entrada_com_lote::{EntradaComLoteRegistrada, RegistrarEntradaComLote};
pub use registrar_perda::{MotivoPerda, PerdaRegistrada, RegistrarPerda};
pub use registrar_saida::{RegistrarSaida, SaidaRegistrada};
pub use renomear_grupo_produto::RenomearGrupoProduto;
pub use transferir_entre_locais::{TransferenciaFeita, TransferirEntreLocais};

/// Traduz uma recusa da árvore de grupos para o erro do despacho.
#[cfg(feature = "sqlite")]
pub(crate) fn erro_de_hierarquia(e: crate::hierarquia::ErroHierarquia) -> Erro {
    use crate::hierarquia::{nome_do_nivel, ErroHierarquia as E, NIVEL_MAXIMO};
    match e {
        E::GrupoInexistente => Erro::nao_encontrado("grupo de produto"),
        E::ProfundidadeExcedida { nivel_resultante } => Erro::novo(
            cardeal_kernel::CodigoErro::REGRA_VIOLADA,
            format!(
                "a estrutura aceita no máximo {NIVEL_MAXIMO} níveis (até {}); isto chegaria ao nível {nivel_resultante}",
                nome_do_nivel(NIVEL_MAXIMO)
            ),
        ),
        E::Ciclo => Erro::novo(
            cardeal_kernel::CodigoErro::REGRA_VIOLADA,
            "um grupo não pode ficar dentro de si mesmo nem de um subgrupo seu",
        ),
    }
}

use cardeal_kernel::{Data, Id, Preco, Quantidade};
#[cfg(feature = "sqlite")]
use cardeal_kernel::{Erro, Resultado};
#[cfg(feature = "sqlite")]
use cardeal_modkit::Ctx;
#[cfg(feature = "sqlite")]
use cardeal_storage::UnidadeDeTrabalho;

#[cfg(feature = "sqlite")]
use crate::eventos::AbaixoPontoPedido;
#[cfg(feature = "sqlite")]
use crate::produto::Lote;
use crate::produto::OrigemLote;
#[cfg(feature = "sqlite")]
use crate::repositorio::RepositorioEstoque;
use crate::saldo::SaidaAplicada;
#[cfg(feature = "sqlite")]
use crate::saldo::{Movimento, SaldoLocal, TipoMovimento};

/// A [`crate::receituario::Autoria`] extraída de um [`Ctx`] de comando.
#[cfg(feature = "sqlite")]
pub(crate) fn autoria_de(ctx: &Ctx) -> crate::receituario::Autoria {
    crate::receituario::Autoria {
        usuario: ctx.usuario,
        dispositivo: ctx.dispositivo,
        agora: ctx.agora,
    }
}

/// Os dados para criar um [`Lote`] (peça com código de post-it) junto de uma entrada —
/// rastreabilidade opcional, pedido do dono da assistência técnica (`docs/modulos/estoque.md`
/// §3): o código curto que vai na peça, de onde ela veio (compra ou aparelho usado
/// desmontado) e, quando aplicável, o aparelho de origem.
#[derive(Debug, Clone)]
pub struct DadosNovoLote {
    /// O código curto e digitável (o texto do post-it), único por empresa.
    pub codigo: String,
    /// De onde veio.
    pub origem: OrigemLote,
    /// O fornecedor, quando `origem = Compra`.
    pub fornecedor: Option<Id>,
    /// O aparelho usado de origem, obrigatório quando `origem = AparelhoUsado`.
    pub aparelho_origem: Option<Id>,
    /// Data de fabricação, quando conhecida.
    pub fabricacao: Option<Data>,
    /// Data de validade, quando o produto controla validade.
    pub validade: Option<Data>,
}

/// Os dados que `RegistrarEntrada` e chamadas diretas de outros módulos passam ao corpo
/// comum.
#[derive(Clone, Copy)]
pub struct DadosEntrada {
    /// O produto.
    pub produto: Id,
    /// O local que recebe.
    pub local: Id,
    /// A quantidade que entra.
    pub quantidade: Quantidade,
    /// O custo unitário desta entrada.
    pub custo_unitario: Preco,
    /// O módulo de origem (`"estoque"` para entrada manual, `"compras"`…).
    pub origem_modulo: &'static str,
    /// O agregado de origem, quando houver.
    pub origem_id: Option<Id>,
}

/// O que o corpo comum de entrada devolve.
pub struct EntradaGravada {
    /// O movimento criado.
    pub movimento: Id,
    /// O custo médio resultante após a entrada.
    pub custo_medio: Preco,
    /// O lote criado, quando a entrada veio de [`registrar_entrada_com_lote_comum`].
    pub lote: Option<Id>,
}

/// Carregar/validar/persistir uma entrada — igual para o comando de despacho e para
/// chamadas diretas de outros módulos. Corpo compartilhado com
/// [`registrar_entrada_com_lote_comum`] — `dados_lote` é `None` aqui, sempre.
#[cfg(feature = "sqlite")]
fn registrar_entrada_interna(
    dados: DadosEntrada,
    dados_lote: Option<DadosNovoLote>,
    devolucao: bool,
    tipo: TipoMovimento,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<EntradaGravada> {
    // 0. Inventário em contagem trava o local (§11.4).
    crate::repositorio_inventario::exigir_local_livre(uow.conexao(), dados.local)?;
    // 1. Carregar (ou criar) o saldo.
    let existente = RepositorioEstoque::novo(uow).buscar_saldo(dados.produto, dados.local)?;
    let saldo_e_novo = existente.is_none();
    let mut saldo = existente.unwrap_or_else(|| {
        SaldoLocal::zerado(ctx.empresa, dados.produto, None, dados.local, ctx.agora)
    });

    // 2. Validar (domínio puro): recalcula o custo médio.
    if devolucao {
        saldo.devolucao(dados.quantidade, dados.custo_unitario, ctx.agora)
    } else {
        saldo.entrada(dados.quantidade, dados.custo_unitario, ctx.agora)
    }
    .map_err(|e| Erro::de_dominio(&e))?;

    // 3. Validar (domínio puro) o lote, quando esta entrada cria uma peça rastreável com
    // código de post-it.
    let lote = dados_lote
        .map(|l| {
            Lote::novo(
                ctx.empresa,
                dados.produto,
                dados.local,
                l.codigo,
                l.origem,
                l.fornecedor,
                l.aparelho_origem,
                l.fabricacao,
                l.validade,
                dados.quantidade,
                dados.custo_unitario,
                ctx.agora,
            )
        })
        .transpose()
        .map_err(|e| Erro::de_dominio(&e))?;

    // 4. Persistir.
    let mut repo = RepositorioEstoque::novo(uow);
    if saldo_e_novo {
        repo.inserir_saldo(&saldo)?;
    } else {
        repo.atualizar_saldo(&saldo)?;
    }
    if let Some(lote) = &lote {
        repo.inserir_lote(lote)?;
    }
    let movimento = Movimento {
        id: Id::novo(),
        empresa: ctx.empresa,
        produto: dados.produto,
        variacao: None,
        local: dados.local,
        tipo,
        quantidade: dados.quantidade,
        custo_unitario: Some(dados.custo_unitario),
        lote: lote.as_ref().map(|l| l.id),
        origem_modulo: dados.origem_modulo.to_string(),
        origem_id: dados.origem_id,
        lancamento: None,
        criado_em: ctx.agora,
        criado_por: ctx.usuario,
    };
    repo.inserir_movimento(&movimento)?;

    Ok(EntradaGravada {
        movimento: movimento.id,
        custo_medio: saldo.custo_medio,
        lote: lote.map(|l| l.id),
    })
}

/// Carregar/validar/persistir uma entrada — igual para o comando de despacho e para
/// chamadas diretas de outros módulos.
///
/// # Errors
/// Erro de domínio (`QuantidadeInvalida`, `CustoUnitarioAusente`).
#[cfg(feature = "sqlite")]
pub fn registrar_entrada_comum(
    dados: DadosEntrada,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<EntradaGravada> {
    registrar_entrada_interna(dados, None, false, TipoMovimento::Entrada, ctx, uow)
}

/// Devolve ao estoque tudo o que saiu por uma origem — o estorno de uma venda. Para cada
/// saída de `(origem_modulo, origem_id)`, uma entrada no mesmo local, na mesma quantidade e
/// **ao mesmo custo** da saída: é exatamente o CMV que o chamador estorna no Razão, então
/// estoque e contabilidade voltam juntos ao que eram. Quem chama garante que a origem só se
/// desfaz uma vez (o estado do agregado dela); ainda assim, uma origem que já tem entrada é
/// recusada, para nunca devolver em dobro.
///
/// # Errors
/// [`cardeal_kernel::CodigoErro::ESTADO_INVALIDO`] se a origem já tiver entrada; os erros de
/// [`registrar_entrada_comum`] (local travado por inventário em contagem, por exemplo).
#[cfg(feature = "sqlite")]
pub fn devolver_saidas_da_origem(
    origem_modulo: &'static str,
    origem_id: Id,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<Vec<EntradaGravada>> {
    let movimentos = crate::consultas::movimentos_da_origem(
        uow.conexao(),
        ctx.empresa,
        origem_modulo,
        origem_id,
    )?;
    if movimentos.iter().any(|m| m.tipo == TipoMovimento::Entrada) {
        return Err(Erro::novo(
            cardeal_kernel::CodigoErro::ESTADO_INVALIDO,
            "O que saiu por esta origem já foi devolvido ao estoque",
        ));
    }
    movimentos
        .into_iter()
        .filter(|m| m.tipo == TipoMovimento::Saida)
        .map(|m| {
            registrar_entrada_interna(
                DadosEntrada {
                    produto: m.produto,
                    local: m.local,
                    quantidade: m.quantidade,
                    custo_unitario: m.custo_unitario.unwrap_or(Preco::ZERO),
                    origem_modulo,
                    origem_id: Some(origem_id),
                },
                None,
                true,
                TipoMovimento::Entrada,
                ctx,
                uow,
            )
        })
        .collect()
}

/// Desfaz o que uma origem pôs no estoque — o estorno da entrada de uma nota de compra. Para
/// cada [`crate::EntradaViva`] da origem, uma saída no mesmo local, na mesma quantidade e **ao
/// custo da entrada** (não ao médio): é exatamente o valor que o chamador estorna no Razão, e
/// o custo médio volta ao que seria sem a entrada. Recusa se a mercadoria já não está toda no
/// local (vendida, movida): desfazer então deixaria o estoque negativo e o custo errado.
///
/// # Errors
/// [`crate::ErroEstoque::EntradaJaConsumida`]; local travado por inventário em contagem.
#[cfg(feature = "sqlite")]
pub fn retirar_entradas_da_origem(
    origem_modulo: &'static str,
    origem_id: Id,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<Vec<SaidaGravada>> {
    let vivas = crate::consultas::entradas_vivas_da_origem(
        uow.conexao(),
        ctx.empresa,
        origem_modulo,
        origem_id,
    )?;
    if let Some(v) = vivas.iter().find(|v| !v.inteira_no_local()) {
        return Err(Erro::de_dominio(
            &crate::erros::ErroEstoque::EntradaJaConsumida {
                produto: v.nome.clone(),
                entrou: v.quantidade.formatar(0),
                resta: v.disponivel.max(Quantidade::ZERO).formatar(0),
            },
        ));
    }
    let mut saidas = Vec::with_capacity(vivas.len());
    for v in vivas {
        crate::repositorio_inventario::exigir_local_livre(uow.conexao(), v.local)?;
        let mut repo = RepositorioEstoque::novo(uow);
        let mut saldo = repo
            .buscar_saldo(v.produto, v.local)?
            .ok_or_else(|| Erro::nao_encontrado("saldo do produto no local"))?;
        let aplicada = saldo
            .estorno_de_entrada(v.quantidade, v.custo_unitario, ctx.agora)
            .map_err(|e| Erro::de_dominio(&e))?;
        repo.atualizar_saldo(&saldo)?;
        let movimento = Movimento {
            id: Id::novo(),
            empresa: ctx.empresa,
            produto: v.produto,
            variacao: None,
            local: v.local,
            tipo: TipoMovimento::Saida,
            quantidade: v.quantidade,
            custo_unitario: Some(v.custo_unitario),
            lote: None,
            origem_modulo: origem_modulo.to_string(),
            origem_id: Some(origem_id),
            lancamento: None,
            criado_em: ctx.agora,
            criado_por: ctx.usuario,
        };
        repo.inserir_movimento(&movimento)?;
        saidas.push(SaidaGravada {
            movimento: movimento.id,
            aplicada,
        });
    }
    Ok(saidas)
}

/// Põe de volta no estoque **parte** do que saiu por uma origem — a devolução de parte de uma
/// venda. Uma entrada no local da saída, na quantidade pedida e **ao custo médio dessas saídas**
/// (o CMV que o chamador estorna no Razão), com a mesma origem: o que voltou deixa de contar
/// para a próxima devolução. Devolve a entrada e o custo total reposto.
///
/// # Errors
/// [`crate::ErroEstoque::DevolucaoMaiorQueOResto`] se a origem não tirou tanto (descontado o que
/// já voltou); local travado por inventário em contagem.
#[cfg(feature = "sqlite")]
pub fn devolver_parte_da_saida(
    origem_modulo: &'static str,
    origem_id: Id,
    produto: Id,
    quantidade: Quantidade,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<(EntradaGravada, cardeal_kernel::Dinheiro)> {
    // (local) → (quantidade líquida que saiu, valor dessas saídas), só deste produto.
    let mut por_local: Vec<(Id, i128, i128)> = Vec::new();
    for m in crate::consultas::movimentos_da_origem(
        uow.conexao(),
        ctx.empresa,
        origem_modulo,
        origem_id,
    )? {
        if m.produto != produto {
            continue;
        }
        let sinal = match m.tipo {
            TipoMovimento::Saida => 1,
            TipoMovimento::Entrada => -1,
            _ => continue,
        };
        let q = i128::from(m.quantidade.unidades_internas());
        let c = i128::from(m.custo_unitario.map_or(0, Preco::unidades_internas));
        if let Some(l) = por_local.iter_mut().find(|l| l.0 == m.local) {
            l.1 += sinal * q;
            l.2 += sinal * q * c;
        } else {
            por_local.push((m.local, sinal * q, sinal * q * c));
        }
    }
    let pedido = i128::from(quantidade.unidades_internas());
    let Some(&(local, q, v)) = por_local
        .iter()
        .filter(|l| l.1 >= pedido)
        .max_by_key(|l| l.1)
    else {
        let resta = por_local.iter().map(|l| l.1).max().unwrap_or(0).max(0);
        return Err(Erro::de_dominio(
            &crate::erros::ErroEstoque::DevolucaoMaiorQueOResto {
                produto: uow
                    .conexao()
                    .query_row(
                        "SELECT nome FROM estoque_produto WHERE id = ?1",
                        [produto.em_bytes().as_slice()],
                        |r| r.get::<_, String>(0),
                    )
                    .unwrap_or_default(),
                pedido: quantidade.formatar(0),
                resta: Quantidade::interna(i64::try_from(resta).unwrap_or(i64::MAX)).formatar(0),
            },
        ));
    };
    let custo = Preco::interna(
        i64::try_from(if v <= 0 { 0 } else { (2 * v + q) / (2 * q) }).unwrap_or(i64::MAX),
    );
    let entrada = registrar_entrada_interna(
        DadosEntrada {
            produto,
            local,
            quantidade,
            custo_unitario: custo,
            origem_modulo,
            origem_id: Some(origem_id),
        },
        None,
        true,
        TipoMovimento::Entrada,
        ctx,
        uow,
    )?;
    let reposto = cardeal_kernel::Dinheiro::de_total(
        quantidade,
        custo,
        cardeal_kernel::Arredondamento::MeioAcima,
    );
    Ok((entrada, reposto))
}

/// Devolve **parte** do que uma origem pôs no estoque — a devolução ao fornecedor de parte de
/// uma nota de compra. Uma saída do produto no local da entrada, com a mesma origem (assim o que
/// volta deixa de ser entrada viva: a nota não se estorna depois como se tudo estivesse lá), ao
/// custo `valor / quantidade` — o valor que o chamador credita no Razão, para estoque e
/// contabilidade andarem juntos.
///
/// # Errors
/// [`crate::ErroEstoque::DevolucaoMaiorQueOResto`] se o local não tem a quantidade (ou a origem
/// não pôs o produto no estoque); local travado por inventário em contagem.
#[cfg(feature = "sqlite")]
pub fn devolver_parte_da_entrada(
    origem_modulo: &'static str,
    origem_id: Id,
    produto: Id,
    quantidade: Quantidade,
    valor: cardeal_kernel::Dinheiro,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<SaidaGravada> {
    let viva = crate::consultas::entradas_vivas_da_origem(
        uow.conexao(),
        ctx.empresa,
        origem_modulo,
        origem_id,
    )?
    .into_iter()
    .filter(|v| v.produto == produto)
    .max_by_key(|v| v.quantidade.min(v.disponivel));
    let resta = viva
        .as_ref()
        .map_or(Quantidade::ZERO, |v| v.quantidade.min(v.disponivel));
    let Some(viva) = viva.filter(|_| resta >= quantidade) else {
        return Err(Erro::de_dominio(
            &crate::erros::ErroEstoque::DevolucaoMaiorQueOResto {
                produto: uow
                    .conexao()
                    .query_row(
                        "SELECT nome FROM estoque_produto WHERE id = ?1",
                        [produto.em_bytes().as_slice()],
                        |r| r.get::<_, String>(0),
                    )
                    .unwrap_or_default(),
                pedido: quantidade.formatar(0),
                resta: resta.max(Quantidade::ZERO).formatar(0),
            },
        ));
    };
    crate::repositorio_inventario::exigir_local_livre(uow.conexao(), viva.local)?;
    let custo = preco_por_unidade_do_valor(valor, quantidade);
    let mut repo = RepositorioEstoque::novo(uow);
    let mut saldo = repo
        .buscar_saldo(produto, viva.local)?
        .ok_or_else(|| Erro::nao_encontrado("saldo do produto no local"))?;
    let aplicada = saldo
        .estorno_de_entrada(quantidade, custo, ctx.agora)
        .map_err(|e| Erro::de_dominio(&e))?;
    repo.atualizar_saldo(&saldo)?;
    let movimento = Movimento {
        id: Id::novo(),
        empresa: ctx.empresa,
        produto,
        variacao: None,
        local: viva.local,
        tipo: TipoMovimento::Saida,
        quantidade,
        custo_unitario: Some(custo),
        lote: None,
        origem_modulo: origem_modulo.to_string(),
        origem_id: Some(origem_id),
        lancamento: None,
        criado_em: ctx.agora,
        criado_por: ctx.usuario,
    };
    repo.inserir_movimento(&movimento)?;
    Ok(SaidaGravada {
        movimento: movimento.id,
        aplicada,
    })
}

/// O preço unitário de um valor total (`valor / quantidade`, na precisão do [`Preco`]).
#[cfg(feature = "sqlite")]
fn preco_por_unidade_do_valor(valor: cardeal_kernel::Dinheiro, quantidade: Quantidade) -> Preco {
    // Como o custo da nota em `compras` (`preco_por_unidade`): centavos × 1e8 / q interna.
    let q = i128::from(quantidade.unidades_internas()).max(1);
    let v = i128::from(valor.em_centavos()) * 100_000_000;
    Preco::interna(i64::try_from((2 * v + q) / (2 * q)).unwrap_or(i64::MAX))
}

/// Como [`registrar_entrada_comum`], mas cria também um [`Lote`] rastreável (o código do
/// post-it) para esta entrada — o que `RegistrarEntrada` usa quando a peça precisa de
/// rastreabilidade individual (`docs/modulos/estoque.md` §3). Função própria, em vez de mais
/// um campo em [`DadosEntrada`], para não quebrar quem já constrói `DadosEntrada` sem saber
/// de lote (`compras`, por exemplo).
///
/// # Errors
/// Erro de domínio (`QuantidadeInvalida`, `CustoUnitarioAusente`, `CodigoLoteVazio`,
/// `AparelhoOrigemAusente`), ou de persistência se o código já existir na empresa.
#[cfg(feature = "sqlite")]
pub fn registrar_entrada_com_lote_comum(
    dados: DadosEntrada,
    lote: DadosNovoLote,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<EntradaGravada> {
    registrar_entrada_interna(dados, Some(lote), false, TipoMovimento::Entrada, ctx, uow)
}

/// Os dados que `RegistrarSaida` e chamadas diretas de outros módulos passam ao corpo
/// comum.
#[derive(Clone, Copy)]
pub struct DadosSaida {
    /// O produto.
    pub produto: Id,
    /// O local de onde sai.
    pub local: Id,
    /// A quantidade que sai.
    pub quantidade: Quantidade,
    /// O módulo de origem (`"estoque"` para saída manual, `"os"`, `"vendas"`…).
    pub origem_modulo: &'static str,
    /// O agregado de origem, quando houver.
    pub origem_id: Option<Id>,
}

/// O que o corpo comum de saída devolve — inclui o custo apurado, para o chamador montar o
/// próprio CMV (`docs/modulos/estoque.md` §7: quem consome é quem lança).
pub struct SaidaGravada {
    /// O movimento criado.
    pub movimento: Id,
    /// O efeito apurado (quantidade, custo unitário, custo total, divergência).
    pub aplicada: SaidaAplicada,
}

/// Carregar/validar/persistir uma saída — igual para o comando de despacho e para chamadas
/// diretas de outros módulos. Aceita saldo insuficiente (fica negativo e sinalizado, nunca
/// bloqueia — `docs/modulos/estoque.md` §11.2). Corpo compartilhado com
/// [`registrar_saida_de_lote_comum`] — `lote` é `None` aqui, sempre.
///
/// # Errors
/// [`cardeal_kernel::Erro`] com [`crate::ErroEstoque::QuantidadeInvalida`] se a quantidade
/// não for positiva; [`crate::ErroEstoque::LoteInexistente`]/`LoteDeOutroProduto`/
/// `LoteSaldoInsuficiente` quando `lote` é informado e não confere.
#[cfg(feature = "sqlite")]
fn registrar_saida_interna(
    dados: DadosSaida,
    lote: Option<Id>,
    tipo: TipoMovimento,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<SaidaGravada> {
    // 0. Inventário em contagem trava o local (§11.4).
    crate::repositorio_inventario::exigir_local_livre(uow.conexao(), dados.local)?;
    // 1. Carregar.
    let existente = RepositorioEstoque::novo(uow).buscar_saldo(dados.produto, dados.local)?;
    let saldo_e_novo = existente.is_none();
    let mut saldo = existente.unwrap_or_else(|| {
        SaldoLocal::zerado(ctx.empresa, dados.produto, None, dados.local, ctx.agora)
    });

    // 2. Validar (domínio puro): usa o custo médio vigente, nunca recalcula.
    let aplicada = saldo
        .saida(dados.quantidade, ctx.agora)
        .map_err(|e| Erro::de_dominio(&e))?;

    // 3. Validar o lote específico, quando informado: precisa ser do mesmo produto e ter
    // saldo (derivado de `estoque_movimento`) suficiente para a quantidade pedida. A peça
    // física é o que realmente saiu do balcão — travar aqui é o que evita aplicar/vender a
    // mesma peça (ou mais do que ela tem) duas vezes.
    let mut lote_carregado = None;
    if let Some(lote_id) = lote {
        let repo = RepositorioEstoque::novo(uow);
        let lote = repo
            .buscar_lote(lote_id)?
            .ok_or_else(|| Erro::de_dominio(&crate::erros::ErroEstoque::LoteInexistente))?;
        if lote.produto != dados.produto {
            return Err(Erro::de_dominio(
                &crate::erros::ErroEstoque::LoteDeOutroProduto,
            ));
        }
        let disponivel = repo.saldo_do_lote(lote_id)?;
        if disponivel < dados.quantidade {
            return Err(Erro::de_dominio(
                &crate::erros::ErroEstoque::LoteSaldoInsuficiente {
                    disponivel: disponivel.formatar(0),
                    pedido: dados.quantidade.formatar(0),
                },
            ));
        }
        lote_carregado = Some((lote, disponivel));
    }

    // 4. Persistir.
    let mut repo = RepositorioEstoque::novo(uow);
    if saldo_e_novo {
        repo.inserir_saldo(&saldo)?;
    } else {
        repo.atualizar_saldo(&saldo)?;
    }
    let movimento = Movimento {
        id: Id::novo(),
        empresa: ctx.empresa,
        produto: dados.produto,
        variacao: None,
        local: dados.local,
        tipo,
        quantidade: dados.quantidade,
        custo_unitario: Some(aplicada.custo_unitario),
        lote,
        origem_modulo: dados.origem_modulo.to_string(),
        origem_id: dados.origem_id,
        lancamento: None,
        criado_em: ctx.agora,
        criado_por: ctx.usuario,
    };
    repo.inserir_movimento(&movimento)?;

    // Se este consumo esgotou o lote, marca o estado — best-effort de UX (evita que a
    // consulta pelo código mostre uma peça "ativa" que já foi toda usada).
    if let Some((lote, disponivel_antes)) = lote_carregado {
        if disponivel_antes - dados.quantidade <= Quantidade::ZERO
            && lote.estado != crate::produto::EstadoLote::Esgotado
        {
            repo.atualizar_estado_lote(lote.id, crate::produto::EstadoLote::Esgotado)?;
        }
    }

    // 5. Avisar se a saída deixou o disponível do local abaixo do ponto de pedido —
    // best-effort, sem consumidor ainda (`docs/modulos/estoque.md` §8). Usa o `saldo` já
    // carregado (barato: nenhuma consulta extra além do produto).
    if let Some(produto) = RepositorioEstoque::novo(uow).buscar_produto(dados.produto)? {
        if produto.abaixo_do_ponto(saldo.quantidade_disponivel) {
            uow.publicar(AbaixoPontoPedido {
                produto: dados.produto,
                local: dados.local,
                disponivel: saldo.quantidade_disponivel,
                ponto_pedido: produto.ponto_pedido.unwrap_or(Quantidade::ZERO),
            })
            .map_err(|e| Erro::de_dominio(&e))?;
        }
    }

    Ok(SaidaGravada {
        movimento: movimento.id,
        aplicada,
    })
}

/// Carregar/validar/persistir uma saída — igual para o comando de despacho e para chamadas
/// diretas de outros módulos. Aceita saldo insuficiente (fica negativo e sinalizado, nunca
/// bloqueia — `docs/modulos/estoque.md` §11.2).
///
/// # Errors
/// [`cardeal_kernel::Erro`] com [`crate::ErroEstoque::QuantidadeInvalida`] se a quantidade
/// não for positiva.
#[cfg(feature = "sqlite")]
pub fn registrar_saida_comum(
    dados: DadosSaida,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<SaidaGravada> {
    registrar_saida_interna(dados, None, TipoMovimento::Saida, ctx, uow)
}

/// A saída de uma **transferência para outra filial** do grupo (`mod-compras`): como
/// [`registrar_saida_comum`], mas o movimento é `TransferenciaSaida` — não é consumo (o ABC, o
/// giro e a rentabilidade não o contam) — e só de um local da empresa, sem lote ativo nele (o
/// lote guarda o local). Quem chama confere o saldo antes (a transferência não deixa negativo).
///
/// # Errors
/// [`crate::ErroEstoque::QuantidadeInvalida`]; `NAO_ENCONTRADO` para o local de outra empresa
/// ou o produto de fora do grupo; [`crate::ErroEstoque::TransferenciaComLote`].
#[cfg(feature = "sqlite")]
pub fn registrar_saida_por_transferencia_comum(
    dados: DadosSaida,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<SaidaGravada> {
    if !dados.quantidade.e_positiva() {
        return Err(Erro::de_dominio(
            &crate::erros::ErroEstoque::QuantidadeInvalida,
        ));
    }
    if !crate::repositorio_inventario::local_da_empresa(uow.conexao(), ctx.empresa, dados.local)? {
        return Err(Erro::nao_encontrado("local"));
    }
    let produto = RepositorioEstoque::novo(uow)
        .buscar_produto(dados.produto)?
        .filter(|p| p.empresa == ctx.organizacao)
        .ok_or_else(|| Erro::nao_encontrado("produto"))?;
    if crate::repositorio_transferencia::tem_lote_ativo(uow.conexao(), produto.id, dados.local)? {
        return Err(Erro::de_dominio(
            &crate::erros::ErroEstoque::TransferenciaComLote {
                produto: produto.nome,
            },
        ));
    }
    registrar_saida_interna(dados, None, TipoMovimento::TransferenciaSaida, ctx, uow)
}

/// A entrada da **transferência que outra filial mandou**: `TransferenciaEntrada` ao custo da
/// filial que enviou — não é compra (o histórico de compras e a "última compra" não a leem).
///
/// # Errors
/// `NAO_ENCONTRADO` para o local de outra empresa; os de [`registrar_entrada_comum`].
#[cfg(feature = "sqlite")]
pub fn registrar_entrada_por_transferencia_comum(
    dados: DadosEntrada,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<EntradaGravada> {
    if !crate::repositorio_inventario::local_da_empresa(uow.conexao(), ctx.empresa, dados.local)? {
        return Err(Erro::nao_encontrado("local"));
    }
    registrar_entrada_interna(
        dados,
        None,
        false,
        TipoMovimento::TransferenciaEntrada,
        ctx,
        uow,
    )
}

/// Desfaz a saída de uma transferência entre filiais cancelada: devolve ao local, ao mesmo
/// custo, o que saiu por `(origem_modulo, origem_id)` como `TransferenciaSaida`. Uma origem que
/// já voltou é recusada, para nunca devolver em dobro.
///
/// # Errors
/// `ESTADO_INVALIDO` se a origem já voltou; os de [`registrar_entrada_comum`].
#[cfg(feature = "sqlite")]
pub fn devolver_transferencia_da_origem(
    origem_modulo: &'static str,
    origem_id: Id,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<Vec<EntradaGravada>> {
    let movimentos = crate::consultas::movimentos_da_origem(
        uow.conexao(),
        ctx.empresa,
        origem_modulo,
        origem_id,
    )?;
    if movimentos
        .iter()
        .any(|m| m.tipo == TipoMovimento::TransferenciaEntrada)
    {
        return Err(Erro::novo(
            cardeal_kernel::CodigoErro::ESTADO_INVALIDO,
            "O que saiu por esta transferência já voltou ao estoque",
        ));
    }
    movimentos
        .into_iter()
        .filter(|m| m.tipo == TipoMovimento::TransferenciaSaida)
        .map(|m| {
            registrar_entrada_interna(
                DadosEntrada {
                    produto: m.produto,
                    local: m.local,
                    quantidade: m.quantidade,
                    custo_unitario: m.custo_unitario.unwrap_or(Preco::ZERO),
                    origem_modulo,
                    origem_id: Some(origem_id),
                },
                None,
                true,
                TipoMovimento::TransferenciaEntrada,
                ctx,
                uow,
            )
        })
        .collect()
}

/// Como [`registrar_saida_comum`], mas consome de um lote/peça rastreável específico — o
/// código do post-it que o técnico digitou — em vez de só abater o saldo agregado do
/// produto. Valida que o lote é do mesmo produto e que ainda tem saldo suficiente (a peça
/// física não pode ser aplicada/vendida duas vezes), e grava o movimento com o lote para o
/// histórico. Função própria, em vez de mais um campo em [`DadosSaida`], para não quebrar
/// quem já constrói `DadosSaida` sem saber de lote (`vendas`/`pdv`, por exemplo).
///
/// # Errors
/// [`crate::ErroEstoque::LoteInexistente`], [`crate::ErroEstoque::LoteDeOutroProduto`],
/// [`crate::ErroEstoque::LoteSaldoInsuficiente`], além dos erros de [`registrar_saida_comum`].
#[cfg(feature = "sqlite")]
pub fn registrar_saida_de_lote_comum(
    dados: DadosSaida,
    lote: Id,
    ctx: &Ctx,
    uow: &mut UnidadeDeTrabalho,
) -> Resultado<SaidaGravada> {
    registrar_saida_interna(dados, Some(lote), TipoMovimento::Saida, ctx, uow)
}
