; Tauri installer hooks (tauri.conf.json bundle.windows.nsis.installerHooks).
;
; Sori 0.4 and before was the Electron build: electron-builder installed it under another uninstall key (the GUID
; below, from its appId), so installing this build beside it would list two Sori in Apps. It is removed first,
; before this installer registers .vproj (its uninstaller unregisters the association). Its uninstaller keeps
; %APPDATA%\Sori, which this build uses as it is: autosave, backups, kept recordings, and the old settings the first
; start carries over (src/oldsettings.rs); it deletes that folder only when given --delete-app-data.
!define SORI_ELECTRON_GUID "2e4282c2-c539-58cb-bcf9-99c5520240b4"

!macro NSIS_HOOK_PREINSTALL
  Push $R0
  Push $R1
  ReadRegStr $R0 HKCU "Software\${SORI_ELECTRON_GUID}" "InstallLocation"
  ${If} $R0 != ""
  ${AndIf} ${FileExists} "$R0\Uninstall Sori.exe"
    ; 0.4 still open: asked to close it first, as any running Sori before an update
    !insertmacro CheckIfAppIsRunning "$R0\Sori.exe" "Sori 0.4"
    DetailPrint "Sori 0.4 (Electron) 지우는 중"
    ; _?= runs the uninstaller in place: ExecWait then waits for it and gets its exit code (without it the
    ; uninstaller copies itself to the temp folder and returns at once)
    ExecWait '"$R0\Uninstall Sori.exe" /currentuser /S _?=$R0' $R1
    ${If} $R1 != 0
      MessageBox MB_ICONSTOP "이전 버전 Sori 0.4를 지우지 못했어요 (코드 $R1).$\r$\n설정 > 앱에서 Sori 0.4를 지운 뒤 다시 설치해 주세요. 작업 파일과 자동 저장은 그대로 있어요." /SD IDOK
      Abort
    ${EndIf}
    ; run in place, it leaves itself and the folder
    Delete "$R0\Uninstall Sori.exe"
    RMDir "$R0"
  ${EndIf}
  Pop $R1
  Pop $R0
!macroend
