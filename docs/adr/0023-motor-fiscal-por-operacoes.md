# ADR-0023 — Motor fiscal por operações (regras por tributo; fase CFOP)

- **Status:** Aceita
- **Data:** 2026-12-08
- **Decisores:** Igor Gewehr (com os sócios, pela spec "lunno — Motor Fiscal por Operações")
- **Relacionadas:** ADR-0017 (grupo de CNPJs), ADR-0022 (markup pela carga real); spec
  `docs/especificacoes/2026-12-05-motor-fiscal-por-operacoes.md`, desenho
  `docs/superpowers/specs/2026-12-08-motor-fiscal-operacoes-cfop-design.md`

## Contexto

O CFOP de cada nota saía de funções espalhadas (`cfop_interestadual`, `cfop_da_devolucao`,
`cfop_da_transferencia`) e dos campos de CFOP de saída no cadastro do produto. Devolução,
transferência e venda para outra UF tinham regras escritas em código, sem como a empresa ajustar,
e sem registro de por que uma nota saiu com aquele CFOP. A spec dos sócios pede tudo por
**operação fiscal** (venda, devolução de compra, transferência…), com o CFOP e depois cada imposto
decidido por regras.

## Decisão

1. **Um motor de regras por tributo** (`cardeal-regras-fiscais`, puro): a operação + o contexto
   (UFs, regime, destinatário, ST) + o item (produto, grupo, NCM, origem) escolhem a regra em
   degraus: a do **produto**; depois a do **grupo mais próximo**; depois a **origem** (a da
   empresa vence a do cadastro do produto, que vence a da biblioteca); depois quantas condições
   tem; depois a prioridade. Empate ou falta de regra é erro com a frase do que falta. Uma regra
   que substitui outra só a tira do jogo a partir do dia em que começa. Começa pelo **CFOP**; o
   mesmo formato recebe ICMS, PIS/COFINS e IBS/CBS (próxima fase).
2. **A biblioteca fica no código** (`bib:<operação>:<caso>`, versionada com o app). A empresa
   guarda no banco **só o que é dela**: regras novas, regras que substituem uma da biblioteca,
   regras encerradas, e o ajuste das operações — só natureza e ativa
   (`fiscal_operacao_ajuste`), para as correções da biblioteca chegarem a todas. Configuração **por CNPJ**, com
   "copiar regra de outra empresa" do grupo.
3. **O cadastro do produto vira regra**: os CFOPs de saída antigos valem como regra do produto
   (`cad:`), só nas vendas (100 e NFC-e), e vencem a biblioteca. A tela não deixa criar novos;
   mostra os existentes para remover.
4. **Toda nota guarda o porquê**: a operação (`fiscal_documento.operacao`) e, item a item, a regra,
   a versão e a origem que deram o CFOP (`fiscal_documento_trilha`). A devolução de venda de
   produção própria/ST (x101/x401) copia o CFOP da nota de origem, e a trilha diz isso.
5. **Operação desativada recusa a nota** com o motivo (vira rejeitada, como os outros cadastros
   que faltam).
6. **Devolução de compra** ganha a aba em Compras e a NF-e sai pela operação 120.

## Consequências

- Mudar um CFOP é configurar, não programar; a nota rejeitada por falta de regra diz qual.
- Configurações › Fiscal › Operações e regras: lista, edição (gera versão), encerrar, simular.
- A transferência usa `com_st = false` até a fase do ICMS trazer a ST por item.
- O markup (ADR-0022) passa a ler o motor quando os impostos migrarem para ele.
- Confirmado pelo usuário (2026-12-09): o **Gerente** (papel com tudo) edita as regras fiscais; o
  CFOP de fora do estado no cadastro do produto é **respeitado** (5405 + 6102 sai 6102, não 6404).

## Quando revisitar

- Quando um contador precisar aprovar regras (estado rascunho → aprovada; hoje quem tem
  `fiscal.regras.editar` grava já aprovada).
- Se a biblioteca precisar mudar sem nova versão do app (então ela vai para dados assinados).
