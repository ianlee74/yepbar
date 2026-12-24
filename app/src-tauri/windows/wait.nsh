; Something else, probably a virus scan, can hold the program file for a moment after the app closes. Tauri's check then reports that it has
; no permission to close the app, and a silent install, uninstall or update gives up. So wait up to 5 seconds first.
!macro WAIT_FOR_SCANNERS
  !define WaitID ${__LINE__}
  StrCpy $4 0
  wait_${WaitID}:
    StrCpy $5 0
    !insertmacro RestartManager_StartSession $RestartManagerSession
    ${If} $RestartManagerSession != ""
      !insertmacro RestartManager_RegisterFile $RestartManagerSession "$INSTDIR\${MAINBINARYNAME}.exe"
      ${If} $0 = 0
        System::Call 'RSTRTMGR::RmGetList(p $RestartManagerSession, *i .r1, *i .r2, p 0, *i .r3) i .r0'
        ${If} $0 = ${ERROR_MORE_DATA}
          IntOp $5 $3 & ${RmRebootReasonPermissionDenied}
        ${EndIf}
      ${EndIf}
      !insertmacro RestartManager_EndSession $RestartManagerSession
    ${EndIf}
    ${If} $5 <> 0
    ${AndIf} $4 < 20
      IntOp $4 $4 + 1
      Sleep 250
      Goto wait_${WaitID}
    ${EndIf}
  !undef WaitID
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro WAIT_FOR_SCANNERS
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro WAIT_FOR_SCANNERS
!macroend
