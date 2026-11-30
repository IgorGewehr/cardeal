//! O esquema do módulo de ordens de serviço — as tabelas `os_*`.
//!
//! `docs/modulos/os.md` §13, adaptado à fatia mínima desta primeira versão: sem
//! `os_reincidencia` ainda (fica para `AcionarGarantia`). Declara
//! `depende_de: &["nucleo", "razao"]` — `nucleo_empresa` e `razao_conta` já existem quando
//! estas rodam.

use cardeal_storage::{ConjuntoMigracoes, Migracao, TipoMigracao};

const SQL_ORDEM_E_ITENS: &str = r"
CREATE TABLE os_ordem_servico (
    id                   BLOB PRIMARY KEY,
    empresa              BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    numero               INTEGER NOT NULL,
    cliente              BLOB    NOT NULL,
    equipamento          TEXT    NOT NULL,
    data_abertura        INTEGER NOT NULL,
    tecnico_responsavel  BLOB    NOT NULL,
    estado               TEXT    NOT NULL CHECK (estado IN ('Aberta','EmDiagnostico','AguardandoAprovacao','Aprovada','EmExecucao','Concluida','Faturada','Cancelada','Reprovada')),
    aprovado_por         TEXT,
    garantia_dias        INTEGER NOT NULL DEFAULT 90,
    valor_total          INTEGER NOT NULL DEFAULT 0,
    versao               INTEGER NOT NULL DEFAULT 1,
    UNIQUE (empresa, numero)
) STRICT;
CREATE INDEX os_ordem_estado ON os_ordem_servico(empresa, estado);
CREATE INDEX os_ordem_cliente_equip ON os_ordem_servico(cliente, equipamento);

CREATE TABLE os_laudo_tecnico (
    id                  BLOB PRIMARY KEY,
    ordem_servico       BLOB    NOT NULL REFERENCES os_ordem_servico(id),
    descricao_problema  TEXT    NOT NULL,
    diagnostico         TEXT,
    tecnico             BLOB    NOT NULL,
    criado_em           INTEGER NOT NULL
) STRICT;

CREATE TABLE os_item_peca (
    id                BLOB PRIMARY KEY,
    ordem_servico     BLOB    NOT NULL REFERENCES os_ordem_servico(id),
    produto           BLOB    NOT NULL,
    quantidade        INTEGER NOT NULL,
    preco_unitario    INTEGER NOT NULL,
    custo_unitario    INTEGER NOT NULL DEFAULT 0,
    coberto_garantia  INTEGER NOT NULL DEFAULT 0 CHECK (coberto_garantia IN (0,1)),
    aplicada          INTEGER NOT NULL DEFAULT 0 CHECK (aplicada IN (0,1))
) STRICT;
CREATE INDEX os_item_peca_ordem ON os_item_peca(ordem_servico);

CREATE TABLE os_item_mao_de_obra (
    id             BLOB PRIMARY KEY,
    ordem_servico  BLOB    NOT NULL REFERENCES os_ordem_servico(id),
    descricao      TEXT    NOT NULL,
    valor          INTEGER NOT NULL,
    tecnico        BLOB    NOT NULL,
    horas          INTEGER
) STRICT;
CREATE INDEX os_item_mao_de_obra_ordem ON os_item_mao_de_obra(ordem_servico);
";

const SQL_ITENS_ORCAMENTO: &str = r"
ALTER TABLE os_ordem_servico ADD COLUMN itens_orcamento INTEGER NOT NULL DEFAULT 0;
";

const SQL_APONTAMENTO_TEMPO: &str = r"
CREATE TABLE os_apontamento_tempo (
    id             BLOB PRIMARY KEY,
    ordem_servico  BLOB    NOT NULL REFERENCES os_ordem_servico(id),
    tecnico        BLOB    NOT NULL,
    inicio         INTEGER NOT NULL,
    fim            INTEGER,
    ajustado       INTEGER NOT NULL DEFAULT 0 CHECK (ajustado IN (0,1)),
    motivo_ajuste  TEXT,
    versao         INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX os_apontamento_ordem ON os_apontamento_tempo(ordem_servico);
CREATE INDEX os_apontamento_tecnico_aberto ON os_apontamento_tempo(tecnico, fim);
";

// Migração v4 (2026-09-11): defeito relatado pelo cliente, capturado na recepção — pedido
// explícito do usuário de que abrir OS exija só nome do cliente + este campo. Aditiva:
// `DEFAULT ''` preenche as linhas existentes sem quebrar o banco local já em uso. Não
// alteramos/removemos `os_laudo_tecnico.descricao_problema` — mesma cautela: uma DROP COLUMN
// arrisca a base de produção do usuário sem necessidade real (o campo só deixa de ser a fonte
// de verdade do relato do cliente, sem causar dano ficando onde está).
const SQL_DEFEITO_RELATADO: &str = r"
ALTER TABLE os_ordem_servico ADD COLUMN defeito_relatado TEXT NOT NULL DEFAULT '';
";

// Migração v5 (2026-09-13): rastreabilidade de peça aplicada e estorno em cancelamento —
// `docs/modulos/os.md` §11 regra 5 ("peça já aplicada precisa de estorno explícito"), que
// antes não tinha como ser cumprida: `AplicarPeca` nunca gravava o local de onde a peça saiu,
// então `CancelarOrdemServico` não tinha para onde devolver. `local`/`lote` ficam `NULL` até
// `AplicarPeca` preenchê-los; peças aplicadas antes desta migração (`local` `NULL`) não podem
// ser estornadas automaticamente — o cancelamento sinaliza isso no retorno do comando, para
// correção manual. Aditiva: nenhuma coluna existente muda.
const SQL_RASTREABILIDADE_E_ESTORNO_DE_PECA: &str = r"
ALTER TABLE os_item_peca ADD COLUMN local BLOB;
ALTER TABLE os_item_peca ADD COLUMN lote BLOB;
ALTER TABLE os_item_peca ADD COLUMN estornada INTEGER NOT NULL DEFAULT 0 CHECK (estornada IN (0,1));
";

// Migração v6 (2026-09-25): ficha de entrada — previsão de entrega (para a lista mostrar o
// que está atrasado), nº de série/IMEI e acessórios/condição na recepção. Aditiva, com
// DEFAULT: as OS existentes ficam sem previsão e com os textos vazios.
const SQL_FICHA_ENTRADA: &str = r"
ALTER TABLE os_ordem_servico ADD COLUMN previsao_entrega INTEGER;
ALTER TABLE os_ordem_servico ADD COLUMN numero_serie TEXT NOT NULL DEFAULT '';
ALTER TABLE os_ordem_servico ADD COLUMN acessorios TEXT NOT NULL DEFAULT '';
";

// Migração v7 (2026-09-25): linha do tempo da OS — cada mudança de estado com quem e
// quando, gravada pelo próprio `RepositorioOs` (inserir/atualizar), então nenhum comando
// precisa lembrar de registrar. OS anteriores a esta migração começam o histórico vazio; a
// tela usa a data de abertura da própria OS como primeiro passo.
const SQL_HISTORICO: &str = r"
CREATE TABLE os_historico (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    ordem_servico BLOB    NOT NULL REFERENCES os_ordem_servico(id),
    momento       INTEGER NOT NULL,
    usuario       BLOB    NOT NULL,
    estado        TEXT    NOT NULL
) STRICT;
CREATE INDEX os_historico_ordem ON os_historico(ordem_servico, id);
";

// Migração v8 (2026-09-25): peça sob encomenda — de quem foi pedida, por quanto e quando
// chega. Aditiva: peças existentes ficam sem encomenda (`encomendada_em` NULL).
const SQL_ENCOMENDA: &str = r"
ALTER TABLE os_item_peca ADD COLUMN encomenda_fornecedor TEXT;
ALTER TABLE os_item_peca ADD COLUMN encomenda_custo INTEGER;
ALTER TABLE os_item_peca ADD COLUMN encomenda_previsao INTEGER;
ALTER TABLE os_item_peca ADD COLUMN encomendada_em INTEGER;
";

// Migração v10 (2026-11-18): a encomenda feita por um pedido de compra guarda o pedido — a peça
// chega pela nota dele, reservada para a OS, e o "Chegou" (que lançaria entrada e conta de novo)
// não vale para ela.
const SQL_ENCOMENDA_PELO_PEDIDO: &str = r"
ALTER TABLE os_item_peca ADD COLUMN encomenda_pedido BLOB;
CREATE INDEX os_item_peca_encomenda_pedido ON os_item_peca(encomenda_pedido)
    WHERE encomenda_pedido IS NOT NULL;
";

// Migração v9 (2026-10-13): o custo-hora da equipe técnica (o técnico é o usuário; o técnico
// vazio guarda o padrão da oficina) — o que faltava para a mão de obra entrar nas margens.
const SQL_CUSTO_HORA: &str = r"
CREATE TABLE os_custo_hora (
    empresa        BLOB    NOT NULL,
    tecnico        BLOB    NOT NULL,
    custo          INTEGER NOT NULL CHECK (custo > 0),
    atualizado_em  INTEGER NOT NULL,
    PRIMARY KEY (empresa, tecnico)
) STRICT, WITHOUT ROWID;
";

/// Os custos internos da OS (`crate::custo_interno`): o que a OS custou e o cliente não vê.
const SQL_CUSTO_INTERNO: &str = "
CREATE TABLE os_custo_interno (
    id             BLOB    PRIMARY KEY,
    empresa        BLOB    NOT NULL,
    ordem_servico  BLOB    NOT NULL REFERENCES os_ordem_servico(id),
    categoria      TEXT    NOT NULL,
    descricao      TEXT    NOT NULL,
    valor          INTEGER NOT NULL CHECK (valor > 0),
    data           INTEGER NOT NULL,
    criado_em      INTEGER NOT NULL,
    criado_por     BLOB    NOT NULL
) STRICT;
CREATE INDEX os_custo_interno_ordem ON os_custo_interno (ordem_servico);
";

/// A garantia da OS faturada (`crate::garantia`): os atendimentos, as peças trocadas, as
/// devoluções ao fornecedor e os custos extras (estes no próprio `os_custo_interno`).
const SQL_GARANTIA: &str = "
CREATE TABLE os_garantia (
    id                BLOB    PRIMARY KEY,
    empresa           BLOB    NOT NULL,
    ordem_servico     BLOB    NOT NULL REFERENCES os_ordem_servico(id),
    sequencia         INTEGER NOT NULL CHECK (sequencia > 0),
    motivo            TEXT    NOT NULL,
    acionada_em       INTEGER NOT NULL,
    vencia_em         INTEGER,
    dentro_do_prazo   INTEGER NOT NULL CHECK (dentro_do_prazo IN (0,1)),
    previsao_entrega  INTEGER,
    estado            TEXT    NOT NULL CHECK (estado IN ('EmAndamento','Encerrada')),
    encerrada_em      INTEGER,
    nova_garantia_ate INTEGER,
    criado_em         INTEGER NOT NULL,
    criado_por        BLOB    NOT NULL,
    UNIQUE (ordem_servico, sequencia)
) STRICT;
CREATE INDEX os_garantia_ordem ON os_garantia (ordem_servico);
CREATE UNIQUE INDEX os_garantia_uma_aberta ON os_garantia (ordem_servico)
    WHERE estado = 'EmAndamento';

CREATE TABLE os_garantia_peca (
    id          BLOB    PRIMARY KEY,
    empresa     BLOB    NOT NULL,
    garantia    BLOB    NOT NULL REFERENCES os_garantia(id),
    produto     BLOB    NOT NULL,
    descricao   TEXT    NOT NULL,
    quantidade  INTEGER NOT NULL CHECK (quantidade > 0),
    custo       INTEGER NOT NULL CHECK (custo >= 0),
    local       BLOB    NOT NULL,
    data        INTEGER NOT NULL,
    lancamento  BLOB,
    estornada   INTEGER NOT NULL DEFAULT 0 CHECK (estornada IN (0,1)),
    criado_em   INTEGER NOT NULL,
    criado_por  BLOB    NOT NULL
) STRICT;
CREATE INDEX os_garantia_peca_garantia ON os_garantia_peca (garantia);

CREATE TABLE os_garantia_devolucao (
    id                BLOB    PRIMARY KEY,
    empresa           BLOB    NOT NULL,
    garantia          BLOB    NOT NULL REFERENCES os_garantia(id),
    ordem_servico     BLOB    NOT NULL REFERENCES os_ordem_servico(id),
    descricao         TEXT    NOT NULL,
    produto           BLOB,
    quantidade        INTEGER NOT NULL CHECK (quantidade > 0),
    fornecedor        BLOB,
    valor_peca        INTEGER NOT NULL CHECK (valor_peca >= 0),
    enviada_em        INTEGER NOT NULL,
    situacao          TEXT    NOT NULL CHECK (situacao IN ('Aguardando','Aceita','Recusada')),
    forma             TEXT,
    valor_recuperado  INTEGER,
    respondida_em     INTEGER,
    observacao        TEXT    NOT NULL DEFAULT '',
    lancamento        BLOB,
    criado_em         INTEGER NOT NULL,
    criado_por        BLOB    NOT NULL
) STRICT;
CREATE INDEX os_garantia_devolucao_garantia ON os_garantia_devolucao (garantia);
CREATE INDEX os_garantia_devolucao_ordem ON os_garantia_devolucao (ordem_servico);

ALTER TABLE os_custo_interno ADD COLUMN garantia BLOB;
";

const MIGRACOES: &[Migracao] = &[
    Migracao {
        versao: 1,
        nome: "os_ordem_laudo_itens",
        sql: SQL_ORDEM_E_ITENS,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 2,
        nome: "os_ordem_itens_orcamento",
        sql: SQL_ITENS_ORCAMENTO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 3,
        nome: "os_apontamento_tempo",
        sql: SQL_APONTAMENTO_TEMPO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 4,
        nome: "os_defeito_relatado",
        sql: SQL_DEFEITO_RELATADO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 5,
        nome: "os_item_peca_rastreabilidade_e_estorno",
        sql: SQL_RASTREABILIDADE_E_ESTORNO_DE_PECA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 6,
        nome: "os_ficha_entrada",
        sql: SQL_FICHA_ENTRADA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 7,
        nome: "os_historico",
        sql: SQL_HISTORICO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 8,
        nome: "os_item_peca_encomenda",
        sql: SQL_ENCOMENDA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 9,
        nome: "os_custo_hora",
        sql: SQL_CUSTO_HORA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 10,
        nome: "os_item_peca_encomenda_pedido",
        sql: SQL_ENCOMENDA_PELO_PEDIDO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 11,
        nome: "os_custo_interno",
        sql: SQL_CUSTO_INTERNO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 12,
        nome: "os_garantia",
        sql: SQL_GARANTIA,
        tipo: TipoMigracao::Esquema,
    },
];

/// O conjunto de migrações do módulo de ordens de serviço.
#[must_use]
pub fn conjunto() -> ConjuntoMigracoes {
    ConjuntoMigracoes {
        modulo: "os",
        depende_de: &["nucleo", "razao"],
        migracoes: MIGRACOES,
    }
}
