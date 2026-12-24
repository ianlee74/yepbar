; The app registers these at startup. Remove them on uninstall.
!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\yepbar.prototype"
  DeleteRegKey HKCU "Software\Classes\CLSID\{6B1D7C52-3F0E-4E4B-9C57-52B0A3D9E1F4}"
!macroend
