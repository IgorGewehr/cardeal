# Módulo Financeiro

> O substrato de dinheiro do Cardeal: caixa, contas a receber e a pagar, bancos, conciliação,
> projeção de fluxo e o Pulso — a tela em que a empresa lê seu próprio caixa.

## 1. Escopo

### Faz

- Mantém as **sessões de caixa** (abertura, sangria, suprimento, fechamento cego, quebra).
- Mantém **contas bancárias**, **extratos** e a **conciliação** entre extrato e razão.
- Mantém **títulos e parcelas** a receber e a pagar, com baixa total e parcial, juros e multa
  calculados na leitura, desconto por antecipação e renegociação.
- Mantém **recorrências** (regras que geram títulos futuros sem gravar linhas até serem necessárias).
- Calcula a **projeção de fluxo de caixa** (comprometido + recorrente + estimado) que alimenta o Pulso.
- Mantém **centro de custo**, **forma de pagamento** e **condição de pagamento** — vocabulário que
  todo módulo que vende ou compra usa por referência.
- Mantém **cobrança** (geração de boleto/Pix via `PortaBanco`/`PortaFiscal`, baixa automática) e
  **cheques** (emissão, depósito, compensação, devolução).
- Produz a **DRE gerencial** por agregação direta sobre o Razão.
- É o **único** lugar do sistema que sabe abrir e fechar um caixa físico. Todo módulo que recebe
  dinheiro em espécie ou identifica um caixa (PDV, OS, aluguéis) o faz através do submódulo `caixa`.

### Não faz

- **Não implementa o Razão em si.** Plano de contas, `Lancamento`, `Partida`, o construtor validado
  e os estados `Previsto/Confirmado/Realizado/Estornado` vivem em `cardeal-ledger` (núcleo), não
  neste módulo. O financeiro é o principal **consumidor** e **operador** do Razão via comandos como
  `BaixarParcela`, não o dono da tabela `razao_*`.
- **Não emite documento fiscal.** Boleto e Pix de cobrança usam `PortaBanco`; nota fiscal é
  responsabilidade de `mod-fiscal` via `PortaFiscal` ([doc 10](../10-modulo-fiscal.md)).
- **Não sabe o que foi vendido.** Origem comercial (o que, para quem, por quê) pertence a `vendas`,
  `pdv`, `os`, `alugueis`, `hotelaria`. O financeiro recebe o `Titulo` já formado e o lançamento já
  balanceado — ele não decide preço, desconto de venda nem item.
- **Não faz contabilidade fiscal (ECD/ECF).** Isso é `mod-contabil`, que lê o Razão gerencial e
  mapeia para o plano referencial. O financeiro produz a DRE **gerencial**, não a fiscal.
- **Não faz folha de pagamento.** Lança "Despesas com pessoal" e "Salários a pagar" quando um evento
  de folha chega de fora (integração), mas não calcula INSS/FGTS/IRRF.

## 2. Submódulos

| id | nome | essencial | depende de | o que some da UI quando desligado |
|---|---|---|---|---|
| `caixa` | Caixa | sim | — | Não pode ser desligado: sem ele não há PDV nem recebimento em espécie. |
| `receber` | Contas a Receber | sim | — | Não pode ser desligado: até o MEI mais simples precisa saber quem lhe deve. |
| `pagar` | Contas a Pagar | não | — | Menu "Contas a Pagar" some; lançamento de despesa vira só registro manual de saída de caixa, sem título nem vencimento. |
| `bancos` | Contas Bancárias | não | — | Menu "Bancos" some; Pulso mostra só caixa físico em "Onde o dinheiro está". |
| `conciliacao` | Conciliação Bancária | não | `bancos` | Menu "Conciliação" some; importação de OFX/CNAB desaparece. |
| `projecao` | Projeção de Fluxo | não | `receber` | O Rio do Caixa do Pulso mostra só passado; faixas "comprometido" e "previsto" somem. |
| `centro_custo` | Centro de Custo | não | — | Campo "Centro de custo" some de toda tela de lançamento, DRE e relatórios. |
| `cobranca` | Cobrança e Boletos | não | `receber`, `bancos` | Botão "Gerar boleto/Pix" some da parcela; baixa automática por retorno bancário desativada. |
| `cheques` | Cheques | não | `receber` | Forma de recebimento "Cheque" some do PDV e do Contas a Receber; tela de carteira de cheques some. |
| `dre` | DRE Gerencial | não | — | Menu "DRE" some; a informação continua disponível via Pulso e relatório de fluxo. |

## 3. Entidades

### Caixa

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| `id` | Id | sim | UUIDv7 |
| `empresa` | Id | sim | |
| `nome` | String | sim | "Caixa 1", "Cofre" |
| `local_operacao` | Id | não | filial/PDV a que pertence |
| `conta_razao` | Id | sim | conta analítica em 1.1.01, uma por caixa |
| `permite_negativo` | enum(`Sim`,`Nao`) | sim | padrão `Nao` |
| `ativo` | enum(`Sim`,`Nao`) | sim | |
| `versao` | Quantidade (inteiro) | sim | bloqueio otimista |

### SessaoCaixa

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| `id` | Id | sim | |
| `caixa` | Id | sim | referencia `Caixa` |
| `operador` | Id | sim | usuário que abriu |
| `abertura` | Instante | sim | |
| `fechamento` | Instante | não | nulo enquanto aberta |
| `valor_abertura` | Dinheiro | sim | suprimento inicial, pode ser zero |
| `valor_esperado` | Dinheiro | não | calculado no fechamento, antes da contagem |
| `valor_contado` | Dinheiro | não | informado pelo operador no fechamento cego |
| `quebra` | Dinheiro | não | `valor_contado - valor_esperado`; negativo = falta |
| `estado` | enum(`Aberta`,`Fechada`,`Auditada`) | sim | ver §4 |
| `dispositivo` | Id | sim | terminal onde a sessão correu |
| `versao` | Quantidade (inteiro) | sim | |

### MovimentoCaixa

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| `id` | Id | sim | |
| `sessao` | Id | sim | referencia `SessaoCaixa` |
| `tipo` | enum(`Suprimento`,`Sangria`,`Venda`,`Recebimento`,`Pagamento`,`QuebraCaixa`) | sim | |
| `valor` | Dinheiro | sim | sempre positivo; o sinal do efeito vem do `tipo` |
| `forma_pagamento` | Id | não | nulo para sangria/suprimento em espécie interna |
| `lancamento` | Id | sim | o `Lancamento` no razão que este movimento representa |
| `motivo` | String | não | obrigatório para `Sangria` e `QuebraCaixa` |
| `criado_em` | Instante | sim | |
| `criado_por` | Id | sim | |

### ContaBancaria

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| `id` | Id | sim | |
| `empresa` | Id | sim | |
| `banco` | String | sim | código Febraban, ex. "341" |
| `agencia` | String | sim | |
| `numero` | String | sim | |
| `digito` | String | não | |
| `tipo` | enum(`Corrente`,`Poupanca`,`Pagamento`) | sim | |
| `conta_razao` | Id | sim | conta analítica em 1.1.02, uma por conta bancária |
| `chave_pix` | String | não | para geração de cobrança |
| `ativa` | enum(`Sim`,`Nao`) | sim | |
| `versao` | Quantidade (inteiro) | sim | |

### ExtratoBancario / ItemExtrato

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| `id` (extrato) | Id | sim | |
| `conta_bancaria` | Id | sim | |
| `formato` | enum(`Ofx`,`Cnab240`,`Pix`,`Manual`) | sim | |
| `periodo_de` / `periodo_ate` | Data | sim | |
| `importado_em` | Instante | sim | |
| `importado_por` | Id | sim | |
| **ItemExtrato** | | | |
| `id` | Id | sim | |
| `extrato` | Id | sim | |
| `data` | Data | sim | |
| `descricao` | String | sim | texto bruto do banco |
| `documento` | String | não | número do documento informado pelo banco |
| `valor` | Dinheiro | sim | positivo = crédito, negativo = débito |
| `estado` | enum(`Pendente`,`Sugerido`,`Conciliado`,`Ignorado`) | sim | ver §4 |
| `lancamento_casado` | Id | não | preenchido quando `Conciliado` |
| `confianca_sugestao` | Percentual | não | score do casamento automático |

### Titulo

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| `id` | Id | sim | |
| `especie` | enum(`Receber`,`Pagar`) | sim | |
| `contraparte_tipo` | enum(`Cliente`,`Fornecedor`,`Funcionario`,`Socio`) | sim | |
| `contraparte_id` | Id | sim | referencia `clientes_pessoa` (cadastro único de papéis) |
| `origem_modulo` | String | sim | "vendas", "os", "avulso"... |
| `origem_id` | Id | não | id do agregado de origem |
| `emissao` | Data | sim | |
| `valor_original` | Dinheiro | sim | soma das parcelas na criação |
| `forma_cobranca` | enum(`Boleto`,`Pix`,`Carteira`,`DebitoAutomatico`,`Cartao`) | sim | |
| `centro_custo` | Id | não | |
| `observacao` | String | não | |
| `cancelado_em` | Instante | não | título cancelado não é apagado |
| `versao` | Quantidade (inteiro) | sim | |

### Parcela

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| `id` | Id | sim | |
| `titulo` | Id | sim | |
| `numero` | Quantidade (inteiro) | sim | 1..N dentro do título |
| `vencimento` | Data | sim | |
| `valor` | Dinheiro | sim | resultado de `Dinheiro::ratear(n)` sobre `valor_original` |
| `lancamento` | Id | sim | o `Lancamento` `Confirmado` que representa a parcela |
| `estado` | enum(`Aberta`,`Parcial`,`Quitada`,`Cancelada`,`Renegociada`) | sim | ver §4 |
| `valor_baixado` | Dinheiro | sim | soma das baixas; começa em zero |
| `nosso_numero` | String | não | atribuído pela cobrança |
| `politica_juros` | enum(`Nenhum`,`SimplesDiario`,`SimplesMensal`) | sim | |
| `taxa_juros` | Percentual | não | obrigatório se `politica_juros <> Nenhum` |
| `multa` | Percentual | não | aplicada uma vez no primeiro dia de atraso |
| `desconto_ate_data` | Data | não | |
| `desconto_valor` | Dinheiro | não | válido só até `desconto_ate_data` |

### Baixa

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| `id` | Id | sim | |
| `parcela` | Id | sim | |
| `data` | Data | sim | |
| `valor_recebido` | Dinheiro | sim | inclui juros e desconta desconto |
| `principal` | Dinheiro | sim | parte que abate o valor original |
| `juros` | Dinheiro | sim | calculado na hora da baixa, zero se em dia |
| `desconto` | Dinheiro | sim | zero se fora do prazo |
| `conta_destino` | Id | sim | caixa ou conta bancária que recebeu/pagou |
| `lancamento` | Id | sim | lançamento `Realizado` gerado pela baixa |
| `estornada_em` | Instante | não | |
| `criado_por` | Id | sim | |

### Recorrencia

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| `id` | Id | sim | |
| `descricao` | String | sim | "Aluguel da loja" |
| `especie` | enum(`Receber`,`Pagar`) | sim | |
| `tipo_valor` | enum(`Fixo`,`Indexado`,`Variavel`) | sim | |
| `valor_fixo` | Dinheiro | não | obrigatório se `tipo_valor = Fixo` |
| `indice` | String | não | "IGPM", "IPCA"; obrigatório se `Indexado` |
| `media_ultimos_n` | Quantidade (inteiro) | não | obrigatório se `Variavel` |
| `regra_periodicidade` | enum(`Mensal`,`Semanal`,`Anual`,`Personalizada`) | sim | |
| `dia_referencia` | Quantidade (inteiro) | não | dia do mês/semana |
| `expressao_cron` | String | não | obrigatório se `Personalizada` |
| `inicio` | Data | sim | |
| `fim` | Data | não | |
| `contraparte` | Contraparte | sim | cliente/fornecedor do título gerado — acrescentado no domínio (`mod-financeiro`): sem ele não dá para materializar um `Titulo` |
| `conta_contrapartida` | Id | sim | conta do razão a debitar/creditar |
| `centro_custo` | Id | não | |
| `antecedencia_geracao_dias` | Quantidade (inteiro) | sim | quando vira `Titulo` real |
| `categoria` | Id | não | propagada para cada `Titulo` materializado — ver `CategoriaFinanceira` abaixo |
| `ativa` | enum(`Sim`,`Nao`) | sim | |

O domínio implementa `Mensal`/`Semanal`/`Anual` em `Recorrencia::ocorrencias`;
`Personalizada` (cron) fica reservada — enumerar ocorrências dela exige um agendador que
ainda não existe, e a chamada devolve `ErroFinanceiro::RegraDeRecorrenciaInvalida` até lá.

### CategoriaFinanceira

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| `id` | Id | sim | |
| `empresa` | Id | sim | |
| `nome` | String | sim | "Aluguel", "Internet", "Assinatura SaaS — Cliente X" |
| `especie` | enum(`Receber`,`Pagar`) | não | `null` serve para custo e receita |
| `ativa` | enum(`Sim`,`Nao`) | sim | inativa some do seletor; títulos antigos mantêm o vínculo |

Rótulo livre para relatório/gráfico, **fora** do plano de contas — nunca participa da
contabilização (a conta de resultado continua resolvida por `PapelConta`, sempre). Existe só
para alimentar agregações por categoria e mês (`TotalPorCategoriaNoPeriodo`, §6): quanto cada
categoria de custo recorrente pesou, quanto cada categoria de receita (projeto/cliente de
SaaS) rendeu, mês a mês — a base para acompanhar churn e receita recorrente. `Titulo.categoria`
é opcional em qualquer lançamento, não só nos recorrentes.

### CentroCusto, FormaPagamento, CondicaoPagamento

| Campo | Tipo | Obrigatório | Regra |
|---|---|---|---|
| **CentroCusto** `id`, `codigo`, `nome`, `pai`, `responsavel`, `ativo` | Id/String/Id/Id/enum | sim/sim/sim/não/não/sim | hierárquico como o plano de contas |
| **FormaPagamento** `id`, `nome`, `tipo`, `conta_razao_destino`, `dias_compensacao`, `taxa_percentual`, `ativa` | Id/String/enum(`Dinheiro`,`Debito`,`Credito`,`Pix`,`Boleto`,`Cheque`,`Carteira`)/Id/Quantidade(inteiro)/Percentual/enum | sim | `dias_compensacao` alimenta "valores em trânsito" |
| **CondicaoPagamento** `id`, `nome`, `numero_parcelas`, `intervalo_dias`, `entrada` | Id/String/Quantidade(inteiro)/Quantidade(inteiro)/enum(`Sim`,`Nao`) | sim | "30/60/90", "à vista", "entrada + 3x" |

## 4. Máquinas de estado

```mermaid
stateDiagram-v2
    [*] --> Aberta: AbrirCaixa
    Aberta --> Aberta: sangria / suprimento / venda
    Aberta --> Fechada: FecharCaixa (fechamento cego)
    Fechada --> Auditada: supervisor confere a quebra
    note right of Fechada
        valor_contado é digitado ANTES
        do sistema revelar valor_esperado.
        Quebra vira lançamento em 5.x.
    end note
```

```mermaid
stateDiagram-v2
    [*] --> Aberta: título lançado (Confirmado no razão)
    Aberta --> Parcial: baixa parcial
    Parcial --> Parcial: nova baixa parcial
    Aberta --> Quitada: baixa total
    Parcial --> Quitada: baixa completa o saldo
    Aberta --> Cancelada: cancelamento (estorno do Confirmado)
    Aberta --> Renegociada: renegociação
    Parcial --> Renegociada: renegociação
    Renegociada --> [*]: estorna o saldo e gera novo Titulo
    Quitada --> [*]
    Cancelada --> [*]
```

```mermaid
stateDiagram-v2
    [*] --> Pendente: item importado do extrato
    Pendente --> Sugerido: casamento automático por valor+data+documento
    Sugerido --> Conciliado: usuário confirma
    Pendente --> Conciliado: usuário casa manualmente
    Sugerido --> Pendente: usuário rejeita a sugestão
    Pendente --> Ignorado: usuário marca como não pertinente (tarifa já reconhecida etc.)
    Conciliado --> Pendente: desfeito pelo usuário (auditado)
```

## 5. Comandos

| Comando | Permissão | Risco | O que faz | Erros possíveis |
|---|---|---|---|---|
| `CadastrarCaixa` ✅ | `financeiro.caixa.cadastrar` | Baixo | Cadastra um caixa físico apontando para uma conta analítica **já existente** do plano | `NomeDeCaixaVazio`, `ContaDeCaixaInvalida` |
| `AbrirCaixa` ✅ | `financeiro.caixa.abrir` | Baixo | Cria `SessaoCaixa`, lança suprimento inicial se houver | `CaixaJaAberto`, `CaixaInativo` |
| `RegistrarSuprimento` ✅ | `financeiro.caixa.suprimento` | Baixo | `MovimentoCaixa Suprimento`, D Caixa / C Bancos-Cofre | `CaixaFechado` |
| `RegistrarSangria` ✅ | `financeiro.caixa.sangria` | Médio | `MovimentoCaixa Sangria`, exige motivo | `CaixaFechado`, `ValorSuperaSaldoDoCaixa` |
| `FecharCaixa` ✅ | `financeiro.caixa.fechar` | Médio | Congela a sessão, pede `valor_contado` antes de mostrar o esperado, gera lançamento de quebra se houver | `QuebraExigeMotivo` |
| `LancarTituloAReceber` ✅ | `financeiro.receber.criar` | Baixo | Cria `Titulo` + `Parcela`(s), um lançamento `Confirmado` D Clientes a receber / C Receita por parcela; `categoria` opcional | `ValorInvalido`, `NumeroDeParcelasInvalido` |
| `LancarTituloAPagar` ✅ | `financeiro.pagar.criar` | Baixo | Espelho a pagar: D Despesa / C Fornecedores; `categoria` opcional | idem |
| `BaixarRecebimento` ✅ | `financeiro.receber.baixar` | Médio | Calcula juros/multa/desconto na data, cria `Baixa`, lançamento `Realizado` D Caixa/Bancos + D Descontos / C Clientes + C Receita financeira. `meio_pagamento` (`Dinheiro`\|`Pix`\|`Cartao`, `MeioPagamento::papel`) decide Caixa vs. Bancos quando `conta_destino` não escolhe uma conta específica (2026-09-15) | `ParcelaNaoBaixavel`, `ValorSuperaSaldo` |
| `BaixarPagamento` ✅ | `financeiro.pagar.baixar` | Médio | Espelho a pagar — mesmo campo `meio_pagamento` | idem |

> **Nota (2026-09-15) — `meio_pagamento` decide Caixa vs. Bancos:** pedido explícito do
> usuário — "se for dinheiro cai na conta caixa, se não cai na conta bancária". Antes,
> `BaixarRecebimento` sempre assumia `PapelConta::Caixa` e `BaixarPagamento` sempre assumia
> `PapelConta::Bancos` como padrão, **independente de como o dinheiro de fato circulou** — o
> único jeito de mudar isso era passar `conta_destino` na mão. Agora os dois comandos exigem
> `meio_pagamento: MeioPagamento` (`Dinheiro`\|`Pix`\|`Cartao`, novo, `mod-financeiro`), e é
> ele quem decide o papel padrão (`MeioPagamento::papel`) — `Dinheiro` vai para `Caixa`;
> `Pix`/`Cartao` vão para `Bancos`, tratados igual de propósito (o app não modela "valores em
> trânsito" nem prazo de compensação da adquirente — a baixa só ocorre quando o dinheiro já
> está confirmado). `conta_destino` continua existindo como override explícito (ex.: escolher
> uma das várias contas bancárias de `CriarContaBancaria`). Sem coluna nova em
> `financeiro_baixa` — a conta de fato movimentada já fica registrada no lançamento que a
> baixa gera, então `meio_pagamento` é só o critério de roteamento na hora, não um dado a
> persistir. `mod_compras::confirmar_entrada_comum` (pagamento de fornecedor no ato) assume
> `MeioPagamento::Pix` — não há seletor de meio de pagamento na UI de compras ainda.
>
> **Nota (2026-09-15) — `baixar_recebimento_comum`:** mesmo padrão de `baixar_pagamento_comum`
> (chamável direto por outro módulo, na mesma transação, sem passar pelo despacho de
> `Comando`), extraído do corpo de `BaixarRecebimento` — usado por
> `mod_os::FaturarOrdemServico` quando a OS já foi paga no ato (fatura e recebe no mesmo
> clique, o caso comum no balcão de assistência técnica).
>
> **Nota (2026-09-04) — decisão sobre `CadastrarCaixa`:** não estava no §5 original (a
> primeira versão deste doc já sinalizava a lacuna). Decisão tomada: o comando **não cria**
> a conta analítica do caixa — recebe o `Id` de uma conta já existente no plano (Ativo,
> analítica, ativa) e só vincula. Editar o plano de contas em runtime (criar uma sub-conta
> nova em `1.1.01` por caixa) é uma feature própria, ainda não construída; até lá, a conta é
> escolhida entre as que já existem — a `1.1.01` do plano padrão serve para o primeiro caixa.
> Permissão nova: `financeiro.caixa.cadastrar` (Baixo, submódulo `caixa`).
>
> **Nota (2026-09-04) — saldo do caixa:** `RegistrarSangria` e `FecharCaixa` não mantêm um
> contador de saldo à parte. Ambos leem `RepositorioRazao::saldo_realizado` (soma das
> partidas `Realizado` da conta do caixa) — a mesma fonte que qualquer relatório vai usar
> depois. `FecharCaixa` calcula `valor_esperado` assim, sem o operador ver antes de digitar
> `valor_contado` (fechamento cego, §11.3).
>
> **Nota (2026-09-03):** `LancarTitulo`/`BaixarParcela` foram divididos por espécie porque
> `cardeal_modkit::Comando` tem uma só `PERMISSAO` const — `financeiro.receber.criar` e
> `financeiro.pagar.criar` são autorizações distintas, e o despachante checa a permissão
> **antes** de o comando ver a carga. O `receituario` (`lancar_titulo`/`baixar_parcela`) já
> trata as duas espécies; os comandos a pagar são o espelho fino. As linhas ✅ estão
> implementadas com testes de integração (`crates/modulos/mod-financeiro/tests/comandos.rs`).
> A conta de resultado do título avulso a receber usa o papel `ReceitaVendas` (o único papel
> de receita semeado por `plano_padrao` hoje); um seletor de conta de resultado no comando
> vem depois.
| `EstornarBaixa` ✅ | `financeiro.receber.estornar` | Alto | Estorna o lançamento `Realizado` (`Razao::estornar`), reabre a parcela (`Parcial` ou `Aberta` conforme sobra saldo baixado) | `BaixaJaEstornada` |
| `RenegociarTitulo` ✅ | `financeiro.receber.renegociar` | Alto | Marca as parcelas em aberto como `Renegociada`, cria um `Titulo` novo com o saldo consolidado e as condições novas — **sem** lançamento novo (ver nota abaixo) | `SemSaldoParaRenegociar` |
| `CancelarTitulo` ✅ (2026-10-15, `financeiro.cancelar_titulo.v1`) | `financeiro.titulo.cancelar` | Alto | Cancela a conta lançada errado: estorna no Razão o `Confirmado` de cada parcela e marca parcelas e título como cancelados (nunca apaga). Só para título lançado **no financeiro** (avulso, de recorrência ou importado na implantação): o que veio de compra, venda, PDV, OS ou renegociação se desfaz pela origem. Recusa título com baixa válida (estornar um recebimento de verdade é decisão à parte, `EstornarBaixa`). Motivo ≥ 10 caracteres. Parcela cancelada não aceita baixa. O caminho "pela origem" é `desfazer_titulo_da_origem_comum` (2026-10-20, usado pelo estorno da entrada de compra): estorna as baixas, o lançamento de cada parcela e cancela — quem chama decide antes se estornar pagamento é aceitável. O **abatimento** pela origem é `abater_titulo_da_origem_comum` (2026-10-27, usado pelas devoluções ao fornecedor e de venda): abate as parcelas em aberto do título, da que vence primeiro em diante, com uma baixa **sem dinheiro** (`valor_recebido` zero — os relatórios de pago e recebido não a contam; sem juros nem multa) — a pagar: D Fornecedores / C a conta que o chamador diz; a receber: D essa conta / C Clientes a receber; o que não couber vira um título da espécie oposta com a contraparte (o crédito com o fornecedor, em Clientes a receber; o crédito do cliente, em Fornecedores) | `TituloJaCancelado`, `TituloDeOutraOrigem`, `TituloComMovimento`, `MotivoDoCancelamentoCurto` |
| `AlterarVencimento` ✅ (2026-10-15, `financeiro.alterar_vencimento.v1`) | `financeiro.titulo.editar` | Médio | Muda o vencimento de uma parcela `Aberta`/`Parcial`, de título de qualquer origem (o fornecedor que prorrogou). A parcela é a fonte do vencimento para listas, aging, projeção e régua; o lançamento do Razão não se edita | `ParcelaNaoBaixavel`, `VencimentoAntesDaEmissao` |
| `EditarTitulo` ✅ (`financeiro.editar_titulo.v1`) | `financeiro.titulo.editar` | Médio | Vencimento e descrição de qualquer origem. Valor, com quem e categoria na conta do financeiro sem baixa (estorna e relança). Na conta de outra origem (OS, venda, compra) o valor só **diminui**: a diferença é um abatimento — baixa sem dinheiro em Descontos concedidos (a receber) ou Outras receitas (a pagar) —, que aparece no histórico, se estorna e é desfeito junto ao desfaturar a OS. Excluir a conta da OS é desfaturar a OS | `TituloDeOutraOrigem`, `TituloComMovimento`, `ValorInvalido` |
| `CriarRecorrencia` ✅ | `financeiro.recorrencia.criar` | Médio | Grava a regra (`categoria` opcional); não gera título imediatamente | `RegraDeRecorrenciaInvalida` |
| `EditarRecorrencia` ✅ | `financeiro.recorrencia.criar` | Médio | Descrição, valor, dia, fim e categoria da regra; vale para o que ainda vai nascer | `RegraDeRecorrenciaInvalida` |
| `EncerrarRecorrencia` ✅ | `financeiro.recorrencia.criar` | Alto | Desativa a regra; com `cancelar_futuras`, cancela as contas geradas que vencem de hoje em diante sem baixa | — |
| `DefinirLimiteDeAprovacao` ✅ | `financeiro.pagar.autorizar` | Alto | Conta a pagar com valor total acima do limite só se paga aprovada (baixa, lote, "já pago" ao lançar; não a conciliação nem o pago no ato da compra/encomenda); `None` tira a regra | `VALOR_INVALIDO` |
| `DecidirPagamento` ✅ | `financeiro.pagar.autorizar` | Alto | Aprova ou rejeita (com motivo) o pagamento de uma conta acima do limite; quem tem a permissão aprova ao pagar | `CAMPO_OBRIGATORIO`, `REGRA_VIOLADA` na baixa |
| `DefinirDadosContaBancaria` ✅ | `financeiro.banco.editar` | Baixo | Tipo (corrente, poupança, investimento, caixa físico), banco, agência e número de uma conta do Disponível | `NAO_ENCONTRADO` |
| `MaterializarRecorrencia` ✅ | (tarefa agendada, sem permissão de usuário) | Baixo | `materializar_recorrencias_pendentes` — gera `Titulo` real quando falta `antecedencia_geracao_dias`, idempotente por `(origem_id, emissao)` | — |
| `CriarCategoria` ✅ | `financeiro.categoria.criar` | Baixo | Cria `CategoriaFinanceira` | `NomeDeCategoriaVazio` |
| `CriarContaBancaria` ✅ | `financeiro.banco.criar` | Baixo | Abre uma conta analítica nova, filha de `1.1` (Disponível) — `1.1.05`, `1.1.06`… (`CodigoConta::proximo_filho`, novo em `cardeal-ledger`). **Decisão**: não mexe em `1.1.02 "Bancos"`, que continua sendo o destino de `BaixarPagamento`/`BaixarRecebimento` quando `meio_pagamento` não é `Dinheiro` e `conta_destino` não escolhe uma conta específica; cada conta nova nasce com `papel: None` — só endereçável pelo `Id`, escolhido na tela | — |
| `ImportarContasEmAberto` ✅ (2026-10-16, `financeiro.importar_contas.v1`; prévia `financeiro.previa_importacao_contas.v1`) | `financeiro.titulo.importar` (+ `financeiro.receber.criar`/`financeiro.pagar.criar` conforme a planilha e `clientes.pessoa.criar` se houver pessoa nova) | Médio | A implantação do primeiro dia (`mod_financeiro::importacao`): um CSV com uma conta por linha — `Tipo` (Receber/Pagar), `Vencimento` e `Valor` em aberto obrigatórios; `Nome` e `CPF/CNPJ` dizem de quem é (achada pelo documento ou, sem ele, pelo nome; nome repetido no cadastro é erro e pede o documento; quem não está é **cadastrado** só com nome e documento, como cliente ou fornecedor); `Emissão` (padrão: o vencimento ou hoje, o que vier antes), `Número`, `Categoria` e `Descrição` vão para a observação. Cada linha vira um título de uma parcela pelo mesmo `lancar_titulo_comum` do avulso, com origem `importacao` e uma **chave estável** da linha (FNV-1a de tipo, pessoa, vencimento, valor, observação e ocorrência) como `origem_id` — importar de novo não duplica, nem ressuscita o que foi cancelado. É **saldo de abertura**, não receita nem despesa do período (§7). Pode ser cancelado por `CancelarTitulo` enquanto não tiver baixa. Tudo ou nada | `REGRA_VIOLADA` (linhas com erro), `SEM_PERMISSAO` |
| `DefinirSaldoInicial` ✅ (2026-10-15, `financeiro.definir_saldo_inicial.v1`) | `financeiro.banco.editar` | Médio | O saldo de uma conta do Disponível na data da implantação: `Realizado` D conta / C Lucros acumulados (3.2) — crédito no Disponível quando negativo (cheque especial). **Um só por conta**: redefinir estorna o anterior e lança de novo (origem `financeiro/saldo_inicial/<conta>`); zero tira o saldo. A conferência banco × sistema deixa de acusar "saldo inicial não lançado". Na tela, a conta nova já pede o "saldo hoje" | `ContaDisponivelInvalida` |
| `TransferirEntreContas` ✅ (2026-10-15, `financeiro.transferir_entre_contas.v1`) | `financeiro.banco.transferir` | Médio | `Realizado` D destino / C origem (origem `financeiro/transferencia`), com a linha em `financeiro_transferencia` para listar e cancelar. **Dinheiro em espécie não fica negativo**: de um caixa (papel Caixa ou conta de caixa cadastrado) exige saldo; banco pode (cheque especial). É como o dinheiro da sangria, que cai em `1.1.02 Bancos`, chega à conta bancária de verdade | `TransferenciaParaAMesmaConta`, `SaldoInsuficienteNaOrigem`, `ContaDisponivelInvalida` |
| `CancelarTransferencia` ✅ (2026-10-15, `financeiro.cancelar_transferencia.v1`) | `financeiro.banco.transferir` | Médio | Estorna o lançamento (os dois lados de uma vez) e marca `cancelada_em`; motivo ≥ 10 caracteres | `TransferenciaJaCancelada` |
| `DesativarContaDisponivel` ✅ (2026-10-15, `financeiro.desativar_conta.v1`) | `financeiro.banco.editar` | Médio | `razao_conta.ativa = 0` (nunca apaga). Recusa as contas do sistema (Caixa, Bancos, Aplicações, Valores em trânsito), a conta de um caixa cadastrado e a conta com saldo ("transfira antes") | `ContaDisponivelInvalida`, `ContaComSaldo` |
| `ImportarExtrato` | `financeiro.conciliacao.importar` | Baixo | Parseia OFX/CNAB240/Pix, cria `ItemExtrato` em `Pendente`, dispara casamento automático | `FormatoInvalido`, `PeriodoJaImportado` |
| `ConciliarItem` | `financeiro.conciliacao.confirmar` | Médio | Vincula `ItemExtrato` a um `Lancamento`/`Baixa` existente ou cria um novo | `ItemJaConciliado`, `ValorDivergente` |
| `CriarCentroCusto` | `financeiro.centro_custo.criar` | Baixo | | `CodigoDuplicado` |
| `GerarCobranca` | `financeiro.cobranca.gerar` | Baixo | Solicita boleto/Pix via `PortaBanco`, grava `nosso_numero` | `ContaSemConvenio` |
| `RegistrarCheque` ✅ (2026-10-14, `financeiro.registrar_cheque.v1`) | `financeiro.cheque.registrar` | Médio | Sobre uma parcela a receber **já existente**: dá a baixa em **Cheques a receber** (D 1.2.03 / C Clientes; o caixa não muda) e guarda o cheque `EmCarteira` com banco/agência/conta/número/emitente e o "bom para" (pré-datado). O mesmo cheque não entra duas vezes enquanto não for devolvido (devolvido pode ser reapresentado) | `ChequeDuplicado`, `DadosDoChequeInvalidos`, `DataDoChequeInvalida` |
| `CompensarCheque` ✅ (2026-10-14, `financeiro.compensar_cheque.v1`) | `financeiro.cheque.compensar` | Médio | D Banco (conta do 1.1 escolhida) / C Cheques a receber, na data (entre o recebimento e hoje) — um movimento que a Conciliação casa com o depósito no extrato | `ChequeEmEstadoInvalido`, `DataDoChequeInvalida` |
| `DevolverCheque` ✅ (2026-10-14, `financeiro.devolver_cheque.v1`) | `financeiro.cheque.devolver` | Alto | Estorna a compensação, se houve, e a baixa: a parcela volta a ficar em aberto. Alínea (11, 12, 21…) e observação vão no motivo dos estornos; evento `financeiro.cheque_devolvido.v1` `{ titulo, cheque, motivo }` | `ChequeEmEstadoInvalido` |

> **Nota (2026-09-05) — `EstornarBaixa`/`RenegociarTitulo`:** implementados com teste de
> integração de ponta a ponta (`crates/modulos/mod-financeiro/tests/comandos.rs`). Duas
> simplificações deliberadas em relação ao spec original: (1) não existe ainda o conceito de
> "período fechado" no sistema, então `PeriodoFechado` não é um erro possível — fica para
> quando houver fechamento de competência; (2) `RenegociarTitulo` **não gera lançamento
> algum** no Razão. A receita/despesa já foi reconhecida quando o título original foi lançado
> (um `Confirmado` por parcela em `LancarTitulo`) — renegociar só reagenda o
> recebimento/pagamento, não é um fato gerador novo, então as parcelas do título novo nascem
> com `lancamento: None` (o mesmo estado transitório que qualquer `ConstrutorTitulo` produz
> antes de ser postado) e as parcelas antigas mantêm intacto o lançamento que já as
> representava. `SemSaldoParaRenegociar` cobre tanto "sem saldo em aberto" quanto o
> `TituloQuitado` que este spec citava — é o mesmo caso, não valeu a pena um segundo erro.
> Ambas as permissões (`financeiro.receber.estornar`/`.renegociar`) valem para qualquer
> espécie de título — não há um par `financeiro.pagar.estornar`/`.renegociar` ainda, e por
> isso um papel com a permissão de receber também consegue estornar/renegociar um título a
> pagar; corrigir isso (permissão por espécie) fica para quando tiver um caso de uso real
> pedindo o contrário.

> **Nota (2026-09-06) — `CriarRecorrencia`/`MaterializarRecorrencia`/`CategoriaFinanceira`:**
> pedido do usuário para dar suporte a custos e receitas recorrentes (aluguel, internet,
> assinaturas de SaaS vendidas) e a uma categoria livre para gráficos de churn/receita por
> projeto. Duas simplificações deliberadas em relação ao §7 original: (1) não existe a
> materialização em duas fases (`Previsto` na criação da regra, depois estornado e recriado
> `Confirmado` no vencimento) que a tabela do §7 descrevia — `materializar_recorrencias_pendentes`
> gera o `Titulo` já `Confirmado` direto quando entra na janela de antecedência, sem um
> `Previsto` intermediário (mais simples, e o "Rio do Caixa" já projeta o que ainda não foi
> materializado via `Recorrencia::ocorrencias`, então o `Previsto` não tinha um consumidor
> real); (2) `CriarCompromisso`-style exceção explícita para forçar uma recorrência
> conflitante não existe — não há conflito possível aqui (`Recorrencia` não reserva recurso
> nenhum). A idempotência da materialização é garantida checando `financeiro_titulo` por
> `(origem_modulo='financeiro_recorrencia', origem_id, emissao)` antes de cada geração — a
> regra em si não guarda um cursor de "última ocorrência gerada". `categoria` foi adicionada a
> **todo** lançamento de título (`LancarTituloAReceber`/`LancarTituloAPagar`/`CriarRecorrencia`),
> não só ao recorrente — o pedido original restringia a categoria ao fluxo recorrente, mas o
> campo é opcional e sem custo extra torná-lo disponível em qualquer lançamento, o que serve
> melhor o objetivo final (acompanhar receita por projeto/cliente mês a mês, mesmo quando o
> lançamento em si é avulso).

> **Nota (2026-10-20):** `DadosLancamentoTitulo.cronograma` (e `ConstrutorTitulo::cronograma`)
> dá as parcelas uma a uma — vencimento e valor de cada, como as duplicatas de uma nota de
> compra —, no lugar de N parcelas iguais a cada X dias; a soma precisa fechar com o título
> (`CronogramaNaoFecha`). E `titulo_da_origem` passou a devolver o título **vivo** antes do
> cancelado: desfeita e refeita no mesmo dia, a origem tem dois títulos com a mesma emissão, e o
> empate podia devolver o cancelado (o desfaturamento de uma OS refaturada no mesmo dia não
> cancelaria o título novo).

## 6. Consultas

| Consulta | Permissão | Uso na UI | Índice que a sustenta |
|---|---|---|---|
| `FluxoDeCaixaDiario` | `financeiro.pulso.ver` | Rio do Caixa do Pulso | `razao_lanc_fluxo(empresa, liquidacao, vencimento, competencia, estado)` |
| `SaldoDeCaixa` | `financeiro.pulso.ver` | "Onde o dinheiro está" | `razao_partida_conta(conta, lancamento)` |
| `ParcelasVencendo` | `financeiro.receber.ver` / `financeiro.pagar.ver` | Grade de Contas a Receber/Pagar, "Exige ação hoje" | `financeiro_parcela(titulo, vencimento, estado)` |
| `HorizonteFinanceiro` | `financeiro.projecao.ver` | Rio do Caixa (faixas comprometido/previsto) | agregação em memória sobre `ParcelasVencendo` + `Recorrencia` + estimativa |
| `ExtratoDaConta` | `financeiro.banco.ver` | Tela de conta bancária | `financeiro_item_extrato(extrato, data)` |
| `ItensAConciliar` | `financeiro.conciliacao.ver` | Tela de Conciliação | `financeiro_item_extrato(estado, extrato)` |
| `PlanoDeContas` / `CategoriasPorConta` ✅ (2026-10-09) | `financeiro.plano.ver` | Aba Plano de contas: a árvore inteira em ordem numérica de código (até 5 níveis) e os pares (conta, categoria) que lançam nela | `razao_conta(empresa)` + `financeiro_categoria(conta)` |
| `ItensDoExtrato` ✅ (2026-10-09) | `financeiro.conciliacao.ver` | Aba Conciliação: as linhas do extrato importado de uma conta bancária, cada pendente com até 3 sugestões de casamento (confiança 60–100): **valor exatamente igual** a uma baixa já feita naquela conta (peso maior, só até 7 dias de distância) ou ao saldo de uma parcela em aberto de mesmo sentido (entrada ↔ a receber, saída ↔ a pagar); data próxima e número do documento no texto do título aumentam a confiança | `financeiro_item_extrato(empresa, conta, estado, data)` + parcelas em aberto + baixas × `razao_partida` |
| `SaudeFinanceira` ✅ (2026-10-09) | `financeiro.dre.ver` | Cartão da Visão geral: score 0–100 e semáforo (≥70 verde, 40–69 amarelo, <40 vermelho) de cinco sinais ponderados — liquidez 25 (caixa + a receber em 30 dias ÷ a pagar em 30 dias; 0 pts a 0,5×, 100 a 1,5×), inadimplência 20 (0 pts a 20%), margem EBITDA dos últimos 3 meses 20 (100 pts a 15%), giro de estoque 20 (100 pts a 1× por mês; informado pela tela, pois pertence ao estoque) e fluxo projetado em 30 dias 15. Sinal sem dados sai e os pesos se reescalam: nunca premia a ausência de informação. Mostra o que mais puxa para baixo com a dica de ação | `razao_*` + parcelas em aberto (`financeiro::saude`) |
| `AgingAReceber` / `AgingAPagar` ✅ (2026-10-09) | `financeiro.receber.ver` / `financeiro.pagar.ver` | Aba Cobrança: o saldo em aberto por faixa de atraso (a vencer, 1–30, 31–60, 61–90, +90 dias), o total vencido, a **taxa de inadimplência** (vencido há +30 dias ÷ total em aberto) e os devedores do maior vencido para o menor, com o atraso da parcela mais antiga; WhatsApp a um clique com a mensagem de cobrança | `financeiro_parcela`/`financeiro_titulo` em aberto (`titulos_em_aberto`) |
| `DfcDoPeriodo` ✅ (2026-10-09) | `financeiro.dre.ver` | Aba Resultado e caixa › DFC pelo método **direto**: saldo de abertura, entradas e saídas realizadas no período abertas por atividade (operacional, investimento, financiamento) e por contraparte, variação e saldo final — que bate com o saldo realizado das contas de caixa do Razão (testado). Cada contrapartida de um lançamento que mexe no caixa vira uma linha (um recebimento com juros dá "Recebimentos de clientes" e "Receitas financeiras"); transferência entre contas de caixa não tem contraparte e some. "Caixa" = papel Caixa/Bancos/ValoresEmTransito, próprio ou herdado. Data = liquidação (ou competência) | `razao_partida` × `razao_lancamento` (`cardeal_ledger::movimentos_de_caixa`) |
| `DfcIndiretoDoPeriodo` ✅ (2026-10-14, `financeiro.dfc_indireto_do_periodo.v1`) | `financeiro.dre.ver` | Aba Resultado e caixa › DFC › "Método indireto": o **lucro líquido da DRE** e, com o sinal trocado, a variação de cada conta patrimonial fora do caixa nos mesmos lançamentos da DRE (Confirmado/Realizado/Estornado, pela competência) — ativo que cresce prendeu dinheiro, passivo que cresce o soltou. Classificação: depreciação/amortização (pelo nome) nas operacionais; senão o grupo de fluxo da conta; senão o papel (Empréstimos, Capital, Retiradas, Lucros acumulados → financiamento; Aplicações → investimento); senão o imobilizado pelo código (1.4 → investimento); o resto, operacional, com rótulos como "(Aumento) redução de contas a receber". Termina na **mesma variação** do método direto; se um lançamento tem competência num período e liquidação noutro, a sobra aparece numa linha própria ("Diferença de datas"), nunca some — zero no caso normal (testado com venda e compra a prazo, baixas, depreciação, máquina à vista, empréstimo e retirada) | `cardeal_ledger::variacoes_patrimoniais` + `resultado_por_conta` + `movimentos_de_caixa` |
| `CarteiraDeCheques` ✅ (2026-10-14, `financeiro.carteira_de_cheques.v1`) | `financeiro.cheque.ver` | Aba Cheques: os cheques (filtro por estado) com o cliente e a descrição do título, o "bom para" mais antigo primeiro; a tela soma em carteira, os que já podem ir ao banco e os devolvidos | `financeiro_cheque(empresa, estado, bom_para)` (migração v11) |
| `BalanceteDoPeriodo` ✅ (2026-10-14, `financeiro.balancete_do_periodo.v1`) | `financeiro.dre.ver` | Aba Resultado e caixa › Balancete: cada conta com saldo anterior, débitos, créditos e saldo atual (D/C), agrupadoras somadas, ordem numérica dos códigos. Pela competência (Confirmado/Realizado/Estornado), então sempre fecha. Sem encerramento de exercício no sistema, as contas de resultado acumulam só o **ano**; o resultado dos anos anteriores entra numa linha do PL ("Resultado de exercícios anteriores (não encerrado)") | `cardeal_ledger::balancete` |
| `RecebimentosNoPeriodo` / `PagamentosNoPeriodo` ✅ (2026-11-06, `financeiro.recebimentos_no_periodo.v1` / `…pagamentos…`) | `financeiro.receber.ver` / `financeiro.pagar.ver` | Financeiro › Relatórios › "Recebimentos/Pagamentos por dia" (§6.11): as baixas não estornadas do período com o título (pessoa, descrição, categoria) | `financeiro_baixa(parcela, data)` × parcela × título |
| `VencimentosAReceber` / `VencimentosAPagar` ✅ (2026-11-05, `financeiro.vencimentos_a_receber.v1` / `…_a_pagar.v1`) | `financeiro.receber.ver` / `financeiro.pagar.ver` | Visão geral › quadros "Esta semana", "Este mês", "Próximo mês" e "Em atraso" (§6.10) | `financeiro_parcela(empresa, vencimento)` × `financeiro_titulo(especie)` |
| `DfcGerencialDoAno` ✅ (2026-11-05, `financeiro.dfc_gerencial_do_ano.v1`) | `financeiro.dre.ver` | Resultado › DFC › "Mês a mês, por conta" e "Orçado × realizado" (§6.9): o caixa realizado do ano, 12 meses, por conta do plano — a baixa vai para a conta do título de origem — com o orçado no mesmo sinal | `movimentos_de_caixa` + `financeiro_baixa` × `financeiro_parcela.lancamento` (e o estorno por `razao_lancamento.estorna`) + `financeiro_orcamento` |
| `OrcamentoDoAno` ✅ (2026-10-26, `financeiro.orcamento_do_ano.v1`) | `financeiro.dre.ver` | Resultado › Orçamento: cada conta de resultado (analítica, ativa) com o orçado e o realizado de cada mês no sentido em que se orça — e, desde 2026-11-05, as contas que se orçam pelo caixa (`de_caixa`: compras, investimentos, financiamentos), com o realizado pelo caixa (§6.7) | `financeiro_orcamento(empresa, conta, competencia)` + `resultado_por_conta` por mês + `dfc_gerencial::caixa_por_conta` |
| `DiarioDoPeriodo` ✅ (2026-10-14, `financeiro.diario_do_periodo.v1`) | `financeiro.dre.ver` | O diário do período: cada lançamento (número, competência, histórico, estado) com as partidas — para o pacote do contador | `cardeal_ledger::diario` |
| `DreDoPeriodo` / `DreComparativa` ✅ (2026-10-09; no lugar de `DreDoMes`) | `financeiro.dre.ver` | Aba Resultado: DRE de um período; comparativo mês × mês anterior × mesmo mês do ano anterior. Estrutura: receita bruta › deduções (descontos, devoluções, impostos sobre venda) › receita líquida › CMV/CSV › lucro bruto › outras receitas e despesas operacionais › EBITDA › resultado financeiro › lucro líquido. Cada linha é uma **contribuição com sinal**, então o lucro líquido é sempre receitas − despesas do Razão (propriedade testada). Conta aberta pelo usuário herda o papel da sintética; sem papel conhecido cai em "outras", nunca some. Entram `Confirmado`/`Realizado`/`Estornado` pela competência; `Previsto` não | `razao_lancamento(empresa, competencia, estado)` + `razao_partida(conta)` (`cardeal_ledger::resultado_por_conta`) |
| `PosicaoPorCentroCusto` | `financeiro.centro_custo.ver` | Relatório de centro de custo | `razao_partida_cc(centro_custo, lancamento)` |
| `HistoricoDoCliente` | `financeiro.receber.ver` | Ficha do cliente (aba financeira) | `financeiro_titulo(contraparte_tipo, contraparte_id)` |
| `SessoesEmAberto` | `financeiro.caixa.ver` | "Caixa 2 aberto há 14h" no Pulso | `financeiro_sessao_caixa(estado) WHERE estado = 'Aberta'` |
| `Categorias` ✅ | `financeiro.categoria.ver` | Seletor de categoria ao lançar título/recorrência | `financeiro_categoria(empresa, nome) WHERE ativa = 1` |
| `TotalPorCategoriaNoPeriodo` ✅ | `financeiro.categoria.ver` | Gráfico de custo/receita por categoria e mês (churn, MRR por projeto) | agregação em memória sobre `financeiro_baixa` join `financeiro_titulo`, filtrando por `data` |
| `TituloDaOrigem` ✅ (novo, 2026-09-11) | `financeiro.receber.ver` | Detalhe de OS (`os`)/vendas/compras faturada: "qual título isto gerou" | `financeiro_titulo(empresa, origem_modulo, origem_id)` — o par de correlação que `Titulo` já carregava desde a origem; usado por outro módulo pela consulta pública, nunca por SQL direto em `financeiro_titulo` (`docs/contratos-internos.md` §7 regra 2) |

## 6.12 Plano de contas financeiro, 01–06 (2026-12-16)

O plano em que a pessoa lança é o do modelo de planilha do cliente ("Modelo de Plano de Contas" +
"Modelo DFC"), e ele **já é a estrutura do DFC**:

```text
01 Receitas operacionais     01.01 Faturamento · 01.02 Deduções · 01.03 Impostos
                                                    (=) Receita líquida
02 Custos                                           (=) Margem de contribuição financeira
03 Despesas operacionais     03.01 … 03.06          (=) Resultado financeiro operacional
04 Financeiro                04.01 Receita · 04.02 Despesas
05 Atividades de financiamentos   05.01 Créditos · 05.02 Débitos
06 Atividade de investimentos                       (=) Resultado financeiro líquido
```

- O código fica em `financeiro_categoria.codigo_plano` (migração v21). O Razão **não** foi
  renumerado: cada categoria aponta a conta contábil onde lança (`plano_financeiro/arvore.rs`).
  Financiamentos, investimentos e devoluções podem apontar conta patrimonial ou redutora.
- Empresa nova nasce com as 81 contas do modelo. Empresa antiga recebe por
  `financeiro.garantir_plano_padrao.v1`: as categorias dela ganham o código (nome ou conta
  contábil), as que faltam são criadas, nada é renomeado nem religado. O que não dá para
  classificar fica "sem grupo" até a pessoa mover (`financeiro.mover_categoria_no_plano.v1`).
- O DFC gerencial põe o dinheiro de um título **na linha da categoria dele**; sem categoria, no
  lugar da conta contábil (`lugar_da_conta`). Juros de empréstimo são 05.02, não 04.02.
- Na tela: Cadastros › Plano de contas › **Plano financeiro** (o contábil fica na aba do contador);
  os seletores de categoria mostram `03.01.01 · Aluguel`, na ordem do plano. A recorrência criada
  pelo diálogo de lançamento usa a conta contábil da categoria, sem perguntar.
- `tests/plano_financeiro.rs` lança os valores de exemplo da planilha e confere o DFC.

Diferenças deliberadas em relação às planilhas recebidas:

- `F104` (investimentos) soma a venda de bens em vez de subtrair, e `F108` (saldo final) está `#REF!`.
- `F27` (despesas operacionais) não soma o Marketing e `F11` (impostos) não soma o Simples
  Nacional. O sistema soma os dois.
- `F3` (faturamento) só puxa Venda de Mercadorias. O sistema soma as quatro receitas.
- O "IOF" do grupo 05 se chama "IOF sobre Empréstimos", para não haver duas categorias "IOF".
- O grupo 02 não tem subgrupo na planilha, mas as contas são `02.01.xx`: existe o 02.01 "Custos
  diretos". `03.04.006` virou `03.04.06`.

## 6.11 Relatórios do caixa e exportação (2026-11-06)

A "central de relatórios" do controle financeiro que serviu de base (§6.9), em Financeiro ›
**Relatórios** (`mod_financeiro::relatorios` + `tela_financeiro/relatorios.rs`), cada um com a busca por
pessoa, descrição ou categoria e **Exportar PDF / Exportar Excel**:

- **Contas a pagar / a receber por vencimento**: todo o em aberto nas seis faixas — vencidos, vence hoje,
  próximos 7 dias, 8 a 15, 16 a 30, depois de 30 — com a situação ("vencida há 12 dias", "em 5 dias") e
  os totais. **Todo** o em aberto, não só o de um período: no sistema de origem, "Contas a pagar" de
  novembro dizia "Vencidos: R$ 0,00" com 102 contas vencidas antes (o filtro de período escondia o
  atraso).
- **Recebimentos / Pagamentos por dia**: as baixas do período agrupadas por dia (por extenso), com o total
  do dia, o total do período, o maior dia e a média; baixa estornada não entra.
- **Fluxo de caixa previsto**: do saldo de hoje das contas do Disponível, cada conta a receber e a pagar em
  aberto pelo vencimento até 30, 60 ou 90 dias, com entrada, saída e o saldo acumulado; as vencidas e em
  aberto vêm primeiro, marcadas (dinheiro que o saldo de hoje ainda não viu), e no mesmo dia o que sai
  antes do que entra (o pior caso primeiro). O **menor saldo** do período aparece, em vermelho quando
  falta dinheiro. Sem filtro por conta bancária: a parcela em aberto não tem conta até ser baixada.

**Exportação** (`tela_financeiro/exportar.rs`): a mesma tabela da tela em **PDF** (cabeçalho e logo da
empresa, `cardeal_pdf::gerar_relatorio`) e em **Excel** de verdade (`.xlsx` do `cardeal_planilha`:
dinheiro como número, data como data, cabeçalho congelado — o "Exportar Excel" do sistema de origem
gravava um CSV), montada só no clique; a pessoa escolhe onde gravar e o arquivo abre.

## 6.10 Quadros de vencimento na Visão geral (2026-11-05)

O "resumo semanal / mês corrente / próximo mês / contas em atraso" de quem controla o caixa pelos
vencimentos (o mesmo pedido do §6.9), em `mod_financeiro::vencimentos`: para cada período — a semana
de **segunda a domingo**, o mês e o seguinte —, do que **vence** nele, o **previsto** (o valor das
parcelas), o **realizado** (o principal já baixado delas) e o **pendente** (o que falta), a receber e
a pagar, com o saldo; e o **atraso**: as parcelas em aberto vencidas antes de hoje, o saldo e a mais
antiga.

- Pelo vencimento, não pela data do pagamento: pagar adiantado conta no período do vencimento, e o
  que se pagou hoje de uma conta atrasada não conta "nesta semana" (o que entrou e saiu pela data
  está no "Saldo do mês" e no DFC). Previsto = realizado + pendente, a menos do desconto (a parcela
  quitada com desconto tem o realizado abaixo do previsto). Juros e multa não entram.
- Cancelada e renegociada saem (as parcelas novas da renegociação entram).
- Duas consultas, uma por espécie, cada uma com a permissão de vê-la (como o aging): quem só vê o a
  receber vê o quadro sem o a pagar e sem o saldo.
- Tela: os quatro cartões abaixo dos indicadores — numa linha só a partir de 1100 px, dois por linha
  num notebook, um por linha numa tela estreita; o de atraso ganha o realce negativo quando há algo.

## 6.9 DFC gerencial: mês a mês, por conta, e orçado × realizado (2026-11-05)

Pedido de quem usa o lunno, a partir de uma planilha-sistema que eles montaram para uso próprio
("Planejamento orçamentário" e a "Central de relatórios": DFC por categorias, DFC visão mensal com
%, orçado × realizado). O DFC direto (§6) responde "recebi de clientes, paguei a fornecedores"; o
dono quer "recebi de vendas, paguei aluguel" — **o caixa pela conta do plano**
(`mod_financeiro::dfc_gerencial`, domínio puro + `DfcGerencialDoAno`).

- **A baixa vai para a conta do título.** O recebimento é D Banco / C Clientes a receber; a parcela
  guarda o lançamento de competência dela (D Clientes a receber / C Receita de vendas). Cada baixa — e o
  estorno dela, por `razao_lancamento.estorna` — é ligada a esse lançamento e o dinheiro se reparte, na
  proporção e sem perder centavo, pelas contas do **outro lado** dele: a receita, a despesa da
  categoria (§6.1), o estoque e o imposto a recuperar da compra. Do outro lado só contam as contas de
  **natureza diferente** da passagem: na venda a prazo, o C Estoque do CMV (ativo, como clientes a
  receber) não é de onde o dinheiro veio. A receita entra **líquida** do desconto da venda (o outro lado
  é a receita bruta, na proporção) — o desconto já não passou pelo caixa.
- **O que não se liga fica na passagem, com um rótulo que diz o que é**: "Recebimentos de cartões" (a
  operadora pagou), "Cheques compensados", "Recebimentos de clientes / Pagamentos a fornecedores (sem
  conta de origem)" — o título importado sem lançamento, o renegociado (clientes a receber dos **dois**
  lados do título: não há como saber a origem sem descer à dívida antiga). O total desses dois últimos
  vem em `sem_origem` e a tela avisa.
- **A venda à vista com o CMV no mesmo lançamento** (D Caixa, C Receita, D CMV, C Estoque) tem o par
  CMV × estoque anulado: não mexe no caixa e apareceria como um custo e uma "compra" negativa.
- **Grupos**: receitas operacionais, deduções e impostos sobre as vendas, custos e compras ("Compras:
  Mercadorias para revenda"), despesas operacionais, resultado financeiro, atividades de investimento e
  de financiamento, outros. As contas do resultado seguem o recorte da DRE (`dre::grupo_gerencial`; a
  taxa de cartão fica nas despesas operacionais, como na DRE); as patrimoniais, o grupo de fluxo, o
  papel e o imobilizado pelo código (1.4). A agrupadora intermediária do plano (5.50 "Despesas
  administrativas" › 5.50.01 "Aluguel") vira um subtotal. Geração de caixa operacional = receitas +
  deduções + custos + despesas.
- **O orçado** (§6.7) entra no sinal do caixa: a conta se orça "no sentido em que se comporta" e isso
  entra (receita) ou sai (dedução, custo, despesa); para as patrimoniais (ainda não orçáveis pela tela),
  ativo sai, passivo e capital entram, retirada sai.
- **Tela** (Resultado › DFC): "Mês a mês, por conta" — os 12 meses lado a lado com o total, o caixa
  no início e no fim de cada mês, **Realizado** ou **Orçado** (o caixa previsto pelo orçamento: o de 1º
  de janeiro mais o que o orçamento prevê) e **em reais** ou **em % das receitas** do mês (a análise
  vertical); "Orçado × realizado" — de janeiro até o mês escolhido, orçado, realizado, diferença
  (positiva é sempre melhor para o caixa) e quanto do orçado se realizou. A `Grade` ganhou
  `.rolagem_horizontal()` para as 14 colunas caberem num notebook.

**O a vencer, os subtotais do dono e o orçado × realizado mês a mês (2026-11-06).** Com os prints da
central de relatórios do sistema de origem ("DFC: status Pagos/Pendentes/Todos", "DFC Visão Mensal",
"Orçado vs. Realizado" com Orç/Real de cada mês):
- **A vencer** (`LinhaGerencial::a_vencer`): as parcelas em aberto entram como movimentos esperados na
  data do vencimento — o vencido e ainda em aberto, **no mês de hoje** (é dinheiro que se espera agora,
  não num mês que já passou) — com a contrapartida em clientes a receber ou fornecedores e, nas origens,
  as partidas do lançamento de competência da parcela: o dinheiro vai para a conta do título pela mesma
  regra da baixa. A tabela de 12 meses mostra **Realizado**, **A vencer**, **Realizado + a vencer** (o
  caixa do ano se tudo for recebido e pago no vencimento) ou **Orçado**.
- **Subtotais na ordem que o dono lê**: (=) Receita líquida (receitas + deduções), (=) Margem de
  contribuição (− custos e compras), (=) Resultado operacional (− despesas), depois o resultado
  financeiro, investimento, financiamento e outros, e **(=) Resultado líquido do caixa** (a variação) —
  os mesmos nomes do sistema de origem, com o caixa no início e no fim de cada mês (que lá não havia).
- **Orçado × realizado** acumulado até o mês **ou mês a mês** (Orç e Real de cada mês lado a lado, total
  orçado, total realizado e diferença — positiva é sempre melhor para o caixa; lá a mesma linha saía
  vermelha numa visão e verde na outra).
- As duas visões **exportam** em PDF e `.xlsx` (§6.11).

Lição do outro sistema: lá o plano de contas **é** o fluxo de caixa (01 Receitas operacionais … 06
Atividades de investimento), e "Zerar transferências"/"Zerar contas e lançamentos" apagam o histórico
de vez. Aqui o plano é contábil (partidas dobradas, DRE e balancete fecham) e o DFC gerencial é uma
**leitura** dele — e não há "zerar": lançamento se estorna, com autoria (doc 05 §2); para recomeçar do
zero, uma base nova.

## 6.8 Portal do Contador (2026-10-31, onda 8)

O que liga a empresa ao escritório de contabilidade, além do pacote do mês (`contador.rs`, migração
v15). Financeiro › **Contador**:

- **DE/PARA do plano** (`financeiro.de_para_do_contador.v1` / `financeiro.definir_de_para.v1`): o
  código de cada conta analítica no sistema do contador. Quem preenche é o próprio contador — o papel
  de fábrica Contador (somente leitura e exportação) ganhou `financeiro.contador.*`.
- **Lançamentos para o sistema do contador**: o pacote do mês leva `Lançamentos AAAA-MM.csv` — o
  diário partida a partida (`data;lancamento;conta;dc;valor;historico`, `;`, CRLF, valor sem
  separador de milhar, D/C pelo sinal, histórico sem `;` nem quebra de linha), em **ISO-8859-1**
  como os sistemas contábeis importam (`contador::em_latin1`: travessão e aspas tipográficas viram
  os simples; o resto que não cabe, `?`). Cada conta sai com o código do contador; a que não tem,
  com o do Cardeal — e, quando o DE/PARA já está em uso (ao menos um código), as que faltam viram
  uma pendência no fim do PDF. Sem nenhum código, o CSV vai com os do Cardeal e não é pendência:
  o contador ainda não começou a usar. Quem gera o pacote sem `financeiro.contador.ver` também
  leva os códigos do Cardeal.
- **Apontamentos** (`financeiro.apontamentos.v1`, `…registrar_apontamento.v1`,
  `…responder_apontamento.v1`, `…resolver_apontamento.v1`): o contador pede, a empresa responde
  (`financeiro.apontamento.responder`, que o papel Contador **não** tem), o contador resolve ou
  reabre (o respondido continua pendente até ele conferir). A Visão geral avisa os que esperam a
  empresa, com "Responder" levando à aba. Texto e resposta com ao menos 5 caracteres; o resolvido
  não aceita resposta.
- **Código do contador**: até 40 caracteres, sem `;` (quebraria o CSV); vazio apaga. `DefinirDePara`
  é auditado (Médio).

## 6.7 Orçamento por conta (2026-10-26, item 13 do doc 21)

O orçado de cada conta do resultado, mês a mês (`orcamento.rs`, migração v14
`financeiro_orcamento`, valor positivo no sentido em que a conta se comporta):
- `DefinirOrcamentoDaConta` (`financeiro.definir_orcamento_da_conta.v1`) grava os 12 meses de uma
  conta (só conta de receita ou despesa analítica);
- `CopiarOrcamentoDoAno` (`financeiro.copiar_orcamento_do_ano.v1`) copia de um ano para outro com
  reajuste, **só nas contas ainda sem orçamento** no destino (não apaga o que foi feito);
- a `DreComparativa` ganha `orcado` (a DRE do orçamento do mês, montada com a mesma regra de sinais):
  a tela mostra "Orçado" e "Real × orçado", e a conta orçada sem movimento aparece zerada;
- Resultado › **Orçamento**: as contas com o orçado no ano, o orçado e o realizado até o mês e o
  desvio; clicar abre os 12 meses (com "o mesmo valor em todo mês"); "Copiar de {ano − 1}" com o
  reajuste. Permissão nova `financeiro.orcamento.editar` (Médio).

Lição do `gestao-raiz` (`financial_budgets`): lá a variação é `realizado ÷ orçado − 1` em toda linha —
a despesa que estoura o orçado aparece **positiva**, como se fosse bom. Aqui o desvio segue o sinal
do resultado: positivo é sempre melhor.

**Planilha do ano e contas de caixa (2026-11-05, com o DFC gerencial do §6.9).** O "planejamento
orçamentário" de quem orça numa planilha:
- Resultado › Orçamento › **Planilha do ano**: todas as contas que se orçam × os 12 meses numa grade só
  (célula editável `CampoTexto::numerico().compacto()`, a grade com `.rolagem_horizontal()`), o
  subtotal de cada bloco e o total de cada conta recalculados enquanto se digita, e **Salvar
  orçamento**, que manda só as contas que mudaram em `DefinirOrcamentoDoAno`
  (`financeiro.definir_orcamento_do_ano.v1`, `financeiro.orcamento.editar`, Médio): **tudo ou nada**
  — uma conta que não se orça, repetida, ou um negativo onde não cabe recusa o lote inteiro (até 500
  contas). "Descartar alterações" volta ao gravado; "Ver o caixa orçado, mês a mês" abre o DFC › Mês a
  mês › Orçado. A lista "Por conta" continua (com o editor de uma conta e a cópia do ano anterior).
- **Contas que se orçam pelo caixa** (`de_caixa`): o que o planejamento do dono prevê e a DRE não mostra
  — estoques ("Compras"), imobilizado (menos depreciação e amortização) e aplicações
  ("Investimentos"), empréstimos, capital e retiradas ("Financiamentos"); analíticas e ativas
  (`dfc_gerencial::contas_orcaveis_pelo_caixa`). O orçado é "no sentido em que a conta se comporta"
  (a compra feita, o empréstimo tomado, a retirada) e **pode ser negativo** — a parcela paga do
  empréstimo: migração **v16** refaz `financeiro_orcamento` com `CHECK (valor <> 0)` (era `> 0`). O
  realizado delas é o que entrou ou saiu do caixa (`dfc_gerencial::caixa_por_conta`), não a
  competência; ficam fora do "resultado orçado" e da DRE orçada (a `DreComparativa` passou a filtrar
  as contas do resultado antes de montar a DRE do orçado). Receita e despesa continuam só positivas.

## 6.6 Resumo do Simples Nacional (2026-10-26, item 13 do doc 21)

Resultado ganha a visão **Simples Nacional** (com `estoque.preco.simples.ver`; a consulta é de
`mod-estoque`, dono do regime e das tabelas do Simples — ADR-0018): o faturamento do mês e dos 12
meses anteriores, a alíquota efetiva, o DAS estimado, a faixa (e onde começa a próxima), os 12
meses um a um e os avisos de limite. O RBT12 é o da lei — os 12 meses **anteriores** ao mês, pela
competência —, com a anualização do primeiro ano e a receita de antes do Cardeal, que a seção "Mês
de abertura e faturamento de antes do Cardeal" deixa informar (`estoque.tributario.editar`). O
preço sugerido usa o mesmo RBT12. É estimativa: não separa as vendas com ST ou monofásico (que
pagam menos no Anexo I); a guia é do contador. O MEI vê o faturamento do ano contra o limite.

## 6.5 Régua de cobrança (2026-10-14)

`mod_financeiro::regua`: as etapas da empresa (dias contados do vencimento — negativo = lembrete antes, 0 = no
dia, positivo = atraso — com nome e modelo de mensagem com `{nome}`, `{valor}`, `{vencimento}`, `{dias}` e
`{empresa}`); sem configuração, vale a padrão (−3, 0, 1, 7, 15, 30). `FilaDeCobranca`
(`financeiro.fila_de_cobranca.v1`, `financeiro.receber.ver`) monta a fila de hoje a partir das parcelas a
receber em aberto **com cliente**: para cada parcela, a etapa mais recente que já chegou e que ainda não foi
registrada (nem uma posterior) — quem começa a usar com atraso grande cai direto na etapa atual; um item por
cliente, na etapa mais grave entre as parcelas dele e com o total, os mais atrasados primeiro.
`RegistrarCobranca` (`financeiro.cobranca.enviar`, nova) marca cada parcela do item como enviada ou pulada
naquela etapa (migração v12, `financeiro_cobranca_registro`, chave parcela+etapa); `DefinirReguaDeCobranca`
(`financeiro.cobranca.configurar`, nova) troca a régua inteira (até 12 etapas, dias de −30 a 365, sem dia
repetido). Na tela: "Cobranças de hoje" no topo de Cobrança › Quem me deve (mensagem já escrita, WhatsApp a um
clique que registra o envio, "Pular", editor da régua) e o aviso na Visão geral. O disparo **automático** (sem
clique) espera uma API de WhatsApp — a fila já é o que ela vai consumir.

## 6.4 Pacote do contador (2026-10-14)

Na aba Resultado e caixa, **"Pacote do contador…"** grava, para o mês escolhido, uma pasta `Contador AAAA-MM`
com dois arquivos e a abre: `Relatórios AAAA-MM.pdf` (DRE comparativa, DFC direto e indireto e balancete, com o
cabeçalho da empresa — `cardeal_pdf::gerar_relatorio`, relatório tabular genérico) e `Contabilidade AAAA-MM.xlsx`
(as mesmas tabelas com números de verdade e o **diário** completo, uma linha por partida com débito e crédito
separados). O `.xlsx` vem do crate novo `cardeal-planilha`: Office Open XML escrito à mão (ZIP armazenado +
XML), sem dependência externa — dinheiro como número `#.##0,00`, datas como data, negrito, larguras e cabeçalho
congelado; conferido no Excel (amostra) e pelo leitor de pacotes Open XML do .NET (o pacote real). "Envio" é
manual: o usuário anexa a pasta no e-mail/WhatsApp — SMTP fica para depois; o Portal do Contador (§6.8)
acrescenta o CSV dos lançamentos com o DE/PARA.

**Com as notas do mês (2026-10-20, item 11 do doc 21).** O pacote ganha um terceiro arquivo,
`XMLs AAAA-MM.zip`, comprimido (`cardeal_planilha::zip::empacotar_comprimido`; o deflate é do
`miniz_oxide`, que já vinha no grafo pelo `png`):
- as notas emitidas em `Saidas/<modelo>/<situação>/`: autorizadas; canceladas com a nota e o evento;
  inutilizadas com o evento; denegadas;
- as notas de entrada em `Entradas/`, com o XML como veio do fornecedor.

O PDF ganha duas seções:
- **Notas fiscais do mês**: quantidade e valor por modelo e situação, as notas de entrada e os XMLs no
  pacote; as de homologação ficam de fora, contadas;
- **Pendências do mês**, quando há, cada uma com o que fazer: a nota sem desfecho, o XML que falta e
  por quê, a nota de entrada importada antes de o XML ser guardado.

A planilha ganha as abas **Notas emitidas** e **Notas de entrada**, nota a nota, com chave, protocolos
e a situação do XML. Cada parte só entra com a permissão de vê-la (`fiscal.ver`, `compras.entrada.ver`);
sem ela, o PDF diz por que ficou de fora e o resto do pacote sai.

Antes de montar o mês, o pacote põe na busca o que dá para recuperar na SEFAZ (2026-10-26:
`fiscal.buscar_xmls_que_faltam.v1`, com `fiscal.emitir`) — o XML do cancelamento que não veio e o da
nota confirmada pela consulta com a nota assinada guardada — e dispara a fila fiscal. O aviso diz quantos
estão sendo buscados; gerado de novo depois da transmissão, o pacote já os leva.

Fica de fora, por decisão (doc 21, §5, item 11):
- o **DANFE** de cada nota: o documento fiscal é o XML, e o sistema do contador importa XML, não PDF;
- o **SPED EFD**: a empresa do Simples em geral é dispensada da EFD ICMS/IPI, e o contador a gera dos
  XMLs no sistema dele.

## 6.3 Lançamento pré-preenchido pelo último da pessoa (2026-10-14)

`UltimoLancamentoAReceber`/`UltimoLancamentoAPagar` (`financeiro.ultimo_lancamento_a_receber.v1`/
`…_a_pagar.v1`, com a permissão de ver a espécie) devolvem o último título **lançado à mão** (origem
`avulso` ou recorrência; não cancelado) da pessoa: data, valor, descrição, categoria e parcelas. Título que
veio de nota de compra, pedido ou OS não serve de modelo. No diálogo de lançamento, ao escolher o cliente ou
fornecedor, o que estiver **em branco** (descrição, categoria, valor) vem do último, com o aviso "Preenchido
com o último lançamento desta pessoa, de dd/mm/aaaa: …. Confira antes de lançar." — o que o usuário já
digitou nunca é sobrescrito.

## 6.2 Conciliação bancária (2026-10-09)

`ImportarExtrato` lê **OFX** (SGML 1.x e XML 2.x) ou **CSV** (`data;descrição;valor[;documento]`, com ou
sem cabeçalho; ISO-8859-1 aceito) e grava cada linha com a identidade que o banco lhe deu (`fitid`,
única por conta — reimportar um período que se sobrepõe não duplica). Cada linha termina em exatamente
um destino, **sempre confirmado pelo usuário** (`financeiro.conciliacao.confirmar`):
**conciliada** (`ConciliarItem`: com uma baixa que já existe, ou com uma parcela em aberto — e aí a baixa é
dada na data do banco, pela conta do extrato), **lançada** (`LancarItemDoExtrato`: tarifa, rendimento, o
que ninguém lançou — vira um título já quitado na conta do extrato, com categoria) ou **ignorada**
(`IgnorarItemDoExtrato`, reversível). Linha conciliada não se ignora nem se concilia de novo.
Não faz: Open Banking, CNAB, conciliação parcial (valor diferente do saldo).

**Casar com qualquer movimento da conta (2026-10-14).** Além de parcela e baixa, a linha do extrato casa com
`AlvoDaConciliacao::Movimento`: um lançamento **realizado** nesta conta que não é baixa — depósito do caixa no
banco (sangria), transferência entre contas, compensação de cheque — e que nenhuma linha conciliou
(migração v10: `financeiro_item_extrato.lancamento`). Antes, o depósito do caixa aparecia no extrato sem ter
com o que casar: "Lançar" contaria em dobro e "Ignorar" deixaria a conferência com diferença falsa. Um
lançamento estornado que o banco nunca viu some junto com o estorno; se o original já foi conciliado, o
estorno vira candidato (o banco também mostra a volta). Mesma pontuação da baixa (80 + data; nunca a mais de
7 dias). A conferência conta esses movimentos em "só no sistema".

**Conferência do saldo e alerta de pendências (2026-10-14).** O OFX passa a trazer o saldo que o banco
informa (`LEDGERBAL`: `BALAMT` na data `DTASOF`), gravado em `financeiro_saldo_banco` (migração v9);
para CSV (que não traz saldo) ou para conferir pelo aplicativo do banco, `InformarSaldoDoBanco`
(`financeiro.informar_saldo_do_banco.v1`, permissão de importar; data não pode ser futura; o mais recente
para a mesma data vale). `ConferenciaDasContas` (`financeiro.conferencia_das_contas.v1`) põe, para cada
conta do Disponível que não é o caixa, o último saldo do banco contra o saldo do Razão na mesma data
(lançamentos realizados com liquidação até o fim do dia) e **explica a diferença**: linhas do extrato até a
data ainda pendentes ou ignoradas (estão no banco, não no sistema) e baixas nesta conta que nenhuma linha
conciliou, dentro do período coberto pelos extratos (estão no sistema; antes do primeiro extrato o saldo
dos dois já as conta). O resto é a diferença **sem explicação** (saldo inicial não lançado, lançamento na
conta errada, linha que falta); sem ela e sem nada esperando, a conta está **fechada**. Alertas
(`ConferenciaDaConta::alertas`, tolerância de 7 dias na tela): linha pendente mais antiga que a
tolerância, extrato sem importar há mais que a tolerância e diferença sem explicação. Na tela: painel
"Saldo do banco × sistema" na aba Conciliação (com "Informar saldo…") e o quadro "Conciliação bancária"
na Visão geral, com o atalho para a aba.

**A categoria aprendida (2026-12-02).** Ao "Lançar" uma linha sem correspondência, a categoria
vem preenchida com a usada da última vez numa linha conciliada de **mesma descrição do banco**
(`chave_da_descricao`: minúsculas, só letras — datas, números e pontuação não contam) e mesmo
sentido (`CategoriaSugeridaDoExtrato`). A tarifa do pacote vira "Despesas bancárias" sozinha do
segundo mês em diante; quem lança confirma.

## 6.1 Plano de contas: modelos, contas novas e categoria → conta (2026-10-09)

O **plano padrão** (≈ 50 contas, `cardeal_ledger::plano_padrao`) continua sendo semeado em toda
empresa. **Desde 2026-12-02 a empresa nasce também com a gestão financeira** (o modelo abaixo,
com uma categoria por conta, já ligada): `Modulo::semeadura_da_empresa` do financeiro chama
`semear_plano_gerencial` na transação que cria a empresa, e a empresa antiga sem nenhuma
categoria recebe o mesmo na primeira abertura do Financeiro (quem tem `financeiro.plano.editar`).
Quem não entende de plano de contas lança em "Aluguel", "Energia elétrica"… sem montar nada.
Em cima dele:

- **Modelos por segmento** (`AplicarModeloDePlano`, `financeiro.plano.editar`): Comércio, Prestação de
  serviços e Assistência técnica/oficina acrescentam contas (aluguel, energia, água, internet,
  pró-labore, salários, contador, marketing, sistemas, manutenção, transporte, tarifas, seguros,
  impostos e taxas — mais as próprias do segmento: fretes e comissões; serviços recorrentes e
  subcontratação; serviços de bancada, peças e garantia). Idempotente, só cria o que falta, nunca altera
  conta existente; despesas a partir de `5.20`, receitas de modelo (com papel de vendas ou serviços,
  para a DRE agrupar certo) a partir de `4.20`. Pode-se aplicar mais de um. **Gestão financeira
  completa** (2026-11-06) é a árvore de quem controla o caixa por categoria, como no controle que o
  pessoal do lunno usa: agrupadoras de `5.50` a `5.58` (impostos sobre o faturamento — com papel de
  dedução, para a DRE e o DFC tirarem da receita —, custos, despesas de estrutura, serviços
  profissionais, outras administrativas, veículos, marketing, pessoal e financeiras; mais as receitas
  financeiras em `4.30`), cada uma com as suas contas, e
  **uma categoria por conta, com o mesmo nome**, já ligada; as receitas que o plano base já tem com
  outro nome (vendas, serviços, outras) ganham a categoria pelo papel da conta. É o modelo que a tela
  sugere primeiro.
- **Contas novas** (`CriarContaDoPlano`): filha de uma agrupadora, agrupadora ou que recebe lançamento,
  até **5 níveis**; o código é o próximo livre do pai.
- **Categoria → conta** (`VincularCategoriaAConta`, migração financeiro v7): a categoria pode apontar
  uma conta analítica (despesa para as de pagar, receita para as de receber). Um título lançado com a
  categoria vinculada **posta nessa conta** em vez da genérica do papel — e a DRE passa a mostrar "Aluguel",
  "Energia"… em linhas próprias. Aplicar um modelo e criar as categorias sugeridas ligam por **nome**
  (sem diferenciar maiúsculas). Sem vínculo, tudo como antes.
- Resolução de conta por papel passa a ser determinística (`ORDER BY LENGTH(codigo), codigo`), para
  contas de modelo com o mesmo papel nunca "roubarem" os lançamentos da conta base.
- **Fora desta fatia:** importar plano de planilha, DE/PARA com o plano contábil do escritório e
  edição/inativação de conta existente.
- **A aba em dois modos (2026-12-02).** **Categorias** é o padrão: só entradas e saídas, pelos
  nomes do dia a dia, sem código nem "agrupadora" — clicar num grupo cria uma categoria dentro dele
  (`CriarCategoriaNoGrupo`: a conta nova e a categoria ligada, numa transação; nome repetido é
  recusado), clicar numa categoria renomeia (`RenomearCategoria`) ou desativa
  (`DesativarCategoria`, recusada se uma recorrência ativa a usa). Renomear e desativar só levam a
  conta junto quando ela foi criada pelo financeiro e é só daquela categoria; as contas do plano
  base ficam como estão. **Plano completo (contador)** é a árvore e os modelos de antes.

## 7. Receituário contábil

| Evento de negócio | Débito | Crédito | Estado |
|---|---|---|---|
| Abertura de caixa com suprimento inicial | Caixa (1.1.01) | Bancos/Cofre (1.1.01/1.1.02) | Realizado |
| Sangria de caixa | Bancos/Cofre | Caixa | Realizado |
| Suprimento de caixa | Caixa | Bancos/Cofre | Realizado |
| Fechamento de caixa com sobra | Caixa | Sobra de caixa (4.6 Outras receitas) | Realizado |
| Fechamento de caixa com quebra | Quebra de caixa (5.x) | Caixa | Realizado |
| Lançamento de título a receber avulso | Clientes a receber (1.2.01) | Receita/conta indicada | Confirmado |
| Lançamento de título a pagar avulso | Despesa/conta indicada | Fornecedores (2.1.01) | Confirmado |
| Conta a receber importada na implantação (saldo de abertura) | Clientes a receber (1.2.01), com o cliente | Lucros acumulados (3.2) | Confirmado |
| Conta a pagar importada na implantação (saldo de abertura) | Lucros acumulados (3.2) | Fornecedores (2.1.01), com o fornecedor | Confirmado |
| Recebimento de parcela, em dia | Caixa/Bancos | Clientes a receber | Realizado |
| Recebimento de parcela, com juros/multa | Caixa/Bancos | Clientes a receber + Receita financeira (4.6) | Realizado |
| Recebimento de parcela, com desconto de antecipação | Caixa/Bancos + Descontos concedidos (4.4) | Clientes a receber | Realizado |
| Pagamento de parcela, em dia | Fornecedores | Bancos | Realizado |
| Pagamento de parcela, com juros/multa | Fornecedores + Despesas financeiras (5.9) | Bancos | Realizado |
| Estorno de baixa | Clientes a receber/Fornecedores | Caixa/Bancos (invertido) | Realizado (estorno) |
| Renegociação de título | Estorna Confirmado original | Novo `Titulo` Confirmado | Confirmado |
| Recorrência vira título real (janela de antecedência atingida) | Clientes a receber/Fornecedores (papel) | Conta de resultado da própria `Recorrencia.conta_contrapartida` | Confirmado |
| Compensação de cheque recebido | Bancos | Cheques a receber (1.2.03) | Realizado |
| Depósito de cheque (aguardando compensação) | Cheques a receber | Clientes a receber | Realizado |
| Devolução de cheque | Clientes a receber | Cheques a receber (estorno) | Realizado (estorno) |
| Taxa de boleto/Pix cobrada pelo banco | Taxas de cartão e meios de pagamento (5.7) | Bancos | Realizado |
| Conciliação: item do extrato sem lançamento correspondente (tarifa bancária) | Despesas financeiras (5.9) | Bancos | Realizado |
| Conciliação: item do extrato sem lançamento correspondente (rendimento) | Bancos | Receita financeira (4.6) | Realizado |

Toda linha acima já existe, em essência, na tabela do [doc 05 §5](../05-nucleo-financeiro.md#5-o-receituário-como-cada-módulo-posta); esta seção detalha as variações (juros, desconto, quebra, cheque)
que o módulo financeiro precisa cobrir em `testes/receituario.rs`.

## 8. Eventos

**Publicados**

- `financeiro.caixa_aberto.v1` — `{ sessao, caixa, operador, valor_abertura }`
- `financeiro.caixa_fechado.v1` — `{ sessao, valor_esperado, valor_contado, quebra }`
- `financeiro.sangria_registrada.v1` — `{ sessao, valor, motivo }`
- `financeiro.titulo_lancado.v1` — `{ titulo, especie, contraparte, valor_original }`
- `financeiro.parcela_baixada.v1` — `{ parcela, valor_recebido, quitada }`
- `financeiro.baixa_estornada.v1` — `{ baixa, motivo }`
- `financeiro.extrato_conciliado.v1` — `{ item_extrato, lancamento }`
- `financeiro.cheque_devolvido.v1` — `{ titulo, motivo }`
- `financeiro.recorrencia_materializada.v1` — `{ recorrencia, titulo }`

**Assinados**

- `vendas.pedido_faturado.v1` → gera `Titulo` a receber automaticamente.
- `pdv.venda_finalizada.v1` → registra `MovimentoCaixa` de venda na sessão ativa.
- `compras.nota_confirmada.v1` → gera `Titulo` a pagar.
- `os.ordem_faturada.v1`, `alugueis.fatura_gerada.v1`, `hotelaria.folio_fechado.v1` → geram `Titulo`
  a receber pela mesma via — o financeiro não conhece esses módulos, apenas o evento.

## 9. Permissões

| Chave | Descrição | Risco |
|---|---|---|
| `financeiro.pulso.ver` | Ver o Pulso | Baixo |
| `financeiro.caixa.cadastrar` | Cadastrar caixa físico | Baixo |
| `financeiro.caixa.abrir` | Abrir sessão de caixa | Baixo |
| `financeiro.caixa.fechar` | Fechar sessão de caixa | Médio |
| `financeiro.caixa.sangria` | Registrar sangria | Médio |
| `financeiro.caixa.suprimento` | Registrar suprimento | Baixo |
| `financeiro.caixa.ver` | Ver sessões e movimentos de caixa | Baixo |
| `financeiro.receber.ver` | Consultar contas a receber | Baixo |
| `financeiro.receber.criar` | Lançar título a receber | Baixo |
| `financeiro.receber.baixar` | Dar baixa em recebimento | Médio |
| `financeiro.receber.estornar` | Estornar baixa de recebimento | Alto |
| `financeiro.receber.renegociar` | Renegociar título a receber | Alto |
| `financeiro.titulo.cancelar` | Cancelar título lançado errado | Alto |
| `financeiro.titulo.editar` | Alterar o vencimento de uma parcela em aberto | Médio |
| `financeiro.pagar.ver` | Consultar contas a pagar | Baixo |
| `financeiro.pagar.criar` | Lançar título a pagar | Baixo |
| `financeiro.pagar.baixar` | Dar baixa em pagamento | Médio |
| `financeiro.pagar.autorizar` | Definir o limite de aprovação e aprovar/rejeitar conta a pagar acima dele (`aprovacao.rs`); quem tem paga direto, aprovando junto. De fábrica: Administrador e Gerente (o papel Financeiro não) | Alto |
| `financeiro.banco.ver` | Consultar contas bancárias e extratos | Baixo |
| `financeiro.banco.criar` | Cadastrar conta bancária | Médio |
| `financeiro.banco.editar` | Definir o saldo inicial e desativar conta do caixa/banco | Médio |
| `financeiro.banco.transferir` | Transferir entre contas e cancelar a transferência | Médio |
| `financeiro.conciliacao.ver` | Ver a conciliação bancária | Baixo |
| `financeiro.conciliacao.importar` | Importar extrato bancário | Baixo |
| `financeiro.conciliacao.confirmar` | Confirmar casamento de item do extrato | Médio |
| `financeiro.projecao.ver` | Ver a projeção de fluxo de caixa | Baixo |
| `financeiro.centro_custo.criar` | Cadastrar centro de custo | Baixo |
| `financeiro.centro_custo.ver` | Ver relatórios por centro de custo | Baixo |
| `financeiro.cobranca.gerar` | Gerar boleto/Pix de cobrança | Baixo |
| `financeiro.cheque.ver` | Ver a carteira de cheques | Baixo |
| `financeiro.cheque.registrar` | Registrar cheque recebido | Baixo |
| `financeiro.cheque.compensar` | Compensar cheque | Médio |
| `financeiro.cheque.devolver` | Registrar devolução de cheque | Alto |
| `financeiro.dre.ver` | Ver DRE gerencial | Médio |
| `financeiro.recorrencia.criar` | Criar/editar recorrência | Médio |
| `financeiro.categoria.ver` | Ver categorias e totais por categoria | Baixo |
| `financeiro.categoria.criar` | Criar categoria | Baixo |

As consultas de leitura (`financeiro.conciliacao.ver`, `financeiro.projecao.ver`,
`financeiro.cheque.ver`) foram acrescentadas junto do manifesto (`mod-financeiro`): a §6
já as pressupunha e toda entrada de menu precisa de uma permissão declarada. No manifesto,
`financeiro.recorrencia.criar` exige o submódulo `projecao` — é onde a recorrência é
editada e projetada. `financeiro.categoria.*` não exige submódulo — categoria é um cadastro
leve e transversal, usado tanto por títulos avulsos quanto por recorrências.

## 10. Telas

**As abas (2026-12-02).** Seis grupos no primeiro nível, cada um com as suas subabas — eram 13 abas
soltas: **Visão geral**; **A receber** (contas a receber, cobrança); **A pagar**; **Caixa e bancos**
(movimento, contas bancárias, conciliação, cheques); **Resultados** (DRE e caixa, por categoria,
relatórios, grupo de empresas); **Plano e contador** (plano de contas, contador). O `Aba` interno
continua o mesmo: quem leva a uma tela (o aviso da conciliação na Visão geral, por exemplo) segue
funcionando.

### O Pulso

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

Interações: `Ctrl+1` abre o Pulso de qualquer tela; `F5` recarrega os dados; clique num dia do Rio
do Caixa abre gaveta lateral com os lançamentos daquele dia agrupados por conta; `Shift+arrastar`
sobrepõe o mesmo período do ano anterior; a roda do mouse dá zoom dia→semana→mês→trimestre, sempre
recalculando a consulta ao razão (nunca reamostrando o desenho). Ver detalhes em
[doc 12 §6](../12-ui-ux.md#6-o-pulso--o-financeiro-como-tela-inicial).

### Contas a Receber

```
┌───────────────────────────────────────────────────────────────────────────────────────┐
│  Contas a Receber                                          [Ctrl+N Novo título]  F3 🔍 │
├───────────────────────────────────────────────────────────────────────────────────────┤
│  Filtro: [Em aberto ▾]  Vencimento: [Este mês ▾]  Cliente: [________]  Centro: [___▾]  │
├──────────┬───────────────────────────┬────────────┬────────────┬─────────┬────────────┤
│ Venc.    │ Cliente                   │  Original  │  Em aberto │ Atraso  │ Estado      │
├──────────┼───────────────────────────┼────────────┼────────────┼─────────┼────────────┤
│ 01/set   │ Mercado Bom Preço          │  1.200,00  │    400,00  │  0 dias │ Parcial     │
│ 03/set   │ Supermercado Sul           │  2.050,00  │  2.050,00  │  0 dias │ Aberta      │
│ 28/ago 🔴│ Padaria Cantinho           │    340,00  │    340,00  │  4 dias │ Aberta      │
│          │  juros calculados: R$ 2,04 (0,05%/dia)                                     │
├──────────┴───────────────────────────┴────────────┴────────────┴─────────┴────────────┤
│  Selecionados: 1     Total em aberto: R$ 2.790,00                    [F2 Baixar]      │
└───────────────────────────────────────────────────────────────────────────────────────┘
```

`F2` sobre uma parcela abre a gaveta de baixa (valor sugerido = saldo + juros calculados na hora,
forma de recebimento, data). `Ctrl+N` abre o assistente de novo título. Colunas de juros e centro de
custo só aparecem se os submódulos correspondentes estão ligados.

### Contas a Pagar

```
┌───────────────────────────────────────────────────────────────────────────────────────┐
│  Contas a Pagar                                             [Ctrl+N Novo título] F3 🔍 │
├───────────────────────────────────────────────────────────────────────────────────────┤
│  Venc.    Fornecedor              Original    Em aberto   Forma      Centro    Estado  │
│  05/set   Distribuidora Alfa       3.400,00    3.400,00   Boleto     Loja      Aberta  │
│  05/set 🟠Energia Elétrica CEMIG     680,00      680,00   Débito automático  Aberta    │
│  10/set   Aluguel da loja          2.200,00    2.200,00   Boleto     —  (recorrência)  │
├───────────────────────────────────────────────────────────────────────────────────────┤
│  A pagar hoje: R$ 4.080,00   A pagar 7 dias: R$ 6.280,00       [F2 Pagar selecionados] │
└───────────────────────────────────────────────────────────────────────────────────────┘
```

### Fluxo de Caixa (visão tabular, complemento do Rio do Caixa)

```
┌───────────────────────────────────────────────────────────────────────────────────────┐
│  Fluxo de Caixa · próximos 30 dias                          [Diário ▾] [Exportar CSV] │
├───────────┬────────────┬────────────┬────────────┬────────────┬────────────┬──────────┤
│ Dia       │ Realizado  │ Comprometido│ Previsto   │ Entradas   │ Saídas     │ Saldo    │
├───────────┼────────────┼────────────┼────────────┼────────────┼────────────┼──────────┤
│ 01/set    │  48.230,15 │          — │          — │          — │          — │ 48.230,15│
│ 05/set    │          — │  -4.080,00 │          — │      0,00  │  4.080,00  │ 44.150,15│
│ 10/set    │          — │  -2.200,00 │  +3.100,00 │  3.100,00  │  2.200,00  │ 45.050,15│
│ 14/out ⚠  │          — │          — │  -6.120,00 │          — │  6.120,00  │ -1.070,00│
└───────────┴────────────┴────────────┴────────────┴────────────┴────────────┴──────────┘
```

### Conciliação Bancária

```
┌───────────────────────────────────────────────────────────────────────────────────────┐
│  Conciliação · Banco do Brasil — Ag 1234 CC 56789-0        [Importar extrato Ctrl+I]  │
├───────────────────────────────────────────────────────────────────────────────────────┤
│  118 itens · 102 conciliados · 12 sugeridos · 4 pendentes            [Conciliar tudo] │
├──────────┬──────────────────────────────┬────────────┬────────────────────┬──────────┤
│ Data     │ Descrição (banco)              │   Valor   │ Sugestão do sistema │ Ação    │
├──────────┼──────────────────────────────┼────────────┼────────────────────┼──────────┤
│ 03/set   │ PIX RECEBIDO JOAO SILVA        │  +340,00  │ Parcela #4021 (98%) │ [✓][✗]  │
│ 03/set   │ TARIFA PACOTE SERVICOS         │   -29,90  │ sem correspondência │ [Ignorar]│
│ 04/set   │ TED FORNECEDOR ALFA LTDA       │ -3.400,00 │ Título #889 (91%)   │ [✓][✗]  │
└──────────┴──────────────────────────────┴────────────┴────────────────────┴──────────┘
```

O casamento automático (comando `ImportarExtrato`) pontua por `valor + data ± 2 dias + documento`;
score acima de 90% vira `Sugerido` para revisão em um clique; abaixo disso, `Pendente` para busca manual.

### Fechamento de Caixa (fechamento cego)

```
┌───────────────────────────────────────────────────────────┐
│  Fechar Caixa 1 — Carlos, aberto às 08:02 (14h32min)      │
├─────────────────────────────────────────────────────────┤
│  Conte o dinheiro em espécie e informe o total.           │
│  O sistema só mostra o valor esperado depois da contagem. │
│                                                             │
│  Valor contado:  R$ [________]                            │
│                                                             │
│                          [F2 Confirmar]  [Esc Cancelar]    │
└─────────────────────────────────────────────────────────┘
```

Após `F2`, a tela seguinte revela o esperado e a quebra, exigindo motivo se a diferença ultrapassar
`TOLERANCIA_QUEBRA_CAIXA` (padrão R$ 5,00).

## 11. Regras de negócio críticas

1. **Juros e multa nunca são materializados fora da baixa.** São calculados na leitura, a partir da
   política da parcela e da data de referência — impede milhares de lançamentos diários de
   "atualização" e mantém o razão auditável (ver doc 05 §4.1).
2. **Ratear parcelas nunca perde nem inventa centavos.** `Dinheiro::ratear(n)` distribui o resto entre
   as primeiras parcelas; a soma das parcelas é sempre exatamente igual a `valor_original`. É testado
   por propriedade (`quickcheck`), não só por exemplo.
3. **Fechamento de caixa é sempre cego.** O operador informa o valor contado antes de o sistema
   revelar o esperado. Mostrar o esperado primeiro convida a "ajustar" a contagem — o objetivo do
   fechamento é medir a realidade, não confirmar uma expectativa.
4. **Nenhuma baixa acontece com o caixa fechado.** `BaixarParcela` com forma de recebimento em
   espécie exige `SessaoCaixa` em estado `Aberta` vinculada ao dispositivo do operador.
5. **Renegociação nunca edita a parcela original.** Estorna o saldo em aberto e cria um `Titulo`
   novo — histórico completo preservado, nunca um valor "corrigido" por cima do original.
6. **Conciliação nunca gera lançamento duplicado.** Um item de extrato só é `Conciliado` depois de
   vinculado a um `Lancamento`/`Baixa` existente ou de gerar um novo com `documento` único —
   reimportar o mesmo período é idempotente por `(conta_bancaria, data, valor, documento)`.
7. **Recorrência é regra, não linha.** Uma recorrência mensal de 3 anos não grava 36 linhas: gera
   `FluxoDia` em memória para a projeção e só vira `Titulo` real quando falta
   `antecedencia_geracao_dias` para o vencimento.
8. **Toda baixa em espécie posta no caixa da sessão ativa do operador**, nunca num caixa arbitrário —
   impede que um recebimento "sobre" em outro caixa e quebre a rastreabilidade física do dinheiro.
9. **Quebra de caixa acima da tolerância exige motivo e vira lançamento visível**, nunca é absorvida
   silenciosamente em outra conta. Quebra é sintoma; escondê-la tira o sintoma do radar do dono.
10. **`financeiro` nunca inicia uma venda, compra ou serviço.** Ele só reage a eventos e comandos
    explícitos de outros módulos. Isso preserva a regra de que módulos não se conhecem por código.

## 12. Comportamento offline

**Funciona em modo autônomo:**
- Abrir e fechar a sessão de caixa do próprio terminal (dentro da faixa de numeração reservada).
- Registrar sangria, suprimento e baixa em espécie/Pix/débito quando a forma não depende de rede.
- Consultar parcelas e saldo **do último sincronismo**, marcados como "posição de N minutos atrás".
- Lançar título avulso (fica pendente de confirmação do servidor).

**Não funciona em modo autônomo:**
- Importar extrato bancário e conciliação (depende do arquivo/API externa, mas sobretudo da visão
  consolidada de todos os terminais).
- Gerar boleto/Pix de cobrança (depende de `PortaBanco`/`PortaFiscal` online).
- Consolidar Pulso/DRE de múltiplas filiais.
- Fechar período contábil.

**Política de conflito na reconciliação:** um recebimento registrado offline nunca é desfeito ao
reconectar — o dinheiro entrou fisicamente. Se o servidor já tinha uma baixa concorrente para a
mesma parcela (dois operadores baixando o mesmo título em terminais diferentes durante a partição),
a segunda baixa a chegar é aceita como baixa **adicional** e o sistema sinaliza
`ParcelaComSaldoNegativo` para conferência humana — nunca rejeita silenciosamente um recebimento já
entregue ao cliente como confirmado. Ver o princípio geral em
[doc 03 §3.3](../03-pilar-resiliencia.md#33-reconciliação).

## 13. Tabelas

```sql
CREATE TABLE financeiro_caixa (
    id                BLOB PRIMARY KEY,
    empresa           BLOB    NOT NULL,
    nome              TEXT    NOT NULL,
    local_operacao    BLOB,
    conta_razao       BLOB    NOT NULL,
    permite_negativo  INTEGER NOT NULL DEFAULT 0 CHECK (permite_negativo IN (0,1)),
    ativo             INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0,1)),
    versao            INTEGER NOT NULL DEFAULT 1,
    criado_em         INTEGER NOT NULL,
    criado_por        BLOB    NOT NULL
) STRICT;
CREATE INDEX financeiro_caixa_empresa ON financeiro_caixa(empresa) WHERE ativo = 1;

CREATE TABLE financeiro_sessao_caixa (
    id              BLOB PRIMARY KEY,
    empresa         BLOB    NOT NULL,
    caixa           BLOB    NOT NULL REFERENCES financeiro_caixa(id),
    operador        BLOB    NOT NULL,
    dispositivo     BLOB    NOT NULL,
    abertura        INTEGER NOT NULL,
    fechamento      INTEGER,
    valor_abertura  INTEGER NOT NULL,
    valor_esperado  INTEGER,
    valor_contado   INTEGER,
    quebra          INTEGER,
    estado          TEXT    NOT NULL CHECK (estado IN ('Aberta','Fechada','Auditada')),
    versao          INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX financeiro_sessao_aberta ON financeiro_sessao_caixa(caixa) WHERE estado = 'Aberta';
CREATE INDEX financeiro_sessao_operador ON financeiro_sessao_caixa(empresa, operador, abertura DESC);

CREATE TABLE financeiro_movimento_caixa (
    id               BLOB PRIMARY KEY,
    empresa          BLOB    NOT NULL,
    sessao           BLOB    NOT NULL REFERENCES financeiro_sessao_caixa(id),
    tipo             TEXT    NOT NULL CHECK (tipo IN ('Suprimento','Sangria','Venda','Recebimento','Pagamento','QuebraCaixa')),
    valor            INTEGER NOT NULL,
    forma_pagamento  BLOB,
    lancamento       BLOB    NOT NULL,
    motivo           TEXT,
    criado_em        INTEGER NOT NULL,
    criado_por       BLOB    NOT NULL
) STRICT;
CREATE INDEX financeiro_movcx_sessao ON financeiro_movimento_caixa(sessao, criado_em);

CREATE TABLE financeiro_conta_bancaria (
    id           BLOB PRIMARY KEY,
    empresa      BLOB    NOT NULL,
    banco        TEXT    NOT NULL,
    agencia      TEXT    NOT NULL,
    numero       TEXT    NOT NULL,
    digito       TEXT,
    tipo         TEXT    NOT NULL CHECK (tipo IN ('Corrente','Poupanca','Pagamento')),
    conta_razao  BLOB    NOT NULL,
    chave_pix    TEXT,
    ativa        INTEGER NOT NULL DEFAULT 1 CHECK (ativa IN (0,1)),
    versao       INTEGER NOT NULL DEFAULT 1,
    UNIQUE (empresa, banco, agencia, numero)
) STRICT;

CREATE TABLE financeiro_extrato_bancario (
    id               BLOB PRIMARY KEY,
    empresa          BLOB    NOT NULL,
    conta_bancaria   BLOB    NOT NULL REFERENCES financeiro_conta_bancaria(id),
    formato          TEXT    NOT NULL CHECK (formato IN ('Ofx','Cnab240','Pix','Manual')),
    periodo_de       INTEGER NOT NULL,
    periodo_ate      INTEGER NOT NULL,
    importado_em     INTEGER NOT NULL,
    importado_por    BLOB    NOT NULL
) STRICT;
CREATE INDEX financeiro_extrato_conta ON financeiro_extrato_bancario(conta_bancaria, periodo_de);

CREATE TABLE financeiro_item_extrato (
    id                  BLOB PRIMARY KEY,
    empresa             BLOB    NOT NULL,
    extrato              BLOB    NOT NULL REFERENCES financeiro_extrato_bancario(id),
    data                INTEGER NOT NULL,
    descricao           TEXT    NOT NULL,
    documento           TEXT,
    valor               INTEGER NOT NULL,
    estado              TEXT    NOT NULL CHECK (estado IN ('Pendente','Sugerido','Conciliado','Ignorado')),
    lancamento_casado   BLOB,
    confianca_sugestao  INTEGER,     -- Percentual, escala 1e-6
    UNIQUE (extrato, data, valor, documento)
) STRICT;
CREATE INDEX financeiro_item_extrato_estado ON financeiro_item_extrato(empresa, estado, data);

CREATE TABLE financeiro_titulo (
    id                BLOB PRIMARY KEY,
    empresa           BLOB    NOT NULL,
    especie           TEXT    NOT NULL CHECK (especie IN ('Receber','Pagar')),
    contraparte_tipo  TEXT    NOT NULL CHECK (contraparte_tipo IN ('Cliente','Fornecedor','Funcionario','Socio')),
    contraparte_id    BLOB    NOT NULL,
    origem_modulo     TEXT    NOT NULL,
    origem_id         BLOB,
    emissao           INTEGER NOT NULL,
    valor_original    INTEGER NOT NULL,
    forma_cobranca    TEXT    NOT NULL CHECK (forma_cobranca IN ('Boleto','Pix','Carteira','DebitoAutomatico','Cartao')),
    centro_custo      BLOB,
    categoria         BLOB    REFERENCES financeiro_categoria(id), -- v3, ver Nota da §5
    observacao        TEXT,
    cancelado_em      INTEGER,
    versao            INTEGER NOT NULL DEFAULT 1,
    criado_em         INTEGER NOT NULL,
    criado_por        BLOB    NOT NULL
) STRICT;
CREATE INDEX financeiro_titulo_contraparte ON financeiro_titulo(empresa, contraparte_tipo, contraparte_id);
CREATE INDEX financeiro_titulo_origem ON financeiro_titulo(origem_modulo, origem_id);

CREATE TABLE financeiro_parcela (
    id                 BLOB PRIMARY KEY,
    empresa            BLOB    NOT NULL,
    titulo             BLOB    NOT NULL REFERENCES financeiro_titulo(id),
    numero             INTEGER NOT NULL,
    vencimento         INTEGER NOT NULL,
    valor              INTEGER NOT NULL,
    lancamento         BLOB    NOT NULL,
    estado             TEXT    NOT NULL CHECK (estado IN ('Aberta','Parcial','Quitada','Cancelada','Renegociada')),
    valor_baixado      INTEGER NOT NULL DEFAULT 0,
    nosso_numero       TEXT,
    politica_juros     TEXT    NOT NULL CHECK (politica_juros IN ('Nenhum','SimplesDiario','SimplesMensal')),
    taxa_juros         INTEGER,     -- Percentual, escala 1e-6
    multa              INTEGER,     -- Percentual, escala 1e-6
    desconto_ate_data  INTEGER,
    desconto_valor     INTEGER,
    versao             INTEGER NOT NULL DEFAULT 1,
    UNIQUE (titulo, numero)
) STRICT;
CREATE INDEX financeiro_parcela_vencimento ON financeiro_parcela(empresa, vencimento, estado);

CREATE TABLE financeiro_baixa (
    id               BLOB PRIMARY KEY,
    empresa          BLOB    NOT NULL,
    parcela          BLOB    NOT NULL REFERENCES financeiro_parcela(id),
    data             INTEGER NOT NULL,
    valor_recebido   INTEGER NOT NULL,
    principal        INTEGER NOT NULL,
    juros            INTEGER NOT NULL DEFAULT 0,
    desconto         INTEGER NOT NULL DEFAULT 0,
    conta_destino    BLOB    NOT NULL,
    lancamento       BLOB    NOT NULL,
    estornada_em     INTEGER,
    criado_em        INTEGER NOT NULL,
    criado_por       BLOB    NOT NULL
) STRICT;
CREATE INDEX financeiro_baixa_parcela ON financeiro_baixa(parcela, data);

CREATE TABLE financeiro_categoria (
    id      BLOB PRIMARY KEY,
    empresa BLOB    NOT NULL,
    nome    TEXT    NOT NULL,
    especie TEXT    CHECK (especie IN ('Receber','Pagar')), -- null serve para as duas
    ativa   INTEGER NOT NULL DEFAULT 1 CHECK (ativa IN (0,1))
) STRICT;
CREATE UNIQUE INDEX financeiro_categoria_nome_ativa ON financeiro_categoria(empresa, nome) WHERE ativa = 1;

CREATE TABLE financeiro_recorrencia (
    id                        BLOB PRIMARY KEY,
    empresa                   BLOB    NOT NULL,
    descricao                 TEXT    NOT NULL,
    especie                   TEXT    NOT NULL CHECK (especie IN ('Receber','Pagar')),
    contraparte_tipo          TEXT    NOT NULL CHECK (contraparte_tipo IN ('Cliente','Fornecedor','Funcionario','Socio','Outro')), -- acrescentado no domínio, ver §3
    contraparte_id            BLOB    NOT NULL,
    tipo_valor                TEXT    NOT NULL CHECK (tipo_valor IN ('Fixo','Indexado','Variavel')),
    valor_fixo                INTEGER,
    indice                    TEXT,
    media_ultimos_n           INTEGER,
    regra_periodicidade       TEXT    NOT NULL CHECK (regra_periodicidade IN ('Mensal','Semanal','Anual','Personalizada')),
    dia_referencia            INTEGER,
    expressao_cron            TEXT,
    inicio                    INTEGER NOT NULL,
    fim                       INTEGER,
    conta_contrapartida       BLOB    NOT NULL,
    centro_custo              BLOB,
    categoria                 BLOB    REFERENCES financeiro_categoria(id),
    antecedencia_geracao_dias INTEGER NOT NULL DEFAULT 5,
    ativa                     INTEGER NOT NULL DEFAULT 1 CHECK (ativa IN (0,1)),
    versao                    INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX financeiro_recorrencia_ativa ON financeiro_recorrencia(empresa) WHERE ativa = 1;

CREATE TABLE financeiro_centro_custo (
    id          BLOB PRIMARY KEY,
    empresa     BLOB    NOT NULL,
    codigo      TEXT    NOT NULL,
    nome        TEXT    NOT NULL,
    pai         BLOB REFERENCES financeiro_centro_custo(id),
    responsavel BLOB,
    ativo       INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0,1)),
    versao      INTEGER NOT NULL DEFAULT 1,
    UNIQUE (empresa, codigo)
) STRICT;

CREATE TABLE financeiro_forma_pagamento (
    id                    BLOB PRIMARY KEY,
    empresa               BLOB    NOT NULL,
    nome                  TEXT    NOT NULL,
    tipo                  TEXT    NOT NULL CHECK (tipo IN ('Dinheiro','Debito','Credito','Pix','Boleto','Cheque','Carteira')),
    conta_razao_destino   BLOB    NOT NULL,
    dias_compensacao      INTEGER NOT NULL DEFAULT 0,
    taxa_percentual       INTEGER NOT NULL DEFAULT 0,   -- Percentual, escala 1e-6
    ativa                 INTEGER NOT NULL DEFAULT 1 CHECK (ativa IN (0,1)),
    versao                INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE financeiro_condicao_pagamento (
    id                BLOB PRIMARY KEY,
    empresa           BLOB    NOT NULL,
    nome              TEXT    NOT NULL,
    numero_parcelas   INTEGER NOT NULL,
    intervalo_dias    INTEGER NOT NULL,
    entrada           INTEGER NOT NULL DEFAULT 0 CHECK (entrada IN (0,1)),
    versao            INTEGER NOT NULL DEFAULT 1
) STRICT;
```

## Plano padrão garantido (2026-12-10)

Toda empresa tem o plano e as categorias da **gestão financeira**, mesmo a que nasceu antes dele
e já tinha categorias próprias soltas. `financeiro.garantir_plano_padrao.v1`
(`financeiro.plano.editar`, risco baixo; `mod_financeiro::garantir_padrao_do_plano`) é
**idempotente e aditivo** — nunca remove nem renomeia:

1. liga as categorias sem conta que têm um nome inequívoco ("Serviço", "Venda", "Peça",
   "Contabilidade", "Luz"… — tabela `SINONIMOS`, sem acento e no singular ou plural) à conta de
   mesmo sentido do plano, respeitando a natureza da espécie;
2. aplica o modelo da gestão financeira (contas e categorias que faltam; não cria uma segunda
   "Receita de serviços" se a "Serviço" do usuário já lança na conta de serviços);
3. classifica as contas a receber de OS, venda e PDV que ficaram sem categoria (só o rótulo dos
   relatórios: o lançamento contábil sempre saiu pelo papel da conta).

O que não é inequívoco (ex.: "Digisat") fica para o usuário ou o contador. A conta a pagar de
outro módulo **continua sem categoria por adivinhação** (decisão de 2026-12-05). O financeiro
roda isso uma vez por sessão para quem pode editar o plano e avisa o que mudou; a aba Plano de
contas › Plano completo tem o botão "Completar com o plano padrão". Pendente: o DE/PARA com o
plano referencial da RFB (o contador ainda informa o código dele conta a conta).

## Ajustes do cliente (16/12/2026)

- Todo campo de data tem calendário (componente `Campo` com `Mascara::Data`).
- A baixa (uma ou em lote) pede a conta ou o caixa também em dinheiro, como o lançamento.
- Saldo inicial é permissão própria, `financeiro.banco.saldo_inicial`: de fábrica, só o
  Administrador. Gerente e Financeiro continuam editando e desativando contas.
- O Dashboard tem cinco abas (Visão geral, Próximos vencimentos, Análise temporal, Indicadores,
  Projeções). A Visão geral traz contas e fluxo de caixa no topo e os cartões de semana, mês e
  próximo mês (previsto, realizado e pendente, pelo vencimento das parcelas).
- Recorrência mensal aceita "a cada N meses" (`intervalo_meses`, migração v22), e Cadastros tem o
  atalho para a tela de Pessoas.
- As listas dizem "Pessoa/Empresa" e filtram pelo grupo da pessoa (clientes, fornecedores,
  funcionários, sócios, bancos).

## Ajustes do cliente (15/12/2026)

- Lançar a pagar/receber: data da operação + vencimento, Pessoa/Empresa, categoria obrigatória, centro de custo (novo cadastro), "já pago" sempre pergunta a conta/caixa, recorrência ou parcelamento (datas de cada parcela editáveis).
- Menu: Dashboard, Movimentações, Recorrências, Planejamento, Relatórios, Cadastros (plano, centros de custo, contas), Conciliações.
- Dashboard: saldo de cada conta/caixa (abre o extrato) e fluxo de caixa de 30 dias atrás a 60 à frente (futuro tracejado); "Em atraso" abre a lista a receber/a pagar com baixar, editar e excluir.
- Pessoas: a tela de clientes virou "Pessoas", com abas por grupo (Clientes, Fornecedores, Funcionários, Sócios, Bancos, Transportadoras, Vendedores); a mesma pessoa pode estar em vários grupos (migração v4 de mod-clientes adiciona o papel Banco).
- Saldo inicial: ação em toda conta/caixa em Cadastros › Contas bancárias, só com a permissão `financeiro.banco.editar`. Dados da empresa já ficam em Configurações.
- Pendente (precisa de decisão do cliente/integração): conciliação de cartão de crédito, boleto/NF na hora do lançamento, conciliação bancária automática, fechamento diário do caixa.
