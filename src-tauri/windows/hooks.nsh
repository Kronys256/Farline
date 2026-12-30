; Installer hooks (Tauri NSIS). The installer is per machine, so these run
; elevated: they register the privileged manager service after the files are
; copied, and remove it before they are deleted. The interface itself is never
; started elevated.
;
; Shortcuts go to the profile of the user running the installer, not to the
; all-users folders: the app (never elevated) can then add or remove them from
; its settings at any time.
;
; Saved as UTF-8 with a byte order mark: makensis reads a file without one in
; the system code page, which would garble the translated texts.
;
; The names below spell the product out: scripts/rename.ps1 rewrites them.

!define APP_SERVICE_EXE "farline-service.exe"
!define APP_RUN_VALUE "Farline"
!define APP_TOKEN_CREDENTIAL "farline/nord-access-token"
!define APP_KEY_CREDENTIAL "farline/wireguard-key"

Var AppServiceExit
Var AppStartMenuBox

!macro NSIS_HOOK_PREINSTALL
  ; Upgrade or reinstall over a previous version (or a development install in
  ; the same folder): stop and remove its services so the files can be replaced.
  ${If} ${FileExists} "$INSTDIR\${APP_SERVICE_EXE}"
    DetailPrint "Stopping the previous service"
    nsExec::ExecToLog '"$INSTDIR\${APP_SERVICE_EXE}" uninstall'
    Pop $AppServiceExit
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  DetailPrint "Installing the service"
  nsExec::ExecToLog '"$INSTDIR\${APP_SERVICE_EXE}" install'
  Pop $AppServiceExit
  ${If} $AppServiceExit != 0
    MessageBox MB_ICONSTOP|MB_OK "The background service could not be installed (exit code $AppServiceExit). The app cannot connect until it is: run the installer again, or see the README." /SD IDOK
  ${EndIf}

  ; The template has just made all-users shortcuts: replace them with the
  ; user's own. With a finish page, its boxes decide; without one (passive or
  ; silent install), both are made, unless /NS or an update says otherwise.
  Call AppRemoveAllUsersShortcuts
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${If} $UpdateMode <> 1
    ${AndIf} $NoShortcutMode <> 1
      Call AppCreateDesktopShortcut
      Call AppCreateStartMenuShortcut
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREFINISHPAGE
  ; The desktop box makes the user's own shortcut; a second box, below it,
  ; does the same for the Start menu. Both are ticked by default.
  !undef MUI_FINISHPAGE_SHOWREADME_FUNCTION
  !define MUI_FINISHPAGE_SHOWREADME_FUNCTION AppCreateDesktopShortcut
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW AppFinishShow
  !define MUI_PAGE_CUSTOMFUNCTION_LEAVE AppFinishLeave

  Function AppCreateDesktopShortcut
    SetShellVarContext current
    CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
    SetShellVarContext all
  FunctionEnd

  Function AppCreateStartMenuShortcut
    SetShellVarContext current
    CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    SetShellVarContext all
  FunctionEnd

  Function AppRemoveAllUsersShortcuts
    SetShellVarContext all
    !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $ShortcutTargetMatches
    ${If} $ShortcutTargetMatches = 1
      Delete "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
    !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $ShortcutTargetMatches
    ${If} $ShortcutTargetMatches = 1
      Delete "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
  FunctionEnd

  Function AppFinishShow
    ; Below the "run" (90u) and "desktop shortcut" (110u) boxes of the MUI page.
    ${If} $LANGUAGE = 1036
      StrCpy $0 "Créer un raccourci dans le menu Démarrer"
    ${ElseIf} $LANGUAGE = 1031
      StrCpy $0 "Verknüpfung im Startmenü erstellen"
    ${ElseIf} $LANGUAGE = 1034
      StrCpy $0 "Crear un acceso directo en el menú Inicio"
    ${ElseIf} $LANGUAGE = 1040
      StrCpy $0 "Crea un collegamento nel menu Start"
    ${ElseIf} $LANGUAGE = 1046
      StrCpy $0 "Criar um atalho no menu Iniciar"
    ${Else}
      StrCpy $0 "Create a Start menu shortcut"
    ${EndIf}
    ${NSD_CreateCheckbox} 120u 130u 195u 10u "$0"
    Pop $AppStartMenuBox
    SetCtlColors $AppStartMenuBox "${MUI_TEXTCOLOR}" "${MUI_BGCOLOR}"
    ${NSD_Check} $AppStartMenuBox
  FunctionEnd

  Function AppFinishLeave
    ${NSD_GetState} $AppStartMenuBox $0
    ${If} $0 = ${BST_CHECKED}
      Call AppCreateStartMenuShortcut
    ${EndIf}
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Removes the tunnel (and its network adapter), the manager service, its
  ; firewall session and its data under ProgramData.
  DetailPrint "Removing the service"
  nsExec::ExecToLog '"$INSTDIR\${APP_SERVICE_EXE}" uninstall'
  Pop $AppServiceExit
  ; Start with Windows (set by the app for the current user).
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APP_RUN_VALUE}"
  ; Notification sender registered by the app for the current user.
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\${BUNDLEID}"
  ; The user's own shortcuts (the template removes the all-users ones). An
  ; update keeps them, as the template does.
  ${If} $UpdateMode <> 1
    SetShellVarContext current
    !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $ShortcutTargetMatches
    ${If} $ShortcutTargetMatches = 1
      Delete "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
    !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $ShortcutTargetMatches
    ${If} $ShortcutTargetMatches = 1
      !insertmacro UnpinShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      Delete "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}
    SetShellVarContext all
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; "Delete the application data" ticked: also erase the access token and the key from the
  ; Credential Manager (the uninstaller runs for the same Windows user).
  ${If} $DeleteAppDataCheckboxState = 1
    nsExec::ExecToLog 'cmdkey.exe /delete:${APP_TOKEN_CREDENTIAL}'
    Pop $AppServiceExit
    nsExec::ExecToLog 'cmdkey.exe /delete:${APP_KEY_CREDENTIAL}'
    Pop $AppServiceExit
  ${EndIf}
!macroend
