# ADR-0024 — IBS e CBS (reforma tributária) no motor fiscal

- **Status:** Aceita (padrões de 2026 **a validar pelo contador**)
- **Data:** 2026-12-09
- **Decisores:** Igor Gewehr (a contabilidade parceira valida os padrões)
- **Relacionadas:** ADR-0023 (motor por operações), ADR-0021 (contingência da NFC-e); NT 2025.002-RTC,
  LC 214/2025

## Contexto

A NT 2025.002-RTC acrescenta ao item da NF-e/NFC-e o grupo `IBSCBS` (último filho de `imposto`)
e aos totais o `IBSCBSTot`. Em 2026 é o ano de teste: CBS 0,9% e IBS 0,1%. As alíquotas de
referência de 2027 em diante dependem do Senado; a rejeição de quem está no Simples sem o grupo é
"implementação futura" e as fontes divergem quanto à data. O layout foi conferido contra o XSD
oficial `PL_010h` (cópia em `cardeal-fiscal/tests/dados/nfe_xsd_rtc` e no sefaz-api).

## Decisão

1. **O IBS/CBS é um tributo do motor** (`Tributo::IbsCbs`, `Resultado::IbsCbs`): CST (3 dígitos),
   `cClassTrib` (6), IBS da UF, IBS do município e CBS. A mesma resolução em degraus do CFOP vale
   (NCM, grupo, origem) e a trilha da nota guarda a regra e a versão que decidiu cada item.
2. **Só o regime normal destaca o grupo.** Quem está no Simples sai sem ele, como hoje.
3. **A biblioteca traz só a regra de 2026** (`bib:ibs_cbs:2026`: CST 000, `cClassTrib` 000001, IBS
   0,1%, município 0%, CBS 0,9%), válida de 01/01/2026 a 31/12/2026. De 2027 a empresa grava a
   sua (Configurações › Fiscal › IBS e CBS).
4. **Sem regra vigente a nota sai sem o grupo e não trava**; a tela avisa ("sem regra"). Regra
   malformada ou empatada trava a nota com a frase do problema.
5. **Base de cálculo = valor líquido do item − ICMS − PIS − COFINS** (piso zero). Nenhuma fonte
   consultada confirmou o que a `vBC` exclui: **a contabilidade valida**.
6. Cada valor é base × alíquota, arredondado pela regra do dinheiro (meio acima). `vNFTot` e
   `vItem` (opcionais no XSD) não são enviados; diferimento, devolução de tributo e crédito
   presumido saem zerados nos totais.
7. **Devolução de venda** copia o grupo do item de origem, proporcional à parte devolvida.
   **Devolução de compra e transferência não emitem o grupo** (a primeira deve espelhar o
   crédito da compra original; a segunda não é operação de IBS/CBS) — ponto para o contador.
8. **Contingência local e `sefaz-api` emitem o mesmo XML** (conferido byte a byte nos `<det>` e no
   `<total>`); o campo `ibsCbs` do pedido ao sefaz-api é opcional, então o gestao-raiz em produção
   não muda.
9. **Não fazemos ainda** a importação da tabela oficial de `cClassTrib`: só o formato (3 e 6
   dígitos) é validado. Produto com redução, isenção ou cesta básica vira regra por NCM.

## Consequências

- Uma empresa do regime normal passa a emitir o grupo em 2026 já com as alíquotas de teste; a
  contabilidade confirma CST/`cClassTrib` e a base antes de o cliente depender disso.
- Virada de 2027: sem ação da empresa, as notas saem sem o grupo (e a tela mostra o aviso). O
  Simples permanece fora até a SEFAZ confirmar a data de obrigatoriedade.
- Pendências: tabela de `cClassTrib`, IS (imposto seletivo), `gTribRegular`, crédito presumido,
  compra governamental e o grupo do Simples (`gTribSN`).

## Atualização de 16/12/2026 — a virada para 2027

Lido nas fontes: LC 214/2025 (arts. 12, 344, 347 e 542), Resolução do Senado 61/2026, NT
2025.002-RTC v1.61, Atos Conjuntos RFB/CGIBS 4, 7 e 12 de 2026.

- A biblioteca ganhou `bib:ibs_cbs:2027`: IBS 0,05% UF + 0,05% município (art. 344) e CBS 10,4%
  (10,5% da Resolução 61 menos 0,1 p.p. do art. 347). Vale só em 2027; a de 2028 depende de
  resolução nova.
- De 01/01/2027 o regime normal emite PIS e COFINS com CST 08, sem valores (art. 542). O grupo
  continua indo porque o sefaz-api o exige.
- De 01/01/2027 a base é `(líquido − ICMS) ÷ (1 + alíquotas)`: o IBS e a CBS estão dentro do
  `vProd` e fora da própria base (art. 12, § 2º, I).
- A regra de IBS/CBS da empresa não empata com a da biblioteca: vale por cima.
- A decisão 4 continua: sem regra vigente a nota sai sem o grupo. A rejeição 1115 (UB12-10)
  segue como "implementação futura para produção" na v1.61.

Em aberto, a acompanhar:

- `vItem` e `vNFTot` (VB01-05, W60-10): produção em 26/04/2027.
- Simples na NF-e/NFC-e: obrigação em 01/03/2027 (Ato 7); os campos novos (`cAtivSN`,
  `tpRegimeIBSCBS`) e as regras deles ainda estão saindo.
- DPS da NFS-e sem o grupo `IBSCBS`.
- O preço sugerido (ADR-0022) do regime normal ainda conta PIS/COFINS e não conta a CBS.
- Fornecimento de 2026 faturado em 2027 (art. 408, `indTransicao408`) não é tratado.

A confirmar com o contador: a base "por dentro" é leitura nossa (o preço cobrado já contém o IBS e
a CBS). A NT v1.61 não dá fórmula para o `vBC` da NF-e (a UB16-10 foi removida), e o XSD da NFS-e
(NT 009) descreve a base de 2027 como `vServ − descontos − ISSQN`, sem dividir. Num item de
R$ 100,00 com ICMS de 17%: por dentro, base 75,11 e CBS 7,81; sem dividir, base 83,00 e CBS 8,63.
