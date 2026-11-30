//! Data-driven chess core: descriptors -> compiled rules -> games.
pub mod annot;
pub mod custom;
pub mod descriptor;
pub mod eco;
pub mod game;
pub mod notation;
pub mod pgn;
pub mod rules;
pub mod setup;

use descriptor::{BoardDesc, PieceDesc};
use serde::Deserialize;

#[derive(Deserialize)]
struct StandardPack {
    pieces: Vec<PieceDesc>,
    board: BoardDesc,
}

/// Standard pieces + board, embedded so the app works with no mods installed.
pub fn standard_pack() -> (Vec<PieceDesc>, BoardDesc) {
    let mut p: StandardPack = serde_json::from_str(include_str!("standard.json")).expect("embedded standard.json is valid");
    for pc in p.pieces.iter_mut() {
        pc.svg = Some(
            match pc.id.as_str() {
                "pawn" => include_str!("art/pawn.svg"),
                "knight" => include_str!("art/knight.svg"),
                "bishop" => include_str!("art/bishop.svg"),
                "rook" => include_str!("art/rook.svg"),
                "queen" => include_str!("art/queen.svg"),
                _ => include_str!("art/king.svg"),
            }
            .to_string(),
        );
    }
    (p.pieces, p.board)
}

pub fn standard_rules() -> rules::Rules {
    let (pieces, board) = standard_pack();
    rules::Rules::compile(&board, &pieces).expect("standard board compiles")
}

#[cfg(test)]
mod tests;
