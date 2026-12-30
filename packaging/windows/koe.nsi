Unicode true
!include "WinMessages.nsh"
!include "LogicLib.nsh"
!define APPKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Koe"
Name "Koe"
OutFile "..\..\release\Koe-${VERSION}-windows-x64-setup.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Koe"
Icon "..\..\crates\koe-app\assets\icon.ico"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Koe"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Koe Setup"
VIAddVersionKey "LegalCopyright" "Koe contributors"
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

!macro StopKoe
  IfFileExists "$INSTDIR\koe-ctl.exe" 0 done
  nsExec::ExecToLog /TIMEOUT=10000 '"$INSTDIR\koe-ctl.exe" quit'
  Pop $0
  Sleep 750
  done:
!macroend

!macro ChangePath option
  InitPluginsDir
  File /oname=$PLUGINSDIR\path.ps1 "path.ps1"
  nsExec::ExecToLog '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\path.ps1" -Directory "$INSTDIR" ${option}'
  Pop $0
  ${If} $0 != 0
    SetErrorLevel 1
    Abort "Cannot update user PATH"
  ${EndIf}
  SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=5000
!macroend

Section
  SetShellVarContext current
  !insertmacro StopKoe
  SetOutPath "$INSTDIR"
  File "..\..\target\release\koe.exe"
  File "..\..\target\release\koe-ctl.exe"
  File "..\..\LICENSE"
  File "..\..\crates\koe-app\assets\fonts\OFL.txt"
  File "..\..\crates\koe-app\assets\fonts\JetBrainsMono-OFL.txt"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Koe.lnk" "$INSTDIR\koe.exe"
  WriteRegStr HKCU "${APPKEY}" "DisplayName" "Koe"
  WriteRegStr HKCU "${APPKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${APPKEY}" "DisplayIcon" "$INSTDIR\koe.exe"
  WriteRegStr HKCU "${APPKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${APPKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${APPKEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${APPKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${APPKEY}" "NoRepair" 1
  !insertmacro ChangePath ""
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  !insertmacro StopKoe
  !insertmacro ChangePath "-Remove"
  Delete "$SMPROGRAMS\Koe.lnk"
  Delete "$INSTDIR\koe.exe"
  Delete "$INSTDIR\koe-ctl.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\OFL.txt"
  Delete "$INSTDIR\JetBrainsMono-OFL.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${APPKEY}"
SectionEnd
