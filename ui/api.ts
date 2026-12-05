// Typed wrappers over the Rust commands. The UI never decides legality.
import { invoke } from "@tauri-apps/api/core";

export type Style =
  | "default" | "aggressive" | "defensive" | "human" | "unpredictable"
  | "endgame" | "magnus" | "fischer" | "kasparov" | "capablanca" | "romantic" | "positional" | "max";

export type Backend = { type: "internal" } | { type: "uci"; path: string } | { type: "xboard"; path: string };

export interface EngineSpec {
  id: string;
  name: string;
  backend: Backend;
  style: Style;
  chaos: number;
  elo?: number | null;
  depth?: number | null;
  nodes?: number | null;
  moveTimeMs: number;
  useBook: boolean;
  resign: boolean;
  resignBelowCp: number;
  /** A roundtable personality playing as this engine (rival bots). */
  persona?: string | null;
  /** Strength-ladder tier (presets): random, stupid, beginner, casual, club, strong, max. */
  tier?: string | null;
  description?: string | null;
  /** Evaluation weights replacing the style's (your double). */
  params?: Record<string, number> | null;
  /** Your double: replays your moves in positions it knows. */
  imitate?: boolean;
  /** Adaptive difficulty: its ELO follows how the game goes. */
  adaptive?: boolean;
  /** Blend the trained Forge Net into the internal engine's evaluation. */
  net?: boolean;
  /** Human-like under time pressure (thinks less and errs more when short of time). */
  humanClock?: boolean;
  /** Changes style with the score: attacks when worse, plays safe when better. */
  styleShift?: boolean;
  /** Keeps thinking on your time about the reply it expects. */
  ponder?: boolean;
}

/** Why a move: a checked fact about the position (translated in the UI). */
export interface Reason { key: string; piece?: string; pieceName?: string; sq?: string; san?: string }
export interface Commentary { ply: number; team: number; san: string; class: MoveClass; bestSan: string | null; why: Reason[]; bestWhy: Reason[]; text: string | null }
export interface MirrorView { games: number; positions: number; rating: number; traits: { captures: number; checks: number; pawnMoves: number; castled: number; earlyQueen: number; moves: number }; words: string[] }
export interface Lesson { boardId: string; pos: string; uci: string; san: string; fen: string; ts: number }
export interface RivalRecord { games: number; wins: number; draws: number; losses: number; streak: number; lastTs: number; lastResult: string; lastOpening: string | null; openings: Record<string, number>; grudge: number }
export interface NightlyConfig { enabled: boolean; hour: number; engines: string[]; moveTimeMs: number; tzOffsetMin: number }
export interface NightlyView { config: NightlyConfig; lastDay: number | null }
export interface NetStatus { running: boolean; phase: "idle" | "games" | "training" | "done" | "stopped" | "error"; gamesDone: number; gamesTotal: number; samples: number; epoch: number; epochs: number; loss: number; trained: boolean; error: string | null }
export interface FoundEngine { path: string; name: string }

export const TIERS = ["random", "stupid", "beginner", "casual", "club", "strong", "max"];

export interface Seat {
  human: boolean; engine?: EngineSpec | null; /** LAN opponent's name (set by the core only). */ remote?: string | null;
  /** 2 v 2: this side's second player (they take turns). */ partner?: Seat | null;
}
export type CardKind = "calm" | "double" | "freeze" | "rush" | "sprint";
export interface SpecialView { cell: number; kind: "lava" | "ice" | "portal"; to: number | null }
export interface BackupConfig { enabled: boolean; everyDays: number; folder: string; keep: number }
export interface BackupState { config: BackupConfig; last: number | null }
export interface SyncConfig { folder: string; auto: boolean }
export interface SyncReport { at: number; exported: number; imported: number; devices: number; skipped: number }
export interface SyncState { config: SyncConfig; device: string; last: SyncReport | null }

export type Veil = "off" | "ghost" | "blind";
export interface ProfilesView { active: string; list: { id: string; name: string }[]; portable: boolean; dataDir: string }
export interface Annotation { comment: string; nag: string | null; arrows: [string, string, string][]; circles: [string, string][] }
export interface VisualStats { games: number; heat: number[]; openings: { eco: string; name: string; games: number; wins: number; draws: number; losses: number }[]; months: { month: string; games: number; score: number }[] }
export interface CorrView { view: GameView; white: string; black: string; plies: number }
export interface LevelView { id: string; rival: string; elo: number; fen: string | null; color: number; goal: "win" | "draw"; done: boolean; unlocked: boolean; reward: string | null }
export interface SrsCard { kind: "puzzle" | "opening"; item: string; ease: number; intervalDays: number; due: number; reps: number; lapses: number }
export interface DailyStatus { today: { puzzles: number; opening: number; endgame: number }; goals: [number, number, number]; done: boolean; streak: number; bestStreak: number; due: number; cards: number; puzzle: number | null; opening: string | null; endgame: string }
export interface DrillResult { correct: boolean; book: string[]; view: GameView }
export interface GuessView { view: GameView; side: number; score: number; max: number; idx: number; total: number; white: string; black: string; last: { yours: string; real: string; best: string | null; points: number } | null; done: boolean }
export interface CalcView { view: GameView; line: string[]; toMove: number }
export interface CalcResult { points: number; yours: string; best: string; good: string[]; view: GameView }
export interface RepView { here: { uci: string; san: string; note: string }[]; total: number; last: string | null }

export interface RatingPoint { ts: number; rating: number; opponent: string; opponentElo: number; score: number }
export interface MyRating { rating: number | null; games: number; provisional: boolean; performance20: number | null; history: RatingPoint[]; unrated: number; wins: number; draws: number; losses: number }
export interface PhaseStat { phase: string; moves: number; avgLoss: number; errors: number; per10: number }
export interface WeakExample { gameId: number; ply: number; kind: string; san: string; bestSan: string; class: MoveClass; loss: number }
export interface Weakness { reviewed: number; pending: number; phases: PhaseStat[]; missedTactics: number; hungPieces: number; examples: WeakExample[]; time: { games: number; lowMoves: number; lowPer10: number; normalMoves: number; normalPer10: number } | null; worst: string | null }

export interface ChatMsg { team: number | null; name: string; text: string; quick: string | null; ts: number }

export interface LanStatus { state: "off" | "hosting" | "joining" | "connected"; addresses: string[]; port: number; peer: string | null; host: boolean; team: number | null; error: string | null; spectator: boolean; watchers: number; offer: { kind: "draw" | "takeback"; mine: boolean } | null }

export type Outcome =
  | { type: "ongoing" }
  | { type: "win"; team: number; reason: string }
  | { type: "draw"; reason: string };

export interface TeamView { name: string; color: string }
export interface CellView { piece: string; team: number; frozen: boolean }
export interface LegalView { uci: string; from: number; to: number; promo: string | null; san: string }
export interface HistView { san: string; uci: string; team: number }
export interface LastMove { from: number; to: number; relocations: [number, number][] }

export type DelayKind = "none" | "simple" | "bronstein";
export interface TimeControl { initialMs: number; incrementMs: number; delayMs: number; delayKind: DelayKind }
export interface ClockView { tc: TimeControl; remaining: number[]; running: number | null; paused: boolean }

export interface GameView {
  boardId: string;
  boardName: string;
  width: number;
  height: number;
  active: boolean[];
  teams: TeamView[];
  cells: (CellView | null)[];
  side: number;
  alive: boolean[];
  legal: LegalView[];
  history: HistView[];
  cursor: number;
  outcome: Outcome;
  last: LastMove | null;
  check: number[];
  fen: string | null;
  standard: boolean;
  notice: string | null;
  seats: Seat[];
  godLock: boolean;
  gen: number;
  hash: string;
  fullmove: number;
  clock: ClockView | null;
  hands: { piece: string; count: number }[][];
  checks: [number[], number] | null;
  goal: number[];
  variant: string[];
  /** Fog of war: cells the viewing side can see (null = everything). */
  fog?: boolean[] | null;
  /** Duck Chess: the duck's cell, and whether the side to move must place it now. */
  duck?: number | null;
  duckDue?: boolean;
  /** Your annotations by ply (0 = before the first move). */
  notes?: Record<number, Annotation>;
  /** Teaching: the engine team whose move you are correcting. */
  teaching?: number | null;
  /** Hexagonal cells (axial coordinates: x = q, y = r). */
  hex?: boolean;
  /** Card chess: the card the side to move holds. */
  card?: CardKind | null;
  /** Lava, ice and portal squares (rule editor). */
  specials?: SpecialView[];
  /** 2 v 2: per team, 1 when the partner has the turn. */
  partnerTurn?: number[];
}

/** `LegalView.from` of a drop from the hand (Crazyhouse). */
export const DROP = 254;
/** `LegalView.from` of a duck placement (Duck Chess). */
export const DUCK = 253;

export interface PieceView {
  id: string; name: string; symbol: string; svg: string | null; value: number;
  royal: boolean; castlePartner: boolean; effect: string; description: string | null;
  /** Draw with this piece's art (variant pieces). */
  looksLike?: string | null;
}
export interface SetupPiece { piece: string; team: number }
export interface SetupDesc { cells: (SetupPiece | null)[]; side: number; castling: number[]; ep: number | null; active: boolean[]; pieces: string[] }
export interface SetupCheck { error: string | null; fen: string | null; legal: number; outcome: Outcome | null; castleCandidates: number[] }
export interface BoardView {
  id: string; name: string; description: string | null; width: number; height: number;
  teams: TeamView[]; standard: boolean; captureRoyal: boolean; humansOnly?: boolean; bughouse?: boolean; source: string;
}
export interface ThemeDesc { id: string; name: string; layer: "background" | "buttons" | "board"; vars: Record<string, string>; source: string }
export interface StyleInfo { id: Style; label: string; description: string; inspiredBy: boolean }
export interface ModInfo { id: string; name: string; version: string; author: string; description: string; path: string; content: string[]; errors: string[] }

export interface PieceSetDesc { id: string; name: string; description: string; svgs: Record<string, string>; source: string }

export interface CatalogView {
  pieces: PieceView[];
  pieceSets: PieceSetDesc[];
  boards: BoardView[];
  engines: EngineSpec[];
  presets: EngineSpec[];
  themes: ThemeDesc[];
  styles: StyleInfo[];
  personalities: Persona[];
  mods: ModInfo[];
  variantNotice: string;
  userModsDir: string;
}

export interface RankedMove { uci: string; score: number }
export interface Decision {
  uci: string; score: number; bestScore: number; mate: boolean; ranked: RankedMove[]; pv: string[];
  depth: number; nodes: number; millis: number; resign: boolean; engine: string; note: string;
}
export interface EngineMoveResult { view: GameView; decision: Decision | null; applied: boolean; banter: RtLine[]; why: Reason[] }

/** A roundtable personality (from mods): name per language, sanitized SVG avatar. */
export interface Persona { id: string; name: Record<string, string>; style: Style; elo: number | null; avatar: string; source: string }
/** One roundtable line, built from engine data (kind "divider" is UI-only). */
export interface RtLine { persona: string; name: string; kind: string; text: string; uci: string | null; san: string | null; eval: number | null; llm: boolean }

export interface AnaMove { uci: string; san: string; from: number; to: number; score: number }
export interface AnalysisView {
  hash: string; side: number; ranked: AnaMove[]; pv: AnaMove[]; score: number; team0Score: number;
  mate: boolean; depth: number; nodes: number; millis: number; engine: string;
  /** Why the best move. */
  why: Reason[];
  /** The plan: the side to move's next moves in the engine's line. */
  plan: Reason[];
}

export type MoveClass = "brilliant" | "good" | "inaccuracy" | "mistake" | "blunder" | "miss";
/** Why a move was imperfect, from the engine's real lines (SAN). */
export interface Explanation { kind: "allowsMate" | "dropsPiece" | "missedMate" | "missedWin" | "better"; piece: string | null; line: string[]; bestLine: string[] }
export interface MoveReview { ply: number; uci: string; san: string; team: number; bestUci: string; bestSan: string; class: MoveClass; loss: number; why: Explanation | null }
export interface Review { key: string; evals: number[]; moves: MoveReview[]; msPerPosition: number }

export interface Puzzle {
  id: number; gameId: number; boardId: string; fen: string; solution: string; solutionSan: string; played: string; playedSan: string;
  bestScore: number; class: string; side: number; solved: boolean; attempts: number;
}
export interface PuzzleAttempt { correct: boolean; solution: string; solutionSan: string }
export interface TrainerMove { view: GameView; inBook: boolean; known: [string, number, number][] }
export interface Note { key: string; params: Record<string, string> }
export interface EndgameHint { tip: Note; boxCells: number[]; keyCells: number[]; bestSan: string; mateIn: number | null }

export interface PatternJson { kind?: "leaper" | "rider"; offsets: [number, number][]; symmetry?: string; mode?: "both" | "move" | "capture"; jumps?: boolean }
export interface PieceDescJson { id: string; name: string; symbol: string; value: number; royal?: boolean; onCapture?: string; moves: PatternJson[]; art?: string }
export interface BoardDescJson {
  id: string; name: string; description: string; width: number; height: number;
  teams: { name: string; color: string; forward: string }[]; layout: string[]; legend: Record<string, string>;
  royalRule: string; promotionRank: number | null; promotionTo: string[];
  /** Custom "when X, then Y" rules (visual rule editor). */
  rules?: import("./rules").RuleJson[];
}
export interface Reach { dx: number; dy: number; moves: boolean; captures: boolean }

export interface Opening { eco: string; name: string }
export interface BookLine { eco: string; name: string; moves: string; by?: string; role?: "creator" | "played" | "named" }
export interface BookInfo { id: string; name: string; lines: number; builtin: boolean; editable: boolean; credited: number }
export type BookPick = "any" | "gambits" | "credited" | "creators" | "line" | "sound";
export interface BookPlan { book: string; pick: BookPick; line: string | null; maxPlies: number }
export interface OpeningInfo { current: Opening | null; moves: { uci: string; san: string; opening: Opening | null; book: Opening | null; games: number; wins: number; draws: number; losses: number }[] }
export interface PgnSummary { index: number; white: string; black: string; event: string; date: string; result: string; plies: number; error: string | null }
export interface GameRow { id: number; ts: number; boardId: string; result: string; seats: string; plies: number; eco: string; opening: string }
export interface GameFilter { text: string | null; result: string | null; boardId: string | null; fromTs: number | null; toTs: number | null; limit: number }
export interface Frames { width: number; height: number; active: boolean[]; teams: TeamView[]; frames: (CellView | null)[][]; last: ([number, number] | null)[]; hex: boolean; sans: (string | null)[] }

export interface WelcomeInfo {
  last: { boardId: string; plies: number; seats: Seat[]; ts: number } | null;
  games: number; wins: number; draws: number; losses: number; puzzles: number; puzzlesSolved: number;
  topEngine: [string, number] | null; storedGames: number;
}

export interface StatRow { key: string; boardId: string; games: number; wins: number; draws: number; losses: number }
export interface RecentGame { id: number; ts: number; boardId: string; result: string; seats: string; plies: number }
export interface Stats {
  storedGames: number; totalGames: number; bookEntries: number; engines: StatRow[]; openings: StatRow[];
  recent: RecentGame[]; dbBytes: number; pruneCap: number;
}
export interface BookMove { uci: string; games: number; wins: number; draws: number; losses: number }

export type Format = "roundRobin" | "knockout" | "swiss" | "gauntlet";
export interface RatingRow { name: string; rating: number; games: number; history: number[] }

export interface Standing { name: string; played: number; wins: number; draws: number; losses: number; points: number }
export interface GameSummary { round: string; white: string; black: string; result: string; reason: string; plies: number; pgnFile: string }
export interface TournamentState {
  running: boolean; name: string; format: Format | null; boardId: string; byes: string[];
  standings: Standing[]; games: GameSummary[]; current: string | null; playing: string[]; totalGames: number;
  winner: string | null; error: string | null; outDir: string;
}
export interface TournamentConfig {
  name: string; boardId: string; format: Format; entrants: EngineSpec[];
  gamesPerPair: number; maxPlies: number; rounds: number | null;
  /** Games at the same time (1 = one after another). */
  concurrency?: number;
}
export interface BoardsView { active: number; tiles: { id: number; active: boolean; view: GameView }[] }
export interface EngineProbe { name: string; protocol: "uci" | "xboard"; options: string[]; supportsElo: boolean; supportsSkill: boolean }
export interface LicenseStatus { admin: boolean }
export interface BugResult { team: number | null; reason: string; board: number }
/** Bughouse over LAN: seats 0/1 = board A White/Black, 2/3 = board B White/Black. */
export interface BugView {
  role: "off" | "host" | "guest";
  you: number;
  names: (string | null)[];
  boards: GameView[];
  result: BugResult | null;
  addresses: string[];
  port: number;
  reason: string | null;
}
export interface AdsView { dir: string; ads: { src: string; alt: string; link: string | null }[]; errors: [string, string][] }
export interface GodState { paused: boolean; locked: boolean; forced: Record<string, string> }


/** Engine Lab: switches of the internal engine's search. */
export interface SearchFeatures {
  pvs: boolean; aspiration: boolean; lmr: boolean; nullMove: boolean; futility: boolean; losingCaptures: boolean;
  checkExtension: boolean; smartTime: boolean; reverseFutility: boolean; lateMovePruning: boolean; iir: boolean; historyMalus: boolean;
  countermove: boolean; contHistory: boolean; correction: boolean; singular: boolean; probcut: boolean; hangingPrune: boolean;
  see: boolean; captureHistory: boolean; razoring: boolean; mateDistance: boolean; recaptureExt: boolean; pawn7Ext: boolean; lmrLog: boolean; nullVerify: boolean; qChecks: boolean; evalCache: boolean;
  margins: SearchMargins; threads: number; hashMb: number; multi: "paranoid" | "brs";
}
export interface SearchMargins { rfp: number; futility: number; aspiration: number; lmpBase: number; lmrLate: number; nullBase: number; probcut: number; singular: number; razor: number; lmrDiv: number }
export interface MarginSpec { key: keyof SearchMargins; min: number; max: number; step: number; default: number }
export interface SearchStats {
  ttProbes: number; ttHits: number; ttCutoffs: number; betaCutoffs: number; firstMoveCutoffs: number;
  nullTries: number; nullCutoffs: number; lmrReductions: number; lmrResearches: number; pvsResearches: number;
  futilityPrunes: number; losingCapturePrunes: number; reverseFutilityCuts: number; lateMovePrunes: number; iirReductions: number; aspirationFails: number; qnodes: number; helperNodes: number;
  probcutCuts: number; singularExtensions: number; hangingPrunes: number;
  cutTt: number; cutCapture: number; cutKiller: number; cutCounter: number; cutQuiet: number; cutSecond: number; cutThirdToFifth: number; cutLate: number;
  ttStores: number; ttReplaced: number;
  seePrunes: number; razorCuts: number; mateDistanceCuts: number; moveExtensions: number; nullVerifications: number; nullRefuted: number; evalCacheHits: number; qChecks: number;
}
export interface LastSearch { engine: string; board: string; depth: number; nodes: number; millis: number; stats: SearchStats; ttFillPermille: number; thoughts: Thought[]; pv: string[]; fen: string; seq: number; forgemax?: boolean }
export interface Thought { depth: number; nodes: number; millis: number; top: [string, number][]; topUci?: string[]; aspirationFail: boolean; pv: [string, string][] }
export interface LabView { features: SearchFeatures; marginSpecs: MarginSpec[]; defaults: SearchFeatures; classic: SearchFeatures; cores: number; last: LastSearch }
export interface BenchRow { features: SearchFeatures; nodes: number; millis: number; nps: number; depths: number[]; moves: string[]; stats: SearchStats; cutCells: number[]; profile: [number, number, number, number] | null }
/** Engine Lab part two: matches, jobs, probes, suites, saved configurations. */
export interface Contender { name: string; features: SearchFeatures; book?: BookPlan | null; anchor?: string | null; anchorElo?: number | null }
export interface MatchSettings { ms: number; nodes: number; openings: BookPlan; maxGames: number; workers: number; elo0: number; elo1: number; seed: number }
export type JobState = "queued" | "running" | "done" | "failed" | "cancelled";
export interface JobView { id: number; kind: string; title: string; state: JobState; progress: number; queued: number; finished: number | null; result: unknown; error: string | null; runId: number | null }
export interface Wdl { w: number; d: number; l: number }
export interface SprtResult { a: string; b: string; wdl: Wdl; elo: number; eloError: number; llr: number; lower: number; upper: number; elo0: number; elo1: number; verdict: "running" | "h0" | "h1" | "inconclusive"; penta?: number[]; pentaError?: number; curve: [number, number, number][]; ms: number; openingBook: string; maxGames: number; anchor: boolean; anchorElo: number | null }
export interface LeagueResult { players: { name: string; games: number; points: number; elo: number; eloError: number }[]; score: number[][]; games: number[][]; ms: number; done: boolean }
export interface SpsaResult { keys: (keyof SearchMargins)[]; start: number[]; values: number[]; trail: number[][]; iteration: number; iterations: number; margins: SearchMargins }
export interface TreeNodeView { parent: number; san: string; uci: string; depth: number; alpha: number; beta: number; score: number; cause: string; reduced: number; extended: number; research: boolean; singular: boolean; order: number; children: number }
export interface TreeView { fen: string; depth: number; nodes: TreeNodeView[]; dropped: number; totalNodes: number; best: string; score: number }
export interface TtCensus { slots: number; used: number; byDepth: number[]; exact: number; lower: number; upper: number; mb: number }
export interface TtView { census: TtCensus; stores: number; replaced: number; millis: number; nodes: number; depth: number; recommendMb: number; moveMs: number }
export interface EvalSplit { fen: string; total: number; terms: { key: string; white: number }[] }
/** ForgeMAX's net in a position: output (cp, side to move), strongest hidden neurons
 *  [index, activation 0..1, share of the output -1..1], input weights [square, neuron, -1..1]. */
export interface NetView { eval: number; hidden: [number, number, number][]; links: [number, number, number][] }
export interface RunView { id: number; ts: number; kind: string; title: string; data: unknown }
export interface Suite { id: string; name: string; epd: string }
export interface LabProfile { id: string; name: string; description: string; features: SearchFeatures; book: BookPlan | null; source: string }
export interface TuneResult { best: SearchFeatures; tried: BenchRow[] }

export const api = {
  catalog: () => invoke<CatalogView>("get_catalog"),
  state: () => invoke<GameView>("get_state"),
  newGame: (boardId: string, seats: Seat[], timeControl: TimeControl | null = null) => invoke<GameView>("new_game", { boardId, seats, timeControl }),
  setClockRunning: (running: boolean) => invoke<GameView>("set_clock_running", { running }),
  timePresets: () => invoke<[string, TimeControl][]>("time_presets"),
  reviewGame: (msPerPosition: number) => invoke<Review>("review_game", { msPerPosition }),
  cachedReview: (msPerPosition: number) => invoke<Review | null>("cached_review", { msPerPosition }),
  rematch: (random: boolean) => invoke<GameView>("rematch", { random }),
  premoveTargets: (team: number) => invoke<LegalView[]>("premove_targets", { team }),
  leaderboard: () => invoke<RatingRow[]>("leaderboard"),
  piecePreview: (piece: PieceDescJson) => invoke<Reach[]>("piece_preview", { piece }),
  boardValidate: (board: BoardDescJson, extra: PieceDescJson[]) => invoke<void>("board_validate", { board, extra }),
  modSave: (draft: { id: string; name: string; author: string; description: string; pieces: { desc: PieceDescJson; svg: string | null }[]; boards: BoardDescJson[]; themes?: { id: string; name: string; layer: string; vars: Record<string, string> }[]; pieceSets?: { id: string; name: string; description: string; svgs: Record<string, string> }[] }) => invoke<CatalogView>("mod_save", { draft }),
  modExport: (modPath: string, out: string) => invoke<void>("mod_export", { modPath, out }),
  modImport: (zip: string, overwrite: boolean) => invoke<CatalogView>("mod_import", { zip, overwrite }),
  readSvg: (path: string) => invoke<string>("read_svg", { path }),
  pgnRead: (path: string) => invoke<PgnSummary[]>("pgn_read", { path }),
  pgnOpen: (path: string, index: number) => invoke<GameView>("pgn_open", { path, index }),
  pgnImportDb: (path: string) => invoke<{ imported: number; failed: number }>("pgn_import_db", { path }),
  gamesSearch: (filter: GameFilter) => invoke<GameRow[]>("games_search", { filter }),
  storedOpen: (id: number) => invoke<GameView>("stored_open", { id }),
  openingInfo: () => invoke<OpeningInfo>("opening_info"),
  bookList: () => invoke<BookLine[]>("book_list"),
  bookSave: (lines: BookLine[]) => invoke<BookLine[]>("book_save", { lines }),
  bookReset: () => invoke<BookLine[]>("book_reset"),
  gameFrames: () => invoke<Frames>("game_frames"),
  // Raw binary body: an array of numbers in JSON is far too slow for a video.
  saveBytes: (path: string, data: Uint8Array) => invoke<void>("save_bytes", data, { headers: { path: encodeURIComponent(path) } }),
  backupCreate: (path: string) => invoke<void>("backup_create", { path }),
  backupRestore: (path: string) => invoke<void>("backup_restore", { path }),
  welcomeInfo: () => invoke<WelcomeInfo>("welcome_info"),
  continueLast: () => invoke<GameView>("continue_last"),
  puzzlesScan: () => invoke<{ scanned: number; added: number }>("puzzles_scan"),
  puzzlesList: () => invoke<Puzzle[]>("puzzles_list"),
  puzzleLoad: (id: number) => invoke<GameView>("puzzle_load", { id }),
  puzzleAttempt: (id: number, uci: string) => invoke<{ attempt: PuzzleAttempt; view: GameView }>("puzzle_attempt", { id, uci }),
  trainerStart: (team: number, source: "book" | "repertoire" = "book") => invoke<GameView>("trainer_start", { team, source }),
  trainerMove: (uci: string) => invoke<TrainerMove>("trainer_move", { uci }),
  trainerReply: () => invoke<{ view: GameView; outOfBook: boolean }>("trainer_reply"),
  explainPly: (ply: number) => invoke<Note[]>("explain_ply", { ply }),
  endgameStart: (kind: string, index: number) => invoke<GameView>("endgame_start", { kind, index }),
  endgameHint: (kind: string) => invoke<EndgameHint>("endgame_hint", { kind }),
  setupOf: (boardId: string, which: "current" | "start" | "empty") => invoke<SetupDesc>("setup_of", { boardId, which }),
  setupFromFen: (boardId: string, fen: string) => invoke<SetupDesc>("setup_from_fen", { boardId, fen }),
  setupCheck: (boardId: string, setup: SetupDesc) => invoke<SetupCheck>("setup_check", { boardId, setup }),
  setupStart: (boardId: string, setup: SetupDesc, seats: Seat[], timeControl: TimeControl | null) => invoke<GameView>("setup_start", { boardId, setup, seats, timeControl }),
  setSeats: (seats: Seat[]) => invoke<GameView>("set_seats", { seats }),
  play: (uci: string, godOverride = false) => invoke<GameView>("play_move", { uci, godOverride }),
  engineMove: () => invoke<EngineMoveResult>("engine_move"),
  stop: () => invoke<GameView>("stop_engine"),
  goto: (ply: number) => invoke<GameView>("goto_ply", { ply }),
  resign: (team: number) => invoke<GameView>("resign", { team }),
  setGodLock: (locked: boolean) => invoke<GameView>("set_god_lock", { locked }),
  /** `power` = ELO cap (null = full strength), `style` = evaluation style (null = neutral). */
  analyze: (engineId: string | null, moveTimeMs: number, power: number | null = null, style: string | null = null, extra: string[] | null = null) => invoke<AnalysisView>("analyze", { engineId, moveTimeMs, power, style, extra }),
  exploreView: (moves: string[]) => invoke<GameView>("explore_view", { moves }),
  puzzlePeek: (id: number, moves: string[]) => invoke<GameView>("puzzle_peek", { id, moves }),
  autoBackupGet: () => invoke<BackupState>("auto_backup_get"),
  autoBackupSet: (config: BackupConfig) => invoke<BackupState>("auto_backup_set", { config }),
  autoBackupNow: () => invoke<string>("auto_backup_now"),
  syncGet: () => invoke<SyncState>("sync_get"),
  syncSet: (config: SyncConfig) => invoke<SyncState>("sync_set", { config }),
  syncNow: () => invoke<SyncReport>("sync_now"),
  mirrorBuild: () => invoke<MirrorView>("mirror_build"),
  mirrorGet: () => invoke<MirrorView | null>("mirror_get"),
  mirrorSpec: () => invoke<EngineSpec>("mirror_spec"),
  teachStart: () => invoke<GameView>("teach_start"),
  teachMove: (uci: string) => invoke<GameView>("teach_move", { uci }),
  teachCancel: () => invoke<GameView>("teach_cancel"),
  lessonsList: () => invoke<Lesson[]>("lessons_list"),
  lessonDelete: (boardId: string, pos: string) => invoke<Lesson[]>("lesson_delete", { boardId, pos }),
  rivalMemory: () => invoke<Record<string, RivalRecord>>("rival_memory"),
  rivalHello: () => invoke<RtLine[]>("rival_hello"),
  nightlyGet: () => invoke<NightlyView>("nightly_get"),
  nightlySet: (config: NightlyConfig) => invoke<NightlyView>("nightly_set", { config }),
  nightlyRunNow: () => invoke<TournamentState>("nightly_run_now"),
  netStatus: () => invoke<NetStatus>("net_status"),
  netTrain: (games: number, epochs: number) => invoke<NetStatus>("net_train", { games, epochs }),
  netStop: () => invoke<void>("net_stop"),
  netDelete: () => invoke<NetStatus>("net_delete"),
  detectEngines: () => invoke<FoundEngine[]>("detect_engines"),
  commentLast: () => invoke<Commentary>("comment_last"),
  exportPgn: () => invoke<string>("export_pgn"),
  saveEngine: (spec: EngineSpec) => invoke<EngineSpec[]>("save_engine", { spec }),
  deleteEngine: (id: string) => invoke<EngineSpec[]>("delete_engine", { id }),
  testEngine: (path: string) => invoke<EngineProbe>("test_engine", { path }),
  stats: () => invoke<Stats>("get_stats"),
  bookHere: () => invoke<BookMove[]>("book_here"),
  storedPgn: (id: number) => invoke<string | null>("stored_game_pgn", { id }),
  tournamentStart: (config: TournamentConfig) => invoke<TournamentState>("tournament_start", { config }),
  tournamentStatus: () => invoke<TournamentState>("tournament_status"),
  tournamentMaxConcurrency: () => invoke<number>("tournament_max_concurrency"),
  boardsList: () => invoke<BoardsView>("boards_list"),
  boardAdd: () => invoke<BoardsView>("board_add"),
  boardOpen: (id: number) => invoke<BoardsView>("board_open", { id }),
  boardClose: (id: number) => invoke<BoardsView>("board_close", { id }),
  tournamentStop: () => invoke<void>("tournament_stop"),
  licenseStatus: () => invoke<LicenseStatus>("license_status"),
  adminLogin: (key: string) => invoke<boolean>("admin_login", { key }),
  adminLogout: () => invoke<void>("admin_logout"),
  tournamentGod: (x: { paused?: boolean; locked?: boolean; round?: string; uci?: string }) => invoke<GodState>("tournament_god", x),
  tournamentGodState: () => invoke<GodState>("tournament_god_state"),
  developerGuide: () => invoke<string>("developer_guide"),
  adsList: () => invoke<AdsView>("ads_list"),
  bugHost: (name: string, port: number, timeControl: TimeControl | null) => invoke<BugView>("bug_host", { name, port, timeControl }),
  bugJoin: (address: string, name: string) => invoke<BugView>("bug_join", { address, name }),
  bugMove: (board: number, uci: string) => invoke<BugView>("bug_move", { board, uci }),
  bugResign: () => invoke<BugView>("bug_resign"),
  bugLeave: () => invoke<BugView>("bug_leave"),
  bugState: () => invoke<BugView>("bug_state"),
  /** Brain map: watch "off", a seat number ("0", "1") or "analysis"; `cap` = drawn nodes. */
  brainSet: (watch: string, cap: number) => invoke<number>("brain_set", { watch, cap }),
  labGet: () => invoke<LabView>("lab_get"),
  labSet: (features: SearchFeatures) => invoke<LabView>("lab_set", { features }),
  labBench: (configs: SearchFeatures[], depth: number) => invoke<BenchRow[]>("lab_bench", { configs, depth }),
  labJobs: () => invoke<JobView[]>("lab_jobs"),
  labJobCancel: (id: number) => invoke<boolean>("lab_job_cancel", { id }),
  labJobsClear: () => invoke<void>("lab_jobs_clear"),
  labSprt: (a: Contender, b: Contender, settings: MatchSettings) => invoke<number>("lab_sprt", { a, b, settings }),
  labLeague: (players: Contender[], settings: MatchSettings, pairsEach: number) => invoke<number>("lab_league", { players, settings, pairsEach }),
  labSpsa: (base: SearchFeatures, settings: MatchSettings, spsa: { keys: string[]; iterations: number }) => invoke<number>("lab_spsa", { base, settings, spsa }),
  labEpdRun: (suite: string | null, epd: string | null, features: SearchFeatures, times: number[]) => invoke<number>("lab_epd_run", { suite, epd, features, times }),
  labEpdCheck: (epd: string) => invoke<{ positions: number; problems: string[] }>("lab_epd_check", { epd }),
  labDisagree: (a: SearchFeatures, b: SearchFeatures, depth: number, games: number, limit: number) => invoke<number>("lab_disagree", { a, b, depth, games, limit }),
  labBlunders: (features: SearchFeatures, games: number, dropCp: number, recheckMs: number) => invoke<number>("lab_blunders", { features, games, dropCp, recheckMs }),
  labTree: (fen: string, depth: number, features: SearchFeatures) => invoke<TreeView>("lab_tree", { fen, depth, features }),
  labTt: (fen: string, features: SearchFeatures, moveMs: number) => invoke<TtView>("lab_tt", { fen, features, moveMs }),
  labProfileRun: (features: SearchFeatures, depth: number) => invoke<BenchRow>("lab_profile_run", { features, depth }),
  labEvalSplit: (fens: string[]) => invoke<EvalSplit[]>("lab_eval_split", { fens }),
  labHistory: (limit: number) => invoke<RunView[]>("lab_history", { limit }),
  labHistoryAdd: (kind: string, title: string, data: unknown) => invoke<number>("lab_history_add", { kind, title, data }),
  mindTimeline: () => invoke<unknown[]>("mind_timeline"),
  mindTimelineAdd: (snap: unknown) => invoke<number>("mind_timeline_add", { snap }),
  mindTimelineClear: () => invoke<void>("mind_timeline_clear"),
  mindNet: (fen: string) => invoke<NetView | null>("mind_net", { fen }),
  labHistoryDelete: (id: number) => invoke<void>("lab_history_delete", { id }),
  labSaveText: (path: string, text: string) => invoke<void>("lab_save_text", { path, text }),
  labSuites: () => invoke<Suite[]>("lab_suites"),
  labSuiteSave: (suite: Suite) => invoke<Suite>("lab_suite_save", { suite }),
  labSuiteDelete: (id: string) => invoke<void>("lab_suite_delete", { id }),
  labSuiteFromFound: (name: string, found: unknown[]) => invoke<Suite>("lab_suite_from_found", { name, found }),
  booksList: () => invoke<BookInfo[]>("books_list"),
  booksLines: (id: string) => invoke<BookLine[]>("books_lines", { id }),
  booksCreate: (name: string, copyOf: string | null) => invoke<BookInfo>("books_create", { name, copyOf }),
  booksRename: (id: string, name: string) => invoke<void>("books_rename", { id, name }),
  booksDelete: (id: string) => invoke<void>("books_delete", { id }),
  booksPutLines: (id: string, lines: BookLine[]) => invoke<number>("books_put_lines", { id, lines }),
  booksImportPgn: (id: string, pgn: string, maxPlies: number) => invoke<{ added: number; skipped: number; total: number }>("books_import_pgn", { id, pgn, maxPlies }),
  booksActive: () => invoke<BookPlan>("books_active"),
  booksSetActive: (plan: BookPlan) => invoke<BookPlan>("books_set_active", { plan }),
  labProfiles: () => invoke<LabProfile[]>("lab_profiles"),
  labProfileSave: (profile: LabProfile) => invoke<LabProfile>("lab_profile_save", { profile }),
  labProfileDelete: (id: string) => invoke<void>("lab_profile_delete", { id }),
  labProfileMod: (id: string) => invoke<string>("lab_profile_mod", { id }),
  labAutotune: () => invoke<TuneResult>("lab_autotune"),
  labTexel: () => invoke<TexelView>("lab_texel"),
  labTexelApply: (params: EvalParams | null) => invoke<void>("lab_texel_apply", { params }),
  classicsList: () => invoke<ClassicInfo[]>("classics_list"),
  classicsOpen: (nick: string) => invoke<GameView>("classics_open", { nick }),
  examStart: () => invoke<ExamView>("exam_start"),
  examMove: (uci: string) => invoke<ExamView>("exam_move", { uci }),
  balance: (boardId: string, games: number, ms: number) => invoke<BalanceView>("studio_balance", { boardId, games, ms }),
  selfbookClear: (boardId: string) => invoke<void>("studio_selfbook_clear", { boardId }),
  compare: (a: string, b: string, ms: number) => invoke<[CompareSide, CompareSide]>("studio_compare", { a, b, ms }),
  hoePick: () => invoke<HoeGame>("hoe_pick"),
  hoeAnswer: (id: number, whiteHuman: boolean, blackHuman: boolean) => invoke<HoeResult>("hoe_answer", { id, whiteHuman, blackHuman }),
  clockStats: () => invoke<ClockStats>("studio_clock_stats"),
  studyPlan: () => invoke<StudyPlan>("studio_plan"),
  studyPlanMark: (day: number, done: boolean) => invoke<StudyPlan>("studio_plan_mark", { day, done }),
  perfReady: () => invoke<PerfRow[]>("perf_ready"),
  perfNow: () => invoke<number>("perf_now"),
  challenges: () => invoke<ChallengesView>("challenges_list"),
  challengeUsed: (id: string) => invoke<void>("challenge_used", { id }),
  lanEmote: (code: string) => invoke<void>("lan_emote", { code }),
  lanSignal: (kind: string, data: string) => invoke<void>("lan_signal", { kind, data }),
  swissOpen: (rounds: number) => invoke<SwissDirector>("swiss_lan_open", { rounds }),
  swissPair: () => invoke<SwissDirector>("swiss_lan_pair"),
  swissResult: (pair: number, white: number) => invoke<SwissDirector>("swiss_lan_result", { pair, white }),
  swissView: () => invoke<SwissDirector>("swiss_lan_view"),
  swissClose: () => invoke<SwissDirector>("swiss_lan_close"),
  swissJoin: (address: string, name: string) => invoke<void>("swiss_lan_join", { address, name }),
  swissReport: (round: number, score: number) => invoke<void>("swiss_lan_report", { round, score }),
  swissLeave: () => invoke<void>("swiss_lan_leave"),
  developerGuideSave: (path: string) => invoke<void>("developer_guide_save", { path }),
  adminResetLearning: () => invoke<Stats>("admin_reset_learning"),
  reloadMods: () => invoke<CatalogView>("reload_mods"),
  settingsGet: () => invoke<Record<string, string>>("settings_get"),
  settingsSet: (key: string, value: string) => invoke<void>("settings_set", { key, value }),
  roundtableCouncil: (voices: string[], msEach: number) => invoke<RtLine[]>("roundtable_council", { voices, msEach }),
  roundtableStop: () => invoke<void>("roundtable_stop"),
  annotate: (ply: number, note: Annotation) => invoke<GameView>("annotate", { ply, note }),
  profilesList: () => invoke<ProfilesView>("profiles_list"),
  profileCreate: (name: string) => invoke<ProfilesView>("profile_create", { name }),
  profileSwitch: (id: string) => invoke<ProfilesView>("profile_switch", { id }),
  profileDelete: (id: string) => invoke<ProfilesView>("profile_delete", { id }),
  statsVisual: () => invoke<VisualStats>("stats_visual"),
  corrExport: (path: string, white: string, black: string) => invoke<void>("corr_export", { path, white, black }),
  corrImport: (path: string) => invoke<CorrView>("corr_import", { path }),
  campaignList: () => invoke<LevelView[]>("campaign_list"),
  campaignStart: (id: string) => invoke<GameView>("campaign_start", { id }),
  dailyStatus: () => invoke<DailyStatus>("daily_status"),
  srsDueList: () => invoke<SrsCard[]>("srs_due_list"),
  srsOpeningLoad: (item: string) => invoke<GameView>("srs_opening_load", { item }),
  srsOpeningAttempt: (uci: string) => invoke<DrillResult>("srs_opening_attempt", { uci }),
  guessStart: (gameId: number | null, side: number, classic?: string) => invoke<GuessView>("guess_start", { gameId, side, classic: classic ?? null }),
  guessMove: (uci: string) => invoke<GuessView>("guess_move", { uci }),
  calcStart: () => invoke<CalcView>("calc_start"),
  calcAnswer: (answer: string) => invoke<CalcResult>("calc_answer", { answer }),
  setVeil: (mode: Veil) => invoke<GameView>("set_veil", { mode }),
  repAdd: (side: number, note: string) => invoke<RepView>("rep_add", { side, note }),
  repHere: (side: number) => invoke<RepView>("rep_here", { side }),
  repDelete: (side: number, uci: string) => invoke<RepView>("rep_delete", { side, uci }),
  profileRating: () => invoke<MyRating>("profile_rating"),
  profileWeakness: () => invoke<Weakness>("profile_weakness"),
  profileAnalyze: (maxGames: number) => invoke<Weakness>("profile_analyze", { maxGames }),
  chatList: () => invoke<ChatMsg[]>("chat_list"),
  chatSend: (team: number | null, name: string, text: string, quick: string | null) => invoke<ChatMsg[]>("chat_send", { team, name, text, quick }),
  lanStatus: () => invoke<LanStatus>("lan_status"),
  lanHost: (boardId: string, team: number | null, name: string, port: number, timeControl: TimeControl | null) => invoke<LanStatus>("lan_host", { boardId, team, name, port, timeControl }),
  lanJoin: (address: string, name: string, watch = false) => invoke<LanStatus>("lan_join", { address, name, watch }),
  lanOffer: (kind: "draw" | "takeback") => invoke<GameView>("lan_offer", { kind }),
  lanAnswer: (accept: boolean) => invoke<GameView>("lan_answer", { accept }),
  lanLeave: () => invoke<LanStatus>("lan_leave"),
  version: () => invoke<string>("app_version"),
};

export function newSpec(partial: Partial<EngineSpec> = {}): EngineSpec {
  return {
    id: "internal", name: "ChessForge Internal", backend: { type: "internal" }, style: "default", chaos: 0,
    elo: null, depth: null, nodes: null, moveTimeMs: 800, useBook: false, resign: false, resignBelowCp: -800,
    ...partial,
  };
}

/** Human-readable error from a rejected invoke. */
export function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

export function scoreText(cp: number, mate: boolean): string {
  if (mate || Math.abs(cp) >= 29000) {
    const n = 30000 - Math.abs(cp);
    return `${cp > 0 ? "" : "-"}M${Math.max(1, Math.ceil(n / 2))}`;
  }
  const v = cp / 100;
  return `${v > 0 ? "+" : ""}${v.toFixed(2)}`;
}

// ---- Wave 7: study, challenges, LAN Swiss ----
export interface EvalParams { material: number; pst: number; mobility: number; kingShield: number; kingDanger: number; kingAttack: number; pawns: number; checkBonus: number; simplify: number; hanging: number; contempt: number }
export interface TexelView { positions: number; games: number; k: number; errorBefore: number; errorAfter: number; params: EvalParams; active: EvalParams | null }
export interface ClassicInfo { nick: string; white: string; black: string; date: string; site: string; result: string; moves: number }
export interface ExamLast { played: string; best: string; fromGame: string; credit: number; level: number }
export interface ExamView { view: GameView; idx: number; total: number; side: number; last: ExamLast | null; done: boolean; estimate: number | null }
export interface BalanceView { board: string; games: number; wins: [number, number]; draws: number; avgMoves: number; firstScore: number; bookPositions: number }
export interface CompareSide { name: string; best: string; score: number; mate: boolean; depth: number; nodes: number; millis: number; line: string[]; error: string | null }
export interface HoeGame { id: number; sans: string[]; result: string }
export interface HoeResult { correct: number; white: string; black: string; whiteHuman: boolean; blackHuman: boolean }
export interface ClockStats { games: number; moves: number; avgSecs: [number, number, number]; lowMoves: number; longest: [number, number, number, string] | null; flagged: number }
export interface StudyPlan { week: number; focus: string | null; days: { kind: string; done: boolean }[] }
export interface PerfRow { version: string; startupMs: number; coreMb: number; ts: number }
export interface Challenge { id: string; group: string; have: number; target: number; done: boolean }
export interface WeeklyChallenge { week: number; kind: string; param: string; have: number; target: number; done: boolean; daysLeft: number }
export interface ChallengesView { items: Challenge[]; weekly: WeeklyChallenge; weeksDone: number }
export interface SwissRow { name: string; score: number; games: number }
export interface SwissDirector { open: boolean; rounds: number; round: number; port: number; players: SwissRow[]; pairs: { white: string; black: string; result: number | null; disputed: boolean }[]; bye: string | null; roundDone: boolean }
export type SwissPlayerMsg =
  | { t: "pairing"; round: number; color: number; opponent: string; hostIp: string }
  | { t: "bye"; round: number }
  | { t: "standings"; round: number; rounds: number; rows: SwissRow[] }
  | { t: "closed"; reason: string };
