# key2gksrmf — 동작 구조 및 기능 사양 (상세설계)

> 대상: Windows 10/11 Win32 네이티브 단일 프로세스 트레이 앱
>
> 기준: 현재 구현 상태 (`Cargo.toml` version)
>
> **서비스사양**: [.cursor/rules/project-standards.mdc](../.cursor/rules/project-standards.mdc)

---

## 1. 목적 및 범위

### 1.1 목적

- 한글 키보드 레이아웃이 설치되지 않은 환경에서도 QWERTY 물리키로 두벌식 한글 입력이 가능하도록 한다.
- 트레이 상주형 경량 앱으로 실행 후 즉시 입력창에서 타이핑할 수 있게 한다.
- 웹뷰·대형 런타임 없이 Rust + Win32로 포터블하게 동작한다.

### 1.2 In-Scope

- 입력 창 포커스 안에서 `WM_KEYDOWN` 물리키 → 두벌식 한글 완성형 조합
- 한/영 모드 전환 (상단바 `한`|`A` 세그먼트 클릭, F1)
- 제목 표시줄을 겸하는 상단바 한 줄: Wrap 토글(Alt+Z), 탭·개행 표시, 항상 위 토글 등. 트레이 컨텍스트 메뉴
- 여러 단계 되돌리기·다시 실행 (Ctrl+Z / Ctrl+Y)
- 창 투명도(0~80%), 그림판(종이만 비치는 트레이싱)
- Windows 라이트/다크 테마·강조색 추종 (실행 중 전환 즉시 반영), 트레이 메뉴에서 라이트/다크 직접 선택, 모니터별 DPI(PerMonitorV2)
- 설정 영속화(JSON), 창 위치·크기 저장, 시작 프로그램 레지스트리 동기화
- 단일 인스턴스(mutex), 전역 단축키 Ctrl+Alt+Shift+G 창 열기(기본 off)
- 볼륨 키: Scroll Lock·Pause로 Windows 볼륨 조절 (기본 off)
- 내장 한글 폰트 (Pretendard Regular)
- Windows 표준 Unicode 클립보드 복사/붙여넣기, 탐색기에서 복사한 파일의 경로 붙여넣기
- 번역 렌즈: 일본어·영어 → 한국어 (내장 사전, 오프라인)

### 1.3 Out-of-Scope

- 웹/모바일/크로스플랫폼 GUI 프레임워크 전환
- 계정, 동기화, 클라우드 저장
- macOS/Linux 포팅
- 다른 앱 포커스에서의 입력 변환 (전역 키보드 훅은 볼륨 키에만 쓴다)
- UTF-8 바이트 전용 클립보드 복사 (별도 기능으로만 검토)

### 1.4 런타임 특성

- Rust 2021, Win32 `W` API
- 단일 실행 파일, 무설치(포터블) 지향
- 릴리스: `lto`, `strip`, `opt-level = "z"`

---

## 2. 핵심 설계 결정

### 2.1 입력 모델 (현재 구현)

- **물리키 기반 조합**을 사용한다. `EDIT` subclass `edit_proc`에서 `WM_KEYDOWN`을 가로채 `KeyEvent`로 만들고 `InputController::handle_key`에 넘긴다.
- `InputController`(`src/input_controller.rs`)는 Win32를 모르는 상태 기계다. 모드, 조합 시작 위치(UTF-16), WM_CHAR 억제 플래그를 갖고 `TextBuffer` 트레이트(선택·치환)로만 텍스트를 다룬다. 운영에서는 `editor_window::EditBuffer(HWND)`, 테스트에서는 메모리 버퍼와 실제 EDIT를 쓴다.
- `map_physical_key_to_eng`로 가상키를 두벌식 영문 키로 매핑한 뒤 `HangulComposer::feed_key`에 전달한다. Alt가 눌린 키(`WM_SYSKEYDOWN`)는 조합하지 않는다.
- 조합 중 텍스트는 `EM_REPLACESEL`로 선택 영역만 갱신하고, 확정분(`committed`)은 즉시 커밋한다.
- 초기 `EN_CHANGE` 후처리 방식은 제거했다. (`doc/issues/01-input-model-physical-key.md` 참고)

### 2.2 조합 tail 분리

- Backspace 시 전체 키 버퍼 재변환으로 앞 음절이 오염되는 문제를 막기 위해 `ComposerStep { committed, composing }`를 사용한다.
- `pop_key()`는 마지막 키 1타만 되돌린다. 예: `한국어이` → Backspace → `한국어ㅇ`.

### 2.3 한/영 모드

- 오른쪽 Alt 토글은 Windows 시스템 키 충돌로 **채택하지 않음**.
- 상단바 `한` | `A` 세그먼트 클릭(또는 옆의 `F1` 배지 클릭), **F1**으로 전환. F1은 메시지 루프 한 곳에서 처리한다.
- 한 모드: 물리키 조합. 영 모드: 기본 `EDIT` 동작에 위임.

### 2.4 문자 인코딩 및 클립보드 정책

- 앱 내부: Rust `String` (UTF-8)
- Win32 `EDIT` / `W` API: UTF-16
- 클립보드: Windows 표준 `CF_UNICODETEXT` (UTF-16LE). 붙여넣을 텍스트가 없으면 파일 목록 `CF_HDROP`도 읽는다 (5.3)
- 기본 `Ctrl+C`는 표준 유니코드 텍스트 복사 유지. UTF-8 바이트가 필요하면 별도 내보내기 기능으로 검토.

### 2.5 폰트

- Pretendard Regular를 `include_bytes`로 내장, `AddFontMemResourceEx` 등록 후 `WM_SETFONT` 적용.
- 적용 대상: 에디터(`EDIT`), 상단바 `한`/`A` 글자. 높이는 DPI에 비례(96 DPI에서 16px), `WM_DPICHANGED` 시 재생성.
- 상단바 아이콘은 Segoe Fluent Icons(Win10은 Segoe MDL2 Assets), 단축키 배지는 Segoe UI.
- 등록 실패 시 시스템 기본 폰트 fallback.

---

## 3. 모듈 구조 및 책임

```mermaid
flowchart LR
    main[main.rs] --> appInfo[app_info]
    main --> trayManager[tray_manager]
    main --> editorWindow[editor_window]
    main --> configStore[config_store]
    main --> startupRegistry[startup_registry]
    main --> fontManager[font_manager]
    main --> inputController[input_controller]
    main --> systemTheme[system_theme]
    main --> windowOpacity[window_opacity]
    main --> canvasWindow[canvas_window]
    main --> canvasExport[canvas_export]
    main --> penPopup[pen_popup]
    main --> lensWindow[lens_window]
    main --> volumeKeys[volume_keys]
    canvasWindow --> drawing[drawing]
    canvasExport --> drawing
    lensWindow --> screenOcr[screen_ocr]
    lensWindow --> jaKo[ja_ko]
    lensWindow --> enKo[en_ko]
    jaKo --> korean[korean]
    enKo --> korean
    inputController --> hangulEngine[hangul_engine]
    trayManager --> configStore
    trayManager --> appInfo
    trayManager --> systemTheme
    editorWindow --> inputController
```

| 모듈 | 파일 | 역할 |
|---|---|---|
| 앱 진입점 | `src/main.rs` | `wnd_proc`, `edit_proc`(얇은 껍데기), 메시지 루프, 테마·DPI 적용, 단일 인스턴스 |
| 입력 컨트롤러 | `src/input_controller.rs` | 키 이벤트 → 조합·편집 (`InputController`, `TextBuffer`), 되돌리기 기록(`input_controller/history.rs`), 테스트 하네스(`input_controller/tests.rs`) |
| 시스템 테마 | `src/system_theme.rs` | 고른 테마와 Windows 설정으로 라이트·다크 판단, 작업 표시줄 테마, 강조색, 메뉴 테마 |
| 앱 식별자 | `src/app_info.rs` | 앱 이름, 창/owner 클래스, mutex 이름, 타이틀, 단축키 표시 문자열 |
| 트레이 | `src/tray_manager.rs` | 아이콘 등록·재등록, 테마·DPI별 아이콘, 컨텍스트 메뉴, 창 표시/포커스 |
| 볼륨 키 | `src/volume_keys.rs` | Scroll Lock·Pause 키보드 훅, Windows 볼륨 조절 |
| 에디터 창 | `src/editor_window.rs` | 팔레트, 상단바(`k2g_toolbar`)·거터(`k2g_gutter`)·EDIT 생성·리사이즈, DPI 배율 |
| 창 투명도 | `src/window_opacity.rs` | 창 전체 알파, 슬라이더 팝업(`pre_translate`로 Enter·Esc 처리) |
| 그림판 모델 | `src/drawing.rs` | 선 목록, 지우개 판정, 실행 취소, 캔버스 이동 (Win32 비의존) |
| 그림판 창 | `src/canvas_window.rs` | 캔버스(`k2g_canvas`), 잉크 오버레이(`k2g_ink_overlay`), 마우스·단축키 |
| 그림 내보내기 | `src/canvas_export.rs` | 클립보드 `CF_DIB`, PNG 저장 |
| 펜 팝업 | `src/pen_popup.rs` | 색·굵기 선택 |
| 번역 렌즈 창 | `src/lens_window.rs` | 마우스 멈춤 감지, 작업 스레드, 결과 창(`k2g_lens`) |
| 화면 글자 인식 | `src/screen_ocr.rs` | 캡처, 명암 보정, 내장 OCR, 줄 고르기, 후리가나 |
| 일본어 풀이 | `src/ja_ko.rs` | 내장 사전, 활용 되돌리기, 조사, OCR 오인식 보정 (Win32 비의존) |
| 영어 풀이 | `src/en_ko.rs` | 내장 사전, 구문 분석, 언어 구별, OCR 오인식 보정 (Win32 비의존) |
| 한국어 활용 | `src/korean.rs` | 기본형 → 높임·과거·관형형 등, 받침에 맞는 조사 (Win32 비의존) |
| 한글 엔진 | `src/hangul_engine.rs` | `HangulComposer`, `convert_eng_to_kor`, 조합 테이블 |
| 설정 | `src/config_store.rs` | `config.json` 로드/저장 |
| 시작 프로그램 | `src/startup_registry.rs` | `HKCU\...\Run` 등록/해제 |
| 폰트 | `src/font_manager.rs` | 내장 폰트 메모리 등록, `HFONT` 생성·해제 |

> 입력 처리 로직은 `input_controller.rs`에 있고, `main.rs`의 `edit_proc`은 메시지를 `KeyEvent`로 바꿔 넘기기만 한다.

---

## 4. 기동~종료 생명주기

```mermaid
flowchart TD
    boot[ProcessStart] --> singleInstance{AcquireMutex}
    singleInstance -->|AlreadyExists| focusExisting[FocusExistingWindowAndExit]
    singleInstance -->|Ok| loadConfig[LoadAppConfig]
    loadConfig --> syncRegistry[SyncStartupRegistry]
    syncRegistry --> createOwner[CreateInvisibleOwnerWindow]
    createOwner --> createMain[CreateMainWindowAndControls]
    createMain --> loadFont[LoadEmbeddedFont]
    loadFont --> registerTray[RegisterTrayIcon]
    registerTray --> showWindow[ShowWindowAndFocusEdit]
    showWindow --> eventLoop[RunMessageLoop]

    eventLoop -->|TrayClick| toggleWindow[ShowOrHideWindow]
    eventLoop -->|TrayDoubleClick| focusWindow[ShowOrFocusWindow]
    eventLoop -->|TrayRightClick| openMenu[OpenContextMenu]
    eventLoop -->|ThemeChanged| applyTheme[ApplyTheme]
    eventLoop -->|TaskbarCreated| reAddTray[ReAddTrayIcon]
    eventLoop -->|F1| toggleMode[ToggleHanEngMode]
    eventLoop -->|WM_HOTKEY| focusWindow
    eventLoop -->|WM_CLOSE| hideWindow[HideAndSaveBounds]
    openMenu -->|Exit| shutdown[CleanupAndQuit]

    focusWindow --> eventLoop
    toggleWindow --> eventLoop
    applyTheme --> eventLoop
    reAddTray --> eventLoop
    toggleMode --> eventLoop
    hideWindow --> eventLoop
    shutdown --> endNode[ProcessExit]
    focusExisting --> endNode
```

---

## 5. UI 상세 설계

### 5.1 메인 창

- 기본 크기: 500×500 (`config.json`에서 복원 가능)
- 최초 실행: 창 표시 + 에디터 포커스
- 닫기·최소화: 트레이로 숨김 (종료 아님), 위치·크기 저장
- 작업 표시줄: 미표시 (invisible owner 창 패턴)
- 리사이즈: `WS_THICKFRAME`, 거터·에디터는 창 가장자리까지 여백 없이 배치
- 최소 창 폭: 상단바 컨트롤이 겹치지 않도록 `WM_GETMINMAXINFO`로 제한 (`AdjustWindowRectExForDpi`의 좌·우·아래 테두리만 더한다). 가장 좁을 때도 창을 끌 빈 곳 40px을 남긴다
- 제목 표시줄 없음: `WM_NCCALCSIZE`에서 캡션 자리까지 클라이언트로 쓴다. 캡션 스타일은 남겨 그림자·둥근 모서리·시스템 메뉴를 유지한다. 상단바(`toolbar_wnd_proc`)는 버튼 밖에서 `HTTRANSPARENT`를 돌려주고, 메인 창(`caption_hit_test`)이 맨 위 4px은 크기 조절, 나머지는 `HTCAPTION`(이동·우클릭 시스템 메뉴)으로 처리한다
- DPI: 매니페스트 PerMonitorV2. 치수는 96 DPI 기준 값을 `editor_window::px()`로 환산, `WM_DPICHANGED`에서 폰트·아이콘·레이아웃 재계산
- 테마: 트레이 메뉴에서 고른 `AppConfig.theme`(`system`·`light`·`dark`)을 따른다 (`system_theme::is_dark`). `system`(기본)이면 `AppsUseLightTheme`을 읽는다. 이에 따라 다크 창 테두리(`DWMWA_USE_IMMERSIVE_DARK_MODE`), 다크 팔레트, 다크 스크롤바·툴팁(`SetWindowTheme("DarkMode_Explorer")`). `WM_SETTINGCHANGE("ImmersiveColorSet")`·`WM_DWMCOLORIZATIONCOLORCHANGED`에서 즉시 재적용
- 창 아이콘: 다크 모드면 흰 '나'(102), 아니면 검은 '나'(101). DPI 크기에 맞춰 `WM_SETICON`(Alt+Tab)과 상단바 왼쪽 끝(`set_app_icon`)에 같이 쓴다
- 타이틀: `key2gksrmf 64bit {version}` (`app_info::window_title`). 화면에는 그리지 않고 Alt+Tab·화면 낭독기용으로만 쓴다
- 단일 인스턴스: mutex `Local\\key2gksrmf_single_instance` (디버그 빌드는 `_debug` 접미사로 별도 인스턴스)

### 5.2 상단바 (높이 32px @96DPI)

커스텀 그리기 자식 창 `k2g_toolbar` 하나로 그린다 (메모리 DC 더블버퍼, 도형은 GDI+ 안티앨리어싱, 글자는 GDI ClearType). 테마 버튼 컨트롤을 쓰지 않으므로 다크 모드 색을 그대로 적용할 수 있다.

```
   ╭────┬────╮ [F1]       ╭───╮╭───╮╭──────────╮╭───╮╭───╮
나 │ 한 │ A  │  (창 끌기)  │ → ││ ↵ ││ ↵ [Alt+Z]││ ☼ ││ 📌│  ×
   ╰────┴────╯            ╰───╯╰───╯╰──────────╯╰───╯╰───╯
```

| 영역 | 클릭 시 `WM_COMMAND` | 설명 |
|---|---|---|
| `한` 칸 | `IDC_MODE_HAN` (2002) | 세그먼트, 선택 칸은 강조색 배경 |
| `A` 칸 | `IDC_MODE_ENG` (2003) | |
| `F1` 배지 | 현재 모드의 반대 | 단축키 표시 겸 토글 |
| 탭 표시 (`→`, Segoe UI Symbol) | `IDC_SHOW_TABS` (2007) | 켜짐 표시는 Wrap과 같음. 설정 `show_tabs` |
| 개행 표시 (`↵`, Segoe UI Symbol) | `IDC_SHOW_NEWLINES` (2008) | 설정 `show_newlines` |
| Wrap (↵ `E751`) + `Alt+Z` 배지 | `IDC_WORD_WRAP_CHECK` (2004) | 켜짐: 옅은 강조색 배경 + 강조색 아이콘 |
| 번역 렌즈 | `IDC_LENS` (2016) | `F2`와 같다. 켜짐 여부는 저장하지 않는다 |
| 그림판 (붓 `E771`) | `IDC_DRAW_MODE` (2009) | 에디터 ↔ 그림판 전환. 두 모드에서 같은 자리에 있다 |
| 투명도 (`E793`) | `IDC_OPACITY_BUTTON` (2006) | 슬라이더 팝업 토글. 투명도 > 0이면 켜짐 표시, 툴팁에 현재 % |
| 항상 위 (핀 `E718`/`E840`) | `IDC_ALWAYS_ON_TOP_CHECK` (2001) | 트레이 메뉴와 동기화 |
| 닫기 (`E8BB`) | `IDC_CLOSE` (2017) | `WM_CLOSE`로 트레이에 숨긴다. hover는 빨간 바탕. 두 모드에서 같은 자리에 있다 |

- 그림판 모드에서는 글 입력용 버튼(한/A·탭·개행·Wrap·번역 렌즈) 대신 왼쪽에 펜(2010)·지우개(2011)·손(2015)·색/굵기(2012)·복사(2013)·저장(2014)을 보여 준다. `ToolbarLayout::rect`가 안 보이는 버튼에 None을 돌려주므로 hit test·툴팁도 함께 빠진다
- 상태는 `editor_window::toolbar_set_state(ToolbarFlags { .. })`로 반영 (`main::sync_toolbar`)
- hover/press는 `TrackMouseEvent`·`SetCapture`로 추적, 눌렀다 같은 영역에서 떼면 실행
- 창이 좁아 모두 들어가지 않으면 단축키 배지부터 숨긴다 (툴팁에는 계속 단축키 표시)
- 툴팁: `tooltips_class32` 하나에 영역별 rect 도구(`TTF_SUBCLASS`), 리사이즈 시 `TTM_NEWTOOLRECTW`
- 단축키 문자열은 `app_info::SHORTCUT_*` 상수 하나로 배지·툴팁·트레이 메뉴가 공유

### 5.3 입력 영역

- Win32 멀티라인 `EDIT` (`ES_MULTILINE`, `ES_AUTOVSCROLL`, `ES_WANTRETURN`)
- `word_wrap=true`(기본): 가로 스크롤 없음 → 창 너비 초과 시 자동 줄바꿈
- `word_wrap=false`: `WS_HSCROLL` + `ES_AUTOHSCROLL`로 가로 스크롤
- Wrap 토글 시 `ES_AUTOHSCROLL`은 생성 후 변경 불가이므로 EDIT를 재생성하고 텍스트·선택을 이관
- `edit_proc` subclass로 키 입력 가로채기
- `EM_SETLIMITTEXT(0)`으로 기본 입력 한도(32,767자) 해제
- 내장 폰트 `WM_SETFONT` 적용
- `WM_ACTIVATE` 시 에디터에 자동 포커스 (Alt+Tab 복귀 후 즉시 타이핑 가능)
- `Home`/`End`(+`Shift`): EDIT 기본은 Wrap으로 꺾인 시각행 기준이라 `InputController::home_end`가 직접 처리한다. 실제 행 시작(앞의 마지막 `\n` 뒤)·끝(뒤의 첫 `\r`)으로 가고, Shift면 기준점(캐럿이 아닌 쪽 끝)부터 선택한다. 캐럿 쪽 끝은 `EM_GETSEL`로 알 수 없어 `GetCaretPos`와 가까운 끝으로 판단한다 (`EditBuffer::caret`). `Ctrl+Home`/`Ctrl+End`는 EDIT 기본 동작
- 붙여넣기: `edit_proc`가 `WM_PASTE`(Ctrl+V·우클릭 메뉴 모두)를 가로채 클립보드 `CF_UNICODETEXT`를 읽고 `InputController::paste`로 넣는다. 텍스트가 없고 탐색기에서 복사한 파일 목록(`CF_HDROP`)이 있으면 탐색기의 경로로 복사처럼 큰따옴표로 감싼 전체 경로를 한 줄에 하나씩 넣는다 (`file_paths_text`). EDIT는 CRLF만 줄바꿈으로 보여 주므로 `normalize_newlines`가 홀로 있는 LF·CR과 U+2028·U+2029를 CRLF로 바꾼다
- 되돌리기: EDIT 기본 되돌리기는 한 단계뿐이라 `InputController`가 기록을 직접 갖는다 (`input_controller/history.rs`). 편집 묶음이 시작될 때 직전의 글 전체와 선택 영역을 저장한다(최대 200묶음). 입력은 띄어쓰기·탭·줄바꿈까지, 지우기(Backspace·Delete)는 연속으로 지운 만큼이 한 묶음이고, 붙여넣기·잘라내기·`Ctrl+Backspace`는 한 번이 한 묶음이다. 커서 이동·클릭·선택 영역 위 편집은 묶음을 끊는다. `Ctrl+Z` 되돌리기, `Ctrl+Y`·`Ctrl+Shift+Z` 다시 실행, 우클릭 메뉴의 실행 취소(`WM_UNDO`·`EM_UNDO`)도 같은 기록을 쓴다. 되돌릴 때는 바뀐 가운데 부분만 `EM_REPLACESEL`로 바꿔 넣어 스크롤을 지킨다. 기록 지점과 이유는 [12-multi-step-undo.md](issues/12-multi-step-undo.md)
- 탭 너비: `EM_SETTABSTOPS`로 탭 간격을 현재 폰트의 공백 4개 너비로 맞춘다 (`apply_tab_width`, 폰트 적용마다 재호출). 탭은 고정 폭이 아니라 다음 탭 위치까지 띄운다

#### 탭(→)·개행(↵) 표시

- EDIT에는 공백 문자 표시 기능이 없어서, 표시가 켜져 있으면 `edit_proc`가 `WM_PAINT`를 가로챈다 (`paint_edit_with_marks`)
  - 메모리 DC를 배경색으로 칠하고 → 원래 EDIT 프로시저에 `WM_PRINTCLIENT`로 본문을 그리게 한 뒤 → 기호를 선(펜)으로 그리고 → 한 번에 `BitBlt`. `WM_ERASEBKGND`는 무시
  - 화면에 직접 덧그리지 않으므로 깜빡임이나 지난 기호 잔상이 없다
- EDIT는 입력·선택·스크롤 때 `WM_PAINT` 밖에서 글자를 바로 그리므로, 그런 메시지 뒤에는 `InvalidateRect(edit, None, false)`로 다시 그리기를 요청한다 (`main::redraws_text`). 여러 번 요청해도 `WM_PAINT` 한 번으로 합쳐진다
- 위치: `EM_POSFROMCHAR`. 탭은 탭 문자 위치부터 다음 글자 위치까지의 칸 안에 화살표, 개행은 `\r\n` 직전 위치(행 끝)에 `↵`. Wrap으로 꺾인 시각행 끝에는 그리지 않는다

#### 레이아웃·구분선

- 거터·에디터는 창 가장자리까지 여백 없이 채운다 (외곽 마진 없음)
- 구분선 2종 (팔레트 `separator` 1px):
  - 상단바↔에디터: 상단바 맨 아래, `paint_toolbar`에서 그림
  - 거터↔에디터: 거터 오른쪽 끝, `paint_gutter`에서 그림
- 에디터 첫 행 여백: `EM_SETRECT`로 포맷 영역에 상단 6px·왼쪽 4px 인셋 (DPI 비례).
  `WM_SIZE`·`WM_SETFONT`·컨트롤 테마 변경이 포맷 영역을 재계산하므로 리사이즈·폰트·테마 적용 후 재호출 필요

#### 행 번호 거터 (폭 44px @96DPI)

- 에디터 왼쪽에 자체 window class(`k2g_gutter`)의 자식 창을 배치하고 `WM_PAINT`에서 직접 그린다
- `EM_GETFIRSTVISIBLELINE` → `EM_LINEINDEX`로 시각행 시작 문자 인덱스를 얻고, 그 이전 개행 수로 **논리 행 번호** 계산
- Wrap으로 꺾인 연속 시각행에는 번호를 표시하지 않음 (논리 행 첫 시각행에만 표시)
- **현재 커서 행 강조**: `EM_GETSEL` 캐럿 위치의 논리 행 번호를 상단바와 같은 accent 색 굵은 글씨(에디터 폰트 `LOGFONTW`에서 `FW_BOLD`로 만든 폰트)로, 나머지는 `line_number` 색으로 표시
- **숫자 고정 폭**: 일반·굵은 폰트에서 `0`~`9` 중 가장 넓은 폭을 칸 폭으로 잡고 숫자를 한 글자씩 칸 가운데에 그려 자릿수 정렬을 맞춘다 (비례폭 폰트에서 `1`이 좁아 `11`이 치우치는 문제)
- **클릭 시 행 선택**: `WM_LBUTTONDOWN`에서 y를 시각행으로 바꿔 부모에 `WM_COMMAND(IDC_GUTTER_LINE)`을 보내고, 메인 창이 조합을 확정한 뒤 그 시각행이 속한 논리 행 전체(개행 제외, 캐럿이 그 행에 남아 강조도 유지)를 선택해 에디터로 포커스를 돌린다
- 행 높이는 에디터 폰트(`WM_GETFONT`)의 `GetTextMetricsW` 기준, `EM_GETRECT` 상단 오프셋으로 정렬 (에디터 상단 패딩과 자동 동기화)
- 갱신: `EN_CHANGE`/`EN_VSCROLL`, `WM_SIZE`, `edit_proc`의 키·마우스·스크롤 처리 후 `InvalidateRect`

#### 색상 테마 (`AppConfig.colors` / `colors_dark`)

| 설정 키 | 대상 | 라이트 기본 | 다크 기본 |
|---|---|---|---|
| `gutter_background` | 거터 배경 | `#F3F3F3` | `#202020` |
| `line_number` | 행 번호 텍스트 | `#8A8A8A` | `#7A7A7A` |
| `status_bar` | 상단바 배경 | `#F3F3F3` | `#202020` |
| `editor_background` | 에디터 배경 | `#FFFFFF` | `#1C1C1C` |

- 라이트 모드는 `colors`, 다크 모드는 `colors_dark`(기본 비어 있음)로 덮어쓴다. `"#RRGGBB"`, 없거나 파싱 실패 시 내장 팔레트
- 이전 버전 기본값(`#F0F0F0`, `#6E6E6E`)은 사용자가 바꾸지 않은 값으로 보고 새 기본값으로 이전한다
- 본문 글자·보조 글자·hover·배지 테두리 등은 팔레트 고정. 강조색은 `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Accent\AccentPalette`(라이트: Dark 1, 다크: Light 2)
- `editor_window::init_theme(cfg, dark, accent)`가 브러시를 (재)생성, `WM_CTLCOLOREDIT`·`paint_toolbar`·`paint_gutter`에서 사용, 종료 시 `editor_window::cleanup`

### 5.4 항상 위

- `WS_EX_TOPMOST` / `SetWindowPos(HWND_TOPMOST)` 토글
- 상단바 핀 토글·트레이 메뉴·`AppConfig.always_on_top` 동기화

#### 창 투명도 (`window_opacity.rs`)

- `AppConfig.transparency` (0~80%, 상한 `config_store::MAX_TRANSPARENCY`). 0이면 `WS_EX_LAYERED`를 떼고, 그 외에는 `SetLayeredWindowAttributes(LWA_ALPHA)`로 창 전체(글자 포함)에 같은 알파를 준다
- 슬라이더 팝업: 메인 창을 owner로 하는 `WS_POPUP`(항상 위면 `WS_EX_TOPMOST`도) + `msctls_trackbar32`(0~80, 페이지 10). 끄는 동안 `set_transparency(save=false)`로 미리보기, 닫힐 때 한 번 저장
  - 닫기: 바깥 클릭(`WA_INACTIVE` → `WM_CLOSE` 게시)·Enter는 확정, Esc는 연 시점 값으로 되돌림 (메시지 루프의 `window_opacity::pre_translate`)
  - 바깥 클릭이 투명도 버튼이면 닫힌 직후 300ms 동안 다시 열지 않는다 (같은 클릭으로 재오픈 방지)

#### 그림판 (`canvas_window.rs`, `drawing.rs`)

- 에디터·거터와 같은 자리에 놓인 자식 창 `k2g_canvas`를 `main::toggle_drawing_mode`가 번갈아 보여 준다. 모드는 저장하지 않으며 앱은 항상 에디터로 시작한다. F1·Alt+Z는 그림판에서 쓰지 않는다
- 그림은 벡터 선(`Stroke`)의 목록이다. 좌표는 i32 캔버스 좌표(1:1 px, 확대/축소 없음)라 창 크기와 무관하고, `View.offset`이 창 왼쪽 위의 캔버스 좌표다
- **종이만 투명하게**: `LWA_ALPHA`는 창 전체에 걸려 선까지 흐려진다. 그래서 선은 투명 배경 비트맵(`Surface`, 32bpp premultiplied DIB + GDI+)에 그려 두고
  - 투명도 0%: 캔버스 `WM_PAINT`가 흰 바탕에 합성한다
  - 1% 이상: 캔버스는 흰색만 칠하고, 메인 창이 소유한 `WS_POPUP` 오버레이에 `UpdateLayeredWindowIndirect`로 선을 올린다. `WS_EX_TRANSPARENT`라 마우스는 아래 캔버스가 받는다
- `canvas_window::sync()`가 오버레이의 위치·크기·표시 여부를 캔버스에 맞춘다. `WM_WINDOWPOSCHANGED`(이동·크기·숨김), 모드 전환, 투명도 변경, 레이아웃 변경 때 호출한다. 소유된 창은 owner를 `SW_HIDE`해도 숨지 않으므로 직접 숨긴다
- 테두리를 끌어 크기를 바꾸는 동안(`WM_SIZING`~`WM_EXITSIZEMOVE`) 원점이 움직이면 그만큼 `View`를 보정해 그림을 화면의 같은 자리에 둔다. 창 이동·스냅에서는 그림이 창을 따라간다
- 도구는 펜(`P`)·지우개(`E`)·손(`H`). 손 도구는 왼쪽 드래그를 캔버스 이동(`Drag::Pan`, Space+드래그와 같은 경로)으로 쓴다. 이동은 실행 취소 대상이 아니다
- 그리는 중에는 새 선분만 덧그리고, 펜을 떼면 `GdipDrawCurve`로 매끄럽게 다시 그린다. 지우개 드래그 한 번은 실행 취소 한 단계다
- 내보내기: 그린 영역 + 여백 16px을 흰 배경 24bpp로 그린다. 한 변 30,000px 또는 1억 픽셀을 넘으면 알리고 중단한다

#### 번역 렌즈 (`lens_window.rs`, `screen_ocr.rs`, `ja_ko.rs`, `en_ko.rs`)

- 흐름: 마우스가 0.3초 멈춤 → 마우스 위아래 64px 띠 캡처 → 명암 보정 → 3배 확대 → OCR → 마우스가 놓인 줄 → 언어 구별 → 낱말 풀이(한자가 든 일본어 낱말은 읽는 법도) → 원문 줄 바로 아래에 결과 창(아래 공간이 모자라면 위). 보통 멈춘 뒤 0.2초 안에 나온다
- UI 스레드는 50ms 타이머로 마우스만 본다. 나머지는 작업 스레드가 하고 `WM_LENS_RESULT`로 돌려준다. 요청 번호가 최신이 아니면 결과를 버린다. 렌즈를 끄면 채널이 닫혀 스레드도 끝난다
- **앱을 뺀 화면 캡처**: 캡처하는 동안에만 보이는 창들에 `WDA_EXCLUDEFROMCAPTURE`를 걸고 `DwmFlush` 후 `BitBlt`한다. 계속 걸어 두면 사용자의 스크린샷에서도 앱이 사라진다
- 명암 보정: 흑백으로 바꿔 양 끝 0.5%를 뺀 범위를 0~255로 벌린다. 옅은 글자의 인식률이 크게 오른다
- OCR은 `Windows.Media.Ocr`(일본어나 영어 언어 기능 필요), 후리가나는 `Windows.Globalization.JapanesePhoneticAnalyzer`. 후자는 STA에서만 동작하므로 작업 스레드를 STA로 초기화한다
- 줄 구분은 OCR 결과 대신 글자 위치로 다시 묶고, 줄 높이의 1.5배 넘게 벌어진 곳에서 끊는다
- 언어 구별(`en_ko::is_english`): 가나·한자가 없고 알파벳이 있으면 영어다. 아이콘을 한자 한 글자로 잘못 읽는 일이 있어 한 글자까지는 봐준다
- 영어 읽기: 영어 인식이 설치되어 있으면 그것으로 다시 읽는다. 없으면 일본어 인식으로 확대 배율을 바꿔 가며 같은 결과가 두 번 나올 때까지(최대 4번) 읽고, 끝내 다르면 아는 낱말이 가장 많은 것을 쓴다(`legibility`)
- 렌즈는 문장 대신 **낱말 풀이 목록**을 보여 준다(`ja_ko::glosses`, `en_ko::glosses` → `Gloss { word, meaning }`). 조사·する·지시어(일본어), 기능어·숫자·이름(영어)은 빼고, 내용어를 기본형과 사전 뜻으로 원문 순서대로 한 번씩 늘어놓는다. 결과 창은 원문 열(+읽는 법) | 뜻 열의 표다
- 일본어 풀이는 아래 문장 분석과 같은 루프(`analyze`)에서 찾은 낱말의 `Match::head`(기본형, 사전 뜻)를 모은다. 활용형은 `AUX`로 찾은 기본형, 한자음으로 읽은 낱말은 두음법칙을 쓴 꼴, 앞 낱말에 붙는 한 글자 한자(列 + 車)는 앞 풀이에 이어 붙인다. 가나에 붙지 않은 한자 덩어리가 사전 낱말로 다 나뉘지 않으면 한글을 잘못 읽은 것으로 보고 풀지 않는다(`garbled_run`). 일본어 줄 속 영문 덩어리는 `en_ko::glosses`로 푼다. 일본어 글자의 절반 이상을 짐작(한자음, 두 글자 이하 가타카나 소리, 모르는 글자)으로 읽은 줄은 한국어를 잘못 읽은 것으로 보고 일본어 풀이를 버린다(`Match::guessed`)
- 영어 풀이는 문장 분석을 쓰지 않는다. 토큰마다 여러 낱말 구절(`sign in`, 동사 원형으로도 찾음) → 낱말 그대로 → 명사 단수형 → 동사 원형 → 비교급 순으로 찾고, 손으로 고른 뜻(`en_extra.tsv`)이 있는 쪽을 앞세운다(`found` → find). 조각 첫머리의 `MOSTLY_VERBS`나 조동사·to·주어 뒤에서는 동사 뜻을 먼저 본다. 뜻 앞의 조사(`에 문의하다`)는 뗀다. 코드·주소처럼 보이거나 이름뿐이거나 아는 내용어가 없는 줄은 풀지 않는다(`worth_reading`). 모르는 낱말이 절반을 넘어도 아는 낱말은 푼다(문장 번역만 그런 줄을 버린다)
- 문장 번역(`translate`)은 지금 렌즈에서 쓰지 않고 시험(`tests/*_ko_cases.txt`)에서만 쓴다. 아래 두 항목은 그 문장 번역에 대한 설명이다
- 영어 문장 풀이: 어순이 달라 낱말을 차례로 옮길 수 없다. 낱말 위치마다 가능한 명사구·동사구·전치사구를 모두 만들어(끝 위치마다 비용이 가장 낮은 것 하나) 조각 전체가 맞는 문형을 고른다. 비용이 낱말 수 + 4를 넘으면 문장으로 보지 않고 구절별로 늘어놓는다. 주소·코드·제품 이름뿐인 줄은 띄우지 않는다
- 일본어 낱말 찾기는 가장 긴 낱말부터 한다. 보충 사전(`ja_extra.tsv`) → 낱말 사전(`ja_words.tsv`) → 한자음(`ja_hanja.tsv`, 두음법칙) → 가타카나 한글 표기 → 원문. 활용형은 어미 표(`AUX`)로 기본형을 찾고, 같은 어미에 맞는 한국어 꼴을 `korean.rs`가 만든다
- 풀이를 고칠 때는 `ja_extra.tsv`·`en_extra.tsv`에 낱말을 더하고 `tests/ja_gloss_cases.txt`·`tests/en_gloss_cases.txt`(낱말 풀이)나 `tests/ja_ko_cases.txt`·`tests/en_ko_cases.txt`(문장 번역)에 사례를 적는다. `*_words.tsv`와 `ja_hanja.tsv`는 `assets/dict/make_dict.py`가 만드는 파일이라 직접 고치지 않는다
- 결과 창은 메인 창이 소유하고 마우스를 통과시킨다. 줄을 벗어나거나 창이 움직이거나 숨으면 사라진다. 그림판으로 바꾸면 렌즈가 꺼진다

### 5.5 트레이

`NOTIFYICON_VERSION_4`로 등록한다 (키보드 Win+B 접근, `WM_CONTEXTMENU` 기준 좌표).

| 동작 | 결과 |
|---|---|
| 클릭 / Enter (`NIN_SELECT`·`NIN_KEYSELECT`) | 창이 앞에 있었으면 숨김, 아니면 표시·포커스. 직전 비활성 시각이 500ms 이내면 "앞에 있었다"로 판단하고, 더블클릭의 두 번째 클릭은 무시 |
| 더블클릭 | 창 표시 및 포커스 |
| 우클릭 / Shift+F10 | 컨텍스트 메뉴 |

```
Open key2gksrmf        Ctrl+Alt+Shift+G   ← 굵은 기본 항목, 창이 보이면 "Hide key2gksrmf"
──────────────────
✓ Always on Top
✓ Word Wrap            Alt+Z
  Theme              ▸ • Use Windows Setting / Light / Dark
──────────────────
✓ Global Hotkey (Ctrl+Alt+Shift+G)
  Volume Keys (Scroll Lock -, Pause +)
✓ Start with Windows
──────────────────
GitHub
Exit
```

- 단축키 텍스트는 탭 문자 뒤에 써서 오른쪽 정렬. Open 항목의 단축키는 전역 단축키가 켜져 있을 때만 표시
- `TrackPopupMenu` 뒤 `PostMessage(WM_NULL)` (메뉴가 닫히지 않는 문제 방지)
- 다크 메뉴: uxtheme ordinal 135 `SetPreferredAppMode`(시스템 따름은 AllowDark, 직접 고르면 ForceLight·ForceDark), 테마 변경 시 136 `FlushMenuThemes`. 비공개 API라 실패해도 무시
- 아이콘: 작업 표시줄 테마(`SystemUsesLightTheme`)에 따라 검은/흰 '나', `LoadIconMetric(LIM_SMALL)`로 DPI 크기
- 툴팁: `key2gksrmf 64bit {version}` (`app_info::window_title`, 입력 모드는 표시하지 않음)
- 탐색기 재시작(`TaskbarCreated`) 시 아이콘 재등록

### 5.6 전역 단축키 (Ctrl+Alt+Shift+G)

- `RegisterHotKey(hwnd, HOTKEY_ID_OPEN, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, 'G')`
- `WM_HOTKEY` 수신 시 창 표시(`SW_RESTORE`) + 에디터 포커스 → 즉시 타이핑 가능
- 트레이 메뉴 `Global Hotkey (Ctrl+Alt+Shift+G)` 체크로 on/off, 기본 **off**
- 등록 실패(다른 앱 선점) 시: 토글에서는 메시지박스 안내, 시작 시에는 조용히 설정 원복
- `AppConfig.global_hotkey_open`에 영속화

### 5.7 볼륨 키 (Scroll Lock / Pause)

- 트레이 메뉴 `Volume Keys` 체크로 on/off, 기본 **off**. `AppConfig.volume_keys`에 영속화
- Scroll Lock은 볼륨을 줄이고 Pause는 키운다. 창이 트레이에 숨어 있어도 동작하고, 누르고 있으면 계속 바뀐다
- `RegisterHotKey` 대신 저수준 키보드 훅(`WH_KEYBOARD_LL`)을 쓴다. `RegisterHotKey`는 키를 가로채도 Scroll Lock 켜짐 상태가 바뀌어 Excel 방향키 동작 등에 영향을 준다. 훅은 켜져 있는 동안에만 설치한다
- 훅은 키 누름을 막고 `WM_VOLUME_STEP`만 보낸 뒤 바로 돌아온다. 메인 창이 `WM_APPCOMMAND`(`APPCOMMAND_VOLUME_DOWN`·`UP`)를 `DefWindowProc`에 넘겨 셸이 볼륨 키와 똑같이 처리한다
- Shift·Ctrl·Alt·Win과 함께 누르면 건드리지 않는다 (`Win+Pause` 등)
- 한계: 관리자 권한으로 실행된 창이 앞에 있으면 Windows가 훅에 키를 전달하지 않아 동작하지 않는다
- 훅 설치 실패 시: 토글에서는 메시지박스 안내, 시작 시에는 조용히 설정 원복

---

## 6. 실시간 변환 엔진 설계

### 6.1 API

| API | 용도 |
|---|---|
| `HangulComposer::feed_key(key) -> ComposerStep` | 물리키 1타 입력, committed/composing 분리 반환 |
| `HangulComposer::pop_key() -> String` | 마지막 키 1타 되돌림 |
| `convert_eng_to_kor(&str) -> String` | 문자열 일괄 변환 (테스트·레거시) |

### 6.2 조합 테이블

- `ENG_KEY`, `KOR_KEY`, `CHO_DATA`, `JUNG_DATA`, `JONG_DATA`
- 완성형: `0xAC00 + cho * 21 * 28 + jung * 28 + jong`

### 6.3 입력 처리 흐름 (`edit_proc` → `InputController::handle_key`)

```mermaid
flowchart TD
    keyDown[WM_KEYDOWN] --> f1Check{F1?}
    f1Check -->|Yes| toggleMode[Handled in message loop]
    f1Check -->|No| altCheck{Alt?}
    altCheck -->|Alt+Z| wrap[ToggleWordWrap]
    altCheck -->|Other Alt| defaultEdit
    altCheck -->|No| ctrlCheck{Ctrl?}
    ctrlCheck -->|Ctrl+A| selectAll[SelectAll]
    ctrlCheck -->|Ctrl+Backspace| deleteWord[CommitThenDeleteWord]
    ctrlCheck -->|Ctrl+Z / Ctrl+Y| undoRedo[CommitThenUndoRedo]
    ctrlCheck -->|Other Ctrl| defaultEdit[Default EDIT]
    ctrlCheck -->|No| modeCheck{Han mode?}
    modeCheck -->|Yes| mapKey[map_physical_key_to_eng]
    mapKey --> composer[HangulComposer.feed_key]
    composer --> render[Commit + render composing tail]
    modeCheck -->|Eng| defaultEdit
    modeCheck -->|Backspace in compose| popKey[pop_key + render]
```

### 6.4 엔진 모듈 경계

- `hangul_engine`는 Win32, 트레이, 파일 I/O를 모르는 순수 로직 모듈
- `input_controller`도 Win32 메시지를 모른다 (`TextBuffer`·`KeyEvent`만 사용)
- 테스트: `cargo test` (10장 참고)

---

## 7. 설정 및 저장 설계

### 7.1 AppConfig 스키마

```json
{
  "theme": "system",
  "always_on_top": false,
  "start_with_windows": false,
  "word_wrap": true,
  "pen_color": "#000000",
  "pen_width": 4,
  "global_hotkey_open": false,
  "volume_keys": false,
  "transparency": 0,
  "colors": {
    "gutter_background": "#F3F3F3",
    "line_number": "#8A8A8A",
    "status_bar": "#F3F3F3",
    "editor_background": "#FFFFFF"
  },
  "colors_dark": {},
  "window": {
    "x": 100,
    "y": 100,
    "width": 500,
    "height": 500
  }
}
```

- `x`, `y`는 optional. 없거나 유효 모니터 밖이면 `CW_USEDEFAULT`
- `theme`: `system`(기본)·`light`·`dark`. 모르는 값은 `system`
- `pen_color`(`#RRGGBB`)·`pen_width`(96 DPI 기준 px, 1~40): 그림판 펜. 색을 읽지 못하면 검은색
- `word_wrap` 기본값: `true` (기존 config에 없으면 자동 줄바꿈)
- `global_hotkey_open` 기본값: `false` (전역 단축키 미등록)
- `volume_keys` 기본값: `false` (키보드 훅 미설치)
- `colors`·`colors_dark`의 각 키는 optional `"#RRGGBB"`. 없거나 형식이 잘못되면 내장 팔레트로 폴백 (5.3 색상 테마 참고)

### 7.2 저장 규칙

- 경로: 실행 파일과 같은 디렉터리의 `config.json`
- 저장 시점: 항상 위/시작 시 기동/Wrap/전역 단축키/볼륨 키/탭·개행 표시 토글, 테마 선택, 투명도 슬라이더를 닫을 때, 펜 색·굵기 변경, 위치·크기는 창 숨김·이동·크기 조절 종료(`WM_EXITSIZEMOVE`)·Windows 세션 종료(`WM_ENDSESSION`)·destroy 시
- 창 위치는 `GetWindowRect` 화면 좌표로 저장한다 (시작 시 `CreateWindowExW`에 그대로 넘김). `rcNormalPosition`은 작업 영역 좌표라 최소화 중일 때만 쓴다
- 쓰기: `config.json.tmp`에 쓰고 `sync_all`로 디스크까지 내린 뒤 `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`로 바꿔 넣는다. 종료가 깨끗이 끝나지 않아(Kernel-Power 41) 디스크 캐시가 버려져도 마지막으로 저장한 위치가 남는다
- 파싱 실패: `.json.bak` 백업 후 기본값

---

## 8. 시작 프로그램 레지스트리

- 키: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`
- 값 이름: `key2gksrmf` (legacy `gksrmf` 값은 시작 시 정리)
- 값: 따옴표로 감싼 현재 exe 경로
- 앱 시작 시 `AppConfig`와 레지스트리 정합성 동기화. 켜져 있으면 매번 현재 경로로 다시 써서 exe를 옮겨도 따라간다
- 디버그 빌드는 레지스트리를 건드리지 않는다 (개발 중 실제 등록이 지워지는 것 방지)
- 토글 실패 시 설정 롤백 + 메시지박스

---

## 9. 오류 처리 및 복원

| 상황 | 처리 |
|---|---|
| 설정 파일 없음 | 기본값으로 기동 |
| JSON 파싱 실패 | 백업 후 기본값 |
| 레지스트리 실패 | 알림, 체크 상태 원복 |
| 폰트 등록 실패 | 기본 폰트 fallback, 앱 계속 실행 |

---

## 10. 테스트 및 검증

### 10.1 자동 테스트 (`cargo test`)

- `hangul_engine`: 조합, 겹받침/복모음, pop_key
- `input_controller`: 물리키 매핑, Ctrl+Backspace 경계
- **에디터 시나리오** `tests/editor_cases.txt`: 시작 상태·키 입력·기대 결과를 적은 케이스를 **메모리 버퍼**와 **실제 Win32 EDIT**(숨김 창, 운영과 같은 `create_edit_control`) 양쪽에서 실행. 조합·Backspace·F1·캐럿 이동·클릭·붙여넣기·선택 덮어쓰기·Ctrl+BS·Alt 키 포함
- 긴 문서(4만 자)에서 계속 입력되는지 (실제 EDIT)
- `config_store`: 색상 파싱, 기본값, 이전 기본값 마이그레이션, 테마 값
- `editor_window`: 최소 폭에서 상단바 버튼이 겹치지 않고 창을 끌 자리가 남는지
- `main`: 파일 목록(`CF_HDROP`) → 경로 글
- **일본어·영어 풀이** `tests/ja_ko_cases.txt`, `tests/en_ko_cases.txt`: 원문과 기대하는 한국어 문장. `tests/ja_gloss_cases.txt`, `tests/en_gloss_cases.txt`: 렌즈가 보여 주는 낱말 풀이. 다른 영어 글을 넣어 보려면 `EN_KO_FILE=글.txt cargo test try_file -- --ignored --nocapture`
- `korean`: 불규칙 활용, 조사 선택. `screen_ocr`: 줄 고르기, 명암 보정. 실제 화면·OCR을 쓰는 `live_ocr`은 `cargo test live_ocr -- --ignored`로 따로 실행한다
- 입력 코드를 고친 뒤에는 `/editor-test` 스킬(`.claude/skills/editor-test/SKILL.md`)로 실행·보고

### 10.2 빌드

```bash
cargo test
cargo build --release
```

### 10.3 수동 점검 (미확인 항목)

- 실제 125%/150% 배율 모니터에서 레이아웃·선명도, 모니터 간 이동
- SmartScreen, 타 PC 배포

---

## 11. 소스 맵

| 관심사 | 파일 |
|---|---|
| 앱 시작점·메시지 처리·테마/DPI 적용·단일 인스턴스 | `src/main.rs` |
| 키 입력 → 조합·편집 | `src/input_controller.rs` |
| 에디터 시나리오 테스트 | `src/input_controller/tests.rs`, `tests/editor_cases.txt` |
| 라이트/다크·강조색 감지 | `src/system_theme.rs` |
| 앱 이름·창 클래스·타이틀·단축키 문자열 | `src/app_info.rs` |
| 트레이 | `src/tray_manager.rs` |
| 볼륨 키 | `src/volume_keys.rs` |
| 상단바·거터·EDIT·팔레트·DPI | `src/editor_window.rs` |
| 창 투명도 | `src/window_opacity.rs` |
| 그림판 | `src/drawing.rs`, `src/canvas_window.rs`, `src/canvas_export.rs`, `src/pen_popup.rs` |
| 번역 렌즈 | `src/lens_window.rs`, `src/screen_ocr.rs`, `src/ja_ko.rs`, `src/en_ko.rs`, `src/korean.rs` |
| 한글 엔진 | `src/hangul_engine.rs` |
| 설정 | `src/config_store.rs` |
| 시작 프로그램 | `src/startup_registry.rs` |
| 내장 폰트 | `src/font_manager.rs` |
| 폰트 에셋 | `assets/fonts/Pretendard-Regular.ttf`, `OFL.txt` |
| 일본어·영어 사전 | `assets/dict/*.tsv`, `make_dict.py`, `LICENSE.md` |
| 아이콘·매니페스트 | `assets/icons/`, `assets/app.manifest` (빌드 시 embed-resource) |

---

## 12. 관련 문서

- [서비스사양](../.cursor/rules/project-standards.mdc) — 목적, 범위, 기능 요약, 모듈 개요
- [개발·빌드·릴리스 가이드](dev-guide.md)
- [개발 이슈 정리](issues/issues.md) — 고민·해결·보류·미확인
- [README](../README.md) — 사용자용 소개 (일본어)

문서는 구현 변경 시 서비스사양·본 문서(상세설계)·코드를 함께 갱신한다.
