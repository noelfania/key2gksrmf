// 일본어 → 한국어 낱말 풀이 모듈 (Win32 비의존)
//
// 문장을 이해하는 번역이 아니라, 어순이 비슷한 점을 이용해 낱말을 차례로 옮긴다.
// 낱말을 찾는 순서: 보충 사전(ja_extra.tsv) → 낱말 사전(ja_words.tsv, 활용형은 기본형으로 되돌려 찾음)
//   → 한자는 한자음, 가타카나는 한글 표기 → 그래도 없으면 원문 그대로

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::korean::{self, Verb};

const WORDS: &str = include_str!("../assets/dict/ja_words.tsv");
const EXTRA: &str = include_str!("../assets/dict/ja_extra.tsv");
const HANJA: &str = include_str!("../assets/dict/ja_hanja.tsv");

// 가장 긴 표제어의 글자 수
const MAX_WORD: usize = 14;
// 활용하지 않는 부분(어간)의 최대 글자 수
const MAX_STEM: usize = 10;

// ---------- 사전 ----------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pos {
    Noun,
    Verb,
    /// い형용사
    AdjI,
    /// な형용사 (뜻은 기본형)
    AdjNa,
    /// 그대로 쓰는 문구
    Phrase,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    pos: Pos,
    ko: &'static str,
    /// 손으로 고른 보충 사전의 낱말
    trusted: bool,
}

struct Dict {
    words: HashMap<&'static str, Entry>,
    hanja: HashMap<char, char>,
}

impl Dict {
    fn load() -> Dict {
        let mut words = HashMap::new();
        for (source, trusted) in [(WORDS, false), (EXTRA, true)] {
            for line in source.lines().filter(|l| !l.starts_with('#')) {
                let mut cells = line.split('\t');
                let (Some(ja), Some(kind), Some(ko)) = (cells.next(), cells.next(), cells.next()) else {
                    continue;
                };
                let pos = match kind {
                    "v" => Pos::Verb,
                    "a" => Pos::AdjI,
                    "d" => Pos::AdjNa,
                    "p" => Pos::Phrase,
                    _ => Pos::Noun,
                };
                words.insert(ja, Entry { pos, ko, trusted });
            }
        }
        let mut hanja = HashMap::new();
        for line in HANJA.lines() {
            if let Some((reading, chars)) = line.split_once('\t') {
                if let Some(reading) = reading.chars().next() {
                    hanja.extend(chars.chars().map(|c| (c, reading)));
                }
            }
        }
        Dict { words, hanja }
    }

    fn verb(&self, ja: &str) -> Option<Verb> {
        let entry = self.words.get(ja).filter(|e| e.pos == Pos::Verb)?;
        Some(Verb::new(entry.ko, false))
    }
}

fn dict() -> &'static Dict {
    static DICT: OnceLock<Dict> = OnceLock::new();
    DICT.get_or_init(Dict::load)
}

// ---------- 글자 종류 ----------

fn is_kanji(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '々')
}

fn is_hiragana(c: char) -> bool {
    matches!(c, 'ぁ'..='ゖ')
}

fn is_katakana(c: char) -> bool {
    matches!(c, 'ァ'..='ヺ' | 'ー')
}

fn is_japanese(c: char) -> bool {
    is_kanji(c) || is_hiragana(c) || is_katakana(c)
}

fn run_len(text: &[char], f: impl Fn(char) -> bool) -> usize {
    text.iter().take_while(|&&c| f(c)).count()
}

fn starts_with(text: &[char], prefix: &str) -> bool {
    let mut i = 0;
    prefix.chars().all(|c| {
        i += 1;
        text.get(i - 1) == Some(&c)
    })
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// 전각 영문·숫자를 반각으로 바꾸고, OCR이 자주 헷갈리는 글자를 앞뒤를 보고 바로잡는다.
pub fn normalize(text: &str) -> String {
    let mut chars: Vec<char> = text
        .trim()
        .chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '\u{3000}' => ' ',
            _ => c,
        })
        .collect();
    for i in 0..chars.len() {
        let is_kata = |j: Option<usize>| j.and_then(|j| chars.get(j)).is_some_and(|&c| is_katakana(c));
        let (before, after) = (is_kata(i.checked_sub(1)), is_kata(Some(i + 1)));
        let previous = i.checked_sub(1).map_or(' ', |j| chars[j]);
        let next = chars.get(i + 1).copied();
        let next_is_kana = next.is_none_or(|c| !is_katakana(c));
        let fixed = match chars[i] {
            // 時問·日問이라는 말은 없다
            '問' if "時日週分秒年".contains(previous) && i > 1 && chars[i - 2].is_ascii_digit() => '間',
            'リ' if is_hiragana(previous) && next_is_kana => 'り',
            '「' if previous.is_ascii_alphabetic() => 'r',
            'て' if previous == 'ま' && next.is_some_and(|c| c.is_ascii_digit()) => 'で',
            'て' if next == Some('す') && chars.get(i + 2).is_none_or(|&c| c == '。') => 'で',
            '一' | '-' | '―' | '—' if before => 'ー',
            '力' if before || after => 'カ',
            '口' if before || after => 'ロ',
            '二' if before && after => 'ニ',
            '夕' if before || after => 'タ',
            '工' if before || after => 'エ',
            '卜' if before || after => 'ト',
            '八' if before && after => 'ハ',
            'へ' if before && after => 'ヘ',
            c => c,
        };
        chars[i] = fixed;
    }
    // 일본어 사이의 공백은 뜻이 없다
    let keep = |i: usize| {
        chars[i] != ' ' || i == 0 || !is_japanese(chars[i - 1]) || !chars.get(i + 1).is_some_and(|&c| is_japanese(c))
    };
    let mut out = String::new();
    for i in (0..chars.len()).filter(|&i| keep(i)) {
        // "fo「Excel" → "for Excel": 괄호로 잘못 읽은 r 뒤에서 빠진 띄어쓰기
        if i > 0 && chars[i - 1] == 'r' && chars[i].is_ascii_uppercase() && out.ends_with('r') {
            out.push(' ');
        }
        out.push(chars[i]);
    }
    out
}

// ---------- 활용 되돌리기 ----------

/// 어미가 붙는 자리
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Conn {
    /// 연용형 (使い-)
    Masu,
    /// 음편형 (使っ-, 読ん-)
    Te,
    /// 미연형 (使わ-)
    Nai,
    /// 가정형 (使え-)
    Ba,
    /// 의지형 (使お-)
    Will,
    /// 종지·연체형
    Dict,
    /// い형용사 어간
    AdjI,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Neg,
    Progress,
    Want,
    Can,
    Done,
    Try,
    Give,
    Easy,
    Hard,
    Must,
    Forbid,
    May,
    Need,
    ComeTo,
    /// -한 적이 있다
    Once,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// 문장 끝이거나 뒤의 명사를 꾸민다. 뒤에 ので·と 같은 말이 더 붙을 수 있다
    Open { past: bool, polite: bool },
    /// 어간 + 글자 (고, 도록)
    Stem(&'static str),
    /// '으'가 필요한 어미 (면, 면서)
    OpenStem(&'static str),
    /// -아/어 + 글자
    Infinitive(&'static str),
    Request,
    Propose,
    /// -ㄹ + 글자
    Future(&'static str),
    /// -ㄹ + 명사 (조사가 붙을 수 있다)
    FutureNoun(&'static str),
    /// 중지형: 뒤가 쉼표면 "-고", 아니면 명사처럼 "-ㅁ"
    Bare,
    /// -ㅁ으로써
    Nominal(&'static str),
}

const PLAIN: End = End::Open { past: false, polite: false };
const PAST: End = End::Open { past: true, polite: false };
const POLITE: End = End::Open { past: false, polite: true };
const POLITE_PAST: End = End::Open { past: true, polite: true };

type Aux = (Conn, &'static str, &'static [Step], End);

// 같은 자리에서는 긴 어미가 이기므로 순서는 상관없다
const AUX: &[Aux] = &[
    (Conn::Masu, "ます", &[], POLITE),
    (Conn::Masu, "ました", &[], POLITE_PAST),
    (Conn::Masu, "ません", &[Step::Neg], POLITE),
    (Conn::Masu, "ませんでした", &[Step::Neg], POLITE_PAST),
    (Conn::Masu, "ましょう", &[], End::Propose),
    (Conn::Masu, "まして", &[], End::Stem("고")),
    (Conn::Masu, "ますと", &[], End::OpenStem("면")),
    (Conn::Masu, "たい", &[Step::Want], PLAIN),
    (Conn::Masu, "たいです", &[Step::Want], POLITE),
    (Conn::Masu, "たかった", &[Step::Want], PAST),
    (Conn::Masu, "たくない", &[Step::Want, Step::Neg], PLAIN),
    (Conn::Masu, "ながら", &[], End::OpenStem("면서")),
    (Conn::Masu, "つつ", &[], End::OpenStem("면서")),
    (Conn::Masu, "なさい", &[], End::Request),
    (Conn::Masu, "ください", &[], End::Request),
    (Conn::Masu, "やすい", &[Step::Easy], PLAIN),
    (Conn::Masu, "やすく", &[Step::Easy], End::Stem("게")),
    (Conn::Masu, "にくい", &[Step::Hard], PLAIN),
    (Conn::Masu, "", &[], End::Bare),
    (Conn::Te, "て", &[], End::Stem("고")),
    (Conn::Te, "てから", &[], End::Stem("고 나서")),
    (Conn::Te, "ても", &[], End::Infinitive("도")),
    (Conn::Te, "ている", &[Step::Progress], PLAIN),
    (Conn::Te, "ています", &[Step::Progress], POLITE),
    (Conn::Te, "ていました", &[Step::Progress], POLITE_PAST),
    (Conn::Te, "ていた", &[Step::Progress], PAST),
    (Conn::Te, "ていて", &[Step::Progress], End::Stem("고")),
    (Conn::Te, "ていない", &[Step::Neg], PAST),
    (Conn::Te, "ていません", &[Step::Neg], POLITE_PAST),
    (Conn::Te, "ておらず", &[Step::Progress, Step::Neg], End::Stem("고")),
    (Conn::Te, "ております", &[Step::Progress], POLITE),
    (Conn::Te, "てある", &[Step::Progress], PLAIN),
    (Conn::Te, "てあります", &[Step::Progress], POLITE),
    (Conn::Te, "てください", &[], End::Request),
    (Conn::Te, "て下さい", &[], End::Request),
    (Conn::Te, "てみてください", &[Step::Try], End::Request),
    (Conn::Te, "てみる", &[Step::Try], PLAIN),
    (Conn::Te, "てみます", &[Step::Try], POLITE),
    (Conn::Te, "てみましょう", &[Step::Try], End::Propose),
    (Conn::Te, "ておく", &[], PLAIN),
    (Conn::Te, "ておきます", &[], POLITE),
    (Conn::Te, "てしまう", &[Step::Done], PLAIN),
    (Conn::Te, "てしまいます", &[Step::Done], POLITE),
    (Conn::Te, "てしまった", &[Step::Done], PAST),
    (Conn::Te, "てしまいました", &[Step::Done], POLITE_PAST),
    (Conn::Te, "てくれる", &[Step::Give], PLAIN),
    (Conn::Te, "てくれます", &[Step::Give], POLITE),
    (Conn::Te, "てくれた", &[Step::Give], PAST),
    (Conn::Te, "てきた", &[], PAST),
    (Conn::Te, "てきました", &[], POLITE_PAST),
    (Conn::Te, "ていく", &[], PLAIN),
    (Conn::Te, "ていきます", &[], POLITE),
    (Conn::Te, "てはいけない", &[Step::Forbid], PLAIN),
    (Conn::Te, "てはいけません", &[Step::Forbid], POLITE),
    (Conn::Te, "てはなりません", &[Step::Forbid], POLITE),
    (Conn::Te, "てもいい", &[Step::May], PLAIN),
    (Conn::Te, "てもいいです", &[Step::May], POLITE),
    (Conn::Te, "ても構いません", &[Step::May], POLITE),
    (Conn::Te, "た", &[], PAST),
    (Conn::Te, "たことがある", &[Step::Once], PLAIN),
    (Conn::Te, "たことがあります", &[Step::Once], POLITE),
    (Conn::Te, "たことがありません", &[Step::Once, Step::Neg], POLITE),
    (Conn::Te, "たことがない", &[Step::Once, Step::Neg], PLAIN),
    (Conn::Te, "たら", &[], End::OpenStem("면")),
    (Conn::Te, "たり", &[], End::Stem("거나")),
    (Conn::Nai, "ない", &[Step::Neg], PLAIN),
    (Conn::Nai, "なかった", &[Step::Neg], PAST),
    (Conn::Nai, "なくて", &[Step::Neg], End::Stem("고")),
    (Conn::Nai, "ないで", &[Step::Neg], End::Stem("고")),
    (Conn::Nai, "ないでください", &[], End::Stem("지 마세요")),
    (Conn::Nai, "ずに", &[Step::Neg], End::Stem("고")),
    (Conn::Nai, "ず", &[Step::Neg], End::Stem("고")),
    (Conn::Nai, "なくても", &[Step::Neg], End::Infinitive("도")),
    (Conn::Nai, "なければ", &[Step::Neg], End::OpenStem("면")),
    (Conn::Nai, "なければならない", &[Step::Must], PLAIN),
    (Conn::Nai, "なければなりません", &[Step::Must], POLITE),
    (Conn::Nai, "ないといけません", &[Step::Must], POLITE),
    (Conn::Nai, "なくなる", &[Step::Neg, Step::ComeTo], PLAIN),
    (Conn::Nai, "なくなります", &[Step::Neg, Step::ComeTo], POLITE),
    (Conn::Nai, "なくなりました", &[Step::Neg, Step::ComeTo], POLITE_PAST),
    (Conn::Ba, "ば", &[], End::OpenStem("면")),
    (Conn::Will, "う", &[], End::Propose),
    (Conn::Dict, "", &[], PLAIN),
    (Conn::Dict, "なら", &[], End::OpenStem("면")),
    (Conn::Dict, "には", &[], End::OpenStem("려면")),
    (Conn::Dict, "ため", &[], End::Stem("기 위해")),
    (Conn::Dict, "ために", &[], End::Stem("기 위해")),
    (Conn::Dict, "ための", &[], End::Stem("기 위한")),
    (Conn::Dict, "前に", &[], End::Stem("기 전에")),
    (Conn::Dict, "まで", &[], End::Future(" 때까지")),
    (Conn::Dict, "ように", &[], End::Stem("도록")),
    (Conn::Dict, "ようになる", &[Step::ComeTo], PLAIN),
    (Conn::Dict, "ようになります", &[Step::ComeTo], POLITE),
    (Conn::Dict, "ようになりました", &[Step::ComeTo], POLITE_PAST),
    (Conn::Dict, "ことで", &[], End::Nominal("으로써")),
    (Conn::Dict, "ことにより", &[], End::Nominal("으로써")),
    (Conn::Dict, "ことができる", &[Step::Can], PLAIN),
    (Conn::Dict, "ことができます", &[Step::Can], POLITE),
    (Conn::Dict, "ことができました", &[Step::Can], POLITE_PAST),
    (Conn::Dict, "ことができません", &[Step::Can, Step::Neg], POLITE),
    (Conn::Dict, "ことができませんでした", &[Step::Can, Step::Neg], POLITE_PAST),
    (Conn::Dict, "ことができなかった", &[Step::Can, Step::Neg], PAST),
    (Conn::Dict, "ことができない", &[Step::Can, Step::Neg], PLAIN),
    (Conn::Dict, "ことはできません", &[Step::Can, Step::Neg], POLITE),
    (Conn::Dict, "ことが可能です", &[Step::Can], POLITE),
    (Conn::Dict, "ことも可能です", &[Step::Can], POLITE),
    (Conn::Dict, "ことがあります", &[], End::Future(" 때가 있습니다")),
    (Conn::Dict, "場合があります", &[], End::Future(" 수 있습니다")),
    (Conn::Dict, "予定", &[], End::FutureNoun(" 예정")),
    (Conn::Dict, "つもり", &[], End::FutureNoun(" 생각")),
    (Conn::Dict, "可能性", &[], End::FutureNoun(" 가능성")),
    (Conn::Dict, "必要がある", &[Step::Need], PLAIN),
    (Conn::Dict, "必要があります", &[Step::Need], POLITE),
    (Conn::Dict, "必要はありません", &[Step::Need, Step::Neg], POLITE),
    (Conn::AdjI, "い", &[], PLAIN),
    (Conn::AdjI, "いです", &[], POLITE),
    (Conn::AdjI, "かった", &[], PAST),
    (Conn::AdjI, "かったです", &[], POLITE_PAST),
    (Conn::AdjI, "くない", &[Step::Neg], PLAIN),
    (Conn::AdjI, "くないです", &[Step::Neg], POLITE),
    (Conn::AdjI, "くありません", &[Step::Neg], POLITE),
    (Conn::AdjI, "くて", &[], End::Stem("고")),
    (Conn::AdjI, "ければ", &[], End::OpenStem("면")),
    (Conn::AdjI, "く", &[], End::Stem("게")),
];

const KANA_A: &str = "わかがさざただなばぱまら";
const KANA_I: &str = "いきぎしじちぢにびぴみり";
const KANA_U: &str = "うくぐすずつづぬぶぷむる";
const KANA_E: &str = "えけげせぜてでねべぺめれ";
const KANA_O: &str = "おこごそぞとどのぼぽもろ";

/// 어간 끝 글자를 う단으로 되돌린 꼴 (使い → 使う)
fn godan(stem: &[char], row: &str) -> Option<String> {
    let (&last, body) = stem.split_last()?;
    let u = KANA_U.chars().nth(row.chars().position(|c| c == last)?)?;
    Some(body.iter().chain([&u]).collect())
}

/// 활용한 어간에서 있을 수 있는 기본형들
fn bases(stem: &[char], conn: Conn, voiced: bool) -> Vec<String> {
    let text: String = stem.iter().collect();
    let Some((&last, body)) = stem.split_last() else { return Vec::new() };
    let body: String = body.iter().collect();
    let with = |tail: &str| format!("{body}{tail}");
    let mut out = Vec::new();
    match conn {
        Conn::Dict => out.push(text),
        Conn::AdjI => out.push(text + "い"),
        Conn::Will if last == 'よ' => {
            // 見よう, しよう
            out.push(with("る"));
            if body.ends_with('し') {
                out.push(format!("{}する", body.trim_end_matches('し')));
            }
        }
        Conn::Will => out.extend(godan(stem, KANA_O)),
        Conn::Ba => out.extend(godan(stem, KANA_E)),
        Conn::Te if voiced => match last {
            'ん' => out.extend(["む", "ぶ", "ぬ"].map(with)),
            'い' => out.push(with("ぐ")),
            _ => {}
        },
        Conn::Masu | Conn::Nai | Conn::Te => {
            match (conn, last) {
                (Conn::Te, 'っ') => out.extend(["う", "つ", "る", "く"].map(with)),
                (Conn::Te, 'い') => out.push(with("く")),
                (Conn::Masu, _) => out.extend(godan(stem, KANA_I)),
                (Conn::Nai, _) => out.extend(godan(stem, KANA_A)),
                _ => {}
            }
            if last == 'し' {
                out.push(with("す"));
                out.push(with("する"));
            }
            if last == 'き' {
                out.push(with("くる"));
            }
            out.push(text + "る");
        }
    }
    out
}

/// 사전에 없는 수동·가능·사역형을 원래 동사에서 만든다 (使われる, 使える, 見られる).
fn voiced_verb(base: &str, find: &dyn Fn(&str) -> Option<Verb>) -> Option<(Verb, String)> {
    // 찾은 원래 동사의 기본형도 돌려준다
    let find = |b: &str| find(b).map(|v| (v, b.to_string()));
    let chars: Vec<char> = base.chars().collect();
    let (&last, stem) = chars.split_last()?;
    if last != 'る' || stem.len() < 2 {
        return None;
    }
    let text: String = stem.iter().collect();
    let ichidan = |tail: &str| text.strip_suffix(tail).and_then(|s| find(&format!("{s}る")));
    let before = &stem[..stem.len() - 1];
    let from_a = || godan(before, KANA_A).and_then(|b| find(&b));
    ichidan("られ")
        .or_else(|| text.ends_with('れ').then(from_a).flatten())
        .map(|(v, b)| (v.passive(), b))
        .or_else(|| {
            ichidan("させ")
                .or_else(|| text.ends_with('せ').then(from_a).flatten())
                .map(|(v, b)| (v.with_auxiliary("게 하"), b))
        })
        .or_else(|| godan(stem, KANA_E).and_then(|b| find(&b)).map(|(v, b)| (v.can(), b)))
}

fn apply(verb: Verb, steps: &[Step]) -> Verb {
    steps.iter().fold(verb, |v, step| match step {
        Step::Neg => v.negative(),
        Step::Progress => v.progressive(),
        Step::Want => v.want(),
        Step::Can => v.can(),
        Step::Done => v.with_infinitive(" 버리"),
        Step::Try => v.with_infinitive(" 보"),
        Step::Give => v.with_infinitive(" 주"),
        Step::Easy => v.with_auxiliary("기 쉽"),
        Step::Hard => v.with_auxiliary("기 어렵"),
        Step::Must => v.with_infinitive("야 하"),
        Step::Forbid => v.forbidden(),
        Step::May => v.with_infinitive("도 되"),
        Step::Need => v.with_future(" 필요가 있"),
        Step::ComeTo => v.with_auxiliary("게 되"),
        Step::Once => v.experienced(),
    })
}

/// 다음에 올 말을 해석하는 데 쓰는 직전 상태
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prev {
    Start,
    /// 조사가 붙을 수 있다. `suru`면 する도 붙는다
    Noun { suru: bool },
    /// 명사를 꾸미는 중
    Modifier,
    /// 조사나 끝난 말 뒤
    Other,
    /// 옮기지 못한 원문 뒤
    Raw,
}

#[derive(Debug, Clone)]
struct Match {
    /// 원문에서 쓴 글자 수
    len: usize,
    ko: String,
    prev: Prev,
    trusted: bool,
    /// 다른 해석이 없을 때만 쓴다
    weak: bool,
    /// 낱말 풀이에 늘어놓을 (기본형 원문, 사전 뜻). 조사·する처럼 붙는 말은 없다
    head: Option<(String, String)>,
    /// 사전에 없어 한자음이나 가타카나 소리로 짐작해 읽었다
    guessed: bool,
}

/// 사전에 그대로 있는 낱말의 풀이
fn head_of(word: &str) -> Option<(String, String)> {
    dict().words.get(word).map(|e| (word.to_string(), e.ko.to_string()))
}

fn is_sentence_end(rest: &[char]) -> bool {
    match rest.first() {
        None => true,
        Some(&c) => !is_japanese(c) && !c.is_ascii_alphanumeric() && !"「『(\"'".contains(c),
    }
}

/// 활용이 끝난 자리(`rest`)에 붙는 말까지 보고 한국어 꼴을 정한다. (더 쓴 글자 수, 한국어, 상태)
fn finish(verb: &Verb, end: End, steps: &[Step], rest: &[char]) -> (usize, String, Prev) {
    let other = |s: String| (0, s, Prev::Other);
    let (past, polite) = match end {
        End::Open { past, polite } => (past, polite),
        End::Stem(s) => return other(verb.attach(s)),
        End::OpenStem(s) => return other(verb.attach_open(s)),
        End::Infinitive(s) => return other(verb.infinitive() + s),
        End::Request => return other(verb.request()),
        End::Propose => return other(verb.propose()),
        End::Future(s) => return other(verb.future() + s),
        End::FutureNoun(s) => return (0, verb.future() + s, Prev::Noun { suru: false }),
        End::Nominal(s) => return other(verb.nominal() + s),
        End::Bare if rest.first() == Some(&'、') => return other(verb.attach("고")),
        End::Bare => return (0, verb.nominal(), Prev::Noun { suru: false }),
    };
    let sentence = || if polite { verb.polite(past) } else { verb.plain(past) };
    let is = |s: &str| starts_with(rest, s);
    for tail in ["けれども", "けれど", "けど", "ものの", "が"] {
        if is(tail) {
            let ko = if polite { sentence() + "만" } else { verb.but(past) };
            return (char_len(tail), ko, Prev::Other);
        }
    }
    let purpose = !past && steps.is_empty();
    for tail in ["ので", "から", "ために", "ため"] {
        if is(tail) && !(purpose && tail.starts_with("ため")) {
            return (char_len(tail), verb.since(past), Prev::Other);
        }
    }
    for (tail, ko) in [("でしょう", " 것입니다"), ("だろう", " 것이다")] {
        if is(tail) {
            return (char_len(tail), verb.future() + ko, Prev::Other);
        }
    }
    if is("か") && polite {
        let ko = sentence();
        return (1, format!("{}까", ko.strip_suffix('다').unwrap_or(&ko)), Prev::Other);
    }
    for tail in ["かどうか", "か"] {
        if is(tail) && !polite {
            return (char_len(tail), verb.attributive(past) + "지", Prev::Noun { suru: false });
        }
    }
    if is("と") && !is("とき") && !is("ところ") {
        // 인용("~と思う")이 아니면 조건이다
        let quote = rest.get(1).is_some_and(|c| "思言考い伝書の感".contains(*c)) || polite || past;
        return if quote {
            (1, verb.plain(past) + "고", Prev::Other)
        } else {
            (1, verb.attach_open("면"), Prev::Other)
        };
    }
    // 문장 끝의 よ·ね는 말투일 뿐이라 옮기지 않는다
    let mood = run_len(rest, |c| "よねぞ".contains(c));
    if mood > 0 && is_sentence_end(&rest[mood..]) {
        return (mood, sentence(), Prev::Other);
    }
    if polite || is_sentence_end(rest) {
        return other(sentence());
    }
    (0, verb.attributive(past), Prev::Modifier)
}

/// `text` 앞부분을 활용한 용언으로 읽는다. 기본형의 뜻은 `find`로 찾는다.
fn inflected(text: &[char], adjective: bool, find: &dyn Fn(&str) -> Option<Verb>) -> Option<Match> {
    let mut best: Option<Match> = None;
    for n in 1..=text.len().min(MAX_STEM) {
        let stem = &text[..n];
        if !is_japanese(stem[n - 1]) {
            break;
        }
        for &(conn, tail, steps, end) in AUX {
            if (conn == Conn::AdjI) != adjective {
                continue;
            }
            let after = &text[n..];
            let voiced = conn == Conn::Te
                && after.first().is_some_and(|&c| c == 'で' || c == 'だ')
                && matches!(stem[n - 1], 'ん' | 'い');
            let matches = if voiced {
                // 読んで, 泳いだ: て·た가 で·だ로 바뀐다
                tail.chars().next().is_some_and(|c| after[0] == if c == 'て' { 'で' } else { 'だ' })
                    && starts_with(&after[1..], &tail[tail.chars().next().map_or(0, char::len_utf8)..])
            } else {
                starts_with(after, tail)
            };
            let len = n + char_len(tail);
            // 한자만으로는 용언의 중지형으로 보지 않는다 (下落의 下)
            let matches = matches && (end != End::Bare || is_hiragana(stem[n - 1]));
            if !matches || best.as_ref().is_some_and(|b| b.len > len) {
                continue;
            }
            let found = bases(stem, conn, voiced).iter().find_map(|b| {
                find(b)
                    .map(|v| (v, b.clone()))
                    .or_else(|| if adjective { None } else { voiced_verb(b, find) })
            });
            let Some((verb, base)) = found else { continue };
            let verb = apply(verb, steps);
            let (more, ko, prev) = finish(&verb, end, steps, &text[len..]);
            let weak = end == End::Bare;
            let len = len + more;
            let better = match &best {
                None => true,
                Some(b) => len > b.len || (len == b.len && b.weak && !weak),
            };
            if better {
                best = Some(Match { len, ko, prev, trusted: true, weak, head: head_of(&base), guessed: false });
            }
        }
    }
    best
}

// ---------- 낱말 찾기 ----------

/// 두음법칙: 낱말 첫머리의 ㄴ·ㄹ을 바꾼다 (리용 → 이용, 로동 → 노동).
fn initial_sound(reading: &str) -> String {
    let Some(first) = reading.chars().next() else { return String::new() };
    let changed = match first {
        '녀' => '여',
        '뇨' => '요',
        '뉴' => '유',
        '니' => '이',
        '량' => '양',
        '려' => '여',
        '력' => '역',
        '련' => '연',
        '렬' => '열',
        '렴' => '염',
        '렵' => '엽',
        '령' => '영',
        '례' => '예',
        '로' => '노',
        '록' => '녹',
        '론' => '논',
        '롱' => '농',
        '뢰' => '뇌',
        '료' => '요',
        '룡' => '용',
        '루' => '누',
        '류' => '유',
        '륙' => '육',
        '륜' => '윤',
        '률' => '율',
        '륭' => '융',
        '릉' => '능',
        '리' => '이',
        '린' => '인',
        '림' => '임',
        '립' => '입',
        '라' => '나',
        '락' => '낙',
        '란' => '난',
        '람' => '남',
        '랑' => '낭',
        '래' => '내',
        '랭' => '냉',
        '략' => '약',
        c => c,
    };
    std::iter::once(changed).chain(reading.chars().skip(1)).collect()
}

/// 한자를 한자음으로 읽는다. 음을 모르는 글자가 있으면 None.
fn hanja_reading(kanji: &[char]) -> Option<String> {
    let mut reading = String::new();
    for (i, &c) in kanji.iter().enumerate() {
        let c = if c == '々' && i > 0 { kanji[i - 1] } else { c };
        reading.push(*dict().hanja.get(&c)?);
    }
    Some(reading)
}

/// 가타카나 외래어를 한글로 적는다 (リセット → 리셋).
fn katakana_to_hangul(text: &str) -> String {
    const PAIRS: &[(&str, &str)] = &[
        ("ウィ", "위"), ("ウェ", "웨"), ("ウォ", "워"), ("ヴァ", "바"), ("ヴィ", "비"), ("ヴェ", "베"),
        ("ヴォ", "보"), ("ファ", "파"), ("フィ", "피"), ("フェ", "페"), ("フォ", "포"), ("ティ", "티"),
        ("ディ", "디"), ("デュ", "듀"), ("トゥ", "투"), ("ドゥ", "두"), ("チェ", "체"), ("シェ", "셰"),
        ("ジェ", "제"), ("ツァ", "차"), ("キャ", "캬"), ("キュ", "큐"), ("キョ", "쿄"), ("シャ", "샤"),
        ("シュ", "슈"), ("ショ", "쇼"), ("チャ", "차"), ("チュ", "추"), ("チョ", "초"), ("ニャ", "냐"),
        ("ニュ", "뉴"), ("ニョ", "뇨"), ("ヒャ", "햐"), ("ヒュ", "휴"), ("ヒョ", "효"), ("ミャ", "먀"),
        ("ミュ", "뮤"), ("ミョ", "묘"), ("リャ", "랴"), ("リュ", "류"), ("リョ", "료"), ("ギャ", "갸"),
        ("ギュ", "규"), ("ギョ", "교"), ("ジャ", "자"), ("ジュ", "주"), ("ジョ", "조"), ("ビャ", "뱌"),
        ("ビュ", "뷰"), ("ビョ", "뵤"), ("ピャ", "퍄"), ("ピュ", "퓨"), ("ピョ", "표"), ("ア", "아"),
        ("イ", "이"), ("ウ", "우"), ("エ", "에"), ("オ", "오"), ("カ", "카"), ("キ", "키"), ("ク", "크"),
        ("ケ", "케"), ("コ", "코"), ("サ", "사"), ("シ", "시"), ("ス", "스"), ("セ", "세"), ("ソ", "소"),
        ("タ", "타"), ("チ", "치"), ("ツ", "츠"), ("テ", "테"), ("ト", "트"), ("ナ", "나"), ("ニ", "니"),
        ("ヌ", "누"), ("ネ", "네"), ("ノ", "노"), ("ハ", "하"), ("ヒ", "히"), ("フ", "프"), ("ヘ", "헤"),
        ("ホ", "호"), ("マ", "마"), ("ミ", "미"), ("ム", "무"), ("メ", "메"), ("モ", "모"), ("ヤ", "야"),
        ("ユ", "유"), ("ヨ", "요"), ("ラ", "라"), ("リ", "리"), ("ル", "루"), ("レ", "레"), ("ロ", "로"),
        ("ワ", "와"), ("ヲ", "오"), ("ガ", "가"), ("ギ", "기"), ("グ", "그"), ("ゲ", "게"), ("ゴ", "고"),
        ("ザ", "자"), ("ジ", "지"), ("ズ", "즈"), ("ゼ", "제"), ("ゾ", "조"), ("ダ", "다"), ("ヂ", "지"),
        ("ヅ", "즈"), ("デ", "데"), ("ド", "드"), ("バ", "바"), ("ビ", "비"), ("ブ", "브"), ("ベ", "베"),
        ("ボ", "보"), ("パ", "파"), ("ピ", "피"), ("プ", "프"), ("ペ", "페"), ("ポ", "포"), ("ヴ", "브"),
        ("ァ", "아"), ("ィ", "이"), ("ゥ", "우"), ("ェ", "에"), ("ォ", "오"), ("ャ", "야"), ("ュ", "유"),
        ("ョ", "요"),
    ];
    const BATCHIM_K: u32 = 1;
    const BATCHIM_N: u32 = 4;
    const BATCHIM_P: u32 = 17;
    const BATCHIM_S: u32 = 19;
    const BATCHIM_NG: u32 = 21;
    // 앞 글자에 받침을 붙인다
    let close = |out: &mut String, tail: u32| match out.pop() {
        Some(c) if korean::is_hangul(c) && (c as u32 - 0xAC00) % 28 == 0 => {
            out.push(char::from_u32(c as u32 + tail).unwrap_or(c));
            true
        }
        Some(c) => {
            out.push(c);
            false
        }
        None => false,
    };
    let mut out = String::new();
    let mut rest = text;
    'next: while let Some(c) = rest.chars().next() {
        // 촉음 뒤의 ク·プ·ト는 받침이 된다 (リセット → 리셋)
        for (ja, tail) in [("ック", BATCHIM_K), ("ップ", BATCHIM_P), ("ット", BATCHIM_S), ("ッ", BATCHIM_S), ("ング", BATCHIM_NG), ("ン", BATCHIM_N)] {
            if let Some(after) = rest.strip_prefix(ja) {
                if close(&mut out, tail) {
                    rest = after;
                    continue 'next;
                }
            }
        }
        if let Some((ja, ko)) = PAIRS.iter().find(|(ja, _)| rest.starts_with(ja)) {
            out.push_str(ko);
            rest = &rest[ja.len()..];
        } else {
            // 장음 부호는 적지 않는다
            if c != 'ー' {
                out.push(c);
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

fn noun(text: &[char], len: usize, ko: String, trusted: bool) -> Match {
    let head = Some((text[..len].iter().collect(), ko.clone()));
    // 사전 낱말로 나뉜 가타카나만 trusted다. 나머지는 한자음·소리로 짐작한 것
    Match { len, ko, prev: Prev::Noun { suru: true }, trusted, weak: false, head, guessed: !trusted }
}

/// 가타카나 덩어리: 아는 낱말로 빈틈없이 나뉘면 그 뜻, 아니면 소리를 적는다.
fn katakana_word(text: &[char]) -> Match {
    let len = run_len(text, is_katakana);
    let run = &text[..len];
    let mut parts = Vec::new();
    let mut i = 0;
    while i < len {
        let found = (1..=len - i).rev().find_map(|n| {
            let word: String = run[i..i + n].iter().collect();
            // 긴 덩어리를 두 글자짜리 낱말로 잘게 쪼개지 않는다
            let entry = dict().words.get(word.as_str()).filter(|e| n == len || n > 2 || (e.trusted && n > 1))?;
            Some((n, entry.ko.to_string()))
        });
        let Some((n, ko)) = found else {
            let word: String = run.iter().collect();
            let mut m = noun(text, len, katakana_to_hangul(&word), false);
            // 외래어는 소리대로 적어도 뜻이 통한다. 잘못 읽은 글자는 ガフ처럼 짧다
            m.guessed = len <= 2;
            return m;
        };
        parts.push(ko);
        i += n;
    }
    noun(text, len, parts.join(" "), true)
}

/// な형용사 뒤에 붙는 말까지 읽는다.
fn na_adjective(base: &str, rest: &[char]) -> (usize, String, Prev) {
    let verb = Verb::new(base, true);
    let become_verb = |b: &str| (b == "なる").then(|| verb.become_state());
    if rest.first() == Some(&'に') {
        if let Some(m) = inflected(&rest[1..], false, &become_verb).filter(|m| !m.weak) {
            return (m.len + 1, m.ko, m.prev);
        }
    }
    let table: [(&str, String, Prev); 13] = [
        ("ではありません", verb.negative().polite(false), Prev::Other),
        ("ではない", verb.negative().plain(false), Prev::Other),
        ("でした", verb.polite(true), Prev::Other),
        ("ですが", verb.polite(false) + "만", Prev::Other),
        ("ですので", verb.since(false), Prev::Other),
        ("です", verb.polite(false), Prev::Other),
        ("なので", verb.since(false), Prev::Other),
        ("なため", verb.since(false), Prev::Other),
        ("だった", verb.plain(true), Prev::Other),
        ("な", verb.attributive(false), Prev::Modifier),
        ("に", verb.attach("게"), Prev::Other),
        ("で", verb.attach("고"), Prev::Other),
        ("だ", verb.plain(false), Prev::Other),
    ];
    for (ja, ko, prev) in table {
        if starts_with(rest, ja) {
            return (char_len(ja), ko, prev);
        }
    }
    let stem = base.strip_suffix("하다").or_else(|| base.strip_suffix("이다"));
    let ko = stem.map_or_else(|| verb.attributive(false), str::to_string);
    (0, ko, Prev::Noun { suru: false })
}

/// 사전에 그대로 있는 가장 긴 낱말
fn listed(text: &[char]) -> Option<Match> {
    let kanji_run = run_len(text, is_kanji);
    let hiragana_run = run_len(text, is_hiragana);
    (1..=text.len().min(MAX_WORD)).rev().find_map(|n| {
        let word: String = text[..n].iter().collect();
        let entry = dict().words.get(word.as_str())?;
        // 한자가 이어지는 중의 한 글자는 낱말보다 한자어의 일부일 때가 많다 (新 + 機能)
        if n == 1 && kanji_run > 1 {
            return None;
        }
        // 히라가나 낱말은 앞뒤 조사·어미와 겹치기 쉬우므로 덩어리 전체와 같을 때만 믿는다
        if !entry.trusted && n <= hiragana_run && n < hiragana_run {
            return None;
        }
        let rest = &text[n..];
        let head = Some((word.clone(), entry.ko.to_string()));
        let found = |ko: String, prev| Match { len: n, ko, prev, trusted: entry.trusted, weak: false, head: head.clone(), guessed: false };
        match entry.pos {
            Pos::Noun => {
                let suru = is_kanji(text[n - 1]) || is_katakana(text[n - 1]);
                let modifies = is_hiragana(text[n - 1]) && (word.ends_with('の') || word.ends_with('な'));
                let prev = if modifies { Prev::Modifier } else { Prev::Noun { suru } };
                Some(found(entry.ko.to_string(), prev))
            }
            Pos::Phrase => Some(found(entry.ko.to_string(), Prev::Other)),
            Pos::AdjNa => {
                let (more, ko, prev) = na_adjective(entry.ko, rest);
                let mut m = found(ko, prev);
                m.len += more;
                Some(m)
            }
            // 활용하는 말은 inflected에서 찾는다
            Pos::Verb | Pos::AdjI => None,
        }
    })
}

fn adjective(text: &[char]) -> Option<Match> {
    let find = |b: &str| {
        let entry = dict().words.get(b).filter(|e| e.pos == Pos::AdjI)?;
        Some(Verb::new(entry.ko, true))
    };
    let found = inflected(text, true, &find);
    // 大きくなる → 커지다
    let become_found = (1..text.len().min(MAX_STEM)).find_map(|n| {
        if text[n] != 'く' {
            return None;
        }
        let base = text[..n].iter().collect::<String>() + "い";
        let verb = find(&base)?;
        let become_verb = |b: &str| (b == "なる").then(|| verb.become_state());
        let mut m = inflected(&text[n + 1..], false, &become_verb).filter(|m| !m.weak)?;
        m.len += n + 1;
        m.head = head_of(&base);
        Some(m)
    });
    become_found.or(found)
}

/// `text` 앞에서 시작하는 가장 긴 낱말
fn word_at(text: &[char]) -> Option<Match> {
    let first = *text.first()?;
    if is_katakana(first) {
        // オフにする처럼 가타카나로 시작하는 구절이 사전에 있으면 그쪽이 길다
        let verb = inflected(text, false, &|b| dict().verb(b)).filter(|m| !m.weak);
        let longer = [listed(text), verb].into_iter().flatten().max_by_key(|m| m.len);
        let run = run_len(text, is_katakana);
        return Some(longer.filter(|m| m.len > run).unwrap_or_else(|| katakana_word(text)));
    }
    let verb = inflected(text, false, &|b| dict().verb(b));
    let mut best = listed(text);
    for m in [verb, adjective(text)].into_iter().flatten() {
        let better = best.as_ref().is_none_or(|b| m.len > b.len && !(m.weak && b.trusted && m.len == b.len));
        if better {
            best = Some(m);
        }
    }
    // 존경의 お·ご는 옮기지 않는다
    let honorific = matches!(first, 'お' | 'ご' | '御') && text.get(1).is_some_and(|&c| is_kanji(c));
    if honorific && best.as_ref().is_none_or(|b| b.len <= 1) {
        best = content_at(&text[1..]).map(|mut m| {
            m.len += 1;
            m
        });
    }
    best
}

/// 낱말이 없으면 한자음까지 써서 읽는다.
fn content_at(text: &[char]) -> Option<Match> {
    let run = run_len(text, is_kanji);
    if let Some(m) = word_at(text) {
        return Some(m);
    }
    if run == 0 {
        return None;
    }
    // 다음에 아는 낱말이 시작되는 곳까지를 한 낱말로 본다
    let end = (1..run).find(|&i| word_at(&text[i..]).is_some_and(|m| !m.weak)).unwrap_or(run);
    let reading = hanja_reading(&text[..end])?;
    Some(noun(text, end, reading, false))
}

// ---------- 조사 ----------

// (일본어, 받침 있을 때, 받침 없을 때)
const PARTICLES: &[(&str, &str, &str)] = &[
    ("の", "의", "의"),
    ("は", "은", "는"),
    ("が", "이", "가"),
    ("を", "을", "를"),
    ("に", "에", "에"),
    ("へ", "으로", "로"),
    ("で", "에서", "에서"),
    ("と", "과", "와"),
    ("も", "도", "도"),
    ("や", "이나", "나"),
    ("か", "이나", "나"),
    ("から", "부터", "부터"),
    ("まで", "까지", "까지"),
    ("までに", "까지", "까지"),
    ("までの", "까지의", "까지의"),
    ("より", "보다", "보다"),
    ("よりも", "보다", "보다"),
    ("だけ", "만", "만"),
    ("だけの", "만의", "만의"),
    ("だけで", "만으로", "만으로"),
    ("だけでなく", "뿐만 아니라", "뿐만 아니라"),
    ("のみ", "만", "만"),
    ("しか", "밖에", "밖에"),
    ("ほど", " 정도", " 정도"),
    ("くらい", " 정도", " 정도"),
    ("ぐらい", " 정도", " 정도"),
    ("ずつ", "씩", "씩"),
    ("ごとに", "마다", "마다"),
    ("あたり", "당", "당"),
    ("あたりの", "당", "당"),
    ("ごとの", "별", "별"),
    ("さえ", "조차", "조차"),
    ("でも", "이라도", "라도"),
    ("など", " 등", " 등"),
    ("などの", " 등의", " 등의"),
    ("等", " 등", " 등"),
    ("とか", "이라든가", "라든가"),
    ("では", "에서는", "에서는"),
    ("でのみ", "에서만", "에서만"),
    ("での", "에서의", "에서의"),
    ("には", "에는", "에는"),
    ("にも", "에도", "에도"),
    ("とは", "이란", "란"),
    ("との", "과의", "와의"),
    ("からの", "에서의", "에서의"),
    ("からも", "에서도", "에서도"),
    ("への", "으로의", "로의"),
    ("として", "으로서", "로서"),
    ("としては", "으로서는", "로서는"),
    ("について", "에 대해", "에 대해"),
    ("についての", "에 대한", "에 대한"),
    ("については", "에 대해서는", "에 대해서는"),
    ("に関する", "에 관한", "에 관한"),
    ("に関して", "에 관해", "에 관해"),
    ("に対する", "에 대한", "에 대한"),
    ("に対して", "에 대해", "에 대해"),
    ("による", "에 의한", "에 의한"),
    ("により", "에 따라", "에 따라"),
    ("によって", "에 따라", "에 따라"),
    ("によると", "에 따르면", "에 따르면"),
    ("に応じて", "에 따라", "에 따라"),
    ("に基づいて", "에 따라", "에 따라"),
    ("において", "에서", "에서"),
    ("における", "에서의", "에서의"),
    ("にとって", "에게", "에게"),
    ("に加えて", "에 더해", "에 더해"),
    ("に比べて", "에 비해", "에 비해"),
    ("と比べて", "에 비해", "에 비해"),
    ("とともに", "과 함께", "와 함께"),
    ("と共に", "과 함께", "와 함께"),
    ("と一緒に", "과 함께", "와 함께"),
    ("を通じて", "을 통해", "를 통해"),
    ("を使って", "을 사용해", "를 사용해"),
    ("のため", " 때문에", " 때문에"),
    ("のための", "을 위한", "를 위한"),
    ("のために", "을 위해", "를 위해"),
    ("のように", "처럼", "처럼"),
    ("のような", " 같은", " 같은"),
    ("という", "이라는", "라는"),
    ("といった", "과 같은", "와 같은"),
    ("的な", "적인", "적인"),
    ("的に", "적으로", "적으로"),
    ("向け", "용", "용"),
    ("向けの", "용", "용"),
    ("です", "입니다", "입니다"),
    ("ですか", "입니까", "입니까"),
    ("ですが", "입니다만", "입니다만"),
    ("ですので", "이므로", "이므로"),
    ("でした", "이었습니다", "였습니다"),
    ("でしょう", "일 것입니다", "일 것입니다"),
    ("ではありません", "이 아닙니다", "가 아닙니다"),
    ("ではない", "이 아니다", "가 아니다"),
    ("ではなく", "이 아니라", "가 아니라"),
    ("じゃない", "이 아니다", "가 아니다"),
    ("だった", "이었다", "였다"),
    ("だ", "이다", "다"),
    ("である", "이다", "다"),
    ("であり", "이며", "며"),
    ("であれば", "이라면", "라면"),
    ("なら", "이라면", "라면"),
    ("なので", "이므로", "이므로"),
    ("をください", "을 주세요", "를 주세요"),
];

// で가 장소가 아니라 수단을 나타내는 명사 (로/으로)
const MEANS: [&str; 21] =
    ["일본어", "한국어", "영어", "중국어", "카드", "메일", "전화", "손", "버스", "전철", "방법", "무료",
     "영향", "이유", "원인", "문제", "사고", "방식", "형식", "자동", "수동"];
// に가 "에게"가 되는 명사
const PEOPLE: [&str; 11] =
    ["사람", "씨", "님", "자", "선생님", "친구", "저", "당신", "여러분", "아이", "누구"];

// から가 "부터"가 되는, 때를 나타내는 명사의 끝 글자 (그 밖에는 "에서")
const TIMES: [&str; 22] =
    ["시", "분", "일", "월", "년", "날", "주", "달", "오늘", "내일", "어제", "지금", "처음", "마지막",
     "아침", "점심", "저녁", "밤", "시점", "이전", "전", "때"];

// 숫자 뒤의 단위
const COUNTERS: &[(&str, &str)] = &[
    ("年間", "년간"), ("か月間", "개월간"), ("ヶ月間", "개월간"), ("か月", "개월"), ("ヶ月", "개월"),
    ("カ月", "개월"), ("ヵ月", "개월"), ("週間", "주간"), ("日間", "일간"), ("時間", "시간"), ("分間", "분간"),
    ("秒間", "초간"), ("年", "년"), ("月", "월"), ("日", "일"), ("時", "시"), ("分", "분"), ("秒", "초"),
    ("円", "엔"), ("ドル", "달러"), ("ウォン", "원"), ("人", "명"), ("名", "명"), ("回", "회"), ("件", "건"),
    ("個", "개"), ("つ", "개"), ("本", "개"), ("枚", "장"), ("台", "대"), ("冊", "권"), ("匹", "마리"),
    ("歳", "세"), ("階", "층"), ("番", "번"), ("番目", "번째"), ("つ目", "번째"), ("倍", "배"), ("点", "점"),
    ("位", "위"), ("度", "도"), ("万", "만"), ("億", "억"), ("千", "천"), ("ページ", "페이지"),
    ("パーセント", "퍼센트"), ("泊", "박"), ("通", "통"), ("語", "단어"), ("文字", "자"),
];

struct Output {
    text: String,
    prev: Prev,
}

impl Output {
    fn last(&self) -> Option<char> {
        self.text.chars().last()
    }

    fn word(&mut self, ko: &str, prev: Prev) {
        let open = self.last().is_none_or(|c| c == ' ' || "([{<「『‘“/·".contains(c));
        if !open {
            self.text.push(' ');
        }
        self.glue(ko, prev);
    }

    fn glue(&mut self, ko: &str, prev: Prev) {
        self.text.push_str(ko);
        self.prev = prev;
    }

    /// 조사가 붙을 바로 앞 낱말
    fn last_word(&self) -> &str {
        self.text.rsplit(' ').next().unwrap_or("")
    }

    /// 명사 뒤의 조사·지정사. 쓴 글자 수를 돌려준다.
    fn particle(&mut self, text: &[char]) -> usize {
        let Some(&(ja, with, without)) =
            PARTICLES.iter().filter(|p| starts_with(text, p.0)).max_by_key(|p| p.0.len())
        else {
            return 0;
        };
        let rest = &text[char_len(ja)..];
        let word = self.last_word().to_string();
        let mut len = char_len(ja);
        let ko = match ja {
            // 編集ができる → 편집할 수 있다: 뒤의 できる를 명사에 붙여 읽는다
            "が" if starts_with(rest, "でき") && matches!(self.prev, Prev::Noun { suru: true }) => return 1,
            // ～になる → ～이/가 되다
            "に" if rest.first() == Some(&'な') && rest.get(1).is_some_and(|c| "らりるれっ".contains(*c)) => {
                korean::particle(&word, "이", "가")
            }
            "に" | "には" if PEOPLE.iter().any(|p| word.ends_with(p)) && word != "자" => {
                if ja == "に" { "에게" } else { "에게는" }
            }
            "から" if !TIMES.iter().any(|t| word.ends_with(t)) => {
                if PEOPLE.iter().any(|p| word.ends_with(p)) { "에게서" } else { "에서" }
            }
            "で" if MEANS.iter().any(|p| word.ends_with(p)) => korean::particle(&word, "으로", "로"),
            "か" if is_sentence_end(rest) => "입니까",
            // 명사 뒤의 "である·ではない"가 다시 명사를 꾸밀 때
            "ではない" if !is_sentence_end(rest) => korean::particle(&word, "이 아닌", "가 아닌"),
            "である" if !is_sentence_end(rest) => "인",
            "だ" if !is_sentence_end(rest) && rest.first().is_some_and(|c| "とがけか".contains(*c)) => {
                let (tail, ko) = match rest[0] {
                    'と' => (1, korean::particle(&word, "이라고", "라고")),
                    'が' => (1, "이지만"),
                    'け' if starts_with(rest, "けど") => (2, "이지만"),
                    'か' if starts_with(rest, "から") => (2, "이므로"),
                    _ => (0, "이다"),
                };
                len += tail;
                ko
            }
            _ => korean::particle(&word, with, without),
        };
        let prev = match ja {
            "の" | "という" | "といった" => Prev::Modifier,
            "である" | "ではない" => Prev::Modifier,
            "など" | "等" | "ほど" | "くらい" | "ぐらい" | "だけ" | "のみ" | "向け" | "から" | "まで" => {
                Prev::Noun { suru: false }
            }
            _ => Prev::Other,
        };
        self.glue(ko, prev);
        len
    }
}

/// 명사에 바로 붙은 する (利用する, 設定できます, 追加されました)
fn suru_after_noun(text: &[char]) -> Option<Match> {
    let find = |b: &str| {
        let verb = Verb::new("하다", false);
        match b {
            "する" | "いたす" | "致す" | "なさる" | "いただく" | "頂く" => Some(verb),
            "できる" | "出来る" | "いただける" | "頂ける" => Some(verb.can()),
            "される" => Some(verb.passive()),
            "させる" => Some(Verb::new("시키다", false)),
            "したい" => Some(verb.want()),
            _ => None,
        }
    };
    let mut m = inflected(text, false, &find).filter(|m| !m.weak || m.prev == Prev::Other)?;
    // 앞 명사의 풀이로 충분하다
    m.head = None;
    Some(m)
}

fn punctuation(c: char) -> Option<&'static str> {
    Some(match c {
        '。' => ".",
        '、' => ",",
        '・' => "·",
        '「' => "‘",
        '」' => "’",
        '『' => "“",
        '』' => "”",
        '〜' | '～' => "~",
        '【' => "[",
        '】' => "]",
        _ => return None,
    })
}

const DEMONSTRATIVES: [&str; 25] = [
    "これ", "それ", "あれ", "どれ", "ここ", "そこ", "あそこ", "どこ", "こちら", "そちら", "あちら", "どちら", "この",
    "その", "あの", "どの", "こんな", "そんな", "あんな", "どんな", "こう", "そう", "ああ", "どう", "こ",
];

/// 렌즈에 늘어놓을 낱말 하나: 기본형 원문과 사전 뜻
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gloss {
    pub word: String,
    pub meaning: String,
}

/// 일본어 한 줄의 내용어를 기본형과 뜻으로 늘어놓는다. 일본어가 없으면 None.
pub fn glosses(text: &str) -> Option<Vec<Gloss>> {
    analyze(text).map(|(_, glosses)| glosses)
}

/// 일본어 한 줄을 낱말 단위로 옮긴다. 일본어가 없으면 None.
#[cfg(test)]
pub(crate) fn translate(text: &str) -> Option<String> {
    analyze(text).map(|(korean, _)| korean)
}

/// 한 줄을 앞에서부터 낱말로 읽어, 차례로 옮긴 글과 내용어 풀이를 함께 만든다.
fn analyze(text: &str) -> Option<(String, Vec<Gloss>)> {
    let chars: Vec<char> = normalize(text).chars().collect();
    if !chars.iter().any(|&c| is_japanese(c) && c != 'ー') {
        return None;
    }
    let mut out = Output { text: String::new(), prev: Prev::Start };
    let mut glosses: Vec<Gloss> = Vec::new();
    // 마지막 풀이가 원문의 어디까지인지. 뒤에 한자가 붙으면(列 + 車) 그 풀이를 늘린다
    let mut gloss_end = None;
    // 여기까지는 잘못 읽은 글자로 보고 풀지 않는다
    let mut garbled_until = 0;
    // 사전에 없어 짐작으로 읽은 일본어 글자 수. 많으면 일본어가 아닌 글을 잘못 읽은 것이다
    let mut guessed = 0;
    let mut english: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let rest = &chars[i..];
        let c = rest[0];

        if !is_japanese(c) {
            if let Some(mark) = punctuation(c) {
                if matches!(c, '「' | '『' | '【') {
                    out.word(mark, Prev::Other);
                } else {
                    // 닫는 따옴표 뒤에는 조사가 올 수 있다
                    let prev = if matches!(c, '」' | '』') { Prev::Noun { suru: false } } else { Prev::Other };
                    out.glue(mark, prev);
                }
                i += 1;
                continue;
            }
            // 영문·숫자 덩어리는 그대로 둔다
            let n = run_len(rest, |c| !is_japanese(c) && punctuation(c).is_none());
            let mut run: String = rest[..n].iter().collect();
            if n < rest.len() {
                // "Codex を"처럼 조사 앞에 띄운 공백은 없앤다. 낱말 앞의 공백은 다시 들어간다
                run.truncate(run.trim_end().len());
            }
            let word = run.starts_with(|c: char| c.is_alphanumeric());
            let prev = if run.ends_with(|c: char| c.is_alphanumeric() || "%)".contains(c)) {
                Prev::Noun { suru: true }
            } else {
                Prev::Other
            };
            // 일본어 줄 속 영어 낱말도 푼다 (動画をDownloadする)
            if run.contains(|c: char| c.is_ascii_alphabetic()) {
                for g in crate::en_ko::glosses(&crate::en_ko::normalize(&run)).unwrap_or_default() {
                    if !glosses.iter().any(|old| old.word == g.word) {
                        english.push(g.word.clone());
                        glosses.push(g);
                    }
                }
                gloss_end = None;
            }
            if word && out.last().is_some_and(|c| !c.is_ascii_digit()) {
                out.word(&run, prev);
            } else {
                out.glue(&run, prev);
            }
            i += n;
            continue;
        }

        // 숫자 뒤의 단위
        if out.last().is_some_and(|c| c.is_ascii_digit() || "만억천".contains(c)) && i > 0 && {
            let before = chars[i - 1];
            before.is_ascii_digit() || "万億千".contains(before)
        } {
            let counter = COUNTERS.iter().filter(|c| starts_with(rest, c.0)).max_by_key(|c| c.0.len());
            if let Some((ja, ko)) = counter {
                out.glue(ko, Prev::Noun { suru: false });
                i += char_len(ja);
                continue;
            }
        }

        if is_kanji(c) && (i == 0 || !is_kanji(chars[i - 1])) {
            garbled_until = i + garbled_run(&chars, i);
        }
        let content = content_at(rest);
        if let Prev::Noun { suru } = out.prev {
            if suru {
                if let Some(m) = suru_after_noun(rest) {
                    out.glue(&m.ko, m.prev);
                    i += m.len;
                    continue;
                }
            }
            let particle = PARTICLES.iter().filter(|p| starts_with(rest, p.0)).map(|p| char_len(p.0)).max();
            // もちろん처럼 조사로 시작하는 낱말은 확실할 때만 조사보다 앞세운다
            let word_wins = content.as_ref().is_some_and(|m| m.trusted && m.len >= 3 && Some(m.len) > particle);
            if particle.is_some() && !word_wins {
                let n = out.particle(rest);
                if n > 0 {
                    i += n;
                    continue;
                }
            }
        }
        // 동사 + の는 "~하는 것"
        if c == 'の' && out.prev == Prev::Modifier {
            out.word("것", Prev::Noun { suru: false });
            i += 1;
            continue;
        }
        if let Some(m) = content {
            // 한 글자 한자는 앞뒤 낱말에 붙는다 (新 + 機能, 利用 + 中, リセット + 日)
            let joined = i > 0
                && (is_kanji(chars[i - 1]) || is_katakana(chars[i - 1]))
                && matches!(out.prev, Prev::Noun { .. });
            let lone_before = joined && is_kanji(chars[i - 1]) && (i < 2 || !is_japanese(chars[i - 2]));
            let suffix = (joined && is_kanji(c) && m.len == 1).then(|| hanja_reading(&rest[..1])).flatten();
            if suffix.is_some() && c == '中' {
                // 利用中のプラン → 이용 중인 요금제
                let modifies = starts_with(rest, "中の");
                let ko = if modifies { "중인" } else { "중" };
                let prev = if modifies { Prev::Modifier } else { Prev::Noun { suru: false } };
                out.word(ko, prev);
                i += if modifies { 2 } else { 1 };
                continue;
            }
            if let Some(reading) = suffix {
                // 앞 낱말에 붙는 한자음: 앞 풀이에 이어 붙인다 (列車 → 열차)
                out.glue(&reading, Prev::Noun { suru: true });
                guessed += 1;
                if let Some(last) = glosses.last_mut().filter(|_| gloss_end == Some(i)) {
                    last.word.push(c);
                    last.meaning.push_str(&reading);
                    gloss_end = Some(i + 1);
                }
            } else if lone_before && is_kanji(c) {
                guessed += if m.guessed { m.len } else { 0 };
                if i >= garbled_until {
                    add_gloss(&mut glosses, &m, &m.ko);
                }
                out.glue(&m.ko, m.prev);
            } else {
                // 한자음으로만 읽은 낱말은 첫머리에 두음법칙을 쓴다
                let ko = if m.trusted { m.ko.clone() } else { initial_sound_if_hanja(rest, &m) };
                guessed += if m.guessed { m.len } else { 0 };
                if i >= garbled_until && add_gloss(&mut glosses, &m, &ko) {
                    gloss_end = Some(i + m.len);
                }
                out.word(&ko, m.prev);
            }
            i += m.len;
            continue;
        }
        let n = if out.last().is_some_and(char::is_alphanumeric) { out.particle(rest) } else { 0 };
        if n > 0 {
            i += n;
            continue;
        }
        // 모르는 글자는 원문 그대로
        guessed += 1;
        let raw = c.to_string();
        if out.prev == Prev::Raw {
            out.glue(&raw, Prev::Raw);
        } else {
            out.word(&raw, Prev::Raw);
        }
        i += 1;
    }
    // 일본어 글자의 절반 이상을 짐작으로 읽었으면 일본어가 아니다 (한국어를 일본어 인식이 읽은 것).
    // 영어 낱말 풀이만 남긴다
    let japanese = chars.iter().filter(|&&c| is_japanese(c)).count();
    if guessed * 2 >= japanese {
        glosses.retain(|g| english.contains(&g.word));
    }
    Some((out.text.trim().to_string(), glosses))
}

/// `start`에서 시작하는 한자 덩어리가 잘못 읽은 글자로 보이면 그 길이, 아니면 0.
/// 일본어 인식은 한글을 모양이 비슷한 한자로 읽는다(김장훈 → 召喜翔). 그런 덩어리는 가나에 붙지 않고
/// 따로 떨어져 있으며, 사전에 없어 한자음으로 짐작해야 하는 조각이 있다.
fn garbled_run(chars: &[char], start: usize) -> usize {
    let len = run_len(&chars[start..], is_kanji);
    let end = start + len;
    let alone = (start == 0 || !is_japanese(chars[start - 1])) && chars.get(end).is_none_or(|&c| !is_japanese(c));
    if !alone {
        return 0;
    }
    let mut i = start;
    while i < end {
        // 사전에 있는 낱말로 끝까지 나뉘면 진짜 한자어다 (月間利用制限)
        let Some(m) = word_at(&chars[i..end]) else { return len };
        i += m.len.max(1);
    }
    0
}

/// 내용어 풀이를 더한다. 한자음으로 읽은 낱말은 옮긴 글과 같은 꼴(`shown`)을 뜻으로 쓴다.
/// 새로 더했으면 true.
fn add_gloss(glosses: &mut Vec<Gloss>, m: &Match, shown: &str) -> bool {
    let Some((word, mut meaning)) = m.head.clone() else { return false };
    // 지시어는 조사처럼 뜻풀이가 필요 없다
    if DEMONSTRATIVES.contains(&word.as_str()) || glosses.iter().any(|g| g.word == word) {
        return false;
    }
    if meaning == m.ko {
        meaning = shown.to_string();
    }
    glosses.push(Gloss { word, meaning });
    true
}

/// 한자음으로 읽은 낱말이면 두음법칙을 적용한다.
fn initial_sound_if_hanja(text: &[char], m: &Match) -> String {
    let kanji = &text[..m.len.min(text.len())];
    if kanji.iter().all(|&c| is_kanji(c)) && hanja_reading(kanji).as_deref() == Some(m.ko.as_str()) {
        initial_sound(&m.ko)
    } else {
        m.ko.clone()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const CASES: &str = include_str!("../tests/ja_ko_cases.txt");

    #[test]
    fn test_cases() {
        let mut failed = Vec::new();
        let mut count = 0;
        for line in CASES.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
            let (ja, expected) = line.split_once(" => ").expect("형식: 일본어 => 한국어");
            count += 1;
            let actual = translate(ja).unwrap_or_default();
            if actual != expected {
                failed.push(format!("{ja}\n  expect: {expected}\n  actual: {actual}"));
            }
        }
        println!("ja_ko: {} passed / {} failed", count - failed.len(), failed.len());
        assert!(failed.is_empty(), "\n{}", failed.join("\n"));
    }

    pub(crate) fn check_gloss_cases(cases: &str, name: &str, glosses: impl Fn(&str) -> Option<Vec<Gloss>>) {
        let mut failed = Vec::new();
        let mut count = 0;
        for line in cases.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
            let (text, expected) = line.split_once(" => ").expect("형식: 원문 => 낱말 뜻 | 낱말 뜻");
            count += 1;
            let actual = glosses(text)
                .unwrap_or_default()
                .iter()
                .map(|g| format!("{} {}", g.word, g.meaning))
                .collect::<Vec<_>>()
                .join(" | ");
            if actual != expected.trim() {
                failed.push(format!("{text}\n  expect: {expected}\n  actual: {actual}"));
            }
        }
        println!("{name}: {} passed / {} failed", count - failed.len(), failed.len());
        assert!(failed.is_empty(), "\n{}", failed.join("\n"));
    }

    #[test]
    fn test_gloss_cases() {
        check_gloss_cases(include_str!("../tests/ja_gloss_cases.txt"), "ja_gloss", glosses);
    }

    #[test]
    fn test_text_without_japanese_is_ignored() {
        assert_eq!(translate("ChatGPT Plus 50%"), None);
        assert_eq!(translate("한글만 있는 줄"), None);
        assert_eq!(translate(""), None);
        assert_eq!(translate("ー"), None);
    }

    #[test]
    fn test_normalize_fixes_common_ocr_mistakes() {
        assert_eq!(normalize("5時問あたリの利用枠"), "5時間あたりの利用枠");
        assert_eq!(normalize("リセットまて29日"), "リセットまで29日");
        assert_eq!(normalize("ChatGPT fo「Excelで共通てす。"), "ChatGPT for Excelで共通です。");
        assert_eq!(normalize("カ一ド"), "カード");
        assert_eq!(normalize("質問がある"), "質問がある");
        assert_eq!(normalize("ログイン"), "ログイン");
    }

    #[test]
    fn test_hanja_reading() {
        let read = |s: &str| hanja_reading(&s.chars().collect::<Vec<_>>()).map(|r| initial_sound(&r));
        assert_eq!(read("利用").as_deref(), Some("이용"));
        assert_eq!(read("履歴").as_deref(), Some("이력"));
        assert_eq!(read("経済").as_deref(), Some("경제"));
        assert_eq!(read("様々"), Some("양양".to_string()));
    }

    #[test]
    fn test_katakana_to_hangul() {
        assert_eq!(katakana_to_hangul("ネット"), "넷");
        assert_eq!(katakana_to_hangul("リセット"), "리셋");
        assert_eq!(katakana_to_hangul("フィンランド"), "핀란드");
        assert_eq!(katakana_to_hangul("ッア"), "ッ아");
    }

    #[test]
    fn test_every_dictionary_line_is_valid() {
        for (name, source) in [("words", WORDS), ("extra", EXTRA)] {
            for line in source.lines().filter(|l| !l.starts_with('#')) {
                let cells: Vec<&str> = line.split('\t').collect();
                assert_eq!(cells.len(), 3, "{name}: {line}");
                assert!(char_len(cells[0]) <= 24, "{name}: {line}");
                if matches!(cells[1], "v" | "a" | "d") {
                    assert!(cells[2].ends_with('다'), "{name}: {line}");
                }
            }
        }
    }
}
