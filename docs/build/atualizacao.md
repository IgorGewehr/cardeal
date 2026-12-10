# Autoatualização — `cardeal_cliente::atualizador`

> Complementa `docs/build/empacotamento.md` (como o binário e os instaladores são gerados) e
> `.github/workflows/release.yml` (como a release chega ao GitHub, de onde este módulo lê).

## 1. Mecanismo

Sem servidor de update próprio: `verificar_atualizacao` consulta
`GET https://api.github.com/repos/IgorGewehr/cardeal/releases/latest` (o repositório é público;
a API sem autenticação aceita 60 consultas por hora por IP, e o app consulta uma vez ao abrir).
Um 404 (nenhuma release ainda) ou qualquer resposta que não seja 200 vira "nada para atualizar"
(`Ok(None)`), nunca um aviso de falha.

A comparação de versão é semver simples (`versao_semver`, aceita prefixo `v` e ignora sufixo
tipo `-rc1`); uma tag que não seja reconhecível como semver não é oferecida.

## 2. Convenção de asset

Os instaladores (`Lunno-Instalador.exe`, `.rpm`) não se aplicam sozinhos. Toda release anexa,
além deles, um **binário puro por plataforma** e o hash dele:

| Plataforma | Binário | Hash |
|---|---|---|
| Windows | `cardeal-desktop-windows-x86_64.exe` | `cardeal-desktop-windows-x86_64.exe.sha256` |
| Linux | `cardeal-desktop-linux-x86_64` | `cardeal-desktop-linux-x86_64.sha256` |

O `.sha256` tem o formato do `sha256sum` (`<hex>  <nome>`). Outros sistemas (macOS) não têm
asset: a versão nova é avisada, mas sem instalar sozinha.

## 3. Instalar: conferir antes de trocar

`instalar_atualizacao` faz, nesta ordem, e para no primeiro problema:

1. **Pode trocar o executável?** No Linux, o executável tem que ser gravável (instalado pelo
   `.rpm` em `/usr/bin`, não é). No Windows, a pasta do executável tem que aceitar arquivo
   novo (a instalação por usuário em `%LOCALAPPDATA%\Programs\Lunno` aceita; `Program Files`
   não). Se não puder, devolve `RequerPermissaoDoSistema` **sem baixar nada**, e a tela orienta
   (`sudo dnf upgrade cardeal`, ou baixar o instalador novo). O app nunca pede privilégio.
2. **Baixa o hash e o binário** (o binário com prazo de 10 minutos: são ~30 MB numa conexão de
   loja).
3. **Confere:** o SHA-256 tem que bater com o publicado e o arquivo tem que ser um executável da
   plataforma (`MZ` no Windows, `ELF` no Linux). Release sem `.sha256` não é aplicada.
4. **Troca o executável:**
   - Linux: grava `<exe>.novo` ao lado e renomeia por cima (o processo em execução segue com o
     arquivo antigo aberto; a próxima execução usa o novo).
   - Windows: um `.exe` em execução não pode ser sobrescrito, mas pode ser renomeado. Renomeia o
     atual para `<exe>.antigo`, põe o novo no lugar e, se isso falhar, devolve o antigo.
5. Devolve `Aplicada { executavel }` com o caminho de quem relançar.

`reiniciar_no_novo_binario(executavel)` sobe o processo novo e encerra o atual sem rodar
destrutores, o que é seguro porque o WAL do SQLite sobrevive a encerramento abrupto
(`docs/03-pilar-resiliencia.md`). Recebe o caminho guardado antes da troca: depois dela, o
`current_exe()` do Linux aponta para `"<exe> (deleted)"`.

`limpar_sobras_da_atualizacao`, chamado no começo do `main`, apaga `<exe>.antigo` e
`<exe>.novo`. Tenta por alguns segundos: logo depois de uma atualização, o processo antigo pode
ainda estar saindo e segurando o arquivo.

## 4. UI (`cardeal-desktop`)

O app verifica ao abrir, numa thread à parte (chamada HTTP bloqueante). Achando versão nova:

- um aviso diz a versão e onde clicar;
- a **barra de título** ganha a pílula "Atualizar para v0.3.0" (`AcaoDaBarra`, à esquerda dos
  botões da janela), que fica lá até a versão ser instalada — o aviso some sozinho, a pílula
  não. Ela fica no tint da marca, sem competir com o botão primário da tela;
- clicar abre a confirmação (`dialogo_confirmacao_primaria`: "Atualizar e reabrir" no botão
  primário, porque atualizar não destrói nada). Confirmando, a pílula vira "Baixando v0.3.0…"
  com um spinner até o fim; o app troca o executável e reabre sozinho.

A paleta (Ctrl+K) continua com "Verificar atualizações" e "Baixar e instalar atualização". Uma
falha na instalação vira o aviso "A atualização não foi instalada", com o motivo, e a pílula volta
a "Atualizar para…"; `RequerPermissaoDoSistema` vira um aviso com a instrução certa para o sistema.

Para conferir a tela sem publicar uma release: `CARDEAL_DEMO_ATUALIZACAO=v0.3.0` na demo
(`--features demo`) finge a versão nova; com `CARDEAL_DEMO_GESTOS=clique:x,y` na pílula, a captura
sai com a confirmação aberta.

## 5. Como lançar uma versão (o que o cliente recebe)

O app só oferece atualização quando a **versão do `Cargo.toml`** é menor que a da última release
do GitHub. Por isso há um jeito único de marcar uma versão:

1. **Ensaio** no GitHub (Actions › release › Run workflow, no ramo a lançar): constrói os dois
   instaladores e os **instala de verdade** — o `.rpm` num Fedora limpo (`cardeal-desktop
   --versao` tem que ser a versão do Cargo), o `Lunno-Instalador.exe` em silêncio no Windows
   (versão no registro, executável idêntico ao que o autoatualizador baixa, desinstalação). Não
   publica nada.
2. `cargo xtask lancar-versao 0.3.0 --publicar` — com a árvore limpa e em dia com o remoto, troca
   a versão do workspace, do `Cargo.lock` e o `Release:` do `.spec` (volta a 1), commita, cria a
   tag `v0.3.0` e envia. O envio da tag roda o mesmo workflow e, passando, **publica a release**
   (instaladores, binários puros e `.sha256`). O workflow recusa tag diferente da versão do
   Cargo. Sem `--publicar` o comando só edita os arquivos (para ver o que muda; desfaça com
   `git checkout -- .`).

Quem já tem o Lunno vê a pílula "Atualizar para v0.3.0" na próxima abertura (Windows: instalação
por usuário, troca sozinho; Linux: o `.rpm` é do sistema, então a tela manda baixar o pacote novo
ou `sudo dnf install ./cardeal-*.rpm`; um botão que baixa e instala o `.rpm` sozinho é pendência). Quem não tem baixa:

- Windows: `https://github.com/IgorGewehr/cardeal/releases/latest/download/Lunno-Instalador.exe`
- Linux (Fedora): o `.rpm` da mesma página, `sudo dnf install ./cardeal-*.rpm`

### Atualizar sem perder dados

- **Cópia antes de atualizar:** ao abrir a base com uma versão do programa diferente da última
  que a abriu (`versao-aberta.txt`, na pasta de dados), o app guarda uma cópia dela em
  `copias-antes-de-atualizar/` (as 5 últimas) **antes** de migrar o esquema. Se a versão nova
  der problema, a base de antes está lá (Configurações › Cópia de segurança › Restaurar).
- **Migração em transação:** qualquer falha desfaz tudo; a base fica como estava.
- **Base mais nova que o programa:** se alguém abrir a base com um programa mais velho (voltou
  de versão, ou restaurou uma base de outra máquina), o app **recusa** com "Atualize o Lunno
  antes de abri-la" em vez de arriscar gravar o que não entende (`ErroArmazenamento::BaseMaisNova`).

## 6. O que falta

- **Assinatura de código** (Windows): sem ela o SmartScreen avisa no primeiro download do
  instalador. O hash garante que o arquivo é o publicado na release, não quem o publicou.
- Notas da versão na confirmação (hoje só a versão).
