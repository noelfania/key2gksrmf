# 12. 여러 단계 되돌리기 (Ctrl+Z / Ctrl+Y)

상태: **해결**

## 문제

에디터의 `Ctrl+Z`는 Win32 `EDIT` 기본 되돌리기에 맡겨져 있었다. `EDIT`는 한 단계만 기억해서 `Ctrl+Z`를 다시 누르면 더 과거로 가지 않고 방금 한 되돌리기를 취소했다. 한글은 조합 글자를 `EM_REPLACESEL`로 계속 바꿔 넣으므로, 조합 중 `Ctrl+Z`는 마지막 자모 변경만 되돌렸다 ([08-open-checks.md](08-open-checks.md)).

## 해결

`InputController`가 기록을 직접 갖는다 (`src/input_controller/history.rs`).

- 편집 묶음이 시작될 때 그 직전의 글 전체와 선택 영역을 저장한다. 최대 200묶음.
- 묶음 나누기
  - 입력: 띄어쓰기·탭·줄바꿈까지 한 묶음 (`한글 안녕` → `Ctrl+Z` → `한글 `). 한글 조합과 조합 중 Backspace도 입력 묶음이다.
  - 지우기: Backspace·Delete 연속은 한 묶음. 입력↔지우기가 바뀌면 새 묶음.
  - 붙여넣기·잘라내기·`Ctrl+Backspace`는 한 번이 한 묶음.
  - 커서 이동(방향키·Home/End·PgUp/PgDn), 클릭, 선택 영역 위 편집은 묶음을 끊는다.
- `Ctrl+Z` 되돌리기, `Ctrl+Y`·`Ctrl+Shift+Z` 다시 실행. 조합 중이면 확정한 뒤 되돌린다. 우클릭 메뉴의 실행 취소(`WM_UNDO`·`EM_UNDO`)도 같은 기록을 쓴다.
- 되돌릴 때는 앞뒤 공통 부분을 빼고 바뀐 가운데만 바꿔 넣는다. 글 전체를 다시 넣으면 스크롤이 맨 위로 튄다. 서로게이트 쌍이나 CRLF 한가운데서는 자르지 않는다.
- 기록이 `InputController`에 있으므로 Wrap 토글로 `EDIT`를 다시 만들어도 남는다.

## 기록 지점

글을 바꾸는 길마다 바꾸기 직전에 기록한다.

| 경로 | 기록 위치 |
|---|---|
| 한글 조합 키, 조합 중 Backspace | `handle_key` |
| 영문·숫자·기호·띄어쓰기·Enter·Tab·Backspace (EDIT 기본 처리) | `edit_proc`의 `WM_CHAR` → `before_char` |
| Delete | `handle_key` |
| 붙여넣기 | `paste` |
| `Ctrl+Backspace` | `ctrl_backspace` |
| 잘라내기(Ctrl+X·Shift+Del·메뉴), 메뉴의 삭제 | `edit_proc`의 `WM_CUT`·`WM_CLEAR` → `before_edit_command` |

## 시험

`tests/editor_cases.txt`의 "되돌리기" 절. 메모리 버퍼와 실제 `EDIT` 양쪽에서 돈다. 고치기 전 실제 `EDIT`에서는 `안[녀]`, `가x[y]`처럼 한 단계만 되돌리는 동작이 그대로 재현됐다. 서로게이트·CRLF 경계와 최대 묶음 수는 `history.rs`의 단위 시험.

메모리 버퍼에는 잘라내기 기본 동작이 없어 `Ctrl+X` 되돌리기는 시나리오에 넣지 않았다.
