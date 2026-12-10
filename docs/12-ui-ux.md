# 12 — UI/UX: o design system Rubro e a tela O Pulso

## 1. Princípios de interface

1. **O dinheiro é a tela inicial.** Não existe "Dashboard". Existe **O Pulso** — a visão viva do caixa,
   passado e futuro. É a primeira entrada da sidebar e a tela que abre ao entrar.
2. **Densidade honesta.** ERP é ferramenta de trabalho, não landing page. Muita informação por tela,
   organizada por hierarquia visual — não por espaço em branco.
3. **Teclado primeiro.** Toda ação tem atalho. O operador de balcão nunca precisa do mouse.
4. **Vermelho é significado, não decoração.** No lunno vermelho é só `negativo` (saída, atraso,
   erro); a marca — ação primária, item ativo, identidade — é violeta (§2.1). Até 2026-11-06 a
   marca era o vermelho Rubro do Cardeal, e numa tela de financeiro a aba ativa e o botão primário
   competiam com o valor a pagar.
5. **Nada pisca, nada gira sem motivo.** Animação existe para explicar transição de estado; nunca
   para entreter. E animação custa energia (Pilar I).
6. **Números são tabulares.** Toda coluna monetária alinha as casas decimais. Sempre.
7. **Erro é conversa, não código.** Ver [doc 09 §3](09-protocolo-api.md).
8. **A marca fala alto num lugar só.** Dentro do programa ela fica quieta: botão principal, item
   ativo, foco, aba ativa. Onde ela ocupa espaço é a entrada (`TelaEntrada`: painel noturno com a
   lua crescente). Uma tela de trabalho não ganha fundo colorido, gradiente nem ilustração.

### 1.1 O que deixa a tela com cara de modelo pronto (e o que fazemos no lugar)

| Evite | Faça |
|---|---|
| Rótulo em CAIXA ALTA espaçada acima de todo valor | Caixa de frase (`Sobrelinha` já converte; siglas ficam: OS, CNPJ, NF-e) |
| Quatro cartões iguais com borda **e** sombra lado a lado | Uma `FaixaKpi`: uma moldura, células separadas por fios |
| Painel inteiro pintado de verde/laranja/rosa para dar "clima" | `Painel::realce(tom)`: superfície normal e um filete no tom à esquerda |
| Total de OS, preço, valor de nota em verde | `ValorDinheiro` é neutro; `.por_sinal()` só em entrada/saída, saldo, lucro |
| Botão principal vermelho/verde conforme o assunto | Principal sempre na cor da marca; o rótulo diz o assunto |
| "Editar" roxo e "Excluir" vermelho em toda linha | `AcoesRegistro` em cinza; a cor acende na linha sob o ponteiro |
| Linha vertical entre toda coluna da grade | Só fios entre linhas (a `Grade` reparte a largura sozinha; não há alça de redimensionar) |
| Faixa de ações sozinha no topo e as abas numa segunda faixa | `LayoutTela::mostrar_com_abas`: abas e ações na mesma linha |

## 2. Paleta

### 2.1 Marca (Lua, violeta — no código ainda `Rubro`)

A escala da marca do lunno, desde 2026-11-06 (antes, o vermelho Rubro do Cardeal: `#EF443B` no
500). O tipo em `cardeal-ui` continua `Rubro` e os campos `rubro`/`rubro_ativo`, para não mexer em
cada componente; os valores são estes. A marca gráfica está em `assets/marca/` (lua crescente).

| Token | Hex | Uso |
|---|---|---|
| `rubro-50` | `#F4F2FE` | Fundo de destaque muito sutil, linha selecionada |
| `rubro-100` | `#E9E5FD` | Fundo de badge, hover de item de menu |
| `rubro-200` | `#D4CCFB` | Bordas suaves, divisórias em contexto da marca |
| `rubro-300` | `#B3A5F7` | Ilustração, gráfico secundário |
| `rubro-400` | `#8F7AF2` | Hover do botão primário; a marca como texto no tema escuro |
| **`rubro-500`** | **`#5B45E0`** | **Cor da marca. Botão primário, indicador ativo, logotipo** (branco sobre ela: 6,2:1) |
| `rubro-600` | `#4B35C7` | Pressionado, texto sobre fundo claro |
| `rubro-700` | `#3D2BA3` | Texto da marca em superfície muito clara |
| `rubro-800` | `#30237F` | Marca em fundo escuro |
| `rubro-900` | `#231A5C` | O tom mais fundo |

O "fechar" da barra de título fica vermelho no hover (`Rubro::FECHAR_JANELA`, `#C42B1C`): é a
convenção do sistema, não a marca.

### 2.2 Neutros

| Token | Claro | Escuro | Uso |
|---|---|---|---|
| `fundo` | `#FFFFFF` | `#0F1012` | Superfície da janela |
| `superficie` | `#FAFAFA` | `#17181B` | Cartões, painéis |
| `superficie-2` | `#F4F4F5` | `#1E1F23` | Cabeçalho de tabela, sidebar |
| `borda` | `#E4E4E7` | `#2A2B30` | Divisórias |
| `borda-forte` | `#D4D4D8` | `#3A3B41` | Contorno de campo |
| `texto-fraco` | `#8A8A93` | `#7A7B84` | Legenda, placeholder |
| `texto-medio` | `#52525B` | `#A9AAB2` | Rótulo, texto secundário |
| `texto` | `#27272A` | `#EDEDF0` | Texto principal |
| `texto-forte` | `#111114` | `#FFFFFF` | Títulos, valores em destaque |

### 2.3 Semânticos

| Token | Hex | Significado no sistema |
|---|---|---|
| `positivo` | `#12855A` | Entrada de dinheiro, saldo positivo, autorizado |
| `positivo-suave` | `#E6F5EE` | Fundo |
| `negativo` | `#B3221C` | Saída de dinheiro, saldo negativo, rejeitado — o único vermelho |
| `negativo-suave` | `#FDEBEA` | Fundo |
| `atencao` | `#B45309` | Vence hoje, em contingência, requer conferência |
| `atencao-suave` | `#FEF3E2` | Fundo |
| `info` | `#1D4ED8` | Previsto, informativo, em processamento |
| `info-suave` | `#EAF0FE` | Fundo |
| `neutro-barra` | `#A1A1AA` | Séries neutras em gráfico |

**Regra crítica:** a marca e o `negativo` nunca aparecem com a mesma função na mesma tela. Um
botão primário é `rubro-500`; um botão destrutivo é `negativo` com borda e texto, nunca preenchido —
para que o usuário não confunda "confirmar" com "excluir".

### 2.4 Tema escuro

Mesma estrutura de tokens, valores trocados. O preenchimento do botão primário continua
`rubro-500`; a marca como texto e ícone (`Cores::rubro`) sobe para `rubro-400`, porque o violeta
500 sobre fundo quase preto não tem contraste de leitura. Alternância por `Ctrl+Shift+D` ou seguindo o SO.
O tema escuro é o padrão sugerido para terminais de PDV em ambiente de baixa luz e economiza energia
em telas OLED.

## 3. Tipografia

Revisada em 2026-10-01: até então as fontes vinham de `C:\Windows\Fonts` e, no Linux, nada
carregava — todo texto saía na mesma fonte e peso, e título, rótulo, botão e explicação só se
distinguiam pelo tamanho. Agora **Inter** (Regular/Medium/SemiBold) e **JetBrains Mono**
(Regular/Medium) vão embutidas (`crates/cardeal-ui/assets/fontes/`, OFL), cada peso como uma
família do egui. O token é [`Papel`](../crates/cardeal-ui/src/tokens/tipografia.rs) — nunca um
tamanho, peso ou cor solto numa tela. Hierarquia por **três eixos juntos**: tamanho, peso e cor.

| Papel (`Rotulo::…`) | Fonte | Tamanho | Peso / cor | Uso |
|---|---|---|---|---|
| `ValorDestaque` | Inter | 30 px | 600, `texto-forte` | Valor de KPI |
| `TituloTela` (`titulo_tela`) | Inter | 24 px | 600, `texto-forte` | Título da tela |
| `TituloSecao` (`titulo_secao`) | Inter | 16 px | 600, `texto-forte` | Seção, cartão, diálogo |
| `Interface` (`interface`) | Inter | 14 px | 400, `texto` | Corpo, célula |
| `Acao` | Inter | 14 px | 500 | Rótulo de botão |
| `RotuloCampo` (`campo`) | Inter | 13 px | 500, `texto-medio` | Nome de campo, cabeçalho de coluna, aba |
| `Apoio` (`apoio`) | Inter | 13 px | 400, `texto-medio` | Explicação, dica, linha secundária (quebra linha) |
| `Sobrelinha` (`sobrelinha`) | Inter | 12 px | 500, caixa de frase, `texto-medio` | Rótulo acima de valor/grupo ("Período") |
| `Numero` | JetBrains Mono | 13 px | 500 | Dinheiro em tabela (tabular) |
| `Codigo` (`codigo`) | JetBrains Mono | 12 px | 400 | Chave de acesso, log, tecla |

Regra prática: frase explicativa é `apoio`, nunca `campo`; rótulo curto acima de um valor é
`sobrelinha` em caixa de frase (um rótulo escrito todo em maiúsculas é convertido). Escala global ajustável (90% a 150%)
para telas de balcão e para acessibilidade.

## 4. Espaçamento, raio, elevação

- Base **4 px**: `0, 4, 8, 12, 16, 24, 32, 48, 64`.
- Raio: `4` (campo, botão), `8` (cartão), `14` (modal), `999` (pílula/badge).
- Elevação por borda. Bloco em repouso (`Painel`, `CartaoKpi`, `FaixaKpi`, `Grade`) não tem sombra;
  sombra só no que flutua (diálogo, menu, aviso).
- Altura de linha de grade: **32 px** (compacta, era 28), 38 px (confortável, era 32), 44 px
  (toque, era 36). Configurável (aumentada junto da tipografia em 2026-09-11).

## 5. Sidebar retrátil

```
EXPANDIDA (264 px)                    RECOLHIDA (64 px)
┌──────────────────────────┐          ┌──────┐
│ ▮ CARDEAL          « ⌘B  │          │  ▮   │
├──────────────────────────┤          ├──────┤
│ ▸ ❤  Pulso            ●  │  ← ativo │  ❤ ● │
│   💰 Financeiro       ▾  │          │  💰  │
│      Contas a Receber    │          │  🛒  │
│      Contas a Pagar      │          │  📦  │
│      Fluxo de Caixa      │          │  👥  │
│      Contas Bancárias    │          │  📄  │
│      Conciliação         │          │  ⚙  │
│   🛒 Vendas              │          └──────┘
│   🧾 PDV                 │
│   📦 Estoque             │
│   👥 Clientes            │
│   🛍  Compras            │
│   📄 Fiscal          ⚠3  │  ← badge
│   📊 Análises            │
├──────────────────────────┤
│   ⚙  Configurações       │
│   👤 Ana Souza · Matriz  │
└──────────────────────────┘
```

Comportamento:

- Alterna com `Ctrl+B`. A animação dura **160 ms** com `ease-out`; durante ela a janela repinta,
  depois volta a dormir (Pilar I).
- Recolhida mostra só ícones; tooltip aparece após 400 ms de hover.
- **Financeiro é sempre o primeiro grupo** e o Pulso é sua primeira entrada — peso 0, fixo.
- Entradas vêm do registro de módulos ([doc 04](04-pilar-modularidade.md)). Módulo desligado não
  aparece; submódulo desligado não aparece.
- Indicador ativo: barra `rubro-500` de 3 px à esquerda + fundo `rubro-50` + ícone em `rubro-600`.
- A navegação rola quando não cabe acima do rodapé (Configurações): numa tela de 720 px lógicos os
  últimos itens ficavam por baixo dele. O espaço entre itens é o da sidebar (2 px), não o do tema.
- Badges numéricos (`⚠3`) para itens que exigem ação; nunca badge decorativo.
- Estado (recolhida/expandida, grupos abertos) é persistido por usuário **e por dispositivo** — o
  operador do PDV quer recolhida, o financeiro quer expandida.

## 6. O Pulso — o financeiro como tela inicial

> O conceito: em vez de cartões desconexos de KPI, **uma linha do tempo contínua do dinheiro**,
> onde passado e futuro estão no mesmo eixo e "hoje" é apenas uma linha vertical.
> O usuário lê o caixa da empresa da mesma forma que lê um eletrocardiograma.

```
┌───────────────────────────────────────────────────────────────────────────────────────┐
│  Pulso · Matriz                          setembro 2026    [◂ mês]  [hoje]  [mês ▸]    │
├───────────────────────────────────────────────────────────────────────────────────────┤
│                                                                                        │
│   SALDO HOJE                 EM 30 DIAS              FÔLEGO           A RECEBER HOJE   │
│   R$ 48.230,15               R$ 71.905,40            34 dias          R$ 12.480,00     │
│   ▲ 4,2% vs ontem            ▲ projetado             ▓▓▓▓▓▓▓░░        7 títulos        │
│                                                                                        │
├───────────────────────────────────────────────────────────────────────────────────────┤
│  RIO DO CAIXA                                            ● realizado ▓ comprometido    │
│                                                          ░ previsto                    │
│   90k ┤                                              ░░░░░░░░░░                        │
│       │                                         ▓▓▓▓░░░░░░░░░░░░░░░                    │
│   60k ┤                    ●●●●●●●●●●      ▓▓▓▓▓▓▓▓▓▓▓░░░░░░░░░░░░░░░░                 │
│       │        ●●●●●●●●●●●●          ●●●●▓▓                          ░░░               │
│   30k ┤●●●●●●●●                          ┊                                             │
│       │                                  ┊ HOJE                                        │
│     0 ┼──────────────────────────────────┊──────────────────────────────────────────   │
│       │                                  ┊         ⚠ 14/out                            │
│  -30k ┤                                  ┊         projeção cruza zero                 │
│       └──┬────────┬────────┬────────┬────┊───┬────────┬────────┬────────┬──────────    │
│         ago      15/ago    set     15/set  1/out    15/out    nov     15/nov           │
│                                                                                        │
│   ⓘ Clique em qualquer ponto para ver os lançamentos daquele dia.                      │
├───────────────────────────────────────────────────────────────────────────────────────┤
│  EXIGE AÇÃO HOJE (4)                          │  ONDE O DINHEIRO ESTÁ                  │
│  ─────────────────────────────────────────    │  ────────────────────────              │
│  🔴 3 títulos vencem hoje      R$ 8.420,00    │  Caixa 1              R$    840,00     │
│     Fornecedor Alfa, Beta, Gama        [Ver]  │  Cofre                R$  3.200,00     │
│  🟠 Projeção cruza zero em 14/out             │  Banco do Brasil      R$ 21.400,15     │
│     Faltam R$ 6.120 no dia         [Simular]  │  Nubank PJ            R$ 14.790,00     │
│  🟠 Caixa 2 aberto há 14 h                    │  Cartões a compensar  R$  8.000,00     │
│     Operador: Carlos              [Fechar]    │  ─────────────────────────────────     │
│  🔵 4 notas de compra a conferir              │  Total                R$ 48.230,15     │
│     Chegaram por DFe               [Abrir]    │                                        │
├───────────────────────────────────────────────┴────────────────────────────────────────┤
│  RADAR                                                                                 │
│  ▸ Margem da categoria Bebidas caiu 3,1 p.p. em 14 dias        [investigar]            │
│  ▸ Cliente Supermercado Sul: 2 títulos em atraso, R$ 4.100     [cobrar]                │
│  ▸ Taxa média de cartão subiu para 2,84% (era 2,41%)           [ver contratos]         │
│  ▸ 12 produtos com giro alto e saldo abaixo do ponto de pedido [gerar pedido]          │
└───────────────────────────────────────────────────────────────────────────────────────┘
```

### 6.1 O Rio do Caixa

O elemento assinatura do produto. Um gráfico de área empilhada em **um único eixo temporal contínuo**:

| Faixa | Preenchimento | O que é |
|---|---|---|
| Passado, sólido `positivo`/`negativo` | ●●● | **Realizado** — dinheiro que efetivamente andou |
| Futuro, hachurado `info` | ▓▓▓ | **Comprometido** — títulos já lançados, com vencimento |
| Futuro, pontilhado `texto-fraco` | ░░░ | **Previsto** — recorrências e estimativa estatística |

Detalhes de interação:

- A linha "HOJE" é fixa e sempre visível; o gráfico rola sob ela.
- **Cruzamento de zero** no futuro é marcado com pino `atencao` e o texto do dia. É a informação mais
  valiosa de um ERP de PME e quase nenhum mostra.
- Clique em um dia abre uma gaveta lateral com os lançamentos daquele dia, agrupados por conta.
- Arrastar sobre um intervalo mostra o total do período na parte superior.
- `Shift+arrastar` compara com o mesmo período do ano anterior (linha fantasma).
- Zoom por scroll: dia → semana → mês → trimestre. O nível de agregação muda a consulta, não só o
  desenho — sempre lendo do razão.

### 6.2 Fôlego (dias de caixa)

`fôlego = saldo atual ÷ média de saída líquida diária dos últimos 30 dias`.

Barra de 0 a 90 dias, com faixas: `< 15` vermelho, `15–45` âmbar, `> 45` verde.
Ao lado, a frase em português: *"Com o ritmo atual, o caixa dura até 5 de outubro."*
Um número que o dono entende sem treinamento — e que muda o comportamento dele.

### 6.3 Exige ação hoje

Fila priorizada, gerada pelos módulos ativos. Cada item declara: severidade, título, valor,
subtítulo e **uma ação primária que resolve** — não "ver relatório", mas "Fechar caixa", "Cobrar",
"Gerar pedido". A meta é que o dono abra o sistema, resolva os 4 itens e feche. Se a lista está
vazia, a área mostra um estado positivo: *"Nada exige sua atenção agora."*

### 6.4 Radar

Anomalias detectadas por comparação estatística ([doc 11](11-analytics-bi.md)), sempre com:
o número, a comparação, o período e um botão que leva ao detalhe. **Nunca** um alerta sem explicação.

### 6.5 Cartões fixados

Qualquer resposta da tela de Perguntas pode ser fixada no Pulso, virando um cartão personalizado.
É assim que cada empresa constrói o seu painel — sem nunca ter existido um "editor de dashboard".

## 7. Componentes do design system

### 7.0 A regra: telas compõem, não constroem (ADR-0015)

> **Nenhuma tela desenha. Toda tela é composta por componentes de `cardeal-ui`.**

O design system é em camadas de Atomic Design, com dependência num só sentido:

```
tokens  ←  atoms  ←  molecules  ←  organisms  ←  telas (cardeal-desktop)
cor, espaço  Botao     Campo        Grade         tela_pdv.rs
raio, fonte  Rotulo    ItemDeLista  Dialogo       tela_os.rs
             Etiqueta  CartaoKpi    LayoutTela    …
```

Em uma tela (`tela_*.rs`, `main.rs`):

- **Permitido:** compor componentes e fazer layout (`ui.horizontal`, `ui.columns`, `ui.vertical`,
  `ui.add_space(Espaco::…)`).
- **Proibido:** `egui::Frame`, `Stroke`, `Color32`, `ui.painter`, `ui.separator`, `ui.checkbox`,
  `egui::ComboBox`, `TextEdit`, `RichText`, `Window`, `Grid`, `TableBuilder`, `ui.button`,
  `ui.label`, `ui.heading`, `ui.add_sized`. Cada item tem o componente substituto listado em
  `xtask/src/verificar_ui.rs`.
- **Faltou o componente?** Crie-o em `cardeal-ui` na camada certa, com entrada na galeria, e só
  então use-o. Nunca "só dessa vez".
- **Explicação fixa vai no "?".** Parágrafo que explica o que a seção faz não fica no corpo: use `Painel::titulo(..).ajuda(..)` ou `TituloComAjuda` (o átomo é `Ajuda`). No corpo, só o que depende do estado (falta custo-hora, nota rejeitada) e a consequência de um botão antes do clique.
- **Procure antes de criar.** `dialogo_confirmacao`, `LinhaDeAcao`, `SecaoExpansivel`, `EstadoVazio`
  já existem.
- **Só tokens:** cor via `ui.cores()`, espaço via `Espaco`, raio via `Raio`, texto via `Rotulo`.
- **Atalho anunciado é atalho tratado.** `Botao::tecla(ATALHO_NOVO)` mostra a tecla **e** a trata (não
  dispara desabilitado nem com diálogo aberto por cima). `Botao::atalho("F2")` é só texto: use-o apenas
  quando a tela trata a tecla por conta própria (como o PDV). Um rótulo que promete o que não funciona
  é bug (`Ctrl+N` estava assim em 7 telas).

Imposto por `cargo xtask verificar-ui` (catraca sobre `xtask/ui-baseline.toml`): violação nova falha
o PR. Exceção rara: `// ui-livre: <motivo>`.

### 7.1 Inventário

Todos em `cardeal-ui`, com galeria viva em `cargo run -p cardeal-ui --example galeria`.

**Existem hoje:**

| Camada | Componentes |
|---|---|
| atoms | `Botao`, `BotaoChevron`, `BotaoJanela`, `Caixa`, `CampoTexto` (`.numerico()` alinha à direita, `.compacto()` para editar dentro de uma célula de grade — a planilha do orçamento), `Divisor`, `Etiqueta` (com `.com_ponto()`), `Icone`, `Rotulo`, `Spinner`, `Tecla`, `ValorDinheiro` (`.neutro()` para colunas de medida, `.esmaecido()`), `superficie_clicavel` |
| molecules | `Abas` (quebra em mais linhas quando não cabe — nunca alarga a tela; `.navegacao()` para as abas de primeiro nível da tela: traço sob a ativa e linha sob a barra, em vez de segmentos), `AcoesRegistro` (Editar · Excluir da linha), `AcoesLinha` (outras ações da linha — "Extrato · Saldo inicial · Desativar" —, cinza em repouso como a `AcoesRegistro`; `.perigosa(i)` acende em vermelho), `BarraFiltros` (busca + filtros da listagem; `.acao()` à direita; em tela estreita a busca encolhe primeiro, até 200 px, e depois os filtros, até 160 px — três filtros cabem em 1280), `CabecalhoTela`, `Campo`, `CampoBusca`, `CampoSelecao` (caixa clicável de seletor com painel: valor ou marcador + chevron), `CartaoAtalho` (cartão inteiro clicável — título e o que tem lá — das centrais, como a de relatórios do financeiro; três por linha com `ui.columns`), `CartaoKpi` (com `.tom()` e `.icone()`), `Dado` (rótulo/valor de leitura; `dado()` e `dado_em_linha()`), `EstadoVazio`, `IndicadorPassos` (em que passo de um fluxo de várias etapas a pessoa está — a configuração inicial: feitos com visto, o atual na cor da marca; nunca quebra em duas linhas: sem espaço, só o atual mostra o nome), `ItemDeLista` (com `.atalho()` e `.esmaecido()`; o traço da direita entra primeiro e o texto trunca em "…"), `LinhaDeAcao`, `LinhaDoTempo` (passos feito · atual · pendente — o andamento da OS), `MensagemErro` (a frase de erro da tela/seção, em negativo — nunca `Rotulo…cor(negativo)` à mão), `SecaoExpansivel`, `SeletorBusca`, `SeletorMes` ("Mês ‹ Dezembro de 2026 › Mês atual" — o mês em foco de DRE, comissões, SPED e finanças pessoais; nunca botões ‹ › à mão), `TituloComAjuda` (título de seção com o "?" que explica ao passar o mouse), `SeletorOpcao` (`.sem_rotulo()` para barras de ferramentas; com mais de 8 opções o painel abre com uma busca já focada — digitar filtra pelo começo do nome, depois pelo começo de qualquer palavra, sem acento; setas e Enter escolhem; o painel não fecha ao clicar dentro dele; ocupa a largura que sobra — numa linha com botões, dê a largura com `ui.allocate_ui`) |
| organisms | `AbasEmGrupos` (módulo com mais de ~6 telas: grupos por assunto no topo — `Abas::navegacao` — e as subabas do grupo ativo; clicar no grupo abre a primeira tela dele; Financeiro e Estoque), `AgendaCalendario`, `AgendaMes`, `ArvoreHierarquia` (árvore de registros em pré-ordem, nós que recolhem), `Cartao`, `ColunasCartoes` (cartões de ajustes em duas colunas na tela larga e empilhados na estreita; a da esquerda, a principal, fica inteira e a da direita com a sobra — Configurações › Empresa, Impressão, Usuários e acesso), `Dialogo` (`.descricao()`, `.pequeno()`/`.medio()`), `dialogo_confirmacao` (ação que destrói: confirmar em contorno vermelho), `dialogo_confirmacao_primaria` (ação que não destrói, como atualizar o app: confirmar no botão primário), `FaixaKpi` (com células abaixo de 170 pt quebra em linhas equilibradas — 7 → 4 + 3 —, nunca corta o valor), `Gaveta` (painel à direita com a lista visível atrás — detalhe de registro que é processo, como a OS; mesmo contrato do `Dialogo`), `Grade` (com `.vazio()`, `.carregando()`, `.com_acoes()`, `.rolagem_horizontal()` para tabelas largas como os 12 meses do DFC, e `Ordenacao`), `Grafico`, `Janela` (shell sem decoração nativa; a barra de título aceita uma ação, como "Atualizar para v0.3.0"), `LayoutTela` (`.mostrar_com_abas()` põe as abas do módulo na linha das ações; se não couberem, descem para uma linha própria), `Notificacoes`, `Painel` (elevado · plano · `.realce(Tom)`), `PaletaComandos`, `SeletorEmArvore` (escolhe um nó de uma hierarquia: o campo mostra o caminho "Grupo › Sub › Cat", o painel traz a árvore expansível com busca incremental; `.opcao_vazia()` limpa a escolha, `.sem_rotulo()` para barras de filtro — cadastro de produto, filtro de Preços e de Alteração em lote; galeria: `GALERIA_SELETOR=1` abre o painel), `SeletorPagamento` (à vista/a prazo, meio em pílulas, conta bancária — faturar OS e dar baixa usam o mesmo), `Sidebar`, `TelaEntrada` (login e telas antes de entrar: painel da marca + formulário) |

**Relatórios.** O botão "Relatórios" aparece sozinho no cabeçalho de toda tela montada com `LayoutTela`
(o app liga por área com `habilitar_relatorios` e lê o clique com `pedido_de_relatorios`); o diálogo é a
central de relatórios do desktop (`central_relatorios/`), com `Abas` por relatório, `SeletorOpcao` do período
pré-carregado, o filtro de classe mercadológica e `PreviaRelatorio` (a tabela de leitura, como sai no PDF).
Relatório novo = uma entrada no catálogo da área, nunca uma tela de relatório à mão.

`Tom::cores` é a **única** tabela tom → cor (`Etiqueta`, `Painel` e `CartaoKpi` a compartilham; nunca
copie o `match`).

**Listagem de cadastro (produtos, clientes, ordens, notas, parcelas) — a receita única.** Toda tela de
lista monta o mesmo esqueleto, e só ele: `FaixaKpi` → `BarraFiltros` (busca + `.filtro(...)`) → `Grade`
(`.com_acoes()` se tiver coluna de ações; `.ordenacao(estado.ordenacao.atual())`; `.vazio("…")`) →
`estado.ordenacao.clicar(&resposta)` para reordenar → `AcoesRegistro` na última coluna. Nada disso se
reescreve numa tela: `cargo xtask verificar-ui` barra `direcao.invertida()`, `set_max_width(360.0)` e
`Botao::destrutivo("Excluir")` (as assinaturas de uma listagem copiada à mão). A referência viva está
na galeria (seção "Listagem de cadastro"). Se uma listagem precisa de algo que a receita não dá,
o componente cresce em `cardeal-ui` — a tela não diverge.

**Ainda faltam:** tile de lista (adiado de propósito: o PDV é teclado-primeiro, e o tile serve ao
toque). Dívida de `egui` cru que sobra nas telas: `xtask/ui-baseline.toml`.

`Grade` nunca fica em branco: sem linhas mostra "Nenhum registro." (ou a frase de `.vazio()`), e
`.carregando(true)` mostra linhas de esqueleto estáticas (sem brilho animado: tela parada não pode
manter a janela acordada, Pilar I). Duas grades no mesmo quadro precisam de `push_id` ou `id_salt`.

**Conferência visual** (sem abrir o app inteiro, sem banco): `cargo run -p cardeal-ui --example galeria`
mostra todos os componentes; `GALERIA_CAPTURA=/tmp/x.png` salva um PNG e sai (`GALERIA_ROLAR=<px>`,
`GALERIA_DIALOGO=pequeno|medio|grande`, `GALERIA_TEMA=escuro`). O PDV tem cenários com dados fictícios no
modo de captura abaixo (`CARDEAL_DEMO=pdv-venda|pdv-busca|pdv-pagamento-troco|pdv-pagamento-falta|
pdv-concluida|pdv-fechado|pdv-consulta-preco|pdv-cliente`).
`GALERIA_DIALOGO=gaveta` abre a gaveta de exemplo. Para telas que dependem do motor, o app inteiro
tem um modo de captura (só com `--features demo`): banco temporário semeado, login automático e PNG —
`CARDEAL_DEMO=os|os-detalhe|os-nova|os-faturar|financeiro-receber|financeiro-baixa|financeiro-lote
CARDEAL_DEMO_PNG=/tmp/x.png cargo run -p cardeal-desktop --features demo` (ver `src/demo_app.rs`).

**Desenho-alvo** (a tabela abaixo mistura o que existe e o que está planejado):

| Componente | Notas de comportamento |
|---|---|
| `Botao` | Variantes: primário (`rubro-500`), secundário (contorno), fantasma, destrutivo (`rubro-700` contorno). `.tom(Tom)` dá a cor semântica (entra = positivo, sai = negativo); hover acende no acento (marca ou tom) |
| `CampoMoeda` | Digitação da direita para a esquerda (`1` `2` `3` `4` → `R$ 12,34`), como toda calculadora e todo ERP brasileiro |
| `CampoDocumento` | Máscara automática CPF/CNPJ pelo tamanho, com validação de dígito |
| `CampoData` | Aceita `10/03`, `1003`, `hoje`, `ontem`, `+7`, `fim do mês` |
| `Busca` | Debounce de 180 ms, resultado em até 60 ms, navegação com setas, `Enter` seleciona |
| `Grade` | **Existe.** Virtualizada e ordenável (clicar no rótulo da coluna). Reparte a largura sozinha a cada quadro: a coluna de texto mais larga fica com a sobra; numa janela estreita as fixas encolhem até 75% e depois a grade rola na horizontal — nenhuma coluna some (`grade.rs`, "Larguras"). Sem redimensionar à mão: no `egui_extras` 0.29 isso congelava as larguras do primeiro quadro. Falta: reordenar colunas, agrupamento, totalizador no rodapé, exportação |
| `SeletorConta` | Busca por código ou nome, mostra a hierarquia, favoritos recentes primeiro |
| `LinhaDoTempo` | **Existe** (andamento da OS). Falta: o Rio do Caixa e derivados |
| `Badge` | Estado de documento, contador de pendência |
| `Gaveta` | **Existe** — painel lateral para detalhe sem perder o contexto da lista (usado no detalhe da OS) |
| `PaletaComandos` | `Ctrl+K` — ir para tela, executar ação, buscar cliente/produto/título |
| `Assistente` | Fluxos de várias etapas (abertura de caixa, fechamento, inventário) |
| `DialogoConflito` | Resolução de edição concorrente ([doc 03 §4.1](03-pilar-resiliencia.md)) |
| `FaixaEstado` | Faixa fina no topo: fiscal, energia, conexão, modo autônomo |

## 8. Atalhos globais

| Tecla | Ação |
|---|---|
| `Ctrl+K` | Paleta de comandos |
| `Ctrl+B` | Recolher/expandir sidebar |
| `Ctrl+1..9` | Ir para a n-ésima entrada da sidebar (`Ctrl+1` = Pulso) |
| `F1` | Ajuda contextual da tela atual |
| `F2` | Confirmar / finalizar (contexto) |
| `F3` | Buscar na tela |
| `F5` | Recarregar dados da tela |
| `Esc` | Fechar gaveta/modal, ou limpar busca |
| `Ctrl+N` | Novo registro no contexto atual |
| `Ctrl+S` | Salvar |
| `Alt+←/→` | Navegar histórico de telas |
| `Ctrl+Shift+D` | Alternar tema |

### PDV (camada própria, ver [modulos/pdv.md](modulos/pdv.md))

| Tecla | Ação |
|---|---|
| `F2` | Finalizar venda |
| `F3` | Buscar produto |
| `F4` | Quantidade |
| `F5` | Desconto (sujeito a limite) |
| `F6` | Identificar cliente |
| `F7` | Cancelar item |
| `F8` | Cancelar cupom (exige supervisor) |
| `F9` | Sangria / suprimento |
| `F10` | Consulta de preço (não abre venda) |
| `F12` | Abrir/fechar caixa |

## 9. Acessibilidade

- Contraste mínimo **AA (4.5:1)** para texto; testado em CI com `xtask contraste`.
- Foco sempre visível: anel de 2 px `rubro-500` com deslocamento de 2 px.
- Nenhuma informação transmitida só por cor: entrada/saída têm sinal e ícone além da cor
  (importante — daltonismo vermelho/verde afeta ~8% dos homens, e nossa paleta é vermelha).
- Escala de fonte de 90% a 150% sem quebrar layout.
- Navegação completa por teclado, com ordem de tabulação explícita.
- Alvos de toque de no mínimo 36 px em telas sensíveis.

## 10. Tecnologia

**egui / eframe** com backend `wgpu`. Ver [ADR-0004](adr/0004-egui-como-camada-de-interface.md).

Razões: RAM de 40–90 MB (contra 300+ MB de webview), 0% de CPU ocioso, modo imediato que torna grades
densas e dinâmicas triviais, Rust puro (um só idioma na equipe, um só sistema de build), inicialização
em ~200 ms, e binário único sem runtime a instalar.

O que custa: o design system precisa ser construído por nós — o que este documento resolve —
e não há CSS. Em troca, os tokens ficam tipados e verificados pelo compilador.

```rust
// Tokens são tipos, não strings. Errar uma cor é erro de compilação.
ui.add(Botao::primario("Finalizar venda").atalho(Tecla::F2));
ui.add(Valor::dinheiro(total).tamanho(Escala::Destaque).sinal(Sinal::Automatico));
```

Um console web (Leptos, compartilhando os mesmos tokens exportados como CSS custom properties) está
previsto para acesso remoto — não para a v1.
