# Motor fiscal por operações (fase CFOP) — plano de implementação

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** todo CFOP de saída sai de operações + regras fiscais por tributo (só CFOP por ora), e Compras ganha a aba Devoluções que emite a NF-e de devolução pela operação 120.

**Architecture:** um crate puro (`cardeal-regras-fiscais`) com o modelo, a resolução e a biblioteca padrão em código; o `mod-fiscal` guarda o que é da empresa (regras próprias, substituições, ajustes de operação, trilha) e entrega aos montadores um `ConjuntoDeRegras` já carregado; os montadores continuam puros e pedem o CFOP a ele.

**Tech Stack:** Rust 1.98 (workspace), SQLite (rusqlite, STRICT), postcard, egui via `cardeal-ui`, proptest.

**Spec:** `docs/superpowers/specs/2026-12-08-motor-fiscal-operacoes-cfop-design.md` (e a especificação de origem em `docs/especificacoes/2026-12-05-motor-fiscal-por-operacoes.md`).

## Global Constraints

- Telas só com componentes de `cardeal-ui` (ADR-0015); `cargo xtask verificar-ui` limpo; listagem pela receita `FaixaKpi → BarraFiltros → Grade + Ordenacao + AcoesRegistro`.
- Um módulo nunca lê a tabela de outro: o fiscal pede ao estoque por função pública (`mod_estoque::produtos_para_nota`).
- Regra nunca é apagada nem alterada: editar = nova linha com `versao + 1`; encerrar = `vigencia_fim`/estado inativa.
- Nota montada não é recalculada: o CFOP gravado no documento vale.
- Sem regra → o item é recusado com a frase `Não há regra de CFOP para <operação> + <destino> + <com/sem ST>`; nunca um CFOP padrão silencioso.
- O XML enviado ao `sefaz-api` não muda (exceto 6102 → 6108 para não contribuinte interestadual, §4.5 do desenho).
- Verificação antes de cada commit: `cargo fmt --check`, `cargo clippy --workspace --lib --bins --tests -- -D warnings`, `cargo test -p <crates tocados>`, e no fim `cargo test --workspace`. Nesta máquina: `CARGO_BUILD_JOBS=2`, um cargo por vez.
- Mensagens de commit em português, com o porquê; terminar com `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Branch `lunno` (fazer `git fetch` antes de começar; o gust-code também mexe nela).

## Review Focus

1. Empresa que já existe, sem nenhuma linha nas tabelas novas: toda nota sai com o mesmo CFOP de antes (a biblioteca vem do código). Teste na Task 5.
2. Produto com `cfop_saida_dentro_uf = 5405` no grupo e sem CST de ST: continua 5405 (regra virtual do cadastro vence a da biblioteca). Teste na Task 5.
3. Regra da empresa que substitui uma da biblioteca e depois é encerrada: a da biblioteca **não** volta sozinha (o encerramento vale para as duas). Teste na Task 3.
4. Nota rejeitada e remontada depois de mudar uma regra: sai com a regra nova e a trilha é substituída, não duplicada. Teste na Task 6.
5. Devolução de compra numa empresa com a operação 120 desativada: a emissão recusa com frase clara, a devolução (estoque/financeiro) continua feita. Teste na Task 6.

---

### Task 1: crate `cardeal-regras-fiscais` — modelo e resolução

**Files:**
- Create: `crates/cardeal-regras-fiscais/{Cargo.toml,src/lib.rs,src/modelo.rs,src/resolucao.rs}`
- Modify: `Cargo.toml` (workspace: member e `cardeal-regras-fiscais = { path = ... }`)

**Interfaces (Produces):**
```rust
pub enum TipoOperacao { Entrada, Saida, Interna }
pub enum Finalidade { Normal, Devolucao, Complementar, Ajuste }
pub enum EfeitoEstoque { Soma, Baixa, NaoMovimenta }
pub enum EfeitoFinanceiro { AReceber, APagar, NaoGera }
pub struct Operacao { pub id: Id, pub codigo: u32, pub chave: Option<String>, pub nome: String,
    pub tipo: TipoOperacao, pub finalidade: Finalidade, pub natureza: String,
    pub estoque: EfeitoEstoque, pub financeiro: EfeitoFinanceiro, pub atualiza_custo: bool,
    pub exige_referencia: bool, pub retorno: Option<Id>, pub emite_documento: bool, pub ativa: bool }
pub enum Tributo { Cfop }               // Icms, PisCofins, Ipi, IbsCbs, Mensagem virão
pub enum Resultado { Cfop(String) }
pub enum Destino { Interna, Interestadual, Exterior }
pub enum TipoDestinatario { Contribuinte, NaoContribuinte, ConsumidorFinal }
pub enum Regime { Simples, Normal }      // MEI conta como Simples
pub enum EstadoRegra { Rascunho, Aprovada, Inativa }
pub struct Condicoes { pub operacao: Option<Id>, pub grupo_produto: Option<Id>, pub produto: Option<Id>,
    pub ncm_prefixo: Option<String>, pub origem: Option<u8>, pub uf_origem: Option<String>,
    pub uf_destino: Option<String>, pub destino: Option<Destino>,
    pub destinatario: Option<TipoDestinatario>, pub regime_emitente: Option<Regime>,
    pub regime_destinatario: Option<Regime>, pub com_st: Option<bool> }
pub struct Regra { pub id: String, pub versao: u32, pub tributo: Tributo, pub condicoes: Condicoes,
    pub resultado: Resultado, pub prioridade: i32, pub vigencia: (Data, Option<Data>),
    pub estado: EstadoRegra, pub substitui: Option<String>, pub fonte: FonteRegra }
pub enum FonteRegra { Biblioteca, CadastroDoProduto, Empresa { criada_por: Id, aprovada_por: Option<Id> }, Replicada }
pub struct ItemDoContexto { pub produto: Id, pub grupos: Vec<Id>, pub ncm: String, pub origem: u8, pub com_st: bool }
pub struct Contexto { pub operacao: Id, pub data: Data, pub uf_emitente: String, pub regime_emitente: Regime,
    pub uf_destinatario: Option<String>, pub exterior: bool, pub destinatario: TipoDestinatario,
    pub regime_destinatario: Option<Regime> }
pub struct Decisao { pub regra: String, pub versao: u32, pub resultado: Resultado, pub fonte: FonteRegra }
pub enum Falta { SemRegra { frase: String }, Empate { regras: Vec<String> } }
pub fn destino(c: &Contexto) -> Destino;
pub fn especificidade(c: &Condicoes) -> u32;
pub fn resolver(regras: &[Regra], tributo: Tributo, ctx: &Contexto, item: &ItemDoContexto, nome_operacao: &str) -> Result<Decisao, Falta>;
pub fn conflita(nova: &Regra, existentes: &[Regra]) -> Option<String>; // id da regra em empate
pub fn com_st(cst_ou_csosn: Option<&str>) -> bool;
```
Tudo `Serialize/Deserialize`, `Clone`, `Debug`, `PartialEq, Eq`. `Id` e `Data` de `cardeal-kernel`.

- [ ] **Step 1: testes que falham** em `src/resolucao.rs` (`mod testes`):
  - `a_mais_especifica_vence`: regra só `operacao` → 5102; regra `operacao + destino Interestadual` → 6102; contexto interestadual → `"6102"`; interno → `"5102"`.
  - `prioridade_desempata`: duas regras com a mesma especificidade e condições diferentes que batem; a de prioridade maior vence.
  - `empate_total_e_falta`: duas regras iguais, mesma prioridade → `Err(Falta::Empate { .. })`.
  - `vigencia`: regra com vigência 2026-01-01..2026-12-31 não vale em 2027-01-01; `None` no fim vale para sempre.
  - `rascunho_e_inativa_nao_valem`.
  - `substituida_sai_do_conjunto`: regra `bib:x` e outra com `substitui = Some("bib:x")` → só a segunda participa; se a segunda for `Inativa`, nenhuma das duas vale (Review Focus 3).
  - `sem_regra_diz_o_que_falta`: frase exatamente `Não há regra de CFOP para Devolução de compra + interestadual + com ST`.
  - `produto_vence_grupo`: `especificidade` de `produto` = 4, `grupo_produto` = 2, as demais = 1 cada.
  - `grupo_vale_para_descendentes`: `grupo_produto = G` bate com item cujo `grupos` contém `G` em qualquer posição.
  - `ncm_por_prefixo`: `"2203"` bate com `"22030000"`, não com `"22040000"`.
  - `com_st_pelos_codigos`: `true` para `201,202,203,500,10,30,60,70`; `false` para `102,00,None`.
  - `proptest a_ordem_nao_importa`: embaralhar as regras não muda a decisão.
- [ ] **Step 2:** `CARGO_BUILD_JOBS=2 cargo test -p cardeal-regras-fiscais` → falha (não compila).
- [ ] **Step 3:** implementar. `destino`: `exterior` → Exterior; UF igual → Interna; senão Interestadual. `conflita`: mesma `tributo`, mesmas `condicoes`, mesma `prioridade`, vigências que se cruzam, ambas aprovadas.
- [ ] **Step 4:** testes passam; `cargo clippy -p cardeal-regras-fiscais --all-targets -- -D warnings` limpo.
- [ ] **Step 5:** commit `feat(fiscal): motor de regras por tributo — modelo e resolução`.

### Task 2: a biblioteca padrão

**Files:**
- Create: `crates/cardeal-regras-fiscais/src/biblioteca.rs`, `crates/cardeal-regras-fiscais/tests/cenarios.rs`

**Interfaces (Produces):**
```rust
pub const BIBLIOTECA_VERSAO: u32 = 1;
pub mod chave { pub const VENDA: &str = "venda"; pub const VENDA_USO_CONSUMO: &str = "venda_uso_consumo";
  pub const VENDA_CONSUMIDOR: &str = "venda_consumidor"; pub const VENDA_PRODUCAO: &str = "venda_producao";
  pub const BONIFICACAO: &str = "bonificacao"; pub const DEVOLUCAO_COMPRA: &str = "devolucao_compra";
  pub const TRANSFERENCIA: &str = "transferencia"; pub const REMESSA_CONSERTO: &str = "remessa_conserto";
  pub const REMESSA_DEMONSTRACAO: &str = "remessa_demonstracao"; pub const REMESSA_CONSIGNACAO: &str = "remessa_consignacao";
  pub const VENDA_ATIVO: &str = "venda_ativo"; pub const COMPRA_REVENDA: &str = "compra_revenda";
  pub const COMPRA_INDUSTRIALIZACAO: &str = "compra_industrializacao"; pub const COMPRA_USO_CONSUMO: &str = "compra_uso_consumo";
  pub const COMPRA_ATIVO: &str = "compra_ativo"; pub const DEVOLUCAO_VENDA: &str = "devolucao_venda";
  pub const BONIFICACAO_RECEBIDA: &str = "bonificacao_recebida"; pub const TRANSFERENCIA_RECEBIDA: &str = "transferencia_recebida";
  pub const RETORNO_CONSERTO: &str = "retorno_conserto"; pub const RETORNO_DEMONSTRACAO: &str = "retorno_demonstracao";
  pub const AJUSTE_INVENTARIO: &str = "ajuste_inventario"; pub const PERDA: &str = "perda"; pub const CONSUMO_INTERNO: &str = "consumo_interno"; }
pub fn operacoes_padrao() -> Vec<Operacao>;   // id = Id determinístico pela chave (UUID v5-like, estável entre versões)
pub fn regras_padrao() -> Vec<Regra>;         // fonte Biblioteca, estado Aprovada, vigência desde 2026-01-01
pub fn id_da_operacao(chave: &str) -> Id;
```
Códigos, nomes e CFOPs: exatamente a tabela do §4.3 do desenho. Ids das regras: `bib:<chave>:<caso>` com casos `interna`, `interna_st`, `inter`, `inter_st`, `inter_contrib`, `inter_nao_contrib`. A NFC-e (102) não tem regra interestadual.

- [ ] **Step 1:** teste `tests/cenarios.rs` com uma tabela `(chave, destino, destinatario, com_st, esperado)` cobrindo **todas** as células da tabela do §4.3 (uma linha por célula; `Some("6108")` para 100 interestadual não contribuinte; `None` = falta, para 102 interestadual e para qualquer operação com destino Exterior), e um teste `biblioteca_sem_empate` que roda `conflita` de cada regra contra as demais e espera `None`, e `ids_estaveis` (`id_da_operacao("devolucao_compra")` igual em duas chamadas e diferente do de `"venda"`).
- [ ] **Step 2:** roda → falha.
- [ ] **Step 3:** implementar a biblioteca.
- [ ] **Step 4:** passa.
- [ ] **Step 5:** commit `feat(fiscal): biblioteca padrão de operações e regras de CFOP`.

### Task 3: persistência, comandos e consultas no `mod-fiscal`

**Files:**
- Create: `crates/modulos/mod-fiscal/src/regras.rs` (tipos de comando/consulta), `crates/modulos/mod-fiscal/src/regras/sqlite.rs`
- Modify: `crates/modulos/mod-fiscal/{Cargo.toml,src/lib.rs,src/migracoes.rs,src/modulo.rs,src/manifesto.rs}`

**Migração v16 `fiscal_operacoes_e_regras`:**
```sql
CREATE TABLE fiscal_operacao (empresa BLOB NOT NULL REFERENCES nucleo_empresa(id), id BLOB NOT NULL,
  dados BLOB NOT NULL, -- Operacao em postcard (ajuste de uma da biblioteca ou operação própria)
  PRIMARY KEY (empresa, id)) STRICT, WITHOUT ROWID;
CREATE TABLE fiscal_regra (empresa BLOB NOT NULL REFERENCES nucleo_empresa(id), id TEXT NOT NULL,
  versao INTEGER NOT NULL, tributo TEXT NOT NULL, operacao BLOB, grupo_produto BLOB, produto BLOB,
  ncm_prefixo TEXT, origem INTEGER, uf_origem TEXT, uf_destino TEXT, destino TEXT, destinatario TEXT,
  regime_emitente TEXT, regime_destinatario TEXT, com_st INTEGER, resultado BLOB NOT NULL,
  prioridade INTEGER NOT NULL DEFAULT 0, vigencia_inicio INTEGER NOT NULL, vigencia_fim INTEGER,
  estado TEXT NOT NULL CHECK (estado IN ('rascunho','aprovada','inativa')),
  substitui TEXT, origem_regra TEXT NOT NULL CHECK (origem_regra IN ('usuario','replicada')),
  criada_por BLOB NOT NULL, criada_em INTEGER NOT NULL, aprovada_por BLOB, aprovada_em INTEGER,
  PRIMARY KEY (empresa, id, versao)) STRICT;
CREATE TABLE fiscal_documento_trilha (documento BLOB NOT NULL REFERENCES fiscal_documento(id),
  item INTEGER NOT NULL, tributo TEXT NOT NULL, regra TEXT NOT NULL, versao INTEGER NOT NULL,
  valor TEXT NOT NULL, motivo TEXT NOT NULL, PRIMARY KEY (documento, item, tributo)) STRICT, WITHOUT ROWID;
ALTER TABLE fiscal_documento ADD COLUMN operacao BLOB;
```
(Confirmar o nome real da tabela do documento depois da v7 — se for `fiscal_documento` renomeada, usar o nome vivo.)

**Interfaces (Produces):**
```rust
pub struct ConjuntoDeRegras { pub operacoes: Vec<Operacao>, pub regras: Vec<Regra> } // efetivo da empresa
impl ConjuntoDeRegras {
  pub fn operacao(&self, chave: &str) -> Result<&Operacao, String>; // "A operação Devolução de compra está desativada…"
  pub fn cfop(&self, operacao: &Operacao, ctx: &Contexto, item: &ItemDoContexto) -> Result<Decisao, String>;
}
#[cfg(feature="sqlite")] pub fn conjunto_da_empresa(c: &Connection, empresa: Id) -> Resultado<ConjuntoDeRegras>;
#[cfg(feature="sqlite")] pub fn gravar_trilha(c: &Connection, documento: Id, trilha: &[(u32, Decisao, &'static str)]) -> Resultado<()>; // apaga a do documento e grava
// Comandos (permissão fiscal.regras.editar, Risco::Alto, AUDITA):
pub struct GravarRegraDeCfop { pub id: Option<String>, pub condicoes: Condicoes, pub cfop: String, pub prioridade: i32, pub vigencia_inicio: Data } // id None = nova (id "emp:<uuid>"); id de regra da empresa = nova versão; id "bib:…" = substitui
pub struct EncerrarRegra { pub id: String, pub em: Data }
pub struct AjustarOperacao { pub id: Id, pub ativa: bool, pub natureza: String }
pub struct ReplicarRegra { pub id: String, pub empresas: Vec<Id> }
// Consultas (fiscal.regras.ver):
pub struct OperacoesFiscais;                         -> Vec<Operacao>
pub struct RegrasDaOperacao { pub operacao: Id }     -> Vec<RegraNaLista> { regra: Regra, descricao: String /* "interestadual, com ST, para contribuinte" */ }
pub struct SimularCfop { pub operacao: Id, pub produto: Id, pub cliente: Option<Id>, pub uf_destino: Option<String> } -> Result-like SimulacaoCfop { cfop: Option<String>, explicacao: String }
pub struct TrilhaDoDocumento { pub documento: Id } -> Vec<LinhaDaTrilha> { item: u32, cfop: String, explicacao: String }
```
Nomes registrados: `fiscal.gravar_regra_de_cfop.v1`, `fiscal.encerrar_regra.v1`, `fiscal.ajustar_operacao.v1`, `fiscal.replicar_regra.v1`, `fiscal.operacoes.v1`, `fiscal.regras_da_operacao.v1`, `fiscal.simular_cfop.v1`, `fiscal.trilha_do_documento.v1`. Permissões novas no manifesto: `fiscal.regras.ver` (Baixo), `fiscal.regras.editar` (Alto); conferir onde os papéis padrão recebem permissões (`cardeal-auth`) e dar as duas ao Administrador e ao papel com `fiscal.configurar`.

`conjunto_da_empresa`: biblioteca (`operacoes_padrao`, `regras_padrao`) com as operações sobrescritas pelas linhas de `fiscal_operacao`; regras da biblioteca sem as `substitui`das por linhas da empresa; mais as linhas da empresa (só a maior versão de cada id). `GravarRegraDeCfop` valida CFOP de 4 dígitos e o primeiro dígito coerente com o tipo da operação (saída 5/6/7, entrada 1/2/3) e chama `conflita` contra o conjunto efetivo; empate → erro de domínio com o id em conflito. Regra gravada nasce `Aprovada` com `aprovada_por = ctx.usuario`. `ReplicarRegra` grava cópia com `origem_regra = 'replicada'` em cada empresa da organização pedida em que o usuário tem `fiscal.regras.editar`; as outras são recusadas com a frase.

- [ ] **Step 1:** testes de integração (no `mod-fiscal`, padrão dos testes que já abrem uma base em memória com o despachante; procurar um teste existente de `fiscal.configurar_nfe.v1` e copiar o arranjo): `empresa_nova_tem_a_biblioteca` (23 operações, regra `bib:devolucao_compra:inter_st` presente); `editar_regra_da_biblioteca_substitui`; `editar_de_novo_gera_versao_2`; `encerrar_a_substituta_nao_devolve_a_original` (Review Focus 3); `empate_recusado`; `cfop_de_entrada_em_operacao_de_saida_recusado`; `desativar_operacao_aparece_no_conjunto`; `sem_permissao_recusa` (usuário sem `fiscal.regras.editar`); `simular_explica` (venda interna de produto sem ST → `5102`, explicação contém `Biblioteca padrão`).
- [ ] **Step 2:** falham.
- [ ] **Step 3:** implementar migração, sqlite, comandos, consultas, registro, manifesto, permissões.
- [ ] **Step 4:** `cargo test -p mod-fiscal` passa; `cargo test -p cardeal-distribuicao` (teste `contratos_das_telas` confere os tipos registrados) passa.
- [ ] **Step 5:** commit `feat(fiscal): operações e regras por empresa — tabelas, comandos e consultas`.

### Task 4: o estoque entrega os grupos do produto

**Files:**
- Modify: `crates/modulos/mod-estoque/src/produto_para_nota.rs` (e testes que constroem `ProdutoParaNota` à mão no workspace: `grep -rn "ProdutoParaNota {" crates`)

**Interfaces (Produces):** `ProdutoParaNota` ganha `pub grupos: Vec<Id>` (do grupo do produto até a raiz, o mais próximo primeiro); `produtos_para_nota` preenche.

- [ ] **Step 1:** teste `produtos_para_nota_traz_a_cadeia_de_grupos` (produto em C, C filho de B, B filho de A → `[C, B, A]`; produto sem grupo → `[]`).
- [ ] **Step 2:** falha. **Step 3:** implementar (a cadeia já é usada para o perfil efetivo — reaproveitar a mesma consulta). **Step 4:** `cargo test -p mod-estoque` e `cargo check --workspace` passam.
- [ ] **Step 5:** commit `feat(estoque): o produto para a nota traz a cadeia de grupos`.

### Task 5: venda, NFC-e e peças da OS pelo motor

**Files:**
- Modify: `crates/modulos/mod-fiscal/src/{tributacao.rs,montagem.rs,nfce.rs,nfe_venda.rs,nfce_os.rs}`
- Create: `crates/modulos/mod-fiscal/src/cfop.rs` (a ponte: contexto a partir de `Emitente`/`Destinatario`/`ProdutoParaNota`, e a regra virtual do cadastro)

**Interfaces:**
- Consumes: `ConjuntoDeRegras::{operacao,cfop}` (Task 3), `ProdutoParaNota.grupos` (Task 4), `com_st` (Task 1).
- Produces:
```rust
pub(crate) fn contexto(emitente: &Emitente, destinatario: Option<&Destinatario>, operacao: &Operacao, data: Data) -> Contexto;
pub(crate) fn item_do_contexto(p: &ProdutoParaNota, ncm: &str, com_st: bool) -> ItemDoContexto;
pub(crate) fn regras_do_cadastro(p: &ProdutoParaNota, operacao: &Operacao) -> Vec<Regra>; // virtuais, só p/ chaves VENDA e VENDA_CONSUMIDOR; id "cad:<produto>:interna|inter"
pub(crate) type Trilha = Vec<(u32, Decisao, &'static str)>;
```
`tributar` deixa de devolver CFOP (só impostos). `montar_nfce(emitente, venda, produtos, serie, numero, regras: &ConjuntoDeRegras, data: Data, trilha: &mut Trilha)` e `montar_nfe(...mesmo acréscimo...)`; `cfop_interestadual` some. NFC-e usa a operação `VENDA_CONSUMIDOR` e destinatário `ConsumidorFinal`; NF-e de venda e das peças da OS usa `VENDA`, com `TipoDestinatario` pelo `indicador_ie` (Contribuinte → Contribuinte; Isento/NaoContribuinte → NaoContribuinte). Os chamadores sqlite carregam `conjunto_da_empresa`, passam a data da emissão, gravam `operacao` no documento e `gravar_trilha` na mesma transação. A natureza da operação da nota vem de `operacao.natureza`.

- [ ] **Step 1:** testes em `montagem.rs`: os existentes passam a construir `ConjuntoDeRegras` pela biblioteca (helper de teste `regras_padrao_para_teste()`), com as mesmas asserções de CFOP (5102, 6102, 5405, 6404); novos: `nao_contribuinte_interestadual_sai_6108`; `cfop_do_cadastro_vence_a_biblioteca` (perfil com `cfop_saida_dentro_uf = 5405` sem CST de ST → 5405 — Review Focus 2); `empresa_sem_linhas_sai_igual` (Review Focus 1: integração com base nova, venda interna, NFC-e com CFOP 5102 e trilha com `bib:venda_consumidor:interna`); `sem_regra_recusa_a_nota` (empresa encerra `bib:venda_consumidor:interna` → montagem devolve a frase).
- [ ] **Step 2:** falham. **Step 3:** implementar. **Step 4:** `cargo test -p mod-fiscal -p mod-pdv -p mod-vendas -p mod-os` passam; `scripts/contrato_sefaz_api.sh` só se o checkout do sefaz-api estiver disponível (senão registrar que não rodou).
- [ ] **Step 5:** commit `feat(fiscal): venda, NFC-e e peças da OS tiram o CFOP das operações`.

### Task 6: devolução de compra, devolução de venda e transferência pelo motor

**Files:**
- Modify: `crates/modulos/mod-fiscal/src/{devolucao_compra.rs,devolucao_venda.rs,transferencia.rs}`, `crates/modulos/mod-compras/src/devolucao.rs` (o `emitir_nfe` sqlite), e os chamadores de transferência/devolução de venda.

**Interfaces:** `montar_nfe_de_devolucao(..., regras: &ConjuntoDeRegras, data: Data, trilha: &mut Trilha)`; idem `montar_nfe_de_devolucao_de_venda` e `montar_nfe_de_transferencia`. Somem `cfop_da_devolucao` e `cfop_da_transferencia`. `cfop_da_devolucao_de_venda` fica **só** para a exceção 5101/6101 → 1201/2201 (motivo na trilha: `copiado da nota de origem`); os demais casos vão pela operação `DEVOLUCAO_VENDA`. Operações: `DEVOLUCAO_COMPRA`, `DEVOLUCAO_VENDA`, `TRANSFERENCIA`. Destinatário da devolução de compra = o fornecedor (contribuinte, pelo `indicador_ie` dele).

- [ ] **Step 1:** testes: os existentes com o conjunto da biblioteca e as mesmas asserções (5202, 6202, 5411, 6411, 5152, 6152, 1202, 2202, 1411, 2411); novos: `devolucao_de_producao_propria_copia_a_origem` (5101 → 1201, motivo na trilha); `operacao_120_desativada_recusa_a_nfe_mas_mantem_a_devolucao` (Review Focus 5, em `mod-compras`: `DevolverAoFornecedor` ok, `EmitirNfeDaDevolucao` → erro com `está desativada`, estoque e título iguais ao de antes da emissão); `remontar_rejeitada_troca_a_trilha` (Review Focus 4: emite rejeitada, substitui a regra `bib:devolucao_compra:interna` por 5949, reenvia; documento com 5949 e trilha com uma linha por item, não duas).
- [ ] **Step 2:** falham. **Step 3:** implementar. **Step 4:** `cargo test -p mod-fiscal -p mod-compras -p mod-vendas` passam.
- [ ] **Step 5:** commit `feat(fiscal): devoluções e transferência tiram o CFOP das operações`.

### Task 7: Configurações › Fiscal › Operações e regras

**Files:**
- Create: `crates/cardeal-desktop/src/tela_fiscal/regras.rs`
- Modify: `crates/cardeal-desktop/src/tela_fiscal.rs` (`SecaoFiscal::Regras`, título "Operações e regras", descrição "O CFOP de cada nota sai daqui"), `crates/cardeal-desktop/src/demo_app.rs` (cena `config-fiscal-regras`); componentes novos só se faltar algum (procurar antes em `docs/12-ui-ux.md` §7.1).

Conteúdo, nesta ordem: `Grade` de operações (código, nome, tipo, ativa) com `AcoesRegistro` (ativar/desativar, editar natureza); ao escolher uma, `Grade` de regras de CFOP (condições em português, CFOP, vigência, origem: "Biblioteca padrão" / "Cadastro do produto" / "Sua") com nova / editar / encerrar / replicar (este só se a organização tiver mais de uma empresa); diálogo da regra com os campos de `Condicoes` como seletores (vazio = "Qualquer"); bloco **Simular** (operação, produto, cliente opcional, UF) mostrando o CFOP e a explicação ou a frase da falta. Aviso fixo no topo: "Os CFOPs da biblioteca padrão são sugestões a confirmar com o seu contador." Sem permissão `fiscal.regras.editar`, tudo em leitura.

- [ ] **Step 1:** teste de tela no padrão de `tela_fiscal.rs` (`desenhar` com motor de teste): `aba_regras_mostra_a_biblioteca` (acha "Devolução de compra" e "5202") e `gravar_regra_pelo_dialogo` (preenche e grava; a lista mostra "Sua").
- [ ] **Step 2:** falham. **Step 3:** implementar. **Step 4:** testes passam; `cargo xtask verificar-ui` limpo; skill `conferir-e-polir-tela` nos três tamanhos com a cena nova.
- [ ] **Step 5:** commit `feat(fiscal): tela de operações e regras de CFOP`.

### Task 8: Compras › Devoluções

**Files:**
- Create: `crates/cardeal-desktop/src/tela_compras/devolucoes.rs` (a aba: lista, nova, ficha)
- Modify: `crates/cardeal-desktop/src/tela_compras.rs` (`AbaCompras::Devolucoes`, entre Notas e Pedidos), `crates/cardeal-desktop/src/tela_compras/devolucao.rs` (extrair a seção de itens e motivo para ser usada pela aba e pelo diálogo da nota, sem cópia), `crates/modulos/mod-compras/src/devolucao.rs` (consulta nova), `crates/cardeal-desktop/src/demo_app.rs` (cena `compras-devolucoes`)

**Interfaces (Produces):**
```rust
pub struct DevolucoesDoPeriodo { pub de: Data, pub ate: Data } // compras.entrada.ver
  -> Vec<DevolucaoNaLista> { devolucao: DevolucaoAoFornecedor, fornecedor_nome: String, numero_nota: String, nfe: Option<mod_fiscal::DocumentoResumo> }
pub struct NotasDevolviveis { pub busca: String } // notas Confirmadas com saldo a devolver, até 50
  -> Vec<NotaDevolvivel> { nota: Id, fornecedor_nome: String, numero: String, emissao: Data, valor: Dinheiro }
```
Nomes: `compras.devolucoes_do_periodo.v1`, `compras.notas_devolviveis.v1`. O estado da NF-e vem de `mod_fiscal` por função pública (mesmo caminho de `DocumentoDaDevolucao`), nunca lendo a tabela do fiscal.

Tela: `FaixaKpi` (Devolvido no mês, Crédito com fornecedores — soma de `credito` em aberto via função pública do financeiro se existir, senão omitir este KPI e registrar —, NF-e a emitir); `BarraFiltros` (busca fornecedor/nota, `SeletorMes`, situação da NF-e); `Grade` (data, fornecedor, nota, valor, abatido/crédito, NF-e com `Etiqueta`); botão primário **Nova devolução** → diálogo: busca em `NotasDevolviveis`, escolhe a nota, abaixo a seção de itens/motivo extraída; **ficha**: itens, valores, crédito, operação "120 — Devolução de compra", CFOP de cada item com "Ver por quê" (`fiscal.trilha_do_documento.v1`), Emitir / Reenviar / PDF / "Ver em Notas fiscais".

- [ ] **Step 1:** testes: em `mod-compras`, `devolucoes_do_periodo_lista_com_a_nfe` e `notas_devolviveis_some_a_nota_toda_devolvida`; em `tela_compras.rs` (padrão do teste existente perto da linha 2200), `aba_devolucoes_faz_e_emite` (abre a aba, nova devolução de uma nota, emite; a linha mostra a NF-e e a ficha mostra a operação 120).
- [ ] **Step 2:** falham. **Step 3:** implementar. **Step 4:** testes passam; `verificar-ui`; `conferir-e-polir-tela` nos três tamanhos com `compras-devolucoes`.
- [ ] **Step 5:** commit `feat(compras): aba Devoluções — fazer a devolução e emitir a NF-e pela operação`.

### Task 9: Notas fiscais e cadastro do produto

**Files:**
- Modify: `crates/cardeal-desktop/src/tela_notas.rs` (no detalhe: a operação e, por item, o CFOP com "Ver por quê"), `crates/cardeal-desktop/src/tela_estoque/fiscal.rs` (campos `CFOP de saída na UF/fora da UF`: fora do formulário de edição; quando preenchidos, em leitura com "Remover" e a frase "Prefira uma regra em Configurações › Fiscal › Operações e regras")

- [ ] **Step 1:** testes de tela: `detalhe_da_nota_mostra_a_operacao`; `perfil_fiscal_sem_cfop_nao_mostra_os_campos`; `perfil_com_cfop_mostra_em_leitura_e_remove`.
- [ ] **Step 2:** falham. **Step 3:** implementar. **Step 4:** passam; `verificar-ui`; captura das duas telas.
- [ ] **Step 5:** commit `feat(fiscal): a nota mostra a operação e o porquê do CFOP; CFOP sai do cadastro do produto`.

### Task 10: documentação e verificação final

**Files:**
- Modify: `docs/10-modulo-fiscal.md` (seção do motor de operações), `docs/modulos/fiscal.md`, `docs/modulos/compras.md` (aba Devoluções), `docs/19-estado-e-processo.md` (estado: motor fase CFOP; próximo: IBS/CBS; corrigir "branch gustavo" → `lunno`), `docs/contratos-internos.md` (se algum contrato listado mudou: `ProdutoParaNota`, `montar_*`), ADR nova `docs/adr/0023-motor-fiscal-por-operacoes.md` (decisão: regras por tributo, biblioteca no código, empresa guarda só o que é dela).

- [ ] **Step 1:** escrever os docs.
- [ ] **Step 2:** `cargo fmt --check && CARGO_BUILD_JOBS=2 cargo clippy --workspace --lib --bins --tests -- -D warnings && cargo xtask verificar-ui && cargo xtask verificar-wasm && CARGO_BUILD_JOBS=2 cargo test --workspace` → tudo verde (contar os testes e registrar o número).
- [ ] **Step 3:** commit `docs(fiscal): motor por operações — ADR-0023, estado e módulos`.
