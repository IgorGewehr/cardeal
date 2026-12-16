//! O esquema do módulo financeiro — as tabelas `financeiro_*`.
//!
//! `docs/06-modelo-de-dados.md` §1 (convenções) e `docs/modulos/financeiro.md` §3. Declara
//! `depende_de: &["nucleo", "razao"]` — `nucleo_empresa` e `razao_conta` já existem quando
//! estas rodam.

use cardeal_storage::{ConjuntoMigracoes, Migracao, TipoMigracao};

const SQL_TITULOS: &str = r"
CREATE TABLE financeiro_titulo (
    id               BLOB PRIMARY KEY,
    empresa          BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    especie          TEXT    NOT NULL CHECK (especie IN ('Receber','Pagar')),
    contraparte_tipo TEXT    NOT NULL CHECK (contraparte_tipo IN ('Cliente','Fornecedor','Funcionario','Socio','Outro')),
    contraparte_id   BLOB    NOT NULL,
    origem_modulo    TEXT    NOT NULL,
    origem_id        BLOB,
    emissao          INTEGER NOT NULL,
    valor_original   INTEGER NOT NULL,
    forma_cobranca   TEXT    NOT NULL,
    centro_custo     BLOB,
    observacao       TEXT,
    cancelado_em     INTEGER,
    versao           INTEGER NOT NULL DEFAULT 1,
    criado_em        INTEGER NOT NULL,
    criado_por       BLOB    NOT NULL
) STRICT;
CREATE INDEX financeiro_titulo_contraparte
    ON financeiro_titulo(empresa, contraparte_tipo, contraparte_id);

CREATE TABLE financeiro_parcela (
    id             BLOB PRIMARY KEY,
    empresa        BLOB    NOT NULL,
    titulo         BLOB    NOT NULL REFERENCES financeiro_titulo(id),
    numero         INTEGER NOT NULL,
    vencimento     INTEGER NOT NULL,
    valor          INTEGER NOT NULL,
    estado         TEXT    NOT NULL CHECK (estado IN ('Aberta','Parcial','Quitada','Cancelada','Renegociada')),
    valor_baixado  INTEGER NOT NULL DEFAULT 0,
    lancamento     BLOB,
    nosso_numero   TEXT,
    politica_juros TEXT    NOT NULL CHECK (politica_juros IN ('Nenhum','SimplesDiario','SimplesMensal')),
    taxa_juros     INTEGER,
    multa          INTEGER,
    desconto_ate   INTEGER,
    desconto_valor INTEGER,
    versao         INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX financeiro_parcela_titulo ON financeiro_parcela(titulo, numero);
CREATE INDEX financeiro_parcela_vencendo
    ON financeiro_parcela(empresa, vencimento) WHERE estado IN ('Aberta','Parcial');

CREATE TABLE financeiro_baixa (
    id             BLOB PRIMARY KEY,
    empresa        BLOB    NOT NULL,
    parcela        BLOB    NOT NULL REFERENCES financeiro_parcela(id),
    data           INTEGER NOT NULL,
    valor_recebido INTEGER NOT NULL,
    principal      INTEGER NOT NULL,
    juros          INTEGER NOT NULL,
    multa          INTEGER NOT NULL,
    desconto       INTEGER NOT NULL,
    lancamento     BLOB    NOT NULL,
    estornada_em   INTEGER,
    criado_em      INTEGER NOT NULL,
    criado_por     BLOB    NOT NULL
) STRICT;
CREATE INDEX financeiro_baixa_parcela ON financeiro_baixa(parcela, data);
";

const SQL_CAIXA: &str = r"
CREATE TABLE financeiro_caixa (
    id               BLOB PRIMARY KEY,
    empresa          BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    nome             TEXT    NOT NULL,
    local_operacao   BLOB,
    conta_razao      BLOB    NOT NULL,
    permite_negativo INTEGER NOT NULL DEFAULT 0 CHECK (permite_negativo IN (0,1)),
    ativo            INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0,1)),
    versao           INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX financeiro_caixa_empresa ON financeiro_caixa(empresa) WHERE ativo = 1;

CREATE TABLE financeiro_sessao_caixa (
    id             BLOB PRIMARY KEY,
    empresa        BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    caixa          BLOB    NOT NULL REFERENCES financeiro_caixa(id),
    operador       BLOB    NOT NULL,
    dispositivo    BLOB    NOT NULL,
    abertura       INTEGER NOT NULL,
    fechamento     INTEGER,
    valor_abertura INTEGER NOT NULL,
    valor_esperado INTEGER,
    valor_contado  INTEGER,
    quebra         INTEGER,
    estado         TEXT    NOT NULL CHECK (estado IN ('Aberta','Fechada','Auditada')),
    versao         INTEGER NOT NULL DEFAULT 1
) STRICT;
-- Só pode haver uma sessão Aberta por caixa — reforça em SQL a regra que `AbrirCaixa` já
-- checa na aplicação (`docs/modulos/financeiro.md` §5, erro `CaixaJaAberto`).
CREATE UNIQUE INDEX financeiro_sessao_caixa_uma_aberta
    ON financeiro_sessao_caixa(caixa) WHERE estado = 'Aberta';

CREATE TABLE financeiro_movimento_caixa (
    id              BLOB PRIMARY KEY,
    empresa         BLOB    NOT NULL,
    sessao          BLOB    NOT NULL REFERENCES financeiro_sessao_caixa(id),
    tipo            TEXT    NOT NULL CHECK (tipo IN ('Suprimento','Sangria','Venda','Recebimento','Pagamento','QuebraCaixa')),
    valor           INTEGER NOT NULL,
    forma_pagamento BLOB,
    lancamento      BLOB    NOT NULL,
    motivo          TEXT,
    criado_em       INTEGER NOT NULL,
    criado_por      BLOB    NOT NULL
) STRICT;
CREATE INDEX financeiro_movimento_caixa_sessao ON financeiro_movimento_caixa(sessao, criado_em);
";

const SQL_CATEGORIA_E_RECORRENCIA: &str = r"
CREATE TABLE financeiro_categoria (
    id      BLOB PRIMARY KEY,
    empresa BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    nome    TEXT    NOT NULL,
    especie TEXT    CHECK (especie IN ('Receber','Pagar')),
    ativa   INTEGER NOT NULL DEFAULT 1 CHECK (ativa IN (0,1))
) STRICT;
CREATE UNIQUE INDEX financeiro_categoria_nome_ativa
    ON financeiro_categoria(empresa, nome) WHERE ativa = 1;

CREATE TABLE financeiro_recorrencia (
    id                        BLOB PRIMARY KEY,
    empresa                   BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    descricao                 TEXT    NOT NULL,
    especie                   TEXT    NOT NULL CHECK (especie IN ('Receber','Pagar')),
    contraparte_tipo          TEXT    NOT NULL CHECK (contraparte_tipo IN ('Cliente','Fornecedor','Funcionario','Socio','Outro')),
    contraparte_id            BLOB    NOT NULL,
    tipo_valor                TEXT    NOT NULL CHECK (tipo_valor IN ('Fixo','Indexado','Variavel')),
    valor_fixo                INTEGER,
    indice                    TEXT,
    media_ultimos_n           INTEGER,
    periodicidade             TEXT    NOT NULL CHECK (periodicidade IN ('Mensal','Semanal','Anual','Personalizada')),
    dia_referencia            INTEGER,
    expressao_cron            TEXT,
    inicio                    INTEGER NOT NULL,
    fim                       INTEGER,
    conta_contrapartida       BLOB    NOT NULL,
    centro_custo              BLOB,
    categoria                 BLOB    REFERENCES financeiro_categoria(id),
    antecedencia_geracao_dias INTEGER NOT NULL,
    ativa                     INTEGER NOT NULL DEFAULT 1 CHECK (ativa IN (0,1)),
    versao                    INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE INDEX financeiro_recorrencia_empresa_ativa
    ON financeiro_recorrencia(empresa) WHERE ativa = 1;

ALTER TABLE financeiro_titulo ADD COLUMN categoria BLOB REFERENCES financeiro_categoria(id);
";

// `titulo_da_origem` (`consultas.rs`) filtra por `empresa, origem_modulo, origem_id` a cada
// abertura de tela de OS/compra faturada — sem índice, isso varria `financeiro_titulo`
// inteira. As duas colunas de correlação nunca tinham índice próprio (só `origem_modulo`
// entrava, de graça, no índice de contraparte, que não ajuda essa busca).
const SQL_INDICE_ORIGEM: &str = r"
CREATE INDEX financeiro_titulo_origem
    ON financeiro_titulo(empresa, origem_modulo, origem_id);
";

// Finanças pessoais do usuário (a chave "Pessoal" do Financeiro): fora do Razão e dos
// títulos da empresa, privadas por `usuario`. Tabela nova, sem FK de outras apontando para ela.
const SQL_PESSOAL: &str = r"
CREATE TABLE financeiro_pessoal (
    id         BLOB PRIMARY KEY,
    empresa    BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    usuario    BLOB    NOT NULL,
    grupo      BLOB    NOT NULL,
    tipo       TEXT    NOT NULL CHECK (tipo IN ('Receita','Despesa')),
    descricao  TEXT    NOT NULL,
    categoria  TEXT    NOT NULL,
    valor      INTEGER NOT NULL,
    vencimento INTEGER NOT NULL,
    parcela    INTEGER NOT NULL,
    parcelas   INTEGER NOT NULL,
    cartao     TEXT,
    pago_em    INTEGER,
    criado_em  INTEGER NOT NULL
) STRICT;
CREATE INDEX financeiro_pessoal_usuario_venc
    ON financeiro_pessoal(empresa, usuario, vencimento);
CREATE INDEX financeiro_pessoal_grupo ON financeiro_pessoal(grupo);
";

/// A listagem paginada de parcelas ordena por `(vencimento, id)` em qualquer estado.
// Migração v7 (2026-10-09): a categoria pode apontar uma conta do plano. Lançar um título com
// categoria vinculada posta a receita/despesa **nessa** conta (e a DRE separa aluguel de
// energia de pró-labore), em vez da conta genérica do papel. Nula = comportamento de sempre.
const SQL_CATEGORIA_CONTA: &str = r"
ALTER TABLE financeiro_categoria ADD COLUMN conta BLOB;
";

// Migração v8 (2026-10-09): conciliação bancária. `financeiro_extrato` é o arquivo importado e
// `financeiro_item_extrato` cada linha dele; a identidade da linha no banco (`fitid`) é única por
// conta, então reimportar um período que se sobrepõe nunca duplica. `baixa` guarda com qual baixa
// (já feita ou criada na conciliação) a linha foi casada.
const SQL_CONCILIACAO: &str = r"
CREATE TABLE financeiro_extrato (
    id            BLOB PRIMARY KEY,
    empresa       BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    conta         BLOB    NOT NULL,
    arquivo       TEXT    NOT NULL,
    formato       TEXT    NOT NULL CHECK (formato IN ('Ofx','Csv')),
    importado_em  INTEGER NOT NULL,
    importado_por BLOB    NOT NULL,
    itens         INTEGER NOT NULL
) STRICT;

CREATE TABLE financeiro_item_extrato (
    id        BLOB PRIMARY KEY,
    extrato   BLOB    NOT NULL REFERENCES financeiro_extrato(id),
    empresa   BLOB    NOT NULL,
    conta     BLOB    NOT NULL,
    fitid     TEXT    NOT NULL,
    data      INTEGER NOT NULL,
    descricao TEXT    NOT NULL,
    documento TEXT,
    valor     INTEGER NOT NULL,
    estado    TEXT    NOT NULL CHECK (estado IN ('Pendente','Conciliado','Ignorado')),
    baixa     BLOB,
    UNIQUE (empresa, conta, fitid)
) STRICT;
CREATE INDEX financeiro_item_extrato_conta
    ON financeiro_item_extrato(empresa, conta, estado, data);
";

// Migração v9 (2026-10-14): o saldo que o banco informa, por conta e data — lido do OFX
// (`LEDGERBAL`) na importação ou digitado. É o lado "banco" da conferência banco × sistema.
const SQL_SALDO_BANCO: &str = r"
CREATE TABLE financeiro_saldo_banco (
    empresa       BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    conta         BLOB    NOT NULL,
    data          INTEGER NOT NULL,
    saldo         INTEGER NOT NULL,
    origem        TEXT    NOT NULL CHECK (origem IN ('Extrato','Digitado')),
    informado_em  INTEGER NOT NULL,
    informado_por BLOB    NOT NULL,
    PRIMARY KEY (empresa, conta, data)
) STRICT;
";

// Migração v10 (2026-10-14): a linha do extrato pode casar com qualquer lançamento realizado da
// conta, não só com uma baixa — depósito do caixa no banco, transferência, compensação de
// cheque. `lancamento` guarda esse lançamento (a `baixa` continua para os casamentos com baixa).
const SQL_ITEM_EXTRATO_LANCAMENTO: &str = r"
ALTER TABLE financeiro_item_extrato ADD COLUMN lancamento BLOB;
";

// Migração v11 (2026-10-14): a carteira de cheques recebidos. O mesmo cheque não entra duas vezes
// enquanto não for devolvido (devolvido por falta de fundos pode ser reapresentado).
const SQL_CHEQUE: &str = r"
CREATE TABLE financeiro_cheque (
    id                     BLOB PRIMARY KEY,
    empresa                BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    parcela                BLOB    NOT NULL REFERENCES financeiro_parcela(id),
    baixa                  BLOB    NOT NULL REFERENCES financeiro_baixa(id),
    banco                  TEXT    NOT NULL,
    agencia                TEXT    NOT NULL,
    conta                  TEXT    NOT NULL,
    numero                 TEXT    NOT NULL,
    emitente               TEXT    NOT NULL,
    documento_emitente     TEXT,
    valor                  INTEGER NOT NULL,
    recebido_em            INTEGER NOT NULL,
    bom_para               INTEGER NOT NULL,
    estado                 TEXT    NOT NULL CHECK (estado IN ('EmCarteira','Compensado','Devolvido')),
    conta_deposito         BLOB,
    compensado_em          INTEGER,
    lancamento_compensacao BLOB,
    devolvido_em           INTEGER,
    alinea                 INTEGER,
    motivo                 TEXT,
    criado_em              INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX financeiro_cheque_unico
    ON financeiro_cheque(empresa, banco, agencia, conta, numero) WHERE estado <> 'Devolvido';
CREATE INDEX financeiro_cheque_carteira ON financeiro_cheque(empresa, estado, bom_para);
";

// Migração v12 (2026-10-14): a régua de cobrança (as etapas da empresa; sem etapas, vale a
// padrão) e o registro do que já foi enviado ou pulado, por parcela e etapa — cada etapa sai uma
// vez por parcela.
const SQL_REGUA: &str = r"
CREATE TABLE financeiro_regua_etapa (
    empresa  BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    dias     INTEGER NOT NULL,
    nome     TEXT    NOT NULL,
    mensagem TEXT    NOT NULL,
    PRIMARY KEY (empresa, dias)
) STRICT;
CREATE TABLE financeiro_cobranca_registro (
    empresa    BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    parcela    BLOB    NOT NULL REFERENCES financeiro_parcela(id),
    etapa_dias INTEGER NOT NULL,
    situacao   TEXT    NOT NULL CHECK (situacao IN ('Enviada','Pulada')),
    em         INTEGER NOT NULL,
    por        BLOB    NOT NULL,
    PRIMARY KEY (parcela, etapa_dias)
) STRICT;
CREATE INDEX financeiro_cobranca_registro_empresa ON financeiro_cobranca_registro(empresa);
";

const SQL_LISTA_PAGINADA: &str = r"
CREATE INDEX financeiro_parcela_lista ON financeiro_parcela(empresa, vencimento, id);
";

// Migração v13 (2026-10-15): transferência entre contas do Disponível (caixa → banco, banco →
// banco). O dinheiro anda pelo Razão (D destino / C origem); a linha aqui é para listar e
// cancelar (o cancelamento estorna o lançamento, nunca apaga).
const SQL_TRANSFERENCIA: &str = r"
CREATE TABLE financeiro_transferencia (
    id                  BLOB PRIMARY KEY,
    empresa             BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    origem              BLOB    NOT NULL,
    destino             BLOB    NOT NULL,
    valor               INTEGER NOT NULL CHECK (valor > 0),
    data                INTEGER NOT NULL,
    observacao          TEXT,
    lancamento          BLOB    NOT NULL,
    criado_em           INTEGER NOT NULL,
    criado_por          BLOB    NOT NULL,
    cancelada_em        INTEGER,
    motivo_cancelamento TEXT
) STRICT;
CREATE INDEX financeiro_transferencia_empresa ON financeiro_transferencia(empresa, data);
";

const MIGRACOES: &[Migracao] = &[
    Migracao {
        versao: 1,
        nome: "financeiro_titulos_e_baixas",
        sql: SQL_TITULOS,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 2,
        nome: "financeiro_caixa",
        sql: SQL_CAIXA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 3,
        nome: "financeiro_categoria_e_recorrencia",
        sql: SQL_CATEGORIA_E_RECORRENCIA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 4,
        nome: "financeiro_indice_origem",
        sql: SQL_INDICE_ORIGEM,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 5,
        nome: "financeiro_pessoal",
        sql: SQL_PESSOAL,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 6,
        nome: "financeiro_lista_paginada",
        sql: SQL_LISTA_PAGINADA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 7,
        nome: "financeiro_categoria_conta",
        sql: SQL_CATEGORIA_CONTA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 8,
        nome: "financeiro_conciliacao",
        sql: SQL_CONCILIACAO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 9,
        nome: "financeiro_saldo_banco",
        sql: SQL_SALDO_BANCO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 10,
        nome: "financeiro_item_extrato_lancamento",
        sql: SQL_ITEM_EXTRATO_LANCAMENTO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 11,
        nome: "financeiro_cheque",
        sql: SQL_CHEQUE,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 12,
        nome: "financeiro_regua_de_cobranca",
        sql: SQL_REGUA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 13,
        nome: "financeiro_transferencia",
        sql: SQL_TRANSFERENCIA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 14,
        nome: "financeiro_orcamento",
        sql: SQL_ORCAMENTO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 15,
        nome: "financeiro_portal_do_contador",
        sql: SQL_CONTADOR,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 16,
        nome: "financeiro_orcamento_pelo_caixa",
        sql: SQL_ORCAMENTO_PELO_CAIXA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 17,
        nome: "financeiro_categoria_das_receitas_de_origem",
        sql: SQL_CATEGORIA_DAS_RECEITAS,
        tipo: TipoMigracao::Dados,
    },
    Migracao {
        versao: 18,
        nome: "financeiro_dados_da_conta_bancaria",
        sql: SQL_DADOS_CONTA_BANCARIA,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 19,
        nome: "financeiro_aprovacao_de_pagamento",
        sql: SQL_APROVACAO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 20,
        nome: "financeiro_centro_de_custo",
        sql: SQL_CENTRO_DE_CUSTO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 21,
        nome: "financeiro_plano_financeiro",
        sql: SQL_PLANO_FINANCEIRO,
        tipo: TipoMigracao::Esquema,
    },
    Migracao {
        versao: 22,
        nome: "financeiro_recorrencia_intervalo",
        sql: "ALTER TABLE financeiro_recorrencia
              ADD COLUMN intervalo_meses INTEGER NOT NULL DEFAULT 1;",
        tipo: TipoMigracao::Esquema,
    },
];

/// v21: o código de cada categoria no plano de contas financeiro (`plano_financeiro/`), que é
/// também a linha dela no DFC. Preenchido por `garantir_padrao_do_plano`, não aqui.
const SQL_PLANO_FINANCEIRO: &str = "
ALTER TABLE financeiro_categoria ADD COLUMN codigo_plano TEXT;
";

/// v20: o cadastro de centros de custo (`centro_custo.rs`) — "Administrativo", "Fábrica",
/// "Logística". O título e a recorrência já guardavam `centro_custo`; faltava de onde escolher.
/// O nome é único entre os ativos de cada empresa, sem diferenciar maiúsculas (desativado, o
/// nome pode ser usado de novo).
const SQL_CENTRO_DE_CUSTO: &str = "
CREATE TABLE financeiro_centro_custo (
    id      BLOB    NOT NULL PRIMARY KEY,
    empresa BLOB    NOT NULL,
    nome    TEXT    NOT NULL,
    ativo   INTEGER NOT NULL DEFAULT 1 CHECK (ativo IN (0,1))
) STRICT, WITHOUT ROWID;
CREATE UNIQUE INDEX financeiro_centro_custo_nome
    ON financeiro_centro_custo(empresa, nome COLLATE NOCASE) WHERE ativo = 1;
";

/// v19: a aprovação de pagamento acima de um limite (`aprovacao.rs`): o limite da empresa e a
/// decisão (aprovada/rejeitada) de cada conta a pagar. Conta sem linha e acima do limite está
/// pendente.
const SQL_APROVACAO: &str = "
CREATE TABLE financeiro_aprovacao_limite (
    empresa BLOB    NOT NULL PRIMARY KEY,
    limite  INTEGER NOT NULL CHECK (limite > 0)
) STRICT, WITHOUT ROWID;
CREATE TABLE financeiro_aprovacao (
    titulo       BLOB    NOT NULL PRIMARY KEY REFERENCES financeiro_titulo(id),
    empresa      BLOB    NOT NULL,
    estado       TEXT    NOT NULL CHECK (estado IN ('Aprovada','Rejeitada')),
    comentario   TEXT    NOT NULL DEFAULT '',
    decidido_por BLOB    NOT NULL,
    decidido_em  INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
";

/// v18: o tipo (corrente, poupança, investimento, caixa físico), o banco, a agência e o número
/// de cada conta do Disponível (`comandos/dados_conta_bancaria.rs`). Conta sem linha tem o tipo
/// deduzido do papel.
const SQL_DADOS_CONTA_BANCARIA: &str = "
CREATE TABLE financeiro_conta_bancaria_dados (
    empresa BLOB NOT NULL,
    conta   BLOB NOT NULL PRIMARY KEY,
    tipo    TEXT NOT NULL CHECK (tipo IN ('Corrente','Poupanca','Investimento','CaixaFisico')),
    banco   TEXT NOT NULL DEFAULT '',
    agencia TEXT NOT NULL DEFAULT '',
    numero  TEXT NOT NULL DEFAULT ''
) STRICT, WITHOUT ROWID;
";

/// v17: as contas a receber que nasceram de uma OS, de um pedido ou do PDV sem categoria ganham
/// a da receita que elas são (`repositorio::categoria_padrao_da_origem`, o mesmo critério dos
/// títulos novos): OS → a categoria ligada à conta de receita de serviços; venda e PDV → à de
/// vendas. Empresa sem essa categoria fica como estava.
const SQL_CATEGORIA_DAS_RECEITAS: &str = "
UPDATE financeiro_titulo SET categoria = (
    SELECT c.id FROM financeiro_categoria c JOIN razao_conta r ON r.id = c.conta
    WHERE c.empresa = financeiro_titulo.empresa AND c.ativa = 1
      AND (c.especie = 'Receber' OR c.especie IS NULL)
      AND r.ativa = 1 AND r.tipo = 'Analitica'
      AND r.papel_padrao = CASE financeiro_titulo.origem_modulo
                               WHEN 'os' THEN 'ReceitaServicos' ELSE 'ReceitaVendas' END
    ORDER BY LENGTH(r.codigo), r.codigo, c.nome LIMIT 1)
WHERE categoria IS NULL AND especie = 'Receber' AND origem_modulo IN ('os', 'vendas', 'pdv');
";

/// v15: o Portal do Contador (`contador.rs`) — o código de cada conta no sistema do contador
/// (DE/PARA) e os apontamentos entre o contador e a empresa (competência em AAAAMM).
const SQL_CONTADOR: &str = "
CREATE TABLE financeiro_de_para (
    empresa BLOB NOT NULL REFERENCES nucleo_empresa(id),
    conta   BLOB NOT NULL REFERENCES razao_conta(id),
    externo TEXT NOT NULL,
    PRIMARY KEY (empresa, conta)
) STRICT, WITHOUT ROWID;
CREATE TABLE financeiro_apontamento (
    id             BLOB PRIMARY KEY,
    empresa        BLOB    NOT NULL REFERENCES nucleo_empresa(id),
    competencia    INTEGER NOT NULL,
    texto          TEXT    NOT NULL,
    autor          BLOB    NOT NULL,
    criado_em      INTEGER NOT NULL,
    estado         TEXT    NOT NULL CHECK (estado IN ('Aberto','Respondido','Resolvido')),
    resposta       TEXT,
    respondido_por BLOB,
    respondido_em  INTEGER,
    resolvido_em   INTEGER
) STRICT;
CREATE INDEX financeiro_apontamento_empresa ON financeiro_apontamento(empresa, estado, criado_em);
";

/// v14: o orçamento por conta do resultado e mês (`orcamento.rs`). O valor é positivo, no
/// sentido em que a conta se comporta (a receita vendida, a despesa gasta); mês sem orçamento
/// não tem linha.
const SQL_ORCAMENTO: &str = "
CREATE TABLE financeiro_orcamento (
    empresa     BLOB    NOT NULL,
    conta       BLOB    NOT NULL,
    competencia INTEGER NOT NULL,
    valor       INTEGER NOT NULL CHECK (valor > 0),
    PRIMARY KEY (empresa, conta, competencia)
) STRICT, WITHOUT ROWID;
CREATE INDEX financeiro_orcamento_mes ON financeiro_orcamento(empresa, competencia);
";

/// v16: o orçamento também pelo caixa (compras, investimentos, financiamentos — `orcamento.rs`):
/// a parcela paga de um empréstimo se orça negativa, então o valor só não pode ser zero (mês sem
/// orçamento continua sem linha). O SQLite não altera um `CHECK`: a tabela é refeita.
const SQL_ORCAMENTO_PELO_CAIXA: &str = "
CREATE TABLE financeiro_orcamento_v16 (
    empresa     BLOB    NOT NULL,
    conta       BLOB    NOT NULL,
    competencia INTEGER NOT NULL,
    valor       INTEGER NOT NULL CHECK (valor <> 0),
    PRIMARY KEY (empresa, conta, competencia)
) STRICT, WITHOUT ROWID;
INSERT INTO financeiro_orcamento_v16 (empresa, conta, competencia, valor)
SELECT empresa, conta, competencia, valor FROM financeiro_orcamento;
DROP TABLE financeiro_orcamento;
ALTER TABLE financeiro_orcamento_v16 RENAME TO financeiro_orcamento;
CREATE INDEX financeiro_orcamento_mes ON financeiro_orcamento(empresa, competencia);
";

/// O conjunto de migrações do módulo financeiro.
#[must_use]
pub fn conjunto() -> ConjuntoMigracoes {
    ConjuntoMigracoes {
        modulo: "financeiro",
        depende_de: &["nucleo", "razao"],
        migracoes: MIGRACOES,
    }
}
