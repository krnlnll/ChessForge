//! ChessForge shared core. Rules, the internal engine, post-game review and the
//! default opening book live here so the desktop app (src-tauri) and ChessForge
//! Lite (Android, krnlnll/ChessForgeAPP) compile the exact same chess logic.
pub mod book;
pub mod core;
pub mod engines;
pub mod review;
