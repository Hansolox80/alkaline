; One-click installer. It is a Tauri template (`bundle.windows.nsis.template`): Tauri fills in the parts between double
; braces and calls makensis.
;
; There are no pages and no questions: it installs only for the current person, without Admin, and opens the app at the end.
; On a fresh installation the app starts with its Setup Wizard, which is where the choices are.
; Options: /S runs in silence (install and remove); /D=C:\folder, without quotes and last, picks the folder.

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
; The name goes into paths that the removal deletes: empty, it would delete the folder of every program.
!if "${NAME}" == ""
  !error "The product name is missing."
!endif
!define REG "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"

Name "${NAME}"
OutFile "{{out_file}}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${REG}" "InstallLocation"
BrandingText " "
; The default font of NSIS has no bold of its own, and the title comes out blurred.
SetFont "Segoe UI" 9
ShowInstDetails nevershow
ShowUninstDetails nevershow
AutoCloseWindow true ; only for the installation: the removal ends with a confirmation

VIProductVersion "{{version_with_build}}"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME} setup"
VIAddVersionKey "LegalCopyright" "{{copyright}}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!define MUI_ICON "{{installer_icon}}"
!define MUI_UNICON "{{installer_icon}}"

!define MUI_PAGE_HEADER_TEXT "$(Installing)"
!define MUI_PAGE_HEADER_SUBTEXT "$(InstallingMore)"
!insertmacro MUI_PAGE_INSTFILES

UninstPage custom un.Options un.OptionsLeave
!define MUI_PAGE_HEADER_TEXT "$(Removing)"
!define MUI_PAGE_HEADER_SUBTEXT "$(RemovingMore)"
!define MUI_INSTFILESPAGE_FINISHHEADER_TEXT "$(Removed)"
!define MUI_INSTFILESPAGE_FINISHHEADER_SUBTEXT "$(RemovedMore)"
!insertmacro MUI_UNPAGE_INSTFILES

; NSIS follows the language of Windows. The first one here is used for every other language.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "PortugueseBR"

!macro Text ID EN PT
  LangString ${ID} ${LANG_ENGLISH} "${EN}"
  LangString ${ID} ${LANG_PORTUGUESEBR} "${PT}"
!macroend
!define Text "!insertmacro Text"

${Text} Installing "Installing ${NAME}" "Instalando o ${NAME}"
${Text} InstallingMore "It takes a few seconds and opens by itself at the end." "Leva alguns segundos. Ele abre sozinho no fim."
${Text} NeedsWindows "${NAME} needs 64-bit Windows 10 or 11." "O ${NAME} precisa do Windows 10 ou 11 de 64 bits."
${Text} StillOpen "${NAME} is still open. Close it from its icon next to the clock and try again." "O ${NAME} ainda está aberto. Feche pelo ícone ao lado do relógio e tente de novo."
${Text} Preparing "Getting ready..." "Preparando..."
${Text} ClosingOld "Closing the open version..." "Fechando a versão aberta..."
${Text} Copying "Copying the files..." "Copiando os arquivos..."
${Text} CheckingWebView "Checking if Windows has WebView2..." "Conferindo se o Windows tem o WebView2..."
${Text} RemoveTitle "Remove ${NAME}" "Remover o ${NAME}"
${Text} RemoveMore "Choose what happens to the changes and to your data." "Escolha o que acontece com os ajustes e com os seus dados."
${Text} RestoreBox "Give Windows back its original values" "Devolver ao Windows os valores originais"
${Text} RestoreMore "Undoes the changes still in effect, the same ones on the Restore screen. If any of them needs an Administrator, Windows asks for confirmation." "Desfaz os ajustes que ainda valem, os mesmos da tela Restaurar. Se algum precisar de Administrador, o Windows pede a confirmação."
${Text} DataBox "Also delete history, profiles and settings" "Apagar também históricos, perfis e configurações"
${Text} DataMore "They exist only on this PC, together with the original values of Windows. If you leave this unchecked, a new installation picks up where you left off." "Eles existem só neste PC, junto com os valores originais do Windows. Sem marcar, uma nova instalação continua de onde parou."
${Text} RemoveButton "Remove" "Remover"
${Text} Removing "Removing ${NAME}" "Removendo o ${NAME}"
${Text} RemovingMore "It takes a few seconds." "Leva alguns segundos."
${Text} Closing "Closing ${NAME}..." "Fechando o ${NAME}..."
${Text} Undoing "Undoing the changes..." "Desfazendo os ajustes..."
${Text} Deleting "Deleting the files..." "Apagando os arquivos..."
${Text} Done "Done." "Pronto."
${Text} Removed "${NAME} was removed" "O ${NAME} foi removido"
${Text} RemovedMore "You can close this window." "Pode fechar esta janela."

; One sentence per step, in place of the name of each file.
!macro Say TEXT
  SetDetailsPrint textonly
  DetailPrint "${TEXT}"
  SetDetailsPrint none
!macroend
!define Say "!insertmacro Say"

; ───────────── Installation ─────────────

Function .onInit
  ${IfNot} ${AtLeastWin10}
  ${OrIfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "$(NeedsWindows)" /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

; Windows doesn't let an open program be replaced. Waits for it to exit and, if needed, asks the person to close it.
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
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(StillOpen)" /SD IDCANCEL IDRETRY retry
      SetErrorLevel 1
      Quit
      retry:
      StrCpy $R0 0
    ${EndIf}
    Sleep 500
  ${EndWhile}
FunctionEnd

Section
  ${Say} "$(Preparing)"
  SetOutPath "$INSTDIR"
  StrCpy $R9 "new"
  ${If} ${FileExists} "$INSTDIR\uninstall.exe"
  ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
    StrCpy $R9 "update"
    ${Say} "$(ClosingOld)"
    ; The open version leaves the right way: it gives back fans, lights and limits before closing.
    ExecWait '"$INSTDIR\${EXE}" --quit'
    Call WaitClosed
    RMDir /r "$INSTDIR\sensors"
    RMDir /r "$INSTDIR\icue"
  ${EndIf}

  ${Say} "$(Copying)"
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

  ; On an update, a shortcut that the person deleted stays deleted.
  ${If} $R9 == "new"
    CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXE}"
    CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${EXE}"
  ${EndIf}

  ; Only one copy opens at a time: if the portable version is in use, it gives way to this one.
  ExecWait '"$INSTDIR\${EXE}" --quit'
  ${Say} "$(CheckingWebView)"
  ; Some Windows 10 PCs don't have it. If the installation fails, the app says so when it opens.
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

; ───────────── Removal ─────────────

Var RestoreBox
Var Restore
Var DataBox
Var DeleteData

Function un.onInit
  StrCpy $Restore ${BST_CHECKED}
  StrCpy $DeleteData ${BST_UNCHECKED}
  ; The language picked inside the app wins over the one of Windows. Without the file, nothing changes.
  ClearErrors
  FileOpen $0 "$APPDATA\${NAME}\config.json" r
  ${DoUntil} ${Errors}
    FileRead $0 $1
    StrCpy $1 $1 16 ; `  "language": "en",` or `  "language": "pt-BR",`
    StrCpy $2 $1 14
    ${If} $2 == '  "language": '
      StrCpy $2 $1 1 15
      ${If} $2 == "p"
        StrCpy $LANGUAGE ${LANG_PORTUGUESEBR}
      ${Else}
        StrCpy $LANGUAGE ${LANG_ENGLISH}
      ${EndIf}
      ${Break}
    ${EndIf}
  ${Loop}
  FileClose $0
FunctionEnd

Function un.Options
  !insertmacro MUI_HEADER_TEXT "$(RemoveTitle)" "$(RemoveMore)"
  nsDialogs::Create 1018
  Pop $0

  ${NSD_CreateCheckbox} 0 10u 100% 12u "$(RestoreBox)"
  Pop $RestoreBox
  ${NSD_SetState} $RestoreBox $Restore
  ${NSD_CreateLabel} 12u 24u -12u 20u "$(RestoreMore)"
  Pop $0

  ${NSD_CreateCheckbox} 0 58u 100% 12u "$(DataBox)"
  Pop $DataBox
  ${NSD_SetState} $DataBox $DeleteData
  ${NSD_CreateLabel} 12u 72u -12u 20u "$(DataMore)"
  Pop $0

  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:$(RemoveButton)"
  nsDialogs::Show
FunctionEnd

Function un.OptionsLeave
  ${NSD_GetState} $RestoreBox $Restore
  ${NSD_GetState} $DataBox $DeleteData
FunctionEnd

Section Uninstall
  ${Say} "$(Closing)"
  ExecWait '"$INSTDIR\${EXE}" --quit'

  ${Say} "$(Undoing)"
  StrCpy $R1 "--uninstall"
  ${If} $Restore = ${BST_CHECKED}
    StrCpy $R1 "$R1 --restore"
  ${EndIf}
  ${If} ${Silent}
    StrCpy $R1 "$R1 --quiet"
  ${EndIf}
  StrCpy $R0 0
  ExecWait '"$INSTDIR\${EXE}" $R1' $R0
  ${If} $R0 = 2 ; the person gave up after seeing what could not be undone
    SetErrorLevel 1
    Quit
  ${EndIf}
  ${If} $R0 = 1 ; there are still original values in the history
    StrCpy $DeleteData ${BST_UNCHECKED}
  ${EndIf}

  ${Say} "$(Deleting)"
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

  ; The AI engine that alkaline downloaded: a part of the program, not data of the person.
  RMDir /r "$LOCALAPPDATA\${NAME}\runtime"
  RMDir "$LOCALAPPDATA\${NAME}"

  ${If} $DeleteData = ${BST_CHECKED}
    RMDir /r "$APPDATA\${NAME}"
    RMDir /r "$LOCALAPPDATA\${NAME}"
    RMDir /r "$LOCALAPPDATA\{{bundle_id}}"
  ${EndIf}
  ${Say} "$(Done)"
SectionEnd
