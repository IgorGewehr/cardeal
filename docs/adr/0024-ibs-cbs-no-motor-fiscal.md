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
