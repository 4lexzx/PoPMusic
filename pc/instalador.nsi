; Instalador de PoP Music para Windows (por usuario, sin permisos de administrador).
; Se genera con instalador.sh. El actualizador lo ejecuta con: /S --force-run
Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!ifndef VERSION
  !define VERSION "0.6.1"
!endif
!define REG "Software\Microsoft\Windows\CurrentVersion\Uninstall\PoPMusicNative"
; Versión anterior (Electron).
!define OLDREG "Software\Microsoft\Windows\CurrentVersion\Uninstall\856cf80f-4164-579b-a5a8-66f22b3d1299"
!define OLDDIR "$LOCALAPPDATA\Programs\PoP Music Client"

Name "PoP Music"
OutFile "dist\PoPMusic-PC-Setup-${VERSION}.exe"
InstallDir "$LOCALAPPDATA\Programs\PoP Music"
RequestExecutionLevel user
; Sin /SOLID: el antivirus puede mirar cada archivo por separado.
SetCompressor lzma
ManifestSupportedOS all
BrandingText "PoP Music ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "PoP Music"
VIAddVersionKey "FileDescription" "Instalador de PoP Music"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "CompanyName" "4lexzx"
VIAddVersionKey "Comments" "https://github.com/4lexzx/PoPMusic"
VIAddVersionKey "LegalCopyright" "4lexzx"

!define MUI_ICON "assets\icon.ico"
!define MUI_UNICON "assets\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\PoP Music.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Abrir PoP Music"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Spanish"

Section
  ; Al actualizar, la app se está cerrando: se espera a que suelte el archivo.
  StrCpy $0 0
  espera:
    ClearErrors
    Delete "$INSTDIR\PoP Music.exe"
    IfErrors 0 libre
    IntOp $0 $0 + 1
    Sleep 300
    IntCmp $0 50 0 espera 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "Cierra PoP Music y vuelve a intentarlo." /SD IDOK
    Abort
  libre:

  ; La versión anterior se retira. La biblioteca vive en otra carpeta y se conserva.
  IfFileExists "${OLDDIR}\Uninstall PoP Music.exe" 0 +5
    ExecWait '"${OLDDIR}\Uninstall PoP Music.exe" /currentuser /S _?=${OLDDIR}'
    Delete "${OLDDIR}\Uninstall PoP Music.exe"
    RMDir "${OLDDIR}"
    DeleteRegKey HKCU "${OLDREG}"

  RMDir /r "$INSTDIR\yt-dlp"
  SetOutPath "$INSTDIR"
  File /r "dist\PoP Music\*.*"
  WriteUninstaller "$INSTDIR\Desinstalar.exe"
  CreateShortcut "$DESKTOP\PoP Music.lnk" "$INSTDIR\PoP Music.exe"
  CreateShortcut "$SMPROGRAMS\PoP Music.lnk" "$INSTDIR\PoP Music.exe"

  WriteRegStr HKCU "${REG}" "DisplayName" "PoP Music"
  WriteRegStr HKCU "${REG}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${REG}" "Publisher" "4lexzx"
  WriteRegStr HKCU "${REG}" "URLInfoAbout" "https://github.com/4lexzx/PoPMusic"
  WriteRegStr HKCU "${REG}" "DisplayIcon" "$INSTDIR\PoP Music.exe"
  WriteRegStr HKCU "${REG}" "UninstallString" '"$INSTDIR\Desinstalar.exe"'
  WriteRegDWORD HKCU "${REG}" "NoModify" 1
  WriteRegDWORD HKCU "${REG}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${REG}" "EstimatedSize" "$0"
  ; Windows guarda los iconos: se le pide que los relea.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'

  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "--force-run" $2
  IfErrors +2
    Exec '"$INSTDIR\PoP Music.exe"'
SectionEnd

; Quita el programa; la biblioteca y los ajustes (%APPDATA%\PoP Music Native) se quedan.
Section "Uninstall"
  RMDir /r "$INSTDIR\yt-dlp"
  Delete "$INSTDIR\PoP Music.exe"
  Delete "$INSTDIR\Desinstalar.exe"
  RMDir "$INSTDIR"
  Delete "$DESKTOP\PoP Music.lnk"
  Delete "$SMPROGRAMS\PoP Music.lnk"
  DeleteRegKey HKCU "${REG}"
SectionEnd
