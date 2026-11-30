#!/usr/bin/env bash
# Confere o contrato do Lunno com o sefaz-api: sobe o sefaz-api (checkout em $1, o mesmo commit
# do servidor) com a SEFAZ trocada por uma falsa (scripts/sefaz-falsa.cjs), roda
# `contrato_com_o_sefaz_api` e valida contra o XSD PL_009 cada NF-e/NFC-e que sairia.
# Uso: scripts/contrato_sefaz_api.sh ~/caminho/do/sefaz-api
set -euo pipefail
API="$(cd "${1:?caminho do checkout do sefaz-api}" && pwd)"
RAIZ="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'kill "${PID:-0}" 2>/dev/null || true; rm -rf "$TMP"' EXIT
[ -d "$API/node_modules" ] || (cd "$API" && npm ci --no-audit --no-fund)

openssl req -x509 -newkey rsa:2048 -nodes -keyout "$TMP/k.pem" -out "$TMP/c.pem" -days 30 \
  -subj "/C=BR/O=ICP-Brasil/CN=EMPRESA EXEMPLO LTDA:11222333000181" 2>/dev/null
openssl pkcs12 -export -inkey "$TMP/k.pem" -in "$TMP/c.pem" -out "$TMP/teste.pfx" -passout pass:contrato123

(cd "$API" && env API_KEY=contrato PORT=3399 SEFAZ_AMBIENTE=homologacao \
  RESP_TEC_CNPJ=11222333000181 RESP_TEC_CONTATO=Teste RESP_TEC_EMAIL=teste@example.com \
  RESP_TEC_FONE=5499999999 CIRCUIT_BREAKER_ENABLED=false RATE_LIMIT_MAX=1000 \
  OPENSSL_ENABLE_SHA1_SIGNATURES=1 CAPTURA_DIR="$TMP/captura" \
  node --require "$RAIZ/scripts/sefaz-falsa.cjs" --import tsx src/index.ts >"$TMP/api.log" 2>&1) &
PID=$!
for _ in $(seq 30); do curl -sf localhost:3399/health >/dev/null && break; sleep 1; done

cd "$RAIZ"
CARDEAL_CONTRATO_URL=http://127.0.0.1:3399 CARDEAL_CONTRATO_PFX="$TMP/teste.pfx" \
  CARDEAL_CONTRATO_SENHA=contrato123 \
  cargo test -q -p cardeal-fiscal --lib contrato_com_o_sefaz_api -- --ignored --nocapture

XSD="$RAIZ/crates/cardeal-fiscal/tests/dados/nfe_xsd/nfe_v4.00.xsd"
mkdir -p "$TMP/nfe"
python3 -I - "$TMP/captura" "$TMP/nfe" <<'PY'
import pathlib, re, sys
origem, destino = map(pathlib.Path, sys.argv[1:])
for f in sorted(origem.glob("*.xml")):
    for i, m in enumerate(re.finditer(r"<NFe[\s>].*?</NFe>", f.read_text(), re.S)):
        x = m.group(0)
        if "xmlns=" not in x.split(">", 1)[0]:
            x = x.replace("<NFe", '<NFe xmlns="http://www.portalfiscal.inf.br/nfe"', 1)
        (destino / f"{f.stem}-{i}.xml").write_text('<?xml version="1.0" encoding="UTF-8"?>' + x)
PY
n=0
for f in "$TMP"/nfe/*.xml; do xmllint --nonet --noout --schema "$XSD" "$f"; n=$((n+1)); done
echo "contrato ok: $n notas válidas no XSD"
