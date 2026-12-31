; Cuprum Windows installer (NSIS 3). Run by scripts/windows-installer.sh from dist/windows.
Unicode True

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "WinVer.nsh"
!include "FileFunc.nsh"

!ifndef APP_VERSION
  !error "APP_VERSION is required"
!endif
!ifndef APP_VERSION_NUM
  !error "APP_VERSION_NUM is required"
!endif
!ifndef SETUP_OUT
  !define SETUP_OUT "../dist/windows/Cuprum-setup.exe"
!endif
!define APP_ID "com.naroxeno.cuprum"
!define APP_EXE "Cuprum.exe"
!ifndef PAYLOAD_DIR
  !define PAYLOAD_DIR "../dist/windows/Cuprum"
!endif
!ifndef LICENSE_FILE
  !define LICENSE_FILE "../dist/windows/LICENSE"
!endif
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define INNO_UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}_is1"

Name "Cuprum"
OutFile "${SETUP_OUT}"
InstallDir "$LOCALAPPDATA\Programs\Cuprum"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
RequestExecutionLevel user
BrandingText "Cuprum ${APP_VERSION}"
ShowInstDetails nevershow
ShowUninstDetails nevershow
SetCompressor /SOLID lzma
SetCompressorDictSize 64

VIProductVersion "${APP_VERSION_NUM}"
VIAddVersionKey /LANG=1033 "ProductName" "Cuprum"
VIAddVersionKey /LANG=1033 "CompanyName" "Naro-Xeno"
VIAddVersionKey /LANG=1033 "FileDescription" "Cuprum installer"
VIAddVersionKey /LANG=1033 "FileVersion" "${APP_VERSION_NUM}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${APP_VERSION_NUM}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Copyright (C) 2026 Naro-Xeno"

!define MUI_ICON "${PAYLOAD_DIR}/nsh/icon.ico"
!define MUI_UNICON "${PAYLOAD_DIR}/nsh/icon.ico"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${LICENSE_FILE}"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Launch Cuprum"
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

!insertmacro MUI_LANGUAGE "English"

Var ProgressFile

!macro SetProgress VALUE
  Push $9
  FileOpen $9 "$TEMP\$ProgressFile" w
  FileWrite $9 "${VALUE}"
  FileClose $9
  Pop $9
!macroend

Function .onInit
  ${GetOptions} $CMDLINE "/PROGRESS=" $ProgressFile
  StrCmp $ProgressFile "" 0 +2
    StrCpy $ProgressFile "cuprum-setup-progress.txt"

  ; Inno Setup installs are tracked under a different uninstall key. Leave them
  ; untouched and ask the user to remove the old copy first.
  ReadRegStr $0 HKCU "${INNO_UNINSTALL_KEY}" "UninstallString"
  ReadRegStr $1 HKLM "${INNO_UNINSTALL_KEY}" "UninstallString"
  ${If} $0 != ""
  ${OrIf} $1 != ""
    ${If} ${Silent}
      SetErrorLevel 2
      Quit
    ${Else}
      MessageBox MB_OK|MB_ICONSTOP "An older Inno Setup installation of Cuprum was found.$\r$\nUninstall it from Settings > Installed apps first, then run this installer again."
      Abort
    ${EndIf}
  ${EndIf}

  ${IfNot} ${AtLeastBuild} 17763
    ${If} ${Silent}
      SetErrorLevel 3
      Quit
    ${Else}
      MessageBox MB_OK|MB_ICONSTOP "Cuprum requires Windows 10 version 1809 (build 17763) or later."
      Abort
    ${EndIf}
  ${EndIf}
FunctionEnd

!macro CheckRunningBody
  ${Do}
    nsExec::ExecToStack '"$SYSDIR\tasklist.exe" /FI "IMAGENAME eq ${APP_EXE}" /FO CSV /NH'
    Pop $0
    Pop $1
    StrCpy $2 "$\"${APP_EXE}$\""
    StrLen $3 $2
    StrLen $4 $1
    IntOp $4 $4 - $3
    StrCpy $5 0
    StrCpy $6 0
    ${DoWhile} $5 <= $4
      StrCpy $7 $1 $3 $5
      ${If} $7 == $2
        StrCpy $6 1
        ${ExitDo}
      ${EndIf}
      IntOp $5 $5 + 1
    ${Loop}
    ${If} $6 = 0
      ${ExitDo}
    ${EndIf}
    ${If} ${Silent}
      nsExec::ExecToStack '"$SYSDIR\taskkill.exe" /F /IM ${APP_EXE}'
      Pop $0
      Pop $1
      ${ExitDo}
    ${Else}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Cuprum is running. Close it and click Retry to continue." IDRETRY loop
      Abort
    ${EndIf}
    loop:
  ${Loop}
!macroend

Function CheckRunning
  !insertmacro CheckRunningBody
FunctionEnd

Function un.CheckRunning
  !insertmacro CheckRunningBody
FunctionEnd

Section "Cuprum" SecMain
  SectionIn RO
  Call CheckRunning
  !insertmacro SetProgress "4"

  ; Replace only the files this installer owns; leave anything else in the
  ; install directory alone.
  RMDir /r "$INSTDIR\nsh"
  RMDir /r "$INSTDIR\docs"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\README.zh-CN.md"
  Delete "$INSTDIR\uninstall.exe"
  !insertmacro SetProgress "10"

  SetOutPath "$INSTDIR"
  !insertmacro SetProgress "12"
  File "${PAYLOAD_DIR}/${APP_EXE}"
  !insertmacro SetProgress "40"
  File "${PAYLOAD_DIR}/LICENSE"
  File "${PAYLOAD_DIR}/README.md"
  File "${PAYLOAD_DIR}/README.zh-CN.md"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  !insertmacro SetProgress "44"
  SetOutPath "$INSTDIR\nsh"
  !insertmacro SetProgress "46"
  File /r "${PAYLOAD_DIR}/nsh/*"
  !insertmacro SetProgress "76"
  SetOutPath "$INSTDIR\docs"
  !insertmacro SetProgress "80"
  File /r "${PAYLOAD_DIR}/docs/*"
  SetOutPath "$INSTDIR"
  !insertmacro SetProgress "88"

  CreateShortCut "$SMPROGRAMS\Cuprum.lnk" "$INSTDIR\${APP_EXE}"
  ${GetOptions} $CMDLINE "/DESKTOP=" $R0
  StrCmp $R0 "1" 0 +2
    CreateShortCut "$DESKTOP\Cuprum.lnk" "$INSTDIR\${APP_EXE}"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Cuprum"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Naro-Xeno"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/Cuprum-Unknown/Cuprum"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLUpdateInfo" "https://github.com/Cuprum-Unknown/Cuprum/releases"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "HelpLink" "https://github.com/Cuprum-Unknown/Cuprum/issues"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" "$\"$INSTDIR\uninstall.exe$\" /S"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  !insertmacro SetProgress "96"
  !insertmacro SetProgress "100"
SectionEnd

Section /o "Desktop shortcut" SecDesktop
  CreateShortCut "$DESKTOP\Cuprum.lnk" "$INSTDIR\${APP_EXE}"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "Cuprum and its resources."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Add a shortcut to the desktop."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.CleanRunValue
  ReadRegStr $0 HKCU "${RUN_KEY}" "${APP_ID}"
  StrCmp $0 "" done
  StrCpy $1 "$\"$INSTDIR\${APP_EXE}$\""
  StrCmp $0 $1 0 done
  DeleteRegValue HKCU "${RUN_KEY}" "${APP_ID}"
  done:
FunctionEnd

Section "Uninstall"
  Call un.CheckRunning

  Delete "$SMPROGRAMS\Cuprum.lnk"
  Delete "$DESKTOP\Cuprum.lnk"

  Call un.CleanRunValue
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\${APP_ID}"
  DeleteRegKey HKCU "Software\Classes\CLSID\{362CFB46-977D-48D3-87FB-4459A1E95195}"

  RMDir /r "$INSTDIR\nsh"
  RMDir /r "$INSTDIR\docs"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\README.zh-CN.md"
  Delete "$INSTDIR\${APP_EXE}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd