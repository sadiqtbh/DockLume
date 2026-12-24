; The dock (docklume.exe) is a bundled sidecar, not the Tauri main binary, so the
; installer stops and starts it itself.

; Quits the dock, gives the Windows taskbar back and waits for every
; docklume.exe (dock and watchdog) to exit, so its file can be replaced.
!macro DOCKLUME_STOP_DOCK
  ${If} ${FileExists} "$INSTDIR\docklume.exe"
    ExecWait '"$INSTDIR\docklume.exe" --restore'
    StrCpy $R8 0
    ${Do}
      nsis_tauri_utils::FindProcessCurrentUser "docklume.exe"
      Pop $R9
      ${If} $R9 <> 0
        ${Break}
      ${EndIf}
      ${If} $R8 >= 50
        ; Still running after 5 s: force it, then restore the taskbar the
        ; killed watchdog can no longer restore.
        nsis_tauri_utils::KillProcessCurrentUser "docklume.exe"
        Pop $R9
        Sleep 300
        ExecWait '"$INSTDIR\docklume.exe" --restore'
        ${Break}
      ${EndIf}
      Sleep 100
      IntOp $R8 $R8 + 1
    ${Loop}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro DOCKLUME_STOP_DOCK
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; The dock itself turns on "Open Docklume at login" the first time it runs,
  ; for the user it runs as, and leaves it off if they turned it off.
  ; Unelevated, even if the installer was run as administrator.
  nsis_tauri_utils::RunAsUser "$INSTDIR\docklume.exe" ""
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro DOCKLUME_STOP_DOCK
  ; Removes the logon task (and an older Run entry), which would otherwise
  ; keep pointing at the deleted docklume.exe. Updates keep it.
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\docklume.exe"
    ExecWait '"$INSTDIR\docklume.exe" --autostart off'
  ${EndIf}
  ${If} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$INSTDIR\docklume.exe"
    ExecWait '"$INSTDIR\docklume.exe" --restore-taskbar-size'
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    SetShellVarContext current
    ; The icon cache is always disposable.
    RmDir /r "$LOCALAPPDATA\Docklume"
    ; Where Docklume remembers that it starts with Windows.
    DeleteRegKey HKCU "Software\Docklume"
    ${If} $DeleteAppDataCheckboxState = 1
      RmDir /r "$APPDATA\Docklume"
    ${EndIf}
  ${EndIf}
!macroend

