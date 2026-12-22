# Changelog

key2gksrmf의 버전별 변경 내역입니다. 형식은 [Keep a Changelog](https://keepachangelog.com/ko/1.1.0/)를 따르고, 0.2.0부터 [Semantic Versioning](https://semver.org/lang/ko/)을 씁니다.

릴리스 방법: `[Unreleased]` 내용을 새 버전 제목 아래로 옮기고 `Cargo.toml`의 `version`을 같은 값으로 올려 `main`에 머지하면, GitHub Actions가 `vX.Y.Z` 태그를 만들고 빌드해 Releases에 올립니다. 릴리스 본문은 이 파일의 해당 버전 섹션입니다. ([개발 가이드](doc/dev-guide.md#릴리스-만들기))

## [Unreleased]

### Added

- 에디터 여러 단계 되돌리기: `Ctrl+Z`를 거듭 누르면 계속 과거로 간다 (이전에는 한 단계뿐이라 다시 누르면 되돌리기가 취소됐다). `Ctrl+Y`·`Ctrl+Shift+Z`로 다시 실행. 띄어쓰기·줄바꿈까지 낱말 하나씩, 지우기는 연속으로 지운 만큼 되돌리고, 조합 중이면 조합 중인 글자까지 되돌린다.
- 번역 렌즈: 상단바 번역 버튼이나 `F2`로 켜고, 투명한 창을 일본어나 영어 위에 댄 뒤 읽고 싶은 줄에 마우스를 멈추면 그 줄 바로 아래에 낱말 풀이가 나온다. 원문 줄은 가리지 않아 둘을 맞대어 볼 수 있다. 조사·기능어를 뺀 명사·동사·형용사를 기본형과 뜻으로 한 줄씩 늘어놓는다 (`チャンネルを登録しようと思う` → `チャンネル 채널`, `登録(とうろく) 등록`, `思う(おもう) 생각하다`). 언어는 줄마다 알아서 구별하고, 한자가 든 일본어 낱말에는 읽는 법도 붙인다.
  - 내장 사전으로 PC 안에서 처리한다. 인터넷을 쓰지 않고 화면 내용을 밖으로 보내지 않는다.
  - 문장을 지어내지 않고 낱말 뜻만 보여 주므로 긴 문장도 어색하게 옮겨지지 않는다. 다만 뜻이 여러 개인 낱말은 사전의 첫 뜻만 나온다. 활용형은 기본형으로 바꿔 보여 준다 (`書かれた` → `書く`, `expired` → `expire`).
  - Windows의 일본어나 영어 글자 인식(광학 문자 인식)이 설치되어 있어야 한다. 없으면 켤 때 설치 방법을 안내한다. 일본어 인식만 있으면 작은 영어 글자를 잘못 읽을 때가 있다.

### Fixed

- 전원 버튼으로 PC를 끈 뒤 다시 켜면 창이 옮겨 둔 자리가 아니라 예전 자리에 뜨던 문제. Windows 종료가 깨끗이 끝나지 않으면 디스크에 아직 기록되지 않은 설정이 버려졌다. 이제 설정을 저장할 때마다 디스크까지 바로 기록한다.

## [0.5.0] - 2026-12-17

### Added

- 그림판 모드: 상단바 붓 버튼으로 텍스트 에디터와 흰 캔버스를 오간다. 글과 그림은 서로 남아 있다 (그림은 앱을 종료하면 사라진다).
  - 트레이싱: 투명도를 올리면 종이만 비치고 그린 선은 진하게 남는다. 뒤의 그림을 따라 그린 뒤 투명도를 0%로 되돌리면 된다.
  - 캔버스는 무한하다. 손 도구(`H`)로 끌거나 휠, Shift+휠, Space+드래그, 휠 버튼 드래그로 이동한다. 창을 옮기면 그림이 따라오고, 테두리를 끌어 크기를 바꾸면 그림은 화면의 같은 자리에 남는다.
  - 펜(`P`, 색 6가지·굵기 4단계), 지우개(`E`, 닿은 선을 통째로 삭제), 전체 지우기(`Del`), 실행 취소·다시 실행(`Ctrl+Z`·`Ctrl+Y`).
  - 그린 영역 전체를 흰 배경 이미지로 복사(`Ctrl+C`)하거나 PNG로 저장(`Ctrl+S`)한다.
  - 펜 색·굵기는 설정(`pen_color`, `pen_width`)에 저장된다.

### Changed

- 제목 표시줄의 `key2gksrmf 64bit {버전}` 글자를 없애고 아이콘만 남겼다. 이름과 버전은 트레이 아이콘에 마우스를 올리면 나온다.

### Fixed

- Windows 라이트/다크 테마나 강조색이 바뀌면 에디터 위쪽·왼쪽 여백이 사라져 첫 줄이 상단바에 붙던 문제.

## [0.4.0] - 2026-12-17

### Added

- 상단바에 탭 표시(`→`)·개행 표시(`↵`) 토글 버튼을 추가했다. 켜면 탭 칸에 `→`, 행 끝(Wrap으로 꺾인 자리는 제외)에 `↵`가 흐린 색으로 보인다. 둘은 따로 켜고 끄며 설정(`show_tabs`, `show_newlines`)에 저장된다.

### Changed

- 앱을 열면 에디터가 빈 줄 10개로 시작해 왼쪽 거터에 1~10번이 바로 보인다. 캐럿은 1행 맨 앞에 있다.
- `Ctrl+Backspace`를 메모장·VS Code와 같게 바꿨다. 조합 중이면 키 하나를 되돌리는 대신 조합을 확정하고 그 단어를 지운다. 연속된 구두점(`!!!`)은 한꺼번에 지운다.
- 탭 너비를 공백 4개와 같게 맞췄다. 이전에는 EDIT 기본값(평균 글자 8개 너비)이라 공백 4개보다 훨씬 넓었다. 폰트가 바뀔 때(Wrap 토글, DPI 변경)도 다시 맞춘다.
- `Home`·`End`·`Shift+Home`·`Shift+End`가 Wrap으로 꺾인 자리가 아니라 실제 행(개행 기준) 시작·끝까지 간다. `Ctrl+Home`·`Ctrl+End`는 그대로 문서 처음·끝이다.

### Fixed

- PC를 끄거나 재시작한 뒤 창이 마지막 위치가 아닌 곳에서 열리던 문제. 창을 옮기거나 크기를 바꿀 때마다, 그리고 Windows가 종료될 때 위치를 저장한다. 위치는 화면 좌표로 저장한다(이전에는 작업 영역 기준 좌표라 작업 표시줄 위치에 따라 어긋날 수 있었다).
- 웹 문서처럼 개행이 LF(또는 CR)뿐인 글을 붙여넣으면 줄바꿈이 사라지고 한 줄로 이어 붙던 문제. 붙여넣을 때 개행을 CRLF로 바꾼다.

- 줄 맨 앞이나 빈 줄에서 `Ctrl+Backspace`를 누르면 줄바꿈을 모두 건너뛰고 윗줄 단어까지 지우던 문제. 이제 줄바꿈 하나만 지우고, 줄 앞 공백에서는 공백만 지운다.

## [0.3.1] - 2026-12-02

### Changed

- 웹 데모에서 상단 설명과 SEO 문구를 제거하고 GitHub·Windows 앱 링크를 footer로 이동했다.

### Fixed

- Visual C++ 재배포 패키지가 없는 PC에서 `VCRUNTIME140.dll이 없어 실행할 수 없다`는 오류로 시작되지 않던 문제. MSVC C 런타임을 정적 링크(`.cargo/config.toml`의 `+crt-static`)해 exe 하나로 실행된다.

## [0.3.0] - 2026-10-31

### Added

- 창 투명도: 상단바 항상 위(핀) 옆 버튼을 누르면 슬라이더가 열리고 투명도를 0~80%로 조절한다. Esc는 취소, Enter·바깥 클릭은 확정. `config.json`의 `transparency`에 저장.
- 행 번호를 클릭하면 그 행 전체가 선택된다 (Wrap으로 꺾인 행은 논리 행 전체).

### Changed

- 행 번호 숫자를 같은 폭 칸에 그려 자릿수 정렬이 맞는다 (예: `11`이 오른쪽으로 치우치던 문제).
- 현재 행 번호 강조를 본문색에서 상단바와 같은 파랑(시스템 accent) 굵은 글씨로 바꿨다.
- 트레이 메뉴 `key2gksrmf {버전} on GitHub` → `GitHub`.
- 트레이 툴팁에서 입력 모드 표시를 빼고 `key2gksrmf`만 표시한다.

## [0.2.1] - 2026-10-16

### Added

- exe 파일 버전 정보(VERSIONINFO). 탐색기 속성의 "자세히"와 작업 관리자에 버전·이름이 표시된다. `Cargo.toml` 버전에서 빌드 시 생성.

### Fixed

- 웹 페이지 구조화 데이터(`softwareVersion`)가 0.1.1226으로 고정돼 있던 문제. 빌드 시 `Cargo.toml` 버전을 넣는다.

## [0.2.0] - 2026-10-16

### Added

- Windows 라이트/다크 모드 추종. 제목 표시줄, 상단바, 에디터, 거터, 스크롤바, 툴팁, 트레이 메뉴가 모두 다크로 바뀌고 실행 중 전환도 바로 반영된다.
- Windows 강조색을 상단바 선택 표시에 사용.
- 상단바 단축키 표시 (`F1`, `Alt+Z`). 창이 좁으면 자동으로 숨긴다.
- 모니터별 고배율 DPI(PerMonitorV2) 대응. 125~150%에서도 흐리지 않다.
- 트레이: 한 번 클릭으로 창 열기/숨기기, 키보드(Win+B) 접근, 메뉴에 Word Wrap·버전(GitHub) 항목, 툴팁에 현재 입력 모드 표시.
- `config.json`의 `colors_dark` (다크 모드 색상 덮어쓰기).
- 에디터 입력 시나리오 테스트 (`tests/editor_cases.txt`, 메모리 버퍼 + 실제 Win32 EDIT)와 Claude 스킬 `/editor-test`.

### Changed

- 앱 아이콘을 '나' 글자로 교체. 밝은 배경에는 검은 글자, 어두운 배경에는 흰 글자를 쓴다 (트레이·창·Alt+Tab).
- 상단바를 다시 디자인: `한|A` 세그먼트 토글, Wrap·항상 위 아이콘 토글.
- 트레이 메뉴 정리: 굵은 Open/Hide 기본 항목, 단축키 오른쪽 정렬, `Shortcuts` 서브메뉴를 `Global Hotkey` 항목으로 대체.
- 라이트 모드 기본 색상을 Windows 11 톤으로 변경. 이전 기본값을 쓰던 설정은 자동으로 옮긴다.
- 시작 프로그램 레지스트리 값을 따옴표로 감싼 현재 exe 경로로 저장하고, 시작할 때마다 갱신한다.

### Fixed

- 이모지 뒤에서 `Ctrl+Backspace`가 엉뚱한 범위를 지우던 문제.
- 한 모드에서 `Alt+문자`가 자모로 입력되던 문제.
- 32,767자를 넘으면 더 입력되지 않던 문제.
- 빠르게 입력할 때 Shift 상태를 잘못 읽을 수 있던 문제.
- 탐색기가 다시 시작되면 트레이 아이콘이 사라지던 문제.
- Wrap·Always on Top 글자가 비트맵 시스템 폰트로 그려지던 문제.

## [0.1.1226] - 2026-07-18

### Changed

- 웹 데모 SEO(메타·OG·sitemap) 정리.
- 상태바·트레이 UX 정리, 새 스타일 아이콘.

## [0.1.1224] - 2026-07-12

### Added

- 행 번호 거터, Wrap 토글(Alt+Z), 전역 단축키 Ctrl+Alt+Shift+G.
- `config.json`의 `colors` 테마 색상 설정.

### Changed

- 에디터 레이아웃·UX 개선.

## [0.1.1124] - 2026-06-29

### Added

- 웹 데모(GitHub Pages)와 README 미리보기.

### Changed

- 프로젝트 구조 정리.

## [0.1.112] - 2026-06-25

### Added

- 단일 인스턴스 실행 (두 번째 실행 시 기존 창 복원).

### Changed

- 릴리스 배포 방식을 zip으로 변경.

## [0.1.1] - 2026-06-24

### Changed

- 내장 폰트 변경.

## [0.1.0] - 2026-06-24

### Added

- 첫 릴리스. 트레이 상주 에디터에서 물리키를 두벌식 한글로 조합.

[Unreleased]: https://github.com/noelfania/key2gksrmf/compare/v0.5.0...HEAD
[0.5.0]: https://github.com/noelfania/key2gksrmf/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/noelfania/key2gksrmf/compare/v0.3.1...v0.4.0
[0.3.1]: https://github.com/noelfania/key2gksrmf/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/noelfania/key2gksrmf/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/noelfania/key2gksrmf/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/noelfania/key2gksrmf/compare/v0.1.1226...v0.2.0
[0.1.1226]: https://github.com/noelfania/key2gksrmf/compare/v0.1.1224...v0.1.1226
[0.1.1224]: https://github.com/noelfania/key2gksrmf/compare/v0.1.1124...v0.1.1224
[0.1.1124]: https://github.com/noelfania/key2gksrmf/compare/v0.1.112...v0.1.1124
[0.1.112]: https://github.com/noelfania/key2gksrmf/compare/v0.1.1...v0.1.112
[0.1.1]: https://github.com/noelfania/key2gksrmf/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/noelfania/key2gksrmf/releases/tag/v0.1.0
