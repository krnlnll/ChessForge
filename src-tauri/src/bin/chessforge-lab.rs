//! The ForgeMAX learning loop from the command line: make self-play positions, tune
//! the hand-written evaluation (Texel), train the neural net, and check either on
//! held-out positions. Each step is recorded in the app's Lab history.
//!
//! cargo build --release --bin chessforge-lab --features engine-bin
use chessforge_lib::engines::forgemax::{eval, nnue, train};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

const HELP: &str = "chessforge-lab <command> [options]
  datagen  --out <file> [--positions 2000000] [--nodes 6000] [--threads N] [--plies 8] [--net <file>] [--seed 1]
           Self-play games, positions labelled by ForgeMAX's search and the game result.
           Threads may go up to 100: each game labels itself, so sharing the CPU only
           slows the output down (unlike strength tests, where it spoils the reading).
  texel    --data <file[,file]> [--out weights.txt] [--epochs 300] [--max 2000000] [--lambda 0.5]
           Fit every hand-written evaluation weight to the positions.
  train    --data <file[,file]> --out <net file> [--epochs 20] [--lr 0.001] [--batch 16384] [--lambda 0.5] [--max N] [--holdout 0.05]
           Train the neural net (768 -> 2x256 -> 1). The last games (--holdout share) are kept
           out of training; each epoch's net is scored on them and the best is written, next to
           the hand-written evaluation's score.
  validate --data <file[,file]> [--net <file>] [--max 200000] [--lambda 0.5]
           Mean squared error on positions (the hand-written evaluation without --net).
  Common: --threads N (default: cores - 1), --no-record (keep it out of the Lab history)";

struct Args(Vec<String>);
impl Args {
    fn get(&self, k: &str) -> Option<&str> {
        self.0.iter().position(|a| a == k).and_then(|i| self.0.get(i + 1)).map(|s| s.as_str())
    }
    fn num<T: std::str::FromStr>(&self, k: &str, d: T) -> T {
        match self.get(k) {
            Some(v) => v.parse().unwrap_or_else(|_| die(&format!("bad value for {}", k))),
            None => d,
        }
    }
    fn has(&self, k: &str) -> bool {
        self.0.iter().any(|a| a == k)
    }
}

fn die(msg: &str) -> ! {
    eprintln!("{}\n\n{}", msg, HELP);
    std::process::exit(2)
}

fn load(a: &Args, max: usize) -> Vec<train::Record> {
    let files = a.get("--data").unwrap_or_else(|| die("--data is required"));
    let mut all = vec![];
    for f in files.split(',') {
        match train::read_records(f, max.saturating_sub(all.len())) {
            Ok(r) => all.extend(r),
            Err(e) => die(&e),
        }
    }
    eprintln!("{} positions", all.len());
    all
}

fn record(a: &Args, title: &str, data: serde_json::Value) {
    if !a.has("--no-record") {
        if let Err(e) = chessforge_lib::labx::record_cli("pipeline", title, &data) {
            eprintln!("not recorded in the Lab history: {}", e);
        }
    }
}

fn net_from(path: &str) -> nnue::Net {
    let bytes = std::fs::read(path).unwrap_or_else(|e| die(&format!("{}: {}", path, e)));
    nnue::Net::from_bytes(&bytes).unwrap_or_else(|e| die(&e))
}

fn main() {
    let a = Args(std::env::args().skip(1).collect());
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    let threads: usize = a.num("--threads", cores.saturating_sub(1).max(1));
    let stop = AtomicBool::new(false);
    match a.0.first().map(|s| s.as_str()) {
        Some("datagen") => {
            let threads = threads.clamp(1, 100);
            let cfg = train::Datagen {
                out: a.get("--out").unwrap_or_else(|| die("--out is required")).to_string(),
                positions: a.num("--positions", 2_000_000u64),
                nodes: a.num("--nodes", 6000u64),
                threads,
                random_plies: a.num("--plies", 8usize),
                net: a.get("--net").map(|p| Arc::new(net_from(p))),
                seed: a.num("--seed", 1u64),
            };
            if threads > cores {
                eprintln!("note: {} games at once on {} logical cores; fine for data, each move just takes longer", threads, cores);
            }
            eprintln!("self-play: {} positions, {} nodes per move, {} threads, into {}", cfg.positions, cfg.nodes, threads, cfg.out);
            let n = train::datagen(&cfg, &stop, &|g, n, s| eprintln!("{:>7} games  {:>10} positions  {:>7.0} pos/s", g, n, n as f64 / s.max(0.001))).unwrap_or_else(|e| die(&e));
            println!("wrote {} positions to {}", n, cfg.out);
            record(&a, &format!("self-play: {} positions ({} nodes/move)", n, cfg.nodes), serde_json::json!({ "step": "datagen", "out": cfg.out, "positions": n, "nodes": cfg.nodes, "threads": threads, "net": a.get("--net") }));
        }
        Some("texel") => {
            let max = a.num("--max", 2_000_000usize);
            let recs = load(&a, max);
            let epochs = a.num("--epochs", 300usize);
            let lambda = a.num("--lambda", 0.5f64);
            let start = eval::initial();
            let before = train::validate(&recs, None, &start, lambda);
            let w = train::texel(&recs, &start, epochs, lambda, threads, &|e, l| {
                if e % 10 == 0 || e == 1 {
                    eprintln!("epoch {:>4}  loss {:.6}", e, l);
                }
            });
            let after = train::validate(&recs, None, &w, lambda);
            let out = a.get("--out").unwrap_or("weights.txt");
            std::fs::write(out, train::weights_text(&w)).unwrap_or_else(|e| die(&e.to_string()));
            println!("loss {:.6} -> {:.6}; weights in {}", before, after, out);
            record(&a, &format!("Texel tuning: loss {:.5} -> {:.5}", before, after), serde_json::json!({ "step": "texel", "positions": recs.len(), "epochs": epochs, "lambda": lambda, "before": before, "after": after, "out": out }));
        }
        Some("train") => {
            let all = load(&a, a.num("--max", usize::MAX));
            let holdout = a.num("--holdout", 0.05f64).clamp(0.0, 0.5);
            let cut = all.len() - (all.len() as f64 * holdout) as usize;
            let (recs, held) = all.split_at(cut);
            let out = a.get("--out").unwrap_or_else(|| die("--out is required")).to_string();
            let cfg = train::TrainCfg { epochs: a.num("--epochs", 20usize), batch: a.num("--batch", 16_384usize), lr: a.num("--lr", 0.001f32), lambda: a.num("--lambda", 0.5f32), threads, seed: a.num("--seed", 7u64) };
            // With held-out games, every epoch's playing net is scored on them and the best one is kept.
            let best: std::cell::RefCell<Option<(f64, usize, Vec<u8>)>> = Default::default();
            let fnet = train::train(recs, &cfg, &stop, &|e, l, s, f| {
                if held.is_empty() {
                    return eprintln!("epoch {:>3}  loss {:.6}  {:.0} s", e, l, s);
                }
                let net = f.quantize();
                let v = train::validate(held, Some(&net), &eval::initial(), cfg.lambda as f64);
                eprintln!("epoch {:>3}  loss {:.6}  held-out {:.6}  {:.0} s", e, l, v, s);
                let mut b = best.borrow_mut();
                if b.as_ref().is_none_or(|x| v < x.0) {
                    *b = Some((v, e, net.to_bytes()));
                }
            });
            let check = if held.is_empty() { &recs[..recs.len().min(200_000)] } else { held };
            let (loss, epoch, bytes) = match best.into_inner() {
                Some(b) => b,
                None => {
                    let net = fnet.quantize();
                    (train::validate(check, Some(&net), &eval::initial(), cfg.lambda as f64), cfg.epochs, net.to_bytes())
                }
            };
            std::fs::write(&out, bytes).unwrap_or_else(|e| die(&e.to_string()));
            let hce = train::validate(check, None, &eval::initial(), cfg.lambda as f64);
            let what = if held.is_empty() { "training" } else { "held-out" };
            println!("net written to {} (epoch {}, quantised loss {:.6} vs hand-written {:.6} on {} {} positions)", out, epoch, loss, hce, check.len(), what);
            record(&a, &format!("net trained: {} ({} positions, epoch {} of {})", out, recs.len(), epoch, cfg.epochs), serde_json::json!({ "step": "train", "out": out, "positions": recs.len(), "heldOut": held.len(), "epochs": cfg.epochs, "bestEpoch": epoch, "lr": cfg.lr, "lambda": cfg.lambda, "loss": loss, "handWritten": hce }));
        }
        Some("validate") => {
            let recs = load(&a, a.num("--max", 200_000usize));
            let lambda = a.num("--lambda", 0.5f64);
            let net = a.get("--net").map(net_from);
            let loss = train::validate(&recs, net.as_ref(), &eval::initial(), lambda);
            println!("loss {:.6} ({})", loss, if net.is_some() { "net" } else { "hand-written evaluation" });
        }
        _ => die("which command?"),
    }
}
