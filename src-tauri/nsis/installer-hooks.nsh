; Installer hooks for the Tauri NSIS bundle.
;
; The previous Electron build was installed with Squirrel into
; %LOCALAPPDATA%\portyoshka. That is the same directory as the Tauri per-user
; install location (%LOCALAPPDATA%\Portyoshka) on Windows, so users upgrading
; from the 1.3.8 Electron build can end up with Squirrel debris inside
; $INSTDIR - especially when the "Uninstall before installing" step reports
; "Unable to uninstall!" (Squirrel finishes the uninstall but returns a
; non-zero exit code, which the NSIS wrapper reports as a failure).
;
; This hook removes those leftovers before Tauri writes its files. It only
; touches paths owned by the old Squirrel install, so it is a no-op on a
; normal Tauri install/update.

!macro NSIS_HOOK_PREINSTALL
  ; Squirrel's updater/uninstaller and its bookkeeping files.
  Delete "$INSTDIR\Update.exe"
  Delete "$INSTDIR\squirrel.exe"
  Delete "$INSTDIR\.dead"

  ; Squirrel's package cache.
  RMDir /r "$INSTDIR\packages"

  ; Squirrel keeps one app-<version> directory per release.
  Push $R0
  Push $R1
  FindFirst $R0 $R1 "$INSTDIR\app-*"
  portyoshka_squirrel_app_loop:
    StrCmp $R1 "" portyoshka_squirrel_app_done
    ; Handle both stray files and directories named app-*.
    Delete "$INSTDIR\$R1"
    RMDir /r "$INSTDIR\$R1"
    FindNext $R0 $R1
    Goto portyoshka_squirrel_app_loop
  portyoshka_squirrel_app_done:
  FindClose $R0
  Pop $R1
  Pop $R0

  ; Clear the old Squirrel uninstall entry. Tauri writes its own uninstall data
  ; under this same key immediately after this hook, so only stale Squirrel
  ; values (version, Update.exe uninstall string) are dropped.
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\portyoshka"
!macroend
