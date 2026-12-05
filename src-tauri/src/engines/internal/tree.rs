//! Search tree recorder for the Engine Lab's tree explorer: every node the last
//! iteration of a search visited (up to a cap), with the window it was searched
//! with, its score, and why it ended (cut by the table, pruned, failed high...).
//! Only a Lab request turns it on; normal searches never pay for it.
use crate::core::rules::Move;

/// Most nodes kept; later ones are only counted.
pub const CAP: usize = 20_000;

/// Why a node ended.
pub mod cause {
    pub const SEARCHED: u8 = 0;
    pub const FAIL_HIGH: u8 = 1;
    pub const FAIL_LOW: u8 = 2;
    pub const TT_CUT: u8 = 3;
    pub const REVERSE_FUTILITY: u8 = 4;
    pub const NULL_MOVE: u8 = 5;
    pub const PROBCUT: u8 = 6;
    pub const LATE_MOVE_PRUNED: u8 = 7;
    pub const FUTILITY_PRUNED: u8 = 8;
    pub const HANGING_PRUNED: u8 = 9;
    pub const QUIESCENCE: u8 = 10;
    pub const DRAW: u8 = 11;
    pub const TERMINAL: u8 = 12;
    pub const STOPPED: u8 = 13;
    pub const SEE_PRUNED: u8 = 14;
    pub const RAZORED: u8 = 15;
    pub const NAMES: [&str; 16] = [
        "searched", "failHigh", "failLow", "ttCut", "reverseFutility", "nullMove", "probcut", "lateMovePruned", "futilityPruned", "hangingPruned", "quiescence", "draw", "terminal", "stopped", "seePruned", "razored",
    ];
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Node {
    /// Index of the parent (u32::MAX for the root).
    pub parent: u32,
    pub mv: Move,
    pub depth: i8,
    pub alpha: i32,
    pub beta: i32,
    /// From the side to move at this node; pruned moves keep 0.
    pub score: i32,
    pub cause: u8,
    /// Plies taken off by late move reductions, and added by extensions.
    pub reduced: i8,
    pub extended: i8,
    /// A second search of the same move (wider window or full depth).
    pub research: bool,
    /// The move's place in its parent's ordered list (1 = tried first).
    pub order: u16,
}

pub struct Recorder {
    pub nodes: Vec<Node>,
    stack: Vec<u32>,
    /// Nodes visited after the cap was reached.
    pub dropped: u64,
}

/// What the parent says about the next child before searching it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Pending {
    pub reduced: i8,
    pub extended: i8,
    pub research: bool,
    pub order: u16,
}

impl Default for Recorder {
    fn default() -> Self {
        Self::new()
    }
}

impl Recorder {
    pub fn new() -> Recorder {
        let root = Node { parent: u32::MAX, mv: Move::NULL, ..Node::default() };
        Recorder { nodes: vec![root], stack: vec![0], dropped: 0 }
    }

    fn parent(&self) -> u32 {
        *self.stack.last().unwrap_or(&0)
    }

    pub fn enter(&mut self, mv: Move, depth: i32, alpha: i32, beta: i32, p: Pending) {
        if self.nodes.len() >= CAP || self.parent() == u32::MAX {
            self.dropped += 1;
            self.stack.push(u32::MAX);
            return;
        }
        let id = self.nodes.len() as u32;
        self.nodes.push(Node { parent: self.parent(), mv, depth: depth.clamp(-1, 120) as i8, alpha, beta, score: 0, cause: cause::SEARCHED, reduced: p.reduced, extended: p.extended, research: p.research, order: p.order });
        self.stack.push(id);
    }

    pub fn leave(&mut self, score: i32, why: u8) {
        if let Some(id) = self.stack.pop() {
            if let Some(n) = self.nodes.get_mut(id as usize) {
                n.score = score;
                n.cause = why;
            }
        }
    }

    /// A move skipped without a search (late move, futility or hanging-move pruning).
    pub fn pruned(&mut self, mv: Move, depth: i32, why: u8, order: u16) {
        if self.nodes.len() >= CAP || self.parent() == u32::MAX {
            self.dropped += 1;
            return;
        }
        self.nodes.push(Node { parent: self.parent(), mv, depth: depth.clamp(-1, 120) as i8, cause: why, order, ..Node::default() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_link_to_parents_and_the_cap_holds() {
        let mut r = Recorder::new();
        let m = Move { from: 1, to: 2, promo: 0, flags: 0 };
        r.enter(m, 3, -10, 10, Pending { order: 1, ..Pending::default() });
        r.pruned(m, 2, cause::FUTILITY_PRUNED, 4);
        r.enter(m, 2, -10, -9, Pending::default());
        r.leave(7, cause::FAIL_HIGH);
        r.leave(-7, cause::FAIL_LOW);
        assert_eq!(r.nodes.len(), 4);
        assert_eq!((r.nodes[1].parent, r.nodes[2].parent, r.nodes[3].parent), (0, 1, 1));
        assert_eq!((r.nodes[1].cause, r.nodes[3].score), (cause::FAIL_LOW, 7));
        while r.nodes.len() < CAP {
            r.pruned(m, 1, cause::LATE_MOVE_PRUNED, 9);
        }
        r.enter(m, 1, 0, 1, Pending::default());
        r.pruned(m, 1, cause::LATE_MOVE_PRUNED, 9);
        r.leave(0, cause::SEARCHED);
        assert_eq!((r.nodes.len(), r.dropped), (CAP, 2));
    }
}
