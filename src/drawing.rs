// 그림판 모델 모듈
// 선(벡터) 목록·지우개 판정·실행 취소/다시 실행·캔버스 이동. Win32를 모르므로 그대로 테스트할 수 있다.

/// 캔버스 좌표. i32라서 사실상 무한한 캔버스다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Pt {
    pub x: i32,
    pub y: i32,
}

/// [left, right) × [top, bottom)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bounds {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Bounds {
    pub fn intersects(&self, o: &Bounds) -> bool {
        self.left < o.right && o.left < self.right && self.top < o.bottom && o.top < self.bottom
    }

    pub fn union(&self, o: &Bounds) -> Bounds {
        Bounds {
            left: self.left.min(o.left),
            top: self.top.min(o.top),
            right: self.right.max(o.right),
            bottom: self.bottom.max(o.bottom),
        }
    }

    pub fn inflate(&self, d: i32) -> Bounds {
        Bounds { left: self.left - d, top: self.top - d, right: self.right + d, bottom: self.bottom + d }
    }

    /// 점들을 모두 포함하는 가장 작은 영역. 점이 없으면 None.
    pub fn of_points(points: &[Pt]) -> Option<Bounds> {
        let first = points.first()?;
        let start = Bounds { left: first.x, top: first.y, right: first.x + 1, bottom: first.y + 1 };
        Some(points[1..].iter().fold(start, |b, p| {
            b.union(&Bounds { left: p.x, top: p.y, right: p.x + 1, bottom: p.y + 1 })
        }))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub points: Vec<Pt>,
    /// COLORREF 값 (0x00BBGGRR)
    pub color: u32,
    pub width: i32,
    /// 화면에 칠해질 수 있는 영역 (굵기와 곡선이 부푸는 폭 포함)
    pub bounds: Bounds,
}

impl Stroke {
    /// 점이 없으면 None. 점이 하나면 둥근 점이다.
    pub fn new(points: Vec<Pt>, color: u32, width: i32) -> Option<Stroke> {
        let longest = points
            .windows(2)
            .map(|w| (w[1].x - w[0].x).abs().max((w[1].y - w[0].y).abs()))
            .max()
            .unwrap_or(0);
        // 점 사이를 곡선으로 이으면 점보다 바깥으로 조금 부풀 수 있다
        let bounds = Bounds::of_points(&points)?.inflate(width / 2 + 2 + longest / 4);
        Some(Stroke { points, color, width, bounds })
    }

    /// 선분 a-b에서 `radius` 안에 이 선이 닿는지
    fn touches(&self, a: Pt, b: Pt, radius: i32) -> bool {
        let reach = radius as f64 + self.width as f64 / 2.0;
        let Some(area) = Bounds::of_points(&[a, b]) else { return false };
        if !area.inflate(radius).intersects(&self.bounds) {
            return false;
        }
        if let [only] = self.points[..] {
            return point_segment_distance(only, a, b) <= reach;
        }
        self.points.windows(2).any(|w| segment_distance(w[0], w[1], a, b) <= reach)
    }
}

fn point_segment_distance(p: Pt, a: Pt, b: Pt) -> f64 {
    let (px, py) = (p.x as f64, p.y as f64);
    let (ax, ay) = (a.x as f64, a.y as f64);
    let (dx, dy) = (b.x as f64 - ax, b.y as f64 - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0.0 { 0.0 } else { (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0) };
    (px - ax - t * dx).hypot(py - ay - t * dy)
}

fn segments_cross(a: Pt, b: Pt, c: Pt, d: Pt) -> bool {
    let side = |p: Pt, q: Pt, r: Pt| {
        ((q.x - p.x) as i64 * (r.y - p.y) as i64 - (q.y - p.y) as i64 * (r.x - p.x) as i64).signum()
    };
    side(a, b, c) * side(a, b, d) < 0 && side(c, d, a) * side(c, d, b) < 0
}

fn segment_distance(a: Pt, b: Pt, c: Pt, d: Pt) -> f64 {
    if segments_cross(a, b, c, d) {
        return 0.0;
    }
    point_segment_distance(a, c, d)
        .min(point_segment_distance(b, c, d))
        .min(point_segment_distance(c, a, b))
        .min(point_segment_distance(d, a, b))
}

enum Undo {
    /// 마지막에 추가한 선을 뺀다
    Added,
    /// 지운 순서대로 (지울 당시 위치, 선)
    Removed(Vec<(usize, Stroke)>),
}

enum Redo {
    Add(Stroke),
    Remove(Vec<usize>),
}

#[derive(Default)]
pub struct Drawing {
    strokes: Vec<Stroke>,
    undo: Vec<Undo>,
    redo: Vec<Redo>,
    // 지우개 드래그 한 번에 지운 선들. 실행 취소 한 번으로 모두 되살린다.
    erasing: Vec<(usize, Stroke)>,
}

impl Drawing {
    pub fn strokes(&self) -> &[Stroke] {
        &self.strokes
    }

    pub fn add(&mut self, stroke: Stroke) {
        self.strokes.push(stroke);
        self.undo.push(Undo::Added);
        self.redo.clear();
    }

    /// 지우개가 a에서 b로 움직일 때 닿은 선을 통째로 지운다. 지운 영역을 돌려준다.
    pub fn erase_along(&mut self, a: Pt, b: Pt, radius: i32) -> Option<Bounds> {
        let mut area: Option<Bounds> = None;
        let mut i = 0;
        while i < self.strokes.len() {
            if self.strokes[i].touches(a, b, radius) {
                let stroke = self.strokes.remove(i);
                area = Some(area.map_or(stroke.bounds, |r| r.union(&stroke.bounds)));
                self.erasing.push((i, stroke));
            } else {
                i += 1;
            }
        }
        area
    }

    /// 지우개 드래그가 끝났을 때 실행 취소 한 단계로 묶는다.
    pub fn end_erase(&mut self) {
        if !self.erasing.is_empty() {
            self.undo.push(Undo::Removed(std::mem::take(&mut self.erasing)));
            self.redo.clear();
        }
    }

    /// 모두 지운다 (실행 취소 가능). 지울 것이 없으면 false.
    pub fn clear(&mut self) -> bool {
        if self.strokes.is_empty() {
            return false;
        }
        // 맨 앞을 차례로 지운 것과 같다
        let removed = self.strokes.drain(..).map(|s| (0, s)).collect();
        self.undo.push(Undo::Removed(removed));
        self.redo.clear();
        true
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(Undo::Added) => {
                if let Some(stroke) = self.strokes.pop() {
                    self.redo.push(Redo::Add(stroke));
                }
            }
            Some(Undo::Removed(items)) => {
                let order = items.iter().map(|(i, _)| *i).collect();
                if items.iter().all(|(i, _)| *i == 0) {
                    // 전체 지우기처럼 앞에서부터 지운 경우 한 번에 되돌린다
                    self.strokes.splice(0..0, items.into_iter().map(|(_, s)| s));
                } else {
                    for (i, stroke) in items.into_iter().rev() {
                        self.strokes.insert(i, stroke);
                    }
                }
                self.redo.push(Redo::Remove(order));
            }
            None => return false,
        }
        true
    }

    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(Redo::Add(stroke)) => {
                self.strokes.push(stroke);
                self.undo.push(Undo::Added);
            }
            Some(Redo::Remove(order)) => {
                let removed = order.into_iter().map(|i| (i, self.strokes.remove(i))).collect();
                self.undo.push(Undo::Removed(removed));
            }
            None => return false,
        }
        true
    }

    /// 그린 영역 전체. 그림이 없으면 None.
    pub fn bounds(&self) -> Option<Bounds> {
        self.strokes.iter().map(|s| s.bounds).reduce(|a, b| a.union(&b))
    }
}

/// 창이 캔버스의 어디를 보고 있는지 (창 왼쪽 위의 캔버스 좌표).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct View {
    pub offset: Pt,
}

impl View {
    pub fn to_canvas(self, x: i32, y: i32) -> Pt {
        Pt { x: x + self.offset.x, y: y + self.offset.y }
    }

    /// 그림을 화면에서 (dx, dy)만큼 끈다.
    pub fn drag(&mut self, dx: i32, dy: i32) {
        self.offset.x -= dx;
        self.offset.y -= dy;
    }

    /// 창 원점이 화면에서 `from`→`to`로 움직여도 그림이 화면의 같은 자리에 남게 한다.
    pub fn keep_on_screen(&mut self, from: Pt, to: Pt) {
        self.drag(from.x - to.x, from.y - to.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(x0: i32, y0: i32, x1: i32, y1: i32) -> Stroke {
        Stroke::new(vec![Pt { x: x0, y: y0 }, Pt { x: x1, y: y1 }], 0, 2).unwrap()
    }

    fn three_lines() -> Drawing {
        let mut d = Drawing::default();
        for y in [0, 100, 200] {
            d.add(line(0, y, 100, y));
        }
        d
    }

    #[test]
    fn test_undo_redo_add() {
        let mut d = three_lines();
        let all = d.strokes().to_vec();
        assert!(d.undo());
        assert_eq!(d.strokes(), &all[..2]);
        assert!(d.redo());
        assert_eq!(d.strokes(), &all[..]);
        assert!(!d.redo());
    }

    #[test]
    fn test_new_stroke_clears_redo() {
        let mut d = three_lines();
        d.undo();
        d.add(line(5, 5, 6, 6));
        assert!(!d.redo());
    }

    #[test]
    fn test_one_erase_drag_is_one_undo_and_keeps_order() {
        let mut d = three_lines();
        let all = d.strokes().to_vec();
        // 두 번에 나눠 움직이며 세 번째, 첫 번째 선을 지운다
        assert!(d.erase_along(Pt { x: 50, y: 210 }, Pt { x: 50, y: 190 }, 3).is_some());
        assert!(d.erase_along(Pt { x: 50, y: 10 }, Pt { x: 50, y: -10 }, 3).is_some());
        d.end_erase();
        assert_eq!(d.strokes(), &all[1..2]);
        d.undo();
        assert_eq!(d.strokes(), &all[..]);
        d.redo();
        assert_eq!(d.strokes(), &all[1..2]);
        d.undo();
        assert_eq!(d.strokes(), &all[..]);
    }

    #[test]
    fn test_erase_hits_crossing_and_near_only() {
        let mut d = three_lines();
        // 빠르게 움직여 양 끝점이 모두 선에서 멀어도 가로지르면 지운다
        assert!(d.erase_along(Pt { x: 50, y: -40 }, Pt { x: 50, y: 40 }, 1).is_some());
        assert!(d.erase_along(Pt { x: 50, y: 50 }, Pt { x: 60, y: 50 }, 10).is_none());
        assert_eq!(d.strokes().len(), 2);
    }

    #[test]
    fn test_erase_single_dot() {
        let mut d = Drawing::default();
        d.add(Stroke::new(vec![Pt { x: 10, y: 10 }], 0, 4).unwrap());
        assert!(d.erase_along(Pt { x: 14, y: 10 }, Pt { x: 14, y: 10 }, 3).is_some());
    }

    #[test]
    fn test_erase_miss_adds_no_undo_step() {
        let mut d = Drawing::default();
        d.add(line(0, 0, 10, 0));
        d.erase_along(Pt { x: 500, y: 500 }, Pt { x: 500, y: 500 }, 5);
        d.end_erase();
        d.undo();
        assert!(d.strokes().is_empty());
    }

    #[test]
    fn test_clear_undo_redo_keeps_order() {
        let mut d = three_lines();
        let all = d.strokes().to_vec();
        assert!(d.clear());
        assert!(!d.clear());
        d.undo();
        assert_eq!(d.strokes(), &all[..]);
        d.redo();
        assert!(d.strokes().is_empty());
        d.undo();
        assert_eq!(d.strokes(), &all[..]);
    }

    #[test]
    fn test_bounds_cover_all_strokes() {
        assert_eq!(Drawing::default().bounds(), None);
        let mut d = Drawing::default();
        d.add(line(-500, -20, -490, -20));
        d.add(line(900, 40, 910, 40));
        let b = d.bounds().unwrap();
        assert!(b.left < -500 && b.top < -20 && b.right > 910 && b.bottom > 40);
    }

    #[test]
    fn test_view_drag_and_keep_on_screen() {
        let mut v = View::default();
        v.drag(30, -10);
        assert_eq!(v.to_canvas(30, -10), Pt { x: 0, y: 0 });

        // 왼쪽 위 테두리를 끌어 원점이 움직여도 화면의 같은 점은 같은 캔버스 좌표
        let (from, to) = (Pt { x: 100, y: 100 }, Pt { x: 60, y: 130 });
        let before = v.to_canvas(300 - from.x, 300 - from.y);
        v.keep_on_screen(from, to);
        assert_eq!(v.to_canvas(300 - to.x, 300 - to.y), before);
    }
}
