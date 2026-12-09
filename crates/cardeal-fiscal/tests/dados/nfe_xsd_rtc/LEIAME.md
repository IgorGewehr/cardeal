# XSD da NF-e/NFC-e 4.00 com o grupo IBSCBS (PL_010h, NT 2025.002-RTC)

`nfe_v4.00.xsd`, `leiauteNFe_v4.00.xsd`, `tiposBasico_v4.00.xsd`, `DFeTiposBasicos_v1.00.xsd` e
`xmldsig-core-schema_v1.01.xsd` do pacote PL_010h (cópia de `nfephp-org/sped-nfe`,
`schemes/PL_010h`, em 2026-12-09), os mesmos que o `sefaz-api` usa em `nfe-ibscbs-xsd.test.ts`.
Validam, com o `xmllint`, a NFC-e em contingência local com o `IBSCBS` do item e o `IBSCBSTot`
dos totais. As notas sem o grupo continuam no pacote `nfe_xsd` (PL_009_V4).
