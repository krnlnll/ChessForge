//! JSON descriptors for pieces and boards. Every piece (standard or custom) and
//! every board is DATA; `rules.rs` compiles these into fast lookup tables.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

fn yes() -> bool {
    true
}
fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PatternKind {
    /// Slides along each offset until blocked (rook, bishop, queen).
    #[default]
    Rider,
    /// Jumps straight to each offset (knight, king, Alien).
    Leaper,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Symmetry {
    /// Offsets used exactly as written.
    #[default]
    None,
    /// Adds the left/right mirror of each offset.
    Mirror,
    /// Adds all 8 rotations/reflections of each offset.
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum MoveMode {
    /// canMove + canCapture.
    #[default]
    Both,
    /// canMove only (pawn push).
    Move,
    /// mustCapture (pawn diagonal).
    Capture,
}

/// One movement pattern. Offsets are in the TEAM frame: +y is "forward" for the
/// team that owns the piece, +x is that team's right hand. So a pawn written as
/// (0,1) walks toward the enemy for every team on every board orientation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pattern {
    #[serde(default)]
    pub kind: PatternKind,
    pub offsets: Vec<[i32; 2]>,
    #[serde(default)]
    pub symmetry: Symmetry,
    #[serde(default)]
    pub mode: MoveMode,
    /// Riders: minimum / maximum steps (max None = unlimited).
    #[serde(default = "one")]
    pub min_steps: u32,
    #[serde(default)]
    pub max_steps: Option<u32>,
    /// Leapers: ignore pieces in between (true for knight/Alien). When false
    /// the straight/diagonal path to the target must be empty.
    #[serde(default = "yes")]
    pub jumps: bool,
    /// Only while the piece has never moved.
    #[serde(default)]
    pub first_move_only: bool,
    /// Only from this team-frame rank (0 = the team's back rank).
    #[serde(default)]
    pub from_rank: Option<u32>,
    /// A move of 2+ steps leaves an en-passant target behind.
    #[serde(default)]
    pub double_step: bool,
    /// This capture pattern may capture en passant.
    #[serde(default)]
    pub en_passant: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum CaptureEffect {
    /// The captured piece is removed; the capturer lands on its square.
    #[default]
    NormalCapture,
    /// Normal capture, then a copy of the captured piece is created for the
    /// capturer's team on the first empty square adjacent to the landing square.
    CloneToMyTeam,
    /// The capturer stays home; the target switches to the capturer's team.
    Convert,
    /// Target, capturer and every non-royal piece adjacent to the target vanish.
    Explode,
    /// Normal capture; enemy pieces adjacent to the landing square skip their next turn.
    Freeze,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
    #[default]
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PieceDesc {
    pub id: String,
    pub name: String,
    /// Draw this piece with another piece's art (e.g. a horde pawn looks like a pawn).
    #[serde(default)]
    pub looks_like: Option<String>,
    /// One uppercase letter used in notation and board layouts.
    pub symbol: String,
    /// Path to an SVG, relative to the mod folder (resolved by the mod loader).
    #[serde(default)]
    pub art: Option<String>,
    /// Inline SVG markup (filled by the loader from `art`).
    #[serde(default)]
    pub svg: Option<String>,
    /// Material value in centipawns (used by the internal engine).
    pub value: i32,
    #[serde(default)]
    pub royal: bool,
    #[serde(default)]
    pub role: Role,
    pub moves: Vec<Pattern>,
    #[serde(default)]
    pub on_capture: CaptureEffect,
    /// Promotes on the board's promotion rank.
    #[serde(default)]
    pub promotes: bool,
    /// Royal piece that may castle with a `castlePartner`.
    #[serde(default)]
    pub castles: bool,
    #[serde(default)]
    pub castle_partner: bool,
    /// Moving this piece resets the 50-move counter (pawns).
    #[serde(default)]
    pub resets_fifty: bool,
    /// A lone minor piece cannot mate (insufficient material rule).
    #[serde(default)]
    pub minor: bool,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Facing {
    #[default]
    North,
    South,
    East,
    West,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamDesc {
    pub name: String,
    pub color: String,
    /// Square boards: the direction this team's pawns walk.
    #[serde(default)]
    pub forward: Facing,
    /// Hex boards: the team's frame is the base frame turned by this many 60° steps
    /// (0, 2, 4 for three players facing the centre). Ignored on square boards.
    #[serde(default)]
    pub turn: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum RoyalRule {
    /// Classic: you may not leave your royal attacked; no moves + check = loss.
    #[default]
    Checkmate,
    /// Royal can be captured; capturing it eliminates that team. Last team standing wins.
    Capture,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardDesc {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub width: u32,
    pub height: u32,
    /// Hexagonal cells in axial coordinates (x = q, y = r): six neighbours
    /// (1,0) (0,1) (-1,1) (-1,0) (0,-1) (1,-1). Pieces must list explicit offsets.
    #[serde(default)]
    pub hex: bool,
    pub teams: Vec<TeamDesc>,
    /// Rows from TOP (y = height-1) to bottom (y = 0). Whitespace separated
    /// tokens: `.` empty, `#` hole (no cell), `<SYMBOL><team>` e.g. `R0`.
    pub layout: Vec<String>,
    /// Symbol -> piece id. Falls back to the loaded pieces' own symbols.
    #[serde(default)]
    pub legend: HashMap<String, String>,
    #[serde(default)]
    pub royal_rule: RoyalRule,
    /// Team-frame rank where promoting pieces promote (default: far edge).
    #[serde(default)]
    pub promotion_rank: Option<u32>,
    #[serde(default)]
    pub promotion_to: Vec<String>,
    #[serde(default = "yes")]
    pub fifty_move_rule: bool,
    #[serde(default = "yes")]
    pub repetition_draw: bool,
    /// Per-board value overrides (centipawns) for the internal engine.
    #[serde(default)]
    pub piece_values: HashMap<String, i32>,
    /// King of the Hill: a team wins when its royal piece stands on one of these squares.
    #[serde(default)]
    pub goal_squares: Vec<String>,
    /// Three-check: a team wins after giving this many checks.
    #[serde(default)]
    pub checks_to_win: Option<u8>,
    /// Atomic: a capture explodes the capturer and every adjacent non-pawn piece
    /// (royals included); royal pieces cannot capture.
    #[serde(default)]
    pub atomic: bool,
    /// Castling style: "classic" (royal moves two squares toward the partner) or
    /// "fixed" (Chess960: royal and partner end on the c/d or g/f files).
    #[serde(default)]
    pub castling: CastlingMode,
    /// Chess960: shuffle the back rank at the start of every game.
    #[serde(default)]
    pub random_back_rank: bool,
    /// Antichess (losing chess): captures are compulsory, there is no check, and a
    /// team wins by losing all its pieces or by having no move.
    #[serde(default)]
    pub antichess: bool,
    /// Racing Kings: no move may give check or leave your king in check.
    #[serde(default)]
    pub no_checks: bool,
    /// Racing Kings tie rule: if team 0's king reaches the goal first, team 1
    /// gets one more move; if its king also arrives, the game is drawn.
    #[serde(default)]
    pub goal_race: bool,
    /// Fog of war: each side only sees its own pieces and the squares they can
    /// move to (kings are captured, not mated; use with royalRule "capture").
    #[serde(default)]
    pub fog: bool,
    /// Crazyhouse: captured pieces join the capturer's hand and can be dropped.
    #[serde(default)]
    pub drops: bool,
    /// Duck Chess: after every move the mover places a neutral duck on an empty
    /// square; nothing may pass through or land on it. Use royalRule "capture".
    /// Humans only: no engine plays it.
    #[serde(default)]
    pub duck: bool,
    /// Bughouse: a drop board whose captures go to the partner on the linked board
    /// (handled by the 4-player LAN match), not to the capturer. Humans only.
    #[serde(default)]
    pub bughouse: bool,
    /// Card chess: every turn the side to move holds a card drawn from the
    /// position (see `Rules::card`): calm, double move, freeze, pawn rush, king sprint.
    #[serde(default)]
    pub cards: bool,
    /// Custom "when X, then Y" rules from the visual rule editor (see `custom.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<super::custom::RuleDesc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum CastlingMode {
    #[default]
    Classic,
    Fixed,
}

impl BoardDesc {
    /// Any rule beyond plain chess (used to keep external engines away).
    pub fn is_variant_ruleset(&self) -> bool {
        !self.goal_squares.is_empty() || self.checks_to_win.is_some() || self.atomic || self.castling != CastlingMode::Classic || self.random_back_rank || self.drops || self.antichess || self.no_checks || self.fog || self.duck || self.cards || !self.rules.is_empty()
    }

    /// Boards no engine may play (internal or external): Duck Chess.
    pub fn humans_only(&self) -> bool {
        self.duck || self.bughouse
    }
}
