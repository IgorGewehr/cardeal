# Motor fiscal por operações — fase CFOP, e a aba Devoluções em Compras

Data: 2026-12-08. Base: a especificação dos parceiros,
[`docs/especificacoes/2026-12-05-motor-fiscal-por-operacoes.md`](../../especificacoes/2026-12-05-motor-fiscal-por-operacoes.md).

## 1. Intenção

Ninguém digita CFOP. A pessoa faz uma coisa do dia a dia (vender, devolver ao fornecedor, transferir), e
o Lunno acha o CFOP certo por uma **operação** e por **regras fiscais** com vigência e trilha. Agora
só o CFOP. A estrutura, porém, é a da especificação inteira: ICMS, PIS/COFINS, IPI e IBS/CBS entram
depois como mais um tributo, sem refazer o motor, as tabelas ou as telas.

A primeira a usar o motor é a **devolução ao fornecedor**. Ela ganha uma aba própria em Compras, de
onde se faz a devolução e se emite a NF-e de devolução, que aparece em Notas fiscais.

## 2. Objetivos, não-objetivos, antiobjetivos

**Objetivos**
1. Cadastro de **operações** com a biblioteca padrão da especificação, semeada em toda empresa.
2. **Regras fiscais por tributo** (só o tributo CFOP tem resultado agora). O motor puro escolhe a mais
   específica vigente, recusa empate no cadastro e grava a trilha de decisão.
3. Todo CFOP de saída vem do motor: NF-e de venda, NFC-e (PDV e peças da OS), NF-e das peças da OS,
   devolução de compra, devolução de venda e transferência. Somem os CFOPs fixos no código e os
   campos de CFOP de saída do cadastro do produto.
4. Aba **Devoluções** em Compras: a lista de todas as devoluções, "Nova devolução" (escolhe a nota de
   entrada, os itens e o motivo) e, por linha, a NF-e de devolução (emitir, ver o estado, reenviar a
   rejeitada, PDF).
5. Tela **Configurações › Fiscal › Operações e regras**: ver as operações; ver, criar, editar (nova
   versão) e encerrar regras de CFOP; e um simulador de "por que este CFOP".

**Não-objetivos (ficam para as próximas fases, já previstas no modelo)**
- ICMS, PIS/COFINS, IPI, IBS/CBS por regra e as tabelas de alíquota, MVA e cClassTrib.
- Grupo tributário como conceito próprio (por ora a condição usa o grupo do estoque, §4.2).
- Painel do Contador, aprovação com segundo fator e semáforo amarelo (o campo `estado` e os campos
  `criada_por`/`aprovada_por` já existem, e a biblioteca nasce aprovada).
- IA em qualquer ponto.
- CFOP de **entrada** (importação de nota de compra, `cfop_entrada`): continua pela conversão que já
  existe em Compras. A operação de entrada fica cadastrada, mas sem uso.
- A NF-e de devolução de compra no **regime normal** (estorno de crédito): continua só Simples,
  como hoje. É ICMS, não CFOP.
- Escolher a operação na tela de uma nota de venda (ex.: "Bonificação" em vez de "Venda"). Cada
  fluxo usa a operação dele (§4.4). O seletor entra quando houver mais de uma operação por fluxo
  com efeito diferente em estoque e financeiro.
- Devolução da garantia da OS e devolução avulsa (sem nota de entrada) na lista.

**Antiobjetivos (falha mesmo funcionando)**
- Uma nota sair com CFOP chutado. Sem regra, o item é recusado com a frase "Não há regra de CFOP
  para Devolução de compra + interestadual + com ST" e o caminho para criá-la. Nunca um padrão
  silencioso.
- Mudar uma regra recalcular uma nota já montada. O CFOP gravado na nota é o que vale.
- Obrigar o leigo a entender regra para emitir. Com a biblioteca padrão, as notas comuns saem sem
  ninguém abrir a tela de regras.
- Tela poluída. A tela de regras fica em Configurações, longe do dia a dia.

## 3. Abordagens consideradas

- **A) Motor de regras por tributo, regras no banco (escolhida pelo usuário).** É a base que a
  especificação pede, e os outros tributos entram como mais um resultado.
- B) Tabela fixa operação → CFOP (interno, interestadual, com ST). Mais rápida, mas não cresce para
  ICMS/PIS e seria reescrita.
- C) Manter o CFOP no produto e a operação só ajustar. Na direção oposta da especificação.

## 4. Desenho

### 4.1 Onde fica cada peça

- **Domínio puro**: crate novo `cardeal-regras-fiscais` (sem I/O, como `cardeal-tributos`). Contém
  `Operacao`, `Tributo`, `Condicoes`, `Resultado`, `Regra`, `Contexto`, a resolução, o cálculo da
  especificidade, a checagem de empate e a biblioteca padrão (dados em código, com testes).
- **Persistência e comandos**: `mod-fiscal` (tabelas, migração, comandos e consultas, e
  a resolução sobre a base).
- **Uso**: cada montador do `mod-fiscal` (`montagem`, `nfe_venda`, `nfce_os`, `devolucao_compra`,
  `devolucao_venda`, `transferencia`) monta o `Contexto` do item e pede o CFOP. As funções
  `cfop_da_devolucao`, `cfop_da_transferencia`, `cfop_interestadual` e
  `cfop_da_devolucao_de_venda` somem (a última vira uma regra; ver §4.3).

### 4.2 O modelo

**Operação** (`fiscal_operacao`, por empresa): `id`, `codigo` (número, único na empresa), `nome`,
`chave` (identificador estável da biblioteca, ex. `devolucao_compra`; vazio na operação criada pelo
cliente), `tipo` (entrada, saída, interna), `finalidade` (normal, devolução, complementar, ajuste),
`natureza` (texto da nota), `estoque` (soma, baixa, não movimenta), `financeiro` (a receber, a
pagar, não gera), `atualiza_custo`, `exige_referencia`, `operacao_retorno`, `emite_documento`,
`ativa`. Os efeitos de estoque e financeiro são **declarativos** nesta fase: os fluxos que já
existem continuam fazendo o que fazem, e a operação descreve isso. Eles passam a mandar no fluxo só
quando a nota avulsa por operação existir.

**Regra** (`fiscal_regra`): `id`, `empresa`, `versao`, `tributo` (`cfop`; depois `icms`, `pis`,
`cofins`, `ipi`, `ibs_cbs`, `mensagem`), as condições em colunas (vazio = qualquer):
`operacao`, `grupo_produto` (grupo do estoque, vale para os descendentes), `produto`,
`ncm_prefixo`, `origem`, `uf_origem`, `uf_destino`, `destino` (interna, interestadual, exterior),
`destinatario` (contribuinte, não contribuinte, consumidor final), `regime_emitente`,
`regime_destinatario`, `com_st`; e `resultado` (blob postcard de um `enum Resultado`, hoje só
`Cfop(String)`), `prioridade`, `vigencia_inicio`, `vigencia_fim`, `estado` (rascunho, aprovada,
inativa), `criada_por`, `criada_em`, `aprovada_por`, `aprovada_em`, `origem` (usuário ou
replicada) e `substitui` (o id da regra da biblioteca que ela troca, ou vazio).

- Uma regra **nunca é apagada nem alterada**. Editar grava uma linha nova com `versao + 1` e
  encerra a anterior (`vigencia_fim` = início da nova). A chave é `(id, versao)`.
- **Especificidade** = número de condições preenchidas. Produto conta mais que grupo, e grupo mais
  que nenhum (assim uma exceção de produto sempre vence a do grupo).
- **Empate**: duas regras aprovadas do mesmo tributo, com as mesmas condições, a mesma prioridade e
  vigências que se cruzam, são recusadas no comando que grava a segunda.
- **`com_st`** é derivado: o item é "com ST" quando o perfil efetivo tem CSOSN 201/202/203/500 ou
  CST 10/30/60/70 (na devolução de compra, quando a compra veio com ST, como já é hoje).
- `produto` e `grupo_produto` não estão na especificação. Estão aqui porque os CFOPs que hoje vivem
  no produto e no grupo precisam continuar valendo (§4.5) e porque o grupo tributário ainda não
  existe. Quando ele existir, ganha a própria condição.

**Trilha** (`fiscal_documento_trilha`): `documento`, `item` (nº na nota), `tributo`, `regra`,
`versao`, `valor` (o CFOP), `motivo` (regra ou "copiado da nota de origem"). Gravada junto com o
documento, na mesma transação. Quando a nota rejeitada é remontada, a trilha dela é substituída.

**Contexto** (o que o motor recebe por item): operação, data, UF e regime do emitente, UF,
indicador de IE e regime do destinatário (ou "consumidor final" na NFC-e sem destinatário), e do
item o produto, a cadeia de grupos, o NCM, a origem e o `com_st`. Destino: interna se as UFs são
iguais; exterior se o destinatário é de fora do país; senão interestadual.

### 4.3 A biblioteca padrão

Operações (código / nome), com as regras de CFOP de cada uma. "ST" = `com_st`; quando a coluna
interestadual está vazia, a operação não tem regra interestadual e o motor recusa (ex.: NFC-e).

| Cód. | Operação | Interna | Interna ST | Interestadual | Interest. ST |
|---|---|---|---|---|---|
| 100 | Venda de mercadoria | 5102 | 5405 | 6102 (contrib.) / 6108 (não contrib.) | 6404 |
| 101 | Venda para uso e consumo | 5102 | 5405 | 6102 (contrib.) / 6108 (não contrib.) | 6404 |
| 102 | Venda a consumidor (NFC-e) | 5102 | 5405 | — | — |
| 103 | Venda de produção própria | 5101 | 5401 | 6101 / 6107 | 6401 |
| 110 | Bonificação ou brinde | 5910 | 5910 | 6910 | 6910 |
| 120 | Devolução de compra | 5202 | 5411 | 6202 | 6411 |
| 130 | Transferência entre filiais | 5152 | 5409 | 6152 | 6409 |
| 140 | Remessa para conserto | 5915 | 5915 | 6915 | 6915 |
| 141 | Remessa em demonstração | 5912 | 5912 | 6912 | 6912 |
| 142 | Remessa em consignação | 5917 | 5917 | 6917 | 6917 |
| 150 | Venda de ativo imobilizado | 5551 | 5551 | 6551 | 6551 |
| 200 | Compra para revenda | 1102 | 1403 | 2102 | 2403 |
| 201 | Compra para industrialização | 1101 | 1401 | 2101 | 2401 |
| 202 | Compra para uso e consumo | 1556 | 1407 | 2556 | 2407 |
| 203 | Compra de ativo | 1551 | 1406 | 2551 | 2406 |
| 210 | Devolução de venda | 1202 | 1411 | 2202 | 2411 |
| 211 | Bonificação recebida | 1910 | 1910 | 2910 | 2910 |
| 212 | Transferência recebida | 1152 | 1409 | 2152 | 2409 |
| 213 | Retorno de conserto | 1916 | 1916 | 2916 | 2916 |
| 214 | Retorno de demonstração | 1913 | 1913 | 2913 | 2913 |
| 300 | Ajuste de inventário | sem documento | | | |
| 301 | Perda ou quebra | sem documento | | | |
| 302 | Consumo interno | sem documento | | | |

- **Devolução de venda de produção própria** (5101 → 1201): as condições não sabem se a venda foi de
  produção própria. A operação 210 tem `exige_referencia`, e a especificação manda copiar a
  tributação da nota de origem nesse caso. Então: o motor dá o CFOP pela regra da 210 e, só quando o
  CFOP da nota de origem é 5101/6101, vale 1201/2201 (exceção documentada, registrada na trilha como
  "copiado da nota de origem").
- Exterior (7xxx) fica sem regra: o motor recusa com a frase (sem exportação no MVP).
- Os códigos são os da especificação: ilustrativos, **a validar com o contador**. A tela mostra
  "Biblioteca padrão do Lunno" em cada regra que veio dela.
- **A biblioteca vive no código, com versão** (`BIBLIOTECA_VERSAO`), não semeada no banco. Cada
  regra da biblioteca tem id estável (`bib:<chave da operação>:<caso>`) e versão = a da biblioteca.
  O conjunto efetivo de uma empresa = biblioteca − o que a empresa encerrou ou substituiu + as
  regras gravadas da empresa. Assim a empresa que já existe ganha a biblioteca sem migração, e a
  versão nova do app traz a biblioteca nova sem pisar no que o cliente mudou. Editar uma regra da
  biblioteca grava uma regra da empresa com `substitui = <id da biblioteca>`, que tira a original
  do conjunto. Encerrar grava o mesmo, com estado inativa. O mesmo vale para as operações: as da
  biblioteca vêm do código; `fiscal_operacao` guarda os ajustes da empresa (ativa, natureza) e as
  operações que ela criar.

### 4.4 Que operação cada fluxo usa

| Fluxo | Operação |
|---|---|
| NF-e de venda (Vendas) | 100 |
| NFC-e do PDV e das peças da OS | 102 |
| NF-e das peças da OS | 100 |
| Devolução ao fornecedor | 120 |
| Devolução de venda | 210 |
| Transferência entre filiais (saída) | 130 |

O fluxo pede a operação pela `chave` da biblioteca. Se o cliente desativar a operação, o fluxo
recusa com a frase clara. O documento fiscal grava a operação usada (coluna nova `operacao` em
`fiscal_documento`) e a natureza da operação impressa vem dela.

### 4.5 O que acontece com os CFOPs do cadastro do produto

Os campos `cfop_saida_dentro_uf` e `cfop_saida_fora_uf` continuam valendo, como **regra do produto
lida na hora da nota**: o perfil fiscal efetivo (já herdado do grupo) vira uma regra virtual das
operações 100 e 102, com a especificidade de uma regra com condição `produto` e o destino
correspondente (interna ou interestadual). A trilha diz "CFOP do cadastro do produto". Assim
nenhuma nota muda de CFOP no dia da atualização, sem converter blob em migração SQL. Na tela do
produto e do grupo, os dois campos saem do formulário de edição e só aparecem, em leitura e com
"Remover", quando estão preenchidos, com a frase "prefira uma regra em Configurações › Fiscal".
`cfop_entrada` fica como está (entrada fora do escopo).

**Mudança intencional:** a venda interestadual para **não contribuinte** passa de 6102 para 6108
(o 6102 é para contribuinte). Hoje o código só troca o 5 por 6.

### 4.6 Telas

**Compras › Devoluções** (aba nova, receita de listagem do doc 12 §7.1):
- `FaixaKpi`: no mês, valor devolvido, crédito com fornecedores em aberto, NF-e a emitir.
- `BarraFiltros`: busca por fornecedor ou nota, mês (`SeletorMes`), situação da NF-e (a emitir,
  na fila, autorizada, rejeitada).
- `Grade`: data, fornecedor, nota de entrada, itens, valor, abatido/crédito, NF-e (etiqueta de
  estado). Ação da linha: abrir.
- **Nova devolução** (botão primário): diálogo que escolhe a nota de entrada confirmada (busca por
  fornecedor, número ou chave) e então mostra a mesma seção de itens e motivo que hoje está no
  diálogo da nota (`tela_compras/devolucao.rs`, reaproveitada, não copiada).
- **Ficha da devolução**: itens, valores, crédito, e o bloco da NF-e: a operação ("120 — Devolução
  de compra"), o CFOP de cada item com "ver por quê" (a regra, a versão, quem criou e quando),
  Emitir / Reenviar / PDF / ver em Notas fiscais.
- O diálogo da nota continua com "Devolver ao fornecedor", que leva à mesma ação.

**Configurações › Fiscal › Operações e regras** (passo novo na navegação em passos):
- Lista das operações (código, nome, tipo, finalidade, ativa). Ativar/desativar; renomear a natureza.
- Regras de CFOP da operação escolhida, numa `Grade`: condições em português ("interestadual, com
  ST, para contribuinte"), CFOP, vigência, origem (biblioteca, cadastro do produto, sua). Ações: nova regra,
  editar (gera versão), encerrar.
- **Simular**: escolhe operação, produto e destinatário e mostra o CFOP e a regra que venceu, ou a
  frase da falta de regra.
- Permissões novas: `fiscal.regras.ver` e `fiscal.regras.editar` (o papel Fiscal e o Administrador
  têm as duas). Sem contador no sistema, a regra gravada por quem tem `fiscal.regras.editar` já nasce
  aprovada, com `aprovada_por` = quem gravou; o estado rascunho fica para o Painel do Contador.

**Notas fiscais**: a NF-e de devolução já aparece hoje (origem `compras_devolucao`). Ganha a coluna
ou o rótulo da operação, e o detalhe mostra o "por quê" do CFOP de cada item.

## 5. Testes

- **Domínio** (`cardeal-regras-fiscais`): mais específica vence; prioridade desempata; empate
  recusado; vigência (antes, durante, depois); regra inativa e rascunho não valem; `proptest`: a
  resolução não depende da ordem das regras.
- **Casos da biblioteca**: uma tabela de cenários (operação + destino + destinatário + ST → CFOP)
  que roda sempre. É o "casos de teste das regras" da especificação.
- **Integração** (`mod-fiscal`): cada montador sai com o mesmo CFOP de antes nos testes atuais
  (exceto a mudança intencional do 6108, §4.5)
  (5102, 6102, 5405, 6404, 5202, 6202, 5411, 6411, 5152, 6152, 1202, 2202, 1411, 2411); a
  o CFOP do cadastro do produto e do grupo continua valendo e vai na trilha; a trilha é gravada.
- **Compras**: devolução pela aba nova e NF-e emitida com a operação 120; nota sem regra recusa
  com a frase.
- **Telas**: `verificar-ui` e a skill `conferir-e-polir-tela` nos três tamanhos, com cenas de demo
  novas (`compras-devolucoes`, `config-fiscal-regras`).
- `scripts/contrato_sefaz_api.sh` continua passando (o XML não muda).

## 6. Decisões tomadas por mim (o usuário pode corrigir)

1. Crate puro novo em vez de módulo dentro de `cardeal-tributos`: o `tributos` é o motor do markup
   (carga sobre preço); juntar os dois misturaria "quanto custa" com "o que vai na nota".
2. Condições em colunas, não JSON: o empate é checado por SQL e a tela filtra sem decodificar.
   O resultado fica em blob, porque muda por tributo.
3. Condições `produto` e `grupo_produto` a mais que a especificação; o CFOP do cadastro do produto
   vira regra virtual (§4.5), sem migração de dados.
9. A biblioteca vive no código, versionada; o banco guarda só o que é da empresa (§4.3).
4. Efeitos de estoque/financeiro da operação só declarativos nesta fase.
5. Devolução de venda de produção própria pela nota de origem (exceção documentada, §4.3).
6. Sem seletor de operação na nota de venda nesta fase.
7. A biblioteca nasce **aprovada**, com `aprovada_por` vazio e `origem = biblioteca` (não há
   contador no sistema ainda).
8. A regra gravada pelo usuário nasce aprovada (não há contador no sistema).

## 7. O que falta da especificação depois desta fase

Ordem aprovada pelo usuário em 2026-12-08 (o IBS/CBS sobe por causa do prazo: regime normal já
obrigado em 2026; Simples em 1º/jan ou 1º/mar/2027, conforme a fonte — confirmar com o contador e
no Portal da NF-e):
1. **IBS/CBS**: tributo `ibs_cbs` no motor (CST de 3 dígitos, cClassTrib, alíquota "da tabela"), a
   tabela cClassTrib com versão e vigência, o grupo `IBSCBS` no XML do `sefaz-api` (NF-e e NFC-e),
   no DANFE/DANFCE e na NFS-e nacional.
2. Tributo ICMS por regra (CST/CSOSN, base, redução, alíquota "da tabela") e a tabela de alíquotas
   por UF/NCM e interestadual por par de UFs e origem. O perfil fiscal do produto perde CST e
   alíquota, que viram regras (com a mesma ponte do §4.5).
3. PIS/COFINS e IPI por regra.
4. Grupo tributário do produto (5 a 15 por empresa), substituindo `grupo_produto` nas regras.
5. Seletor de operação na nota e nota avulsa por operação (remessa para conserto, bonificação),
   quando os efeitos de estoque/financeiro passam a mandar.
6. Fase 2: entradas por operação (CFOP de entrada pelo motor; vínculo de itens).
7. Fase 3: ST e DIFAL completos, Painel do Contador com aprovação e segundo fator, semáforo, IA.

**Uma fonte da verdade para imposto.** Quando um tributo passar para o motor (itens 1 a 3), o
markup e os relatórios de lucro (`cardeal-tributos`, estrutura mercadológica) passam a pedir a
tributação ao motor, para uma operação de referência (a 100, interna, consumidor final), em vez
de ler o perfil fiscal do produto. Nunca as duas fontes para o mesmo tributo.

**Fora do motor:** TEF (é pagamento; na nota, só o grupo de pagamento).

## 8. Escopo de configuração

As operações e as regras são **por empresa (CNPJ)**: cada uma ajusta as suas em Configurações. Não
há regra por usuário (o imposto é da empresa; usuários diferentes emitiriam CFOPs diferentes para
a mesma venda). Por usuário vale só a permissão (`fiscal.regras.ver`, `fiscal.regras.editar`).
Num grupo de CNPJs (ADR-0017), a ficha da regra tem **"Replicar para outras empresas"**: copia a
regra (nova, com `origem = replicada`) para as empresas da organização que o usuário escolher e
nas quais ele tenha `fiscal.regras.editar`.
