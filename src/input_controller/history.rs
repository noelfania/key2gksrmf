// 여러 단계 되돌리기·다시 실행 기록
// EDIT의 기본 되돌리기는 한 단계뿐이라(Ctrl+Z를 다시 누르면 되돌리기를 취소한다) 직접 기록한다.
// 편집 묶음이 시작될 때 그 직전의 글 전체와 선택 영역을 저장한다.

use super::TextBuffer;

/// 기록할 묶음 수. 넘으면 가장 오래된 것부터 버린다.
const MAX_STEPS: usize = 200;

/// 편집 종류. 종류가 바뀌면 새 묶음이 된다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKind {
    /// 글자 입력 (한글 조합·조합 중 Backspace 포함)
    Typing,
    /// Backspace·Delete로 지우기
    Deleting,
    /// 붙여넣기·잘라내기·Ctrl+Backspace처럼 한 번에 한 묶음인 편집
    Single,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Snapshot {
    text: Vec<u16>,
    selection: (u32, u32),
}

impl Snapshot {
    fn of<B: TextBuffer>(buf: &B) -> Self {
        Snapshot { text: buf.text_utf16(), selection: buf.selection() }
    }
}

#[derive(Debug, Default)]
pub struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// 지금 이어지고 있는 묶음의 종류 (None이면 다음 편집이 새 묶음)
    current: Option<EditKind>,
}

impl History {
    /// 편집 직전에 부른다. 새 묶음이 시작되면 지금 상태를 저장한다.
    pub fn before_edit<B: TextBuffer>(&mut self, buf: &B, kind: EditKind) {
        // 선택 영역을 덮어쓰거나 지우는 편집은 늘 새 묶음
        let (start, end) = buf.selection();
        if kind != EditKind::Single && self.current == Some(kind) && start == end {
            return;
        }
        let snap = Snapshot::of(buf);
        // 같은 글이 이미 맨 위에 있으면 (바뀐 것 없이 묶음만 나뉜 경우) 다시 쌓지 않는다
        if self.undo.last().map(|s| &s.text) != Some(&snap.text) {
            self.undo.push(snap);
            if self.undo.len() > MAX_STEPS {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.current = Some(kind);
    }

    /// 지금 묶음을 끝낸다 (커서 이동·클릭·띄어쓰기 뒤). 다음 편집은 새 묶음이 된다.
    pub fn cut(&mut self) {
        self.current = None;
    }

    pub fn undo<B: TextBuffer>(&mut self, buf: &mut B) {
        Self::step(&mut self.undo, &mut self.redo, buf);
        self.current = None;
    }

    pub fn redo<B: TextBuffer>(&mut self, buf: &mut B) {
        Self::step(&mut self.redo, &mut self.undo, buf);
        self.current = None;
    }

    /// `from`의 맨 위 상태로 돌리고, 돌리기 전 상태를 `to`에 쌓는다.
    fn step<B: TextBuffer>(from: &mut Vec<Snapshot>, to: &mut Vec<Snapshot>, buf: &mut B) {
        let now = Snapshot::of(buf);
        // 저장한 뒤 실제로 바뀐 것이 없었던 상태는 건너뛴다 (맨 앞에서 Backspace 등)
        while from.last().is_some_and(|s| s.text == now.text) {
            from.pop();
        }
        let Some(target) = from.pop() else {
            return;
        };
        restore(buf, &now.text, &target);
        to.push(now);
    }
}

/// 바뀐 가운데 부분만 바꿔 넣는다 (글 전체를 다시 넣으면 스크롤이 맨 위로 튄다).
fn restore<B: TextBuffer>(buf: &mut B, now: &[u16], target: &Snapshot) {
    let new = &target.text;
    // 서로게이트 쌍이나 CRLF 한가운데서 자르지 않는다
    let splits = |pos: usize| splits_unit(now, pos) || splits_unit(new, pos);
    let mut prefix = now.iter().zip(new).take_while(|(a, b)| a == b).count();
    while prefix > 0 && splits(prefix) {
        prefix -= 1;
    }
    let max_suffix = now.len().min(new.len()) - prefix;
    let mut suffix = now
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(max_suffix)
        .take_while(|(a, b)| a == b)
        .count();
    while suffix > 0 && (splits_unit(now, now.len() - suffix) || splits_unit(new, new.len() - suffix)) {
        suffix -= 1;
    }
    let middle = String::from_utf16_lossy(&new[prefix..new.len() - suffix]);
    buf.set_selection(prefix as u32, (now.len() - suffix) as u32);
    buf.replace_selection(&middle);
    buf.set_selection(target.selection.0, target.selection.1);
    buf.scroll_caret();
}

/// `pos`가 서로게이트 쌍이나 CRLF 사이인지
fn splits_unit(text: &[u16], pos: usize) -> bool {
    if pos == 0 || pos >= text.len() {
        return false;
    }
    let (before, after) = (text[pos - 1], text[pos]);
    (0xD800..0xDC00).contains(&before) && (0xDC00..0xE000).contains(&after)
        || before == 0x0D && after == 0x0A
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Buf {
        text: Vec<u16>,
        sel: (u32, u32),
    }

    impl TextBuffer for Buf {
        fn text_utf16(&self) -> Vec<u16> {
            self.text.clone()
        }
        fn selection(&self) -> (u32, u32) {
            self.sel
        }
        fn set_selection(&mut self, start: u32, end: u32) {
            self.sel = (start, end);
        }
        fn replace_selection(&mut self, text: &str) {
            let wide: Vec<u16> = text.encode_utf16().collect();
            let end = self.sel.0 as usize + wide.len();
            self.text.splice(self.sel.0 as usize..self.sel.1 as usize, wide);
            self.sel = (end as u32, end as u32);
        }
    }

    fn buf(s: &str) -> Buf {
        let text: Vec<u16> = s.encode_utf16().collect();
        let end = text.len() as u32;
        Buf { text, sel: (end, end) }
    }

    /// 이모지·CRLF 한가운데가 달라도 글자가 깨지지 않게 되돌린다
    #[test]
    fn restore_keeps_surrogate_pairs_and_crlf() {
        for (before, after) in [("a😀b", "a😁b"), ("a\r\nb", "a\rb"), ("😀", "😀😀"), ("x\r\n", "x\r\r\n")] {
            let mut b = buf(before);
            let mut h = History::default();
            h.before_edit(&b, EditKind::Single);
            b = Buf { sel: b.sel, ..buf(after) };
            h.undo(&mut b);
            assert_eq!(String::from_utf16(&b.text).unwrap(), before, "{after} → {before}");
            h.redo(&mut b);
            assert_eq!(String::from_utf16(&b.text).unwrap(), after, "{before} → {after}");
        }
    }

    #[test]
    fn keeps_at_most_max_steps() {
        let mut b = buf("");
        let mut h = History::default();
        for i in 0..MAX_STEPS + 10 {
            h.before_edit(&b, EditKind::Single);
            b.replace_selection(&(i % 10).to_string());
        }
        assert_eq!(h.undo.len(), MAX_STEPS);
    }
}
