# 19 — Estado atual e processo de trabalho

> **Leia este documento primeiro.** Ele diz o que existe agora e onde continuar. O histórico das
> sessões até 2026-12-05 está em [19-historico.md](19-historico.md); o fino, no `git log`.
> Mantenha este arquivo curto: estado e pendências, não diário. Se ele mentir sobre o
> repositório, é pior que não existir.


> **2026-12-16** — o plano de contas em que se lança é o financeiro 01–06 do modelo do cliente, e o
> DFC gerencial é lido por ele (`docs/modulos/financeiro.md` §6.12). Não volte a separar o plano
> em "Entradas/Saídas" nem a criar categoria fora de um grupo do plano.

## 0. Estado em 2026-12-10

**Produto:** o app se chama **Lunno** (crates, binário e pacotes seguem "Cardeal"). Foco: comércio e
serviços de pequeno porte (MVP: fiscal forte, financeiro para leigos, módulos básicos uniformes; sem
IA, Open Banking ou integrações). Branch de trabalho: `lunno` (uma branch só, rumo à produção;
compartilhada entre o Igor e o gust-code — `git fetch` antes de enviar). A `gustavo` está toda
contida na `lunno` e pode ser apagada.

**O que está em uso:**
- Desktop (Windows e Linux/RPM) com o motor no processo; servidor multi-tenant numa VPS atrás do
  Cloudflare Tunnel; cliente web mínimo (login, conta, equipe, empresas, clientes).
- Windows: instalador por usuário (`cargo xtask empacotar-windows`, Inno Setup; a release publica
  Linux e Windows), ícone e versão no .exe, atualização pela pílula "Atualizar para vX" na barra de
  título (baixa, confere o SHA-256, troca o .exe em uso e reabre), log em `%APPDATA%\Lunno\logs`
  sem dado pessoal e aviso de travamento (`docs/build/empacotamento.md`, `atualizacao.md`,
  `docs/13-observabilidade.md` §1.1).
- Módulos distribuídos: empresa, clientes, estoque, financeiro, vendas, pdv, compras, os,
  orcamentos, agenda, fiscal. Os seis verticais (crm, alugueis, combustivel, hotelaria, industria,
  contabil) são crates vazios.
- Fiscal: NF-e, NFC-e (com contingência offline assinada pelo Cardeal) e DF-e pelo `sefaz-api`;
  NFS-e nacional emitida direto (primeira autorizada em produção em 2026-12-02); SPED EFD
  (regime normal e Simples quando a UF obriga); manifestação do destinatário.
- **Motor fiscal por operações, fase CFOP** (ADR-0023): toda nota tira o CFOP das regras da
  operação e guarda o porquê; Configurações › Fiscal › Operações e regras; Compras › Devoluções
  com a NF-e pela operação 120.
- **IBS e CBS** (ADR-0024, NT 2025.002-RTC): grupo por item e totais na NF-e, NFC-e e
  contingência, com a regra de 2026 na biblioteca. **Tributos aproximados (Lei 12.741)** pela
  tabela do IBPT importada em Configurações › Fiscal (sem fonte, a nota sai sem o texto).
- **Primeiro uso:** depois do primeiro acesso abre a configuração inicial passo a passo (faixa no
  alto das Configurações: empresa → "vai emitir notas?" → certificado, inscrição, teste/produção,
  NFC-e, NF-e → equipe), tudo pulável; reabre pelos Primeiros passos. Papéis da empresa criados e
  atribuídos em Configurações › Usuários e acesso (`docs/08` §3.2).
- Grupo de CNPJs numa base (ADR-0017): clientes e catálogo são da organização; o resto é de cada
  CNPJ, e os carregamentos por id filtram a empresa da sessão.
- Segurança: Argon2id, TOTP, cofre AES-256-GCM (chave protegida pelo DPAPI no Windows), permissão
  por comando, idempotência obrigatória no servidor.

**Verificação:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo xtask verificar-ui`, `cargo xtask verificar-wasm` e `cargo test --workspace` (CI em
`.github/workflows/ci.yml`). Nesta máquina (8 GB), use `CARGO_BUILD_JOBS=2` e não rode duas
compilações ao mesmo tempo (o rust-analyzer conta como uma).

## 1. Onde retomar

0. **Telas nos três tamanhos** (1280/1536/1920 lógicos; skill `conferir-e-polir-tela`). Revisão de
   2026-12-09 e 2026-12-10 nas telas principais e nas novas (Fiscal, papéis, assistente, devoluções,
   aprovações, extrato; Configurações em duas colunas de cartões, `ColunasCartoes`): o que cortava
   texto ou rolava de lado foi corrigido. Ainda abertos:
   - Compras › Pedidos a 1280: o painel "Para resolver hoje" e os KPIs (que repetem atrasados e
     rascunhos) empurram a lista para baixo da dobra;
   - Financeiro › A receber › Cobrança a 1280: a fila da régua, os KPIs e o gráfico de atraso vêm
     antes, e "Quem está devendo" só aparece rolando (a fila do dia é o trabalho principal; avaliar
     se o gráfico pode ficar ao lado dos KPIs ou recolhido);
   - a cena `vendas` da demo não tem pedido (só o estado vazio).
1. **Motor fiscal, próxima fase: ICMS e PIS/COFINS** no mesmo formato de regras (spec
   `docs/especificacoes/2026-12-05-motor-fiscal-por-operacoes.md`), e o markup lendo o motor. A
   transferência usa `com_st = false` até o ICMS por item. Pendências do IBS/CBS no ADR-0024
   (tabela de `cClassTrib`, IS, `gTribRegular`, crédito presumido, grupo do Simples).
2. **Uniformizar os módulos** no padrão da tela de OS (listagem, ficha, ações).
   - **Listagens: concluído.** Todas as de registro usam `BarraFiltros` + `Ordenacao` (busca sem
     acento, por palavras): Notas fiscais, Orçamentos, Compras (2026-12-09); Estoque › Preços e
     Lote, Peças a comprar da OS, Cheques, Cobrança, Recorrências e Finanças pessoais
     (2026-12-10). Sem ordenação de propósito: relatórios (DRE, balancete, DFC), a lista de
     usuários (poucas linhas, no cartão de Configurações), as faturas por cartão e a busca de
     Recorrências (diálogo com poucas regras).
   - **Fichas e ações: falta conferir.** As telas de detalhe (cliente, produto, nota, pedido…) e
     as ações de cada módulo ainda não foram postas lado a lado com a ficha da OS.
   - `GraficoBarrasHorizontais` aceita `tom` por linha (magnitudes sem seta ▲/▼; a Cobrança usa
     para o atraso esquentar de cor). Visão, Custos e Finanças pessoais seguem pelo sinal.
3. **Auditoria fiscal ponta a ponta** (contingência, DF-e automático) contra o `sefaz-api`; conferir
   o SPED gerado no PVA com dados reais; conferir com o contador as tabelas do Simples, MVAs e
   alíquotas.
4. **Modo remoto do desktop:** as chamadas ao servidor são síncronas na thread da tela; o disjuntor
   limita o travamento a um pedido, mas um transporte assíncrono por canal seria o certo se o
   remoto virar o uso principal.
5. **Comentários com histórico** no código ("antes/agora", datas de revisão): mover para o git
   quando tocar no arquivo.
6. **Para observar:** o teste `impressora::testes::a_porta_padrao_e_os_erros_que_se_entendem`
   falhou uma vez numa rodada completa do `cardeal-desktop` (2026-12-10) e passou ao repetir.
   Depende de uma porta TCP local fechada; se voltar a falhar, é corrida com outro teste ou o
   tempo de conexão.
7. **Fora do repositório (Igor):** confirmar se os segredos vazados no histórico do `sefaz-api`
   (§2) já foram trocados; enquanto não, a chave do Firebase admin e a chave AES dos certificados
   A1 continuam valendo.

## 2. Decisão estratégica registrada: por que Rust, não C#/.NET

Em 2026-09-02 avaliamos um projeto irmão do mesmo autor, **SistemaX** (`../sistemax`), um ERP
em .NET 10 + React/WebView2 com a *mesma tese* (financeiro como coração, eventos de
integração idempotentes, FSM explícita, plugin de módulo sem `if` sobre módulo concreto).
A avaliação foi honesta e favorável ao SistemaX em vários pontos — arquitetura de domínio
madura, 1.075 testes reais, motor fiscal próprio testado para os 3 regimes. Mas:

1. **O HEAD do SistemaX não compila** — `IBackupManager`/namespace `Backup` referenciado em
   4 arquivos desde o commit inicial, nunca implementado. Não há CI contínuo (só dispara em
   tag de release), e o próprio guia de processo do projeto manda validar build só "nos
   projetos tocados" — exatamente o buraco que deixou uma peça transversal quebrada por
   27 commits sem ninguém notar.
2. **WebView2 + React tem um teto físico de RAM (~200–400 MB)** que nenhuma quantidade de
   bom código C# resolve — é escolha de stack, não bug. Isso conflita direto com o Pilar I
   deste projeto (doc 02): meta de ~90 MB no terminal PDV.
3. O motor fiscal próprio do SistemaX — seu maior trunfo concreto — deixou de ser um
   diferencial relevante quando o usuário decidiu usar uma **API externa** (`sefaz-api`,
   também em `Develop/`) para emissão fiscal nos dois projetos.

**Decisão:** seguir com Cardeal. Ver a conversa completa para o raciocínio detalhado; este
parágrafo existe para que ninguém reabra essa discussão sem contexto.

Nota à parte, sem relação com a decisão acima: o `sefaz-api` tem um `AUDIT_REPORT.md`
documentando **segredos vazados no histórico do git** (chave privada do Firebase admin +
chave AES-256 de descriptografia de certificado A1, commit `695d473`) que **ainda precisam
ser rotacionados**. Isso é urgente e independente de qualquer decisão de arquitetura.

## 3. O processo que este projeto segue

Isto é o que muda de "só código" para "processo replicável". Uma IA nova (ou você, em três
meses) deve seguir isto, não reinventar.

### 3.1 Documentação antes de código

A arquitetura inteira (docs 00–18, ADRs, specs de módulo, `contratos-internos.md`) foi
escrita **primeiro**, por completo, antes de qualquer linha de Rust. Código implementa o que
já está especificado; não inventa arquitetura ad hoc. Quando um crate precisa de uma decisão
que a documentação não cobre, a decisão é tomada e **a documentação é atualizada no mesmo
lote de trabalho** — nunca só no código.

### 3.2 Domínio primeiro, storage por último

Todo crate novo começa pelo **domínio puro**: tipos, invariantes, regras — sem tocar banco,
sem `async`, sem I/O. Onde o domínio precisaria de persistência, ele recebe uma **trait
mínima local** (porta) em vez de esperar o crate de storage existir — exemplo real:
`cardeal_ledger::PortaRazao`, que `cardeal-storage` vai implementar quando nascer, mas que já
permite testar `Razao::registrar`/`estornar`/`confirmar`/`liquidar` em memória, hoje. Isso
está documentado no próprio `lib.rs` de cada crate, na seção "o que falta".

**Por quê:** permite construir e provar corretas as partes centrais (o Razão, a
autenticação) fora de ordem de dependência, sem bloquear em uma peça de infraestrutura que
ainda não existe — e sem gerar código descartável quando ela existir (a porta vira o ponto
de encaixe, não é jogada fora).

### 3.3 Nunca commitar sem verificar o workspace inteiro

Antes de qualquer commit:

```bash
cargo check --workspace     # a TOTALIDADE do workspace, não só o crate tocado
cargo test -p <crate-tocado>
cargo fmt -p <crate-tocado>
cargo fmt --check -p <crate-tocado>
```

Esta é a lição direta do §2: o SistemaX ficou quebrado desde o commit 1 porque o processo
dele só validava "os projetos tocados". Aqui, `cargo check --workspace` roda sempre — mesmo
quando o crate tocado é pequeno, mesmo quando parece óbvio que não afeta o resto.

### 3.4 Todo tipo novo com invariante ganha teste — e propriedade, quando fizer sentido

Toda regra documentada (soma zero do lançamento, bloqueio progressivo, dígito verificador de
CPF/CNPJ) tem teste unitário provando o caso concreto **e**, quando existe uma propriedade
algébrica (ex.: "qualquer sequência de partidas só constrói se a soma for zero"), um teste
`proptest` cobrindo centenas de casos gerados. Criptografia real (Argon2id) é testada de
verdade — nunca mockada.

### 3.5 Consciência de custo (tokens, tempo, subagentes)

Este projeto foi construído sob restrição explícita de custo em vários pontos da conversa.
Práticas adotadas:

- Implementação direta (sem subagente) para trabalho sequencial bem definido — mais barato e
  sem risco de rate limit de sessão de outro modelo.
- Escopo pequeno por lote: um crate ou uma fatia clara de domínio por vez, sempre fechado
  (compila, testa, formata, documenta) antes de começar o próximo.
- Quando subagentes Sonnet foram usados para tarefas grandes (ADRs, specs de módulo), o
  prompt trazia todo o contexto necessário para não exigir exploração cara.

### 3.6 Convenção de commit

Mensagens em português, explicando o **porquê**, não só o que mudou; corpo lista o que foi
testado. Um commit por incremento coerente (um crate, uma feature de domínio) — não um commit
gigante por sessão. Nenhum commit é feito sem os quatro comandos de §3.3 passarem.

## 4. Não repita isto

- **Não construa UI com `egui` cru numa tela.** Toda tela (`crates/cardeal-desktop/src`) é
  composta só por componentes de `cardeal-ui` (Atomic Design). Sem `egui::Frame`, `Stroke`,
  `Color32`, `ui.painter`, `ui.separator`, `ui.label`, `ui.button` etc. Se o componente não
  existe, **crie-o em `cardeal-ui` primeiro** (camada certa + galeria) e depois use. Antes de criar,
  procure o que já existe (`docs/12-ui-ux.md` §7.1). Rode `cargo xtask verificar-ui` antes de
  commitar UI. Regra completa: [ADR-0015](adr/0015-atomic-design-obrigatorio-na-ui.md). A dívida
  antiga foi zerada; a catraca (`xtask/ui-baseline.toml`, vazio) agora é "zero permitido".
- **Não monte uma listagem à mão, nem com componentes soltos.** Usar só `Grade` não basta: a barra de
  busca/filtro, o clique de ordenação e a coluna Editar/Excluir são padrões, e cada um virou
  componente (`BarraFiltros`, `Ordenacao`, `AcoesRegistro`) exatamente porque cinco telas os
  copiavam e divergiam (2026-09-21). Receita em `docs/12-ui-ux.md` §7.1; o xtask barra a cópia.
- Não relance subagentes Sonnet "grandes" sem necessidade clara — o histórico desta sessão
  teve quedas por limite de taxa; prefira trabalho direto e incremental.
- Não escreva código de um crate sem antes checar se `docs/contratos-internos.md` já fixa a
  assinatura — se fixar, implemente exatamente aquilo; se um crate exigir mudar a assinatura
  lá, atualize o documento no mesmo commit.
- Não commite sem `cargo check --workspace` limpo. Não existe exceção "é só um crate
  pequeno" — foi exatamente esse raciocínio que quebrou o SistemaX.
- Não assuma que o push para o GitHub já aconteceu — confira `git log origin/master` (ou
  peça para o usuário confirmar) antes de depender disso.
- Não invente um construtor que não existe (ex.: um fantasma de `Ctx::testavel(...)`) só
  para destravar um teste — antes de escrever o teste de uma função `pub fn` que roda fora
  do `Despachante`, confira se dá para montar um `Ctx` de verdade (`Ctx::de_sessao` — ver
  §1.2 do [histórico](19-historico.md)). Descobrir isso só na hora do teste de integração (como aconteceu com
  `mod-compras`) é sinal de que o design da função deveria ter checado isso mais cedo.
- CNPJ de teste inventado (dígitos "aleatórios") quase sempre falha o dígito verificador
  real — use `11222333000181` (já usado em vários testes) ou gere um novo com o algoritmo
  do módulo 11 antes de colar no teste; não adivinhe.

## IBS e CBS no motor fiscal (2026-12-09, ADR-0024)

O regime normal destaca o grupo `IBSCBS` por item e o `IBSCBSTot` nos totais da NF-e e da NFC-e
(também na contingência local e no `sefaz-api`, conferidos contra o XSD `PL_010h`). A regra de 2026
vem da biblioteca (CST 000, `cClassTrib` 000001, IBS 0,1% e CBS 0,9%); de 2027 a empresa grava a
sua em Configurações › Fiscal › IBS e CBS, que avisa quando não há regra em vigor. A trilha da nota
mostra a regra de cada item. O Simples, a devolução de compra e a transferência saem sem o grupo.
**A contabilidade precisa validar** o CST/`cClassTrib` padrão e a base (valor − ICMS − PIS − COFINS).
`sefaz-api` no servidor em `c8f12de` (rollback: imagem `adcddc6`; a de `2525254` foi perdida no
reinício do Docker). Falta a tabela de `cClassTrib`, IS e `gTribRegular`.

Lembrete operacional: após reinício do servidor Windows o Docker Desktop **não sobe sozinho**; subir
pela tarefa agendada (`Docker Desktop.exe` na sessão do `igorg`).

## Plano padrão garantido no financeiro (2026-12-10)

`financeiro.garantir_plano_padrao.v1` completa o plano e as categorias de qualquer empresa (antiga ou
nova) sem tirar nada: liga categorias soltas à conta certa por nome, aplica a gestão financeira e
classifica a receita de OS/venda/PDV sem categoria. Roda ao abrir o Financeiro (uma vez por sessão) e
pelo botão da aba Plano de contas › Plano completo. Detalhes em `docs/modulos/financeiro.md`.
Pendente: DE/PARA padrão com o plano referencial da RFB; conta a pagar de outro módulo segue sem
categoria por adivinhação (decisão de 5/dez).

## Instalar e atualizar (2026-12-10)

Cuidados de atualização: cópia da base antes de abrir com versão nova do programa
(`copias-antes-de-atualizar/`), recusa de base mais nova que o programa, `cardeal-desktop
--versao`. Lançamento: `cargo xtask lancar-versao X.Y.Z [--publicar]` e o ensaio dos instaladores
no GitHub (workflow `release`, disparo manual: instala o `.rpm` e o `.exe` de verdade, sem publicar).
A única release publicada continua a v0.2.0 (setembro, sem instalador do Windows): **ninguém recebe
o trabalho de dezembro até marcar a v0.3.0**. Detalhes em `docs/build/atualizacao.md` §5.

## Relatórios por tela e assistente (2026-12-10)

- **Central de relatórios** (`central_relatorios/`): o botão "Relatórios" do cabeçalho (ligado por área em
  `main.rs`, desenhado pelo `LayoutTela`) abre um diálogo com 4 relatórios da área — Vendas (por produto,
  por classe, pedidos por dia, devoluções), Estoque (posição, por classe, curva ABC, reposição), Compras e
  devoluções (pedidos, por fornecedor, devoluções ao fornecedor, por fornecedor), OS (resultado, peças,
  receita por produto, resumo) e Financeiro (resultado por categoria, recebimentos, pagamentos, em aberto).
  Período pré-carregado (`PeriodoRapido`), filtro de **classe mercadológica** (`EstadoRecorte`: vale a
  subárvore) onde há produto e de **categoria do plano de contas** no Financeiro; prévia na tela
  (`PreviaRelatorio`, cardeal-ui) e "Gerar PDF"/"Exportar Excel" (modelo `relatorio.rs`, o mesmo do Financeiro).
  Para criar um relatório novo: uma função `fn(&Contexto) -> Result<Relatorio, String>` e uma entrada no `catalogo()` da área.
- Financeiro não tem classe mercadológica (o título não carrega produto): ali o corte é a categoria do plano.
- **Assistente de configuração**: novo passo "Plano de contas" (monta o plano padrão ao chegar).
- Cenas de captura: `relatorios-<vendas|estoque|compras|os|financeiro>[-n]`.
