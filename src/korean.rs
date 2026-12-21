// 한국어 활용 모듈
// 사전에 있는 기본형("열리다")을 일본어 활용에 맞춰 "열렸습니다", "열리는", "열리면"처럼 바꾼다

const HANGUL_BASE: u32 = 0xAC00;
// 모음 번호
const V_A: u32 = 0;
const V_AE: u32 = 1;
const V_YA: u32 = 2;
const V_YAE: u32 = 3;
const V_EO: u32 = 4;
const V_YEO: u32 = 6;
const V_O: u32 = 8;
const V_WA: u32 = 9;
const V_WAE: u32 = 10;
const V_OE: u32 = 11;
const V_U: u32 = 13;
const V_WO: u32 = 14;
const V_WI: u32 = 16;
const V_EU: u32 = 18;
const V_UI: u32 = 19;
const V_I: u32 = 20;
// 받침 번호 (0은 없음)
const J_N: u32 = 4;
const J_L: u32 = 8;
const J_M: u32 = 16;
const J_B: u32 = 17;
const J_SS: u32 = 20;
const J_H: u32 = 27;

fn split(c: char) -> Option<(u32, u32, u32)> {
    let i = (c as u32).checked_sub(HANGUL_BASE).filter(|&i| i < 11172)?;
    Some((i / 588, i % 588 / 28, i % 28))
}

fn join(lead: u32, vowel: u32, tail: u32) -> char {
    char::from_u32(HANGUL_BASE + lead * 588 + vowel * 28 + tail).unwrap_or('?')
}

pub fn is_hangul(c: char) -> bool {
    split(c).is_some()
}

/// 받침. 숫자와 영문은 한국어로 읽은 소리로 어림한다.
fn batchim(word: &str) -> u32 {
    match word.trim_end_matches(['\'', '"', ')', '」', '』', '”', '’']).chars().last() {
        Some(c) if is_hangul(c) => split(c).map_or(0, |s| s.2),
        Some('1' | '7' | '8' | 'l' | 'L' | 'r' | 'R') => J_L,
        Some('0' | '3' | '6' | 'm' | 'M' | 'n' | 'N') => J_N,
        _ => 0,
    }
}

/// 받침에 맞는 조사를 고른다 (`은`/`는`, `으로`/`로`).
pub fn particle<'a>(word: &str, with: &'a str, without: &'a str) -> &'a str {
    match batchim(word) {
        0 => without,
        // ㄹ 받침 뒤에는 '으로'가 아니라 '로'가 온다
        J_L if with.starts_with("으로") => without,
        _ => with,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Action,
    State,
    /// 있다·없다 (형용사처럼 끝나지만 "있는"으로 꾸민다)
    Exist,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Irregular {
    None,
    B,
    D,
    S,
    H,
    Reu,
}

/// 용언 하나. `stem`은 "다"를 뗀 꼴.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verb {
    stem: String,
    kind: Kind,
}

fn change_last(s: &str, f: impl Fn((u32, u32, u32)) -> (u32, u32, u32)) -> String {
    let mut out = s.to_string();
    if let Some((c, parts)) = out.chars().last().and_then(|c| split(c).map(|p| (c, p))) {
        out.truncate(out.len() - c.len_utf8());
        let (l, v, t) = f(parts);
        out.push(join(l, v, t));
    }
    out
}

impl Verb {
    /// 기본형("열리다")에서 만든다.
    pub fn new(base: &str, adjective: bool) -> Verb {
        let stem = base.strip_suffix('다').unwrap_or(base).to_string();
        Verb::from_stem(stem, adjective)
    }

    fn from_stem(stem: String, adjective: bool) -> Verb {
        const ADJECTIVES: [&str; 5] = ["다르", "싶", "쉽", "어렵", "같"];
        const ACTIONS: [&str; 2] = ["좋아하", "싫어하"];
        let ends = |list: &[&str]| list.iter().any(|s| stem.ends_with(s));
        let kind = if ends(&["있", "없"]) {
            Kind::Exist
        } else if ends(&ADJECTIVES) || (adjective && !ends(&ACTIONS)) {
            Kind::State
        } else {
            Kind::Action
        };
        Verb { stem, kind }
    }

    fn action(stem: String) -> Verb {
        Verb::from_stem(stem, false)
    }

    fn last(&self) -> (u32, u32, u32) {
        self.stem.chars().last().and_then(split).unwrap_or((0, 0, 0))
    }

    fn irregular(&self) -> Irregular {
        let last = self.stem.chars().last().unwrap_or(' ');
        let (_, _, tail) = self.last();
        match last {
            '듣' | '걷' | '싣' | '닫' if last != '닫' || self.stem.ends_with("깨닫") => Irregular::D,
            '짓' | '낫' | '잇' | '붓' | '긋' => Irregular::S,
            '르' if !["따르", "들르", "치르"].iter().any(|s| self.stem.ends_with(s)) => Irregular::Reu,
            _ if tail == J_B && !"입잡씹접뽑좁집업굽꼽".contains(last) => Irregular::B,
            _ if tail == J_H && self.kind == Kind::State && last != '좋' => Irregular::H,
            _ => Irregular::None,
        }
    }

    fn bright(&self) -> bool {
        matches!(self.last().1, V_A | V_YA | V_O)
    }

    fn without_batchim(&self) -> String {
        change_last(&self.stem, |(l, v, _)| (l, v, 0))
    }

    /// '으'로 시작하는 어미가 붙는 꼴 (먹으, 가까우, 들으, 만들)
    fn open(&self) -> String {
        match self.irregular() {
            Irregular::B => self.without_batchim() + "우",
            Irregular::D => change_last(&self.stem, |(l, v, _)| (l, v, J_L)) + "으",
            Irregular::S => self.without_batchim() + "으",
            Irregular::H => self.without_batchim(),
            _ if matches!(self.last().2, 0 | J_L) => self.stem.clone(),
            _ => format!("{}으", self.stem),
        }
    }

    /// `open`에서 ㄹ 받침까지 뗀 꼴 (만드)
    fn open_without_l(&self) -> String {
        change_last(&self.open(), |(l, v, t)| (l, v, if t == J_L { 0 } else { t }))
    }

    fn with_tail(&self, tail: u32) -> String {
        change_last(&self.open_without_l(), |(l, v, _)| (l, v, tail))
    }

    /// '아/어'가 붙은 꼴 (열려, 해, 가까워)
    pub fn infinitive(&self) -> String {
        let ah = |s: String| s + if self.bright() { "아" } else { "어" };
        match self.irregular() {
            Irregular::B if self.stem.ends_with('돕') => self.without_batchim() + "와",
            Irregular::B => self.without_batchim() + "워",
            Irregular::D => ah(change_last(&self.stem, |(l, v, _)| (l, v, J_L))),
            Irregular::S => ah(self.without_batchim()),
            Irregular::H => change_last(&self.stem, |(l, v, _)| (l, if v == V_YA { V_YAE } else { V_AE }, 0)),
            Irregular::Reu => {
                let body = self.stem.strip_suffix('르').unwrap_or("").to_string();
                let bright = body.chars().last().and_then(split).is_some_and(|s| matches!(s.1, V_A | V_O));
                change_last(&body, |(l, v, _)| (l, v, J_L)) + if bright { "라" } else { "러" }
            }
            Irregular::None => {
                if self.stem.ends_with('하') {
                    return change_last(&self.stem, |(l, _, t)| (l, V_AE, t));
                }
                let (_, vowel, tail) = self.last();
                if tail != 0 || self.is_copula_after_batchim() {
                    return ah(self.stem.clone());
                }
                let merged = match vowel {
                    V_O => V_WA,
                    V_U => V_WO,
                    V_I => V_YEO,
                    V_OE => V_WAE,
                    V_EU => {
                        let before = self.stem.chars().rev().nth(1).and_then(split);
                        if before.is_some_and(|s| matches!(s.1, V_A | V_O)) { V_A } else { V_EO }
                    }
                    V_WI | V_UI => return ah(self.stem.clone()),
                    other => other,
                };
                change_last(&self.stem, |(l, _, _)| (l, merged, 0))
            }
        }
    }

    /// '이다'가 받침 뒤에 온 꼴(최신이다)과 '아니다'는 줄지 않는다 (최신이었다, 아니었다)
    fn is_copula_after_batchim(&self) -> bool {
        let mut last = self.stem.chars().rev();
        self.kind == Kind::State
            && match (last.next(), last.next()) {
                (Some('이'), Some(before)) => batchim(&before.to_string()) != 0,
                (Some('니'), Some('아')) => true,
                _ => false,
            }
    }

    fn past_stem(&self) -> String {
        change_last(&self.infinitive(), |(l, v, _)| (l, v, J_SS))
    }

    // ---------- 문장 끝·꾸밈 ----------

    pub fn plain(&self, past: bool) -> String {
        if past {
            return self.past_stem() + "다";
        }
        match (self.kind, self.last().2) {
            (Kind::Action, 0 | J_L) => change_last(&self.stem, |(l, v, _)| (l, v, J_N)) + "다",
            (Kind::Action, _) => format!("{}는다", self.stem),
            _ => format!("{}다", self.stem),
        }
    }

    pub fn polite(&self, past: bool) -> String {
        if past {
            return self.past_stem() + "습니다";
        }
        match self.last().2 {
            0 | J_L => change_last(&self.stem, |(l, v, _)| (l, v, J_B)) + "니다",
            _ => format!("{}습니다", self.stem),
        }
    }

    /// 뒤의 명사를 꾸미는 꼴 (열리는, 열린, 가까운)
    pub fn attributive(&self, past: bool) -> String {
        match (self.kind, past) {
            (Kind::State, false) | (Kind::Action, true) => self.with_tail(J_N),
            (Kind::State, true) => self.past_stem() + "던",
            (Kind::Exist, true) => format!("{}던", self.stem),
            _ => change_last(&self.stem, |(l, v, t)| (l, v, if t == J_L { 0 } else { t })) + "는",
        }
    }

    // ---------- 이어지는 꼴 ----------

    /// 어간에 그대로 붙는 어미 (고, 지만, 면서는 아님)
    pub fn attach(&self, ending: &str) -> String {
        format!("{}{ending}", self.stem)
    }

    /// '으'가 필요한 어미 (면, 므로, 면서, 려면)
    pub fn attach_open(&self, ending: &str) -> String {
        self.open() + ending
    }

    pub fn but(&self, past: bool) -> String {
        if past { self.past_stem() + "지만" } else { self.attach("지만") }
    }

    pub fn since(&self, past: bool) -> String {
        if past { self.past_stem() + "으므로" } else { self.attach_open("므로") }
    }

    pub fn request(&self) -> String {
        self.open_without_l() + "세요"
    }

    pub fn propose(&self) -> String {
        self.with_tail(J_B) + "시다"
    }

    /// -ㄹ/을 (할, 먹을)
    pub fn future(&self) -> String {
        self.with_tail(J_L)
    }

    pub fn nominal(&self) -> String {
        self.with_tail(J_M)
    }

    // ---------- 다른 용언으로 ----------

    pub fn negative(&self) -> Verb {
        let in_progress = ["고 있", "어 있", "아 있", "여 있", "해 있"].iter().any(|s| self.stem.ends_with(s));
        if self.stem == "알" {
            return Verb::action("모르".into());
        }
        match self.stem.strip_suffix('있') {
            Some(body) if !in_progress => Verb::action(format!("{body}없")),
            _ => Verb { stem: self.attach("지 않"), kind: if self.kind == Kind::State { Kind::State } else { Kind::Action } },
        }
    }

    pub fn progressive(&self) -> Verb {
        // 변한 상태가 남는 동사는 "-어 있다"가 자연스럽다
        const RESULT: [&str; 6] = ["열리", "닫히", "남", "붙", "멈추", "서"];
        if self.kind != Kind::Action {
            return self.clone();
        }
        if let Some(body) = self.stem.strip_suffix('되') {
            return Verb::action(format!("{body}되어 있"));
        }
        if RESULT.contains(&self.stem.as_str()) {
            return Verb::action(self.infinitive() + " 있");
        }
        Verb::action(self.attach("고 있"))
    }

    pub fn can(&self) -> Verb {
        if self.stem.ends_with("수 있") {
            return self.clone();
        }
        Verb::action(self.future() + " 수 있")
    }

    pub fn passive(&self) -> Verb {
        match self.stem.strip_suffix('하') {
            Some("말") => Verb::action("불리".into()),
            Some(body) => Verb::action(format!("{body}되")),
            None => self.become_state(),
        }
    }

    /// -아/어지다 (커지다, 만들어지다)
    pub fn become_state(&self) -> Verb {
        Verb::action(self.infinitive() + "지")
    }

    pub fn want(&self) -> Verb {
        Verb::action(self.attach("고 싶"))
    }

    /// 어간 + `tail` (`기 쉽`, `게 하`, `게 되`)
    pub fn with_auxiliary(&self, tail: &str) -> Verb {
        Verb::action(self.attach(tail))
    }

    /// -아/어 + `tail` (` 주`, ` 보`, `야 하`, `도 되`)
    pub fn with_infinitive(&self, tail: &str) -> Verb {
        Verb::action(self.infinitive() + tail)
    }

    /// -ㄹ + `tail` (` 필요가 있`)
    pub fn with_future(&self, tail: &str) -> Verb {
        Verb::action(self.future() + tail)
    }

    /// -한 적이 있다
    pub fn experienced(&self) -> Verb {
        Verb::action(self.attributive(true) + " 적이 있")
    }

    /// -면 안 되다
    pub fn forbidden(&self) -> Verb {
        Verb::action(self.attach_open("면 안 되"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(base: &str) -> Verb {
        Verb::new(base, false)
    }

    fn a(base: &str) -> Verb {
        Verb::new(base, true)
    }

    #[test]
    fn test_particle_follows_batchim() {
        assert_eq!(particle("상한", "은", "는"), "은");
        assert_eq!(particle("리셋", "을", "를"), "을");
        assert_eq!(particle("화면", "으로", "로"), "으로");
        assert_eq!(particle("메일", "으로", "로"), "로");
        assert_eq!(particle("Claude", "으로", "로"), "로");
        assert_eq!(particle("30", "은", "는"), "은");
    }

    #[test]
    fn test_past_and_polite() {
        let cases = [
            ("열리다", "열립니다", "열렸습니다"),
            ("하다", "합니다", "했습니다"),
            ("되다", "됩니다", "됐습니다"),
            ("만들다", "만듭니다", "만들었습니다"),
            ("오다", "옵니다", "왔습니다"),
            ("주다", "줍니다", "줬습니다"),
            ("쓰다", "씁니다", "썼습니다"),
            ("모으다", "모읍니다", "모았습니다"),
            ("고르다", "고릅니다", "골랐습니다"),
            ("듣다", "듣습니다", "들었습니다"),
            ("닫다", "닫습니다", "닫았습니다"),
            ("돕다", "돕습니다", "도왔습니다"),
            ("입다", "입습니다", "입었습니다"),
            ("짓다", "짓습니다", "지었습니다"),
            ("바뀌다", "바뀝니다", "바뀌었습니다"),
        ];
        for (base, polite, past) in cases {
            assert_eq!(v(base).polite(false), polite);
            assert_eq!(v(base).polite(true), past);
        }
    }

    #[test]
    fn test_attributive_and_connecting() {
        assert_eq!(v("만들다").attributive(false), "만드는");
        assert_eq!(v("만들다").attributive(true), "만든");
        assert_eq!(v("먹다").attributive(true), "먹은");
        assert_eq!(a("새롭다").attributive(false), "새로운");
        assert_eq!(a("빨갛다").attributive(false), "빨간");
        assert_eq!(a("좋다").attributive(false), "좋은");
        assert_eq!(a("맛있다").attributive(false), "맛있는");
        assert_eq!(a("길다").attributive(false), "긴");
        assert_eq!(v("듣다").attach_open("면"), "들으면");
        assert_eq!(v("만들다").request(), "만드세요");
        assert_eq!(v("열다").plain(false), "연다");
        assert_eq!(v("남다").plain(false), "남는다");
    }

    #[test]
    fn test_derived_verbs() {
        assert_eq!(v("하다").can().negative().polite(false), "할 수 없습니다");
        assert_eq!(v("있다").negative().polite(false), "없습니다");
        assert_eq!(v("포함되다").progressive().polite(false), "포함되어 있습니다");
        assert_eq!(v("읽다").progressive().negative().polite(false), "읽고 있지 않습니다");
        assert_eq!(a("최신이다").polite(true), "최신이었습니다");
        assert_eq!(a("무료이다").polite(true), "무료였습니다");
        assert_eq!(a("아니다").polite(true), "아니었습니다");
        assert_eq!(a("크다").become_state().polite(true), "커졌습니다");
        assert_eq!(v("사용하다").passive().plain(true), "사용됐다");
    }
}
