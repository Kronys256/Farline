; Installer hooks (Tauri NSIS). The installer is per machine, so these run
; elevated: they register the privileged manager service after the files are
; copied, and remove it before they are deleted. The interface itself is never
; started elevated.
;
; The names below spell the product out: scripts/rename.ps1 rewrites them.

!define APP_SERVICE_EXE "farline-service.exe"
!define APP_RUN_VALUE "Farline"
!define APP_TOKEN_CREDENTIAL "farline/nord-access-token"

Var AppServiceExit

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
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Removes the tunnel (and its network adapter), the manager service, its
  ; firewall session and its data under ProgramData.
  DetailPrint "Removing the service"
  nsExec::ExecToLog '"$INSTDIR\${APP_SERVICE_EXE}" uninstall'
  Pop $AppServiceExit
  ; Start with Windows (set by the app for the current user).
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APP_RUN_VALUE}"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; "Delete the application data" ticked: also erase the access token from the
  ; Credential Manager (the uninstaller runs for the same Windows user).
  ${If} $DeleteAppDataCheckboxState = 1
    nsExec::ExecToLog 'cmdkey.exe /delete:${APP_TOKEN_CREDENTIAL}'
    Pop $AppServiceExit
  ${EndIf}
!macroend
