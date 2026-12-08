# Motor Fiscal por Operações — especificação dos parceiros (5/dez/2026)

Transcrição do PDF ao lado (`2026-12-05-motor-fiscal-por-operacoes.pdf`), de André. É o alvo
final do fiscal: o que já foi feito e o que falta está em
`docs/superpowers/specs/2026-12-08-motor-fiscal-operacoes-cfop-design.md` §7.

```text
lunno — Motor Fiscal por Operações (Especificação)
Dec 5, 2026 · @André

Resumo e recomendação
Recomendação: adotar o modelo de Operações + Regras Fiscais, com três melhorias. O usuário nunca
digita CFOP ou CST: escolhe "Venda", o cliente e os produtos, e o lunno resolve toda a tributação
sozinho.

Esse é o padrão dos ERPs maduros, e funciona. O que torna o lunno diferente é como ele é montado:

    1. Regras por tributo, não figuras fechadas. Cada tributo (CFOP, ICMS, PIS/COFINS, IPI, IBS/CBS)
       tem as próprias regras, e o motor escolhe a mais específica. Isso evita a explosão de
       combinações que tornava as figuras do Sismo difíceis de manter.
    2. Biblioteca de regras pronta. O cliente não parametriza do zero: o lunno já vem com operações e
       regras padrão, validadas por contador, e o cliente só ajusta exceções.
    3. IA na preparação, não na emissão. A IA sugere cadastros, monta rascunhos de regras, lê
       entradas e audita. Na hora de emitir, quem decide é o motor de regras aprovado, sempre igual e
       auditável.

As notas de entrada já chegam praticamente prontas pelo XML. A IA entra para vincular os itens do
fornecedor aos produtos internos e sugerir a operação de entrada.

Fluxo no sistema




fluxo de emissão · 3 papéis, 1 decisão
Com regra aprovada, a nota sai sem o cliente tocar em nada fiscal. Sem regra, o item vai ao Painel do
Contador e volta liberado para a mesma nota.

Passo a passo nas telas
O cliente é leigo em tributos, então o sistema fala a língua dele, mostra um semáforo em tudo que é
fiscal e nunca deixa uma nota sair com regra que o contador não aprovou.

Semáforo     Significado                                       O que o cliente pode fazer

Verde        Regra aprovada pelo contador                      Emitir normalmente

Amarelo      Regra aprovada, mas há um alerta (ex.: IE do Emitir depois de ler e confirmar o
             cliente irregular, produto com NCM sugerido alerta
             ainda não confirmado)

Vermelho     Não existe regra aprovada                         Não emite; envia ao contador com
                                                               um clique

Momento 1 — Implantação (uma vez por empresa)

   1. O cliente informa o CNPJ. O lunno preenche sozinho UF, regime tributário e situação da IE.
   2. O lunno faz poucas perguntas em linguagem simples: "Você revende, fabrica ou presta
      serviço?", "Vende para outros estados?", "Vende para consumidor final?". As respostas ativam
      as operações e as regras da biblioteca padrão.
   3. O cliente convida o contador por e-mail ou escolhe um escritório parceiro do lunno.
   4. O contador revisa o perfil e as regras no Painel e aprova. A empresa recebe o selo "Fiscal
      aprovado pelo contador" e a emissão em produção é liberada. Até lá, só funciona o ambiente
      de testes (homologação).

Momento 2 — Cadastro de produto

   1. O cliente digita a descrição, lê o código de barras ou importa o produto de uma nota de compra.
   2. A IA preenche NCM, CEST, origem e grupo tributário e mostra o grau de confiança da sugestão.
   3. Grupo já aprovado e confiança alta: o produto fica verde. NCM novo para a empresa ou grupo
      novo: fica amarelo e entra na fila do contador, que aprova em lote.

Momento 3 — Emissão da nota

   1. Na tela da nota, o cliente escolhe a operação com nomes do dia a dia ("Vender", "Devolver ao
      fornecedor", "Mandar para conserto"), o cliente e os itens.
   2. A cada item incluído, o lunno calcula na hora e mostra o semáforo do item.
   3. Cada item tem o botão "Ver por quê", que explica a tributação em linguagem simples e mostra
      quem aprovou a regra e quando.
   4. O botão Emitir só fica ativo sem itens vermelhos.

Momento 4 — Item sem regra (vermelho)

   1. O cliente clica em "Enviar ao contador". O lunno abre uma pendência com todo o contexto
      (empresa, cliente, produto, operação) e um rascunho de regra feito pela IA.
    2. O contador recebe o aviso e aprova, ajusta ou recusa a regra no Painel.
    3. O cliente é avisado, a nota em rascunho recalcula sozinha e o item fica verde.
    4. Se for urgente, o contador pode liberar só aquela nota, como exceção registrada, sem criar
       regra permanente.

Painel do Contador
O Painel do Contador é um acesso próprio do escritório contábil, com todas as empresas clientes dele
em um só lugar. É por ele que passa toda regra fiscal antes de valer. Para o escritório, é também o
motivo para indicar o lunno aos clientes.

Telas do painel

Tela              O que mostra                                         Ações

Carteira          Todas as empresas do escritório, com selo, número Abrir empresa, ordenar por
                  de pendências e alertas                           urgência

Pendências        Regras, produtos e exceções aguardando aprovação, Aprovar, ajustar, recusar com
                  com o contexto completo e o rascunho da IA        comentário, aprovar em lote

Regras            Regras ativas da empresa, com versão, histórico e Editar (gera nova versão),
                  diferenças para a biblioteca padrão               encerrar vigência, replicar para
                                                                    outras empresas

Simulador         Uma nota de teste: escolhe operação, cliente e Simular, salvar como caso de
                  produto e vê o resultado antes de aprovar      teste

Alertas           Achados da auditoria mensal (ex.: mesmo NCM com Marcar como resolvido, criar
                  tributações diferentes)                         regra, avisar o cliente

Histórico         Toda aprovação, ajuste e exceção, com autor e data   Exportar relatório

Canal direto com o cliente. Cada pendência tem uma conversa própria entre cliente e contador, presa
ao item, à nota e à regra. Avisos chegam por e-mail e WhatsApp, e o cliente acompanha o status
("aguardando contador", "aprovado", "recusado: veja o comentário").

Regras de segurança

    •      Só o contador com vínculo ativo com a empresa aprova regras dela. O cliente não edita regra
           aprovada.
    •      Aprovação exige login com segundo fator.
    •      Cada aprovação grava quem, quando e qual versão da regra. Esse registro não pode ser
           alterado.
    •      Editar uma regra cria uma nova versão. Notas já emitidas continuam apontando para a versão
           que usaram.
    •      Se o vínculo com o contador acabar, as regras aprovadas continuam valendo, e as novas
           pendências esperam um novo contador.
    •     A biblioteca padrão do lunno vem pré-aprovada pelo contador responsável do lunno, mas o
          contador da empresa ainda precisa ativá-la para aquela empresa.

Os três conceitos do motor
O motor fiscal combina três coisas: o que está acontecendo, com quem e com o quê, e como tributar.

Conceito            Responde         Quem informa                     Exemplo

Operação            O que está Usuário, na tela da nota Venda, Bonificação, Devolução de
                    acontecendo? (único campo fiscal que ele compra
                                 escolhe)

Perfil fiscal       Com quem e Cadastros     de           produto, Produto do grupo "Revenda
                    com o quê? cliente/fornecedor          e   da tributada"; cliente contribuinte de
                               própria empresa                     PR

Regra fiscal        Como tributar?   Biblioteca do lunno + ajustes Venda + revenda tributada +
                                     aprovados pelo contador       interestadual + contribuinte →
                                                                   CFOP 6102, CST 00, alíquota
                                                                   interestadual

A peça-chave é o Grupo Tributário do produto. O produto não guarda CST nem CFOP; ele guarda a qual
grupo pertence. Uma empresa com 2.000 produtos costuma ter de 5 a 15 grupos (ex.: Revenda
tributada, Substituição tributária, Monofásico PIS/COFINS, Cesta básica, Isento). As regras apontam para
os grupos, e o cadastro de produto fica simples.

Cadastro de produto — aba fiscal
A aba fiscal do produto guarda apenas o que é do produto em si. Tudo o que depende da operação ou
do cliente fica nas regras.

Campo                          Obrigatório          Observação

NCM                            Sim                  Validado contra a tabela oficial vigente. A IA sugere
                                                    a partir da descrição e do GTIN.

Grupo Tributário               Sim                  Liga o produto às regras. A IA sugere o grupo pelo
                                                    NCM e pelo histórico da empresa.

Origem da mercadoria (0 Sim                         Define, entre outras coisas, a alíquota interestadual
a 8)                                                de 4% para importados.

CEST                           Quando sujeito a Sugerido automaticamente pelo NCM.
                               ST

GTIN/EAN        e   unidade Sim,         quando Fator de conversão se a unidade comercial for
tributável                  houver              diferente.

EX TIPI                        Não                  Apenas para quem tem IPI.
Campo                       Obrigatório            Observação

Natureza da       receita Quando           Usado na EFD-Contribuições.
PIS/COFINS                monofásico,
                          alíquota zero ou
                          isento

Exceções do produto         Não                    Campo para casos raros (ex.: um item com redução
                                                   específica). Preferir criar um grupo novo.

O que não vai no produto: CFOP, CST, alíquota de ICMS, MVA. Esses valores mudam conforme a
operação e o destino, então pertencem às regras e às tabelas de alíquotas.

Perfil fiscal do cliente, do fornecedor e da empresa
O perfil fiscal do participante deve ser preenchido quase todo sozinho, pela consulta do CNPJ e do
cadastro de contribuintes (SINTEGRA/CCC) no momento do cadastro.

Campo                             Como é preenchido       Para que serve

UF e município                    Consulta CNPJ / CEP     Define se a operação           é   interna,
                                                          interestadual ou exterior

Indicador de IE (contribuinte, Consulta à IE na SEFAZ Define CFOP, DIFAL e o campo indIEDest da
isento, não contribuinte)                             NF-e

Regime tributário (Simples, Consulta CNPJ                 Regras de crédito, ST e destaque
Presumido/Real, MEI)

Pessoa física / consumidor Pelo    tipo               de Simplifica regras de NFC-e e venda a
final                      documento (CPF)               consumidor

Tags de situação especial         Manual,           com Ex.: Suframa, órgão público, produtor rural,
                                  sugestão da IA        benefício fiscal específico

A empresa emitente também tem perfil: UF, regime (Simples usa CSOSN; regime normal usa CST) e seus
benefícios próprios, como um TTD em Santa Catarina. Esse perfil entra como condição nas regras.

O destino "uso e consumo" ou "revenda" de um cliente contribuinte não é do cadastro: é da operação.
Por isso existem operações distintas, como "Venda" e "Venda para uso e consumo", ou uma marcação
de consumidor final na própria nota.

Cadastro de Operações
A operação define o comportamento do movimento no sistema inteiro, não só o fiscal. Ela é a única
escolha fiscal que o usuário faz.

Campo                         Valores                                              Exemplo (Venda)

Código e nome                 Livre                                                100 — Venda de
Campo                         Valores                                               Exemplo (Venda)

                                                                                    mercadoria

Tipo                          Entrada / Saída                                       Saída

Finalidade da NF-e            Normal, Devolução, Complementar, Ajuste               Normal

Natureza da operação          Texto impresso na nota                                Venda

Estoque                       Soma, Baixa, Não movimenta                            Baixa

Financeiro                    Gera conta a receber/pagar ou não                     Gera a receber

Custo                         Atualiza custo médio ou não                           Não

Documento referenciado        Exige nota de origem ou não                           Não

Operação de retorno           Vínculo a outra operação                              —

Emite documento fiscal        Sim / Não (movimento interno)                         Sim

Operações padrão que o lunno já deve trazer cadastradas:

    •   Saídas: Venda, Venda para uso e consumo, Venda a consumidor (NFC-e), Venda de produção
        própria, Bonificação/brinde, Devolução de compra, Transferência entre filiais, Remessa para
        conserto, Remessa em demonstração, Remessa em consignação, Venda de ativo imobilizado.
    •   Entradas: Compra para revenda, Compra para industrialização, Compra para uso e consumo,
        Compra de ativo, Devolução de venda, Bonificação recebida, Transferência recebida, Retorno de
        conserto/demonstração.
    •   Internas (sem nota): Ajuste de inventário, Perda/quebra, Consumo interno.

Quando a operação exige documento referenciado (ex.: Devolução de compra), a tributação é copiada
da nota de origem em vez de vir das regras.

Regras Fiscais (as "figuras fiscais")
Cada regra tem condições (quando se aplica) e resultados (o que preenche), e vale para um tributo só.
Condição em branco significa "qualquer valor".

Condições possíveis: operação · grupo tributário do produto · NCM (aceita prefixo, ex. "2203") · origem ·
UF de origem · UF de destino · destino (interna, interestadual, exterior) · tipo de destinatário
(contribuinte, não contribuinte, consumidor final) · regime do emitente · regime do destinatário · tag
especial · vigência (início e fim).

Resultados por tributo:

    •   CFOP: código.
    •   ICMS: CST ou CSOSN, modalidade da base, % de redução, alíquota (fixa ou "buscar na tabela por
        UF"), ST com MVA (fixa ou "buscar na tabela"), FCP, DIFAL, código de benefício (cBenef).
    •   PIS/COFINS: CST e alíquotas.
    •   IPI: CST, enquadramento e alíquota.
   •      IBS/CBS: CST, cClassTrib e alíquota (ou "buscar na tabela").
   •      Mensagem legal para informações complementares da nota.

Como o motor escolhe: entre as regras vigentes cujas condições batem, vence a mais específica (a que
tem mais condições preenchidas). Em empate, vale a prioridade manual. Empate total é erro de
configuração e deve ser bloqueado já no cadastro da regra.

Separar por tributo resolve o maior problema das figuras fechadas. Uma regra genérica de CFOP
("Venda interestadual → 6102") serve para todos os produtos, enquanto só o ICMS ganha uma regra
específica para o grupo com redução de base. Sem isso, cada combinação nova exige uma figura inteira
nova.

Exemplos de regras (emitente de SC no regime normal; códigos ilustrativos, a validar com o contador):

Tributo     Operação      Grupo do produto     Destino          Destinatário   Resultado

CFOP        Venda         Qualquer             Interna          Qualquer       5102

CFOP        Venda         Qualquer             Interestadual    Contribuinte   6102

CFOP        Venda         Qualquer             Interestadual    Não            6108
                                                                contribuinte

CFOP        Venda         Substituição         Interna          Qualquer       5405
                          tributária

ICMS        Venda         Revenda tributada    Interna          Qualquer       CST 00, alíquota da
                                                                               tabela de SC

ICMS        Venda         Revenda tributada    Interestadual    Contribuinte   CST 00, alíquota
                                                                               interestadual    pela
                                                                               tabela (4% se origem
                                                                               importada)

ICMS        Venda         Revenda tributada    Interestadual    Não            CST 00 + cálculo de
                                                                contribuinte   DIFAL

ICMS        Venda         Substituição         Interna          Qualquer       CST 60
                          tributária

As alíquotas e MVAs ficam em tabelas próprias (alíquota interna por UF e NCM, interestadual por par de
UFs e origem, MVA por CEST e UF), sempre com vigência. As regras só dizem "buscar na tabela", então
uma mudança de alíquota é uma linha nova na tabela, e nenhuma regra muda.

Como o motor resolve uma nota de saída
Na emissão, o motor faz tudo em menos de um segundo, e o usuário só vê a nota pronta para conferir.

   1. O usuário escolhe a operação, o cliente e os itens. A tela nunca pede CFOP ou CST.
   2. O motor monta o contexto: perfil da empresa, perfil do cliente,                          destino
      (interna/interestadual/exterior) e, por item, grupo tributário, NCM, origem e CEST.
   3. Para cada item e cada tributo, busca as regras vigentes na data da nota e escolhe a mais
      específica.
   4. Busca alíquotas e MVAs nas tabelas, quando a regra mandar.
   5. Calcula bases e valores.
   6. Valida. Item sem regra ou com conflito é bloqueado com mensagem clara ("Não há regra de
      ICMS para Venda + Cesta básica + Interestadual") e um botão "Criar regra", que abre o
      assistente.
   7. Grava a trilha de decisão de cada item: quais regras e tabelas foram usadas, com versão. Isso
      permite auditoria e explicação.
   8. Grava os valores resolvidos na própria nota. Mudar uma regra depois nunca recalcula notas
      emitidas.
   9. Valida o schema e envia à SEFAZ.

Sobrescrever um tributo manualmente na nota deve ser permitido só a perfis autorizados, com
justificativa registrada. O sistema então oferece: "Transformar este ajuste em regra?"

Notas de entrada a partir do XML
Na entrada, os dados fiscais já vêm prontos no XML do fornecedor. O trabalho é vincular e classificar, e
a IA faz quase tudo depois das primeiras notas.

   1. Captura automática. O lunno consulta a Distribuição de DF-e com o certificado da empresa e
      baixa sozinho as notas emitidas contra o CNPJ. Ninguém precisa importar XML.
   2. Leitura do XML. É feita por parser, sem IA: o XML é estruturado, e ler com código é exato e
      barato.
   3. Vínculo de itens (IA). Cada item do fornecedor é ligado a um produto interno por GTIN, código
      do fornecedor, descrição e histórico. A IA sugere, o usuário confirma uma vez, e o vínculo fica
      salvo para as próximas notas.
   4. Operação de entrada (IA + tabela). O CFOP do fornecedor é convertido por uma tabela fixa (ex.:
      5102 → 1102, 6102 → 2102, 5405 → 1403). A IA sugere a operação (revenda, uso e consumo,
      ativo) pelo NCM e pelo histórico.
   5. Créditos pelas regras de entrada. As regras da operação de entrada definem o aproveitamento
      de ICMS, PIS/COFINS e IBS/CBS, do mesmo jeito que as regras de saída.
   6. Fila de pendências. Só o que é novo (item nunca visto, fornecedor novo, CST incomum) vai para
      conferência. Uma nota recorrente de um fornecedor conhecido entra sozinha.

Onde a IA entra (e onde não entra)
A IA prepara, explica e fiscaliza. Quem decide a tributação na emissão é sempre uma regra aprovada.
Um modelo de linguagem pode responder diferente para a mesma pergunta, e nota fiscal exige o
mesmo resultado sempre, com responsabilidade clara e trilha de auditoria.

Uso da IA                        Como funciona

Cadastro de produto              Sugere NCM, CEST e grupo tributário a partir da descrição, do GTIN
                                 e de notas de compra do mesmo item
Uso da IA                        Como funciona

Assistente de regras             O usuário descreve em português ("tenho redução de base para
                                 cesta básica dentro de SC") e a IA gera um rascunho de regra, que
                                 só vale depois de aprovado

Explicação da nota               "Por que este item saiu com CST 60?" A IA lê a trilha de decisão e
                                 responde em linguagem simples

Auditoria contínua               Varre as notas do mês e aponta incoerências: mesmo NCM com
                                 tributações diferentes, CFOP interno para cliente de outra UF,
                                 crédito tomado em uso e consumo

Entradas                         Vínculo de itens e sugestão da operação (seção anterior)

Atualização legal                Quando sai nova versão de tabela oficial (ex.: cClassTrib), compara
                                 com as regras e propõe os ajustes

Fluxo de aprovação com o contador. Como a distribuição do lunno é via escritórios contábeis, vale criar
o papel "Contador" com uma fila de aprovação: regras criadas pela IA ou pelo cliente ficam em rascunho
até o contador aprovar. Isso dá segurança ao cliente e coloca o escritório dentro do produto.

Reforma Tributária: IBS, CBS e cClassTrib
O motor deve tratar IBS e CBS como mais um tributo com regras próprias, desde o primeiro dia. É o que
deixa o lunno pronto para a transição enquanto ERPs antigos remendam código.

    •   Desde 2026, a NF-e e a NFC-e têm um grupo de IBS/CBS por item, com dois campos-chave: o CST
        do IBS/CBS (3 dígitos) e o cClassTrib. O par indica como o item é tributado e permite à SEFAZ
        conferir reduções e créditos (NFE.io).
    •   Em 2026 a nota ainda pode ser autorizada sem esses campos, mas a obrigação legal existe, e a
        rejeição automática será ativada (SEFAZ-ES).
    •   A tabela cClassTrib muda com frequência: versão 1.40 em janeiro, 1.50 em abril e 1.71 em
        outubro de 2026 (Fenacon, NFE.io).
    •   Pelo cronograma da LC 214/2025, a CBS passa a ser cobrada integralmente em 2027,
        substituindo PIS/COFINS, e o ICMS é reduzido gradualmente de 2029 a 2032.

O que isso exige do motor:

    1. Tabela cClassTrib importada da fonte oficial, com versão e vigência, atualizada por rotina
       automática. A regra aponta para o código; o sistema avisa quando um código usado deixa de
       existir.
    2. cClassTrib nas regras, não no produto. O mesmo produto pode ter classificação diferente
       conforme a operação (venda, bonificação, exportação). Quando a classificação depender só do
       produto (ex.: reduções por NCM da cesta básica), use um grupo tributário ou a condição por
       NCM.
    3. Tributos como módulos. Cada tributo é um módulo do motor com condições, resultados e
       cálculo próprios. Desligar PIS/COFINS em 2027 e reduzir o ICMS depois vira configuração com
       vigência, não reescrita de código.
Modelo de dados sugerido
Ponto de partida para o programador. Toda tabela de regra ou alíquota tem vigência (início e fim) e
nunca é apagada, só encerrada.

Tabela                               Campos principais

operacao                             id, codigo, nome, tipo, finalidade_nfe, natureza,
                                     efeito_estoque,        gera_financeiro,      atualiza_custo,
                                     exige_referencia, operacao_retorno_id, emite_documento

grupo_tributario                     id, nome, descricao

produto_fiscal                       produto_id, ncm, cest, origem, gtin, unidade_tributavel,
                                     ex_tipi, natureza_receita_pis_cofins, grupo_tributario_id

participante_fiscal                  participante_id, uf, municipio_ibge, indicador_ie, regime,
                                     consumidor_final, tags[]

empresa_fiscal                       empresa_id, uf, regime, tags[] (benefícios próprios)

regra_fiscal                         id, tributo, condicoes (JSON: operacao_id, grupo_id,
                                     ncm_prefixo, origem, uf_origem, uf_destino, destino,
                                     tipo_destinatario, regime_emitente, regime_destinatario,
                                     tag), resultado (JSON por tributo), prioridade, especificidade
                                     (calculada), vigencia_inicio, vigencia_fim, status (rascunho /
                                     aprovada / inativa), criada_por, aprovada_por

tabela_aliquota                      tributo, uf_origem,     uf_destino,    ncm_prefixo,    origem,
                                     aliquota, vigencia

tabela_mva                           cest, ncm_prefixo, uf, mva_original, mva_ajustada, vigencia

tabela_cclasstrib                    codigo, cst, descricao, indicadores, versao_tabela, vigencia

nota_item_tributo                    nota_item_id, tributo, campos resolvidos (CST, base, alíquota,
                                     valor…), regra_id, versao_regra, sobrescrito, justificativa

vinculo_fornecedor_produto           fornecedor_id,   codigo_fornecedor,        gtin,   produto_id,
                                     confirmado_por, data

Casos de teste das regras. Vale manter uma tabela de cenários (operação + cliente + produto →
resultado esperado) que roda automaticamente a cada alteração na biblioteca de regras. Isso impede
que um ajuste para um cliente quebre a tributação de outro.

Fases de entrega e cuidados
Comece pequeno e com o caso mais comum: empresa do Simples Nacional ou do Lucro Presumido em
Santa Catarina, vendendo dentro do estado e para estados vizinhos.
   1. Fase 1 — MVP de emissão. Operações padrão, grupos tributários, regras de CFOP, ICMS (sem ST
      complexa), PIS/COFINS e IBS/CBS; tabelas de alíquota e cClassTrib; NF-e e NFC-e; trilha de
      decisão; bloqueio quando falta regra.
   2. Fase 2 — Entradas automáticas. Captura por Distribuição de DF-e, vínculo de itens com IA, fila
      de pendências.
   3. Fase 3 — Inteligência. ST e DIFAL completos para outras UFs, assistente de regras com IA,
      explicação da nota, auditoria mensal, fila de aprovação do contador.

Cuidados:

   •   A biblioteca de regras padrão é o principal ativo do produto. Precisa de um contador
       responsável por mantê-la e de testes automáticos.
   •   Tudo com vigência: regras, alíquotas e tabelas oficiais. Sem isso, não dá para reemitir, corrigir
       ou auditar notas antigas.
   •   Nota emitida é imutável: grava os valores, não recalcula.
   •   Os CFOPs e CSTs deste documento são ilustrativos e devem ser validados pelo contador antes de
       entrar na biblioteca.

Decisões em aberto:

   •   ☐ Quem mantém a biblioteca de regras padrão (Uniben, escritório parceiro ou ambos)?
   •   ☐ O MVP atende só Santa Catarina ou já nasce com as tabelas de todas as UFs?
   •   ☐ Lucro Real entra no MVP ou fica para depois?
```
