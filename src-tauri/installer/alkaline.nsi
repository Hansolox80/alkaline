; Instalador de um clique. É um modelo do Tauri (`bundle.windows.nsis.template`): ele preenche os trechos entre
; chaves duplas e chama o makensis.
;
; Não há páginas nem perguntas: instala só para a pessoa atual, sem Admin, e abre o app no fim.
; Opções: /S em silêncio (instalar e remover); /D=C:\pasta, sem aspas e por último, escolhe a pasta.

Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
SetCompressor /SOLID lzma
RequestExecutionLevel user

!include MUI2.nsh
!include LogicLib.nsh
!include nsDialogs.nsh
!include WinVer.nsh
!include x64.nsh

!define NAME "{{product_name}}"
!define VERSION "{{version}}"
!define EXE "{{main_binary_name}}.exe"
; O nome entra em caminhos que a remoção apaga: vazio, apagaria a pasta de todos os programas.
!if "${NAME}" == ""
  !error "Falta o nome do produto."
!endif
!define REG "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"

Name "${NAME}"
OutFile "{{out_file}}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${REG}" "InstallLocation"
BrandingText " "
; A fonte padrão do NSIS não tem negrito próprio, e o título sai borrado.
SetFont "Segoe UI" 9
ShowInstDetails nevershow
ShowUninstDetails nevershow
AutoCloseWindow true ; só vale na instalação: a remoção termina com uma confirmação

VIProductVersion "{{version_with_build}}"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "Instalador do ${NAME}"
VIAddVersionKey "LegalCopyright" "{{copyright}}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!define MUI_ICON "{{installer_icon}}"
!define MUI_UNICON "{{installer_icon}}"

!define MUI_PAGE_HEADER_TEXT "Instalando o ${NAME}"
!define MUI_PAGE_HEADER_SUBTEXT "Leva alguns segundos. Ele abre sozinho no fim."
!insertmacro MUI_PAGE_INSTFILES

UninstPage custom un.Options un.OptionsLeave
!define MUI_PAGE_HEADER_TEXT "Removendo o ${NAME}"
!define MUI_PAGE_HEADER_SUBTEXT "Leva alguns segundos."
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "O ${NAME} foi removido"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "Pode fechar esta janela."
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "PortugueseBR"

; Uma frase por etapa, no lugar do nome de cada arquivo.
!macro Say TEXT
  SetDetailsPrint textonly
  DetailPrint "${TEXT}"
  SetDetailsPrint none
!macroend
!define Say "!insertmacro Say"

; ───────────── Instalação ─────────────

Function .onInit
  ${IfNot} ${AtLeastWin10}
  ${OrIfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "O ${NAME} precisa do Windows 10 ou 11 de 64 bits." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

; O Windows não deixa trocar um programa aberto. Espera ele sair e, se preciso, pede para fechar.
Function WaitClosed
  StrCpy $R0 0
  ${While} ${FileExists} "$INSTDIR\${EXE}"
    ClearErrors
    FileOpen $R1 "$INSTDIR\${EXE}" a
    ${IfNot} ${Errors}
      FileClose $R1
      ${Break}
    ${EndIf}
    IntOp $R0 $R0 + 1
    ${If} $R0 > 20
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "O ${NAME} ainda está aberto. Feche pelo ícone ao lado do relógio e tente de novo." /SD IDCANCEL IDRETRY retry
      SetErrorLevel 1
      Quit
      retry:
      StrCpy $R0 0
    ${EndIf}
    Sleep 500
  ${EndWhile}
FunctionEnd

Section
  ${Say} "Preparando..."
  SetOutPath "$INSTDIR"
  StrCpy $R9 "new"
  ${If} ${FileExists} "$INSTDIR\uninstall.exe"
  ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
    StrCpy $R9 "update"
    ${Say} "Fechando a versão aberta..."
    ; A versão aberta sai do jeito certo: devolve ventoinhas, luzes e limites antes de fechar.
    ExecWait '"$INSTDIR\${EXE}" --quit'
    Call WaitClosed
    RMDir /r "$INSTDIR\sensors"
    RMDir /r "$INSTDIR\icue"
  ${EndIf}

  ${Say} "Copiando os arquivos..."
  File "/oname=${EXE}" "{{no-escape main_binary_path}}"
  {{#each resources_dirs}}
  CreateDirectory "$INSTDIR\\{{this}}"
  {{/each}}
  {{#each resources}}
  File /a "/oname={{this.[1]}}" "{{no-escape @key}}"
  {{/each}}
  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKCU "${REG}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${REG}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${REG}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${REG}" "Publisher" "{{manufacturer}}"
  WriteRegStr HKCU "${REG}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REG}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${REG}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${REG}" "NoModify" 1
  WriteRegDWORD HKCU "${REG}" "NoRepair" 1
  WriteRegDWORD HKCU "${REG}" "EstimatedSize" {{estimated_size}}

  ; Em uma atualização, atalho apagado pela pessoa continua apagado.
  ${If} $R9 == "new"
    CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXE}"
    CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${EXE}"
  ${EndIf}

  ; Só uma cópia abre por vez: se a versão portátil estiver em uso, ela dá lugar a esta.
  ExecWait '"$INSTDIR\${EXE}" --quit'
  ${Say} "Conferindo se o Windows tem o WebView2..."
  ; Alguns Windows 10 não têm. Se a instalação falhar, o app avisa ao abrir.
  ${If} ${Silent}
    ExecWait '"$INSTDIR\${EXE}" --webview2 --quiet'
  ${Else}
    ExecWait '"$INSTDIR\${EXE}" --webview2'
  ${EndIf}
SectionEnd

Function .onInstSuccess
  ${IfNot} ${Silent}
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
FunctionEnd

; ───────────── Remoção ─────────────

Var RestoreBox
Var Restore
Var DataBox
Var DeleteData

Function un.onInit
  StrCpy $Restore ${BST_CHECKED}
  StrCpy $DeleteData ${BST_UNCHECKED}
FunctionEnd

Function un.Options
  !insertmacro MUI_HEADER_TEXT "Remover o ${NAME}" "Escolha o que acontece com os ajustes e com os seus dados."
  nsDialogs::Create 1018
  Pop $0

  ${NSD_CreateCheckbox} 0 10u 100% 12u "Devolver ao Windows os valores originais"
  Pop $RestoreBox
  ${NSD_SetState} $RestoreBox $Restore
  ${NSD_CreateLabel} 12u 24u -12u 20u "Desfaz os ajustes que ainda valem, os mesmos da tela Restaurar. Se algum precisar de Administrador, o Windows pede a confirmação."
  Pop $0

  ${NSD_CreateCheckbox} 0 58u 100% 12u "Apagar também históricos, perfis e configurações"
  Pop $DataBox
  ${NSD_SetState} $DataBox $DeleteData
  ${NSD_CreateLabel} 12u 72u -12u 20u "Eles existem só neste PC, junto com os valores originais do Windows. Sem marcar, uma nova instalação continua de onde parou."
  Pop $0

  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:Remover"
  nsDialogs::Show
FunctionEnd

Function un.OptionsLeave
  ${NSD_GetState} $RestoreBox $Restore
  ${NSD_GetState} $DataBox $DeleteData
FunctionEnd

Section Uninstall
  ${Say} "Fechando o ${NAME}..."
  ExecWait '"$INSTDIR\${EXE}" --quit'

  ${Say} "Desfazendo os ajustes..."
  StrCpy $R1 "--uninstall"
  ${If} $Restore = ${BST_CHECKED}
    StrCpy $R1 "$R1 --restore"
  ${EndIf}
  ${If} ${Silent}
    StrCpy $R1 "$R1 --quiet"
  ${EndIf}
  StrCpy $R0 0
  ExecWait '"$INSTDIR\${EXE}" $R1' $R0
  ${If} $R0 = 2 ; a pessoa desistiu ao ver o que não pôde ser desfeito
    SetErrorLevel 1
    Quit
  ${EndIf}
  ${If} $R0 = 1 ; ainda há valores originais no histórico
    StrCpy $DeleteData ${BST_UNCHECKED}
  ${EndIf}

  ${Say} "Apagando os arquivos..."
  Delete "$INSTDIR\${EXE}"
  {{#each resources}}
  Delete "$INSTDIR\\{{this.[1]}}"
  {{/each}}
  {{#each resources_ancestors}}
  RMDir "$INSTDIR\\{{this}}"
  {{/each}}
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  DeleteRegKey HKCU "${REG}"

  ${If} $DeleteData = ${BST_CHECKED}
    RMDir /r "$APPDATA\${NAME}"
    RMDir /r "$LOCALAPPDATA\{{bundle_id}}"
  ${EndIf}
  ${Say} "Pronto."
SectionEnd
