//! Syzygy endgame tables through Fathom (MIT, vendor/fathom). The tables are never
//! bundled: the user downloads them and gives a folder; only that path is stored.
//! Win/draw/loss is probed inside the search; at the root, a position in the tables
//! is played straight from them (the move that keeps the result and wins fastest
//! under the 50-move rule).
use super::board::*;
use std::ffi::CString;
use std::os::raw::c_char;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::RwLock;

extern "C" {
    fn tb_init(path: *const c_char) -> bool;
    fn tb_free();
    fn tb_probe_wdl_impl(white: u64, black: u64, kings: u64, queens: u64, rooks: u64, bishops: u64, knights: u64, pawns: u64, ep: u32, turn: bool) -> u32;
    fn tb_probe_root_impl(white: u64, black: u64, kings: u64, queens: u64, rooks: u64, bishops: u64, knights: u64, pawns: u64, rule50: u32, ep: u32, turn: bool, results: *mut u32) -> u32;
    static TB_LARGEST: u32;
}

const FAILED: u32 = 0xFFFF_FFFF;
/// Results the tables know: a win beyond this many plies is still a win, ranked below mates.
pub const TB_WIN: i32 = super::search::MATE_BOUND - 1;

/// Pieces in the largest table loaded (0: none). Read on every probe, so atomic.
static LARGEST: AtomicU32 = AtomicU32::new(0);
/// Loading swaps Fathom's global state, so it waits for every probe (readers); the
/// root probe is not thread-safe in Fathom, so it takes the lock alone too.
static GATE: RwLock<()> = RwLock::new(());

/// Load the tables in `path` (folders separated by ';' on Windows, ':' elsewhere; empty
/// unloads). Returns the size of the largest table found.
pub fn set_path(path: &str) -> Result<u32, String> {
    let _g = GATE.write().unwrap_or_else(|e| e.into_inner());
    LARGEST.store(0, Ordering::SeqCst);
    let path = path.trim();
    if path.is_empty() {
        unsafe { tb_free() };
        return Ok(0);
    }
    let c = CString::new(path).map_err(|_| "the path has a NUL character".to_string())?;
    if !unsafe { tb_init(c.as_ptr()) } {
        return Err(format!("could not read endgame tables in {}", path));
    }
    let n = unsafe { TB_LARGEST };
    LARGEST.store(n, Ordering::SeqCst);
    Ok(n)
}

pub fn largest() -> u32 {
    LARGEST.load(Ordering::Relaxed)
}

/// Whether `b` may be looked up: few enough pieces and no castling rights.
#[inline]
pub fn fits(b: &Board) -> bool {
    let n = largest();
    n > 0 && b.castling == 0 && b.occ().count_ones() <= n
}

fn ep_of(b: &Board) -> u32 {
    if b.ep == NO_SQ {
        0
    } else {
        b.ep as u32
    }
}

/// -2 loss, -1 loss saved by the 50-move rule, 0 draw, 1 win spoiled by it, 2 win;
/// for the side to move. Only valid right after a capture or pawn move (Fathom's WDL
/// tables assume a fresh 50-move count), so callers check `halfmove == 0`.
pub fn probe_wdl(b: &Board) -> Option<i32> {
    let _g = GATE.read().unwrap_or_else(|e| e.into_inner());
    if largest() == 0 {
        return None;
    }
    let p = &b.pieces;
    let r = unsafe { tb_probe_wdl_impl(b.colors[WHITE], b.colors[BLACK], p[KING_T], p[QUEEN_T], p[ROOK_T], p[BISHOP_T], p[KNIGHT_T], p[PAWN_T], ep_of(b), b.stm == WHITE) };
    (r != FAILED).then(|| (r & 0xF) as i32 - 2)
}

/// The tables' move at the root and its result (-2..2 as in `probe_wdl`).
pub fn probe_root(b: &Board) -> Option<(Move, i32)> {
    if !fits(b) {
        return None;
    }
    let _g = GATE.write().unwrap_or_else(|e| e.into_inner());
    if largest() == 0 {
        return None;
    }
    let p = &b.pieces;
    let r = unsafe { tb_probe_root_impl(b.colors[WHITE], b.colors[BLACK], p[KING_T], p[QUEEN_T], p[ROOK_T], p[BISHOP_T], p[KNIGHT_T], p[PAWN_T], b.halfmove as u32, ep_of(b), b.stm == WHITE, std::ptr::null_mut()) };
    if r == FAILED {
        return None;
    }
    let (from, to, promo) = (((r >> 10) & 0x3F) as usize, ((r >> 4) & 0x3F) as usize, (r >> 16) & 7);
    // Fathom's promotion codes: 1 queen, 2 rook, 3 bishop, 4 knight.
    let promo_t = match promo {
        1 => Some(QUEEN_T),
        2 => Some(ROOK_T),
        3 => Some(BISHOP_T),
        4 => Some(KNIGHT_T),
        _ => None,
    };
    let m = b.legal_moves().into_iter().find(|m| m.from() == from && m.to() == to && (!m.is_promo() || Some(m.promo_type()) == promo_t))?;
    Some((m, (r & 0xF) as i32 - 2))
}

/// A table result as a search score from `ply`.
#[inline]
pub fn score(wdl: i32, ply: usize) -> i32 {
    match wdl {
        2 => TB_WIN - ply as i32,
        -2 => -TB_WIN + ply as i32,
        // Wins and losses the 50-move rule turns into draws: a hair from zero.
        w => w,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs only with tables present: FORGEMAX_SYZYGY=<folder> cargo test syzygy
    #[test]
    fn tables_answer_when_present() {
        let Ok(path) = std::env::var("FORGEMAX_SYZYGY") else { return };
        assert!(set_path(&path).unwrap() >= 3);
        let won = Board::from_fen("8/8/8/8/8/8/2k5/K6Q w - - 0 1").unwrap();
        assert_eq!(probe_wdl(&won), Some(2));
        let draw = Board::from_fen("8/8/8/8/8/8/2k5/K6N w - - 0 1").unwrap();
        assert_eq!(probe_wdl(&draw), Some(0));
        let (m, wdl) = probe_root(&Board::from_fen("4k3/8/4K3/4P3/8/8/8/8 w - - 0 1").unwrap()).unwrap();
        assert!(wdl >= 1, "KPK, king on the sixth in front of the pawn, is a win, got {} ({})", wdl, m.uci());
        set_path("").unwrap();
    }
}
