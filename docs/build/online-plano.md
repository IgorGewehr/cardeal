# Lunno online (multi-tenant) no servidor de casa — plano

> Escrito em 2026-12-11. É um **plano**: nada aqui foi executado. Parte do que já existe
> (ADR-0016, `docs/build/servidor.md`, `packaging/servidor/`) e do que foi medido no servidor
> nesta data. Ao aprovar, cada fase vira commits pequenos na `lunno`.

## 0. Resumo em dez linhas

1. **O servidor multi-tenant já existe e está pronto**: `cardeal-server` (um SQLite por empresa,
   sessões, 2FA, tempo real, réplica contínua do WAL, backup, restauração, métricas), imagem
   Docker de 36 MB, `compose.yaml` com `cardeal` + `backup-r2` + `cloudflared`. A CI já
   publicou a imagem da **v0.3.0** (workflow `servidor`, run 48668334869, sucesso).
2. **O cliente do navegador NÃO está pronto para trabalho**: o `cardeal-web` tem ~1,3 mil linhas
   (login, empresas, clientes, equipe, minha conta). As telas de negócio (OS, vendas, estoque,
   compras, financeiro, fiscal, PDV, relatórios — ~67 mil linhas no desktop) ainda são
   síncronas e não rodam no navegador (`docs/20-cliente-web.md` §3, proposta nunca aprovada).
3. **Caminho curto, e é o que recomendo para os primeiros usuários**: o **desktop já tem a aba
   "No servidor"** (`login.rs`, `Motor::Remoto`). Servidor online + o instalador/atualizador
   que acabamos de fechar = o sistema completo, multi-tenant, em dias, não semanas. O navegador
   vira a fase 2 (fatias por tela).
4. **O hardware é o ponto fraco, não o software**: Windows 11 + Docker Desktop/WSL2 em casa,
   CGNAT (sem porta aberta — ótimo para o túnel), um único PC, uma única conexão, e o **Docker
   Desktop está parado agora** (WSL2 `Stopped`, nenhum processo do Docker). Serve para beta
   fechado, com a réplica no R2 como seguro de vida. Não serve para prometer SLA.
5. **O que depende de você** (§9): token do túnel Cloudflare, bucket R2, domínio, chave do
   `sefaz-api`. Eu faço o resto.

## 1. Estado real medido (2026-12-11)

| Item | Estado |
|---|---|
| Servidor | Windows 11 Pro, Ryzen 5 5600X, 24 GB RAM, 290 GB livres, IP fixo `192.168.1.2` |
| Acesso | SSH por chave (shell PowerShell), Tailscale rodando (`servidor-docker` 100.115.239.80) |
| Docker | CLI 29.7.2 instalada, **daemon parado** (`dockerDesktopLinuxEngine` ausente; distro `docker-desktop` Stopped) |
| Boot | autologon ligado (`igorg`), sessão console ativa; tarefa "Docker Stacks Watchdog" existe |
| Rede | CGNAT → sem port-forward; túnel de saída é o único caminho |
| Outros moradores | projeto do Eduardo (usuário local `eduardo`) no mesmo Docker — dividir RAM/disco |
| `cloudflared` | não instalado no host (rodará **dentro** do compose) |
| Imagem do servidor | publicada no ghcr pela CI na tag v0.3.0 (visibilidade do pacote: a conferir) |

Capacidade não é problema: ~0,8 MB por empresa aberta, container com teto de 512 MB cabe
centenas de empresas pequenas.

## 2. Arquitetura-alvo

```
Lunno desktop (Win/Linux) ──┐                                   ┌ cardeal-server  :8080
navegador (fase 2) ─────────┼─ HTTPS ─ Cloudflare ─ túnel ─────►│   /dados/diretorio.db
                            ┘  (TLS, WAF, rate limit)  saída    │   /dados/empresas/<id>.db
                                                                ├ backup-r2 ──► R2 (cifrado, ≈15 s)
                                                                └ sefaz-api (emissao.tensorroot.com)
Administração: SSH só pelo Tailscale. Nenhuma porta publicada no host.
```

Decisões (todas minhas, revisáveis):

- **Hostname**: `lunno.tensorroot.com` (o que você já tinha escolhido). O mesmo hostname serve
  a API e, depois, o cliente web.
- **Um túnel só** com o token no `.env` do compose (arquivo com ACL só para `igorg`).
- **Cloudflare Access NÃO na frente**: quebraria o cliente desktop (Bearer). Proteção =
  WAF + regra de rate limit no `/v1/sessao` + limites do próprio servidor (30 tentativas/IP/5 min,
  bloqueio progressivo por conta, Argon2id com 2 hashes simultâneos).
- **Imagem por tag**, nunca `latest` (rollback previsível).
- **Sem Postgres, sem Redis, sem fila**: nada disso entra. O desenho "SQLite por empresa" é a
  vantagem (backup/LGPD/restauração por arquivo).

## 3. Fases

### Fase 0 — Preparar o terreno (eu faço sozinho, ~meio dia)
1. Subir o Docker Desktop e fazê-lo **voltar sozinho** após queda de energia/reboot:
   autologon (já) + Docker Desktop no `Run` (já) + `.wslconfig` com teto (`memory=8GB`,
   `swap=2GB`, `autoMemoryReclaim=gradual`) para o WSL2 não comer os 24 GB do Eduardo; checar
   o "Docker Stacks Watchdog"; BIOS "restore on AC power loss" (você, uma vez).
2. Confirmar que a imagem `ghcr.io/igorgewehr/cardeal-server:0.3.0` baixa no servidor (tornar o
   pacote público ou `docker login` com PAT `read:packages`; a imagem não contém segredo).
   Plano B: `docker compose up --build` no próprio servidor (ele tem CPU de sobra).
3. Pasta `C:\Servicos\lunno\` com `compose.yaml` (cópia do repo, parametrizada), `.env`
   (segredos) e script `atualizar.ps1`. Segredos **nunca** no repositório.
4. Subir **só** `cardeal` (sem túnel) na LAN, provisionar uma empresa de teste e entrar pelo
   desktop em `http://192.168.1.2:8080`. Obs.: o cookie é `Secure`, então o navegador exige
   HTTPS; o desktop usa Bearer e funciona em HTTP na LAN — serve para o teste de fumaça.

### Fase 1 — Online de verdade (precisa dos seus itens, ~meio dia)
1. Túnel: você cria no painel Zero Trust → Tunnels → "Docker", me passa o token; hostname
   `lunno.tensorroot.com` → `http://cardeal:8080`. (Alternativa: você me dá um API token
   Cloudflare restrito e eu crio túnel + DNS por API.)
2. `CARDEAL_CONFIAR_CLOUDFLARE=true` (já no compose; seguro porque nenhuma porta é publicada).
3. R2: bucket `lunno-backup`, chave só desse bucket, senha do `rclone crypt` (**guardada por
   você fora do servidor**: sem ela o backup não volta). Regra de ciclo de vida de 30 dias.
4. Fiscal multi-tenant: `CARDEAL_CHAVE_SEGREDOS` (64 hex, gerada por mim, **fora do volume**),
   `CARDEAL_FISCAL_TOKEN` (sefaz-api). Cada empresa instala o A1 em Configurações › Fiscal; o
   cofre cifra por empresa (ADR-0019). Guardar uma cópia da chave de segredos em local seguro:
   perdê-la = todas as empresas reinstalam o certificado.
5. Monitor externo (UptimeRobot/Better Stack, grátis) em `https://lunno.tensorroot.com/saude`
   com palavra-chave `ok` + alerta no seu celular (ntfy/e-mail). `degradado` = réplica falhando.
6. **Teste da internet de verdade**, de fora da sua rede (4G do celular): login, 2FA, uma venda
   fiscal em homologação, SSE passando pelo Cloudflare (batimento 25 s < 100 s do limite).

### Fase 2 — Pronto para usuário de verdade (~2–3 dias)
Lacunas que encontrei e que eu fecharia **antes** de convidar alguém:

| # | Lacuna | O que fazer |
|---|---|---|
| 2.1 | Não existe jeito de levar a base local de um cliente (ex.: a sua, da Tensorroot) para o servidor | comando `cardeal-server importar --empresa <nome> --de <arquivo.db>`: valida `integrity_check`, migra, cria o vínculo da conta e **recusa base mais nova que o servidor** (`BaseMaisNova`, já existe). Com o desktop: "Enviar meus dados ao servidor" |
| 2.2 | Cadastro de empresa é por linha de comando | script `nova-empresa.ps1` (pede empresa, CNPJ, e-mail, gera senha provisória e **obriga troca**). Auto-cadastro público fica fora (sem cobrança/anti-abuso ainda) |
| 2.3 | Compatibilidade desktop × servidor | o servidor já exige `x-cardeal-protocolo`; acrescentar a **versão do app** no cabeçalho e uma resposta clara "atualize o Lunno" (426) para clientes velhos; e o inverso: servidor mais velho que o cliente |
| 2.4 | Latência pela internet nas telas síncronas | hoje o remoto bloqueia a chamada (aceitável na LAN, perceptível online). Medir pelo túnel; se > ~150 ms por tela, ativar cache de consulta no `Remoto` e executar a carga das listas em fundo (o `disjuntor` já existe) |
| 2.5 | Impressão/PDV/certificado A1 em arquivo | PDV, impressora térmica e gaveta continuam **no desktop** (periféricos locais): funcionam em modo remoto. PDF/Excel dos relatórios são gerados no cliente |
| 2.6 | Termos e LGPD | termo de uso + política de privacidade (rascunho meu, **revisão de advogado é sua**); rotina "exportar tudo" e "apagar empresa" (arquivo único: já é barato) |
| 2.7 | Ensaio de restauração | desligar o container, apagar `/dados`, `restaurar --de` a partir do R2 e provar que o login e uma venda antiga voltaram. Só vale depois de ensaiado |

### Fase 3 — Operação de rotina
- **Atualizar** (`atualizar.ps1`, uma linha): `docker compose pull` da tag nova → snapshot manual
  (`cardeal-server backup`) → `up -d` → espera `healthy` → `/saude` e versão. **Rollback**: voltar a
  tag **e** restaurar o snapshot (as migrações só andam para a frente; a proteção `BaseMaisNova`
  impede a versão velha de abrir base nova — é o comportamento certo, e o script avisa).
- Lançar versão passa a ter dois efeitos: tag `vX` → release do desktop **e** imagem do servidor
  (já acontece, workflows `release` e `servidor`). O desktop de cada cliente se atualiza sozinho;
  o servidor eu atualizo (ou você roda o script).
- Janela de manutenção avisada; migração fria por empresa (~5–30 ms) nem aparece.
- Rotina semanal: conferir `cardeal_replicacao_bases_em_falha`, espaço em disco, restauração
  amostral de uma base.

### Fase 4 — Navegador (opcional, depois de usuários reais)
Só vale se houver demanda de "abrir sem instalar" (celular, PC emprestado). Plano do
`docs/20-cliente-web.md` §3: telas compartilhadas num crate `cardeal-telas`, consultas por
cache + nova passada, comandos por continuação; ordem Clientes → OS → Financeiro → Estoque →
Agenda → Vendas → Compras → PDV. **Estimativa honesta: semanas**, e mexe nas telas que estão em
produção — por isso só com sua aprovação explícita. Até lá, o desktop remoto cobre 100%.

## 4. Segurança (o que eu garantiria antes de abrir)

- Superfície pública = só `lunno.tensorroot.com` pelo túnel. SSH/Docker só por Tailscale; senha
  do SSH desligada depois que o acesso por chave a partir de fora estiver confirmado.
- Segredos: `.env` com ACL restrita, fora do git; `CARDEAL_CHAVE_SEGREDOS` fora do volume dos dados.
- WAF do Cloudflare: regra de rate limit em `/v1/sessao*` (ex.: 10/min/IP), "Bot Fight" ligado,
  país restrito ao Brasil se os usuários forem só daqui (reversível).
- Container já é `read_only`, `no-new-privileges`, sem shell, usuário sem privilégio, 512 MB.
- Isolamento físico por empresa (arquivo) + autorização por papel dentro da empresa (já testados).
- Teste de intrusão básico meu antes do convite: enumeração de contas, IDOR entre empresas
  (token de A pedindo B), reuso de `Idempotency-Key`, cookie/CSRF, tamanho de corpo.
- Backup **cifrado no cliente** antes de sair da máquina; chave de cifra só com você.

## 5. Riscos e o que fazer com cada um

| Risco | Gravidade | Mitigação |
|---|---|---|
| Queda de energia/internet em casa | alta | no-break (recomendo), réplica ≈15 s no R2, aviso de status ao usuário, plano de migração para VPS (`restaurar` já ensaiado em teste) |
| Docker Desktop não volta após reboot | alta | Fase 0.1 + watchdog + monitor externo avisando |
| Disco/PC morre | média | R2 cifrado; restauração em outra máquina com o mesmo token de túnel (endereço não muda) |
| WSL2 competindo por RAM com o projeto do Eduardo | média | `.wslconfig` com teto; `mem_limit` do container |
| Usuário em versão velha do desktop contra servidor novo | média | 2.3 (426 + mensagem) |
| Windows Update reiniciando de madrugada | média | horas ativas + política de reinício; monitor avisa |
| Perda da chave de segredos / senha do crypt | alta, evitável | cópia fora do servidor (cofre de senhas seu) |
| Nota fiscal real sem teste online | alta | só homologação até a empresa-piloto validar com o contador |
| Latência em tela síncrona | média | 2.4 |
| Responsabilidade legal (dados de terceiros, fiscal) | alta | termos + LGPD (2.6), piloto fechado, sem cobrança ainda |

## 6. Critérios de pronto (cada fase só fecha com evidência)

- F0: `docker ps` mostra o `cardeal` healthy depois de **reiniciar o PC** sem ninguém tocar.
- F1: login + venda em homologação feitos pelo 4G; `/saude` verde no monitor; R2 recebendo.
- F2: base importada abre igual; restauração ensaiada do zero; cliente velho recebe a mensagem
  certa; teste de intrusão sem achado aberto.
- F3: uma atualização real (v0.3.1) subida e revertida sem perda.

## 7. Ordem e esforço (a partir do seu "vamos")

| Fase | Quem destrava | Esforço |
|---|---|---|
| 0 | eu (preciso só do servidor ligado) | ~0,5 dia |
| 1 | você: token do túnel, R2, chaves | ~0,5 dia |
| 2 | eu | 2–3 dias |
| 3 | eu (rotina) | contínuo |
| 4 | decisão sua | semanas |

## 8. O que eu NÃO faria agora (de propósito)

Cobrança/assinaturas, auto-cadastro público, multi-região, Postgres/Redis/Kubernetes, app móvel,
Cloudflare Access, SSO. Nenhum deles ajuda os primeiros 5–20 usuários e todos aumentam a
superfície de erro.

## 9. Decisões e insumos que dependem de você

1. **Aprovar o caminho curto** (desktop remoto agora, navegador na fase 4)? Recomendo que sim.
2. Quem entra no piloto e quantas empresas (define o teto de risco)? Sugestão: a sua + 1–2 de
   confiança, **só homologação fiscal** até validar.
3. Cloudflare: token do túnel (ou API token restrito), confirmar o domínio `tensorroot.com`
   na sua conta e o hostname `lunno.tensorroot.com`.
4. R2: criar bucket e chave (ou me dar acesso para criar), e **você** guarda a senha do crypt.
5. `CARDEAL_FISCAL_TOKEN` do `sefaz-api` (para a emissão multi-empresa).
6. No-break e a opção de BIOS de religar sozinho (físico, só você).
7. Posso ligar o Docker Desktop e fixar o limite do WSL2 no servidor? (mexe na máquina que o
   Eduardo também usa; mudança é reversível e não derruba os containers dele além de um
   restart do Docker).
