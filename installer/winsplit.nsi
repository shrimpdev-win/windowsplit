; WindowSplit 설치 프로그램 (NSIS 3, makensis /INPUTCHARSET UTF8 로 빌드)
; 관리자 권한 없이 현재 사용자 계정에만 설치한다.

Unicode true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!ifndef VERSION
  !define VERSION "0.1.0"
!endif
; 프로그램 이름은 모든 설치 언어에서 WindowSplit 하나로 쓴다(시작 메뉴·설정 앱·작업 관리자 검색이 언어와 상관없이 되게).
!define APPNAME "WindowSplit"
!define APPID "WindowSplit"
!define EXENAME "WindowSplit.exe"
; 0.7.x까지의 실행 파일 이름과 한국어 바로 가기 이름. 업그레이드·제거 때 지운다.
!define OLD_EXENAME "winsplit.exe"
!define OLD_NAME_KO "윈도우스플릿"
; 트레이 프로그램의 숨은 주 창 클래스(src\main.rs의 MAIN_CLASS).
!define MAIN_CLASS "WinSplitMain"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPID}"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"

Name "${APPNAME}"
!ifndef OUTFILE
  !define OUTFILE "..\dist\WindowSplit-Setup-${VERSION}.exe"
!endif
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${APPID}"
InstallDirRegKey HKCU "${UNINSTKEY}" "InstallLocation"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APPID}"
VIAddVersionKey "FileDescription" "${APPID} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" ""

!include "LogicLib.nsh"
!include "MUI2.nsh"
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_ABORTWARNING
; 그림은 installer\make-art.ps1 로 만든다. 모든 설치 언어에 같은 그림을 쓰므로 영어만 넣는다.
!define MUI_WELCOMEFINISHPAGE_BITMAP "welcome.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "header.bmp"

Caption "$(CAPTION)"
BrandingText "${APPNAME} ${VERSION}"

!define MUI_WELCOMEPAGE_TITLE "$(CAPTION)"
!define MUI_WELCOMEPAGE_TEXT "$(WELCOME_TEXT)"

!define MUI_COMPONENTSPAGE_TEXT_TOP "$(COMPONENTS_TOP)"

!define MUI_FINISHPAGE_TITLE "$(FINISH_TITLE)"
!define MUI_FINISHPAGE_TEXT "$(FINISH_TEXT)"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXENAME}"
!define MUI_FINISHPAGE_RUN_TEXT "$(RUN_NOW)"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
; 이 define은 바로 다음에 넣는 페이지(완료 페이지)에만 적용된다.
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishShow
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
; 설치 언어는 Windows 표시 언어를 따른다. 지원하지 않는 언어면 맨 앞의 영어로 보여준다.
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Korean"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "Japanese"
; 한국어 기본 글꼴(굴림) 대신 맑은 고딕을 쓴다.
SetFont /LANG=${LANG_KOREAN} "맑은 고딕" 9

; ───────────── 실행 중인 WindowSplit 닫기 ─────────────
; 파일을 바꾸거나 지우기 전에 트레이 프로그램과 편집 창을 닫는다.
; 설치 폴더($INSTDIR)에서 실행된 것만 다룬다. 이름만 같은 다른 프로세스(개발용 빌드, 다른 프로그램의 WinSplit.exe 등)는
; 닫지도 끝내지도 않는다.
;   1. 편집 창에 WM_CLOSE를 보낸다. 저장하지 않은 변경이 있으면 편집기가 스스로 묻는다. 그래도 창이 남으면
;      [다시 시도]/[취소]로 저장하거나 닫을 기회를 준다(자동 모드에서는 묻지 않고 3에서 강제로 끝낸다).
;   2. 트레이 주 창(${MAIN_CLASS})에 WM_CLOSE를 보내 스스로 끝나게 한다(트레이 아이콘을 지우고 끝난다).
;   3. 남은 창의 프로세스는 강제로 끝낸다. 창 없이 남은 프로세스가 있으면 PowerShell로 설치 폴더의 것만 끝낸다.
;   4. 그래도 남아 있으면(관리자 권한으로 실행해서 일반 권한인 설치 프로그램이 닫을 수 없는 경우) 트레이 메뉴의
;      [종료]로 끝내도록 안내한다. [취소]나 자동 모드면 설치(제거)를 그만둔다. 파일 쓰기 오류로 멈추게 두지 않는다.
; 함수는 설치 프로그램과 제거 프로그램에 하나씩 있어야 하므로(제거 쪽은 un. 접두사) 매크로로 두 번 만든다.

; 경로 ${PATH}의 실행 파일이 실행 중이면(쓰기로 열 수 없으면) $R9 = 1.
!macro _ExeInUse PATH
  ${If} ${FileExists} "${PATH}"
    ClearErrors
    FileOpen $R8 "${PATH}" a
    ${If} ${Errors}
      StrCpy $R9 1
    ${Else}
      FileClose $R8
    ${EndIf}
  ${EndIf}
!macroend

; ${FIND}가 창을 못 찾을 때까지($R0 = 0) 0.1초 간격으로 최대 ${TENTHS}번 다시 찾는다.
!macro _WaitGone FIND TENTHS
  ${For} $R3 1 ${TENTHS}
    ${IfThen} $R0 = 0 ${|} ${ExitFor} ${|}
    Sleep 100
    Call ${FIND}
  ${Next}
!macroend

; 설치 폴더의 실행 파일이 풀릴 때까지($R9 = 0) 0.1초 간격으로 최대 ${TENTHS}번 기다린다.
!macro _WaitFree UN TENTHS
  Call ${UN}ExeInUse
  ${For} $R3 1 ${TENTHS}
    ${IfThen} $R9 = 0 ${|} ${ExitFor} ${|}
    Sleep 100
    Call ${UN}ExeInUse
  ${Next}
!macroend

!macro _FindEditorTitle UN TITLE
  ${If} $R0 = 0
    StrCpy $R5 "${TITLE}"
    Call ${UN}FindOurWindow
  ${EndIf}
!macroend

!macro CLOSE_RUNNING_FUNCTIONS UN

; $R0 창의 프로세스가 설치 폴더의 WindowSplit이면 $R9 = 1. 경로를 알 수 없으면(권한 부족 등) 우리 것으로 본다.
Function ${UN}IsOurWindow
  StrCpy $R9 1
  System::Call 'user32::GetWindowThreadProcessId(p $R0, *i .R7) i'
  System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i $R7) p .R8' ; PROCESS_QUERY_LIMITED_INFORMATION
  ${If} $R8 <> 0
    System::Call 'kernel32::QueryFullProcessImageNameW(p $R8, i 0, w .R6, *i ${NSIS_MAX_STRLEN}) i .R7'
    System::Call 'kernel32::CloseHandle(p $R8)'
    ; NSIS의 문자열 비교는 대소문자를 구분하지 않는다.
    ${If} $R7 <> 0
    ${AndIf} $R6 != "$INSTDIR\${EXENAME}"
    ${AndIf} $R6 != "$INSTDIR\${OLD_EXENAME}"
      StrCpy $R9 0
    ${EndIf}
  ${EndIf}
FunctionEnd

; 클래스 $R4, 제목 $R5(빈 값은 조건 없음)인 최상위 창 가운데 설치 폴더의 WindowSplit 것을 찾아 $R0에 넣는다(없으면 0).
Function ${UN}FindOurWindow
  StrCpy $R0 0
  ${Do}
    FindWindow $R0 "$R4" "$R5" 0 $R0
    ${IfThen} $R0 = 0 ${|} ${Break} ${|}
    Call ${UN}IsOurWindow
    ${IfThen} $R9 = 1 ${|} ${Break} ${|}
  ${Loop}
FunctionEnd

; 편집 창을 찾는다. 제목은 src\lang.rs의 M::EditorTitle(4개 언어. 편집기에서 언어를 바꾸면 제목도 그 언어로 바뀐다)과
; 0.7.x의 한국어 제목이다.
Function ${UN}FindEditor
  StrCpy $R0 0
  StrCpy $R4 ""
  !insertmacro _FindEditorTitle "${UN}" "WindowSplit - Edit Templates"
  !insertmacro _FindEditorTitle "${UN}" "WindowSplit - 템플릿 편집"
  !insertmacro _FindEditorTitle "${UN}" "WindowSplit - 编辑模板"
  !insertmacro _FindEditorTitle "${UN}" "WindowSplit - テンプレートの編集"
  !insertmacro _FindEditorTitle "${UN}" "${OLD_NAME_KO} - 템플릿 편집"
FunctionEnd

Function ${UN}FindTray
  StrCpy $R4 "${MAIN_CLASS}"
  StrCpy $R5 ""
  Call ${UN}FindOurWindow
FunctionEnd

Function ${UN}ExeInUse
  StrCpy $R9 0
  !insertmacro _ExeInUse "$INSTDIR\${EXENAME}"
  !insertmacro _ExeInUse "$INSTDIR\${OLD_EXENAME}"
FunctionEnd

; $R0 창의 프로세스를 강제로 끝낸다(높은 권한의 프로세스면 실패하고 그대로 둔다).
Function ${UN}KillWindowProcess
  System::Call 'user32::GetWindowThreadProcessId(p $R0, *i .R7) i'
  System::Call 'kernel32::OpenProcess(i 0x0001, i 0, i $R7) p .R8' ; PROCESS_TERMINATE
  ${If} $R8 <> 0
    System::Call 'kernel32::TerminateProcess(p $R8, i 1) i'
    System::Call 'kernel32::CloseHandle(p $R8)'
  ${EndIf}
FunctionEnd

; 창이 없는 채로 남은 프로세스(시작 중이거나 멈춘 것)를 끝낸다. 설치 폴더에서 실행된 것만 끝낸다.
; PowerShell이 없거나 실패하거나 20초 안에 끝나지 않으면 그냥 넘어간다(4에서 안내한다).
Function ${UN}KillLeftovers
  StrCpy $R6 "$SYSDIR\WindowsPowerShell\v1.0\powershell.exe"
  ; 32비트 설치 프로그램에서는 64비트 PowerShell을 써야 64비트 프로세스의 경로를 읽을 수 있다.
  ${If} ${FileExists} "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
    StrCpy $R6 "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
  ${EndIf}
  ${IfNot} ${FileExists} $R6
    Return
  ${EndIf}
  ; 경로에 따옴표 등이 있어도 안전하도록 명령줄 대신 환경 변수로 넘긴다.
  StrCpy $R5 $INSTDIR
  System::Call 'kernel32::SetEnvironmentVariableW(w "WINDOWSPLIT_SETUP_DIR", w R5) i'
  nsExec::Exec /TIMEOUT=20000 '"$R6" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$d = [IO.Path]::GetFullPath($$env:WINDOWSPLIT_SETUP_DIR).TrimEnd([char]92); Get-Process -Name WindowSplit, winsplit -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and ([IO.Path]::GetDirectoryName($$_.Path) -ieq $$d) } | Stop-Process -Force -ErrorAction SilentlyContinue"'
  Pop $R7
FunctionEnd

Function ${UN}CloseRunning
  ; 1. 편집 창
  Call ${UN}FindEditor
  ${If} $R0 <> 0
    System::Call 'user32::PostMessageW(p $R0, i 0x0010, p 0, p 0)' ; WM_CLOSE
    !insertmacro _WaitGone ${UN}FindEditor 30
    ${DoWhile} $R0 <> 0
      ${IfThen} ${Silent} ${|} ${Break} ${|}
      ${If} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION|MB_TOPMOST "$(CLOSE_EDITOR)" IDCANCEL`
        Abort
      ${EndIf}
      Call ${UN}FindEditor
      !insertmacro _WaitGone ${UN}FindEditor 10
    ${Loop}
  ${EndIf}

  ; 2. 트레이
  Call ${UN}FindTray
  ${If} $R0 <> 0
    SendMessage $R0 0x0010 0 0 /TIMEOUT=2000 ; WM_CLOSE
    !insertmacro _WaitGone ${UN}FindTray 30
  ${EndIf}

  ; 3. 남은 것은 강제로 끝낸다(자동 모드의 편집 창, 응답하지 않는 트레이).
  ${For} $R2 1 5
    Call ${UN}FindEditor
    ${IfThen} $R0 = 0 ${|} ${ExitFor} ${|}
    Call ${UN}KillWindowProcess
    !insertmacro _WaitGone ${UN}FindEditor 20
  ${Next}
  Call ${UN}FindTray
  ${If} $R0 <> 0
    Call ${UN}KillWindowProcess
    !insertmacro _WaitGone ${UN}FindTray 20
  ${EndIf}
  !insertmacro _WaitFree "${UN}" 20
  ${If} $R9 = 1
    Call ${UN}KillLeftovers
    !insertmacro _WaitFree "${UN}" 30
  ${EndIf}

  ; 4. 그래도 남아 있으면 사용자가 끝내도록 안내한다.
  ${Do}
    Call ${UN}ExeInUse
    ${If} $R9 = 0
      Call ${UN}FindTray
      ${IfThen} $R0 = 0 ${|} ${Break} ${|}
    ${EndIf}
    ${IfThen} ${Silent} ${|} Abort ${|}
    ${If} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION|MB_TOPMOST "$(CLOSE_TRAY)" IDCANCEL`
      Abort
    ${EndIf}
    !insertmacro _WaitFree "${UN}" 10
  ${Loop}
FunctionEnd

!macroend

!insertmacro CLOSE_RUNNING_FUNCTIONS ""
!insertmacro CLOSE_RUNNING_FUNCTIONS "un."

Section "$(SEC_MAIN)" SecMain
  SectionIn RO
  Call CloseRunning
  SetOutPath "$INSTDIR"
  ; 0.7.x에서 업그레이드: 예전 이름의 실행 파일과 한국어 이름 바로 가기를 지운다.
  Delete "$INSTDIR\${OLD_EXENAME}"
  Delete "$SMPROGRAMS\${OLD_NAME_KO}.lnk"
  Delete "$DESKTOP\${OLD_NAME_KO}.lnk"
  File "/oname=${EXENAME}" "..\target\release\winsplit.exe"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$SMPROGRAMS\${APPNAME}.lnk" "$INSTDIR\${EXENAME}"

  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${APPNAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" "$INSTDIR\${EXENAME}"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  SectionGetSize ${SecMain} $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" $0
SectionEnd

Section "$(SEC_AUTOSTART)" SecAutostart
  WriteRegStr HKCU "${RUNKEY}" "${APPID}" '"$INSTDIR\${EXENAME}"'
SectionEnd

Section "$(SEC_DESKTOP)" SecDesktop
  CreateShortcut "$DESKTOP\${APPNAME}.lnk" "$INSTDIR\${EXENAME}"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "$(DESC_MAIN)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAutostart} "$(DESC_AUTOSTART)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesktop} "$(DESC_DESKTOP)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; 자동 실행을 선택하지 않고 다시 설치하면 예전 등록을 지운다.
Function .onInstSuccess
  SectionGetFlags ${SecAutostart} $0
  IntOp $0 $0 & ${SF_SELECTED}
  ${If} $0 == 0
    DeleteRegValue HKCU "${RUNKEY}" "${APPID}"
  ${EndIf}
FunctionEnd

; 완료 페이지의 안내 글은 "지금 실행" 체크 상자가 있으면 높이가 40u(약 4줄)뿐이라 아래가 잘린다(MUI2의 고정 값).
; 그 아래의 빈 곳을 쓴다: MUI의 글 칸은 숨기고 122u 높이로 새로 만들며(웰컴 페이지 글 칸처럼 처음부터 그 크기로 만든다.
; 만든 뒤 크기만 늘리면 늘어난 부분이 처음에 그려지지 않는 경우가 있었다), 체크 상자는 172u로 내린다(페이지 높이는 193u).
Var FinishText
Function FinishShow
  ShowWindow $mui.FinishPage.Text ${SW_HIDE}
  ${NSD_CreateLabel} 120u 45u 195u 122u "$(FINISH_TEXT)"
  Pop $FinishText
  SetCtlColors $FinishText "${MUI_TEXTCOLOR}" "${MUI_BGCOLOR}"
  ; 체크 상자: 왼쪽·크기는 그대로, 새 글 칸 위에서 127u(= 172u - 45u) 아래로 옮긴다.
  ; 대화 상자 단위 → 화소 비율은 새 글 칸의 높이(122u)로 구한다(nsDialogs가 쓴 것과 같은 비율).
  System::Call '*(i 0, i 0, i 0, i 0) p .r9'
  System::Call 'user32::GetWindowRect(p $FinishText, p r9) i'
  System::Call 'user32::MapWindowPoints(p 0, p $mui.FinishPage, p r9, i 2) i'
  System::Call '*$9(i, i .r2, i, i .r4)'
  System::Call 'user32::GetWindowRect(p $mui.FinishPage.Run, p r9) i'
  System::Call 'user32::MapWindowPoints(p 0, p $mui.FinishPage, p r9, i 2) i'
  System::Call '*$9(i .r1)'
  System::Free $9
  IntOp $5 $4 - $2
  IntOp $8 $5 * 127
  IntOp $8 $8 / 122
  IntOp $8 $8 + $2
  System::Call 'user32::SetWindowPos(p $mui.FinishPage.Run, p 0, i r1, i r8, i 0, i 0, i 0x15) i' ; NOSIZE|NOZORDER|NOACTIVATE
FunctionEnd

Function .onInit
  ; 바탕 화면 바로 가기는 기본으로 꺼 둔다. 예전에 만들어 둔 것이 있으면(예전 한국어 이름 포함) 이번에도 체크한다.
  ${If} ${FileExists} "$DESKTOP\${APPNAME}.lnk"
  ${OrIf} ${FileExists} "$DESKTOP\${OLD_NAME_KO}.lnk"
    SectionSetFlags ${SecDesktop} ${SF_SELECTED}
  ${Else}
    SectionSetFlags ${SecDesktop} 0
  ${EndIf}
  ; 업그레이드라면 자동 실행은 지금 상태를 따른다(트레이 메뉴에서 꺼 둔 자동 실행을 다시 켜지 않는다).
  ReadRegStr $0 HKCU "${UNINSTKEY}" "UninstallString"
  ${If} $0 != ""
    ReadRegStr $1 HKCU "${RUNKEY}" "${APPID}"
    ${If} $1 == ""
      SectionSetFlags ${SecAutostart} 0
    ${EndIf}
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Call un.CloseRunning
  Delete "$INSTDIR\${EXENAME}"
  Delete "$INSTDIR\${OLD_EXENAME}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  ; 0.7.x는 한국어 환경에서 바로 가기를 한국어 이름으로 만들었으므로 두 이름을 모두 지운다.
  Delete "$SMPROGRAMS\${APPNAME}.lnk"
  Delete "$DESKTOP\${APPNAME}.lnk"
  Delete "$SMPROGRAMS\${OLD_NAME_KO}.lnk"
  Delete "$DESKTOP\${OLD_NAME_KO}.lnk"
  DeleteRegValue HKCU "${RUNKEY}" "${APPID}"
  DeleteRegKey HKCU "${UNINSTKEY}"
  ; 편집 화면 캐시와 오류 기록은 지운다. %APPDATA%\WindowSplit 은 건드리지 않는다:
  ; 사용자가 만든 템플릿(config.json)과 백업, 깨진 설정을 옮겨 둔 config.broken-*.json 은 사용자 자료라서 남긴다.
  RMDir /r "$LOCALAPPDATA\${APPID}\webview"
  ; 편집 창을 막 닫았으면 WebView2 하위 프로세스가 조금 늦게 끝나 캐시 파일이 잠겨 있을 수 있다. 남았으면 잠시 뒤 한 번 더 지운다.
  ${If} ${FileExists} "$LOCALAPPDATA\${APPID}\webview\*.*"
    Sleep 2000
    RMDir /r "$LOCALAPPDATA\${APPID}\webview"
  ${EndIf}
  Delete "$LOCALAPPDATA\${APPID}\error.log"
  RMDir "$LOCALAPPDATA\${APPID}"
SectionEnd

; ───────────── 문구: 영어, 한국어, 중국어(간체), 일본어 ─────────────

LangString CAPTION ${LANG_ENGLISH} "WindowSplit ${VERSION} Setup"
LangString CAPTION ${LANG_KOREAN} "WindowSplit ${VERSION} 설치"
LangString CAPTION ${LANG_SIMPCHINESE} "WindowSplit ${VERSION} 安装"
LangString CAPTION ${LANG_JAPANESE} "WindowSplit ${VERSION} セットアップ"

LangString WELCOME_TEXT ${LANG_ENGLISH} "\
WindowSplit divides your screen into zones you design (templates) and snaps windows exactly into them.$\r$\n$\r$\n\
•  Hotkey placement - Ctrl+Alt+number sends the current window to that zone$\r$\n\
•  Drag placement - hold Shift while dragging a window and drop it on a zone$\r$\n\
•  App bundles - open your usual apps at once, each in its place$\r$\n\
•  Template editor - draw the split you want on a grid$\r$\n$\r$\n\
It installs for the current user only, without administrator rights. Templates you made before are kept.$\r$\n$\r$\n\
Click Next to continue."
LangString WELCOME_TEXT ${LANG_KOREAN} "\
WindowSplit은 화면을 미리 만들어 둔 영역(템플릿)으로 나누고, 창을 그 자리에 딱 맞게 놓아 주는 프로그램입니다.$\r$\n$\r$\n\
•  단축키 배치 - Ctrl+Alt+숫자로 지금 창을 그 번호 영역에$\r$\n\
•  드래그 배치 - Shift를 누른 채 창을 끌어 영역에 놓기$\r$\n\
•  앱 묶음 실행 - 자주 쓰는 앱을 한 번에 켜고 제자리에 배치$\r$\n\
•  템플릿 편집 - 격자 위에 원하는 분할을 직접 그리기$\r$\n$\r$\n\
관리자 권한 없이 현재 사용자 계정에만 설치합니다. 전에 만든 템플릿은 그대로 유지됩니다.$\r$\n$\r$\n\
계속하려면 [다음]을 누르세요."
LangString WELCOME_TEXT ${LANG_SIMPCHINESE} "\
WindowSplit 可以把屏幕划分为预先设计好的区域（模板），并把窗口精确地放入其中。$\r$\n$\r$\n\
•  快捷键排列 - 按 Ctrl+Alt+数字 把当前窗口放到对应编号的区域$\r$\n\
•  拖动排列 - 按住 Shift 拖动窗口并放到区域上$\r$\n\
•  应用组合 - 一次打开常用应用并各就各位$\r$\n\
•  模板编辑 - 在网格上画出想要的分割$\r$\n$\r$\n\
无需管理员权限，仅为当前用户安装。以前创建的模板会保留。$\r$\n$\r$\n\
单击 [下一步] 继续。"
LangString WELCOME_TEXT ${LANG_JAPANESE} "\
WindowSplit は、画面をあらかじめ作っておいたゾーン (テンプレート) に分け、ウィンドウをその位置にぴったり配置するプログラムです。$\r$\n$\r$\n\
•  ショートカット配置 - Ctrl+Alt+数字 で現在のウィンドウをその番号のゾーンへ$\r$\n\
•  ドラッグ配置 - Shift を押しながらウィンドウをドラッグしてゾーンに置く$\r$\n\
•  アプリセット - よく使うアプリをまとめて起動し、定位置に配置$\r$\n\
•  テンプレート編集 - グリッド上に好きな分割を描く$\r$\n$\r$\n\
管理者権限なしで、現在のユーザーにのみインストールします。以前作ったテンプレートはそのまま残ります。$\r$\n$\r$\n\
続けるには [次へ] をクリックしてください。"

LangString COMPONENTS_TOP ${LANG_ENGLISH} "Choose what to set up. You can change these later from the tray menu."
LangString COMPONENTS_TOP ${LANG_KOREAN} "함께 설정할 항목을 고르세요. 나중에 트레이 메뉴에서도 바꿀 수 있습니다."
LangString COMPONENTS_TOP ${LANG_SIMPCHINESE} "请选择要一并设置的项目。以后也可以在托盘菜单中更改。"
LangString COMPONENTS_TOP ${LANG_JAPANESE} "一緒に設定する項目を選んでください。後からトレイメニューでも変更できます。"

LangString FINISH_TITLE ${LANG_ENGLISH} "Setup is complete"
LangString FINISH_TITLE ${LANG_KOREAN} "설치가 끝났습니다"
LangString FINISH_TITLE ${LANG_SIMPCHINESE} "安装完成"
LangString FINISH_TITLE ${LANG_JAPANESE} "セットアップが完了しました"

LangString FINISH_TEXT ${LANG_ENGLISH} "\
WindowSplit runs in the notification area (tray) at the right end of the taskbar.$\r$\n$\r$\n\
•  Double-click the tray icon - open the template editor$\r$\n\
•  Right-click the tray icon - pick a template, launch an app bundle, change the language$\r$\n\
•  Ctrl+Alt+1~9 - send the current window to that zone$\r$\n\
•  Shift+drag - drag a window onto a zone$\r$\n\
•  Ctrl+Alt+0 - launch the app bundle$\r$\n$\r$\n\
Each template's own hotkeys (switch template, launch its app bundle) are set in [Edit templates]. The hotkeys above are changed in %APPDATA%\WindowSplit\config.json."
LangString FINISH_TEXT ${LANG_KOREAN} "\
WindowSplit은 작업 표시줄 오른쪽 알림 영역(트레이)에서 실행됩니다.$\r$\n$\r$\n\
•  트레이 아이콘 더블클릭 - 템플릿 편집 창 열기$\r$\n\
•  트레이 아이콘 오른쪽 클릭 - 템플릿 고르기, 앱 묶음 실행, 언어 바꾸기$\r$\n\
•  Ctrl+Alt+1~9 - 지금 창을 그 번호 영역으로$\r$\n\
•  Shift+드래그 - 창을 끌어서 영역에 놓기$\r$\n\
•  Ctrl+Alt+0 - 앱 묶음 실행$\r$\n$\r$\n\
템플릿마다의 단축키(템플릿 전환, 앱 묶음 실행)는 [템플릿 편집]에서 정합니다. 위의 단축키는 %APPDATA%\WindowSplit\config.json에서 바꿉니다."
LangString FINISH_TEXT ${LANG_SIMPCHINESE} "\
WindowSplit 在任务栏右侧的通知区域（托盘）中运行。$\r$\n$\r$\n\
•  双击托盘图标 - 打开模板编辑窗口$\r$\n\
•  右键单击托盘图标 - 选择模板、启动应用组合、更改语言$\r$\n\
•  Ctrl+Alt+1~9 - 把当前窗口放到对应编号的区域$\r$\n\
•  Shift+拖动 - 拖动窗口并放到区域上$\r$\n\
•  Ctrl+Alt+0 - 启动应用组合$\r$\n$\r$\n\
每个模板自己的快捷键（切换模板、启动应用组合）在 [编辑模板] 中设置。上面的快捷键在 %APPDATA%\WindowSplit\config.json 中更改。"
LangString FINISH_TEXT ${LANG_JAPANESE} "\
WindowSplit はタスクバー右端の通知領域 (トレイ) で動作します。$\r$\n$\r$\n\
•  トレイアイコンをダブルクリック - テンプレート編集ウィンドウを開く$\r$\n\
•  トレイアイコンを右クリック - テンプレートの選択、アプリセットの起動、言語の変更$\r$\n\
•  Ctrl+Alt+1~9 - 現在のウィンドウをその番号のゾーンへ$\r$\n\
•  Shift+ドラッグ - ウィンドウをドラッグしてゾーンに置く$\r$\n\
•  Ctrl+Alt+0 - アプリセットを起動$\r$\n$\r$\n\
テンプレートごとのショートカット (テンプレートの切り替え、アプリセットの起動) は [テンプレートを編集] で設定します。上のショートカットは %APPDATA%\WindowSplit\config.json で変更します。"

LangString RUN_NOW ${LANG_ENGLISH} "Run WindowSplit now"
LangString RUN_NOW ${LANG_KOREAN} "WindowSplit 지금 실행"
LangString RUN_NOW ${LANG_SIMPCHINESE} "立即运行 WindowSplit"
LangString RUN_NOW ${LANG_JAPANESE} "WindowSplit を今すぐ実行"

LangString SEC_MAIN ${LANG_ENGLISH} "WindowSplit (required)"
LangString SEC_MAIN ${LANG_KOREAN} "WindowSplit (필수)"
LangString SEC_MAIN ${LANG_SIMPCHINESE} "WindowSplit（必需）"
LangString SEC_MAIN ${LANG_JAPANESE} "WindowSplit (必須)"

LangString SEC_AUTOSTART ${LANG_ENGLISH} "Start with Windows"
LangString SEC_AUTOSTART ${LANG_KOREAN} "시작 시 자동 실행"
LangString SEC_AUTOSTART ${LANG_SIMPCHINESE} "开机时自动启动"
LangString SEC_AUTOSTART ${LANG_JAPANESE} "起動時に自動実行"

LangString SEC_DESKTOP ${LANG_ENGLISH} "Desktop shortcut"
LangString SEC_DESKTOP ${LANG_KOREAN} "바탕 화면 바로 가기"
LangString SEC_DESKTOP ${LANG_SIMPCHINESE} "桌面快捷方式"
LangString SEC_DESKTOP ${LANG_JAPANESE} "デスクトップ ショートカット"

LangString DESC_MAIN ${LANG_ENGLISH} "Installs the program and a Start menu shortcut."
LangString DESC_MAIN ${LANG_KOREAN} "프로그램 본체와 시작 메뉴 바로 가기를 설치합니다."
LangString DESC_MAIN ${LANG_SIMPCHINESE} "安装程序本体和开始菜单快捷方式。"
LangString DESC_MAIN ${LANG_JAPANESE} "プログラム本体とスタートメニューのショートカットをインストールします。"

LangString DESC_AUTOSTART ${LANG_ENGLISH} "WindowSplit starts in the tray automatically when you turn on the computer."
LangString DESC_AUTOSTART ${LANG_KOREAN} "컴퓨터를 켜면 WindowSplit이 트레이에서 자동으로 시작됩니다."
LangString DESC_AUTOSTART ${LANG_SIMPCHINESE} "开机后 WindowSplit 会在托盘中自动启动。"
LangString DESC_AUTOSTART ${LANG_JAPANESE} "パソコンを起動すると、WindowSplit がトレイで自動的に開始されます。"

LangString DESC_DESKTOP ${LANG_ENGLISH} "Creates a WindowSplit icon on the desktop."
LangString DESC_DESKTOP ${LANG_KOREAN} "바탕 화면에 WindowSplit 아이콘을 만듭니다."
LangString DESC_DESKTOP ${LANG_SIMPCHINESE} "在桌面上创建 WindowSplit 图标。"
LangString DESC_DESKTOP ${LANG_JAPANESE} "デスクトップに WindowSplit のアイコンを作成します。"

LangString CLOSE_EDITOR ${LANG_ENGLISH} "The WindowSplit template editor is still open.$\r$\n$\r$\nSave or close your changes in the editor window, then click Retry.$\r$\nClick Cancel to stop."
LangString CLOSE_EDITOR ${LANG_KOREAN} "WindowSplit 템플릿 편집 창이 열려 있습니다.$\r$\n$\r$\n편집 창에서 저장하거나 닫은 뒤 [다시 시도]를 누르세요.$\r$\n[취소]를 누르면 그만둡니다."
LangString CLOSE_EDITOR ${LANG_SIMPCHINESE} "WindowSplit 的模板编辑窗口仍处于打开状态。$\r$\n$\r$\n请在编辑窗口中保存或关闭后，单击 [重试]。$\r$\n单击 [取消] 将停止。"
LangString CLOSE_EDITOR ${LANG_JAPANESE} "WindowSplit のテンプレート編集ウィンドウが開いています。$\r$\n$\r$\n編集ウィンドウで保存するか閉じてから、[再試行] をクリックしてください。$\r$\n[キャンセル] をクリックすると中止します。"

; [종료] 등은 트레이 메뉴의 실제 문구(src\lang.rs M::MenuExit)와 같게 쓴다.
LangString CLOSE_TRAY ${LANG_ENGLISH} "WindowSplit is running and could not be closed automatically. This happens when it was started as administrator.$\r$\n$\r$\nClose the template editor if it is open, right-click the WindowSplit icon in the notification area (tray) and choose [Exit], then click Retry.$\r$\nClick Cancel to stop."
LangString CLOSE_TRAY ${LANG_KOREAN} "WindowSplit이 실행 중인데 자동으로 끝내지 못했습니다. 관리자 권한으로 실행한 경우에 이렇게 됩니다.$\r$\n$\r$\n템플릿 편집 창이 열려 있으면 닫고, 알림 영역(트레이)의 WindowSplit 아이콘을 오른쪽 클릭해 [종료]로 끝낸 뒤 [다시 시도]를 누르세요.$\r$\n[취소]를 누르면 그만둡니다."
LangString CLOSE_TRAY ${LANG_SIMPCHINESE} "WindowSplit 正在运行，但无法自动关闭。以管理员身份运行时会出现这种情况。$\r$\n$\r$\n如果模板编辑窗口已打开，请先关闭它；然后右键单击通知区域（托盘）中的 WindowSplit 图标，选择 [退出]，再单击 [重试]。$\r$\n单击 [取消] 将停止。"
LangString CLOSE_TRAY ${LANG_JAPANESE} "WindowSplit が実行中ですが、自動的に終了できませんでした。管理者として実行している場合にこうなります。$\r$\n$\r$\nテンプレート編集ウィンドウが開いていれば閉じてから、通知領域 (トレイ) の WindowSplit アイコンを右クリックして [終了] を選び、[再試行] をクリックしてください。$\r$\n[キャンセル] をクリックすると中止します。"
