Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "WordFunc.nsh"
!include "FileFunc.nsh"
Name "LaunchPad"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\LaunchPad"
InstallDirRegKey HKCU "Software\LaunchPad\Installation" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Icon "${ICON}"
VIProductVersion "${NUMERIC}"
VIAddVersionKey "ProductName" "LaunchPad"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "LaunchPad Setup"
VIAddVersionKey "LegalCopyright" "LaunchPad"
!define MUI_FINISHPAGE_RUN "$INSTDIR\LaunchPad.exe"
!define MUI_ICON "${ICON}"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"
LangString Blocked ${LANG_SIMPCHINESE} "请退出旧版本并检查目录权限。无法覆盖更高版本。"
LangString Blocked ${LANG_ENGLISH} "Close LaunchPad and check directory permissions. Downgrades are not supported."
Function .onInit
  ReadRegStr $0 HKCU "Software\LaunchPad\Installation" "InstallLocation"
  IfFileExists "$0\LaunchPad.exe" found
  ReadRegStr $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "LaunchPad"
  ${GetParameters} $2
  ${If} $1 != ""
    ${WordFind} $1 '$\"' "+1" $0
    ${GetParent} "$0" $0
    IfFileExists "$0\LaunchPad.exe" found
  ${EndIf}
  Return
  found:
  StrCpy $INSTDIR "$0"
FunctionEnd
Section "LaunchPad"
  SetShellVarContext current
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "${PAYLOAD}\LaunchPad.exe"
  File /nonfatal "${PAYLOAD}\WebView2Loader.dll"
  IfFileExists "$INSTDIR\LaunchPad.exe" 0 install
  ${GetFileVersion} "$INSTDIR\LaunchPad.exe" $0
  ${VersionCompare} "$0" "${NUMERIC}" $1
  StrCmp $1 "1" failed
  ExecWait '"$PLUGINSDIR\LaunchPad.exe" --request-exit' $0
  StrCmp $0 "0" 0 failed
  install:
  SetOutPath "$INSTDIR"
  IfFileExists "$INSTDIR\LaunchPad.exe.previous" failed
  IfFileExists "$INSTDIR\WebView2Loader.dll.previous" failed
  ClearErrors
  IfFileExists "$INSTDIR\LaunchPad.exe" 0 +2
  Rename "$INSTDIR\LaunchPad.exe" "$INSTDIR\LaunchPad.exe.previous"
  IfErrors failed
  IfFileExists "$INSTDIR\WebView2Loader.dll" 0 +2
  Rename "$INSTDIR\WebView2Loader.dll" "$INSTDIR\WebView2Loader.dll.previous"
  IfErrors undoapp
  CopyFiles /SILENT "$PLUGINSDIR\LaunchPad.exe" "$INSTDIR"
  IfErrors undo
  IfFileExists "$PLUGINSDIR\WebView2Loader.dll" 0 +2
  CopyFiles /SILENT "$PLUGINSDIR\WebView2Loader.dll" "$INSTDIR"
  IfErrors undo
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  IfErrors undo
  Delete "$INSTDIR\LaunchPad.exe.previous"
  Delete "$INSTDIR\WebView2Loader.dll.previous"
  WriteRegStr HKCU "Software\LaunchPad\Installation" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\LaunchPad\Installation" "Version" "${NUMERIC}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LaunchPad" "DisplayName" "LaunchPad"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LaunchPad" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LaunchPad" "DisplayVersion" "${VERSION}"
  CreateShortcut "$SMPROGRAMS\LaunchPad.lnk" "$INSTDIR\LaunchPad.exe"
  Goto done
  undo:
  Delete "$INSTDIR\LaunchPad.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Rename "$INSTDIR\WebView2Loader.dll.previous" "$INSTDIR\WebView2Loader.dll"
  undoapp:
  Rename "$INSTDIR\LaunchPad.exe.previous" "$INSTDIR\LaunchPad.exe"
  failed:
  MessageBox MB_OK|MB_ICONSTOP "$(Blocked)"
  Abort
  done:
SectionEnd
Section "Uninstall"
  SetShellVarContext current
  ExecWait '"$INSTDIR\LaunchPad.exe" --request-exit' $0
  StrCmp $0 "0" +2
  Abort
  Delete "$INSTDIR\LaunchPad.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$SMPROGRAMS\LaunchPad.lnk"
  DeleteRegKey HKCU "Software\LaunchPad\Installation"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\LaunchPad"
  RMDir "$INSTDIR"
SectionEnd
