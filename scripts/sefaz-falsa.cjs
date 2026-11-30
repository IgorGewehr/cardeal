// SEFAZ falsa para o teste de contrato: guarda o envelope que sairia e responde como a SEFAZ.
const https = require('https');
const fs = require('fs');
const path = require('path');
const { EventEmitter } = require('events');
const { PassThrough } = require('stream');
const DIR = process.env.CAPTURA_DIR;
fs.mkdirSync(DIR, { recursive: true });
let n = 0;
const dh = '2026-11-30T10:00:00-03:00';

function resposta(body) {
  const ch = (body.match(/Id="NFe(\d{44})"/) || body.match(/<chNFe>(\d{44})<\/chNFe>/) || [])[1] || '';
  let inner;
  if (body.includes('<enviNFe')) {
    inner = `<retEnviNFe versao="4.00" xmlns="http://www.portalfiscal.inf.br/nfe"><tpAmb>2</tpAmb><cStat>104</cStat><xMotivo>Lote processado</xMotivo><protNFe versao="4.00"><infProt><tpAmb>2</tpAmb><verAplic>MOCK</verAplic><chNFe>${ch}</chNFe><dhRecbto>${dh}</dhRecbto><nProt>143260000000001</nProt><digVal>abc=</digVal><cStat>100</cStat><xMotivo>Autorizado o uso da NF-e</xMotivo></infProt></protNFe></retEnviNFe>`;
  } else if (body.includes('<consStatServ')) {
    inner = `<retConsStatServ versao="4.00" xmlns="http://www.portalfiscal.inf.br/nfe"><tpAmb>2</tpAmb><verAplic>MOCK</verAplic><cStat>107</cStat><xMotivo>Servico em Operacao</xMotivo><cUF>43</cUF><dhRecbto>${dh}</dhRecbto><tMed>1</tMed></retConsStatServ>`;
  } else if (body.includes('<envEvento')) {
    const tp = (body.match(/<tpEvento>(\d+)<\/tpEvento>/) || [])[1];
    const seq = (body.match(/<nSeqEvento>(\d+)<\/nSeqEvento>/) || [])[1] || '1';
    inner = `<retEnvEvento versao="1.00" xmlns="http://www.portalfiscal.inf.br/nfe"><idLote>1</idLote><tpAmb>2</tpAmb><verAplic>MOCK</verAplic><cOrgao>43</cOrgao><cStat>128</cStat><xMotivo>Lote de Evento Processado</xMotivo><retEvento versao="1.00"><infEvento><tpAmb>2</tpAmb><verAplic>MOCK</verAplic><cOrgao>43</cOrgao><cStat>135</cStat><xMotivo>Evento registrado e vinculado a NF-e</xMotivo><chNFe>${ch}</chNFe><tpEvento>${tp}</tpEvento><nSeqEvento>${seq}</nSeqEvento><dhRegEvento>${dh}</dhRegEvento><nProt>143260000000002</nProt></infEvento></retEvento></retEnvEvento>`;
  } else if (body.includes('<inutNFe')) {
    inner = `<retInutNFe versao="4.00" xmlns="http://www.portalfiscal.inf.br/nfe"><infInut><tpAmb>2</tpAmb><verAplic>MOCK</verAplic><cStat>102</cStat><xMotivo>Inutilizacao de numero homologado</xMotivo><cUF>43</cUF><dhRecbto>${dh}</dhRecbto><nProt>143260000000003</nProt></infInut></retInutNFe>`;
  } else if (body.includes('<consSitNFe')) {
    inner = `<retConsSitNFe versao="4.00" xmlns="http://www.portalfiscal.inf.br/nfe"><tpAmb>2</tpAmb><verAplic>MOCK</verAplic><cStat>100</cStat><xMotivo>Autorizado o uso da NF-e</xMotivo><cUF>43</cUF><dhRecbto>${dh}</dhRecbto><chNFe>${ch}</chNFe><protNFe versao="4.00"><infProt><tpAmb>2</tpAmb><verAplic>MOCK</verAplic><chNFe>${ch}</chNFe><dhRecbto>${dh}</dhRecbto><nProt>143260000000001</nProt><digVal>abc=</digVal><cStat>100</cStat><xMotivo>Autorizado o uso da NF-e</xMotivo></infProt></protNFe></retConsSitNFe>`;
  } else if (body.includes('<distDFeInt')) {
    inner = `<retDistDFeInt versao="1.01" xmlns="http://www.portalfiscal.inf.br/nfe"><tpAmb>2</tpAmb><verAplic>MOCK</verAplic><cStat>137</cStat><xMotivo>Nenhum documento localizado</xMotivo><dhResp>${dh}</dhResp><ultNSU>000000000000000</ultNSU><maxNSU>000000000000000</maxNSU></retDistDFeInt>`;
  } else {
    inner = `<erro>servico desconhecido</erro>`;
  }
  return `<?xml version="1.0" encoding="utf-8"?><soap:Envelope xmlns:soap="http://www.w3.org/2003/05/soap-envelope"><soap:Body><nfeResultMsg xmlns="http://www.portalfiscal.inf.br/nfe/wsdl/mock">${inner}</nfeResultMsg></soap:Body></soap:Envelope>`;
}

https.request = function (options, cb) {
  const req = new EventEmitter();
  let corpo = '';
  req.write = (c) => { corpo += c; };
  req.setTimeout = () => req;
  req.destroy = () => {};
  req.end = () => {
    n += 1;
    const nome = `${String(n).padStart(2, '0')}-${options.hostname}.xml`;
    fs.writeFileSync(path.join(DIR, nome), corpo);
    const res = new PassThrough();
    res.statusCode = 200;
    setImmediate(() => {
      cb(res);
      res.end(resposta(corpo));
    });
  };
  return req;
};
require('module').syncBuiltinESMExports();
