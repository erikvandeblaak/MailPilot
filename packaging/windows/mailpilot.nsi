; MailPilot installer for Windows (NSIS 3, Unicode). Built by scripts\windows\package.ps1.
;
; Per user, no administrator rights: installs to %LOCALAPPDATA%\Programs\MailPilot, adds
; Start menu shortcuts, optionally the user PATH, and an entry under Instellingen > Apps.
; The uninstaller removes exactly the files it installed. User data (configuration,
; database, stored passwords) is removed ONLY when the user explicitly selects that option;
; a silent uninstall (/S) never removes it.
;
; Command line:  /S (silent)  /D=<dir>  /NOPATH (do not touch the user PATH)
; Defines from the build script: VERSION (x.y.z), STAGE (folder with files), ICON, SIDEBAR,
; OUTFILE.

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user
ManifestDPIAware true

!define APP "MailPilot"
!define PUBLISHER "Erik van de Blaak"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"

Name "${APP} ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
InstallDirRegKey HKCU "${UNINST_KEY}" "InstallLocation"
BrandingText "${APP} ${VERSION} — Uw inbox. Uw gesprek."

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=1043 "ProductName" "${APP}"
VIAddVersionKey /LANG=1043 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1043 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1043 "CompanyName" "${PUBLISHER}"
VIAddVersionKey /LANG=1043 "LegalCopyright" "© 2026 ${PUBLISHER}"
VIAddVersionKey /LANG=1043 "FileDescription" "${APP} installatieprogramma"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "Sections.nsh"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${SIDEBAR}"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "${SIDEBAR}"
!define MUI_ABORTWARNING
!define MUI_WELCOMEPAGE_TITLE "Welkom bij ${APP} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Uw inbox. Uw gesprek.$\r$\n$\r$\n${APP} is een e-mailclient (grafische app en terminal) met een veilige koppeling voor Claude Code en Codex. Niets wordt verzonden of gewijzigd zonder uw goedkeuring.$\r$\n$\r$\nDeze installatie is alleen voor uw Windows-account en vraagt geen beheerdersrechten."
!define MUI_FINISHPAGE_TITLE "${APP} is geïnstalleerd"
!define MUI_FINISHPAGE_TEXT "Open een nieuwe terminal (bijvoorbeeld Windows Terminal) en typ:$\r$\n$\r$\n    mailpilot setup$\r$\n$\r$\nom uw accounts toe te voegen. Daarna start 'mailpilot' het dashboard."
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Installatiewizard nu starten"
!define MUI_FINISHPAGE_RUN_FUNCTION RunSetup
!define MUI_FINISHPAGE_RUN_NOTCHECKED

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${STAGE}\LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "MailPilot wordt verwijderd. Tip: voer vooraf in een terminal 'mailpilot uninstall claude' en 'mailpilot uninstall codex' uit, zodat Claude Code en Codex MailPilot niet meer proberen te starten."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Dutch"

Var PSEXE

; Wait until a program file is not in use (it cannot be replaced or removed while running).
!macro WaitUntilFileFree FILE
  ${If} ${FileExists} "${FILE}"
    ${Do}
      ClearErrors
      FileOpen $0 "${FILE}" a
      ${IfNot} ${Errors}
        FileClose $0
        ${Break}
      ${EndIf}
      ${If} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP} is nog actief (de app, het dashboard of de MCP-server via Claude Code/Codex). Sluit ${APP} en kies Opnieuw." /SD IDCANCEL IDCANCEL`
        Abort
      ${EndIf}
    ${Loop}
  ${EndIf}
!macroend

!macro WaitUntilClosed
  !insertmacro WaitUntilFileFree "$INSTDIR\mailpilot.exe"
  !insertmacro WaitUntilFileFree "$INSTDIR\mailpilot-gui.exe"
!macroend

Function RunSetup
  Exec '"$SYSDIR\cmd.exe" /k ""$INSTDIR\mailpilot.exe" setup"'
FunctionEnd

Section "MailPilot" SecMain
  SectionIn RO
  ; One installation per Windows account: the Apps entry and the Start menu folder are shared,
  ; so a second copy in another folder would take them over and its uninstaller would remove
  ; them from the first. Refuse instead (silent installs abort with an error code).
  ReadRegStr $1 HKCU "${UNINST_KEY}" "InstallLocation"
  ${If} $1 != ""
  ${AndIf} $1 != "$INSTDIR"
  ${AndIf} ${FileExists} "$1\mailpilot.exe"
    MessageBox MB_OK|MB_ICONSTOP "${APP} is al geïnstalleerd in:$\r$\n$1$\r$\n$\r$\nInstalleer in dezelfde map (bijwerken) of verwijder eerst die installatie via Instellingen > Apps." /SD IDOK
    SetErrorLevel 3
    Abort
  ${EndIf}
  !insertmacro WaitUntilClosed
  SetOutPath "$INSTDIR"
  ; The desktop app is its own component (below); remove a previous copy first so that
  ; deselecting it on a reinstall really removes it.
  Delete "$INSTDIR\mailpilot-gui.exe"
  Delete "$SMPROGRAMS\${APP}\MailPilot.lnk"
  File "${STAGE}\mailpilot.exe"
  File "${STAGE}\mailpilot.ico"
  File "${STAGE}\README.md"
  File "${STAGE}\LICENSE"
  File "${STAGE}\remove-user-data.ps1"
  File "${STAGE}\path-update.ps1"
  SetOutPath "$INSTDIR\docs"
  File "${STAGE}\docs\USER_GUIDE.md"
  File "${STAGE}\docs\TROUBLESHOOTING.md"
  File "${STAGE}\docs\GMAIL_SETUP.md"
  File "${STAGE}\docs\PROTAGONIST_SETUP.md"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${APP}"
  CreateShortcut "$SMPROGRAMS\${APP}\MailPilot Dashboard.lnk" "$INSTDIR\mailpilot.exe" "dashboard" "$INSTDIR\mailpilot.ico" 0
  CreateShortcut "$SMPROGRAMS\${APP}\MailPilot Setup.lnk" "$SYSDIR\cmd.exe" '/k ""$INSTDIR\mailpilot.exe" setup"' "$INSTDIR\mailpilot.ico" 0
  CreateShortcut "$SMPROGRAMS\${APP}\MailPilot Doctor.lnk" "$SYSDIR\cmd.exe" '/k ""$INSTDIR\mailpilot.exe" doctor"' "$INSTDIR\mailpilot.ico" 0
  ; .md has no default file association on Windows: open the guide with Notepad.
  CreateShortcut "$SMPROGRAMS\${APP}\Handleiding.lnk" "$WINDIR\notepad.exe" '"$INSTDIR\docs\USER_GUIDE.md"'

  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\mailpilot.ico"
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "https://www.vandeblaak.com"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" $0
SectionEnd

Section "Grafische app (aanbevolen)" SecGui
  SetOutPath "$INSTDIR"
  File "${STAGE}\mailpilot-gui.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\MailPilot.lnk" "$INSTDIR\mailpilot-gui.exe" "" "$INSTDIR\mailpilot.ico" 0
  ; WebView2 is part of Windows 11. Only inform when it is missing; nothing is downloaded.
  ReadRegStr $1 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ReadRegStr $2 HKCU "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${If} $1 == ""
  ${AndIf} $2 == ""
    MessageBox MB_OK|MB_ICONINFORMATION "De grafische app gebruikt Microsoft Edge WebView2. Dat lijkt op deze computer te ontbreken. U kunt het installeren via https://developer.microsoft.com/microsoft-edge/webview2/ ; de terminal-app werkt ook zonder." /SD IDOK
  ${EndIf}
SectionEnd

Section "Toevoegen aan PATH (aanbevolen)" SecPath
  ; Adds $INSTDIR to the *user* PATH via a small script (no inline PowerShell quoting).
  nsExec::ExecToLog '"$PSEXE" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\path-update.ps1" -Action Add -Dir "$INSTDIR"'
  Pop $0
  ; 0 = added by us (the uninstaller removes it again); 10 = was already there: not ours, so
  ; not claimed (a flag written by an earlier MailPilot installation stays as it is).
  ${If} $0 == 0
    WriteRegDWORD HKCU "${UNINST_KEY}" "AddedToPath" 1
  ${ElseIf} $0 != 10
    DetailPrint "PATH kon niet worden aangepast (code $0). Voeg $INSTDIR zo nodig zelf toe aan uw PATH."
  ${EndIf}
SectionEnd

Section /o "Snelkoppeling op het bureaublad" SecDesktop
  ${If} ${FileExists} "$INSTDIR\mailpilot-gui.exe"
    CreateShortcut "$DESKTOP\MailPilot.lnk" "$INSTDIR\mailpilot-gui.exe" "" "$INSTDIR\mailpilot.ico" 0
  ${Else}
    CreateShortcut "$DESKTOP\MailPilot.lnk" "$INSTDIR\mailpilot.exe" "dashboard" "$INSTDIR\mailpilot.ico" 0
  ${EndIf}
  WriteRegDWORD HKCU "${UNINST_KEY}" "DesktopShortcut" 1
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "MailPilot met snelkoppelingen in het Startmenu (Dashboard, Setup, Doctor)."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecPath} "Maakt 'mailpilot' beschikbaar in elke terminal. Nodig voor 'mailpilot install claude' en 'mailpilot install codex'."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "Ook een snelkoppeling naar het dashboard op het bureaublad."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  StrCpy $PSEXE "$SYSDIR\WindowsPowerShell\v1.0\powershell.exe"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/NOPATH" $R1
  ${IfNot} ${Errors}
    !insertmacro UnselectSection ${SecPath}
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------- uninstaller

Section "un.MailPilot" UnSecMain
  SectionIn RO
  !insertmacro WaitUntilClosed
  ; Only the files this installer wrote; RMDir without /r leaves anything else alone.
  Delete "$INSTDIR\mailpilot.exe"
  Delete "$INSTDIR\mailpilot-gui.exe"
  Delete "$INSTDIR\mailpilot.ico"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\docs\USER_GUIDE.md"
  Delete "$INSTDIR\docs\TROUBLESHOOTING.md"
  Delete "$INSTDIR\docs\GMAIL_SETUP.md"
  Delete "$INSTDIR\docs\PROTAGONIST_SETUP.md"
  RMDir "$INSTDIR\docs"
  Delete "$SMPROGRAMS\${APP}\MailPilot.lnk"
  Delete "$SMPROGRAMS\${APP}\MailPilot Dashboard.lnk"
  Delete "$SMPROGRAMS\${APP}\MailPilot Setup.lnk"
  Delete "$SMPROGRAMS\${APP}\MailPilot Doctor.lnk"
  Delete "$SMPROGRAMS\${APP}\Handleiding.lnk"
  RMDir "$SMPROGRAMS\${APP}"
  ; The desktop shortcut only when this installer created it (not a user's own MailPilot.lnk).
  ReadRegDWORD $0 HKCU "${UNINST_KEY}" "DesktopShortcut"
  ${If} $0 == 1
    Delete "$DESKTOP\MailPilot.lnk"
  ${EndIf}
  ; Remove the PATH entry this installer added (exact match only).
  ReadRegDWORD $0 HKCU "${UNINST_KEY}" "AddedToPath"
  ${If} $0 == 1
    nsExec::ExecToLog '"$PSEXE" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\path-update.ps1" -Action Remove -Dir "$INSTDIR"'
    Pop $0
    ${If} $0 != 0
      DetailPrint "De PATH-vermelding kon niet worden verwijderd (code $0). Verwijder $INSTDIR zo nodig zelf uit uw PATH."
    ${EndIf}
  ${EndIf}
  DeleteRegKey HKCU "${UNINST_KEY}"
SectionEnd

Section /o "un.Ook mijn MailPilot-gegevens en opgeslagen wachtwoorden verwijderen" UnSecData
  ; Only when explicitly selected (never in silent mode by default). Removes MailPilot's own
  ; folders and its Windows Credential Manager entries; mail at the provider is untouched.
  nsExec::ExecToLog '"$PSEXE" -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$INSTDIR\remove-user-data.ps1" -Confirm'
  Pop $0
  ${If} $0 != 0
    DetailPrint "Niet alle gegevens konden worden verwijderd (code $0)."
    MessageBox MB_OK|MB_ICONEXCLAMATION "Niet alle MailPilot-gegevens of opgeslagen wachtwoorden konden worden verwijderd (code $0). Kies 'Details weergeven' voor de melding en verwijder de rest zo nodig zelf (mappen 'vandeblaak\MailPilot' in %APPDATA% en %LOCALAPPDATA%, en Windows Referentiebeheer)." /SD IDOK
  ${EndIf}
SectionEnd

Section "-un.Finish"
  Delete "$INSTDIR\remove-user-data.ps1"
  Delete "$INSTDIR\path-update.ps1"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd

!insertmacro MUI_UNFUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${UnSecMain} "Verwijdert het programma, de snelkoppelingen en de PATH-vermelding. Uw gegevens blijven bewaard."
  !insertmacro MUI_DESCRIPTION_TEXT ${UnSecData} "Verwijdert ook uw configuratie, lokale database (concepten, auditlog) en de wachtwoorden in Windows Referentiebeheer. Uw e-mail bij de provider blijft onaangeroerd. Dit kan niet ongedaan worden gemaakt."
!insertmacro MUI_UNFUNCTION_DESCRIPTION_END

Function un.onInit
  StrCpy $PSEXE "$SYSDIR\WindowsPowerShell\v1.0\powershell.exe"
FunctionEnd
