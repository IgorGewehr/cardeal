# 01 — Arquitetura geral

## 1. Visão em três anéis

```mermaid
graph TB
    subgraph EXT["Mundo externo"]
        SEFAZ["sefaz-api (motor fiscal próprio)<br/>NF-e / NFC-e / DF-e; NFS-e nacional direta"]
        BANCO["Extratos OFX / planilhas"]
        PERIF["Impressora térmica (ESC/POS)"]
    end

    subgraph BORDA["Anel 3 — Borda e hospedeiros"]
        DESK["cardeal-desktop<br/>(motor no processo)"]
        HTTP["cardeal-server<br/>HTTP + SSE, multi-tenant"]
        WEB["cardeal-web (WASM)"]
        FISCAL["cardeal-fiscal"]
    end

    subgraph APP["Anel 2 — Aplicação (módulos)"]
        NUCLEO_T["núcleo transacional:<br/>empresa, clientes, estoque, financeiro, vendas,<br/>pdv, compras, os, orcamentos, agenda, fiscal"]
    end

    subgraph NUC["Anel 1 — Núcleo (não sabe que módulos existem)"]
        KER["cardeal-kernel<br/>Dinheiro, Quantidade, Id, Data, Erro"]
        LED["cardeal-ledger<br/>Razão de partidas dobradas"]
        STO["cardeal-storage<br/>SQLite, escritor único, outbox, cofre"]
        MOD["cardeal-modkit<br/>Registro, despacho, permissões"]
        AUT["cardeal-auth"]
    end

    DESK --> APP
    HTTP --> APP
    WEB -.HTTP.-> HTTP
    APP --> NUC
    FISCAL --> SEFAZ
```

**Regra de dependência:** as setas só apontam para dentro. `cardeal-kernel` não depende de nada do
projeto, e nenhum crate do núcleo conhece o nome de um módulo: quem lista os módulos é
`cardeal-distribuicao`.

**Entre módulos, o que vale hoje** (detalhe no [doc 04 §5](04-pilar-modularidade.md)):
- Os módulos do núcleo transacional **dependem diretamente uns dos outros** no `Cargo.toml` e
  chamam funções públicas do outro dentro da **mesma transação** (ex.: a OS chama
  `mod_estoque::registrar_saida_comum` ao aplicar uma peça).
- Um módulo **nunca** lê nem escreve a tabela de outro: pede a uma função pública do dono
  (ex.: `mod_os::numero_e_cliente_das_ordens`, `mod_estoque::nomes_dos_produtos`).
- Os **eventos de domínio** vão para o `nucleo_outbox` na transação do comando. Hoje nenhum
  módulo os assina: servem ao tempo real (o servidor avisa os clientes, que recarregam).
- Os módulos verticais (`crm`, `alugueis`, `combustivel`, `hotelaria`, `industria`, `contabil`)
  são crates **vazios**, reservados. Não entram na distribuição.

## 2. Mapa de crates

```
crates/
├── cardeal-kernel/       Tipos fundamentais. Zero I/O. Dinheiro, Quantidade, Preco, Percentual,
│                         Id (UUIDv7), Data/Instante, Documento (CPF/CNPJ/IE), Erro, municípios.
├── cardeal-ledger/       O Razão: plano de contas, lançamento balanceado, saldos, fluxo.
├── cardeal-storage/      SQLite: escritor único com group commit, pool de leitura (WAL),
│                         migrações por módulo, outbox, backup, réplica e o cofre de segredos
│                         (AES-256-GCM; a chave é protegida pelo DPAPI no Windows).
├── cardeal-modkit/       Trait Modulo, Manifesto, Registro/Despachante (comandos e consultas
│                         por nome versionado, cada um com sua permissão), Ctx.
├── cardeal-auth/         Usuários, papéis, permissões efetivas, sessões, Argon2id, TOTP.
├── cardeal-motor/        O motor de UMA base: abre/migra, autentica, despacha. Usado pelo
│                         desktop (no processo) e pelo servidor (um por base, sob demanda).
├── cardeal-distribuicao/ A única lista de módulos do produto e os recursos (cofre, fiscal).
├── cardeal-protocol/     Envelopes e códigos compartilhados entre servidor e clientes.
├── cardeal-server/       Multi-tenant: diretório de contas, frota de motores, HTTP (postcard),
│                         SSE de alterações, limitador, backup periódico, métricas.
├── cardeal-cliente/      A fachada `Motor` (local ou remoto). O remoto é HTTP síncrono com
│                         retentativa idempotente e disjuntor (servidor fora do ar não trava a tela).
├── cardeal-ui/           Design system sobre egui (tokens, átomos → organismos, galeria).
├── cardeal-desktop/      O aplicativo: login, shell e TODAS as telas (`tela_*`).
├── cardeal-web/          O cliente no navegador (WASM): login, conta, equipe, empresas, clientes.
├── cardeal-fiscal/       Cliente do sefaz-api, certificado A1, NFS-e nacional, contingência NFC-e.
├── cardeal-tributos/     Carga tributária como termos lineares sobre o preço (markup, ADR-0022).
├── cardeal-analytics/    Análise pura (curva ABC, recortes por estrutura) sobre o que as
│                         consultas devolvem. Sem I/O, sem Parquet/DuckDB (ADR-0007 não implementada).
├── cardeal-pdf/          Escritor de PDF próprio (DANFE, DANFCE, DANFSe, OS, orçamento) e prévia.
├── cardeal-planilha/     `.xlsx` e `.zip` do pacote do contador.
├── cardeal-testkit/      Reservado (vazio).
└── modulos/              mod-empresa, mod-clientes, mod-estoque, mod-financeiro, mod-vendas,
                          mod-pdv, mod-compras, mod-os, mod-orcamentos, mod-agenda, mod-fiscal
                          (+ os seis verticais vazios)
```

## 3. O caminho de um comando

O operador finaliza uma venda no PDV (monoposto: o motor roda dentro do desktop).

```mermaid
sequenceDiagram
    autonumber
    participant U as Tela (egui)
    participant M as cardeal-motor
    participant D as Despachante (modkit)
    participant A as cardeal-auth
    participant P as mod-pdv (+ estoque, financeiro, razão)
    participant W as Escritor único (SQLite)

    U->>M: executar(sessão, "pdv.finalizar_venda.v1", &cmd)
    M->>D: confere o tipo registrado sob o nome
    D->>A: autorizar(permissão do comando, escopo)
    D->>W: tarefa na fila do escritor
    W->>P: executa no SAVEPOINT da tarefa
    P->>P: valida, baixa estoque, título, lançamento balanceado, outbox
    W->>W: junta as tarefas da janela → 1 COMMIT
    W-->>U: saída (postcard)
    Note over U: o fiscal (NFC-e) segue em fila própria,<br/>transmitida por tarefa em segundo plano
```

- **Autorização no despacho, nunca na tela.** A tela esconde botões por conveniência.
- **Uma transação** cobre venda, estoque, título, razão e outbox. Ou tudo, ou nada.
- **No modo servidor**, o mesmo nome e a mesma carga vão por `POST /v1/e/{empresa}/cmd/{nome}`,
  com a chave de idempotência obrigatória: a retentativa depois de uma resposta perdida não
  vende duas vezes.

## 4. Comandos e consultas (CQRS leve)

Separamos os dois caminhos, mas **sem** event sourcing generalizado e **sem** bancos separados —
essa é a dose de CQRS que se paga:

| | Comandos | Consultas |
|---|---|---|
| Rota | Escritor único, transação, validação de invariantes | Pool de leitores, `query_only=1` |
| Entrada | `enum Comando` tipado, com chave de idempotência | `enum Consulta` tipada + paginação por cursor |
| Saída | Evento(s) de domínio no outbox | Projeção somente leitura, serializada direto para a UI |
| Concorrência | Serializado por natureza (um escritor) | Snapshot MVCC do WAL, sem bloqueio |
| Falha | Rollback total, erro de domínio tipado | Sem efeito colateral |

O event sourcing *existe*, mas restrito ao lugar onde ele é intrinsecamente correto: **o Razão**.
Lançamentos são imutáveis e apenas se acumulam; corrigir é estornar.
Ver [ADR-0005](adr/0005-event-sourcing-restrito-ao-razao.md).

## 5. Portas e adaptadores

As dependências externas entram por trait, com a implementação real e a de teste.

| Porta | Produção | Teste |
|---|---|---|
| `PortaFiscal` (`cardeal-fiscal`) | `sefaz-api` por HTTP; NFS-e nacional direta | `FiscalSimulado` |
| `Transporte` (`cardeal-cliente`) | `TransporteHttp` (reqwest) / `fetch` no WASM | transportes de teste |
| `PortaRazao` (`cardeal-ledger`) | SQLite | — |

Impressora térmica, TEF, bomba e bancos por API **não** têm porta: a impressão é ESC/POS pelo
spooler do Windows no próprio desktop, e o extrato entra por arquivo.

## 6. Modos de implantação

- **Monoposto:** `cardeal-desktop` com o motor no processo; um arquivo `.db` por instalação.
- **Servidor:** `cardeal-server` numa VPS atrás do Cloudflare Tunnel (sem porta aberta), uma base
  SQLite por organização, motores abertos sob demanda (teto e ociosidade configuráveis). O desktop
  e o navegador falam com ele por HTTP. Não há escala horizontal: duas instâncias não dividem uma
  base. Backup periódico (`CARDEAL_BACKUP_MIN`, padrão 60 min).

## 7. Sequência de abertura do motor

1. Abre a base (WAL) e aplica as migrações do núcleo e dos módulos.
2. Constrói o `Despachante` com os módulos de `cardeal-distribuicao` (nome repetido é erro).
3. Liga os recursos: o cofre (chave do arquivo ou de `CARDEAL_CHAVE_SEGREDOS`) e o provedor fiscal.
4. Autentica a sessão; a partir daí, `executar`/`consultar` pelo nome.

## 8. Onde cada preocupação mora

| Preocupação | Lugar único de verdade |
|---|---|
| Aritmética monetária e arredondamento | `cardeal-kernel::dinheiro` |
| Invariante "débito igual a crédito" | `cardeal-ledger::LancamentoBalanceado` |
| Durabilidade e ordem de escrita | `cardeal-storage::Escritor` |
| Quem pode fazer o quê | `cardeal-auth::autorizar` |
| Que módulos existem | `cardeal-distribuicao::modulos` |
| O que cada módulo expõe | `cardeal-modkit::Registro` |
| Cor, espaçamento, tipografia | `cardeal-ui::tokens` |

Se você precisou duplicar uma dessas em dois lugares, a arquitetura foi violada.
