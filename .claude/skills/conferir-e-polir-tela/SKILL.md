---
name: conferir-e-polir-tela
description: Use quando for criar, alterar ou revisar qualquer tela ou componente do app (crates/cardeal-desktop/src/tela_*, main.rs, crates/cardeal-ui), antes de dizer que um trabalho de interface terminou, ou quando pedirem para deixar uma interface mais bonita, mais limpa ou com cara de produto.
---

# Conferir e polir uma tela

## Visão geral

**Tela que eu não vi não está pronta.** `cargo check` e `verificar-ui` dizem que o código está
certo; só o PNG diz se a tela está certa e se está bonita. Toda mudança de interface termina com
captura → crítica → ajuste → nova captura.

**A beleza do app mora no `cardeal-ui`.** As telas só compõem componentes com tokens (ADR-0015).
Deixar o app mais bonito é mexer em tokens e componentes — e o app inteiro muda junto. Ajuste
estético feito numa tela só costuma ser sintoma de um componente que falta ou está errado.

Esta skill complementa o `frontend-design` (direção estética) e o CLAUDE.md (regras da UI). Em
conflito, valem os princípios do doc 12 §1 — sobretudo **densidade honesta**: ERP é ferramenta de
trabalho, não landing page.

## Como ver a tela

Grave os PNGs fora do repositório (scratchpad da sessão ou `/tmp`). No Windows, use caminho com
letra de unidade (`C:/...`) na variável, não `/tmp`.

Capture só o app, pelas variáveis abaixo (o PNG sai do próprio app). Nunca fotografe a tela
inteira do computador: ela mostra o navegador, os e-mails e o que mais estiver aberto. Para ler
uma janela nativa (um aviso do sistema), leia o texto dela pela automação do Windows.

| Quero ver | Comando |
|---|---|
| Um componente | `GALERIA_CAPTURA=<png> cargo run -p cardeal-ui --example galeria` (`GALERIA_ROLAR=<px>`, `GALERIA_DIALOGO=pequeno\|medio\|grande\|amplo\|gaveta\|confirmacao\|confirmacao-primaria`, `GALERIA_SELETOR=1`, `GALERIA_TEMA=escuro`, `GALERIA_JANELA=1` mostra a barra de título) |
| Uma tela com dados | `CARDEAL_DEMO=<cena> CARDEAL_DEMO_PNG=<png> cargo run -p cardeal-desktop --features demo` |
| A pílula "Atualizar para vX" | some `CARDEAL_DEMO_ATUALIZACAO=v0.3.0` a qualquer cena |
| Outro tamanho de tela | some `CARDEAL_DEMO_ZOOM=<z>`, com `z = largura lógica desta máquina ÷ largura alvo` (ver "Três tamanhos") |
| Menu aberto, busca digitada | `CARDEAL_DEMO_GESTOS="clique:x,y;texto:abc;tecla:enter;rolar:x,y,-300;mover:x,y"` (pontos do app — os mesmos em qualquer `CARDEAL_DEMO_ZOOM`; um gesto a cada 3 quadros; depois de `rolar`, ponha alguns `mover` antes de clicar ou capturar, porque a rolagem anima) |
| PDV | `CARDEAL_DEMO=pdv-<venda\|busca\|pagamento-troco\|pagamento-falta\|concluida\|fechado\|cliente\|consulta-preco>` |

Cenas: as de `preparar_demo` em `main.rs` e nos `preparar_demo` de `tela_os`, `tela_financeiro` e
`tela_estoque` (ex.: `os`, `os-detalhe`, `os-nova`, `os-faturar`, `os-rendimento`, `financeiro`,
`financeiro-receber`, `financeiro-dre`, `estoque-precos`, `vendas`, `compras`, `notas`, `agenda`,
`configuracoes`, `config-fiscal`, `login`). **Tela sem cena: crie a cena** (semeie em
`demo_app::semear` e trate em `preparar_demo`) — ela fica para a próxima conferência.

### Três tamanhos — sempre os três

A tela de quem desenvolve não é a do cliente. A mesma tela fica apertada num notebook a 150% e
vazia num monitor a 100%; desenhe para todos, nunca para a máquina em que está rodando.

| Alvo (pontos lógicos) | Quem tem | O que costuma quebrar |
|---|---|---|
| **1280×720** | notebook Full HD a 150%, notebook barato 1366×768 | coluna cortada à direita, coluna sumindo da grade, trabalho abaixo da dobra |
| **1536×864** | notebook Full HD a 125% (o padrão do Windows — o caso mais comum) | é a referência: aqui tem que ficar bonito |
| **1920×1080** | monitor de mesa a 100% | grade que não ocupa a largura, faixa vazia à direita, tela com cara de vazia |

A demo maximiza a janela: a captura sai do tamanho do monitor. Largura lógica desta máquina =
largura do PNG ÷ fator de escala (no Windows, `AppliedDPI ÷ 96` em
`HKCU:\Control Panel\Desktop\WindowMetrics`). Exemplo: PNG de 1920 px a 150% = 1280 lógicos →
zoom `1` (1280), `0.833` (1536) e `0.667` (1920). Num monitor 1920×1080 a 100%: `1.5`, `1.25` e
`1`. Nomeie os PNGs com a largura (`os-1280.png`, `os-1536.png`, `os-1920.png`).

Uma correção que conserta um tamanho e estraga outro não está pronta: o certo é layout que se
adapta (colunas que se acomodam, coluna lateral com largura mínima, elementos que compactam ou
descem de linha), não números escolhidos para uma tela.

Várias cenas: compile uma vez (`cargo build -p cardeal-desktop --features demo`) e rode o binário
direto em laço — `for c in os pdv-venda vendas; do CARDEAL_DEMO=$c CARDEAL_DEMO_PNG=$D/$c.png
./target/debug/cardeal-desktop; done` (no Windows, `cardeal-desktop.exe`).

Se o app ou a galeria cair na partida sem PNG (`0xC0000005` no Windows), é o driver OpenGL da
placa (a Intel antiga derruba quem o inicializa): os dois já ficam no Vulkan/DX12, e
`WGPU_BACKEND=vulkan` (ou `dx12`) força outro numa máquina diferente.

Se o binário rodar sem nunca gravar o PNG nem fechar, e o log trouxer `provedor fiscal`, ele foi
compilado **sem** `--features demo` (um `cargo build`/`run` sem a feature, ou um teste em
`tests/` do `cardeal-desktop`, que recompila o binário): é o app de verdade, na pasta de dados
real, parado na entrada. Encerre o processo e compile de novo com `--features demo`.

Um clique que não pega no gesto (ordenar, selecionar a linha) costuma ser um rótulo selecionável
por cima: ele sente clique e arrasto e engole o clique de quem está embaixo. O
`style.debug.show_widget_hits = true` do egui mostra, perto do ponteiro, qual widget recebeu.

## O ciclo

1. **Antes de codar, escreva em 3 linhas:** para que serve a tela, qual é a ação principal, o que
   o olho deve ver primeiro. Se for tela nova ou redesenho, siga o processo do `frontend-design`
   (plano → revisar contra o óbvio → construir), traduzido para tokens do `cardeal-ui`.
2. Implemente (só componentes e tokens; falta componente → crie no `cardeal-ui` + galeria).
3. **Capture nos três tamanhos** (1280, 1536 e 1920); tema escuro quando mexer em cor.
4. **Abra o PNG com o Read** e passe as duas listas abaixo, item por item, escrevendo o que viu.
5. Corrija e capture de novo. Repita até as duas listas passarem.
6. Ao entregar, diga ao usuário o caminho dos PNGs (antes e depois) para ele ver.

## Lista 1 — erros (os que mais voltaram no histórico)

- **Cabe em 1280×720 lógicos?** Nada cortado à direita (confira a última coluna da grade, a
  coluna lateral e os botões da borda), nenhuma rolagem horizontal fora de tabela larga, KPIs e
  abas inteiros, texto de exemplo do campo sem cortar.
- **Nenhuma coluna some.** Compare as colunas da grade nos três PNGs: a mais importante (Total,
  Valor) nunca é a que fica de fora no 1280.
- **O trabalho aparece sem rolar.** Em 1280×720, a lista ou o formulário principal mostra várias
  linhas acima da dobra — não só cabeçalho, abas, KPIs e filtros.
- **A tela grande não fica vazia.** Em 1920, a grade ocupa a largura do cartão (sem faixa vazia
  à direita das colunas) e o conteúdo não se espreme num canto.
- **Mesma função, mesmo desenho:** seletores fechados com o mesmo chevron, botões do mesmo papel
  com o mesmo estilo; rótulo de atalho não fica órfão numa linha que quebrou.
- **Texto sem "(s)":** "1 peça", "2 peças" — plural de verdade.
- **Nada sobreposto:** texto sob botão, divisor cortando cabeçalho, chip invadindo campo.
- **Mesma linha, mesma altura:** KPIs, seletores, campos e botões alinhados pelo topo e pela base.
- **Sobra da grade na coluna certa:** a de texto mais larga absorve; ações e números não.
- **Sem faixa vazia:** cabeçalho sem ações não deixa barra; seção sem dados mostra `EstadoVazio`.
- **Zero não alarma:** contagem zerada é neutra, não vermelha nem verde.
- **Modo leitura não parece formulário:** sem "(opcional)", sem campo vazio editável.

## Lista 2 — beleza

- **Uma coisa principal.** Em 2 segundos dá para dizer qual é a ação e o número mais importantes?
  Se tudo tem o mesmo peso, nada tem. Só um botão primário por área.
- **Ritmo.** Espaços só de `Espaco`, e o mesmo espaço para a mesma relação (entre seções > entre
  grupos > entre campos). Espaçamento irregular é o que mais faz uma tela parecer amadora.
- **Eixos.** Conte as bordas esquerdas: cada coluna de conteúdo deve começar num eixo comum.
  Rótulos, valores e números alinhados (números à direita, tabulares).
- **Cor é significado.** Marca (violeta) só em ação primária, item ativo e foco; vermelho só
  `negativo`; o resto neutro. Se a tela parece colorida, sobra cor.
- **Tipografia em poucos degraus.** Título, subtítulo, corpo, legenda — via `Rotulo`. Peso
  diferencia antes de tamanho. Nada de caixa-alta em rótulo.
- **Menos ruído.** Coluna que não diz nada sai (ou aparece só quando tem dado); ações secundárias
  vão para `MenuAcoes`; explicação fixa vai no "?" (`TituloComAjuda`), não no corpo.
- **Densidade honesta.** Muita informação, organizada por hierarquia — não por espaço em branco
  nem por cartões idênticos empilhados.
- **Texto do usuário.** Verbo que diz o que acontece ("Receber", "Faturar OS"), sem jargão do
  sistema, erro que diz o que fazer.
- **Tirar um acessório.** Antes de entregar, remova um elemento que não faz falta.

## Deixar mais bonito (pedido estético, não correção)

1. Capture as telas afetadas e liste o que está feio **com o motivo** (qual item da Lista 2 falha).
2. Ache a causa no `cardeal-ui`: token (escala de espaço, tipo, cor, raio) ou componente.
3. Monte **2 ou 3 opções** na galeria e numa tela real, capture lado a lado e deixe o usuário
   escolher — ele não precisa saber desenhar, só escolher.
4. Aplique a escolhida no componente/token, recapture as telas principais (OS, financeiro, PDV,
   estoque) para ver o efeito no app inteiro, e registre a decisão no doc 12.
5. Mudança de token muda o app todo: combine com quem mais trabalha na UI antes de commitar.

## Desculpas que não valem

| Desculpa | Realidade |
|---|---|
| "Compilou e o `verificar-ui` passou" | Isso prova a regra, não a tela. Capture. |
| "É só um ajuste pequeno" | Os 13 `fix(ui)` desde outubro eram ajustes pequenos que ninguém viu. |
| "Não tem cena para essa tela" | Crie a cena; é o investimento que paga todas as próximas. |
| "Fica bom no meu monitor" | O cliente tem outro. Capture os três tamanhos. |
| "Diminuí tudo e agora cabe" | Cabe no 1280 e fica miúdo no 1920. Adapte o layout, não a escala. |
| "Vou acertar esse espaço com um número aqui" | Número literal na tela é proibido; o certo é o token ou o componente. |
| "Bonito é subjetivo" | A Lista 2 não é: hierarquia, ritmo, eixos e cor se conferem no PNG. |
