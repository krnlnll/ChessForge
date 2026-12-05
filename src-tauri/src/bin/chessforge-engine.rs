//! `chessforge-engine`: the internal engine for other chess programs, over UCI.
fn main() {
    chessforge_lib::engines::uci_server::run_stdio()
}
