//! # mod-estoque
//!
//! A verdade física do que existe, onde existe e quanto custou. Ver
//! `docs/modulos/estoque.md` para a especificação funcional completa.
//!
//! ## O que este crate contém agora
//!
//! O **domínio puro** (`docs/19-estado-e-processo.md` §3.2):
//!
//! - [`Produto`] / [`Variacao`] / [`validar_gtin`] / [`Unidade`] / [`Conversao`] / [`Lote`]
//!   — cadastro, validação de NCM e de GTIN (dígito verificador mod-10) sem I/O, e a regra
//!   "validade exige lote" (§11.7).
//! - [`SaldoLocal`] / [`custo_medio_movel`] — o **custo médio ponderado móvel** recalculado
//!   só na entrada (§11.1), o saldo que **pode ficar negativo** e é sinalizado, não
//!   bloqueado (§11.2), e a reserva que **não é saída** (§11.3).
//! - [`Inventario`] — máquina de estado com **contagem cega** (§11.5) e geração de ajustes.
//! - [`receituario`] — os lançamentos que o próprio estoque posta (ajuste, perda,
//!   transferência, entrada avulsa — §7); o CMV da venda é lançado pelo módulo que consome.
//! - [`manifesto`] — a identidade declarativa do módulo, validada.
//!
//! E a **amarração ao motor** ([`ModuloEstoque`]): manifesto, migrações
//! (`estoque_grupo_produto`/`estoque_unidade`/`estoque_produto`/`estoque_local`/
//! `estoque_saldo_local`/`estoque_movimento`, e agora v2 adiciona
//! `estoque_produto.codigo_barras`) e os comandos de cadastro (**[`CriarGrupoProduto`]**,
//! **[`CriarUnidade`]**, **[`CriarProduto`]** — aceita `codigo_barras` opcional, validado
//! por [`validar_gtin`] — **[`CriarLocal`]**) e de movimento (**[`RegistrarEntrada`]**,
//! **[`RegistrarSaida`]**, e agora **[`AjustarSaldo`]** — correção manual de saldo fora de
//! inventário, `docs/modulos/estoque.md` §5/§11.8, a única das quatro que **posta no
//! razão** via `receituario::ajuste_manual`, D Estoque/C Outras receitas na sobra ou
//! D Perdas/C Estoque na falta) — o suficiente para o módulo `os` aplicar peça e consumir
//! estoque de verdade. O corpo de `RegistrarEntrada`/`RegistrarSaida` é exposto também como
//! função `pub` (`registrar_entrada_comum`/`registrar_saida_comum`) para outro módulo já
//! dependente chamar direto, na própria transação — mesmo padrão de
//! `mod_financeiro::lancar_titulo_comum`.
//!
//! Cadastro técnico de peça de microeletrônica: [`DetalhesTecnicos`] agrupa sete campos
//! opcionais (fabricante, MPN/`codigo_fabricante`, categoria técnica, especificação,
//! compatibilidade, garantia do fornecedor em dias, localização física), via
//! [`Produto::com_detalhes_tecnicos`]; nome e preço continuam o único essencial do cadastro
//! rápido. `CriarProduto` aceita os detalhes na criação e [`EditarDetalhesTecnicosProduto`]
//! os edita depois.
//!
//! ## O que falta (ver `docs/17-roadmap.md`, Fase 2)
//!
//! Grade/variação, lote/validade, o fluxo formal de inventário (contagem cega — o domínio
//! [`Inventario`] já existe e é testado, falta o comando), transferência entre locais,
//! curva ABC, perfil tributário, a `PortaCatalogo` que `vendas`/`pdv` vão consumir, e as
//! **consultas** paginadas. Nenhum bloqueia o módulo `os`. `RegistrarEntrada`/
//! `RegistrarSaida` desta fatia **não lançam no razão** — a entrada/saída física em si não
//! tem contrapartida de estoque própria (quem compra lança via `mod_financeiro`, quem
//! consome via o módulo que consome); só `AjustarSaldo` posta, porque não há nenhum outro
//! módulo gerando a contrapartida de uma correção manual.

#![forbid(unsafe_code)]
#![warn(missing_docs, clippy::pedantic)]
#![allow(clippy::module_name_repetitions, clippy::must_use_candidate)]
#![allow(clippy::result_large_err)]

pub mod a_conferir;
pub mod alteracao_em_lote;
pub mod analise;
mod aparelho_origem;
mod comandos;
mod consultas;
mod consultas_analise;
mod consultas_compras;
mod consultas_dicionario;
mod consultas_importacao;
mod consultas_inventario;
mod consultas_lote;
mod consultas_preco;
mod consultas_rentabilidade;
mod consultas_transferencia;
mod consultas_validade;
mod erros;
pub mod eventos;
pub mod fiscal;
pub mod hierarquia;
pub mod historico_compras;
pub mod importacao_estrutura;
pub mod importacao_produtos;
mod inventario;
mod listagem;
mod manifesto;
#[cfg(feature = "sqlite")]
pub mod migracoes;
pub mod modelos_estrutura;
#[cfg(feature = "sqlite")]
mod modulo;
pub mod padronizacao;
mod parametros_preco;
pub mod precificacao;
mod produto;
#[cfg(feature = "sqlite")]
mod produto_para_nota;
pub mod receituario;
#[cfg(feature = "sqlite")]
mod repositorio;
#[cfg(feature = "sqlite")]
pub(crate) mod repositorio_dicionario;
#[cfg(feature = "sqlite")]
pub(crate) mod repositorio_inventario;
#[cfg(feature = "sqlite")]
pub(crate) mod repositorio_lote;
#[cfg(feature = "sqlite")]
pub(crate) mod repositorio_preco;
#[cfg(feature = "sqlite")]
pub(crate) mod repositorio_transferencia;
pub mod reserva;
mod saldo;
pub mod simples;
pub mod transferencia;
pub mod tributacao_simples;

#[cfg(feature = "sqlite")]
pub use a_conferir::{aprender_tributacao_do_produto, registrar_a_conferir};
pub use a_conferir::{
    AlvoTributacao, ConfirmarTributacaoAConferir, DesfazerTributacaoAConferir,
    ListarTributacaoAConferir, TributacaoAConferir,
};
pub use aparelho_origem::AparelhoOrigem;
#[cfg(feature = "sqlite")]
pub use comandos::criar_produto_de_compra_comum;
#[cfg(feature = "sqlite")]
pub use comandos::{completar_ncm_se_vazio, criar_peca_rapida_comum};
#[cfg(feature = "sqlite")]
pub use comandos::{completar_saldo_para_saida, local_de_saida_ou_padrao};
#[cfg(feature = "sqlite")]
pub use comandos::{
    devolver_parte_da_entrada, devolver_parte_da_saida, devolver_saidas_da_origem,
    devolver_transferencia_da_origem, registrar_entrada_com_lote_comum, registrar_entrada_comum,
    registrar_entrada_por_transferencia_comum, registrar_saida_comum,
    registrar_saida_de_lote_comum, registrar_saida_por_transferencia_comum,
    retirar_entradas_da_origem,
};
pub use comandos::{AdicionarGrupos, DuplicarGrupo, GruposCriados};
pub use comandos::{
    AjustarSaldo, AparelhoOrigemRegistrado, CriarGrupoProduto, CriarLocal, CriarProduto,
    CriarUnidade, DadosEntrada, DadosNovoLote, DadosSaida, DefinirAtivoProduto, DefinirPontoPedido,
    EditarDetalhesTecnicosProduto, EntradaComLoteRegistrada, EntradaGravada, EntradaRegistrada,
    GrupoProdutoCriado, LocalCriado, ProdutoCriado, RegistrarAparelhoOrigem, RegistrarEntrada,
    RegistrarEntradaComLote, RegistrarSaida, SaidaGravada, SaidaRegistrada, SaldoAjustado,
    TipoLocal, UnidadeCriada,
};
pub use comandos::{
    AlteracaoAplicada, AlteracaoDesfeita, AplicarAlteracaoEmLote, DesfazerAlteracaoEmLote,
};
pub use comandos::{
    CancelarInventario, ContagemIniciada, ContagemRegistrada, CriarInventario, EncerrarInventario,
    IniciarContagem, InventarioCriado, InventarioEncerradoResumo, RegistrarContagem,
};
pub use comandos::{CriarPecaRapida, PecaRapidaCriada};
pub use comandos::{DefinirCamposFiscaisDoGrupo, DefinirCamposFiscaisDoProduto};
pub use comandos::{DefinirComissaoDoGrupo, DefinirComissaoDoProduto};
pub use comandos::{
    DefinirMargemDoGrupo, DefinirMargemDoProduto, DefinirParametrosPreco,
    DefinirPerfilFiscalDoGrupo, MoverGrupoProduto, MoverProdutosDeGrupo, ProdutosMovidos,
    RenomearGrupoProduto,
};
pub use comandos::{DefinirTermoDoDicionario, ProdutoDeCompraCriado, RemoverTermoDoDicionario};
pub use comandos::{DuplicarProduto, ExcluirGrupoProduto, GrupoExcluido};
pub use comandos::{EstruturaImportada, ImportarEstrutura, ImportarProdutos, ProdutosImportados};
pub use comandos::{MotivoPerda, PerdaRegistrada, RegistrarPerda};
pub use comandos::{TransferenciaFeita, TransferirEntreLocais};
#[cfg(feature = "sqlite")]
pub use consultas::{
    entradas_vivas_da_origem, melhor_local_de_saida, movimentos_da_origem, movimentos_do_produto,
    produtos_abaixo_do_ponto_pedido, saldo_disponivel_do_produto,
};
#[cfg(feature = "sqlite")]
pub use consultas::{nomes_dos_produtos, ultimo_custo_de_compra};
pub use consultas::{
    AparelhoOrigemResumo, ArvoreGruposProduto, DetalheDoLotePorCodigo, DetalheLote, EntradaViva,
    GruposProduto, ItemAbaixoDoPontoPedido, ItemGrupoProduto, ItemLocal, ItemLoteDisponivel,
    ItemProdutoComSaldo, ItemUnidade, Locais, LotesDisponiveisDoProduto, MovimentosDoProduto,
    NoArvoreGrupo, ProdutoPorCodigoBarras, ProdutoPorId, ProdutosAbaixoDoPontoPedido,
    ProdutosComSaldo, SaldoDisponivelDoProduto, Unidades,
};
pub use consultas_analise::AnaliseDeEstoque;
pub use consultas_compras::HistoricoDeCompras;
pub use consultas_dicionario::{DicionarioDeNomes, SugerirNomeDoProduto};
pub use consultas_importacao::{PreviaDaImportacaoDaEstrutura, PreviaDaImportacaoDeProdutos};
pub use consultas_inventario::{
    Inventarios, ItemDaPosicao, PosicaoDoInventario, PosicaoInventario, ResumoInventario,
};
pub use consultas_lote::{
    AlteracaoRegistrada, HistoricoDeAlteracoesEmLote, LinhaDaPrevia, PerfilFiscalDoProduto,
    PerfilFiscalEfetivo, PreviaDaAlteracaoEmLote, ProdutoParaLote, ProdutosParaLote,
};
#[cfg(feature = "sqlite")]
pub use consultas_preco::{encargos_da_empresa, parametros_da_empresa, sugerir_precos};
pub use consultas_preco::{
    EncargosDaEmpresa, OrigemComissao, OrigemMargem, ParametrosDePreco, PrecoSugeridoDoProduto,
    PrecoSugeridoNoGrupo, PrecosSugeridosDoGrupo, SugestaoDePreco,
};
pub use consultas_rentabilidade::{
    EncargosAtuais, EntradaDoProduto, EntradasPorProdutoEOrigem, SaidaDoProduto,
    SaidasPorProdutoEOrigem,
};
pub use consultas_transferencia::{
    ItemTransferido, ResumoTransferencia, SaldoNoLocal, SaldosDoProdutoPorLocal, Transferencias,
};
pub use consultas_validade::{LoteComValidade, LotesComValidade};
pub use erros::ErroEstoque;
pub use inventario::{AjusteInventario, ContagemItem, EstadoInventario, Inventario};
pub use listagem::ListarProdutos;
pub use manifesto::{manifesto, MANIFESTO};
pub use modelos_estrutura::{
    AplicarModeloDeEstrutura, ModelosDeEstrutura, NomesDosNiveis, ResumoDeModelo,
};
#[cfg(feature = "sqlite")]
pub use modulo::ModuloEstoque;
pub use parametros_preco::{CustoDeReferencia, ParametrosPreco};
pub use produto::{
    validar_gtin, Conversao, DetalhesTecnicos, EstadoLote, Lote, OrigemLote, Produto, Unidade,
    Variacao,
};
#[cfg(feature = "sqlite")]
pub use produto_para_nota::{produtos_para_nota, ProdutoParaNota};
#[cfg(feature = "sqlite")]
pub use repositorio::RepositorioEstoque;
#[cfg(feature = "sqlite")]
pub use reserva::{
    liberar_reservas_da_origem_comum, reservar_para_origem_comum, reservas_das_origens,
};
pub use reserva::{DadosReserva, ReservaAtiva};
pub use saldo::{custo_medio_movel, Movimento, SaidaAplicada, SaldoLocal, TipoMovimento};
