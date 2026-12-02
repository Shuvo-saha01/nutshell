; Nutshell installer for Windows (NSIS 3). Built by scripts/build-windows.sh:
;
;   makensis -DVERSION=1.0.0 -DVI_VERSION=1.0.0.0 -DEXE=path/to/nutshell.exe \
;            -DOUTFILE=release/1.0.0/Nutshell-1.0.0-x64-setup.exe packaging/windows/nutshell.nsi
;
; Per-user install into %LOCALAPPDATA%\Programs\Nutshell: no administrator
; rights, and everything it registers lives under HKEY_CURRENT_USER.
;
; The registry values written here must stay identical to what the app
; writes itself (crates/nutshell-platform/src/windows/registry.rs), so that
; the app's settings and the installer agree on what is enabled.
;
; Command line (in addition to NSIS's own /S silent mode and /D=<dir>):
;   /CONTEXTMENU=0|1   Explorer "Convert with Nutshell…" entry (default 1)
;   /AUTOSTART=0|1     start at sign-in (default 1)
;   /RUN               start Nutshell when a silent (/S) install finishes
; When updating an existing install, the current choices are kept unless
; overridden on the command line, so `setup.exe /S` is a safe silent update.
;
; Uninstaller: /S silent; /PURGE also removes settings and history (which
; are otherwise kept, as are they by default in the interactive uninstaller).

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef VERSION
  !error "pass -DVERSION=x.y.z"
!endif
!ifndef VI_VERSION
  !error "pass -DVI_VERSION=x.y.z.0"
!endif
!ifndef EXE
  !error "pass -DEXE=path/to/nutshell.exe"
!endif
!ifndef OUTFILE
  !define OUTFILE "Nutshell-${VERSION}-x64-setup.exe"
!endif
!ifndef ICON
  !define ICON "${__FILEDIR__}/../../assets/icons/icon.ico"
!endif

!define PRODUCT "Nutshell"
!define PUBLISHER "raunaksahahere"
!define WEBSITE "https://github.com/raunaksahahere/nutshell"
!define APP_ID "io.github.raunaksahahere.Nutshell"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Nutshell"
!define MENU_KEY "Software\Classes\*\shell\Nutshell"
!define MENU_LABEL "Convert with Nutshell…"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define APPROVED_KEY "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
!define AUMID_KEY "Software\Classes\AppUserModelId\${APP_ID}"
; Same names as nutshell_core::branding::DATA_DIR_NAME under %APPDATA% / %LOCALAPPDATA%.
!define DATA_DIR "Nutshell"

Name "${PRODUCT}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
BrandingText "${PRODUCT} ${VERSION}"

VIProductVersion "${VI_VERSION}"
VIFileVersion "${VI_VERSION}"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${PRODUCT} Setup"
VIAddVersionKey "CompanyName" "${PUBLISHER}"
VIAddVersionKey "LegalCopyright" "Apache License 2.0, ${PUBLISHER}"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "Sections.nsh"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\nutshell.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start ${PRODUCT} now"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${__FILEDIR__}/../../LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; A running nutshell.exe can't be replaced or deleted. Wait a few seconds
; (an updating app quits right after starting us), then ask.
!macro WAIT_FOR_APP_EXIT un
Function ${un}WaitForAppExit
  IfFileExists "$INSTDIR\nutshell.exe" 0 done
  StrCpy $R9 0
  retry:
    ClearErrors
    ; Opening a running executable for writing fails.
    FileOpen $R8 "$INSTDIR\nutshell.exe" a
    IfErrors 0 unlocked
    IntOp $R9 $R9 + 1
    IntCmp $R9 20 ask wait ask
  wait:
    Sleep 500
    Goto retry
  ask:
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION \
      "${PRODUCT} is still running.$\r$\n$\r$\nQuit it (right-click its icon in the notification area, then Quit) and click Retry." \
      /SD IDCANCEL IDRETRY again
    Abort "${PRODUCT} is still running."
  again:
    StrCpy $R9 0
    Goto retry
  unlocked:
    FileClose $R8
  done:
FunctionEnd
!macroend
!insertmacro WAIT_FOR_APP_EXIT ""
!insertmacro WAIT_FOR_APP_EXIT "un."

Section "${PRODUCT}" SecApp
  SectionIn RO
  SetOutPath "$INSTDIR"
  Call WaitForAppExit
  File "/oname=nutshell.exe" "${EXE}"
  File "/oname=nutshell.ico" "${ICON}"
  File "/oname=LICENSE.txt" "${__FILEDIR__}/../../LICENSE"
  File "/oname=NOTICE.txt" "${__FILEDIR__}/../../NOTICE"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortCut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\nutshell.exe" "" "$INSTDIR\nutshell.exe" 0

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\nutshell.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "${WEBSITE}"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0

  ; Name and icon for the app's notifications (toasts).
  WriteRegStr HKCU "${AUMID_KEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${AUMID_KEY}" "IconUri" "$INSTDIR\nutshell.ico"
SectionEnd

Section "Add $\"${MENU_LABEL}$\" to the File Explorer menu" SecMenu
  WriteRegStr HKCU "${MENU_KEY}" "" "${MENU_LABEL}"
  WriteRegStr HKCU "${MENU_KEY}" "Icon" "$INSTDIR\nutshell.exe"
  WriteRegStr HKCU "${MENU_KEY}" "MultiSelectModel" "Player"
  WriteRegStr HKCU "${MENU_KEY}\command" "" '"$INSTDIR\nutshell.exe" --files "%1"'
SectionEnd

; The global shortcut only works while Nutshell runs in the background.
; A "disabled" mark from Task Manager (StartupApproved) is left alone.
Section "Start ${PRODUCT} when I sign in (needed for the shortcut)" SecRun
  WriteRegStr HKCU "${RUN_KEY}" "Nutshell" '"$INSTDIR\nutshell.exe" --background'
SectionEnd

; Unticked options are removed, so re-running setup can also turn them off.
Section "-ApplyChoices"
  ${IfNot} ${SectionIsSelected} ${SecMenu}
    DeleteRegKey HKCU "${MENU_KEY}"
  ${EndIf}
  ${IfNot} ${SectionIsSelected} ${SecRun}
    DeleteRegValue HKCU "${RUN_KEY}" "Nutshell"
  ${EndIf}
SectionEnd

; /NAME=0 unticks a section, /NAME=1 ticks it; absent leaves it as is.
!macro OPTION_TO_SECTION name section
  ClearErrors
  ${GetOptions} $R0 "/${name}=" $R1
  ${IfNot} ${Errors}
    ${If} $R1 == "0"
      !insertmacro UnselectSection ${section}
    ${Else}
      !insertmacro SelectSection ${section}
    ${EndIf}
  ${EndIf}
!macroend

Function .onInit
  SetShellVarContext current
  SetRegView 64
  ; Updating: keep what the user has now (from the installer or the app).
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $0 != ""
    ReadRegStr $1 HKCU "${MENU_KEY}\command" ""
    ${If} $1 == ""
      !insertmacro UnselectSection ${SecMenu}
    ${EndIf}
    ReadRegStr $1 HKCU "${RUN_KEY}" "Nutshell"
    ${If} $1 == ""
      !insertmacro UnselectSection ${SecRun}
    ${EndIf}
  ${EndIf}
  ${GetParameters} $R0
  !insertmacro OPTION_TO_SECTION "CONTEXTMENU" ${SecMenu}
  !insertmacro OPTION_TO_SECTION "AUTOSTART" ${SecRun}
FunctionEnd

Function .onInstSuccess
  ${If} ${Silent}
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/RUN" $R1
    ${IfNot} ${Errors}
      Exec '"$INSTDIR\nutshell.exe"'
    ${EndIf}
  ${EndIf}
FunctionEnd

; ---- Uninstaller ----------------------------------------------------------------

Section "un.${PRODUCT}" UnSecApp
  SectionIn RO
  Call un.WaitForAppExit
  Delete "$INSTDIR\nutshell.exe"
  Delete "$INSTDIR\nutshell.ico"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\NOTICE.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"

  DeleteRegKey HKCU "${MENU_KEY}"
  DeleteRegValue HKCU "${RUN_KEY}" "Nutshell"
  DeleteRegValue HKCU "${APPROVED_KEY}" "Nutshell"
  DeleteRegKey HKCU "${AUMID_KEY}"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd

Section /o "un.Also remove my settings and conversion history" UnSecData
  RMDir /r "$APPDATA\${DATA_DIR}"
  RMDir /r "$LOCALAPPDATA\${DATA_DIR}"
SectionEnd

Function un.onInit
  SetShellVarContext current
  SetRegView 64
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/PURGE" $R1
  ${IfNot} ${Errors}
    !insertmacro SelectSection ${UnSecData}
  ${EndIf}
FunctionEnd
