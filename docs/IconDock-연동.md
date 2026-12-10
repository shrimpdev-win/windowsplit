# IconDock 그룹 배치 (0.6.2)

영역 배치를 지원하는 새 IconDock과 함께 사용합니다. 기존 아이콘독 실행 파일도 함께 업데이트해야 합니다.

- 그룹 머리글을 Shift를 누른 채 끌어 영역에 놓거나, 그룹을 클릭한 뒤 Ctrl+Alt+1~9로 배치합니다. 사용자가 바꾼 단축키가 있으면 해당 키를 따릅니다.
- 템플릿 편집기의 실행 중인 앱 목록에서 IconDock 그룹을 각각 선택할 수 있습니다. 선택한 그룹 이름이 제목 조건에 자동으로 들어갑니다.
- 트레이의 **지금 배치된 앱을 이 템플릿에 저장**에서도 그룹 이름을 함께 저장하여 앱 묶음 실행 시 그룹끼리 자리가 바뀌지 않도록 합니다.
- 그룹은 배치 영역의 왼쪽 위에서 시작합니다. 영역보다 크면 모든 아이콘·글자·여백을 같은 비율로 축소하며, 작은 그룹은 원래 크기를 유지합니다. 창은 항상 내용에 밀착하며 스크롤이 없습니다.
- 아이콘을 줄이거나 크기를 바꾸면 창도 자동으로 줄어듭니다. 위치와 최대 배치 범위는 재실행 후에도 복원됩니다.
- 배치 영역 제한을 없애려면 IconDock 그룹 우클릭 → **영역 맞춤 해제**를 선택하거나 모서리를 끌어 직접 크기를 조절합니다.

그룹 이름을 서로 다르게 지정하고, 이름을 바꿨다면 템플릿에서 다시 선택하세요. 숨긴 그룹은 IconDock 트레이에서 먼저 켜야 배치할 수 있습니다. 두 프로그램은 같은 권한 수준으로 실행하세요.

## 창 배치 계약

IconDock 그룹 HWND만 `IconDock.ZoneWindow.v1` 속성을 값 1로 게시합니다. WindowSplit은 표시 중인 해당 최상위 창에 한해 도구 창/소유자 창 제외 규칙을 예외 처리하며, 일반 도구 창과 숨겨진 그룹은 계속 제외합니다.

자동 크기를 지원하는 IconDock은 `IconDock.AutoSize.v1`도 값 1로 게시합니다. 이 창에는 등록 메시지 `IconDock.FitZone.v1`의 wParam/lParam으로 영역의 가로/세로 픽셀 수를 보냅니다. IconDock이 내용 전체의 비율을 조절하고 1을 응답하면, WindowSplit은 `SWP_NOSIZE`로 영역의 왼쪽 위 좌표에 옮깁니다. 현재 배치 저장도 이 기준으로 그룹을 찾습니다. 응답 대기는 500ms로 제한하며 자동 크기를 해제하지 않습니다.

이전 IconDock에는 기존 `IconDock.PrepareZone.v1` 계약을 사용합니다. 새 IconDock도 WindowSplit 0.6.0의 기존 요청을 받아 자동 크기와 비율 축소로 처리합니다.

관련 API: [Windows 창 속성](https://learn.microsoft.com/en-us/windows/win32/winmsg/window-properties), [SetWindowPos](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowpos).

## 검증

일반 검증: `cargo test`

실제 IconDock과의 통합 검증(PowerShell):

```powershell
$env:ICONDOCK_TEST_EXE = '<새 빌드의 절대 경로>\IconDock.exe'
cargo test icon_dock_placement_and_restart -- --ignored --nocapture
```

통합 검증은 임시 설정과 별도 프로세스를 사용하여 두 그룹의 비율 축소와 왼쪽 위 배치, 배치 저장 시 인식, 이름 구분, 숨긴 그룹 제외, 앱 묶음 재사용, 프로세스 재시작 후 복원을 확인합니다. 평소 사용하는 설정은 수정하지 않습니다.
