// 영어 → 한국어 풀이 모듈 (Win32 비의존)
//
// 영어는 한국어와 어순이 반대라 낱말을 차례로 옮길 수 없다. 짧은 글에서 흔한 문형(명령문, 주어+동사+목적어,
// be·완료·수동, 조동사, 의문문, 전치사구)을 모두 시도해 조각 전체가 맞는 해석 가운데 비용이 가장 낮은 것을 쓴다.
// 맞는 문형이 없으면 문장을 지어내지 않고 구절별 뜻을 원래 순서로 " / "로 나누어 늘어놓는다.
//
// 파일 구성: 사전과 활용형 → OCR 보정(`normalize`) → 낱말 나누기 → 문장 분석(`Parser`) → `translate`
//
// 렌즈는 문장 대신 내용어를 원형과 뜻으로 늘어놓는다(`glosses`). 문장 분석은 지금 시험에서만 쓴다.

#![cfg_attr(not(test), allow(dead_code))]

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::OnceLock;

use crate::ja_ko::Gloss;
use crate::korean::{particle, Verb};

const WORDS: &str = include_str!("../assets/dict/en_words.tsv");
const EXTRA: &str = include_str!("../assets/dict/en_extra.tsv");

// 사전 구절의 최대 낱말 수
const MAX_PHRASE: usize = 5;
// 이보다 긴 조각은 문장 분석을 하지 않는다
const MAX_TOKENS: usize = 60;

// ---------- 사전 ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pos {
    Noun,
    Verb,
    Adj,
    Adverb,
    /// 조각 전체가 이 말일 때 쓰는 문구
    Phrase,
    /// 번역하지 않는 이름 (GitHub, Visual Studio Code)
    Name,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    pos: Pos,
    ko: &'static str,
    /// 손으로 고른 보충 사전의 낱말
    trusted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Base,
    S,
    Past,
    /// 과거분사
    Part,
    Ing,
}

struct Dict {
    words: HashMap<&'static str, Vec<Entry>>,
    irregular: HashMap<&'static str, Vec<(&'static str, Form)>>,
}

// 원형 과거 과거분사
const IRREGULAR: &str = "go went gone;do did done;see saw seen;get got got;get got gotten;make made made;\
take took taken;come came come;give gave given;find found found;know knew known;think thought thought;\
say said said;tell told told;become became become;show showed shown;leave left left;feel felt felt;put put put;\
bring brought brought;begin began begun;keep kept kept;hold held held;write wrote written;stand stood stood;\
hear heard heard;let let let;mean meant meant;set set set;meet met met;run ran run;pay paid paid;sit sat sat;\
speak spoke spoken;lead led led;read read read;grow grew grown;lose lost lost;fall fell fallen;send sent sent;\
build built built;understand understood understood;draw drew drawn;break broke broken;spend spent spent;\
cut cut cut;rise rose risen;drive drove driven;buy bought bought;wear wore worn;choose chose chosen;\
win won won;sell sold sold;teach taught taught;catch caught caught;eat ate eaten;drink drank drunk;\
sleep slept slept;forget forgot forgotten;hide hid hidden;shut shut shut;split split split;steal stole stolen;\
fly flew flown;sing sang sung;swim swam swum;throw threw thrown;fight fought fought;hit hit hit;hurt hurt hurt;\
cost cost cost;quit quit quit;reset reset reset;undo undid undone;redo redid redone;rebuild rebuilt rebuilt;\
hang hung hung;deal dealt dealt;strike struck struck;shake shook shaken;wake woke woken;bite bit bitten;\
seek sought sought;shoot shot shot;spread spread spread;overwrite overwrote overwritten;freeze froze frozen";

impl Dict {
    fn load() -> Dict {
        let mut words: HashMap<&'static str, Vec<Entry>> = HashMap::new();
        for (source, trusted) in [(EXTRA, true), (WORDS, false)] {
            for line in source.lines().filter(|l| !l.starts_with('#')) {
                let mut cells = line.split('\t');
                let (Some(en), Some(kind), Some(ko)) = (cells.next(), cells.next(), cells.next()) else {
                    continue;
                };
                let pos = match kind {
                    "v" => Pos::Verb,
                    "a" => Pos::Adj,
                    "r" => Pos::Adverb,
                    "p" => Pos::Phrase,
                    "x" => Pos::Name,
                    _ => Pos::Noun,
                };
                let entries = words.entry(en).or_default();
                // 손으로 고른 낱말이 있으면 그것만 쓴다
                if trusted || !entries.iter().any(|e| e.trusted) {
                    entries.push(Entry { pos, ko, trusted });
                }
            }
        }
        let mut irregular: HashMap<_, Vec<_>> = HashMap::new();
        for verb in IRREGULAR.split(';') {
            let mut forms = verb.split(' ');
            if let (Some(base), Some(past), Some(part)) = (forms.next(), forms.next(), forms.next()) {
                irregular.entry(past).or_default().push((base, Form::Past));
                irregular.entry(part).or_default().push((base, Form::Part));
            }
        }
        Dict { words, irregular }
    }

    fn get(&self, word: &str, pos: Pos) -> Option<Entry> {
        self.words.get(word)?.iter().copied().find(|e| e.pos == pos)
    }
}

fn dict() -> &'static Dict {
    static DICT: OnceLock<Dict> = OnceLock::new();
    DICT.get_or_init(Dict::load)
}

// ---------- 낱말 종류 ----------

fn one_of(word: &str, list: &str) -> bool {
    !word.is_empty() && list.split(' ').any(|w| w == word)
}

const BE: &str = "is are was were be been being am";
const MODALS: &str = "can could may might will would should must shall";
const PREPOSITIONS: &str = "of in on at to from with without by for about as into onto before after during until \
since between within through via using under over per against like including than";
const OTHERS: &str = "the a an this that these those my your his her our their its some any all each every no both \
i you he she it we they me him us them who what which when where why how whose myself yourself itself themselves \
and or but so if because while unless although though once whether not do does did have has had to there please \
let's everything only";

fn is_function_word(word: &str) -> bool {
    [BE, MODALS, PREPOSITIONS, OTHERS].iter().any(|list| one_of(word, list))
}

/// 명사로도 쓰이지만 메뉴 첫머리에서는 거의 언제나 동사인 낱말
const MOSTLY_VERBS: &str = "save copy edit change view open close show hide review contact report check watch start stop \
share join leave answer follow move delete remove add create rename select find get set use make type play send \
reply record build run call cancel print restart";
/// 앞의 낱말이 동사가 아니라 명사임을 알려 주는 머리 명사 (search history, display settings)
const HEAD_NOUNS: &str = "settings setting options option history results result preferences mode menu bar list page \
name size type status code tool tools button window error errors details information report log logs center limit \
limits version time date number key keys policy rate speed quality plan plans method address";
/// 목적어 없이 쓰면 수동이 아니라 스스로 하는 동작인 동사
const INTRANSITIVE: &str = "expire fail succeed work happen occur appear disappear exist remain stay wait arrive go come \
rise fall grow die live start stop begin end finish change improve increase decrease join leave win agree talk \
speak respond proceed return run travel sleep walk last";
const PERSONS: &str = "사용자 사람 사람들 친구 가족 고객 개발자 관리자 소유자 멤버 팀 손님 학생 교사 모두 누군가 누구나 \
환자 어린이 아이 부모 작성자 독자 팔로워 구독자 플레이어 대통령 의사 경찰 근로자 직원 과학자";
/// 목적어보다 동사 가까이에 두는 부사
const MANNER: &str = "다시 모두 자동으로 수동으로 제대로 올바르게 빠르게 쉽게 안전하게 완전히 영구적으로 무료로 직접";
/// "…할 권한"처럼 뒤의 to 부정사가 꾸미는 명사
const NOUNS_WITH_INFINITIVE: &str = "permission permissions ability way ways time option right chance opportunity request \
attempt decision plan effort";
const TIME_WORDS: &str = "월요일 화요일 수요일 목요일 금요일 토요일 일요일 아침 오후 저녁 밤 정오 주말 봄 여름 가을 겨울 \
미래 과거 1월 2월 3월 4월 5월 6월 7월 8월 9월 10월 11월 12월 분 초";

fn ends_in_word(ko: &str, list: &str) -> bool {
    ko.rsplit(' ').next().is_some_and(|last| one_of(last, list))
}

/// 동사의 원형 후보와 활용형 (stopped → stop, 과거·과거분사)
fn verb_lemmas(word: &str) -> Vec<(String, Form)> {
    let mut out = vec![(word.to_string(), Form::Base)];
    if let Some(list) = dict().irregular.get(word) {
        out.extend(list.iter().map(|&(base, form)| (base.to_string(), form)));
    }
    let undouble = |stem: &str| {
        let b = stem.as_bytes();
        (stem.is_ascii() && b.len() > 2 && b[b.len() - 1] == b[b.len() - 2]).then(|| stem[..b.len() - 1].to_string())
    };
    let mut add = |stems: Vec<String>, forms: &[Form]| {
        for stem in stems.into_iter().filter(|s| s.len() > 1) {
            out.extend(forms.iter().map(|&f| (stem.clone(), f)));
        }
    };
    if let Some(stem) = word.strip_suffix("ies") {
        add(vec![format!("{stem}y")], &[Form::S]);
    } else if let Some(stem) = word.strip_suffix('s').filter(|s| !s.ends_with('s')) {
        let mut stems = vec![stem.to_string()];
        stems.extend(stem.strip_suffix('e').map(str::to_string));
        add(stems, &[Form::S]);
    }
    if let Some(stem) = word.strip_suffix("ied") {
        add(vec![format!("{stem}y")], &[Form::Past, Form::Part]);
    } else if let Some(stem) = word.strip_suffix("ed") {
        let mut stems = vec![format!("{stem}e"), stem.to_string()];
        stems.extend(undouble(stem));
        add(stems, &[Form::Past, Form::Part]);
    }
    if let Some(stem) = word.strip_suffix("ing") {
        let mut stems = vec![stem.to_string(), format!("{stem}e")];
        stems.extend(undouble(stem));
        add(stems, &[Form::Ing]);
    }
    out
}

/// 명사의 단수형 후보
fn noun_lemmas(word: &str) -> Vec<String> {
    let mut out = vec![word.to_string()];
    let irregular = match word {
        "children" => Some("child"),
        "men" => Some("man"),
        "women" => Some("woman"),
        _ => None,
    };
    out.extend(irregular.map(str::to_string));
    if let Some(stem) = word.strip_suffix("ies") {
        out.push(format!("{stem}y"));
    } else if let Some(stem) = word.strip_suffix('s').filter(|s| s.len() > 1 && !s.ends_with('s')) {
        out.push(stem.to_string());
        out.extend(stem.strip_suffix('e').map(str::to_string));
    }
    out
}

/// 형용사. 비교급·최상급이면 앞에 붙일 말("더 ", "가장 ")도 준다
fn adjective(word: &str) -> Option<(&'static str, Entry)> {
    if let Some(e) = dict().get(word, Pos::Adj) {
        return Some(("", e));
    }
    for (suffix, mark) in [("est", "가장 "), ("er", "더 ")] {
        let Some(stem) = word.strip_suffix(suffix).filter(|s| s.is_ascii() && s.len() > 2) else { continue };
        let y = stem.strip_suffix('i').map(|s| format!("{s}y"));
        let last = &stem[stem.len() - 1..];
        let single = stem.strip_suffix(last).filter(|s| s.ends_with(last)).map(str::to_string);
        for base in [Some(stem.to_string()), Some(format!("{stem}e")), y, single].into_iter().flatten() {
            // 흔한 낱말만 본다. 그러지 않으면 상관없는 낱말을 비교급으로 잘못 안다
            if let Some(e) = dict().get(&base, Pos::Adj).filter(|e| e.trusted) {
                return Some((mark, e));
            }
        }
    }
    None
}

fn is_known(word: &str) -> bool {
    is_function_word(word)
        || dict().words.contains_key(word)
        || adjective(word).is_some()
        || verb_lemmas(word).iter().any(|(l, _)| dict().get(l, Pos::Verb).is_some())
        || noun_lemmas(word).iter().any(|l| dict().get(l, Pos::Noun).is_some())
}

// ---------- 글자 바로잡기 ----------

/// OCR이 잘못 읽은 글자를 바꿔 보고, 사전에 있는 낱말이 되면 그것을 쓴다.
/// 알맞은 낱말이 없으면 원문을 그대로 둔다.
fn fix_word(word: &str) -> String {
    if word.is_empty() || word.chars().all(|c| c.is_ascii_digit()) {
        return word.to_string();
    }
    let lower = word.to_lowercase();
    let odd_case = word.chars().skip(1).any(char::is_uppercase) && word.chars().any(char::is_lowercase);
    if is_known(&lower) {
        let name = dict().get(&lower, Pos::Name).is_some();
        return if odd_case && !name { lower } else { word.to_string() };
    }
    const SWAPS: [(&str, &str); 15] = [
        ("「", "r"), ("『", "r"), ("ⅳ", "rv"), ("ⅱ", "ll"), ("lj", "u"), ("0", "o"), ("1", "l"), ("1", "i"),
        ("|", "l"), ("|", "i"), ("n1", "m"), ("5", "s"), ("l", "i"), ("i", "l"), ("rn", "m"),
    ];
    if word.chars().all(|c| c.is_ascii_alphabetic()) && !odd_case && !lower.contains("rn") && !lower.contains(['l', 'i']) {
        return word.to_string();
    }
    let capital = word.starts_with(char::is_uppercase);
    // 한 낱말에서 같은 글자를 여러 번 틀린다 (e「「0「 → error)
    let all = lower.replace(['「', '『'], "r").replace('0', "o").replace('5', "s");
    // 바꿀 곳이 여러 군데일 수 있어 세 단계까지 넓혀 본다
    let mut tried = vec![lower, all];
    let mut from = 0;
    for _ in 0..3 {
        let to = tried.len();
        for i in from..to {
            for (wrong, right) in [("", "")].into_iter().chain(SWAPS) {
                let current = tried[i].clone();
                for (at, _) in current.match_indices(wrong) {
                    let next = format!("{}{right}{}", &current[..at], &current[at + wrong.len()..]);
                    if next.len() > 2 && is_known(&next) || one_of(&next, "to or so is in it if of") {
                        return if capital { next[..1].to_uppercase() + &next[1..] } else { next };
                    }
                    if !tried.contains(&next) && tried.len() < 400 {
                        tried.push(next);
                    }
                }
            }
        }
        from = to;
    }
    word.to_string()
}

/// 전각 글자를 반각으로 바꾸고 낱말마다 OCR 오인식을 바로잡는다.
pub fn normalize(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let small = |i: Option<usize>| i.and_then(|i| chars.get(i)).is_some_and(char::is_ascii_lowercase);
    let mut text = String::new();
    for (i, &c) in chars.iter().enumerate() {
        match c {
            // "only"를 "onツ"로, "from"을 "をom"으로 읽는다
            'ツ' if small(i.checked_sub(1)) => text.push_str("ly"),
            'を' if small(Some(i + 1)) => text.push_str("fr"),
            'げ' if i == 0 => text.push_str("If"),
            _ => text.push(c),
        }
    }
    let text: String = text
        .chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '\u{3000}' | '\u{A0}' => ' ',
            '’' | '‘' | '´' | '`' => '\'',
            '“' | '”' => '"',
            '。' => '.',
            '、' => ',',
            '・' => '·',
            // 아이콘을 한자나 가타카나로 잘못 읽은 것
            'ァ'..='ー' | '\u{3400}'..='\u{9FFF}' => ' ',
            _ => c,
        })
        .collect();
    let part_of_word = |c: char| c.is_alphanumeric() || "「『|ⅣⅡ-".contains(c);
    let fix = |chunk: &str| -> String {
        let body = chunk.trim_matches(|c| !part_of_word(c));
        if is_raw(chunk) || body.is_empty() || body.contains('\'') {
            return chunk.to_string();
        }
        chunk.replacen(body, &body.split('-').map(fix_word).collect::<Vec<_>>().join("-"), 1)
    };
    let mut words: Vec<String> = text.split_whitespace().map(str::to_string).collect();
    // "fo 「", "se Ⅳ e「"처럼 잘못 읽은 글자 둘레가 벌어진 것을 이어 본다
    let mut i = 0;
    while i < words.len() {
        for len in (2..=3).rev().filter(|len| i + len <= words.len()) {
            let joined = words[i..i + len].concat();
            let fixed = fix(&joined);
            let broken = words[i..i + len].iter().any(|w| w.chars().all(|c| "「『Ⅳ".contains(c)));
            if broken && fixed != joined {
                words.splice(i..i + len, [fixed]);
                break;
            }
        }
        words[i] = fix(&words[i]);
        i += 1;
    }
    let text = words.join(" ");
    match text.get(..6) {
        Some("SO by " | "So by ") => format!("Sort{}", &text[2..]),
        _ => text,
    }
}

// ---------- 낱말 나누기 ----------

#[derive(Debug, Clone, PartialEq)]
struct Token {
    raw: String,
    low: String,
    /// 이미 옮긴 말 (날짜)
    fixed: Option<String>,
    /// 문장 가운데의 대문자 낱말. 이름일 가능성이 높다
    name: bool,
}

type Segment = (Vec<Token>, String);

/// 주소, 파일 이름, 버전처럼 그대로 두는 조각
fn is_raw(chunk: &str) -> bool {
    let body = chunk.trim_matches(|c: char| ".,:;!?()\"'".contains(c));
    body.contains("://")
        || body.contains(['/', '\\', '@', '_', '#'])
        || body.split('.').filter(|p| !p.is_empty()).count() > 1
}

fn is_number(s: &str) -> bool {
    s.contains(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || ".,:%$€£+".contains(c))
}

fn expand_contraction(word: &str) -> Vec<String> {
    let low = word.to_lowercase();
    match low.as_str() {
        "can't" | "cannot" => return vec!["can".into(), "not".into()],
        "won't" => return vec!["will".into(), "not".into()],
        "let's" => return vec![low],
        _ => {}
    }
    const SUFFIXES: [(&str, &str); 6] =
        [("n't", "not"), ("'re", "are"), ("'ll", "will"), ("'ve", "have"), ("'d", "would"), ("'m", "am")];
    for (suffix, full) in SUFFIXES {
        if let Some(body) = low.strip_suffix(suffix) {
            return vec![body.into(), full.into()];
        }
    }
    if let Some(body) = word.strip_suffix("'s").or(word.strip_suffix("'S")) {
        let is = one_of(&body.to_lowercase(), "it that what there here who where he she how");
        return vec![body.into(), if is { "is" } else { "'s" }.into()];
    }
    vec![word.trim_matches('\'').to_string()]
}

#[derive(Default)]
struct Splitter {
    done: Vec<Segment>,
    tokens: Vec<Token>,
    word: String,
}

impl Splitter {
    fn push(&mut self, raw: &str) {
        let low = raw.to_lowercase();
        self.tokens.push(Token { raw: raw.to_string(), low, fixed: None, name: false });
    }

    /// 모으던 낱말을 내보낸다.
    fn flush(&mut self) {
        let word = std::mem::take(&mut self.word);
        let word = word.trim_matches('-');
        if !word.trim_matches('\'').is_empty() {
            for part in expand_contraction(word) {
                self.push(&part);
            }
        }
    }

    fn mark(&mut self, mark: &str) {
        self.flush();
        match self.done.last_mut() {
            // "..."처럼 이어진 부호는 한 조각에 붙인다
            Some((_, last)) if self.tokens.is_empty() => last.push_str(mark),
            _ => self.done.push((std::mem::take(&mut self.tokens), mark.to_string())),
        }
    }

    fn chunk(&mut self, chunk: &str) {
        if chunk == "-" {
            return self.mark(" - ");
        }
        let mut rest = chunk;
        if is_raw(chunk) || is_number(chunk) {
            rest = rest.trim_start_matches('"');
            if let Some(inner) = rest.strip_prefix('(') {
                self.mark(" (");
                rest = inner;
            }
            let body = rest.trim_end_matches(['.', ',', ':', ';', '!', '?', ')', '"']);
            self.push(body);
            rest = &rest[body.len()..];
        }
        for c in rest.chars() {
            match c {
                _ if c.is_alphanumeric() || "'-+%$".contains(c) => self.word.push(c),
                ',' => {
                    self.flush();
                    self.push(",");
                }
                '&' => {
                    self.flush();
                    self.push("and");
                }
                '(' | '[' => self.mark(" ("),
                ')' | ']' => self.mark(")"),
                '.' | '!' | '?' | ':' | ';' | '…' => self.mark(&c.to_string()),
                '·' | '•' | '|' | '—' | '–' | '>' | '→' | '›' => self.mark(&format!(" {c} ")),
                _ => self.flush(),
            }
        }
        self.flush();
    }
}

/// 줄을 문장 부호에서 나눈 조각. (낱말들, 끝 부호)
fn segments(text: &str) -> Vec<Segment> {
    let mut splitter = Splitter::default();
    text.split_whitespace().for_each(|chunk| splitter.chunk(chunk));
    let Splitter { mut done, tokens, .. } = splitter;
    done.push((tokens, String::new()));
    for (tokens, _) in &mut done {
        fix_dates(tokens);
        let title_case = tokens
            .iter()
            .skip(1)
            .filter(|t| !is_function_word(&t.low))
            .all(|t| !t.raw.starts_with(char::is_lowercase));
        for (i, t) in tokens.iter_mut().enumerate() {
            t.name = i > 0 && !title_case && t.raw.starts_with(char::is_uppercase);
        }
    }
    done
}

/// "December 19, 2026" → "2026년 12월 19일"
fn fix_dates(tokens: &mut Vec<Token>) {
    const MONTHS: [&str; 12] = [
        "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november",
        "december",
    ];
    let number = |t: Option<&Token>| t.and_then(|t| t.raw.trim_end_matches("th").parse::<u32>().ok());
    let mut i = 0;
    while i < tokens.len() {
        let t = &tokens[i];
        let is_month = |m: &&str| t.low == **m || t.low.len() == 3 && m.starts_with(&t.low);
        let month = MONTHS.iter().position(|m| is_month(&m)).filter(|_| t.raw.starts_with(char::is_uppercase));
        if let Some(month) = month {
            let mut ko = format!("{}월", month + 1);
            let mut len = 1;
            if let Some(day) = number(tokens.get(i + 1)).filter(|d| (1..=31).contains(d)) {
                ko += &format!(" {day}일");
                len = 2;
            }
            let comma = tokens.get(i + len).is_some_and(|t| t.low == ",") as usize;
            if let Some(year) = number(tokens.get(i + len + comma)).filter(|y| (1000..3000).contains(y)) {
                ko = format!("{year}년 {ko}");
                len += comma + 1;
            }
            // 달 이름만 있으면 조동사 may와 구별되지 않으므로 그대로 둔다
            if len > 1 {
                let raw = t.raw.clone();
                tokens.splice(i..i + len, [Token { raw, low: String::new(), fixed: Some(ko), name: false }]);
            }
        }
        i += 1;
    }
}

// ---------- 문장 조각 ----------

/// 받침에 맞는 조사를 붙인다. `josa`는 받침 뒤 꼴의 첫 글자(은·이·을·와·로)나 그대로 붙일 조사.
fn with_josa(word: &str, josa: &str) -> String {
    let (with, without) = match josa {
        "은" => ("은", "는"),
        "이" => ("이", "가"),
        "을" => ("을", "를"),
        "와" => ("과", "와"),
        "로" => ("으로", "로"),
        _ => return format!("{word}{josa}"),
    };
    format!("{word}{}", particle(word, with, without))
}

fn spaced(words: impl IntoIterator<Item = String>) -> String {
    words.into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Thing,
    Person,
    /// 기간·요일·날짜
    Time,
    /// 이름이나 사전에 없는 말
    Name,
    /// 한국어에서는 말하지 않는 대명사 (you, it, I)
    Omitted,
}

/// 명사구
#[derive(Debug, Clone)]
struct Np {
    ko: String,
    class: Class,
    /// "no files"
    none: bool,
    end: usize,
    cost: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Transitive,
    Intransitive,
    /// 남에게 하는 동사인데 목적어가 없다 (Your plan renews)
    Objectless,
    Passive,
    State,
}

/// 동사구. 한국어는 동사가 끝에 오므로 부정·조동사는 모두 `verb`에 얹는다.
#[derive(Debug, Clone)]
struct Vp {
    /// 동사 앞에 놓는 말
    parts: Vec<String>,
    verb: Verb,
    past: bool,
    kind: Kind,
    /// 단추 글로 쓰는 꼴 (저장, 열기)
    label: Option<String>,
    /// 맨 앞에 놓는 목적 (계속하려면)
    purpose: Option<String>,
    end: usize,
    cost: i32,
}

/// 전치사구
#[derive(Debug, Clone)]
struct Pp {
    prep: String,
    np: Np,
    /// 전치사 + 동명사를 옮긴 꼴
    gerund: Option<String>,
    end: usize,
    cost: i32,
}

/// 절의 끝맺음
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Polite,
    Question,
    Request,
    Label,
    Plain,
    /// 명사를 꾸미는 꼴
    Attributive,
    /// 이어지는 어미
    Link(&'static str),
}

/// 끝나는 자리마다 비용이 가장 낮은 것만 남긴다. 긴 것이 앞에 온다.
fn best<T>(mut list: Vec<T>, key: impl Fn(&T) -> (usize, i32)) -> Vec<T> {
    list.sort_by_key(|x| {
        let (end, cost) = key(x);
        (std::cmp::Reverse(end), cost)
    });
    list.dedup_by_key(|x| key(x).0);
    list
}

/// 동사의 명사꼴 (저장하다 → 저장, 열다 → 열기, 구독을 취소하다 → 구독 취소)
fn label_of(ko: &str) -> String {
    let ko = ko.replace("을 ", " ").replace("를 ", " ");
    match ko.strip_suffix("하다").filter(|s| !s.is_empty() && !s.ends_with([' ', '아', '어', '게'])) {
        Some(noun) => noun.to_string(),
        None => format!("{}기", ko.strip_suffix('다').unwrap_or(&ko)),
    }
}

fn passive_of(ko: &str) -> Verb {
    const PAIRS: [(&str, &str); 20] = [
        ("열다", "열리다"), ("닫다", "닫히다"), ("보내다", "전송되다"), ("만들다", "생성되다"), ("찾다", "발견되다"),
        ("숨기다", "숨겨지다"), ("잠그다", "잠기다"), ("쓰다", "작성되다"), ("바꾸다", "바뀌다"), ("끄다", "꺼지다"),
        ("켜다", "켜지다"), ("필요로 하다", "필요하다"), ("보다", "표시되다"), ("누르다", "눌리다"), ("받다", "수신되다"),
        ("자르다", "잘리다"), ("나누다", "나뉘다"), ("놓다", "놓이다"), ("잃다", "손실되다"), ("죽이다", "사망하다"),
    ];
    if ko.ends_with("되다") || ko.ends_with("지다") {
        return Verb::new(ko, false);
    }
    // "이름을 바꾸다" → "이름이 바뀌다"
    let (object, action) = match ko.split_once("을 ").or(ko.split_once("를 ")) {
        Some((object, action)) => (with_josa(object, "이") + " ", action),
        None => (String::new(), ko),
    };
    for (active, passive) in PAIRS {
        if action == active {
            return Verb::new(&format!("{object}{passive}"), passive == "필요하다");
        }
    }
    match action.strip_suffix("하다") {
        Some(noun) if !noun.is_empty() => Verb::new(&format!("{object}{noun}되다"), false),
        _ => Verb::new(ko, false).passive(),
    }
}

/// "에 로그인하다"처럼 조사로 시작하는 뜻을 나눈다.
fn split_josa(ko: &'static str) -> (Option<&'static str>, &'static str) {
    match ko.split_once(' ') {
        Some(("를", rest)) => (Some("을"), rest),
        Some(("가", rest)) => (Some("이"), rest),
        Some((josa @ ("에" | "로" | "와" | "에서"), rest)) => (Some(josa), rest),
        _ => (None, ko),
    }
}

impl Vp {
    fn wrap(self, f: impl Fn(&Verb) -> Verb) -> Vp {
        Vp { verb: f(&self.verb), label: None, ..self }
    }

    fn negate(self) -> Vp {
        self.wrap(Verb::negative)
    }

    /// 부사는 목적어보다 앞에 둔다.
    fn before(mut self, words: &[String]) -> Vp {
        self.parts.splice(0..0, words.iter().cloned());
        self
    }

    fn ending(&self, ending: Ending) -> String {
        let (v, past) = (&self.verb, self.past);
        match ending {
            Ending::Polite => v.polite(past),
            Ending::Question => v.polite(past).trim_end_matches('다').to_string() + "까",
            Ending::Request => v.request(),
            Ending::Label => self.label.clone().unwrap_or_else(|| v.polite(past)),
            Ending::Plain => v.plain(past),
            Ending::Attributive => v.attributive(past),
            Ending::Link(link) => match link {
                "지만" => v.but(past),
                "므로" => v.since(past),
                "때" if past => v.plain(true).trim_end_matches('다').to_string() + "을 때",
                "때" => v.future() + " 때",
                "때까지" => v.future() + " 때까지",
                "동안" => v.attributive(false) + " 동안",
                "후에" => v.attributive(true) + " 후에",
                "기 때문에" if past => v.plain(true).trim_end_matches('다').to_string() + link,
                "않으면" => v.negative().attach_open("면"),
                "면" | "려면" => v.attach_open(link),
                _ => v.attach(link),
            },
        }
    }

    /// 동사 자리에 `last`를 놓은 글
    fn ending_with(&self, last: String) -> String {
        spaced(self.purpose.iter().cloned().chain(self.parts.iter().cloned()).chain([last]))
    }

    fn text(&self, ending: Ending) -> String {
        if ending == Ending::Label && self.label.is_some() {
            return self.as_label(&self.ending(ending));
        }
        self.ending_with(self.ending(ending))
    }

    /// 단추 글에서는 목적어 조사를 뺀다 (파일 열기).
    fn as_label(&self, last: &str) -> String {
        let bare = |p: &String| p.strip_suffix(['을', '를']).unwrap_or(p).to_string();
        spaced(self.parts.iter().map(bare).chain([last.to_string()]))
    }
}

impl Np {
    fn as_subject(&self, topic: bool) -> String {
        match self.class {
            Class::Omitted => String::new(),
            _ if self.ko == "누구나" || self.ko.ends_with('만') && self.class == Class::Person => self.ko.clone(),
            _ => with_josa(&self.ko, if topic && !self.none { "은" } else { "이" }),
        }
    }
}

impl Pp {
    /// 동사를 꾸미는 꼴. 조사는 동사(`verb`)에 따라 달라진다.
    fn verbal(&self, verb: &str, passive: bool) -> Option<String> {
        if let Some(ko) = &self.gerund {
            return Some(ko.clone());
        }
        let (np, class) = (&self.np.ko, self.np.class);
        if class == Class::Omitted {
            return match self.prep.as_str() {
                "with" => Some("함께".into()),
                "for" | "to" | "from" | "by" | "about" | "on" | "in" | "of" => Some(String::new()),
                _ => None,
            };
        }
        let has = |list: &str| list.split(' ').any(|v| verb.contains(v));
        let josa = |j: &str| with_josa(np, j);
        // "3일"은 기간, "12월 19일"은 날짜
        let length = class == Class::Time
            && np.starts_with(|c: char| c.is_ascii_digit())
            && !np.contains('월')
            && !(np.ends_with('년') && np.chars().count() > 4);
        Some(match self.prep.as_str() {
            "in" if length => format!("{np} 후에"),
            "in" if np.ends_with('어') => josa("로"),
            "in" | "on" | "at" => {
                let stays = has("있다 없다 저장 표시 나타나 포함 추가 남다 살다 넣다 놓다 기록 게시 입력");
                format!("{np}{}", if stays || class == Class::Time { "에" } else { "에서" })
            }
            "to" | "into" | "onto" if class == Class::Person => format!("{np}에게"),
            "to" | "into" | "onto" if has("이동 전환 변환 변경 보내 전송 복사 내보내 바꾸 번역 업그레이드 업데이트 오다") => {
                josa("로")
            }
            "to" | "into" | "onto" => format!("{np}에"),
            "from" if class == Class::Person => format!("{np}에게서"),
            "from" if class == Class::Time => format!("{np}부터"),
            "from" => format!("{np}에서"),
            "with" if class == Class::Person => josa("와") + " 함께",
            "with" | "as" => josa("로"),
            "using" => josa("을") + " 사용하여",
            "without" => format!("{np} 없이"),
            "by" if class == Class::Time => format!("{np}까지"),
            "by" if passive => format!("{np}에 의해"),
            "by" => josa("로"),
            "for" if class == Class::Time => format!("{np} 동안"),
            "for" => josa("을") + " 위해",
            "about" | "against" => format!("{np}에 대해"),
            "before" => format!("{np} 전에"),
            "after" => format!("{np} 후에"),
            "during" => format!("{np} 중에"),
            "until" => format!("{np}까지"),
            "since" => format!("{np} 이후"),
            "between" => format!("{np} 사이에"),
            "within" => format!("{np} 이내에"),
            "through" | "via" => josa("을") + " 통해",
            "under" => format!("{np} 아래에"),
            "over" => format!("{np} 위에"),
            "per" => format!("{np}당"),
            "like" => format!("{np}처럼"),
            "including" => josa("을") + " 포함하여",
            "than" => format!("{np}보다"),
            "because of" | "due to" => format!("{np} 때문에"),
            "according to" => format!("{np}에 따르면"),
            "instead of" => format!("{np} 대신"),
            "in front of" => format!("{np} 앞에"),
            "next to" => format!("{np} 옆에"),
            _ => return None,
        })
    }

    /// 명사를 꾸미는 꼴
    fn nominal(&self) -> Option<String> {
        let (np, class) = (&self.np.ko, self.np.class);
        if self.gerund.is_some() || class == Class::Omitted {
            return None;
        }
        let josa = |j: &str| with_josa(np, j);
        Some(match self.prep.as_str() {
            "of" | "in" | "on" | "at" | "from" | "by" => format!("{np}의"),
            "for" if class == Class::Name => format!("{np}용"),
            "for" if class == Class::Person => josa("을") + " 위한",
            "for" if class == Class::Time => format!("{np}간의"),
            "for" | "to" | "about" | "against" => format!("{np}에 대한"),
            "with" => josa("이") + " 있는",
            "without" => josa("이") + " 없는",
            "between" => format!("{np} 사이의"),
            "before" => format!("{np} 전의"),
            "after" | "since" => format!("{np} 이후의"),
            "during" => format!("{np} 중의"),
            "like" => format!("{np} 같은"),
            "including" => josa("을") + " 포함한",
            "per" => format!("{np}당"),
            _ => return None,
        })
    }
}

// ---------- 문장 분석 ----------
//
// 각 함수는 낱말 위치 `i`에서 시작하는 해석을 끝나는 자리마다 하나씩 돌려준다.

type Memo<T> = RefCell<HashMap<usize, Rc<Vec<T>>>>;

struct Parser<'a> {
    t: &'a [Token],
    nps: Memo<Np>,
    finites: Memo<Vp>,
}

struct VerbMatch {
    /// 다음 낱말의 위치
    next: usize,
    form: Form,
    lemma: String,
    ko: &'static str,
    cost: i32,
}

/// 동사구 뒤에 붙는 말 (전치사구·부사, 목적, 끝, 비용)
type Tail = (Vec<String>, Option<String>, usize, i32);

impl<'a> Parser<'a> {
    fn new(t: &'a [Token]) -> Self {
        Parser { t, nps: RefCell::default(), finites: RefCell::default() }
    }

    fn low(&self, i: usize) -> &str {
        self.t.get(i).map_or("", |t| t.low.as_str())
    }

    fn is(&self, i: usize, words: &str) -> bool {
        one_of(self.low(i), words)
    }

    fn join(&self, from: usize, to: usize) -> String {
        self.t[from..to].iter().map(|t| t.low.as_str()).collect::<Vec<_>>().join(" ")
    }

    /// `i`부터 `words`가 이어지면 그 다음 위치
    fn skip(&self, i: usize, words: &str) -> Option<usize> {
        let end = i + words.split(' ').count();
        (end <= self.t.len() && self.join(i, end) == words).then_some(end)
    }

    /// 구절이 끝날 수 있는 자리. 긴 것부터
    fn phrase_ends(&self, i: usize) -> impl Iterator<Item = usize> {
        (i + 1..=(i + MAX_PHRASE).min(self.t.len())).rev()
    }

    /// 대문자 이름으로 보이는 낱말은 손으로 고른 사전에 있을 때만 풀이한다.
    fn allowed(&self, i: usize, e: &Entry) -> bool {
        e.trusted || !self.t[i].name
    }

    fn verbs(&self, i: usize) -> Vec<VerbMatch> {
        let mut out = Vec::new();
        if i >= self.t.len() || is_function_word(self.low(i)) && !self.is(i, "like using") {
            return out;
        }
        for (lemma, form) in verb_lemmas(self.low(i)) {
            for next in self.phrase_ends(i) {
                let key = if next == i + 1 { lemma.clone() } else { format!("{lemma} {}", self.join(i + 1, next)) };
                if let Some(e) = dict().get(&key, Pos::Verb).filter(|e| self.allowed(i, e)) {
                    let cost = if e.trusted { 0 } else { 2 } - 2 * (next - i - 1) as i32;
                    out.push(VerbMatch { next, form, lemma: lemma.clone(), ko: e.ko, cost });
                }
            }
        }
        out
    }

    /// 부사(구) 하나
    fn adverb(&self, i: usize) -> Option<(String, usize)> {
        if let Some((ko, next)) = self.duration(i).filter(|&(_, next)| self.is(next, "ago")) {
            return Some((format!("{ko} 전에"), next + 1));
        }
        if let Some((ko, next)) = self.duration(i + 1).filter(|_| self.is(i, "every")) {
            return Some((format!("{ko}마다"), next));
        }
        for next in self.phrase_ends(i) {
            if next == i + 1 && is_function_word(self.low(i)) {
                break;
            }
            if let Some(e) = dict().get(&self.join(i, next), Pos::Adverb).filter(|e| self.allowed(i, e)) {
                return Some((e.ko.to_string(), next));
            }
        }
        None
    }

    /// 숫자 + 단위 ("30 days" → 30일)
    fn duration(&self, i: usize) -> Option<(String, usize)> {
        let number = match self.low(i) {
            "a" | "an" | "one" => "1",
            _ if is_number(&self.t.get(i)?.raw) => &self.t[i].raw,
            _ => return None,
        };
        let unit = match self.low(i + 1) {
            "day" | "days" => "일",
            "hour" | "hours" | "hr" | "hrs" => "시간",
            "minute" | "minutes" | "min" | "mins" => "분",
            "second" | "seconds" | "sec" => "초",
            "week" | "weeks" => "주",
            "month" | "months" => "개월",
            "year" | "years" => "년",
            _ => return None,
        };
        Some((format!("{number}{unit}"), i + 2))
    }

    // ---------- 명사구 ----------

    fn np(&self, i: usize) -> Rc<Vec<Np>> {
        if let Some(found) = self.nps.borrow().get(&i) {
            return found.clone();
        }
        let mut out = self.np_core(i);
        // 뒤에서 꾸미는 말을 차례로 붙인다
        let mut at = 0;
        while at < out.len() && out.len() < 200 {
            let np = out[at].clone();
            at += 1;
            if np.class != Class::Omitted {
                out.extend(self.np_extended(&np));
            }
        }
        let found = Rc::new(best(out, |n| (n.end, n.cost)));
        self.nps.borrow_mut().insert(i, found.clone());
        found
    }

    fn np_core(&self, i: usize) -> Vec<Np> {
        let mut out = Vec::new();
        if i >= self.t.len() {
            return out;
        }
        let np = |ko: &str, class: Class, end: usize, cost: i32| Np { ko: ko.into(), class, none: false, end, cost };
        if let Some(ko) = &self.t[i].fixed {
            return vec![np(ko, Class::Time, i + 1, 0)];
        }
        let pronoun = match self.low(i) {
            "i" | "you" | "it" | "me" | "yourself" | "itself" => Some(("", Class::Omitted, 0)),
            "we" | "us" => Some(("저희", Class::Person, 0)),
            "he" | "him" => Some(("그", Class::Person, 0)),
            "she" => Some(("그녀", Class::Person, 0)),
            "they" | "them" => Some(("그들", Class::Person, 0)),
            "anyone" | "anybody" if i > 0 => Some(("다른 사람", Class::Person, 0)),
            "everything" => Some(("모든 것", Class::Thing, 0)),
            "this" => Some(("이것", Class::Thing, 2)),
            "that" => Some(("그것", Class::Thing, 2)),
            "these" => Some(("이것들", Class::Thing, 2)),
            "all" => Some(("모두", Class::Thing, 2)),
            _ => None,
        };
        out.extend(pronoun.map(|(ko, class, cost)| np(ko, class, i + 1, cost)));

        // "millions of people"
        for (words, ko) in [("hundreds", "수백"), ("thousands", "수천"), ("millions", "수백만"), ("billions", "수십억")] {
            if let Some(next) = self.skip(i, words).filter(|&n| self.is(n, "of")) {
                for of in self.np(next + 1).iter().filter(|n| n.class != Class::Omitted) {
                    let unit = if of.class == Class::Person { "명" } else { "개" };
                    out.push(np(&format!("{ko} {unit}의 {}", of.ko), of.class, of.end, of.cost - 1));
                }
            }
        }
        let only = self.is(i, "only");
        let (mut j, mut prefix, mut none) = (i + only as usize, String::new(), false);
        // "a few minutes"는 통째로 사전에 있다
        while !self.is(j + 1, "few lot") {
            prefix += match self.low(j) {
                "the" | "a" | "an" | "your" | "its" | "any" => "",
                "my" => "내 ",
                "our" => "저희 ",
                "his" => "그의 ",
                "her" => "그녀의 ",
                "their" => "그들의 ",
                "this" | "these" => "이 ",
                "that" | "those" => "그 ",
                "some" => "일부 ",
                "all" | "every" => "모든 ",
                "each" => "각 ",
                "both" => "두 ",
                "no" => {
                    none = true;
                    ""
                }
                _ => break,
            };
            j += 1;
        }
        // 숫자
        let mut number = None;
        if let Some((ko, next)) = self.duration(j) {
            out.push(np(&format!("{prefix}{ko}"), Class::Time, next, 0));
        }
        if let Some(t) = self.t.get(j).filter(|t| is_number(&t.raw)) {
            out.push(np(&format!("{prefix}{}", t.raw), Class::Thing, j + 1, 1));
            if let Some(total) = self.t.get(j + 2).filter(|t| self.is(j + 1, "of") && is_number(&t.raw)) {
                out.push(np(&format!("{} 중 {}", total.raw, t.raw), Class::Thing, j + 3, 0));
            }
            if !t.raw.contains(['$', '%', ':']) {
                number = Some(t.raw.clone());
                j += 1;
            }
        }
        for (words, class, end, cost) in self.noun_chain(j) {
            let mut ko = format!("{prefix}{words}");
            if let Some(n) = &number {
                ko += &format!(" {n}{}", if class == Class::Person { "명" } else { "개" });
            }
            if only {
                ko += "만";
            }
            out.push(Np { ko, class, none, end, cost });
        }
        // 동명사
        if j == i {
            for vp in self.lexical(i, Form::Ing, false) {
                out.push(np(&vp.text(Ending::Link("기")), Class::Thing, vp.end, vp.cost + 4));
            }
        }
        out
    }

    /// 꾸미는 말 + 명사들: (옮긴 말, 종류, 끝, 비용)
    fn noun_chain(&self, start: usize) -> Vec<(String, Class, usize, i32)> {
        let mut out = Vec::new();
        // (지금까지 옮긴 말, 다음 위치, 명사가 나왔는지, 비용)
        let mut open = vec![(String::new(), start, false, 0)];
        while let Some((ko, i, has_noun, cost)) = open.pop() {
            if i >= self.t.len() || out.len() > 60 {
                continue;
            }
            let with = |word: &str| if ko.is_empty() { word.to_string() } else { format!("{ko} {word}") };
            let t = &self.t[i];
            let function = is_function_word(&t.low) || t.low == "," || t.low == "'s" || t.fixed.is_some();

            let mut nouns: Vec<(String, Class, usize, i32)> = Vec::new();
            for next in self.phrase_ends(i).filter(|&next| next > i + 1 || !function) {
                let shorter = -2 * (next - i - 1) as i32;
                if dict().get(&self.join(i, next), Pos::Name).is_some() {
                    let raw: Vec<&str> = self.t[i..next].iter().map(|t| t.raw.as_str()).collect();
                    nouns.push((raw.join(" "), Class::Name, next, shorter));
                    continue;
                }
                // 복수형은 마지막 낱말에만 붙는다 (credit cards)
                let before = if next > i + 1 { self.join(i, next - 1) + " " } else { String::new() };
                let lemmas = noun_lemmas(self.low(next - 1));
                let mut entries = lemmas.iter().filter_map(|l| dict().get(&format!("{before}{l}"), Pos::Noun));
                // 복수형이 따로 실려 있어도 손으로 고른 단수형이 낫다
                let first = entries.next();
                let entry = first.filter(|e| e.trusted).or(entries.find(|e| e.trusted)).or(first);
                if let Some(e) = entry.filter(|e| self.allowed(i, e)) {
                    let class = if ends_in_word(e.ko, PERSONS) {
                        Class::Person
                    } else if ends_in_word(e.ko, TIME_WORDS) {
                        Class::Time
                    } else {
                        Class::Thing
                    };
                    nouns.push((e.ko.to_string(), class, next, shorter + !e.trusted as i32));
                }
            }
            let verbs = if function || has_noun { Vec::new() } else { self.verbs(i) };
            if nouns.is_empty() && !function && (!is_known(&t.low) || t.name) {
                // 사전에 없는 말은 원문 그대로
                let unsure = if t.raw.starts_with(char::is_lowercase) { 3 } else { 1 };
                nouns.push((t.raw.clone(), Class::Name, i + 1, unsure));
            }
            for (word, class, next, extra) in nouns {
                let full = with(&word);
                if self.is(next, "'s") {
                    open.push((format!("{full}의"), next + 1, false, cost + extra));
                } else {
                    out.push((full.clone(), class, next, cost + extra));
                    open.push((full, next, true, cost + extra + 1));
                }
            }
            if function && !self.is(i, "more most") || has_noun {
                continue;
            }

            if let Some((mark, e)) = adjective(&t.low).filter(|(_, e)| self.allowed(i, e)) {
                // 무료이다 → 무료 체험, 기본적이다 → 기본적인 설정
                let word = match e.ko.strip_suffix("이다").filter(|s| !s.ends_with('적')) {
                    Some(noun) => noun.to_string(),
                    None => Verb::new(e.ko, true).attributive(false),
                };
                open.push((with(&format!("{mark}{word}")), i + 1, false, cost + !e.trusted as i32));
            }
            if let Some((ko, next)) = self.adverb(i) {
                // "recently deleted files", "very large file"
                let modifies = adjective(self.low(next)).is_some()
                    || self.verbs(next).iter().any(|v| v.form == Form::Part) && t.low.ends_with("ly");
                if modifies {
                    open.push((with(&ko), next, false, cost));
                }
            }
            for v in verbs.iter().filter(|v| v.next == i + 1) {
                let word = match v.form {
                    Form::Part => passive_of(split_josa(v.ko).1).attributive(true),
                    Form::Ing => Verb::new(split_josa(v.ko).1, false).attributive(false),
                    _ => continue,
                };
                open.push((with(&word), i + 1, false, cost + v.cost + 1));
            }
        }
        out
    }

    /// 명사구 뒤에 꾸미는 말이나 나열을 하나 더 붙인 것
    fn np_extended(&self, np: &Np) -> Vec<Np> {
        let mut out = Vec::new();
        let i = np.end;
        let mut add = |ko: String, class: Class, end: usize, cost: i32| {
            out.push(Np { ko, class, none: np.none, end, cost: np.cost + cost })
        };
        for pp in self.pp(i) {
            if let Some(before) = pp.nominal() {
                let cost = if pp.prep == "of" { 0 } else { 2 };
                add(format!("{before} {}", np.ko), np.class, pp.end, pp.cost + cost);
            }
        }
        // 나열
        let next = i + self.is(i, ",") as usize;
        let (link, next, cost) = match self.low(next) {
            "and" => (with_josa(&np.ko, "와"), next + 1, 1),
            "or" => (format!("{} 또는", np.ko), next + 1, 1),
            _ => (format!("{},", np.ko), next, 3),
        };
        if next > i {
            for other in self.np(next).iter().filter(|o| o.class != Class::Omitted) {
                add(format!("{link} {}", other.ko), other.class, other.end, other.cost + cost);
            }
        }
        // 관계절·분사: 뒤의 말이 앞의 명사를 꾸민다
        let attributive = |vp: &Vp| format!("{} {}", vp.text(Ending::Attributive), np.ko);
        if self.is(i, "that which who") {
            for vp in self.finite(i + 1).iter() {
                add(attributive(vp), np.class, vp.end, vp.cost + 1);
            }
        }
        for vp in self.lexical(i, Form::Part, true) {
            add(attributive(&Vp { past: true, ..vp.clone() }), np.class, vp.end, vp.cost + 4);
        }
        // "an error processing your request"
        for vp in self.lexical(i, Form::Ing, false) {
            let trouble = if self.is(i - 1, "error errors problem problems issue issues trouble") { " 중" } else { "" };
            let ko = format!("{}{trouble} {}", vp.text(Ending::Attributive), np.ko);
            add(ko, np.class, vp.end, vp.cost + if trouble.is_empty() { 4 } else { 0 });
        }
        // "the changes you made"
        let subject = i + self.is(i, "that which") as usize;
        if self.is(subject, "you we i they") {
            let without_object = |v: &&Vp| matches!(v.kind, Kind::Intransitive | Kind::Objectless);
            for vp in self.finite(subject + 1).iter().filter(without_object) {
                add(attributive(vp), np.class, vp.end, vp.cost + 3);
            }
        }
        // "permission to access this folder"
        if self.is(i, "to") && np.class == Class::Thing {
            let cost = if self.is(i - 1, NOUNS_WITH_INFINITIVE) { 0 } else { 3 };
            for vp in self.lexical(i + 1, Form::Base, false) {
                add(vp.ending_with(format!("{} {}", vp.verb.future(), np.ko)), np.class, vp.end, vp.cost + cost);
            }
        }
        out
    }

    // ---------- 전치사구 ----------

    fn pp(&self, i: usize) -> Vec<Pp> {
        const LONG: [&str; 6] = ["because of", "due to", "according to", "instead of", "in front of", "next to"];
        let long = LONG.iter().find_map(|prep| self.skip(i, prep).map(|next| (prep.to_string(), next)));
        let short = || self.is(i, PREPOSITIONS).then(|| (self.low(i).to_string(), i + 1));
        let Some((prep, start)) = long.or_else(short) else { return Vec::new() };

        let mut out: Vec<Pp> = self
            .np(start)
            .iter()
            .map(|np| Pp { prep: prep.clone(), np: np.clone(), gerund: None, end: np.end, cost: np.cost })
            .collect();
        for vp in self.lexical(start, Form::Ing, false) {
            let last = match prep.as_str() {
                "before" => vp.verb.attach("기 전에"),
                "after" => vp.ending(Ending::Link("후에")),
                "by" => vp.verb.infinitive() + "서",
                "without" => vp.verb.attach("지 않고"),
                "for" => vp.verb.attach("기 위해"),
                _ => continue,
            };
            let np = Np { ko: String::new(), class: Class::Thing, none: false, end: vp.end, cost: 0 };
            out.push(Pp { prep: prep.clone(), np, gerund: Some(vp.ending_with(last)), end: vp.end, cost: vp.cost - 1 });
        }
        out
    }

    /// 동사구 뒤에 오는 전치사구·부사·목적. `ko`는 앞의 동사
    fn tails(&self, i: usize, ko: &str, passive: bool, depth: usize) -> Vec<Tail> {
        let mut out = vec![(Vec::new(), None, i, 0)];
        if depth > 4 || i >= self.t.len() {
            return out;
        }
        let mut steps: Vec<(String, usize, i32)> = Vec::new();
        for pp in self.pp(i) {
            if let Some(text) = pp.verbal(ko, passive) {
                steps.push((text, pp.end, pp.cost + if pp.prep == "of" { 6 } else { 1 }));
            }
        }
        steps.extend(self.adverb(i).map(|(word, next)| (word, next, 0)));
        for (word, next, cost) in best(steps, |s| (s.1, s.2)) {
            for (mut words, purpose, end, rest) in self.tails(next, ko, passive, depth + 1) {
                // 영어는 동사 가까이에 둔 말이 앞, 한국어는 뒤에 온다
                words.push(word.clone());
                out.push((words, purpose, end, cost + rest));
            }
        }
        if let Some(start) = self.skip(i, "in order to").or(self.skip(i, "to")) {
            for vp in self.base(start) {
                out.push((Vec::new(), Some(vp.text(Ending::Link("려면"))), vp.end, vp.cost + 2));
            }
        }
        best(out, |t| (t.2, t.3))
    }

    // ---------- 동사구 ----------

    /// 원형으로 시작하는 동사구 (be, have 포함)
    fn base(&self, i: usize) -> Vec<Vp> {
        match self.low(i) {
            "be" => self.after_be(i + 1),
            "have" => [self.having(i + 1), self.lexical(i + 1, Form::Part, false)].concat(),
            _ => self.lexical(i, Form::Base, false),
        }
    }

    /// have + 명사구, there is + 명사구
    fn having(&self, i: usize) -> Vec<Vp> {
        let mut out = Vec::new();
        for np in self.np(i).iter().filter(|n| n.class != Class::Omitted) {
            for (words, purpose, end, cost) in self.tails(np.end, "있다", false, 0) {
                let verb = Verb::new(if np.none { "없다" } else { "있다" }, true);
                let parts = [words, vec![with_josa(&np.ko, "이")]].concat();
                let cost = cost + np.cost;
                out.push(Vp { parts, verb, past: false, kind: Kind::State, label: None, purpose, end, cost });
            }
        }
        best(out, |v| (v.end, v.cost))
    }

    /// 일반 동사와 목적어·보어
    fn lexical(&self, i: usize, form: Form, passive: bool) -> Vec<Vp> {
        let mut out = Vec::new();
        let (mut adverbs, mut at) = (Vec::new(), i);
        loop {
            for v in self.verbs(at).into_iter().filter(|v| v.form == form) {
                for vp in self.complements(&v, passive) {
                    out.push(Vp { cost: vp.cost + v.cost, ..vp }.before(&adverbs));
                }
            }
            match self.adverb(at).filter(|_| adverbs.len() < 2) {
                Some((ko, next)) => {
                    adverbs.push(ko);
                    at = next;
                }
                None => return best(out, |v| (v.end, v.cost)),
            }
        }
    }

    fn complements(&self, v: &VerbMatch, passive: bool) -> Vec<Vp> {
        let (josa, ko) = split_josa(v.ko);
        let i = v.next;
        let needs = ko == "필요하다";
        let verb = if passive { passive_of(ko) } else { Verb::new(ko, needs) };
        let label = (!passive).then(|| label_of(ko));
        // (다음 위치, 목적어, 동사, 종류, 단추 글, 비용)
        let mut heads: Vec<(usize, Vec<String>, Verb, Kind, Option<String>, i32)> = Vec::new();
        let mut out = Vec::new();

        if passive {
            heads.push((i, vec![], verb.clone(), Kind::Passive, None, 0));
        } else {
            let cost = if josa.is_some() { 1 } else { 0 };
            // 종료하다·변경하다는 사물이 주어면 종료되다·변경되다가 된다
            let turns = one_of(&v.lemma, "start stop begin end finish change improve");
            let kind = if one_of(&v.lemma, INTRANSITIVE) && !turns { Kind::Intransitive } else { Kind::Objectless };
            heads.push((i, vec![], verb.clone(), kind, label.clone(), cost));
        }
        if self.is(i, "to") {
            out.extend(self.base(i + 1).into_iter().filter_map(|vp| self.with_infinitive(&v.lemma, passive, vp)));
        }
        let objects = if passive { Rc::default() } else { self.np(i) };
        let object = |np: &Np| match josa {
            _ if np.class == Class::Omitted => String::new(),
            _ if needs => with_josa(&np.ko, "이"),
            Some(josa) => with_josa(&np.ko, josa),
            None => with_josa(&np.ko, "을"),
        };
        for np in objects.iter() {
            if v.lemma == "take" && np.class == Class::Time {
                let takes = Verb::new("걸리다", false);
                heads.push((np.end, vec![np.ko.clone()], takes, Kind::State, None, np.cost - 1));
                continue;
            }
            // "no"는 목적어가 아니라 동사에 붙인다
            let (verb, label) = if np.none { (verb.negative(), None) } else { (verb.clone(), label.clone()) };
            let takes_time = one_of(&v.lemma, "get save spend add need lose waste choose select enter");
            let cost = np.cost + if np.class == Class::Time && !takes_time { 3 } else { 0 };
            heads.push((np.end, vec![object(np)], verb.clone(), Kind::Transitive, label.clone(), cost));
            // "send you an email"
            let person = matches!(np.class, Class::Person | Class::Omitted);
            if person && one_of(&v.lemma, "give send show tell ask offer bring teach pay buy make get") {
                let to = match self.low(i) {
                    "me" => "저에게".to_string(),
                    _ if np.class == Class::Omitted => String::new(),
                    _ => np.ko.clone() + "에게",
                };
                for thing in self.np(np.end).iter().filter(|t| t.class != Class::Omitted) {
                    let parts = vec![to.clone(), object(thing)];
                    heads.push((thing.end, parts, verb.clone(), Kind::Transitive, label.clone(), cost + thing.cost));
                }
            }
            // "allow the app to access files", "help you find files"
            let causes = match v.lemma.as_str() {
                "allow" | "enable" | "let" => "허용하다",
                "want" => "원하다",
                "help" => "돕다",
                "tell" => "말하다",
                "ask" | "require" | "invite" | "force" => "요청하다",
                _ => "",
            };
            let start = np.end + self.is(np.end, "to") as usize;
            if !causes.is_empty() && (start > np.end || one_of(&v.lemma, "help let")) {
                for vp in self.base(start) {
                    let inner = if causes == "허용하다" { vp.verb.can() } else { vp.verb.clone() };
                    let parts = vec![np.as_subject(false), vp.ending_with(inner.attach("도록"))];
                    let cost = np.cost + vp.cost - 1;
                    heads.push((vp.end, parts, Verb::new(causes, false), Kind::Transitive, Some(label_of(causes)), cost));
                }
            }
            // "keep your account secure"
            if one_of(&v.lemma, "keep make leave") {
                if let Some((mark, e)) = adjective(self.low(np.end)) {
                    let state = format!("{mark}{}", Verb::new(e.ko, true).attach("게"));
                    let parts = vec![object(np), state];
                    let verb = if v.lemma == "keep" { Verb::new("유지하다", false) } else { verb.clone() };
                    heads.push((np.end + 1, parts, verb, Kind::Transitive, None, np.cost));
                }
            }
            // "turn it off"
            if self.is(np.end, "on off up in out down back") {
                if let Some(e) = dict().get(&format!("{} {}", v.lemma, self.low(np.end)), Pos::Verb) {
                    let ko = split_josa(e.ko).1;
                    let label = Some(label_of(ko));
                    heads.push((np.end + 1, vec![object(np)], Verb::new(ko, false), Kind::Transitive, label, np.cost - 1));
                }
            }
        }
        // "choose how you want to …", "learn how to …"
        let asks = one_of(&v.lemma, "know choose decide tell ask see learn show select find remember understand check");
        if !passive && (self.is(i, "how what why") || asks && self.is(i, "when where whether")) {
            let (asked, last) = match self.low(i) {
                "how" => ("", " 방법을"),
                "what" => ("무엇을 ", "지"),
                "when" => ("언제 ", "지"),
                "where" => ("어디에서 ", "지"),
                "why" => ("왜 ", "지"),
                _ => ("", "지"),
            };
            for (subject, vp) in self.clauses(i + 1) {
                let parts = vec![subject.as_subject(false), format!("{asked}{}{last}", vp.text(Ending::Attributive))];
                heads.push((vp.end, parts, verb.clone(), Kind::Transitive, None, subject.cost + vp.cost + 1));
            }
            if self.is(i + 1, "to") {
                for vp in self.base(i + 2) {
                    let parts = vec![format!("{asked}{}{last}", vp.text(Ending::Attributive))];
                    heads.push((vp.end, parts, verb.clone(), Kind::Transitive, None, vp.cost));
                }
            }
        }
        for (from, objects, verb, kind, label, cost) in heads {
            for (words, purpose, end, more) in self.tails(from, ko, passive, 0) {
                let (near, far): (Vec<_>, Vec<_>) = words.into_iter().partition(|w| one_of(w, MANNER));
                let parts = [far, objects.clone(), near].concat();
                let (verb, label, cost) = (verb.clone(), label.clone(), cost + more);
                out.push(Vp { parts, verb, past: false, kind, label, purpose, end, cost });
            }
        }
        // "Police say (that) …", "Make sure (that) …"
        let says = one_of(&v.lemma, "say think believe report announce warn hope expect claim");
        let facts = one_of(&v.lemma, "know ensure remember confirm mean show") || v.next > 1 && self.low(i - 1) == "sure";
        if !passive && (says || facts) {
            for (subject, vp) in self.clauses(i + self.is(i, "that") as usize) {
                let last = if says { vp.text(Ending::Plain) + "고" } else { vp.text(Ending::Attributive) + "지" };
                let cost = subject.cost + vp.cost + 1;
                let parts = vec![subject.as_subject(false), last];
                let verb = verb.clone();
                out.push(Vp { parts, verb, past: false, kind: Kind::Transitive, label: None, purpose: None, end: vp.end, cost });
            }
        }
        out
    }

    /// to 부정사를 받는 동사 (want to, need to …)
    fn with_infinitive(&self, lemma: &str, passive: bool, vp: Vp) -> Option<Vp> {
        let verb = match lemma {
            "want" if !passive => vp.verb.want(),
            "need" => vp.verb.with_infinitive("야 하"),
            "require" if passive => vp.verb.with_infinitive("야 하"),
            "try" => vp.verb.with_auxiliary("려고 하"),
            "fail" => vp.verb.with_auxiliary("지 못하"),
            "start" | "begin" => vp.verb.with_auxiliary("기 시작하"),
            "continue" => {
                let vp = vp.before(&["계속".to_string()]);
                return Some(Vp { label: None, ..vp });
            }
            "plan" | "expect" => vp.verb.with_future(" 예정이"),
            "use" if passive => Verb::new(&(vp.verb.attributive(false) + " 데 사용되다"), false),
            "allow" if passive => vp.verb.can(),
            _ => return None,
        };
        Some(Vp { verb, label: None, kind: Kind::Transitive, cost: vp.cost - 1, ..vp })
    }

    /// be 다음: 진행, 수동, 형용사, 명사, 장소
    fn after_be(&self, start: usize) -> Vec<Vp> {
        let (mut i, mut not, mut adverbs) = (start, false, Vec::new());
        loop {
            if self.is(i, "not") {
                not = true;
                i += 1;
            } else if let Some((ko, next)) = self.adverb(i) {
                not |= one_of(self.low(i), "never") || self.skip(i, "no longer").is_some();
                adverbs.push(ko);
                i = next;
            } else {
                break;
            }
        }
        let mut out = Vec::new();
        if self.is(i, "being") {
            let passive = self.lexical(i + 1, Form::Part, true);
            out.extend(passive.into_iter().map(|v| v.wrap(Verb::progressive)));
        }
        if let Some(next) = self.skip(i, "going to") {
            out.extend(self.base(next).into_iter().map(|v| v.wrap(|v| v.with_future(" 것이"))));
        }
        out.extend(self.lexical(i, Form::Ing, false).into_iter().map(|v| v.wrap(Verb::progressive)));
        // 수동은 끝난 일이 남아 있다는 뜻일 때가 많다 (파일이 저장되었습니다)
        out.extend(self.lexical(i, Form::Part, true).into_iter().map(|v| {
            let by_someone = v.parts.iter().any(|p| p.ends_with("에 의해"));
            Vp { past: !not && !by_someone, ..v }
        }));

        // (앞에 놓을 말, 동사, 다음 위치, 비용)
        let mut states: Vec<(Vec<String>, Verb, usize, i32)> = Vec::new();
        if let Some((mark, e)) = adjective(self.low(i)) {
            let finished = ["되다", "차다", "지다"].iter().any(|s| e.ko.ends_with(s));
            let verb = Verb::new(e.ko, !finished);
            let verb = if finished { Verb::new(&(verb.infinitive() + " 있다"), true) } else { verb };
            states.push((vec![mark.trim().to_string()], verb, i + 1, !e.trusted as i32));
            if self.is(i + 1, "to") {
                for vp in self.base(i + 2) {
                    let verb = match self.low(i) {
                        "able" | "free" => vp.verb.can(),
                        "unable" => vp.verb.can().negative(),
                        "ready" => Verb::new(&(vp.verb.future() + " 준비가 되어 있다"), true),
                        "required" => vp.verb.with_infinitive("야 하"),
                        word if one_of(word, "easy hard difficult simple safe") => {
                            Verb::new(&(vp.verb.attach("기 ") + e.ko), true)
                        }
                        _ => Verb::new(&(vp.verb.attributive(false) + " 것이 " + e.ko), true),
                    };
                    out.push(Vp { verb, kind: Kind::State, label: None, cost: vp.cost - 1, ..vp });
                }
            }
        }
        for pp in self.pp(i).iter().filter(|p| one_of(&p.prep, "in on at under between with")) {
            let text = pp.verbal("있다", false);
            states.extend(text.map(|text| (vec![text], Verb::new("있다", true), pp.end, pp.cost + 1)));
        }
        for (before, verb, next, cost) in states {
            for (mut parts, purpose, end, more) in self.tails(next, "있다", false, 0) {
                parts.extend(before.clone());
                let (verb, cost) = (verb.clone(), cost + more);
                out.push(Vp { parts, verb, past: false, kind: Kind::State, label: None, purpose, end, cost });
            }
        }
        if not {
            out = out.into_iter().map(Vp::negate).collect();
        }
        for np in self.np(i).iter().filter(|n| n.class != Class::Omitted) {
            let verb = if not != np.none {
                Verb::new(&(with_josa(&np.ko, "이") + " 아니다"), true)
            } else {
                Verb::new(&format!("{}이다", np.ko), true)
            };
            for (parts, purpose, end, cost) in self.tails(np.end, "이다", false, 1) {
                let (verb, cost) = (verb.clone(), np.cost + cost + 1);
                out.push(Vp { parts, verb, past: false, kind: Kind::State, label: None, purpose, end, cost });
            }
        }
        best(out.into_iter().map(|v| v.before(&adverbs)).collect(), |v| (v.end, v.cost))
    }

    /// 주어 다음에 오는 동사구
    fn finite(&self, i: usize) -> Rc<Vec<Vp>> {
        if let Some(found) = self.finites.borrow().get(&i) {
            return found.clone();
        }
        let (mut adverbs, mut at, mut never) = (Vec::new(), i, false);
        while let Some((ko, next)) = self.adverb(at) {
            never |= self.is(at, "never") || self.skip(at, "no longer").is_some();
            adverbs.push(ko);
            at = next;
        }
        let deny = |v: Vp| if never { v.negate() } else { v };
        let mut out: Vec<Vp> = self.finite_core(at).into_iter().map(|v| deny(v).before(&adverbs)).collect();
        // "signed in and opened the file"
        let mut joined = Vec::new();
        for vp in out.iter().filter(|v| self.is(v.end, "and but")) {
            let link = if self.is(vp.end, "but") { "지만" } else { "고" };
            for second in self.finite(vp.end + 1).iter().filter(|s| s.past == vp.past || s.kind == Kind::State) {
                let parts = [vec![vp.text(Ending::Link(link))], second.parts.clone()].concat();
                joined.push(Vp { parts, cost: vp.cost + second.cost + 1, ..second.clone() });
            }
        }
        out.extend(joined);
        let found = Rc::new(best(out, |v| (v.end, v.cost)));
        self.finites.borrow_mut().insert(i, found.clone());
        found
    }

    fn finite_core(&self, i: usize) -> Vec<Vp> {
        let past = |list: Vec<Vp>| list.into_iter().map(|v| Vp { past: true, ..v }).collect::<Vec<_>>();
        match self.low(i) {
            "is" | "are" | "am" => return self.after_be(i + 1),
            "was" | "were" => return past(self.after_be(i + 1)),
            "have" | "has" | "had" => return self.after_have(i),
            "do" | "does" | "did" => return self.modal(i),
            _ if self.is(i, MODALS) => return self.modal(i),
            _ => {}
        }
        let mut out = past(self.lexical(i, Form::Past, false));
        out.extend(self.lexical(i, Form::Base, false));
        out.extend(self.lexical(i, Form::S, false));
        best(out, |v| (v.end, v.cost))
    }

    fn after_have(&self, i: usize) -> Vec<Vp> {
        let had = self.is(i, "had");
        let (mut j, mut not, mut adverbs) = (i + 1, false, Vec::new());
        loop {
            if self.is(j, "not") {
                not = true;
                j += 1;
            } else if let Some((ko, next)) = self.adverb(j) {
                adverbs.push(ko);
                j = next;
            } else {
                break;
            }
        }
        let mut done = self.lexical(j, Form::Part, false);
        if self.is(j, "been") {
            done.extend(self.after_be(j + 1));
        }
        let deny = |v: Vp| if not { v.negate() } else { v };
        let mut out: Vec<Vp> =
            done.into_iter().map(|v| Vp { past: true, ..deny(v) }.before(&adverbs)).collect();
        let mut owns = self.having(i + 1);
        if self.is(i + 1, "to") {
            owns.extend(self.base(i + 2).into_iter().map(|v| v.wrap(|v| v.with_infinitive("야 하"))));
        }
        out.extend(owns.into_iter().map(|v| Vp { past: had, ..v }));
        best(out, |v| (v.end, v.cost))
    }

    /// 조동사 [not] [부사] 원형
    fn modal(&self, at: usize) -> Vec<Vp> {
        let word = self.low(at);
        let (mut i, mut not, mut adverbs) = (at + 1, false, Vec::new());
        loop {
            if self.is(i, "not") {
                not = true;
                i += 1;
            } else if let Some((ko, next)) = self.adverb(i).filter(|_| self.verbs(i).is_empty()) {
                not |= self.is(i, "never") || self.skip(i, "no longer").is_some();
                adverbs.push(ko);
                i = next;
            } else {
                break;
            }
        }
        let deny = |v: Verb| if not { v.negative() } else { v };
        let past = word == "did" || word == "could" && not;
        let wrap = |vp: Vp| {
            let vp = Vp { past, ..vp };
            match word {
                // "may not work"는 할 수 없다가 아니라 안 할 수도 있다는 뜻이다
                "may" | "might" => vp.wrap(|v| deny(v.clone()).can()),
                "can" | "could" => vp.wrap(|v| deny(v.can())),
                "should" | "must" if not => vp.wrap(Verb::forbidden),
                "should" | "must" => vp.wrap(|v| v.with_infinitive("야 하")),
                "would" => vp.wrap(|v| deny(v.clone()).with_future(" 것이")),
                _ => vp.wrap(|v| deny(v.clone())),
            }
        };
        let mut out: Vec<Vp> = self.base(i).into_iter().map(|vp| wrap(vp).before(&adverbs)).collect();
        if self.is(i, "be") && self.is(at, "can could") {
            // "cannot be undone" → 되돌릴 수 없습니다
            let active = self.lexical(i + 1, Form::Part, false).into_iter().filter(|v| v.label.is_some());
            let active = active.filter(|v| v.kind == Kind::Objectless);
            out.extend(active.map(|v| Vp { kind: Kind::State, cost: v.cost - 1, ..wrap(v) }.before(&adverbs)));
        }
        best(out, |v| (v.end, v.cost))
    }

    /// 주어 + 동사구
    fn clauses(&self, i: usize) -> Vec<(Np, Vp)> {
        let mut out = Vec::new();
        for subject in self.np(i).iter() {
            for vp in self.finite(subject.end).iter() {
                let vp = vp.clone();
                // "Your plan renews" → 요금제가 갱신됩니다
                let thing = matches!(subject.class, Class::Thing | Class::Time);
                let happens = vp.kind == Kind::Objectless && thing && vp.verb.attach("").ends_with('하');
                let vp = if happens { Vp { kind: Kind::Passive, ..vp.wrap(Verb::passive) } } else { vp };
                let vp = if subject.none { vp.negate() } else { vp };
                out.push((subject.clone(), vp));
            }
        }
        if self.is(i, "there") && self.is(i + 1, "is are was were") {
            let nobody = Np { ko: String::new(), class: Class::Omitted, none: false, end: i, cost: -2 };
            let past = self.is(i + 1, "was were");
            out.extend(self.having(i + 2).into_iter().map(|v| (nobody.clone(), Vp { past, ..v })));
        }
        best(out, |(s, v)| (v.end, s.cost + v.cost))
    }

    // ---------- 문장 전체 ----------

    /// `i..end`를 남김없이 옮긴 것 가운데 비용이 가장 낮은 것
    fn sentence(&self, i: usize, end: usize, ending: Ending, depth: usize) -> Option<(i32, String)> {
        if i >= end {
            return None;
        }
        let mut found = if ending == Ending::Question { self.question(i, end) } else { Vec::new() };
        for (subject, mut vp) in self.clauses(i).into_iter().filter(|(_, v)| v.end == end) {
            let close = if ending == Ending::Question { Ending::Question } else { Ending::Polite };
            // 평서문의 목적은 "하려면"이 아니라 "하려고"
            vp.purpose = vp.purpose.map(|p| p.trim_end_matches('면').to_string() + "고");
            let text = spaced([subject_of(&subject, &vp), vp.text(close)]);
            found.push((subject.cost + vp.cost + 1, text));
        }
        if ending != Ending::Question {
            found.extend(self.commands(i, end, ending));
            found.extend(self.fragments(i, end, ending));
        }
        if depth < 3 {
            found.extend(self.joined(i, end, ending, depth));
        }
        found.into_iter().min_by_key(|f| f.0)
    }

    /// 명령문
    fn commands(&self, i: usize, end: usize, ending: Ending) -> Vec<(i32, String)> {
        let mut out = Vec::new();
        let start = i + self.is(i, "please") as usize;
        let label = ending == Ending::Label && start == i;
        let whole = |list: Vec<Vp>| list.into_iter().filter(move |v| v.end == end);
        if let Some(next) = self.skip(start, "do not").or(self.skip(start, "never")) {
            for vp in whole(self.base(next)) {
                let noun = vp.label.as_ref().filter(|l| label && !l.ends_with('기'));
                let text = match noun {
                    Some(noun) => vp.as_label(&format!("{noun} 안 함")),
                    None => vp.ending_with(vp.verb.attach("지 마세요")),
                };
                out.push((vp.cost, text));
            }
        }
        if self.is(i, "let's") {
            out.extend(whole(self.base(i + 1)).map(|vp| (vp.cost, vp.ending_with(vp.verb.propose()))));
        }
        for vp in whole(self.imperatives(start)) {
            // 목적이 붙은 글은 단추가 아니라 안내문이다
            let short = label && vp.purpose.is_none() && vp.label.is_some();
            out.push((vp.cost, vp.text(if short { Ending::Label } else { Ending::Request })));
        }
        out
    }

    fn imperatives(&self, i: usize) -> Vec<Vp> {
        let mut out = self.base(i);
        // "save and close"
        let mut joined = Vec::new();
        for vp in &out {
            let comma = vp.end + self.is(vp.end, ",") as usize;
            let (link, next) = match self.low(comma) {
                "and" => ("고", comma + 1),
                "or" => ("거나", comma + 1),
                _ if comma > vp.end => ("고", comma),
                _ => continue,
            };
            for second in self.imperatives(next) {
                let parts = [vec![vp.text(Ending::Link(link))], second.parts.clone()].concat();
                joined.push(Vp { parts, cost: vp.cost + second.cost + 1, ..second });
            }
        }
        out.extend(joined);
        let noun = !self.is(i, MOSTLY_VERBS) && dict().get(self.low(i), Pos::Noun).is_some();
        let for_something = self.is(i + 1, "for") && self.verbs(i).iter().all(|v| v.next == i + 1);
        if self.is(i, "last like") || noun && (self.is(i + 1, HEAD_NOUNS) || for_something) {
            // "display settings"는 "설정 표시"가 아니라 "디스플레이 설정"
            out.iter_mut().for_each(|v| v.cost += 4);
        }
        out
    }

    /// 문장이 아닌 글: 제목, 상태, 항목 이름
    fn fragments(&self, i: usize, end: usize, ending: Ending) -> Vec<(i32, String)> {
        let mut out = Vec::new();
        let label = ending == Ending::Label;
        let done = |vp: &Vp| if label { vp.verb.nominal() } else { vp.verb.polite(true) };
        for np in self.np(i).iter().filter(|n| n.class != Class::Omitted) {
            if np.end == end {
                let verb = end == i + 1 && self.is(i, MOSTLY_VERBS);
                // 짧은 글은 이름으로, 마침표가 있으면 문장으로 읽는 편이 맞다
                let cost = if !label { 5 } else if verb { 4 } else { 1 };
                out.push((np.cost + cost, if np.none { format!("{} 없음", np.ko) } else { np.ko.clone() }));
                continue;
            }
            // "Message sent", "No files found"
            let own_action = self.verbs(np.end).iter().any(|v| one_of(&v.lemma, INTRANSITIVE));
            for vp in self.lexical(np.end, Form::Part, true).iter().filter(|v| v.end == end) {
                let text = if np.none && self.is(np.end, "found") {
                    format!("{} 찾을 수 없습니다", with_josa(&np.ko, "을"))
                } else if np.none {
                    spaced([with_josa(&np.ko, "이"), vp.ending_with(vp.verb.negative().polite(true))])
                } else {
                    let subject = if label { np.ko.clone() } else { with_josa(&np.ko, "이") };
                    spaced([subject, vp.ending_with(done(vp))])
                };
                // 문장이라면 be가 있어야 한다
                let cost = if own_action { 3 } else { 0 } + if label { 0 } else { 2 };
                out.push((np.cost + vp.cost + cost, text));
            }
            // "Update available"
            if let Some((_, e)) = adjective(self.low(np.end)).filter(|_| np.end + 1 == end) {
                let verb = Verb::new(e.ko, true);
                let text = if label && !np.none {
                    format!("{} {}", np.ko, verb.nominal())
                } else {
                    let verb = if np.none { verb.negative() } else { verb };
                    format!("{} {}", with_josa(&np.ko, "이"), verb.polite(false))
                };
                out.push((np.cost + 1, text));
            }
        }
        let whole = |list: Vec<Vp>| list.into_iter().filter(move |v| v.end == end);
        // "Last updated yesterday", "Saved"
        let last = self.is(i, "last") as usize;
        for vp in whole(self.lexical(i + last, Form::Part, true)) {
            let mark = if last == 1 { "마지막으로 " } else { "" };
            out.push((vp.cost + 1, vp.ending_with(format!("{mark}{}", done(&vp)))));
        }
        // "Downloading update"
        for vp in whole(self.lexical(i, Form::Ing, false)) {
            let noun = vp.label.clone().filter(|l| !l.ends_with('기'));
            let last = noun.unwrap_or_else(|| vp.verb.attributive(false));
            out.push((vp.cost + 1, vp.as_label(&format!("{last} 중"))));
        }
        // "Failed to load the page"
        for vp in whole(self.lexical(i, Form::Past, false)) {
            out.push((vp.cost + 2, Vp { past: true, ..vp }.text(Ending::Polite)));
        }
        // "Available now", "Unable to connect"
        if adjective(self.low(i + self.is(i, "not") as usize)).is_some() {
            for vp in whole(self.after_be(i)).filter(|v| v.kind == Kind::State) {
                let sentence = !label || self.is(i, "unable able ready");
                let text = if sentence { vp.text(Ending::Polite) } else { vp.ending_with(vp.verb.nominal()) };
                out.push((vp.cost + 1 + (end == i + 1) as i32, text));
            }
        }
        if let Some(next) = self.skip(i, "how to") {
            out.extend(whole(self.base(next)).map(|vp| (vp.cost, vp.text(Ending::Attributive) + " 방법")));
        }
        if let Some(next) = self.skip(i, "not enough") {
            let things = self.np(next);
            let things = things.iter().filter(|n| n.end == end);
            out.extend(things.map(|np| (np.cost - 1, with_josa(&np.ko, "이") + " 부족합니다")));
        }
        for pp in self.pp(i).iter().filter(|p| p.end == end) {
            out.extend(pp.verbal("", false).map(|text| (pp.cost + 2, text)));
        }
        if let Some((ko, next)) = self.adverb(i).filter(|a| a.1 == end) {
            out.push((2 - (next - i) as i32, ko));
        }
        // "Thank you for using …", "Welcome to …"
        if let Some(next) = self.skip(i, "thank you for").or(self.skip(i, "thanks for")) {
            let used = whole(self.lexical(next, Form::Ing, false));
            out.extend(used.map(|vp| (vp.cost - 4, vp.ending_with(vp.verb.infinitive() + " 주셔서 감사합니다"))));
            let things = self.np(next);
            let things = things.iter().filter(|n| n.end == end);
            out.extend(things.map(|np| (np.cost - 3, format!("{}에 감사드립니다", np.ko))));
        }
        if let Some(next) = self.skip(i, "welcome to") {
            let places = self.np(next);
            let places = places.iter().filter(|n| n.end == end);
            out.extend(places.map(|np| (np.cost - 4, format!("{}에 오신 것을 환영합니다", np.ko))));
        }
        out
    }

    fn question(&self, i: usize, end: usize) -> Vec<(i32, String)> {
        let mut out = Vec::new();
        const OFFERS: [(&str, &str); 6] = [
            ("what do you want to", "무엇을"),
            ("what would you like to", "무엇을"),
            ("do you want to", ""),
            ("would you like to", ""),
            ("are you sure you want to", "정말"),
            ("do you really want to", "정말"),
        ];
        for (opening, before) in OFFERS {
            if let Some(next) = self.skip(i, opening) {
                for vp in self.imperatives(next).into_iter().filter(|v| v.end == end) {
                    let ask = vp.verb.attach_open("시겠습니까");
                    // "무엇을"은 동사 바로 앞에, "정말"은 맨 앞에 둔다
                    let text = match before {
                        "정말" => format!("정말 {}", vp.ending_with(ask)),
                        _ => vp.ending_with(spaced([before.to_string(), ask])),
                    };
                    out.push((vp.cost - 5, text));
                }
            }
        }
        let wh = match self.low(i) {
            "how" => "어떻게",
            "why" => "왜",
            "when" => "언제",
            "where" => "어디에서",
            "what" => "무엇을",
            "who" => "누구를",
            _ => "",
        };
        let at = i + !wh.is_empty() as usize;
        // "Allow this app to …?"
        for vp in self.imperatives(i).into_iter().filter(|v| v.end == end) {
            out.push((vp.cost + 1, vp.ending_with(vp.verb.attach_open("시겠습니까"))));
        }
        // "What is …?", "Where is …?"
        if self.is(at, "is are was were") {
            let rest = match self.low(i) {
                "what" => "무엇입니까",
                "who" => "누구입니까",
                "where" => "어디에 있습니까",
                _ => "",
            };
            for np in self.np(at + 1).iter().filter(|n| n.end == end && !rest.is_empty()) {
                out.push((np.cost, spaced([np.as_subject(true), rest.to_string()])));
            }
        }
        // "What happened?"
        if self.is(i, "what who") {
            let subject = if self.is(i, "what") { "무엇이" } else { "누가" };
            for vp in self.finite(at).iter().filter(|v| v.end == end) {
                out.push((vp.cost + 1, format!("{subject} {}", vp.text(Ending::Question))));
            }
        }
        // 조동사가 주어 앞으로 나온 꼴. 평서문 순서로 되돌려 다시 읽는다
        if self.is(at, BE) || self.is(at, MODALS) || self.is(at, "do does did have has") {
            for subject in self.np(at + 1).iter().filter(|n| n.end < end) {
                let mut tokens = vec![self.t[at].clone()];
                tokens.extend_from_slice(&self.t[subject.end..end]);
                let inner = Parser::new(&tokens);
                for vp in inner.finite(0).iter().filter(|v| v.end == tokens.len()) {
                    let mut vp = vp.clone();
                    vp.parts.push(wh.to_string());
                    let text = spaced([subject.as_subject(false), vp.text(Ending::Question)]);
                    out.push((subject.cost + vp.cost, text));
                }
            }
        }
        out
    }

    /// 접속사나 쉼표로 이어진 글
    fn joined(&self, i: usize, end: usize, ending: Ending, depth: usize) -> Vec<(i32, String)> {
        let mut out = Vec::new();
        let ending = if ending == Ending::Label { Ending::Polite } else { ending };
        let main = |from: usize, to: usize| self.sentence(from, to, ending, depth + 1);
        let after_comma = |at: usize| at + self.is(at, ",") as usize;
        let before_comma = |at: usize| at - self.is(at - 1, ",") as usize;

        // 앞머리: "If …, …", "To continue, …", "In 2026, …", "However, …"
        let mut fronts = self.subordinate(i);
        if self.is(i, "to") {
            let purposes = self.base(i + 1).into_iter().filter(|v| self.is(v.end, ","));
            fronts.extend(purposes.map(|v| (v.cost, v.text(Ending::Link("려면")), v.end)));
        }
        if self.is(i, "by") {
            // "By clicking Continue, you agree …"
            let ways = self.lexical(i + 1, Form::Ing, false).into_iter();
            fronts.extend(ways.map(|v| (v.cost - 2, v.text(Ending::Link("면")), v.end)));
        }
        for pp in self.pp(i) {
            fronts.extend(pp.verbal("", false).map(|text| (pp.cost + 1, text, pp.end)));
        }
        fronts.extend(self.adverb(i).map(|(ko, next)| (0, ko, next)));
        for (cost, text, stop) in best(fronts, |f| (f.2, f.0)).into_iter().filter(|f| f.2 < end) {
            if let Some((more, rest)) = main(after_comma(stop), end) {
                out.push((cost + more + 1, format!("{text} {rest}")));
            }
        }
        for at in i + 1..end.saturating_sub(1) {
            // 종속절이 뒤에 와도 한국어에서는 앞에 둔다
            for (cost, text, _) in self.subordinate(at).into_iter().filter(|s| s.2 == end) {
                if let Some((more, rest)) = main(i, before_comma(at)) {
                    out.push((cost + more + 1, format!("{text} {rest}")));
                }
            }
            let link = match self.low(at) {
                "and" => "고",
                "but" => "지만",
                "so" => "므로",
                "," => "",
                _ => continue,
            };
            let Some((more, rest)) = main(at + 1, end) else { continue };
            if link.is_empty() {
                // "Sorry, …"
                let opening = dict().get(&self.join(i, at), Pos::Phrase);
                out.extend(opening.map(|e| (more + 1, format!("{}, {rest}", e.ko))));
                continue;
            }
            for (subject, vp) in self.clauses(i).into_iter().filter(|(_, v)| v.end == before_comma(at)) {
                let text = spaced([subject_of(&subject, &vp), vp.text(Ending::Link(link)), rest.clone()]);
                out.push((subject.cost + vp.cost + more + 2, text));
            }
        }
        out
    }

    /// 접속사로 시작하는 절: (비용, 글, 끝)
    fn subordinate(&self, at: usize) -> Vec<(i32, String, usize)> {
        let (link, start) = match self.low(at) {
            "if" | "once" => ("면", at + 1),
            "when" => ("때", at + 1),
            "before" => ("기 전에", at + 1),
            "after" => ("후에", at + 1),
            "because" | "since" => ("기 때문에", at + 1),
            "while" => ("동안", at + 1),
            "until" => ("때까지", at + 1),
            "unless" => ("않으면", at + 1),
            "although" | "though" => ("지만", at + 1),
            "so" if self.is(at + 1, "that") => ("도록", at + 2),
            _ => return Vec::new(),
        };
        let mut out = Vec::new();
        for (subject, vp) in self.clauses(start) {
            let text = spaced([subject.as_subject(false), vp.text(Ending::Link(link))]);
            out.push((subject.cost + vp.cost, text, vp.end));
        }
        // "when using …", "if available"
        let mut bare = self.lexical(start, Form::Ing, false);
        if link == "면" {
            bare.extend(self.after_be(start).into_iter().filter(|v| v.kind == Kind::State));
        }
        out.extend(bare.into_iter().map(|v| (v.cost + 1, v.text(Ending::Link(link)), v.end)));
        out
    }

    /// 문형을 못 찾은 조각: 앞에서부터 구절씩 옮겨 늘어놓는다.
    fn glosses(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut at = 0;
        while at < self.t.len() {
            // (끝, 비용, 글)
            let mut options: Vec<(usize, i32, String)> = Vec::new();
            for np in self.np(at).iter().filter(|n| n.class != Class::Omitted) {
                let ko = if np.none { format!("{} 없음", np.ko) } else { np.ko.clone() };
                options.push((np.end, np.cost, ko));
            }
            for pp in self.pp(at) {
                options.extend(pp.verbal("", false).map(|text| (pp.end, pp.cost, text)));
            }
            options.extend(self.finite(at).iter().map(|v| (v.end, v.cost, v.text(Ending::Polite))));
            options.extend(self.clauses(at).into_iter().map(|(subject, vp)| {
                let text = spaced([subject_of(&subject, &vp), vp.text(Ending::Polite)]);
                (vp.end, subject.cost + vp.cost - 1, text)
            }));
            options.extend(self.adverb(at).map(|(ko, next)| (next, 0, ko)));
            // 길수록 좋지만 억지로 이어 붙인 것은 피한다
            let pick = options.into_iter().max_by_key(|(stop, cost, _)| ((stop - at) as i32 * 2 - cost, -cost));
            let (stop, text) = match pick {
                Some((stop, _, text)) => (stop, text),
                None => {
                    let word = match self.low(at) {
                        "and" => "그리고",
                        "or" => "또는",
                        "but" => "하지만",
                        "because" => "왜냐하면",
                        "if" => "만약",
                        "not" => "아님",
                        "so" => "그래서",
                        low if is_function_word(low) || low == "," || low == "'s" => "",
                        _ => &self.t[at].raw,
                    };
                    (at + 1, word.to_string())
                }
            };
            out.push(text);
            at = stop;
        }
        out.retain(|s| !s.is_empty());
        out
    }
}

/// 상태나 하는 일을 말하면 "은/는", 일어난 일을 말하면 "이/가"
fn subject_of(subject: &Np, vp: &Vp) -> String {
    subject.as_subject(matches!(vp.kind, Kind::State | Kind::Transitive))
}

// ---------- 줄 전체 ----------

/// 영어로 볼 줄인지. 일본어에 섞인 영어는 아니지만, 아이콘이나 줄표를 한자 한 글자로
/// 잘못 읽은 것(`口 Select all`)은 영어로 본다.
pub fn is_english(text: &str) -> bool {
    let latin = text.chars().filter(char::is_ascii_alphabetic).count();
    let others = text.chars().filter(|c| matches!(c, 'ぁ'..='ゖ' | 'ァ'..='ヺ' | 'ー' | '\u{3400}'..='\u{9FFF}')).count();
    let mut pairs = text.chars().zip(text.chars().skip(1).chain([' ']));
    // 조사("Windowsを")일 수 있는 히라가나는 낱말 안에 있을 때만 잘못 읽은 것으로 본다
    let particle = pairs.any(|(c, next)| matches!(c, 'ぁ'..='ゖ') && !next.is_ascii_lowercase());
    let many_words = text.split(' ').filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic())).count() > 3;
    latin > 1 && (others == 0 || others == 1 && (many_words || latin > 5 && !particle))
}

/// 바로잡은 글이 얼마나 영어다운지. 여러 번 읽은 결과에서 나은 것을 고를 때 쓴다.
/// 아는 낱말의 글자 수에서 모르는 낱말의 글자 수를 두 배로 뺀다 (빠뜨린 낱말도 점수가 낮아진다).
pub fn legibility(text: &str) -> i32 {
    segments(text)
        .iter()
        .flat_map(|(tokens, _)| tokens)
        .map(|t| {
            let len = t.raw.chars().count() as i32;
            if t.fixed.is_some() || is_known(&t.low) || is_number(&t.raw) { len } else { -2 * len }
        })
        .sum()
}

fn looks_like_code(text: &str) -> bool {
    ["{", "}", "=", "<", "::", "->", "();", " --", "$(", "&&"].iter().any(|s| text.contains(s))
}

fn whole(tokens: &[Token]) -> String {
    tokens.iter().map(|t| t.low.as_str()).collect::<Vec<_>>().join(" ")
}

fn translate_segment(tokens: &[Token], mark: &str) -> String {
    if let Some(e) = dict().get(&whole(tokens), Pos::Phrase) {
        return e.ko.to_string();
    }
    if tokens.iter().all(|t| t.fixed.is_none() && (!is_known(&t.low) || t.low == ",")) {
        return tokens.iter().map(|t| t.raw.as_str()).collect::<Vec<_>>().join(" ").replace(" ,", ",");
    }
    let ending = match mark.trim().chars().next() {
        Some('?') => Ending::Question,
        Some('.' | '!' | ';') if !mark.starts_with("..") => Ending::Polite,
        _ => Ending::Label,
    };
    let parser = Parser::new(tokens);
    let found = if tokens.len() <= MAX_TOKENS { parser.sentence(0, tokens.len(), ending, 0) } else { None };
    // 낱말 수에 비해 비용이 크면 억지로 맞춘 문장이다
    match found.filter(|(cost, _)| *cost <= tokens.len() as i32 + 4) {
        Some((_, text)) => text,
        // "Connected, no internet"처럼 쉼표로 늘어놓은 글은 따로 옮긴다
        None if ending == Ending::Label && tokens.iter().any(|t| t.low == ",") => {
            let parts = tokens.split(|t| t.low == ",").filter(|part| !part.is_empty());
            parts.map(|part| translate_segment(part, "")).collect::<Vec<_>>().join(", ")
        }
        None => parser.glosses().join(" / "),
    }
}

/// 풀이할 만한 줄인지. 아는 낱말이 거의 없으면(주소, 코드, 제품 이름) 아니다.
/// `strict`면 모르는 소문자 낱말이 절반을 넘는 줄도 버린다. 문장 번역은 모르는 낱말이 많으면
/// 엉뚱한 문장이 되지만, 낱말 목록은 아는 낱말만이라도 보여 주는 편이 낫다.
fn worth_reading(text: &str, segments: &[Segment], strict: bool) -> bool {
    if looks_like_code(text) {
        return false;
    }
    let is_word = |t: &&Token| t.low.contains(|c: char| c.is_ascii_alphabetic()) && !is_raw(&t.raw);
    let words: Vec<&Token> = segments.iter().flat_map(|(t, _)| t).filter(is_word).collect();
    let count = |f: &dyn Fn(&Token) -> bool| words.iter().filter(|t| f(t)).count();
    let function = count(&|t| is_function_word(&t.low));
    let known = count(&|t| {
        let name = dict().get(&t.low, Pos::Name).is_some();
        t.low.len() > 1 && !is_function_word(&t.low) && !name && is_known(&t.low)
    });
    let unknown = count(&|t| t.raw.starts_with(char::is_lowercase) && !is_known(&t.low));
    let filled = || segments.iter().filter(|(t, _)| !t.is_empty());
    let only_names = filled().all(|(t, _)| dict().get(&whole(t), Pos::Name).is_some());
    let has_phrase = filled().any(|(t, _)| dict().get(&whole(t), Pos::Phrase).is_some());
    let has_date = filled().any(|(t, _)| t.iter().any(|t| t.fixed.is_some()));
    let meaningful = known > 0 || function > 2 || has_phrase || has_date;
    !only_names && (!strict || unknown * 2 <= words.len()) && meaningful
}

/// 사전 항목 가운데 `order` 순서로 처음 맞는 품사의 뜻. (뜻, 손으로 고른 낱말인지)
fn meaning(key: &str, order: &[Pos]) -> Option<(&'static str, bool)> {
    let entries = dict().words.get(key)?;
    let e = order.iter().find_map(|&pos| entries.iter().find(|e| e.pos == pos))?;
    // 목적어에 붙을 조사는 뗀다 (contact → 에 문의하다 → 문의하다)
    Some((split_josa(e.ko).1, e.trusted))
}

/// `i`에서 시작하는 내용어 하나. (다음 위치, (원형, 뜻))
fn gloss_at(tokens: &[Token], i: usize) -> (usize, Option<(String, &'static str)>) {
    let t = &tokens[i];
    if t.fixed.is_some() || is_raw(&t.raw) || is_number(&t.raw) || !t.low.contains(|c: char| c.is_ascii_alphabetic()) {
        return (i + 1, None);
    }
    // 여러 낱말 구절 (sign in, signed in → sign in). 긴 것부터
    for next in (i + 2..=(i + MAX_PHRASE).min(tokens.len())).rev() {
        let rest = tokens[i + 1..next].iter().map(|t| t.low.as_str()).collect::<Vec<_>>().join(" ");
        for (lemma, _) in verb_lemmas(&t.low) {
            let key = format!("{lemma} {rest}");
            let ko = dict().words.get(key.as_str()).and_then(|e| e.first()).filter(|e| e.pos != Pos::Name);
            // "sign in to → 에 로그인하다"처럼 뒤 전치사까지 든 구절보다 짧은 구절(sign in)이 낫다
            if let Some(e) = ko.filter(|e| split_josa(e.ko).0.is_none()) {
                return (next, Some((key, e.ko)));
            }
        }
    }
    let entries = dict().words.get(t.low.as_str());
    let is_name = entries.is_some_and(|e| e.iter().any(|e| e.pos == Pos::Name));
    // 문장 가운데의 대문자 낱말은 이름일 수 있어 손으로 고른 낱말만 푼다
    let unsure_name = t.name && !entries.is_some_and(|e| e.iter().any(|e| e.trusted));
    if is_function_word(&t.low) || t.low.chars().count() < 2 || is_name || unsure_name {
        return (i + 1, None);
    }
    // 조각 첫머리의 save·contact, 조동사·to·주어 뒤의 낱말은 동사로 먼저 읽는다
    let before = i.checked_sub(1).map(|b| tokens[b].low.as_str());
    let verb_context = match before {
        None => one_of(&t.low, MOSTLY_VERBS),
        Some(b) => one_of(b, MODALS) || one_of(b, "to not please i you we they"),
    };
    use Pos::{Adj, Adverb, Noun, Verb};
    let order: &[Pos] = if verb_context { &[Verb, Noun, Adj, Adverb] } else { &[Noun, Adj, Adverb, Verb] };
    let exact = meaning(&t.low, order).map(|(ko, trusted)| (t.low.clone(), ko, trusted));
    // 원형으로 찾은 것. files는 동사 file(보관하다)보다 명사 file이 흔하다
    let nouns = noun_lemmas(&t.low).into_iter().skip(1).map(|l| (l, Noun));
    let verbs = verb_lemmas(&t.low).into_iter().skip(1).map(|(l, _)| (l, Verb));
    let lemmas: Vec<(String, &str, bool)> = nouns
        .chain(verbs)
        .filter_map(|(l, pos)| meaning(&l, &[pos]).map(|(ko, trusted)| (l, ko, trusted)))
        .collect();
    // 원형과 철자가 같은 드문 낱말(found 세우다, minutes 회의록)보다 손으로 고른 원형(find, minute)이 낫다
    let found = exact
        .clone()
        .filter(|e| e.2)
        .or_else(|| lemmas.iter().find(|l| l.2).cloned())
        .or(exact)
        .or_else(|| lemmas.into_iter().next())
        .map(|(word, ko, _)| (word, ko))
        // 비교급은 쓰인 그대로 둔다 (bigger 크다)
        .or_else(|| adjective(&t.low).map(|(_, e)| (t.low.clone(), e.ko)));
    (i + 1, found)
}

/// 영어 한 줄의 내용어를 원형과 뜻으로 늘어놓는다. 읽을 만한 낱말이 거의 없으면 None.
pub fn glosses(text: &str) -> Option<Vec<Gloss>> {
    let segments = segments(text);
    if !worth_reading(text, &segments, false) {
        return None;
    }
    let mut out: Vec<Gloss> = Vec::new();
    for (tokens, _) in &segments {
        let mut i = 0;
        while i < tokens.len() {
            let (next, found) = gloss_at(tokens, i);
            if let Some((word, meaning)) = found {
                if !out.iter().any(|g| g.word == word) {
                    out.push(Gloss { word, meaning: meaning.to_string() });
                }
            }
            i = next;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// 영어 한 줄의 한국어 풀이. 아는 낱말이 거의 없으면(주소, 코드, 제품 이름) None.
#[cfg(test)]
pub(crate) fn translate(text: &str) -> Option<String> {
    let segments = segments(text);
    if !worth_reading(text, &segments, true) {
        return None;
    }
    let mut out = String::new();
    for (tokens, mark) in &segments {
        if !tokens.is_empty() {
            if !out.is_empty() && !out.ends_with([' ', '(']) {
                out.push(' ');
            }
            out += &translate_segment(tokens, mark);
        }
        out += mark;
    }
    Some(out.replace("  ", " ").trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CASES: &str = include_str!("../tests/en_ko_cases.txt");

    #[test]
    fn test_cases() {
        let (mut passed, mut failed) = (0, Vec::new());
        for line in CASES.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
            let (en, ko) = line.split_once(" => ").expect("'영어 => 한국어' 형식이어야 한다");
            let actual = translate(&normalize(en.trim())).unwrap_or_else(|| "(없음)".into());
            if actual == ko.trim() {
                passed += 1;
            } else {
                failed.push(format!("  {en}\n    expect: {ko}\n    actual: {actual}"));
            }
        }
        println!("en_ko: {passed} passed / {} failed", failed.len());
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    #[test]
    fn test_gloss_cases() {
        let glosses = |en: &str| glosses(&normalize(en.trim()));
        crate::ja_ko::tests::check_gloss_cases(include_str!("../tests/en_gloss_cases.txt"), "en_gloss", glosses);
    }

    #[test]
    fn test_is_english() {
        for text in ["Save changes", "OK", "口 Select all", "Connect to the se「ve「", "Remove をom favorites", "げ you did not request this"] {
            assert!(is_english(text), "{text}");
        }
        for text in ["利用上限", "Claude Proプランの利用", "Windowsを更新", "PC版", "123", ""] {
            assert!(!is_english(text), "{text}");
        }
    }

    /// 아무 글이나 넣어 본다: EN_KO_FILE=글.txt cargo test try_file -- --ignored --nocapture
    #[test]
    #[ignore]
    fn try_file() {
        let path = std::env::var("EN_KO_FILE").expect("EN_KO_FILE");
        for line in std::fs::read_to_string(path).unwrap().lines() {
            let text = normalize(line);
            let ko = translate(&text).unwrap_or_else(|| "(없음)".into());
            println!("{line}\t{}\t{ko}", legibility(&text));
        }
    }
}
