# Empacotamento — instaladores do Lunno (Linux e Windows)

> Complementa `docs/02-pilar-eficiencia.md` (o binário já é leve e sem dependência gráfica de
> sistema — este documento é só sobre como entregá-lo pronto para uso). Ver também
> `docs/build/atualizacao.md` (o autoatualizador) e `docs/build/rede.md` (servidor/rede).

## 1. O que o binário já garante, de graça

`cargo build --release --bin cardeal-desktop` produz um executável de ~22 MB que só depende
de `libc`/`libm`/`libgcc_s` — confirmado com `ldd` nesta sessão, na máquina real do usuário
(Fedora):

```
linux-vdso.so.1
libgcc_s.so.1 => /lib64/libgcc_s.so.1
libm.so.6     => /lib64/libm.so.6
libc.so.6     => /lib64/libc.so.6
/lib64/ld-linux-x86-64.so.2
```

Sem GTK, sem Qt, sem X11/Wayland do sistema — `eframe`/`wgpu` trazem tudo isso como crates
Rust (features `x11`/`wayland` do `eframe`, ver o Cargo.toml raiz). Isso é o que torna
**qualquer** formato de empacotamento Linux simples: não há "dependências do sistema" reais
para declarar além da libc que toda distro tem.

## 2. Formato escolhido: `.rpm`, não AppImage

O pedido original cotava AppImage como "provavelmente o caminho mais simples e portátil",
com `.rpm` como alternativa válida. Depois de avaliar as duas nesta máquina real (Fedora),
**a decisão foi `.rpm` como formato primário**, pelos motivos abaixo — documentados porque
vão contra a expectativa inicial e alguém revisando isso no futuro merece saber o porquê.

| Critério | `.rpm` (escolhido) | AppImage |
|---|---|---|
| Ferramenta de build | `rpmbuild` — **já vem instalado** no Fedora usado pelo usuário | `appimagetool` — binário de terceiros, precisa baixar da internet na primeira vez |
| Integração com o sistema | `.desktop`/ícone/binário instalados via `dnf`, aparecem no menu, `dnf remove` desinstala limpo, `dnf upgrade` atualiza | precisa integração manual (`.desktop` copiado à mão, ou uma ferramenta externa tipo AppImageLauncher) |
| Dependência em tempo de execução | nenhuma além da libc | **FUSE** — e Fedora Workstation, especificamente, é conhecido por não trazer `libfuse.so.2` por padrão em instalações recentes; é o erro mais comum reportado por usuários de AppImage em Fedora (`dlopen(): error loading libfuse.so.2`) |
| Robustez de manter | um `.spec` versionado, sem elo externo | depende de um binário de terceiros continuar disponível no mesmo URL |
| Portabilidade entre distros | só distros baseadas em RPM (Fedora, RHEL, openSUSE...) | qualquer distro Linux com FUSE funcionando |

Ou seja: para **esta máquina, hoje**, que é a prioridade real do pedido ("é a máquina que o
usuário está usando"), o `.rpm` é estritamente mais robusto — zero download externo, zero
risco de FUSE faltando, integração de sistema de verdade. AppImage continua sendo a escolha
certa se/quando o Cardeal precisar rodar em máquinas de clientes com distros variadas
(Ubuntu, Mint etc.) — por isso o suporte a AppImage foi implementado também (ver §4), só não
como padrão.

## 3. `cargo xtask empacotar-linux`

Comando reproduzível, sem exigir `cargo build` manual de quem for gerar o pacote:

```bash
cargo xtask empacotar-linux                  # .rpm (padrão) — builda release + empacota
cargo xtask empacotar-linux --pular-build    # reusa target/release/ já compilado
cargo xtask empacotar-linux --formato appimage
```

O que o comando `rpm` faz (`xtask/src/main.rs::empacotar_linux_rpm`):

1. `cargo build --release --bin cardeal-desktop --bin cardeal-server` (a menos que
   `--pular-build`).
2. Monta uma árvore `rpmbuild` isolada em `target/rpmbuild/` (nunca em `~/rpmbuild`, para não
   sujar a máquina de quem builda).
3. Copia os dois binários + `packaging/linux/cardeal.desktop` para `SOURCES/`.
4. Procura um ícone em `assets/marca/cardeal-icone-256.png` (ou `-512.png`, ou
   `packaging/linux/icon.png`) — **não cria ícone nenhum** (a logo é trabalho de outra sessão,
   ver `docs/19-estado-e-processo.md`); se não encontrar, empacota sem ícone customizado e
   avisa, em vez de falhar.
5. Roda `rpmbuild -bb packaging/rpm/cardeal.spec` com a versão do workspace
   (`Cargo.toml` raiz, `[workspace.package].version`).
6. Copia o `.rpm` gerado para `dist/` (fora de `target/`, para ficar óbvio onde pegar o
   artefato final — `dist/` está no `.gitignore`).

**Testado de verdade nesta sessão** (não só "deveria funcionar"):

```
$ cargo xtask empacotar-linux --pular-build
...
Pronto: .../dist/cardeal-0.1.0-1.fc44.x86_64.rpm
```

Confirmado com `rpm -qip`/`rpm -qlp`/`rpm -qRp` (metadados corretos, os três arquivos
esperados — `cardeal-desktop`, `cardeal-server`, `cardeal.desktop` — e as dependências de
biblioteca detectadas automaticamente batendo com o `ldd` de §1), e com extração via
`rpm2cpio | cpio` seguida de execução direta do binário extraído num display real desta
máquina (`DISPLAY=:0`), que subiu e rodou por vários segundos sem erro. **Não foi feito**
`sudo dnf install` de verdade nesta sessão — instalar um pacote no gerenciador do sistema é
uma mudança persistente na máquina do usuário que não fazia parte do pedido testar
autonomamente; o próprio usuário deve rodar `sudo dnf install dist/*.rpm` quando quiser
instalar de fato (o pacote está pronto e verificado para isso).

O `packaging/rpm/cardeal.spec` empacota binário **pré-compilado** (não ensina o RPM a chamar
`cargo` em `%build`) — mais simples de manter e mais rápido de gerar, ao custo de não ser um
"source RPM" reconstruível só com `rpmbuild` (quem quiser isso teria que adaptar o spec para
rodar `cargo build` dentro de `%build`, algo para uma rodada futura se fizer falta).

## 4. AppImage (`--formato appimage`) — implementado, não testado de ponta a ponta

O comando monta um `AppDir` (`usr/bin/cardeal-desktop`, `usr/bin/cardeal-server`,
`cardeal.desktop`, `cardeal.png`, `AppRun`) e chama `appimagetool` (baixado uma vez para
`target/tools/appimagetool` se não estiver no `PATH` — precisa de rede só nessa primeira
vez). **Recusa deliberadamente** gerar o pacote se não encontrar um ícone real em
`assets/marca/` — um AppImage sem ícone é uma experiência ruim, e inventar um ícone
violaria a instrução explícita desta sessão de não mexer na identidade visual.

Não foi exercitado de ponta a ponta nesta sessão (a branch de trabalho ainda não tem a logo
mesclada — ver §5 de `docs/19-estado-e-processo.md`); o `.rpm` foi o caminho testado de
verdade. Quando a logo estiver na branch, `cargo xtask empacotar-linux --formato appimage`
deve funcionar sem mudança de código — é o próximo passo de verificação, não uma lacuna de
design.

## 5. Windows — `cargo xtask empacotar-windows`

Roda **no Windows** (build nativo, sem cross-compile: o ícone do `.exe` usa o `rc.exe` do SDK do
Windows, que vem com as Build Tools do Visual Studio que o Rust já exige). Requisito além do Rust:
o **Inno Setup 6** (`winget install JRSoftware.InnoSetup`, ou `choco install innosetup` no CI). O
xtask procura o `ISCC.exe` no `PATH` e nas pastas padrão de instalação.

Gera em `dist/`:

- `Lunno-Instalador.exe` — o que se manda ao cliente. Link fixo da última versão:
  `https://github.com/IgorGewehr/cardeal/releases/latest/download/Lunno-Instalador.exe`.
- `cardeal-desktop-windows-x86_64.exe` e `.sha256` — o executável puro e o hash que o
  autoatualizador baixa e confere (`docs/build/atualizacao.md`).

O instalador (`packaging/windows/lunno.iss`):

- **Por usuário, sem pedir administrador**, em `%LOCALAPPDATA%\Programs\Lunno\Lunno.exe`. É
  isso que deixa o autoatualizador trocar o executável sozinho; numa pasta do sistema
  (`Program Files`) ele precisaria de uma permissão que o app nunca pede.
- Atalho no menu Iniciar e, marcado por padrão, na área de trabalho; desinstalador em
  Configurações › Aplicativos; textos em português.
- **Os dados ficam fora da pasta do programa** (`%APPDATA%\Lunno`): desinstalar ou reinstalar não
  apaga a base do cliente.
- `AppId` fixo: reinstalar uma versão nova por cima é reconhecido como atualização.
- Windows 10 ou mais novo (o app desenha com DirectX 12 ou Vulkan).

**Sem assinatura de código.** Na primeira vez que alguém baixa, o SmartScreen mostra "O Windows
protegeu o computador" (Mais informações › Executar assim mesmo). Resolver exige um certificado
de assinatura de código, que é pago e precisa ser emitido em nome de quem distribui. Quando
houver, assinar o `Lunno.exe` e o instalador é um passo a mais no xtask (`signtool`).

O build de release no CI (`.github/workflows/release.yml`, job `build-windows`) roda o mesmo
comando num runner `windows-latest`.

## 6. Identificação da janela na barra/dock — `app_id` (Wayland) e ícone do executável (Windows)

Sintoma real relatado pelo usuário: rodando o binário direto (sem instalar o `.rpm`), o GNOME
Shell (Wayland) mostrava a janela do Cardeal como **"Desconhecido"**, com um ícone genérico —
nada a ver com a marca. Causa: no Wayland, quem identifica a janela para o shell casar com um
`.desktop` (nome + ícone na dash/taskbar) é o **`app_id`** do protocolo `xdg-shell`, não o
`WM_CLASS` do X11 (que é o que a maioria dos tutoriais de `eframe` ainda assume). Sem
`ViewportBuilder::with_app_id(...)` explícito, o `eframe`/`winit` não define um `app_id`
estável, e o shell cai no fallback genérico.

**Corrigido**: `main()` agora chama `.with_app_id("cardeal-desktop")` — precisa bater
exatamente com `StartupWMClass=cardeal-desktop` e com o nome do arquivo
`packaging/linux/cardeal-desktop.desktop` (renomeado de `cardeal.desktop` — o
desktop-entry-spec espera `<app_id>.desktop`, e o GNOME Shell tenta esse casamento direto
antes de cair no fallback por `StartupWMClass`). Rodar de `target/release/` (sem instalar)
ainda não registra o `.desktop` em lugar nenhum que o shell procure — para o dock reconhecer
o app de verdade é preciso ou instalar o `.rpm` (que já copia o `.desktop`/ícone para
`/usr/share/`, ver §3) ou, em desenvolvimento, copiar
`packaging/linux/cardeal-desktop.desktop` (com o `Exec=` apontando pro binário local) para
`~/.local/share/applications/` e o ícone para
`~/.local/share/icons/hicolor/256x256/apps/cardeal.png`, seguido de
`update-desktop-database ~/.local/share/applications`.

**Windows:** o ícone que o Explorer, o atalho fixado e o Gerenciador de Tarefas mostram vem de um
recurso embutido no `.exe`, não do ícone que o `eframe` define depois que a janela abre
(`with_icon`). O `build.rs` do `cardeal-desktop` embute `assets/marca/lunno.ico` e os dados do
produto (nome "Lunno", versão do workspace) com a crate `winresource`; fora do Windows ele não
faz nada.
