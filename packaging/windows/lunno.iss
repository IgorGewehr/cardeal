; Instalador do Lunno para Windows (Inno Setup 6). Gerado por `cargo xtask empacotar-windows`,
; que passa os caminhos e a versão por /D. Ver docs/build/empacotamento.md §5.
;
; Instala por usuário, sem pedir administrador, em %LOCALAPPDATA%\Programs\Lunno: é o que deixa
; o autoatualizador trocar o executável sozinho (numa pasta do sistema ele precisaria de
; permissão que o app nunca pede). Os dados ficam em %APPDATA%\Lunno, fora da pasta do
; programa: desinstalar não apaga a base do cliente.

#ifndef Versao
  #error "Passe /DVersao=x.y.z (o cargo xtask empacotar-windows faz isso)"
#endif
#ifndef Exe
  #error "Passe /DExe=<caminho do cardeal-desktop.exe>"
#endif
#ifndef Icone
  #error "Passe /DIcone=<caminho do lunno.ico>"
#endif
#ifndef Saida
  #define Saida "."
#endif

[Setup]
; Identidade fixa do produto: é por ela que o Windows reconhece uma atualização da mesma
; instalação. Nunca mude.
AppId={{4E056124-8F33-4193-8E8E-D73D465D362D}
AppName=Lunno
AppVersion={#Versao}
AppVerName=Lunno {#Versao}
AppPublisher=Lunno
VersionInfoVersion={#Versao}
VersionInfoProductName=Lunno
VersionInfoDescription=Instalador do Lunno
DefaultDirName={autopf}\Lunno
DefaultGroupName=Lunno
DisableProgramGroupPage=yes
DisableDirPage=auto
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; O app desenha com DirectX 12 ou Vulkan: Windows 10 em diante.
MinVersion=10.0
SetupIconFile={#Icone}
UninstallDisplayIcon={app}\Lunno.exe
UninstallDisplayName=Lunno
OutputDir={#Saida}
OutputBaseFilename=Lunno-Instalador
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; Se o Lunno estiver aberto durante uma reinstalação, o instalador pede para fechá-lo.
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "atalho"; Description: "Criar um atalho na área de trabalho"; GroupDescription: "Atalhos:"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "Lunno.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Lunno"; Filename: "{app}\Lunno.exe"
Name: "{autodesktop}\Lunno"; Filename: "{app}\Lunno.exe"; Tasks: atalho

[Run]
Filename: "{app}\Lunno.exe"; Description: "Abrir o Lunno agora"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Sobras de uma autoatualização (ver cardeal_cliente::atualizador).
Type: files; Name: "{app}\Lunno.antigo"
Type: files; Name: "{app}\Lunno.novo"
