//! Engine-vs-engine matches from the command line, to tell whether build A is
//! stronger than build B. Both sides are UCI programs; games start from the sound
//! lines of the named book, each opening played twice with colours swapped, and a
//! pentanomial SPRT stops the match as soon as the answer is clear.
//!
//! cargo build --release --bin chessforge-match --features engine-bin
//! chessforge-match --a new.exe --b old.exe --tc 10+0.1 --games 2000 --concurrency 5 --elo0 0 --elo1 5
use chessforge_lib::books::{self, BookPlan, Pick};
use chessforge_lib::labx::play::{decide, elo, penta_error, run_pairs, sprt_penta, Contender, Pairing, Wdl};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

const HELP: &str = "chessforge-match --a <engine> --b <engine> [options]
  --a, --b <path>        UCI programs (A is the candidate, B the reference)
  --b-elo <n>            ask B to play at this Elo (UCI_LimitStrength)
  --a-option, --b-option <name=value>
                         a UCI option for A or B, e.g. --a-option SyzygyPath=C:\tables (repeatable)
  --tc <base+inc>        game clocks in seconds, e.g. 10+0.1 (default)
  --ms <n>               a fixed time per move instead of clocks
  --nodes <n>            a fixed node count per move instead of clocks
  --games <n>            most games (default 1000, rounded to pairs)
  --concurrency <n>      games at the same time (default: cores - 1, at most 5);
                         more than one per core starves engines and the Elo is meaningless
  --elo0, --elo1 <n>     SPRT hypotheses (default 0 and 5)
  --fixed                play every game, no early stop
  --plies <n>            opening plies from the book (default 8)
  --seed <n>             opening order (default 1)
  --out <file>           write the result as JSON
  --no-record            do not add the result to the app's Lab history";

fn arg<T: std::str::FromStr>(v: Option<&String>, name: &str) -> T {
    v.and_then(|s| s.parse().ok()).unwrap_or_else(|| {
        eprintln!("bad or missing value for {}\n\n{}", name, HELP);
        std::process::exit(2)
    })
}

fn anchor(path: &str, elo: Option<u32>) -> Contender {
    let name = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.into());
    Contender { name: name.clone(), features: Default::default(), book: None, anchor: Some(name), anchor_elo: elo, anchor_path: Some(path.into()), params: None, uci_options: vec![] }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (mut a, mut b, mut b_elo) = (None, None, None);
    let (mut clock, mut ms, mut nodes) = (Some((10_000u64, 100u64)), 0u64, 0u64);
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2);
    let (mut games, mut workers, mut elo0, mut elo1, mut fixed, mut plies, mut seed, mut out) = (1000u32, cores.saturating_sub(1).clamp(1, 5), 0.0f64, 5.0f64, false, 8u32, 1u64, None::<String>);
    let mut record = true;
    let (mut a_opts, mut b_opts) = (vec![], vec![]);
    let mut i = 0;
    while i < args.len() {
        let v = args.get(i + 1);
        match args[i].as_str() {
            "--a" => a = Some(arg::<String>(v, "--a")),
            "--b" => b = Some(arg::<String>(v, "--b")),
            "--b-elo" => b_elo = Some(arg::<u32>(v, "--b-elo")),
            "--a-option" | "--b-option" => {
                let s: String = arg(v, &args[i]);
                let Some((n, val)) = s.split_once('=') else {
                    eprintln!("{} wants name=value

{}", args[i], HELP);
                    std::process::exit(2)
                };
                let o = (n.trim().to_string(), val.trim().to_string());
                if args[i] == "--a-option" { a_opts.push(o) } else { b_opts.push(o) }
            }
            "--tc" => {
                let s: String = arg(v, "--tc");
                let (base, inc) = s.split_once('+').unwrap_or((&s, "0"));
                let secs = |x: &str| (arg::<f64>(Some(&x.to_string()), "--tc") * 1000.0).round() as u64;
                clock = Some((secs(base), secs(inc)));
            }
            "--ms" => (ms, clock) = (arg(v, "--ms"), None),
            "--nodes" => (nodes, clock) = (arg(v, "--nodes"), None),
            "--games" => games = arg(v, "--games"),
            "--concurrency" => workers = arg(v, "--concurrency"),
            "--elo0" => elo0 = arg(v, "--elo0"),
            "--elo1" => elo1 = arg(v, "--elo1"),
            "--plies" => plies = arg(v, "--plies"),
            "--seed" => seed = arg(v, "--seed"),
            "--out" => out = Some(arg(v, "--out")),
            "--fixed" => {
                fixed = true;
                i += 1;
                continue;
            }
            "--no-record" => {
                record = false;
                i += 1;
                continue;
            }
            "-h" | "--help" => {
                println!("{}", HELP);
                return;
            }
            x => {
                eprintln!("unknown option {}\n\n{}", x, HELP);
                std::process::exit(2)
            }
        }
        i += 2;
    }
    let (Some(pa), Some(pb)) = (a, b) else {
        eprintln!("{}", HELP);
        std::process::exit(2)
    };
    let workers = workers.clamp(1, 100);
    if workers > cores {
        eprintln!("warning: {} games at once on {} logical cores: engines will be starved of CPU and the Elo reading is not reliable", workers, cores);
    }
    let pairs = (games as usize / 2).max(1);
    let rules = Arc::new(chessforge_lib::core::standard_rules());
    let plan = BookPlan { book: books::NAMED_ID.into(), pick: Pick::Sound, line: None, max_plies: plies };
    let openings = books::openings(books::named(), &plan, pairs, seed);
    let (mut ca, mut cb) = (anchor(&pa, None), anchor(&pb, b_elo));
    (ca.uci_options, cb.uci_options) = (a_opts, b_opts);
    let tc = match clock {
        Some((base, inc)) => format!("{}+{} s", base as f64 / 1000.0, inc as f64 / 1000.0),
        None if nodes > 0 => format!("{} nodes/move", nodes),
        None => format!("{} ms/move", ms),
    };
    eprintln!("{} vs {}{}: {}, up to {} games, {} at a time, {} openings, SPRT [{}, {}]", ca.name, cb.name, b_elo.map(|e| format!(" (Elo {})", e)).unwrap_or_default(), tc, pairs * 2, workers, openings.len(), elo0, elo1);
    let pairing = Pairing { rules: &rules, a: &ca, b: &cb, a_lines: &[], b_lines: &[], openings: &openings, ms, nodes, seed, clock };
    let state = Mutex::new((Wdl::default(), [0u32; 5], "running"));
    // How games ended ("checkmate", "lost on time", ...): a strength test full of time losses is broken.
    let endings: Mutex<std::collections::BTreeMap<String, u32>> = Mutex::new(Default::default());
    let started = std::time::Instant::now();
    let res = run_pairs(&pairing, pairs, workers, &AtomicBool::new(false), &|_, x, y, why| {
        {
            let mut en = endings.lock().unwrap_or_else(|e| e.into_inner());
            for (score, w) in [x, y].into_iter().zip(why) {
                let who = if score > 0.75 { "A won" } else if score < 0.25 { "B won" } else { "draw" };
                *en.entry(format!("{}: {}", who, w)).or_insert(0) += 1;
            }
        }
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        st.0.add(x);
        st.0.add(y);
        st.1[((x + y) * 2.0).round().clamp(0.0, 4.0) as usize] += 1;
        let (llr, lo, hi) = sprt_penta(&st.1, elo0, elo1);
        if !fixed {
            st.2 = decide(st.2, st.0.games(), llr, lo, hi);
        }
        let (e, _) = elo(&st.0);
        eprintln!("{:>5} games  +{} ={} -{}  Elo {:+.1} ± {:.1}  LLR {:.2} [{:.2}, {:.2}]  {}", st.0.games(), st.0.w, st.0.d, st.0.l, e, penta_error(&st.1), llr, lo, hi, st.2);
        st.2 == "running"
    });
    if let Err(e) = res {
        eprintln!("match stopped: {}", e);
        std::process::exit(1);
    }
    let (r, penta, v) = *state.lock().unwrap_or_else(|e| e.into_inner());
    let verdict = match v {
        "h1" => "H1: A is stronger",
        "h0" => "H0: A is not stronger",
        _ => "inconclusive",
    };
    let (e, _) = elo(&r);
    let (llr, _, _) = sprt_penta(&penta, elo0, elo1);
    let secs = started.elapsed().as_secs();
    println!("{} vs {}: {} games ({}), +{} ={} -{}, penta {:?}, Elo {:+.1} ± {:.1}, LLR {:.2}, {} ({} min)", ca.name, cb.name, r.games(), tc, r.w, r.d, r.l, penta, e, penta_error(&penta), llr, verdict, secs / 60);
    let endings = endings.into_inner().unwrap_or_else(|e| e.into_inner());
    for (k, n) in &endings {
        println!("  {:>5}  {}", n, k);
    }
    let j = serde_json::json!({ "endings": endings, "a": pa, "b": pb, "bElo": b_elo, "tc": tc, "concurrency": workers, "games": r.games(), "wdl": r, "penta": penta,
        "elo": e, "eloError": penta_error(&penta), "elo0": elo0, "elo1": elo1, "llr": llr, "verdict": v, "seconds": secs });
    if let Some(path) = out {
        if let Err(e) = std::fs::write(&path, serde_json::to_string_pretty(&j).unwrap_or_default()) {
            eprintln!("could not write {}: {}", path, e);
        }
    }
    if record {
        let title = format!("{} vs {}{} ({}): {:+.0} ± {:.0}", ca.name, cb.name, b_elo.map(|e| format!(" @{}", e)).unwrap_or_default(), tc, e, penta_error(&penta));
        if let Err(e) = chessforge_lib::labx::record_cli("match", &title, &j) {
            eprintln!("not recorded in the Lab history: {}", e);
        }
    }
}
