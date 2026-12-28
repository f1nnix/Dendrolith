//! The lines beside the history.
//!
//! A commit stands in a lane. A lane waits for one commit; where several wait
//! for the same, they come together in it. A lane keeps its place as long as
//! it lives, so lines go straight down and bend only where something happens.

use crate::Oid;

/// Lanes further right aren't drawn, and aren't kept.
pub const MOST: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// From the top of the row to its bottom.
    Past,
    /// From the top into the commit.
    Into,
    /// From the commit to the bottom.
    Out,
}

/// A piece of a line in one row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seg {
    pub way: Way,
    pub lane: u8,
    pub color: u8,
}

#[derive(Clone, Copy)]
struct Lane {
    waits: Oid,
    color: u8,
}

#[derive(Default)]
pub struct Graph {
    lanes: Vec<Option<Lane>>,
    next: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dot {
    pub lane: u8,
    pub color: u8,
}

impl Graph {
    fn color(&mut self) -> u8 {
        let c = self.next;
        self.next = (self.next + 1) % 6;
        c
    }

    fn free(&mut self) -> usize {
        self.lanes.iter().position(|l| l.is_none()).unwrap_or_else(|| {
            self.lanes.push(None);
            self.lanes.len() - 1
        })
    }

    /// The next commit, with the pieces of its row put into `out`.
    pub fn add(&mut self, c: Oid, parents: &[Oid], out: &mut Vec<Seg>) -> Dot {
        let mut put = |way, lane: usize, color| {
            if lane < MOST {
                out.push(Seg { way, lane: lane as u8, color });
            }
        };
        let mut at = None;
        for (i, l) in self.lanes.iter_mut().enumerate() {
            let Some(x) = *l else { continue };
            if x.waits == c {
                put(Way::Into, i, x.color);
                if at.is_none() {
                    at = Some((i, x.color));
                }
                *l = None;
            } else {
                put(Way::Past, i, x.color);
            }
        }
        let (lane, color) = at.unwrap_or_else(|| (self.free(), self.color()));
        for (n, p) in parents.iter().enumerate() {
            if n == 0 {
                self.lanes[lane] = Some(Lane { waits: *p, color });
                put(Way::Out, lane, color);
            } else if let Some((i, l)) = self.lanes.iter().enumerate().find_map(|(i, l)| l.filter(|l| l.waits == *p).map(|l| (i, l))) {
                put(Way::Out, i, l.color);
            } else {
                let (i, k) = (self.free(), self.color());
                self.lanes[i] = Some(Lane { waits: *p, color: k });
                put(Way::Out, i, k);
            }
        }
        while self.lanes.last().is_some_and(|l| l.is_none()) {
            self.lanes.pop();
        }
        Dot { lane: lane.min(MOST) as u8, color }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn o(n: u8) -> Oid {
        Oid::parse(&format!("{n:02x}").repeat(20)).unwrap()
    }

    #[test]
    fn a_branch_leaves_and_comes_back() {
        // 4 merges 3 into 2; both come from 1.
        let mut g = Graph::default();
        let rows: Vec<(Dot, Vec<Seg>)> = [(4, vec![2, 3]), (3, vec![1]), (2, vec![1]), (1, vec![])]
            .iter()
            .map(|(c, p)| {
                let mut s = vec![];
                let d = g.add(o(*c), &p.iter().map(|p| o(*p)).collect::<Vec<_>>(), &mut s);
                (d, s)
            })
            .collect();
        assert_eq!(rows.iter().map(|r| r.0.lane).collect::<Vec<_>>(), [0, 1, 0, 0]);
        let seg = |way, lane, color| Seg { way, lane, color };
        assert_eq!(rows[0].1, [seg(Way::Out, 0, 0), seg(Way::Out, 1, 1)]);
        assert_eq!(rows[1].1, [seg(Way::Past, 0, 0), seg(Way::Into, 1, 1), seg(Way::Out, 1, 1)]);
        assert_eq!(rows[3].1, [seg(Way::Into, 0, 0), seg(Way::Into, 1, 1)]);
        assert!(g.lanes.is_empty());
    }
}
