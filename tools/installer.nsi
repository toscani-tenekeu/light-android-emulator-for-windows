; Light Android Emulator installer (NSIS 3).
; Installs for the current user only (no admin rights), adds desktop and
; Start menu shortcuts and an uninstaller in Settings > Apps.
;
; Built by tools/build-exe.sh:
;   makensis -DVERSION=<x.y.z> -DAPP_EXE=<single exe> -DROOT=<repo> -DOUT=<Setup.exe> tools/installer.nsi

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor lzma

!define NAME "Light Android Emulator"
!define KEY "LightAndroidEmulator"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${KEY}"

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "Software\${KEY}" "InstallDir"
BrandingText "${NAME} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${NAME} installer"
VIAddVersionKey "LegalCopyright" "AGPL-3.0-or-later"

!include "MUI2.nsh"

!define MUI_ICON "${ROOT}\src-tauri\icons\icon.ico"
!define MUI_UNICON "${ROOT}\src-tauri\icons\icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\LightAndroidEmulator.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${NAME}"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${ROOT}\LICENSE"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Section "Install"
  SetOutPath "$INSTDIR"
  ; The app already holds Android compressed with zstd: store it as is.
  SetCompress off
  File "/oname=LightAndroidEmulator.exe" "${APP_EXE}"
  SetCompress auto
  File "/oname=LICENSE.txt" "${ROOT}\LICENSE"
  File "/oname=THIRD-PARTY.md" "${ROOT}\THIRD-PARTY.md"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\LightAndroidEmulator.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\LightAndroidEmulator.exe"

  WriteRegStr HKCU "Software\${KEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Toscani TENEKEU"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "https://github.com/toscani-tenekeu/light-android-emulator-for-windows"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\LightAndroidEmulator.exe"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ; About 1 GB here plus about 1.1 GB that the first start unpacks.
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" 2150000
SectionEnd

Section "Uninstall"
  Delete "$DESKTOP\${NAME}.lnk"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$INSTDIR\LightAndroidEmulator.exe"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY.md"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  ; The unpacked app and Android (about 1.1 GB) can always go.
  RMDir /r "$LOCALAPPDATA\LightAndroidEmulator\app"
  RMDir /r "$LOCALAPPDATA\LightAndroidEmulator\runtime"
  ; Android's own storage (installed apps and files) only if the user says so.
  IfFileExists "$LOCALAPPDATA\LightAndroidEmulator\data\*.*" 0 done
    MessageBox MB_YESNO|MB_ICONQUESTION "Also delete the apps and files inside the emulator?$\r$\n$\r$\nChoose No to keep them for a later install." /SD IDNO IDNO done
    RMDir /r "$LOCALAPPDATA\LightAndroidEmulator\data"
  done:
  RMDir "$LOCALAPPDATA\LightAndroidEmulator"

  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\${KEY}"
SectionEnd
