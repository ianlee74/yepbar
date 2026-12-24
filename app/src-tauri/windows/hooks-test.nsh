!include "${__FILEDIR__}\wait.nsh"

; The app registers these at startup so Windows can start it from a notification button.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    DeleteRegKey HKCU "Software\Classes\AppUserModelId\io.github.ianlee74.yepbar.test"
    DeleteRegKey HKCU "Software\Classes\CLSID\{0C5D2C0B-8E0D-4C2C-9B0A-6D5B8C1F7E43}"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Yepbar Test"
  ${EndIf}
!macroend
