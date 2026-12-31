// JSON 설정 파일 읽기/쓰기 모듈
// 실행 파일과 같은 디렉터리의 config.json을 사용한다

use serde::{Deserialize, Serialize};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowSize {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    #[serde(default = "default_window_width")]
    pub width: i32,
    #[serde(default = "default_window_height")]
    pub height: i32,
}

fn default_window_width() -> i32 {
    500
}

fn default_window_height() -> i32 {
    500
}

impl Default for WindowSize {
    fn default() -> Self {
        WindowSize {
            x: None,
            y: None,
            width: default_window_width(),
            height: default_window_height(),
        }
    }
}

fn default_word_wrap() -> bool {
    true
}

fn default_pen_color() -> String {
    "#000000".to_string()
}

fn default_pen_width() -> u8 {
    4
}

pub const DEFAULT_GUTTER_BACKGROUND: &str = "#F3F3F3";
pub const DEFAULT_LINE_NUMBER: &str = "#8A8A8A";
pub const DEFAULT_STATUS_BAR: &str = "#F3F3F3";
pub const DEFAULT_EDITOR_BACKGROUND: &str = "#FFFFFF";

// 이전 버전 기본값. 사용자가 바꾸지 않은 값으로 보고 새 기본값으로 옮긴다.
const LEGACY_GUTTER_BACKGROUND: &str = "#F0F0F0";
const LEGACY_LINE_NUMBER: &str = "#6E6E6E";
const LEGACY_STATUS_BAR: &str = "#F0F0F0";

/// 라이트 모드 UI 색상 ("#RRGGBB"). 없거나 파싱 실패 시 내장 팔레트를 사용한다.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColorConfig {
    #[serde(default = "default_gutter_background")]
    pub gutter_background: Option<String>,
    #[serde(default = "default_line_number")]
    pub line_number: Option<String>,
    #[serde(default = "default_status_bar")]
    pub status_bar: Option<String>,
    #[serde(default = "default_editor_background")]
    pub editor_background: Option<String>,
}

fn default_gutter_background() -> Option<String> {
    Some(DEFAULT_GUTTER_BACKGROUND.to_string())
}

fn default_line_number() -> Option<String> {
    Some(DEFAULT_LINE_NUMBER.to_string())
}

fn default_status_bar() -> Option<String> {
    Some(DEFAULT_STATUS_BAR.to_string())
}

fn default_editor_background() -> Option<String> {
    Some(DEFAULT_EDITOR_BACKGROUND.to_string())
}

impl Default for ColorConfig {
    fn default() -> Self {
        ColorConfig {
            gutter_background: default_gutter_background(),
            line_number: default_line_number(),
            status_bar: default_status_bar(),
            editor_background: default_editor_background(),
        }
    }
}

/// 다크 모드 UI 색상 덮어쓰기 ("#RRGGBB"). 기본은 모두 비어 있고 내장 다크 팔레트를 쓴다.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DarkColorConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gutter_background: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_number: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_bar: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor_background: Option<String>,
}

impl ColorConfig {
    /// 이전 버전 기본값을 새 기본값으로 바꾼다. 바뀐 게 있으면 true.
    pub fn migrate_legacy_defaults(&mut self) -> bool {
        let mut changed = false;
        let mut swap = |field: &mut Option<String>, legacy: &str, current: &str| {
            if field.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(legacy)) {
                *field = Some(current.to_string());
                changed = true;
            }
        };
        swap(&mut self.gutter_background, LEGACY_GUTTER_BACKGROUND, DEFAULT_GUTTER_BACKGROUND);
        swap(&mut self.line_number, LEGACY_LINE_NUMBER, DEFAULT_LINE_NUMBER);
        swap(&mut self.status_bar, LEGACY_STATUS_BAR, DEFAULT_STATUS_BAR);
        changed
    }

    /// 누락된 색상 키에 기본 HEX를 채운다 (기존 `"colors": {}` 호환).
    pub fn fill_defaults(&mut self) {
        if self.gutter_background.is_none() {
            self.gutter_background = default_gutter_background();
        }
        if self.line_number.is_none() {
            self.line_number = default_line_number();
        }
        if self.status_bar.is_none() {
            self.status_bar = default_status_bar();
        }
        if self.editor_background.is_none() {
            self.editor_background = default_editor_background();
        }
    }
}

/// "#RRGGBB" 형식을 COLORREF 값(0x00BBGGRR)으로 파싱한다. 실패 시 None.
pub fn parse_hex_color(s: &str) -> Option<u32> {
    let hex = s.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let r = u32::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u32::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u32::from_str_radix(&hex[4..6], 16).ok()?;
    Some((b << 16) | (g << 8) | r)
}

/// 창 투명도 상한(%). 불투명도 20%까지만 내려간다.
pub const MAX_TRANSPARENCY: u8 = 80;

/// COLORREF 값(0x00BBGGRR)을 "#RRGGBB"로 바꾼다. `parse_hex_color`의 반대.
pub fn format_hex_color(color: u32) -> String {
    format!("#{:02X}{:02X}{:02X}", color & 0xFF, (color >> 8) & 0xFF, (color >> 16) & 0xFF)
}

/// 펜 굵기 상한 (96 DPI 기준 px)
const MAX_PEN_WIDTH: u8 = 40;

/// 앱 창의 라이트/다크 선택
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
    /// Windows 앱 모드를 따른다. 모르는 값도 이것으로 읽는다
    #[default]
    #[serde(other)]
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub always_on_top: bool,
    #[serde(default)]
    pub start_with_windows: bool,
    #[serde(default = "default_word_wrap")]
    pub word_wrap: bool,
    #[serde(default)]
    pub global_hotkey_open: bool,
    /// Scroll Lock·Pause 키로 Windows 볼륨을 조절
    #[serde(default)]
    pub volume_keys: bool,
    /// 창 투명도(%). 0 = 불투명, 최대 `MAX_TRANSPARENCY`.
    #[serde(default)]
    pub transparency: u8,
    /// 탭을 `→`로 표시
    #[serde(default)]
    pub show_tabs: bool,
    /// 개행을 `↵`로 표시
    #[serde(default)]
    pub show_newlines: bool,
    /// 그림판 펜 색 ("#RRGGBB")
    #[serde(default = "default_pen_color")]
    pub pen_color: String,
    /// 그림판 펜 굵기 (96 DPI 기준 px)
    #[serde(default = "default_pen_width")]
    pub pen_width: u8,
    #[serde(default)]
    pub colors: ColorConfig,
    #[serde(default)]
    pub colors_dark: DarkColorConfig,
    #[serde(default)]
    pub window: WindowSize,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            theme: ThemeMode::default(),
            always_on_top: false,
            start_with_windows: false,
            word_wrap: default_word_wrap(),
            global_hotkey_open: false,
            volume_keys: false,
            transparency: 0,
            show_tabs: false,
            show_newlines: false,
            pen_color: default_pen_color(),
            pen_width: default_pen_width(),
            colors: ColorConfig::default(),
            colors_dark: DarkColorConfig::default(),
            window: WindowSize::default(),
        }
    }
}

fn config_path() -> PathBuf {
    // 실행 파일 위치 기준 config.json
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("config.json");
        }
    }
    PathBuf::from("config.json")
}

/// 설정 파일을 로드한다. 파일이 없거나 파싱 실패 시 기본값을 반환한다.
/// 기본값/복구 시에는 바로 저장해 colors 키가 파일에 보이도록 한다.
pub fn load() -> AppConfig {
    let path = config_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => {
            let cfg = AppConfig::default();
            let _ = save(&cfg);
            return cfg;
        }
    };
    match serde_json::from_str::<AppConfig>(&text) {
        Ok(mut cfg) => {
            cfg.transparency = cfg.transparency.min(MAX_TRANSPARENCY);
            cfg.pen_width = cfg.pen_width.clamp(1, MAX_PEN_WIDTH);
            // 구버전 `"colors": {}` 등 누락 키를 기본 HEX로 채우고 저장
            let before = cfg.colors.clone();
            cfg.colors.fill_defaults();
            cfg.colors.migrate_legacy_defaults();
            if cfg.colors != before {
                let _ = save(&cfg);
            }
            cfg
        }
        Err(_) => {
            // 파손된 설정 파일을 백업 후 기본값으로 복구
            let backup = path.with_extension("json.bak");
            let _ = std::fs::rename(&path, &backup);
            let cfg = AppConfig::default();
            let _ = save(&cfg);
            cfg
        }
    }
}

/// 설정을 파일에 저장한다. 실패 시 false 반환.
/// 종료가 정상적으로 끝나지 않아 디스크 캐시가 버려져도 직전 설정이 남도록,
/// 임시 파일에 쓰고 디스크까지 내린 뒤 기존 파일과 바꾼다.
pub fn save(cfg: &AppConfig) -> bool {
    let Ok(text) = serde_json::to_string_pretty(cfg) else {
        return false;
    };
    let path = config_path();
    let tmp = path.with_extension("json.tmp");
    if write_durable(&tmp, text.as_bytes()).is_err() || !replace_durable(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

fn write_durable(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    file.write_all(data)?;
    file.sync_all()
}

/// `from`을 `to`로 바꿔 넣고, 이름 바꾸기까지 디스크에 기록된 뒤 돌아온다
fn replace_durable(from: &Path, to: &Path) -> bool {
    let from = to_wide_path(from);
    let to = to_wide_path(to);
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
        .is_ok()
    }
}

fn to_wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_durable_replace_overwrites_existing_file() {
        let dir = std::env::temp_dir().join(format!("key2gksrmf-cfg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("config.json");
        let tmp = dir.join("config.json.tmp");
        std::fs::write(&target, "old").unwrap();

        write_durable(&tmp, b"new").unwrap();
        assert!(replace_durable(&tmp, &target));

        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new");
        assert!(!tmp.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_parse_hex_color_valid() {
        // COLORREF는 0x00BBGGRR 순서
        assert_eq!(parse_hex_color("#FFFFFF"), Some(0x00FF_FFFF));
        assert_eq!(parse_hex_color("#FF0000"), Some(0x0000_00FF));
        assert_eq!(parse_hex_color("#0000FF"), Some(0x00FF_0000));
        assert_eq!(parse_hex_color("f0f0f0"), Some(0x00F0_F0F0));
        assert_eq!(parse_hex_color(" #6E6E6E "), Some(0x006E_6E6E));
    }

    #[test]
    fn test_parse_hex_color_invalid_falls_back_to_none() {
        assert_eq!(parse_hex_color(""), None);
        assert_eq!(parse_hex_color("#FFF"), None);
        assert_eq!(parse_hex_color("#GGGGGG"), None);
        assert_eq!(parse_hex_color("#FFFFFF00"), None);
        assert_eq!(parse_hex_color("white"), None);
    }

    #[test]
    fn test_format_hex_color_round_trips() {
        assert_eq!(format_hex_color(0x0000_00FF), "#FF0000");
        assert_eq!(parse_hex_color(&format_hex_color(0x00C2_7119)), Some(0x00C2_7119));
    }

    #[test]
    fn test_pen_defaults_for_older_config() {
        let cfg: AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!((cfg.pen_color.as_str(), cfg.pen_width), ("#000000", 4));
    }

    #[test]
    fn test_theme_mode_round_trips_and_unknown_value_follows_system() {
        let theme = |json: &str| serde_json::from_str::<AppConfig>(json).unwrap().theme;
        assert_eq!(theme("{}"), ThemeMode::System);
        assert_eq!(theme(r#"{"theme":"sepia"}"#), ThemeMode::System);
        for mode in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
            let cfg = AppConfig { theme: mode, ..Default::default() };
            assert_eq!(theme(&serde_json::to_string(&cfg).unwrap()), mode);
        }
        assert_eq!(serde_json::to_string(&ThemeMode::Dark).unwrap(), r#""dark""#);
    }

    #[test]
    fn test_color_config_default_serializes_hex_keys() {
        let json = serde_json::to_string_pretty(&ColorConfig::default()).unwrap();
        assert!(json.contains(&format!("\"gutter_background\": \"{DEFAULT_GUTTER_BACKGROUND}\"")));
        assert!(json.contains(&format!("\"line_number\": \"{DEFAULT_LINE_NUMBER}\"")));
        assert!(json.contains(&format!("\"status_bar\": \"{DEFAULT_STATUS_BAR}\"")));
        assert!(json.contains(&format!("\"editor_background\": \"{DEFAULT_EDITOR_BACKGROUND}\"")));
    }

    #[test]
    fn test_legacy_default_colors_migrate_but_custom_colors_stay() {
        let mut colors = ColorConfig {
            gutter_background: Some("#f0f0f0".into()),
            line_number: Some("#6E6E6E".into()),
            status_bar: Some("#123456".into()),
            editor_background: Some("#FFFFFF".into()),
        };
        assert!(colors.migrate_legacy_defaults());
        assert_eq!(colors.gutter_background.as_deref(), Some(DEFAULT_GUTTER_BACKGROUND));
        assert_eq!(colors.line_number.as_deref(), Some(DEFAULT_LINE_NUMBER));
        assert_eq!(colors.status_bar.as_deref(), Some("#123456"));
        assert!(!colors.migrate_legacy_defaults());
    }

    #[test]
    fn test_colors_dark_defaults_to_empty_object() {
        let cfg: AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.colors_dark, DarkColorConfig::default());
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains("\"colors_dark\":{}"));
    }

    #[test]
    fn test_fill_defaults_fills_empty_colors() {
        let mut colors = ColorConfig {
            gutter_background: None,
            line_number: None,
            status_bar: None,
            editor_background: None,
        };
        colors.fill_defaults();
        assert_eq!(
            colors.gutter_background.as_deref(),
            Some(DEFAULT_GUTTER_BACKGROUND)
        );
        assert_eq!(colors.line_number.as_deref(), Some(DEFAULT_LINE_NUMBER));
        assert_eq!(colors.status_bar.as_deref(), Some(DEFAULT_STATUS_BAR));
        assert_eq!(
            colors.editor_background.as_deref(),
            Some(DEFAULT_EDITOR_BACKGROUND)
        );
    }

    #[test]
    fn test_deserialize_empty_colors_object_gets_defaults() {
        let cfg: AppConfig = serde_json::from_str(
            r#"{ "always_on_top": false, "colors": {} }"#,
        )
        .unwrap();
        // serde default = 함수가 각 필드에 적용된다
        assert_eq!(cfg.transparency, 0);
        assert_eq!(
            cfg.colors.gutter_background.as_deref(),
            Some(DEFAULT_GUTTER_BACKGROUND)
        );
        assert_eq!(
            cfg.colors.editor_background.as_deref(),
            Some(DEFAULT_EDITOR_BACKGROUND)
        );
    }
}
