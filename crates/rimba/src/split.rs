//! Split view's layout (kaizen run 2026-12-11-tab-tearout-split): up to three tabs' pages shown
//! side by side or stacked in the page's area. A tiny tree: a split of two parts, where one part
//! may itself be split once more. Pure: no CEF, no X; `tabs.rs` keeps one per window and
//! `views.rs` places the pages in the rectangles it gives.

/// The most pages one split shows.
pub const MAX_PANES: usize = 3;
/// The gap between two panes, which is also the divider's grab area (px).
pub const GAP: i32 = 6;
/// No pane is made smaller than this share of its split.
pub const MIN_FRAC: f32 = 0.2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    /// Side by side: `a` on the left, `b` on the right.
    Row,
    /// Stacked: `a` on top, `b` below.
    Column,
}

/// Where a dropped tab goes, relative to the pane it is dropped on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Node {
    Tab(u32),
    Split {
        dir: Dir,
        /// `a`'s share of the space (0..1).
        frac: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct R {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl R {
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// A divider: where it is, which way it splits, and the path to its split (0 = `a`, 1 = `b`).
#[derive(Clone, PartialEq, Debug)]
pub struct Divider {
    pub rect: R,
    pub dir: Dir,
    pub path: Vec<u8>,
    /// The split's whole area, to turn a pointer position into a share.
    pub area: R,
}

impl Node {
    pub fn tabs(&self) -> Vec<u32> {
        match self {
            Node::Tab(t) => vec![*t],
            Node::Split { a, b, .. } => {
                let mut v = a.tabs();
                v.extend(b.tabs());
                v
            }
        }
    }

    pub fn contains(&self, tab: u32) -> bool {
        self.tabs().contains(&tab)
    }

    pub fn is_split(&self) -> bool {
        matches!(self, Node::Split { .. })
    }

    /// Put `new` beside pane `target` on its `edge`. False (nothing changed) when `target` is not
    /// here, `new` already is, or the split is full.
    pub fn insert(&mut self, target: u32, edge: Edge, new: u32) -> bool {
        if self.contains(new) || !self.contains(target) || self.tabs().len() >= MAX_PANES {
            return false;
        }
        self.insert_at(target, edge, new)
    }

    fn insert_at(&mut self, target: u32, edge: Edge, new: u32) -> bool {
        match self {
            Node::Tab(t) if *t == target => {
                let (dir, first) = match edge {
                    Edge::Left => (Dir::Row, true),
                    Edge::Right => (Dir::Row, false),
                    Edge::Top => (Dir::Column, true),
                    Edge::Bottom => (Dir::Column, false),
                };
                let (a, b) = if first { (new, target) } else { (target, new) };
                *self = Node::Split {
                    dir,
                    frac: 0.5,
                    a: Box::new(Node::Tab(a)),
                    b: Box::new(Node::Tab(b)),
                };
                true
            }
            Node::Tab(_) => false,
            Node::Split { a, b, .. } => {
                a.insert_at(target, edge, new) || b.insert_at(target, edge, new)
            }
        }
    }

    /// Take `tab` out; the part left takes its place. None when nothing is left.
    pub fn remove(self, tab: u32) -> Option<Node> {
        match self {
            Node::Tab(t) if t == tab => None,
            Node::Tab(_) => Some(self),
            Node::Split { dir, frac, a, b } => match (a.remove(tab), b.remove(tab)) {
                (Some(a), Some(b)) => Some(Node::Split {
                    dir,
                    frac,
                    a: Box::new(a),
                    b: Box::new(b),
                }),
                (Some(only), None) | (None, Some(only)) => Some(only),
                (None, None) => None,
            },
        }
    }

    /// Swap tab `old` for `new` in its place (a tab dropped on a pane's middle).
    pub fn replace(&mut self, old: u32, new: u32) -> bool {
        if self.contains(new) {
            return false;
        }
        match self {
            Node::Tab(t) if *t == old => {
                *t = new;
                true
            }
            Node::Tab(_) => false,
            Node::Split { a, b, .. } => a.replace(old, new) || b.replace(old, new),
        }
    }

    /// Each pane's rectangle in `area`, with a `GAP` between neighbours.
    pub fn rects(&self, area: R) -> Vec<(u32, R)> {
        match self {
            Node::Tab(t) => vec![(*t, area)],
            Node::Split { dir, frac, a, b } => {
                let (ra, rb, _) = cut(area, *dir, *frac);
                let mut v = a.rects(ra);
                v.extend(b.rects(rb));
                v
            }
        }
    }

    /// The dividers between panes in `area`.
    pub fn dividers(&self, area: R) -> Vec<Divider> {
        let mut out = Vec::new();
        self.dividers_into(area, &mut Vec::new(), &mut out);
        out
    }

    fn dividers_into(&self, area: R, path: &mut Vec<u8>, out: &mut Vec<Divider>) {
        if let Node::Split { dir, frac, a, b } = self {
            let (ra, rb, gap) = cut(area, *dir, *frac);
            out.push(Divider {
                rect: gap,
                dir: *dir,
                path: path.clone(),
                area,
            });
            path.push(0);
            a.dividers_into(ra, path, out);
            path.pop();
            path.push(1);
            b.dividers_into(rb, path, out);
            path.pop();
        }
    }

    /// Set the share of the split at `path`, kept within `MIN_FRAC..1 - MIN_FRAC`.
    pub fn set_frac(&mut self, path: &[u8], value: f32) -> bool {
        match self {
            Node::Tab(_) => false,
            Node::Split { frac, a, b, .. } => match path.split_first() {
                None => {
                    *frac = value.clamp(MIN_FRAC, 1.0 - MIN_FRAC);
                    true
                }
                Some((0, rest)) => a.set_frac(rest, value),
                Some((_, rest)) => b.set_frac(rest, value),
            },
        }
    }

    /// Text form for the session: `7`, `R0.50(7,9)`, `C0.40(7,R0.50(9,11))`.
    pub fn encode(&self) -> String {
        match self {
            Node::Tab(t) => t.to_string(),
            Node::Split { dir, frac, a, b } => format!(
                "{}{:.3}({},{})",
                if *dir == Dir::Row { 'R' } else { 'C' },
                frac,
                a.encode(),
                b.encode()
            ),
        }
    }

    pub fn decode(s: &str) -> Option<Node> {
        let (n, rest) = parse(s.trim())?;
        (rest.is_empty() && n.tabs().len() <= MAX_PANES && no_repeats(&n.tabs())).then_some(n)
    }
}

fn no_repeats(v: &[u32]) -> bool {
    v.iter().enumerate().all(|(i, t)| !v[..i].contains(t))
}

fn parse(s: &str) -> Option<(Node, &str)> {
    let dir = match s.chars().next()? {
        'R' => Some(Dir::Row),
        'C' => Some(Dir::Column),
        _ => None,
    };
    match dir {
        None => {
            let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
            let t = s[..end].parse().ok()?;
            Some((Node::Tab(t), &s[end..]))
        }
        Some(dir) => {
            let open = s.find('(')?;
            let frac: f32 = s[1..open].parse().ok()?;
            let (a, rest) = parse(&s[open + 1..])?;
            let rest = rest.strip_prefix(',')?;
            let (b, rest) = parse(rest)?;
            let rest = rest.strip_prefix(')')?;
            Some((
                Node::Split {
                    dir,
                    frac: frac.clamp(MIN_FRAC, 1.0 - MIN_FRAC),
                    a: Box::new(a),
                    b: Box::new(b),
                },
                rest,
            ))
        }
    }
}

/// `area` cut in two at `frac`, and the gap between the parts.
fn cut(area: R, dir: Dir, frac: f32) -> (R, R, R) {
    match dir {
        Dir::Row => {
            let room = (area.w - GAP).max(2);
            let wa = ((room as f32) * frac).round() as i32;
            let a = R { w: wa, ..area };
            let gap = R {
                x: area.x + wa,
                w: GAP,
                ..area
            };
            let b = R {
                x: area.x + wa + GAP,
                w: room - wa,
                ..area
            };
            (a, b, gap)
        }
        Dir::Column => {
            let room = (area.h - GAP).max(2);
            let ha = ((room as f32) * frac).round() as i32;
            let a = R { h: ha, ..area };
            let gap = R {
                y: area.y + ha,
                h: GAP,
                ..area
            };
            let b = R {
                y: area.y + ha + GAP,
                h: room - ha,
                ..area
            };
            (a, b, gap)
        }
    }
}

/// Which edge of `r` the point is nearest, or None in its middle (the inner 40 %, which swaps the
/// pane's tab instead). Used while a tab is dragged over a pane.
pub fn edge_at(r: R, x: i32, y: i32) -> Option<Edge> {
    if !r.contains(x, y) {
        return None;
    }
    let fx = (x - r.x) as f32 / r.w.max(1) as f32;
    let fy = (y - r.y) as f32 / r.h.max(1) as f32;
    let d = [
        (fx, Edge::Left),
        (1.0 - fx, Edge::Right),
        (fy, Edge::Top),
        (1.0 - fy, Edge::Bottom),
    ];
    let (near, edge) = d
        .iter()
        .copied()
        .fold((f32::MAX, Edge::Left), |m, c| if c.0 < m.0 { c } else { m });
    (near < 0.3).then_some(edge)
}

/// The half of `r` a tab dropped on `edge` would take: what the drop outline shows.
pub fn half(r: R, edge: Edge) -> R {
    match edge {
        Edge::Left => R { w: r.w / 2, ..r },
        Edge::Right => R {
            x: r.x + r.w - r.w / 2,
            w: r.w / 2,
            ..r
        },
        Edge::Top => R { h: r.h / 2, ..r },
        Edge::Bottom => R {
            y: r.y + r.h - r.h / 2,
            h: r.h / 2,
            ..r
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: R = R {
        x: 0,
        y: 0,
        w: 1006,
        h: 806,
    };

    #[test]
    fn a_drop_on_each_edge_splits_that_way() {
        for (edge, dir, first) in [
            (Edge::Left, Dir::Row, 2),
            (Edge::Right, Dir::Row, 1),
            (Edge::Top, Dir::Column, 2),
            (Edge::Bottom, Dir::Column, 1),
        ] {
            let mut n = Node::Tab(1);
            assert!(n.insert(1, edge, 2));
            match &n {
                Node::Split { dir: d, a, .. } => {
                    assert_eq!(*d, dir);
                    assert_eq!(**a, Node::Tab(first));
                }
                _ => panic!(),
            }
        }
    }

    #[test]
    fn three_panes_at_most() {
        let mut n = Node::Tab(1);
        assert!(n.insert(1, Edge::Right, 2));
        assert!(n.insert(2, Edge::Bottom, 3));
        assert_eq!(n.tabs(), vec![1, 2, 3]);
        assert!(!n.insert(3, Edge::Left, 4));
        assert!(
            !n.insert(1, Edge::Left, 2),
            "a tab already there is refused"
        );
        assert!(!n.insert(9, Edge::Left, 5), "an unknown target is refused");
        assert_eq!(n.encode(), "R0.500(1,C0.500(2,3))");
    }

    #[test]
    fn rects_fill_the_area_with_gaps() {
        let mut n = Node::Tab(1);
        n.insert(1, Edge::Right, 2);
        n.insert(2, Edge::Bottom, 3);
        let r = n.rects(AREA);
        assert_eq!(
            r[0],
            (
                1,
                R {
                    x: 0,
                    y: 0,
                    w: 500,
                    h: 806
                }
            )
        );
        assert_eq!(
            r[1],
            (
                2,
                R {
                    x: 506,
                    y: 0,
                    w: 500,
                    h: 400
                }
            )
        );
        assert_eq!(
            r[2],
            (
                3,
                R {
                    x: 506,
                    y: 406,
                    w: 500,
                    h: 400
                }
            )
        );
        let d = n.dividers(AREA);
        assert_eq!(d.len(), 2);
        assert_eq!(
            d[0].rect,
            R {
                x: 500,
                y: 0,
                w: GAP,
                h: 806
            }
        );
        assert_eq!(d[1].path, vec![1]);
    }

    #[test]
    fn removing_collapses() {
        let mut n = Node::Tab(1);
        n.insert(1, Edge::Right, 2);
        n.insert(2, Edge::Bottom, 3);
        let n = n.remove(2).unwrap();
        assert_eq!(n.encode(), "R0.500(1,3)");
        let n = n.remove(1).unwrap();
        assert_eq!(n, Node::Tab(3));
        assert!(n.remove(3).is_none());
    }

    #[test]
    fn resize_is_clamped() {
        let mut n = Node::Tab(1);
        n.insert(1, Edge::Right, 2);
        n.set_frac(&[], 0.05);
        assert_eq!(n.encode(), "R0.200(1,2)");
        n.set_frac(&[], 0.95);
        assert_eq!(n.encode(), "R0.800(1,2)");
    }

    #[test]
    fn encode_round_trips_and_bad_text_is_refused() {
        let s = "C0.400(7,R0.500(9,11))";
        assert_eq!(Node::decode(s).unwrap().encode(), s);
        assert_eq!(Node::decode("5"), Some(Node::Tab(5)));
        for bad in [
            "",
            "R0.5(1,",
            "R0.5(1,1)",
            "R0.5(1,R0.5(2,C0.5(3,4)))",
            "X1",
            "R0.5(1,2)junk",
        ] {
            assert!(Node::decode(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn edges_and_halves() {
        let r = R {
            x: 100,
            y: 100,
            w: 1000,
            h: 800,
        };
        assert_eq!(edge_at(r, 120, 500), Some(Edge::Left));
        assert_eq!(edge_at(r, 1090, 500), Some(Edge::Right));
        assert_eq!(edge_at(r, 600, 110), Some(Edge::Top));
        assert_eq!(edge_at(r, 600, 890), Some(Edge::Bottom));
        assert_eq!(edge_at(r, 600, 500), None);
        assert_eq!(edge_at(r, 50, 50), None);
        assert_eq!(
            half(r, Edge::Right),
            R {
                x: 600,
                y: 100,
                w: 500,
                h: 800
            }
        );
    }

    #[test]
    fn replace_swaps_a_pane() {
        let mut n = Node::Tab(1);
        n.insert(1, Edge::Right, 2);
        assert!(n.replace(2, 5));
        assert_eq!(n.tabs(), vec![1, 5]);
        assert!(!n.replace(1, 5), "a tab already shown is refused");
    }
}
