//! Engine Lab probes of one search: the recorded search tree, where the time goes
//! (time profile), what the transposition table holds, and the evaluation split
//! into its terms. All run on this computer on demand.
use crate::core::notation::{from_fen, san};
use crate::core::rules::{Move, Position, Rules};
use crate::engines::internal::eval::{evaluate, EvalParams, EvalTables};
use crate::engines::internal::tree::{cause, Recorder};
use crate::engines::internal::{tune, InternalEngine, Limits, SearchFeatures};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeNodeView {
    pub parent: i64,
    /// SAN of the move into this node ("" for the root, "null" for a null move).
    pub san: String,
    pub uci: String,
    pub depth: i32,
    pub alpha: i32,
    pub beta: i32,
    pub score: i32,
    pub cause: &'static str,
    pub reduced: i32,
    pub extended: i32,
    pub research: bool,
    /// A singular-extension check of the parent's remembered move (same position).
    pub singular: bool,
    pub order: u32,
    pub children: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeView {
    pub fen: String,
    pub depth: u32,
    pub nodes: Vec<TreeNodeView>,
    /// Nodes visited after the recording cap.
    pub dropped: u64,
    pub total_nodes: u64,
    pub best: String,
    pub score: i32,
}

/// Search `fen` to `depth` (earlier depths unrecorded, to fill the table as a real
/// search would) and return the last iteration's tree with moves in SAN.
pub fn tree(rules: &Arc<Rules>, fen: &str, depth: u32, features: SearchFeatures) -> Result<TreeView, String> {
    let pos = from_fen(rules, fen)?;
    let depth = depth.clamp(2, 9);
    let mut e = InternalEngine::with_features(rules.clone(), SearchFeatures { threads: 1, ..features });
    e.tree = Some(Recorder::new());
    e.tree_depth = depth;
    let res = e.search(&pos, &[pos.hash], Limits { max_depth: depth, max_nodes: u64::MAX, move_time_ms: 60_000 }, false, None);
    let rec = e.tree.take().unwrap_or_default();
    let nodes = label(rules, &pos, &rec);
    let best = res.moves.first().map(|m| san(rules, &pos, m.mv, &rules.legal_moves(&pos))).unwrap_or_default();
    Ok(TreeView { fen: fen.to_string(), depth: res.depth, dropped: rec.dropped, total_nodes: res.nodes, nodes, best, score: res.moves.first().map(|m| m.score).unwrap_or(0) })
}

/// Positions and SAN for every recorded node (parents always come first).
fn label(rules: &Arc<Rules>, root: &Position, rec: &Recorder) -> Vec<TreeNodeView> {
    let n = rec.nodes.len();
    let mut pos: Vec<Position> = Vec::with_capacity(n);
    let mut legal: HashMap<u32, Vec<Move>> = HashMap::new();
    let mut children = vec![0u32; n];
    let mut out = Vec::with_capacity(n);
    for (i, node) in rec.nodes.iter().enumerate() {
        if i == 0 {
            pos.push(*root);
            out.push(TreeNodeView { parent: -1, san: String::new(), uci: String::new(), depth: node.depth as i32, alpha: 0, beta: 0, score: 0, cause: cause::NAMES[cause::SEARCHED as usize], reduced: 0, extended: 0, research: false, singular: false, order: 0, children: 0 });
            continue;
        }
        let parent = node.parent as usize;
        children[parent] += 1;
        let pp = pos[parent];
        // A singular check searches the parent's own position again.
        let singular = node.research && node.order == 0 && !node.mv.is_null() && rec.nodes[parent].mv == node.mv && parent != 0;
        let (p, s, u) = if singular {
            (pp, String::new(), String::new())
        } else if node.mv.is_null() {
            let mut c = pp;
            rules.force_side(&mut c, rules.next_team(&pp, pp.side as usize));
            (c, "null".into(), String::new())
        } else {
            let l = legal.entry(node.parent).or_insert_with(|| rules.legal_moves(&pp));
            let s = if l.contains(&node.mv) { san(rules, &pp, node.mv, l) } else { rules.uci(node.mv) };
            let mut c = pp;
            rules.apply(&mut c, node.mv, None);
            (c, s, rules.uci(node.mv))
        };
        pos.push(p);
        out.push(TreeNodeView {
            parent: parent as i64,
            san: s,
            uci: u,
            depth: node.depth as i32,
            alpha: node.alpha,
            beta: node.beta,
            score: node.score,
            cause: cause::NAMES.get(node.cause as usize).copied().unwrap_or("searched"),
            reduced: node.reduced as i32,
            extended: node.extended as i32,
            research: node.research,
            singular,
            order: node.order as u32,
            children: 0,
        });
    }
    for (o, c) in out.iter_mut().zip(children) {
        o.children = c;
    }
    out
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TtView {
    pub census: tune::TtCensus,
    pub stores: u64,
    pub replaced: u64,
    pub millis: u64,
    pub nodes: u64,
    pub depth: u32,
    /// Smallest table (MB) that would stay about half full for a move of `move_ms`.
    pub recommend_mb: u16,
    pub move_ms: u64,
}

/// Fill a table of `hash_mb` with one search of the busy middlegame and look inside it.
pub fn tt(rules: &Arc<Rules>, fen: &str, features: SearchFeatures, move_ms: u64) -> Result<TtView, String> {
    let pos = from_fen(rules, fen)?;
    let move_ms = move_ms.clamp(100, 60_000);
    let mut e = InternalEngine::with_features(rules.clone(), SearchFeatures { threads: 1, ..features });
    let res = e.search(&pos, &[pos.hash], Limits { max_depth: 64, max_nodes: u64::MAX, move_time_ms: move_ms }, false, None);
    let census = e.tt_census();
    // Writes per move at this speed, 16 bytes each, kept under half full.
    let per_move = res.stats.tt_stores as f64 * move_ms as f64 / res.millis.max(1) as f64;
    let need_mb = per_move * 16.0 * 2.0 / (1024.0 * 1024.0);
    let recommend_mb = [1u16, 2, 4, 8, 16, 32, 64, 128, 256, 512].into_iter().find(|&m| m as f64 >= need_mb).unwrap_or(512);
    Ok(TtView { census, stores: res.stats.tt_stores, replaced: res.stats.tt_replaced, millis: res.millis, nodes: res.nodes, depth: res.depth, recommend_mb, move_ms })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalTerm {
    pub key: &'static str,
    /// Centipawns for White.
    pub white: i32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EvalSplit {
    pub fen: String,
    pub total: i32,
    pub terms: Vec<EvalTerm>,
}

/// The static evaluation of `fen` split into its terms (each term is what the
/// total loses when that weight is set to zero; "other" is what remains).
pub fn eval_split(rules: &Arc<Rules>, fen: &str, params: EvalParams) -> Result<EvalSplit, String> {
    let pos = from_fen(rules, fen)?;
    let t = EvalTables::new(rules);
    let white = |p: &EvalParams| evaluate(rules, &t, p, &pos, 0);
    let total = white(&params);
    let without = |f: &dyn Fn(&mut EvalParams)| {
        let mut p = params;
        f(&mut p);
        total - white(&p)
    };
    let mut terms = vec![
        EvalTerm { key: "material", white: without(&|p| p.material = 0) },
        EvalTerm { key: "pst", white: without(&|p| p.pst = 0) },
        EvalTerm { key: "mobility", white: without(&|p| p.mobility = 0) },
        EvalTerm {
            key: "king",
            white: without(&|p| {
                p.king_shield = 0;
                p.king_danger = 0;
                p.king_attack = 0;
            }),
        },
        EvalTerm { key: "pawns", white: without(&|p| p.pawns = 0) },
    ];
    let sum: i32 = terms.iter().map(|t| t.white).sum();
    terms.push(EvalTerm { key: "other", white: total - sum });
    Ok(EvalSplit { fen: fen.to_string(), total, terms })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MID: &str = "r1bq1rk1/pp2bppp/2n1pn2/3p4/2PP4/2N1PN2/PP3PPP/R2QKB1R w KQ - 0 8";

    #[test]
    fn the_tree_links_moves_and_explains_every_node() {
        let rules = Arc::new(crate::core::standard_rules());
        let v = tree(&rules, MID, 5, SearchFeatures::default()).unwrap();
        assert!(v.nodes.len() > 50 && v.nodes.len() <= crate::engines::internal::tree::CAP);
        assert_eq!(v.nodes[0].parent, -1);
        assert!(v.nodes.iter().skip(1).all(|n| n.parent >= 0 && (n.parent as usize) < v.nodes.len()));
        let root_kids: Vec<_> = v.nodes.iter().filter(|n| n.parent == 0).collect();
        assert!(root_kids.len() >= rules.legal_moves(&from_fen(&rules, MID).unwrap()).len(), "every root move is in the tree");
        assert!(root_kids.iter().all(|n| !n.san.is_empty()));
        assert!(v.nodes.iter().any(|n| n.cause == "failHigh") && v.nodes.iter().any(|n| n.cause == "quiescence"));
        assert!(!v.best.is_empty());
    }

    #[test]
    fn the_table_census_and_the_eval_split_add_up() {
        let rules = Arc::new(crate::core::standard_rules());
        let v = tt(&rules, MID, SearchFeatures { hash_mb: 1, ..SearchFeatures::default() }, 300).unwrap();
        assert!(v.census.used > 0 && v.census.used <= v.census.slots);
        assert_eq!(v.census.exact + v.census.lower + v.census.upper, v.census.used);
        assert_eq!(v.census.by_depth.iter().sum::<u64>(), v.census.used);
        assert!(v.stores >= v.replaced && v.recommend_mb >= 1);
        let e = eval_split(&rules, "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2", EvalParams::default()).unwrap();
        assert_eq!(e.terms.iter().map(|t| t.white).sum::<i32>(), e.total);
        let up = eval_split(&rules, "4k3/8/8/8/8/8/8/3QK3 w - - 0 1", EvalParams::default()).unwrap();
        assert!(up.terms[0].white > 800, "a queen up is mostly material: {:?}", up.terms);
    }
}
