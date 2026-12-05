import { lazy, Suspense, type ComponentType, useCallback, useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { Activity, BrainCircuit, Camera, Cpu, Database, GraduationCap, Medal, Grid2x2, Minimize2, Moon, Network, PanelLeftClose, PanelLeftOpen, Palette, Puzzle, Settings, ShieldCheck, Sun, Swords, Trophy } from "lucide-react";
import { api, errText, newSpec, scoreText, type AnalysisView, type CatalogView, type Decision, type GameView, type LanStatus, type RtLine, type Reason, type Veil, type LegalView, type LicenseStatus, type MoveClass, type Note, type PieceView, type Puzzle as PuzzleData, type Review, type Seat, type TimeControl, type TournamentState, type BoardsView, type BugView, type JobView } from "./api";
import { ClockFace } from "./clock";
import { CLS, EndCard, ReviewCard, reviewMatches } from "./review";
import { LearnCard, LearnPanel, TeacherCard, type LearnMode } from "./learn";
import { LiveCard, type LiveGame } from "./compete";
import { GodCard } from "./god";
import { AdSlot, type AdsMode } from "./ads";
import { GamesBrowser, OpeningCard } from "./data";
import { exportGif, exportPng, exportVideo, videoType } from "./exporter";
import { boardText, say } from "./speech";
import { newSince, type Release } from "./changelog";
import { ChatCard } from "./chat";
import { Avatar, personaName, RoundtableCard, useRoundtableEvents } from "./roundtable";
import { isTrain, TrainCard, type TrainActions, type TrainMode } from "./training";
import { isFullscreen, setFullscreen, type ViewMode } from "./platform";
const Board3D = lazy(() => import("./Board3D"));
// Heavy panels load the first time they open, so the app starts faster.
/** A component from a module loaded on first use (its own chunk), shown when ready. */
function deferred<M, K extends keyof M>(load: () => Promise<M>, k: K): M[K] {
  const L = lazy(async () => ({ default: (await load())[k] as ComponentType<object> }));
  return ((props: object) => <Suspense fallback={null}><L {...props} /></Suspense>) as M[K];
}
// Screens and drawer panels that are not needed to show the board load on demand.
const PositionEditor = deferred(() => import("./editor"), "PositionEditor");
const MultiBoard = deferred(() => import("./multiboard"), "MultiBoard");
const ExploreBoard = deferred(() => import("./explore"), "ExploreBoard");
const RivalsPanel = deferred(() => import("./rivals"), "RivalsPanel");
const studio = () => import("./studio");
const BalanceCard = deferred(studio, "BalanceCard");
const ChallengesPanel = deferred(studio, "ChallengesPanel");
const ClassicsCard = deferred(studio, "ClassicsCard");
const ClockStatsCard = deferred(studio, "ClockStatsCard");
const CompareCard = deferred(studio, "CompareCard");
const ExamStartCard = deferred(studio, "ExamStartCard");
const HoeCard = deferred(studio, "HoeCard");
const StudyPlanCard = deferred(studio, "StudyPlanCard");
const SwissLanCard = deferred(studio, "SwissLanCard");
const EngineLab = lazy(() => import("./lab").then((m) => ({ default: m.EngineLab })));
const ModsHub = lazy(() => import("./modkit").then((m) => ({ default: m.ModsHub })));
const VisionCard = lazy(() => import("./vision").then((m) => ({ default: m.VisionCard })));
import { AnnotCard, ANN_COLORS, CorrCard, emptyNote, VisualStatsCard } from "./annot";
import { LanBar, LanPanel } from "./lan";
import { BughousePanel, BughouseScreen } from "./bughouse";
import { Welcome } from "./welcome";
import { commentText } from "./why";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { listen } from "@tauri-apps/api/event";
import { Board, type Marks } from "./Board";
import { evalFill, outlineFor, svgInner } from "./geometry";
import { allThemes, applyTheme, defaultChoice, isDark, randomMono, timeBackground, type CustomColors, type ThemeChoice } from "./themes";
import { allSets, artFor } from "./pieceSets";
import { AnalysisCard, GameCard, MovesCard, PlayPanel } from "./panels";
import { EnginesPanel, StatsPanel, TournamentPanel } from "./managers";
import { Appearance, SettingsPanel } from "./settings";
import { CommandPalette, GameSummary, PanelSlot, plyPicture, resetFrames, PieceGenCard, PosterCard, ThemeEditorCard, WallpaperCard, applyZoom, keyFor, savePhoto, startAmbient, useShortcuts, type PaletteAction } from "./visual";
import { Drawer, Toasts, type ToastMsg } from "./ui";
import { TOUR_KEY, Tutorial, tourSignal } from "./Tutorial";
import { playMoveSound, type SoundProfile } from "./sound";
import { checkForUpdate, newerThan, type UpdateInfo } from "./update";
import { boardName, engineName, errorText, pieceName, reasonText, setLang, styleLabel, t, teamName, type Lang } from "./i18n";

const PREFS_VERSION = 2;

export interface Prefs {
  v: number;
  lang: Lang;
  theme: ThemeChoice;
  custom: CustomColors;
  pieceSet: string;
  arrows: boolean;
  blocks: boolean;
  chat: boolean;
  showBest: boolean;
  showWorst: boolean;
  showPv: boolean;
  trail: boolean;
  live: boolean;
  analysisEngine: string | null;
  analysisMs: number;
  /** Analysis power: an ELO cap, or null = full strength (the default). */
  analysisPower: number | null;
  /** Analysis style: "default" = neutral evaluation (the default). */
  analysisStyle: string;
  /** Commentator: a line about every move in the analysis chat. */
  commentator: boolean;
  delay: number;
  rot: number;
  coords: boolean;
  showLegal: boolean;
  animMs: number;
  sound: boolean;
  railOpen: boolean;
  sideOpen: boolean;
  timeControl: TimeControl | null;
  reviewMs: number;
  randomColors: boolean;
  teacher: boolean;
  soundProfile: SoundProfile | "theme";
  colorblind: boolean;
  welcome: boolean;
  lanName: string;
  /** Presentation (big board for teaching) or streamer (board and clocks only). */
  viewMode: ViewMode;
  /** Streamer mode: chroma-green background for OBS keying. */
  streamGreen: boolean;
  /** Optional 3D board (the 2D board is the default). */
  board3d: boolean;
  /** Promo slot: house ads (local, default), off, or an online provider (opt-in). */
  ads: AdsMode;
  /** Online ad provider page (https), used only when `ads` is "online". */
  adsUrl: string;
  /** Split screen: a second board for your own lines beside the game. */
  split: boolean;
  /** Background follows the time of day (dawn, day, dusk, night). */
  timeTheme: boolean;
  /** Say every move aloud (local system voices only). */
  speakMoves: boolean;
  /** Table mode: two people at one screen, the top player's name and clock face them. */
  tableMode: boolean;
  /** Epic mode: fire on captures, a cinematic beat on check and mate (off by default). */
  epic: boolean;
  /** Pieces breathe gently while idle (respects reduced motion). */
  animatedPieces: boolean;
  /** Interface zoom, percent (75-200). */
  zoom: number;
  /** Keyboard shortcuts: action -> key (empty = defaults). */
  keys: Record<string, string>;
  /** Side panel order and pins (card ids). */
  panelOrder: string[];
  panelPinned: string[];
  /** Focus mode: only the board, the clocks and the moves. */
  focus: boolean;
  /** 3D environment: "studio" (default), "park", "night", "cafe". */
  env3d: string;
  /** Cinematic replay camera style and soft generated music. */
  cinemaCam: string;
  cinemaMusic: boolean;
}

const defaultPrefs: Prefs = {
  v: PREFS_VERSION, lang: "en", theme: defaultChoice, custom: {}, pieceSet: "minimal", arrows: true, blocks: false, chat: true, showBest: true, showWorst: true,
  showPv: true, trail: true, live: false, analysisEngine: null, analysisMs: 700, analysisPower: null, analysisStyle: "default", commentator: false, delay: 500, rot: 0, coords: true, showLegal: true, animMs: 200,
  sound: true, railOpen: false, sideOpen: true, timeControl: null, reviewMs: 250, randomColors: false, teacher: false, soundProfile: "theme", colorblind: false, welcome: true, lanName: "", viewMode: "normal", streamGreen: false, board3d: false, ads: "house", adsUrl: "",
  split: false, timeTheme: false, speakMoves: false, tableMode: false, epic: false, animatedPieces: false, zoom: 100, keys: {}, panelOrder: [], panelPinned: [], focus: false, env3d: "studio", cinemaCam: "swing", cinemaMusic: false,
};

type DrawerKind = "play" | "engines" | "tournaments" | "learn" | "challenges" | "mods" | "themes" | "database" | "lan" | "settings";
type SettingsSection = "appearance" | "visual" | "board" | "gameplay" | "data" | "about" | "ads";

export function parseSq(name: string, w: number): number {
  const x = name.charCodeAt(0) - 97;
  const y = parseInt(name.slice(1), 10) - 1;
  return y * w + x;
}

export function uciCells(uci: string, w: number): [number, number] {
  const m = /^([a-z]\d+)([a-z]\d+)/.exec(uci);
  return m ? [parseSq(m[1], w), parseSq(m[2], w)] : [0, 0];
}

const STRIP = 36;
const GAP = 8;
const EVAL_W = 14;

export default function App() {
  const [catalog, setCatalog] = useState<CatalogView | null>(null);
  const [view, setView] = useState<GameView | null>(null);
  const [prefs, setPrefsState] = useState<Prefs>(defaultPrefs);
  const [analysis, setAnalysis] = useState<AnalysisView | null>(null);
  const [decision, setDecision] = useState<Decision | null>(null);
  const [decisionWhy, setDecisionWhy] = useState<Reason[]>([]);
  const [chatLog, setChatLog] = useState<string[]>([]);
  const [paused, setPaused] = useState(true);
  const [thinking, setThinking] = useState(false);
  const [analyzing, setAnalyzing] = useState(false);
  const [toasts, setToasts] = useState<ToastMsg[]>([]);
  const [drawer, setDrawer] = useState<DrawerKind | null>(null);
  const [settingsFocus, setSettingsFocus] = useState<SettingsSection | undefined>(undefined);
  const [license, setLicense] = useState<LicenseStatus | null>(null);
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  /** Install progress 0..1, -1 = started with unknown size, null = not installing. */
  const [updating, setUpdating] = useState<number | null>(null);
  const [tour, setTour] = useState(false);
  const [editing, setEditing] = useState(false);
  const [editFen, setEditFen] = useState<string | undefined>(undefined);
  const [review, setReview] = useState<Review | null>(null);
  const [reviewProgress, setReviewProgress] = useState<{ done: number; total: number } | null>(null);
  const [showReview, setShowReview] = useState(false);
  const [premove, setPremove] = useState<string | null>(null);
  const [premoveHints, setPremoveHints] = useState<LegalView[] | null>(null);
  const [dropKind, setDropKind] = useState<string | null>(null);
  // Bughouse over LAN (4 players): the core sends the whole match on every change.
  const [bug, setBug] = useState<BugView | null>(null);
  const [learn, setLearn] = useState<LearnMode | TrainMode | null>(null);
  const [hinting, setHinting] = useState(false);
  const [notes, setNotes] = useState<Note[] | null>(null);
  const [teaching, setTeaching] = useState(false);
  const [watching, setWatching] = useState(false);
  const [live, setLive] = useState<LiveGame | null>(null);
  // Multi-board: tiles of every game, and live tournament games by round.
  const [multi, setMulti] = useState(false);
  const [lab, setLab] = useState(false);
  const [boards, setBoards] = useState<BoardsView | null>(null);
  const [liveTiles, setLiveTiles] = useState<Record<string, LiveGame>>({});
  const watchRound = useRef<string | null>(null);
  const [tourState, setTourState] = useState<TournamentState | null>(null);
  const [exporting, setExporting] = useState<string | null>(null);
  const [cinema, setCinema] = useState(false);
  const [palette, setPalette] = useState(false);
  const [summary, setSummary] = useState(false);
  const lastOutcome = useRef<{ type: string; plies: number; board: string } | null>(null);
  const photo = useRef<((scale: number) => string) | null>(null);
  const [whatsNew, setWhatsNew] = useState<Release[] | null>(null);
  const [hour, setHour] = useState(() => new Date().getHours());
  const [welcome, setWelcome] = useState(false);
  const [moveSaid, setMoveSaid] = useState("");
  const [rtFeed, setRtFeedState] = useState<RtLine[]>([]);
  const [rtFocus, setRtFocus] = useState<string | null>(null);
  const [lanSt, setLanSt] = useState<LanStatus | null>(null);
  const [veil, setVeil] = useState<Veil>("off");
  const [campaign, setCampaign] = useState<string | null>(null);
  const [area, setArea] = useState({ w: 0, h: 0 });
  const busy = useRef(false);
  // Roundtable feed: council lines, engine banter and tournament banter (newest last, capped).
  const setRtFeed = useCallback((f: (old: RtLine[]) => RtLine[]) => setRtFeedState((old) => f(old).slice(-80)), []);
  const addRt = useCallback((l: RtLine) => setRtFeed((old) => [...old, l]), [setRtFeed]);
  useRoundtableEvents(addRt);
  const lastDrawer = useRef<DrawerKind>("play");
  const toastId = useRef(1);
  const tourChecked = useRef(false);
  const prevCursor = useRef<{ hash: string; cursor: number } | null>(null);
  setLang(prefs.lang);

  const toast = useCallback((text: string, kind: ToastMsg["kind"] = "info") => {
    setToasts((t) => (t.some((x) => x.text === text) ? t : [...t.slice(-3), { id: toastId.current++, text, kind }]));
  }, []);
  const closeToast = useCallback((id: number) => setToasts((t) => t.filter((x) => x.id !== id)), []);
  const fail = useCallback((e: unknown) => toast(errorText(errText(e)), "error"), [toast]);
  useEffect(() => {
    api.bugState().then(setBug).catch(() => undefined);
    const un = listen<BugView>("bughouse", (e) => setBug(e.payload));
    const un2 = listen<string>("bughouse-refused", (e) => toast(errorText(e.payload), "error"));
    // Engine Lab jobs run in the background: say when one ends, even with the Lab closed.
    const un3 = listen<JobView>("lab-job", (e) => {
      const j = e.payload;
      const kind = t(`lab.job.k.${j.kind}`);
      if (j.state === "failed") toast(t("lab.job.toastFailed", { kind, error: j.error ?? "" }), "error");
      else toast(t(j.state === "cancelled" ? "lab.job.toastStopped" : "lab.job.toastDone", { kind, title: j.title }));
    });
    return () => { un.then((f) => f()); un2.then((f) => f()); un3.then((f) => f()); };
  }, [toast]);

  const setPrefs = useCallback((p: Partial<Prefs>) => {
    setPrefsState((old) => {
      const next = { ...old, ...p };
      api.settingsSet("ui", JSON.stringify(next)).catch(() => undefined);
      return next;
    });
  }, []);

  // Boot.
  useEffect(() => {
    (async () => {
      try {
        const [c, v, s, lic] = await Promise.all([api.catalog(), api.state(), api.settingsGet(), api.licenseStatus()]);
        setCatalog(c);
        setView(v);
        api.settingsSet("tzOffset", String(new Date().getTimezoneOffset())).catch(() => undefined);
        setLicense(lic);
        if (s.ui) {
          try {
            const saved = JSON.parse(s.ui) as Partial<Prefs>;
            // Prefs from before the redesign keep their behaviour but adopt the new default look.
            const migrated = saved.v === PREFS_VERSION ? saved : { ...saved, v: PREFS_VERSION, theme: defaultChoice, pieceSet: "minimal", custom: {} };
            setPrefsState({ ...defaultPrefs, ...migrated });
          } catch {
            /* corrupt prefs: keep defaults */
          }
        } else {
          // First launch: the black-and-white look, one of its combinations drawn at random (then kept).
          setPrefs(randomMono());
        }
        if (s.updateEnabled === "true") {
          checkForUpdate().then(setUpdate).catch(() => undefined);
        }
        // What's new: once, after the app was updated (not on a fresh install).
        api.version().then((cur) => {
          const seen = localStorage.getItem("cf.seenVersion");
          localStorage.setItem("cf.seenVersion", cur);
          if (seen && newerThan(cur, seen)) {
            const notes = newSince(seen, cur, newerThan);
            if (notes.length) setWhatsNew(notes);
          }
        }).catch(() => undefined);
      } catch (e) {
        fail(e);
      }
    })();
  }, [fail]);

  const themes = useMemo(() => allThemes(catalog?.themes ?? []), [catalog]);
  // Time of day: check the hour once a minute (only while the option is on).
  useEffect(() => {
    if (!prefs.timeTheme) return;
    setHour(new Date().getHours());
    const id = window.setInterval(() => setHour(new Date().getHours()), 60_000);
    return () => window.clearInterval(id);
  }, [prefs.timeTheme]);
  useEffect(() => applyTheme(prefs.timeTheme ? { ...prefs.theme, background: timeBackground(hour) } : prefs.theme, themes, prefs.custom), [prefs.theme, prefs.custom, prefs.timeTheme, hour, themes]);
  useEffect(() => document.documentElement.style.setProperty("--move-ms", `${prefs.animMs}ms`), [prefs.animMs]);

  const sets = useMemo(() => allSets(catalog?.pieceSets ?? []), [catalog]);
  const pieces = useMemo(() => new Map<string, PieceView>((catalog?.pieces ?? []).map((p) => [p.id, p])), [catalog]);
  const art = useCallback((p: PieceView | undefined) => artFor(sets, prefs.pieceSet, p), [sets, prefs.pieceSet]);

  // Board size: fit the stage, keeping room for player strips and the eval bar.
  // A callback ref: the board area is mounted again after full-screen views (Lab, 3D…),
  // and an observer left on the old element reported 0 x 0, shrinking the board to its minimum.
  const areaObs = useRef<ResizeObserver | null>(null);
  const areaRef = useCallback((el: HTMLDivElement | null) => {
    areaObs.current?.disconnect();
    areaObs.current = null;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => {
      if (e.contentRect.width > 0 && e.contentRect.height > 0) setArea({ w: e.contentRect.width, h: e.contentRect.height });
    });
    ro.observe(el);
    areaObs.current = ro;
  }, []);

  // Move sounds.
  useEffect(() => {
    if (!view) return;
    const p = prevCursor.current;
    if (prefs.sound && p && view.cursor === p.cursor + 1 && view.cursor === view.history.length) {
      playMoveSound(view.history[view.cursor - 1].san.includes("x"), prefs.soundProfile === "theme" ? undefined : prefs.soundProfile);
    }
    prevCursor.current = { hash: view.hash, cursor: view.cursor };
  }, [view, prefs.sound]);

  // A finished game leaves nothing to play: show the Play button again.
  useEffect(() => {
    if (view && view.outcome.type !== "ongoing") setPaused(true);
  }, [view]);

  // Engine seats move automatically (engine-vs-engine and human-vs-engine).
  useEffect(() => {
    if (!view || paused || busy.current || view.outcome.type !== "ongoing") return;
    const seat = view.seats[view.side];
    // Teaching: the engine waits for your correction.
    if (!seat || seat.human || seat.remote || view.teaching != null) return;
    const t = window.setTimeout(async () => {
      busy.current = true;
      setThinking(true);
      try {
        const r = await api.engineMove();
        // In fog of war the engine's move must stay hidden.
        setDecision(r.decision && !r.view.fog ? r.decision : null);
        setDecisionWhy(r.view.fog ? [] : r.why);
        if (r.banter.length) setRtFeed((old) => [...old, ...r.banter]);
        setView(r.applied ? r.view : await api.state());
      } catch (e) {
        fail(e);
        setPaused(true);
      } finally {
        busy.current = false;
        setThinking(false);
      }
    }, Math.max(0, prefs.delay));
    return () => window.clearTimeout(t);
  }, [view, paused, prefs.delay, fail]);

  const runAnalysis = useCallback(async (v: GameView) => {
    // No engine help in a running game against a person (the core refuses too).
    if (v.outcome.type !== "ongoing" || v.seats.some((s) => s.remote) || v.fog) return;
    setAnalyzing(true);
    try {
      const a = await api.analyze(prefs.analysisEngine, prefs.analysisMs, prefs.analysisPower, prefs.analysisStyle === "default" ? null : prefs.analysisStyle);
      setAnalysis(a);
      if (prefs.chat && a.ranked.length) {
        const best = a.ranked[0];
        const worst = a.ranked[a.ranked.length - 1];
        const who = teamName(v.teams[v.side]?.name ?? "");
        const line = a.pv.slice(0, 5).map((m) => m.san).join(" ");
        setChatLog((log) => [
          t("chat.line", { n: v.fullmove, who, best: best.san, bs: scoreText(best.score, a.mate), worst: worst.san, ws: scoreText(worst.score, false), line }),
          ...log,
        ].slice(0, 60));
      }
    } catch (e) {
      // Superseded analyses are expected; show real failures only.
      if (!String(e).includes("game is over")) fail(e);
    } finally {
      setAnalyzing(false);
    }
  }, [prefs.analysisEngine, prefs.analysisMs, prefs.analysisPower, prefs.analysisStyle, prefs.chat, fail]);

  useEffect(() => {
    if (!view || !prefs.live || view.variant.includes("duck")) return;
    const t = window.setTimeout(() => runAnalysis(view), 120);
    return () => window.clearTimeout(t);
  }, [view?.hash, view?.cursor, prefs.live]); // eslint-disable-line react-hooks/exhaustive-deps

  // Commentator: one line about each new move (the latest one only).
  const commented = useRef("");
  useEffect(() => {
    if (!view || !prefs.commentator || view.cursor === 0 || view.cursor !== view.history.length) return;
    if (view.fog || view.seats.some((x) => x.remote) || view.variant.includes("duck")) return;
    const key = `${view.hash}:${view.cursor}`;
    if (commented.current === key) return;
    commented.current = key;
    api.commentLast().then((c) => {
      const who = teamName(view.teams[c.team]?.name ?? "");
      setChatLog((log) => [commentText(c, who), ...log].slice(0, 60));
    }).catch(() => undefined);
  }, [view?.hash, view?.cursor, prefs.commentator]); // eslint-disable-line react-hooks/exhaustive-deps

  const act = useCallback(async (p: Promise<GameView>): Promise<boolean> => {
    try {
      setView(await p);
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  }, [fail]);

  const newGame = useCallback((board: string, seats: Seat[], timed = true) => {
    setAnalysis(null);
    setDecision(null);
    setPaused(true);
    const two = catalog?.boards.find((b) => b.id === board)?.teams.length === 2;
    return act(api.newGame(board, seats, timed && two ? prefs.timeControl : null));
  }, [act, catalog, prefs.timeControl]);

  // Post-game review: progress events, cached results when a game ends.
  useEffect(() => {
    const un = listen<{ done: number; total: number }>("review", (e) => setReviewProgress(e.payload));
    return () => { un.then((f) => f()); };
  }, []);
  const over = view ? view.outcome.type !== "ongoing" : false;
  useEffect(() => {
    if (!over || !view || view.teams.length !== 2 || !view.history.length) return;
    api.cachedReview(prefs.reviewMs).then((r) => { if (r) { setReview(r); setShowReview(true); } }).catch(() => undefined);
  }, [over, view?.history.length]); // eslint-disable-line react-hooks/exhaustive-deps
  const runReview = useCallback(() => {
    setShowReview(true);
    setReview(null);
    setReviewProgress({ done: 0, total: 1 });
    api.reviewGame(prefs.reviewMs).then(setReview, (e) => { fail(e); setShowReview(false); }).finally(() => setReviewProgress(null));
  }, [prefs.reviewMs, fail]);
  const rematch = useCallback(async () => {
    setReview(null);
    setShowReview(false);
    setAnalysis(null);
    setDecision(null);
    if (await act(api.rematch(prefs.randomColors))) setPaused(false);
  }, [act, prefs.randomColors]);

  // Pre-moves (human vs engine): while an engine is on move, the human may queue
  // one move. The core offers hints; when the human's turn starts the move is
  // played only if the core lists it as legal, otherwise it is discarded.
  const humanTeam = view && view.teams.length === 2 && view.outcome.type === "ongoing" && !view.seats[view.side]?.human
    ? view.seats.findIndex((s) => s.human) : -1;
  useEffect(() => {
    if (humanTeam < 0 || paused || !view) { setPremoveHints(null); return; }
    api.premoveTargets(humanTeam).then(setPremoveHints).catch(() => setPremoveHints(null));
  }, [view?.hash, humanTeam, paused]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!premove || !view) return;
    if (view.outcome.type !== "ongoing") { setPremove(null); return; }
    if (!view.seats[view.side]?.human) return;
    const uci = premove;
    setPremove(null);
    if (view.legal.some((m) => m.uci === uci)) {
      act(api.play(uci, false)).then((ok) => { if (ok) setPaused(false); });
    } else {
      toast(t("premove.discarded", { move: uci }));
    }
  }, [view, premove]); // eslint-disable-line react-hooks/exhaustive-deps

  // ---- view modes: Esc leaves presentation / streamer mode, F11 toggles fullscreen ----
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && prefs.viewMode !== "normal" && !document.querySelector(".modal-back, .drawer.open")) setPrefs({ viewMode: "normal" });
      if (e.key === "F11") {
        e.preventDefault();
        isFullscreen().then((f) => setFullscreen(!f)).catch(fail);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [prefs.viewMode, setPrefs, fail]);

  // ---- campaign: when a level's game ends, tell the result and refresh unlocks ----
  useEffect(() => {
    if (!campaign || !view || view.outcome.type === "ongoing") return;
    const id = campaign;
    setCampaign(null);
    (async () => {
      const levels = await api.campaignList().catch(() => []);
      const l = levels.find((x) => x.id === id);
      if (l?.done) {
        toast(l.reward ? t("camp.wonReward", { level: t(`camp.${id}.name`), reward: l.reward }) : t("camp.won", { level: t(`camp.${id}.name`) }));
        api.catalog().then(setCatalog).catch(() => undefined);
      } else toast(t("camp.notYet", { level: t(`camp.${id}.name`) }));
    })();
  }, [view?.outcome.type, campaign]); // eslint-disable-line react-hooks/exhaustive-deps

  // ---- optional LAN games: the core pushes every remote move and status change ----
  useEffect(() => {
    const a = listen<GameView>("lan-view", (e) => {
      setView(e.payload);
      setPaused(false); // lets you queue pre-moves while the other player thinks
      if (e.payload.history.length === 0) { setAnalysis(null); setDecision(null); setReview(null); setShowReview(false); }
    });
    api.lanStatus().then(setLanSt).catch(() => undefined);
    const b = listen<LanStatus>("lan", (e) => {
      setLanSt(e.payload);
      if (e.payload.error) toast(errorText(e.payload.error), "error");
      api.state().then(setView).catch(() => undefined); // e.g. the opponent left: their seat is now local
    });
    return () => { a.then((f) => f()); b.then((f) => f()); };
  }, [toast]);

  // ---- live tournament viewing ----
  useEffect(() => {
    if (!watching) return;
    api.tournamentStatus().then(setTourState).catch(() => undefined);
    const a = listen<LiveGame>("tournament-live", (e) => {
      // With games running at once, follow the one picked from its tile.
      if (watchRound.current && e.payload.round !== watchRound.current) return;
      setLive(e.payload);
      if (e.payload.banter.length) setRtFeed((old) => [...old, ...e.payload.banter]);
    });
    const b = listen<TournamentState>("tournament", (e) => setTourState(e.payload));
    return () => { a.then((f) => f()); b.then((f) => f()); };
  }, [watching, setRtFeed]);

  // ---- multi-board: parked games stream from the core; tournament games as tiles ----
  useEffect(() => {
    if (!multi) return;
    api.boardsList().then(setBoards).catch(fail);
    const a = listen<BoardsView>("boards", (e) => setBoards(e.payload));
    const b = listen<LiveGame>("tournament-live", (e) => setLiveTiles((old) => ({ ...old, [e.payload.round]: e.payload })));
    const c = listen<TournamentState>("tournament", (e) => {
      const on = new Set(e.payload.running ? e.payload.playing : []);
      setLiveTiles((old) => Object.fromEntries(Object.entries(old).filter(([k]) => on.has(k))));
    });
    return () => { a.then((f) => f()); b.then((f) => f()); c.then((f) => f()); };
  }, [multi, fail]);

  const openBoard = useCallback(async (id: number) => {
    try {
      setBoards(await api.boardOpen(id));
      const v = await api.state();
      setView(v); setAnalysis(null); setDecision(null);
      setPaused(v.outcome.type !== "ongoing");
      setMulti(false);
    } catch (e) { fail(e); }
  }, [fail]);

  // ---- learning modes (puzzles, opening trainer, endgames) and teacher notes ----
  const startPuzzle = useCallback(async (p: PuzzleData) => {
    setDrawer(null);
    setPaused(true);
    if (await act(api.puzzleLoad(p.id))) setLearn({ kind: "puzzle", puzzle: p, result: null, reveal: false });
  }, [act]);
  const nextPuzzle = useCallback(async () => {
    const all = await api.puzzlesList().catch(() => [] as PuzzleData[]);
    const cur = learn?.kind === "puzzle" ? learn.puzzle.id : -1;
    const next = all.find((p) => !p.solved && p.id !== cur) ?? all.find((p) => p.id !== cur);
    if (next) startPuzzle(next); else toast(t("learn.noMorePuzzles"));
  }, [learn, startPuzzle, toast]);
  const trainerReply = useCallback(() => {
    window.setTimeout(async () => {
      try {
        const r = await api.trainerReply();
        setView(r.view);
        if (r.outOfBook) setLearn((l) => (l?.kind === "trainer" ? { ...l, outOfBook: true } : l));
      } catch (e) { fail(e); }
    }, 450);
  }, [fail]);
  const startTrainer = useCallback(async (team: number, repertoire = false) => {
    setDrawer(null);
    setPaused(true);
    if (await act(api.trainerStart(team, repertoire ? "repertoire" : "book"))) {
      setLearn({ kind: "trainer", team, last: null, outOfBook: false, deviations: 0, inBook: 0 });
      if (team === 1) trainerReply();
    }
  }, [act, trainerReply]);
  const startEndgame = useCallback(async (eg: string, index: number) => {
    setDrawer(null);
    if (await act(api.endgameStart(eg, index))) {
      setLearn({ kind: "endgame", eg, hint: null });
      setPaused(false);
    }
  }, [act]);
  const trainAct: TrainActions = {
    puzzleById: async (id) => {
      const p = (await api.puzzlesList().catch(() => [] as PuzzleData[])).find((x) => x.id === id);
      if (p) startPuzzle(p);
    },
    drill: async (item) => {
      setDrawer(null);
      setPaused(true);
      if (await act(api.srsOpeningLoad(item))) setLearn({ kind: "drill", item, result: null });
    },
    endgame: (kind) => startEndgame(kind, Math.floor(Math.random() * 3)),
    trainer: (team, rep) => startTrainer(team, rep),
    guess: async (side, classic?: string) => {
      setDrawer(null);
      setPaused(true);
      try {
        const g = await api.guessStart(null, side, classic);
        setView(g.view); setLearn({ kind: "guess", g });
        if (classic) void api.challengeUsed("guessClassic").catch(() => undefined);
      } catch (e) { fail(e); }
    },
    calc: async () => {
      setDrawer(null);
      setPaused(true);
      try { const c = await api.calcStart(); setView(c.view); setLearn({ kind: "calc", c, result: null }); } catch (e) { fail(e); }
    },
    veil: async (v) => {
      try { setView(await api.setVeil(v)); setVeil(v); } catch (e) { fail(e); }
    },
  };
  // Startup time of this version (recorded once per run, after the first render).
  useEffect(() => { void api.perfReady().catch(() => undefined); }, []);
  const startExam = async () => {
    setDrawer(null); setPaused(true); setAnalysis(null); setReview(null);
    try { const e = await api.examStart(); setView(e.view); setLearn({ kind: "exam", e }); } catch (e) { fail(e); }
  };
  const openClassic = async (nick: string) => {
    try { setView(await api.classicsOpen(nick)); setAnalysis(null); setReview(null); setLearn(null); setPaused(true); setDrawer(null); } catch (e) { fail(e); }
  };
  const planDo = (kind: string) => {
    if (kind === "exam") return void startExam();
    if (kind === "guess") return trainAct.guess(0);
    if (kind === "calc") return trainAct.calc();
    if (kind === "classic") return void openClassic(["opera", "immortal", "evergreen", "schulten", "paulsen", "hastings"][Math.floor(Math.random() * 6)]);
    if (kind === "review") return openDrawer("database");
    openDrawer("learn");
  };
  useEffect(() => {
    const lanLive = !!view && view.outcome.type === "ongoing" && view.seats.some((s) => s.remote);
    if (!prefs.teacher || !view || view.cursor === 0 || learn?.kind === "puzzle" || lanLive) { setNotes(null); return; }
    const ply = view.cursor;
    const h = window.setTimeout(() => {
      setTeaching(true);
      api.explainPly(ply).then(setNotes, () => setNotes(null)).finally(() => setTeaching(false));
    }, 150);
    return () => window.clearTimeout(h);
  }, [prefs.teacher, view?.hash, view?.cursor, learn?.kind]); // eslint-disable-line react-hooks/exhaustive-deps

  // Clock rendering: remaining times are relative to when this view arrived.
  const receivedAt = useMemo(() => performance.now(), [view]); // eslint-disable-line react-hooks/exhaustive-deps
  const onClockExpire = useCallback(() => {
    api.state().then(setView).catch(fail);
  }, [fail]);

  const openDrawer = useCallback((k: DrawerKind | null, focus?: SettingsSection) => {
    const next = drawer === k && !focus ? null : k;
    setDrawer(next);
    setSettingsFocus(focus);
    if (next) {
      lastDrawer.current = next;
      tourSignal(`drawer:${next}`);
    }
  }, [drawer]);

  const startTour = useCallback(async () => {
    setDrawer(null);
    setPrefs({ sideOpen: true });
    const v = await api.state().catch(() => null);
    const ready = v && v.outcome.type === "ongoing" && v.seats[v.side]?.human && v.standard;
    if (!ready) await newGame("standard", [{ human: true, engine: null }, { human: false, engine: newSpec({ elo: 1500 }) }], false);
    setTour(true);
  }, [setPrefs, newGame]);

  // First run: the tour starts once the app has loaded.
  useEffect(() => {
    if (tourChecked.current || !view || !license) return;
    tourChecked.current = true;
    if (localStorage.getItem(TOUR_KEY) !== "done") startTour();
    else if (prefs.welcome) setWelcome(true);
  }, [view, license, startTour]); // eslint-disable-line react-hooks/exhaustive-deps

  // Screen readers: announce every new move.
  useEffect(() => {
    if (!view || view.cursor === 0 || view.cursor !== view.history.length) return;
    const m = view.history[view.cursor - 1];
    const line = t("board.moveSaid", { team: teamName(view.teams[m.team]?.name ?? ""), san: m.san });
    setMoveSaid(line);
    if (prefs.speakMoves) void say(line, prefs.lang);
  }, [view?.cursor, view?.hash]); // eslint-disable-line react-hooks/exhaustive-deps

  // Cinematic replay: from the first move, one move every ~1.8 s with the 3D camera.
  useEffect(() => {
    if (!cinema || !view) return;
    if (view.cursor >= view.history.length) {
      const id = window.setTimeout(() => setCinema(false), 2500);
      return () => window.clearTimeout(id);
    }
    const id = window.setTimeout(() => { act(api.goto(view.cursor + 1)); }, view.cursor === 0 ? 1200 : 1800);
    return () => window.clearTimeout(id);
  }, [cinema, view?.cursor]); // eslint-disable-line react-hooks/exhaustive-deps

  useEffect(() => applyZoom(prefs.zoom), [prefs.zoom]);
  // Personal challenges the app sees happen: an endgame table answer, a plan read out.
  useEffect(() => { if (decision?.engine === "ChessForge tablebase") void api.challengeUsed("tablebase").catch(() => undefined); }, [decision]);
  useEffect(() => { if (analysis?.plan.length) void api.challengeUsed("plans").catch(() => undefined); }, [analysis]);
  // End-of-game summary: only when a game being played ends (not when browsing an old one).
  useEffect(() => {
    if (!view) return;
    const was = lastOutcome.current;
    lastOutcome.current = { type: view.outcome.type, plies: view.history.length, board: view.boardId };
    if (!(was && was.type === "ongoing" && view.outcome.type !== "ongoing" && was.board === view.boardId && view.cursor === view.history.length && view.history.length - was.plies <= 1 && !learn && !watching)) return;
    // In epic mode the mate cinematic (2.6 s) plays before the summary covers the board.
    const cine = prefs.epic && prefs.theme.background !== "eink" && view.outcome.type === "win" && view.outcome.reason === "checkmate" && !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    // Not cleared on the next view: later updates of the same finished game must not cancel it.
    if (cine) window.setTimeout(() => setSummary(true), 2700);
    else setSummary(true);
  }, [view]); // eslint-disable-line react-hooks/exhaustive-deps
  // Soft generated music while the cinematic replay runs (opt-in).
  useEffect(() => (cinema && prefs.cinemaMusic ? startAmbient() : undefined), [cinema, prefs.cinemaMusic]);
  // Playing a fantasy board counts for its personal challenge.
  useEffect(() => {
    if (view?.boardId.startsWith("fantasy-") && view.cursor === 0) void api.challengeUsed("fantasy").catch(() => undefined);
  }, [view?.boardId]); // eslint-disable-line react-hooks/exhaustive-deps
  useShortcuts(prefs.keys, {
    palette: () => setPalette((x) => !x),
    focus: () => setPrefs({ focus: !prefs.focus }),
    flip: () => setPrefs({ rot: prefs.rot === 2 ? 0 : 2 }),
    back: () => { if (view && view.cursor > 0) void act(api.goto(view.cursor - 1)); },
    forward: () => { if (view && view.cursor < view.history.length) void act(api.goto(view.cursor + 1)); },
    settings: () => openDrawer("settings"),
    lab: () => setLab((x) => !x),
    challenges: () => openDrawer("challenges"),
    board3d: () => setPrefs({ board3d: !prefs.board3d }),
  });

  // Read the whole board aloud: Alt+B (local voices only).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.altKey && (e.key === "b" || e.key === "B")) || !view) return;
      e.preventDefault();
      void say(boardText(view, pieces), prefs.lang).then((ok) => ok || toast(t("speak.noVoice"), "error"));
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [view, pieces, prefs.lang, toast]);

  if (!view || !catalog) {
    return (
      <div className="boot">
        {toasts.length ? t("boot.error", { msg: toasts[toasts.length - 1].text }) : t("boot.loading")}
      </div>
    );
  }

  const seat = view.seats[view.side];
  const humanTurn = !!seat?.human;
  const godAllowed = !humanTurn && !seat?.remote && paused && !view.godLock;
  const trainerWaiting = learn?.kind === "trainer" && view.side !== learn.team;
  const puzzleDone = learn?.kind === "puzzle" && !!learn.result?.correct;
  const correcting = view.teaching != null && view.side === view.teaching;
  const interactive = view.outcome.type === "ongoing" && (humanTurn || godAllowed || correcting) && !trainerWaiting && !puzzleDone
    && learn?.kind !== "calc" && !(learn?.kind === "guess" && learn.g.done) && !(learn?.kind === "drill" && !!learn.result);
  // No engine help while playing a person over the LAN, or in fog of war.
  const fogLive = view.outcome.type === "ongoing" && !!view.fog;
  const lanLive = view.outcome.type === "ongoing" && view.seats.some((s) => s.remote) || fogLive;

  const fresh = analysis && analysis.hash === view.hash ? analysis : null;
  const marks: Marks = { arrows: [], blocks: [], dots: [] };
  const mix = (v: string, pct: number) => `color-mix(in srgb, var(${v}) ${pct}%, transparent)`;
  if (prefs.trail) {
    const n = view.teams.length;
    for (let i = Math.max(0, view.cursor - n); i < view.cursor - 1; i++) {
      if (!view.history[i].uci) continue; // hidden by the fog
      const [a, b] = uciCells(view.history[i].uci, view.width);
      marks.arrows.push({ from: a, to: b, color: "var(--mark-trail)", width: 8, opacity: 0.45 });
    }
  }
  // Veiled boards (ghost / blindfold) hide engine marks too: arrows would give the pieces away.
  if (fresh && fresh.ranked.length && veil === "off" && !view.fog) {
    const best = fresh.ranked[0];
    const worst = fresh.ranked[fresh.ranked.length - 1];
    // Colour-blind mode: Okabe-Ito colours plus shape (head) and pattern (dash) and a halo.
    const cb = prefs.colorblind;
    const col = (k: "best" | "worst" | "pv") => (cb ? `var(--cb-${k})` : `var(--mark-${k})`);
    if (prefs.showPv) {
      fresh.pv.slice(1, 5).forEach((m, i) => {
        marks.dots.push({ cell: m.to, label: String(i + 2), color: col("pv") });
        if (prefs.arrows) marks.arrows.push({ from: m.from, to: m.to, color: col("pv"), width: 7, opacity: 0.5, ...(cb ? { dash: "2 14", head: "dot" as const, halo: true } : {}) });
      });
    }
    if (prefs.showWorst && fresh.ranked.length > 1) {
      if (prefs.arrows) marks.arrows.push({ from: worst.from, to: worst.to, color: col("worst"), width: 12, ...(cb ? { dash: "16 12", head: "square" as const, halo: true } : {}) });
      if (prefs.blocks) marks.blocks.push({ cell: worst.from, color: cb ? mix("--cb-worst", 35) : mix("--mark-worst", 35), dashed: cb }, { cell: worst.to, color: cb ? mix("--cb-worst", 50) : mix("--mark-worst", 50), dashed: cb });
    }
    if (prefs.showBest) {
      if (prefs.arrows) marks.arrows.push({ from: best.from, to: best.to, color: col("best"), width: 15, ...(cb ? { head: "arrow" as const, halo: true } : {}) });
      if (prefs.blocks) marks.blocks.push({ cell: best.from, color: cb ? mix("--cb-best", 35) : mix("--mark-best", 35) }, { cell: best.to, color: cb ? mix("--cb-best", 55) : mix("--mark-best", 55) });
    }
  }

  const activeReview = reviewMatches(review, view) ? review : null;
  const classes = activeReview ? new Map<number, MoveClass>(activeReview.moves.map((m) => [m.ply, m.class])) : undefined;
  if (activeReview && view.last && view.cursor > 0) {
    const c = activeReview.moves[view.cursor - 1]?.class;
    if (c) marks.dots.push({ cell: view.last.to, label: CLS[c].sym, color: CLS[c].color });
  }

  if (learn?.kind === "puzzle" && learn.reveal) {
    const [a, b] = uciCells(learn.puzzle.solution, view.width);
    marks.arrows.push({ from: a, to: b, color: "var(--mark-best)", width: 15 });
  }
  if (learn?.kind === "endgame" && learn.hint) {
    for (const c of learn.hint.boxCells) marks.blocks.push({ cell: c, color: "var(--hl-box)" });
    for (const c of learn.hint.keyCells) marks.blocks.push({ cell: c, color: "var(--hl-key)" });
  }
  // Your drawings for this move (right-click on the board).
  const here = view.notes?.[view.cursor];
  if (here) {
    for (const [a, b, c] of here.arrows) marks.arrows.push({ from: parseSq(a, view.width), to: parseSq(b, view.width), color: ANN_COLORS[c] ?? ANN_COLORS.G, width: 11, opacity: 0.8 });
    marks.rings = here.circles.map(([a, c]) => ({ cell: parseSq(a, view.width), color: ANN_COLORS[c] ?? ANN_COLORS.G }));
  }
  if (rtFocus) {
    const [a, b] = uciCells(rtFocus, view.width);
    marks.arrows.push({ from: a, to: b, color: "var(--accent)", width: 13, opacity: 0.85 });
  }
  if (premove) {
    const [a, b] = uciCells(premove, view.width);
    marks.blocks.push({ cell: a, color: "var(--hl-premove)" }, { cell: b, color: "var(--hl-premove)" });
  }
  const premoving = humanTeam >= 0 && !!premoveHints && !paused;

  // While watching a tournament the stage shows its current game (read-only).
  const stageView = watching && live ? live.view : view;

  const two = view.teams.length === 2;
  const humanSeats = view.seats.filter((x) => x.human && !x.remote).length;
  const fill = fresh && two ? evalFill(fresh.team0Score) : 0.5;
  const swh = prefs.rot % 2 === 0 ? [view.width, view.height] : [view.height, view.width];
  const ratio = (swh[0] * 100 + 20) / (swh[1] * 100 + 20);
  // Split screen: two boards share the width (off in LAN games, fog, blindfold, lessons).
  const splitOn = prefs.split && !learn && !lanLive && !view.fog && veil === "off";
  const availW = (area.w - (two ? EVAL_W + GAP : 0) - (splitOn ? GAP : 0)) / (splitOn ? 2 : 1);
  const availH = area.h - (two ? 2 * (STRIP + GAP) : STRIP + GAP);
  const bw = Math.max(160, Math.min(availW, availH * ratio));
  const bh = bw / ratio;
  const topTeam = prefs.rot === 2 ? 0 : 1;
  const status = statusText(view, thinking, paused, godAllowed);
  const dark = isDark(themes, prefs.theme);

  const player = (ti: number, top = false) => {
    const s = view.seats[ti];
    const e = s?.engine;
    const st = e ? catalog.styles.find((x) => x.id === e.style) : undefined;
    const persona = e?.persona ? catalog.personalities.find((p) => p.id === e.persona) : undefined;
    const label = s?.remote ? t("lan.seat", { name: s.remote }) : s?.human ? t("seat.human")
      : persona ? `${personaName(persona)} · ${st ? styleLabel(st.id, st.label) : e!.style}${e!.elo ? ` · ${e!.elo}` : ""}`
      : e ? `${engineName(e)} · ${st ? styleLabel(st.id, st.label) : e.style}${e.elo ? ` · ${e.elo}` : ""}` : "";
    return (
      <div key={ti} className={`player${top ? " top" : ""}${view.side === ti && view.outcome.type === "ongoing" ? " on" : ""}${view.alive[ti] ? "" : " out"}`} style={two ? { width: bw } : undefined}>
        <span className="swatch" style={{ background: view.teams[ti].color }} />
        {persona && <Avatar p={persona} size={22} />}
        <b>{teamName(view.teams[ti].name)}</b>
        <span className="seat-label grow">{label}{s?.partner && <span className="hint small"> · {t("team2.with", { who: s.partner.human ? t("seat.human") : s.partner.engine ? engineName(s.partner.engine) : "" })}</span>}</span>
        {view.card && view.side === ti && view.outcome.type === "ongoing" && <span className={`card-chip card-${view.card}`} title={t(`card.${view.card}.hint`)}>{t(`card.${view.card}`)}</span>}
        {view.checks && <span className="checks-count" title={t("variant.checksTitle")}>✚ {view.checks[0][ti]}/{view.checks[1]}</span>}
        {view.hands.length > 0 && (
          <span className="pocket" role="group" aria-label={t("variant.hand", { team: teamName(view.teams[ti].name) })}>
            {view.hands[ti].length === 0 && <span className="hint">{t("variant.handEmpty")}</span>}
            {view.hands[ti].map((h) => {
              const pv = pieces.get(h.piece);
              const mine = interactive && view.side === ti;
              const markup = art(pv);
              const col = view.teams[ti].color;
              return (
                <button key={h.piece} className="pocket-piece" aria-pressed={dropKind === h.piece} disabled={!mine}
                  aria-label={t("variant.dropAria", { piece: pv ? pieceName(pv.id, pv.name) : h.piece, n: h.count })}
                  onClick={() => setDropKind(dropKind === h.piece ? null : h.piece)}
                  style={{ color: col, ["--pc-outline" as string]: outlineFor(col) } as CSSProperties}>
                  {markup ? <svg viewBox="0 0 100 100" dangerouslySetInnerHTML={{ __html: svgInner(markup) }} /> : pv?.symbol}
                  {h.count > 1 && <b>{h.count}</b>}
                </button>
              );
            })}
          </span>
        )}
        {thinking && view.side === ti && <span className="pulse" aria-label={t("status.thinkingShort")} />}
        {e?.persona && (() => {
          const said = [...rtFeed].reverse().find((l) => l.persona === e.persona);
          return said ? <span className="say" role="status" title={said.text}>{said.text}</span> : null;
        })()}
        {view.clock && <ClockFace clock={view.clock} team={ti} receivedAt={receivedAt} onExpire={onClockExpire} />}
      </div>
    );
  };

  const rail: { k: DrawerKind | "analysis" | "lab"; label: string; icon: typeof Swords }[] = [
    { k: "play", label: t("rail.play"), icon: Swords },
    { k: "engines", label: t("rail.engines"), icon: Cpu },
    { k: "tournaments", label: t("rail.tournaments"), icon: Trophy },
    { k: "learn", label: t("rail.learn"), icon: GraduationCap },
    { k: "analysis", label: t("rail.analysis"), icon: Activity },
    { k: "lab", label: t("rail.lab"), icon: BrainCircuit },
    { k: "challenges", label: t("rail.challenges"), icon: Medal },
    { k: "mods", label: t("rail.mods"), icon: Puzzle },
    { k: "themes", label: t("rail.themes"), icon: Palette },
    { k: "database", label: t("rail.database"), icon: Database },
    { k: "lan", label: t("rail.lan"), icon: Network },
    { k: "settings", label: t("rail.settings"), icon: Settings },
  ];

  const shown = drawer ?? lastDrawer.current;
  const drawerMeta: Record<DrawerKind, { title: string; eyebrow: string; wide?: boolean }> = {
    play: { title: t("drawer.play.title"), eyebrow: t("drawer.play.eyebrow") },
    engines: { title: t("drawer.engines.title"), eyebrow: t("drawer.engines.eyebrow") },
    tournaments: { title: t("drawer.tournaments.title"), eyebrow: t("drawer.tournaments.eyebrow"), wide: true },
    learn: { title: t("drawer.learn.title"), eyebrow: t("drawer.learn.eyebrow") },
    challenges: { title: t("drawer.challenges.title"), eyebrow: t("drawer.challenges.eyebrow") },
    mods: { title: t("drawer.mods.title"), eyebrow: t("drawer.mods.eyebrow"), wide: true },
    themes: { title: t("drawer.themes.title"), eyebrow: t("drawer.themes.eyebrow") },
    database: { title: t("drawer.database.title"), eyebrow: t("drawer.database.eyebrow"), wide: true },
    lan: { title: t("drawer.lan.title"), eyebrow: t("drawer.lan.eyebrow") },
    settings: { title: t("drawer.settings.title"), eyebrow: t("drawer.settings.eyebrow") },
  };

  return (
    <div className={`app${prefs.railOpen ? " rail-open" : ""}${prefs.viewMode !== "normal" ? ` mode-${prefs.viewMode}` : ""}${prefs.viewMode === "stream" && prefs.streamGreen ? " chroma" : ""}${prefs.tableMode && humanSeats >= 2 ? " table-mode" : ""}${prefs.focus ? " focus-mode" : ""}${prefs.animatedPieces ? " pieces-alive" : ""}${prefs.theme.background === "eink" ? " eink" : ""}`}
      style={{ "--rail-w": prefs.viewMode !== "normal" ? "0px" : prefs.railOpen ? "var(--rail-expanded)" : "var(--rail-collapsed)" } as CSSProperties}>
      {prefs.viewMode !== "normal" && (
        <button className="btn small mode-exit" onClick={() => setPrefs({ viewMode: "normal" })}>{t("view.exit")}</button>
      )}
      <header className="topbar">
        <div className="brand">
          <svg className="brand-mark" viewBox="0 0 32 32" aria-hidden>
            <rect width="32" height="32" rx="8" fill="var(--text)" />
            <rect x="7" y="7" width="9" height="9" rx="1.5" fill="var(--text-inverse)" />
            <rect x="16" y="16" width="9" height="9" rx="1.5" fill="var(--text-inverse)" />
            <rect x="16" y="7" width="9" height="9" rx="1.5" fill="var(--text-inverse)" opacity=".35" />
          </svg>
          <span>ChessForge</span>
        </div>
        <div className="top-context">
          <span className="board-name">{boardName(view.boardId, view.boardName)}</span>
          <span className="status-pill" aria-live="polite" title={status}>
            <span className="swatch" style={{ background: view.teams[view.side]?.color }} />
            {thinking && <span className="pulse" />}
            {status}
          </span>
        </div>
        <div className="top-actions">
          <button className="btn icon ghost" data-tour="multi" data-tip={multi ? t("multi.back") : t("multi.title")} aria-label={multi ? t("multi.back") : t("multi.title")} aria-pressed={multi}
            onClick={() => setMulti(!multi)}>
            {multi ? <Minimize2 size={18} /> : <Grid2x2 size={18} />}
          </button>
          <button className="btn icon ghost" data-tip={dark ? t("top.light") : t("top.dark")} aria-label={dark ? t("top.toLight") : t("top.toDark")}
            onClick={() => setPrefs({ theme: { ...prefs.theme, background: dark ? "mono" : "mono-dark" } })}>
            {dark ? <Sun size={18} /> : <Moon size={18} />}
          </button>
          <button className="btn icon ghost" data-tour="open-settings" data-tip={t("rail.settings")} aria-label={t("rail.settings")} onClick={() => openDrawer("settings")}><Settings size={18} /></button>
          <button className="btn icon ghost" data-tip={license?.admin ? t("top.adminUnlocked") : t("top.admin")} aria-label={t("top.admin")} onClick={() => openDrawer("settings", "about")}>
            <ShieldCheck size={18} color={license?.admin ? "var(--success)" : undefined} />
          </button>
        </div>
      </header>

      <div className="rail-slot">
        <nav className="rail" aria-label={t("rail.main")}>
          {rail.map(({ k, label, icon: Icon }) => {
            const current = k === "analysis" ? prefs.sideOpen : k === "lab" ? lab : drawer === k;
            return (
              <button key={k} className="rail-item" data-tour={`rail-${k}`} aria-current={current} aria-label={label}
                onClick={() => (k === "analysis" ? setPrefs({ sideOpen: !prefs.sideOpen }) : k === "lab" ? setLab(!lab) : openDrawer(k))}>
                <Icon size={20} strokeWidth={1.8} /><span className="rail-label">{label}</span>
              </button>
            );
          })}
          <span className="rail-spacer" />
          <button className="rail-item" aria-label={prefs.railOpen ? t("rail.collapseAria") : t("rail.pinAria")} onClick={() => setPrefs({ railOpen: !prefs.railOpen })}>
            {prefs.railOpen ? <PanelLeftClose size={20} strokeWidth={1.8} /> : <PanelLeftOpen size={20} strokeWidth={1.8} />}
            <span className="rail-label">{prefs.railOpen ? t("rail.collapse") : t("rail.keepOpen")}</span>
          </button>
        </nav>
      </div>

      <main className={lab ? "main lab-host" : "main"}>
        {lab ? (
          <Suspense fallback={<p className="dim">{t("common.loading")}</p>}><EngineLab view={view} art={(id) => art(pieces.get(id))} onClose={() => setLab(false)} onError={fail} /></Suspense>
        ) : editing ? (
          <PositionEditor catalog={catalog} view={view} pieces={pieces} art={art} rot={prefs.rot} timeControl={prefs.timeControl} initialFen={editFen}
            onClose={() => { setEditing(false); setEditFen(undefined); }}
            onStarted={(v) => { setView(v); setAnalysis(null); setDecision(null); setPaused(true); setEditing(false); setEditFen(undefined); }} />
        ) : (<>
        <section className="stage" aria-label={t("play.board")}>
          {update?.newer && (
            <div className="banner">
              <span className="grow">{updating === null ? t("update.available", { latest: update.latest, current: update.current })
                : t("update.installing", { pct: updating < 0 ? "…" : `${Math.round(updating * 100)}%` })}</span>
              <button className="btn small primary" disabled={updating !== null} onClick={async () => {
                setUpdating(-1);
                try { await update.install((p) => setUpdating(p ?? -1)); } catch (e) { setUpdating(null); fail(e); }
              }}>{t("update.install")}</button>
              {update.notes && <details className="update-notes"><summary>{t("update.notes")}</summary><p className="small">{update.notes}</p></details>}
              <button className="btn small ghost" onClick={() => setUpdate(null)}>{t("common.dismiss")}</button>
            </div>
          )}
          {whatsNew && (
            <div className="banner whats-new" role="status">
              <div className="grow">
                <b>{t("whatsNew.title")}</b>
                {whatsNew.map((r) => (
                  <div key={r.version}>
                    <span className="hint small">{t("whatsNew.version", { v: r.version })}</span>
                    <ul className="small">{r.notes[prefs.lang].map((n, i) => <li key={i}>{n}</li>)}</ul>
                  </div>
                ))}
              </div>
              <button className="btn small ghost" onClick={() => setWhatsNew(null)}>{t("common.dismiss")}</button>
            </div>
          )}
          {premove && <div className="notice" role="status">{t("premove.hint")}</div>}
          {view.duckDue && view.outcome.type === "ongoing" && <div className="notice" role="status">{t("board.duckDue")}</div>}
          {view.notice && <div className="notice">{view.notice.startsWith(catalog.variantNotice) ? `${t("notice.variant")}${view.notice !== catalog.variantNotice ? ` ${t("notice.shallow")}` : ""}` : view.variant.includes("duck") ? t("notice.humansOnly") : view.notice}</div>}
          <div className="board-area" ref={areaRef}>
            {bug && (bug.role !== "off" || bug.boards.length > 0 || bug.reason) ? (
              <BughouseScreen bug={bug} pieces={pieces} art={art} coords={prefs.coords} showLegal={prefs.showLegal} width={area.w}
                onBug={setBug} onError={fail} />
            ) : multi ? (
              <MultiBoard boards={boards} openView={view} live={Object.values(liveTiles)} pieces={pieces} art={art}
                size={Math.max(150, Math.min(240, (area.w - 48) / 3))}
                onOpen={openBoard}
                onAdd={async () => {
                  try {
                    setBoards(await api.boardAdd());
                    setView(await api.state()); setAnalysis(null); setDecision(null); setPaused(true);
                    setMulti(false); openDrawer("play");
                  } catch (e) { fail(e); }
                }}
                onClose={async (id) => { try { setBoards(await api.boardClose(id)); } catch (e) { fail(e); } }}
                onWatch={(round) => { watchRound.current = round; setLive(liveTiles[round] ?? null); setWatching(true); setMulti(false); }} />
            ) : stageView !== view ? (
              <div className="board-col">
                <div className="player on" style={{ width: bw }}><b>{live?.black}</b><span className="seat-label grow">{live?.round}</span></div>
                <div className="board-wrap" style={{ width: bw, height: bh }}>
                  <Board view={stageView} pieces={pieces} art={art} rot={prefs.rot} interactive={false} coords={prefs.coords} marks={{ arrows: [], blocks: [], dots: [] }} showLegal={false} onMove={async () => false} />
                </div>
                <div className="player" style={{ width: bw }}><b>{live?.white}</b></div>
              </div>
            ) : (
            <div className="board-col">
              {two ? player(topTeam, true) : <div className="players-strip">{view.teams.map((_, ti) => player(ti))}</div>}
              <div className="board-row" data-tour="evalboard">
                {two && (
                  <div className="evalbar" style={{ height: bh }} title={fresh ? scoreText(fresh.team0Score, fresh.mate) : t("eval.none")} role="meter"
                    aria-label={t("eval.label")} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.round(fill * 100)} aria-valuetext={fresh ? scoreText(fresh.team0Score, fresh.mate) : t("eval.noneShort")}>
                    <div className="evalbar-fill" style={{ flexGrow: fill, background: view.teams[0].color }} />
                    <div className="evalbar-top" style={{ flexGrow: 1 - fill, background: view.teams[1].color }} />
                  </div>
                )}
                <div className="board-wrap" data-tour="board" style={{ width: bw, height: bh }}>
                  {(prefs.board3d || cinema) && !learn ? (
                    <Suspense fallback={<div className="board3d" />}>
                      <Board3D view={view} pieces={pieces} interactive={interactive && !cinema} rot={prefs.rot} cinema={cinema} env={prefs.env3d} camStyle={prefs.cinemaCam} photo={photo}
                        onMove={async (uci) => {
                          const ok = await act(api.play(uci, !humanTurn));
                          if (ok && humanTurn) setPaused(false);
                          return ok;
                        }} />
                      {!cinema && <button className="btn small photo-btn" title={t("photo.hint")} aria-label={t("photo.save")}
                        onClick={() => { const shot = photo.current?.(2); if (shot) void savePhoto(shot, toast).catch(fail); }}><Camera size={14} /></button>}
                    </Suspense>
                  ) : (
                  <Board view={view} pieces={pieces} art={art} rot={prefs.rot} interactive={interactive || premoving} coords={prefs.coords} marks={marks} showLegal={prefs.showLegal} epic={prefs.epic && prefs.theme.background !== "eink"}
                    legal={!interactive && premoving ? premoveHints ?? [] : undefined}
                    dropKind={interactive ? dropKind : null} onDropDone={() => setDropKind(null)}
                    onAnnotate={view.fog ? undefined : async (from, to, color) => {
                      const ply = view.cursor;
                      const note = view.notes?.[ply] ?? emptyNote();
                      const sq = (c: number) => `${"abcdefghijklmnop"[c % view.width]}${Math.floor(c / view.width) + 1}`;
                      const next = { ...note, arrows: [...note.arrows], circles: [...note.circles] };
                      if (from === to) {
                        const i = next.circles.findIndex(([a, c]) => a === sq(from) && c === color);
                        if (i >= 0) next.circles.splice(i, 1); else next.circles.push([sq(from), color]);
                      } else {
                        const i = next.arrows.findIndex(([a, b, c]) => a === sq(from) && b === sq(to) && c === color);
                        if (i >= 0) next.arrows.splice(i, 1); else next.arrows.push([sq(from), sq(to), color]);
                      }
                      try { setView(await api.annotate(ply, next)); } catch (e) { fail(e); }
                    }}
                    onMove={async (uci) => {
                      if (view.teaching != null) {
                        const ok = await act(api.teachMove(uci));
                        if (ok) { toast(t("lesson.saved")); setDecision(null); setDecisionWhy([]); setPaused(false); }
                        return ok;
                      }
                      if (learn?.kind === "puzzle") {
                        try {
                          const r = await api.puzzleAttempt(learn.puzzle.id, uci);
                          setView(r.view);
                          setLearn({ ...learn, result: r.attempt });
                          return r.attempt.correct;
                        } catch (e) { fail(e); return false; }
                      }
                      if (learn?.kind === "drill") {
                        try {
                          const r = await api.srsOpeningAttempt(uci);
                          setView(r.view);
                          setLearn({ ...learn, result: r });
                          return r.correct;
                        } catch (e) { fail(e); return false; }
                      }
                      if (learn?.kind === "exam") {
                        try {
                          const e = await api.examMove(uci);
                          setView(e.view);
                          setLearn({ kind: "exam", e });
                          return true;
                        } catch (e) { fail(e); return false; }
                      }
                      if (learn?.kind === "guess") {
                        try {
                          const g = await api.guessMove(uci);
                          setView(g.view);
                          setLearn({ kind: "guess", g });
                          return true;
                        } catch (e) { fail(e); return false; }
                      }
                      if (learn?.kind === "trainer") {
                        try {
                          const r = await api.trainerMove(uci);
                          setView(r.view);
                          const counted = r.known.length > 0;
                          setLearn({ ...learn, last: r, inBook: learn.inBook + (counted && r.inBook ? 1 : 0), deviations: learn.deviations + (counted && !r.inBook ? 1 : 0) });
                          trainerReply();
                          return true;
                        } catch (e) { fail(e); return false; }
                      }
                      if (!interactive && premoving) {
                        // Queue (or replace) the pre-move; the piece stays put until the human's turn.
                        setPremove(premove === uci ? null : uci);
                        return false;
                      }
                      const ok = await act(api.play(uci, !humanTurn));
                      // A human move hands the turn to the next seat: let engine seats answer.
                      if (ok && humanTurn) setPaused(false);
                      if (ok) tourSignal("move");
                      return ok;
                    }} />
                  )}
                </div>
                {splitOn && (
                  <ExploreBoard view={view} pieces={pieces} art={art} rot={prefs.rot} coords={prefs.coords} width={bw} height={bh}
                    engine={prefs.analysisEngine} ms={prefs.analysisMs} power={prefs.analysisPower} style={prefs.analysisStyle} onError={fail} />
                )}
              </div>
              {two && player(1 - topTeam)}
            </div>
            )}
          </div>
        </section>

        <aside className={`side${prefs.sideOpen && prefs.viewMode === "normal" ? "" : " closed"}`} aria-label={t("game.panel")} inert={!prefs.sideOpen || prefs.viewMode !== "normal"}>
          {watching && <LiveCard live={live} st={tourState} admin={!!license?.admin} round={watchRound.current ?? live?.round ?? null} onUnlock={() => openDrawer("settings", "about")} onError={fail}
            onExit={() => { setWatching(false); setLive(null); watchRound.current = null; }} />}
          {learn && isTrain(learn) && (
            <TrainCard mode={learn} onClose={() => setLearn(null)}
              onAgain={async () => {
                if (learn.kind === "exam") void startExam();
                else if (learn.kind === "guess") trainAct.guess(learn.g.side);
                else if (learn.kind === "calc") trainAct.calc();
                else if (learn.kind === "drill") {
                  const next = (await api.srsDueList().catch(() => [])).find((c) => c.kind === "opening" && c.item !== learn.item);
                  if (next) trainAct.drill(next.item); else setLearn(null);
                }
              }}
              onAnswer={async (text) => {
                if (learn.kind !== "calc") return;
                try { const r = await api.calcAnswer(text); setView(r.view); setLearn({ ...learn, result: r }); } catch (e) { fail(e); }
              }} />
          )}
          {learn && !isTrain(learn) && (
            <LearnCard mode={learn} hinting={hinting} onClose={() => setLearn(null)} onNextPuzzle={nextPuzzle}
              onRetry={() => learn.kind === "puzzle" && setLearn({ ...learn, result: null })}
              onShowSolution={() => learn.kind === "puzzle" && setLearn({ ...learn, reveal: true })}
              onRestart={() => (learn.kind === "trainer" ? startTrainer(learn.team) : learn.kind === "endgame" ? startEndgame(learn.eg, Math.floor(Math.random() * 3)) : nextPuzzle())}
              onHint={async () => {
                if (learn.kind !== "endgame") return;
                setHinting(true);
                try { const h = await api.endgameHint(learn.eg); setLearn({ ...learn, hint: h }); } catch (e) { fail(e); } finally { setHinting(false); }
              }} />
          )}
          {prefs.teacher && <TeacherCard notes={notes} pieces={pieces} busy={teaching} />}
          {view.outcome.type !== "ongoing" && (
            <EndCard status={status} randomColors={prefs.randomColors} setRandomColors={(v) => setPrefs({ randomColors: v })}
              onReview={runReview} onRematch={rematch} reviewing={!!reviewProgress} canReview={two && view.history.length > 0 && !view.variant.includes("duck")} />
          )}
          {showReview && (activeReview || reviewProgress) && (
            <ReviewCard review={activeReview} view={view} progress={reviewProgress} onGoto={(p) => act(api.goto(p))} onClose={() => setShowReview(false)}
              pieceLabel={(id) => pieceName(id, pieces.get(id)?.name ?? id).toLowerCase()} />
          )}
          <PanelSlot id="game" prefs={prefs} setPrefs={setPrefs}><GameCard view={view} paused={paused} thinking={thinking} prefs={prefs} setPrefs={setPrefs}
            onPause={async () => { setPaused(true); await act(api.stop()); }}
            onResume={() => { setPaused(false); if (view.clock) act(api.setClockRunning(true)); }}
            onHint={() => runAnalysis(view)}
            onResign={() => act(api.resign(view.side))}
            onNew={() => openDrawer("play")}
            onEdit={() => { setDrawer(null); setEditing(true); }}
            onCopyPgn={async () => {
              const pgn = await api.exportPgn();
              await navigator.clipboard.writeText(pgn).then(() => toast(t("toast.pgnCopied")), () => toast(t("toast.noClipboard"), "error"));
            }} /></PanelSlot>
          {!watching && view.seats.some((x) => !x.human && !x.remote) && (
            <GodCard view={view} admin={!!license?.admin} paused={paused}
              onPause={async () => { setPaused(true); await act(api.stop()); }}
              onResume={() => { setPaused(false); if (view.clock) act(api.setClockRunning(true)); }}
              onForce={async (uci) => { setPaused(true); await act(api.stop()); await act(api.play(uci, true)); }}
              onLock={(l) => act(api.setGodLock(l))}
              onUnlock={() => openDrawer("settings", "about")} />
          )}
          {fresh && two && <div className="sr-only" aria-live="polite">{t("eval.announce", { v: scoreText(fresh.team0Score, fresh.mate) })}</div>}
          <div className="sr-only" aria-live="polite">{moveSaid}</div>
          {!learn && !lanSt?.spectator && (view.seats.some((s) => s.remote) || view.seats.filter((s) => s.human).length >= 2) && <ChatCard view={view} onError={fail} />}
          {lanSt?.state === "connected" && view.seats.some((s) => s.remote) && <LanBar st={lanSt} view={view} onView={setView} onError={fail} />}
          {lanLive && <div className="notice" role="status">{fogLive ? t("fog.noHelp") : t("lan.noHelp")}</div>}
          {!lanLive && catalog.personalities.length > 1 && (
            <PanelSlot id="roundtable" prefs={prefs} setPrefs={setPrefs}><RoundtableCard catalog={catalog} view={view} feed={rtFeed} setFeed={setRtFeed} focus={rtFocus} setFocus={setRtFocus} onError={fail} /></PanelSlot>
          )}
          {!view.fog && <PanelSlot id="annot" prefs={prefs} setPrefs={setPrefs}><AnnotCard view={view} onView={setView} onError={fail} /></PanelSlot>}
          <PanelSlot id="analysis" prefs={prefs} setPrefs={setPrefs}><AnalysisCard catalog={catalog} view={view} analysis={fresh} analyzing={analyzing} prefs={prefs} setPrefs={setPrefs} chat={chatLog} decision={decision} decisionWhy={decisionWhy} onAnalyze={() => runAnalysis(view)}
            onTeach={lanLive || learn ? undefined : async () => { setPaused(true); await act(api.stop()); if (await act(api.teachStart())) toast(t("lesson.how")); }}
            onTeachCancel={async () => { if (await act(api.teachCancel())) setPaused(false); }} /></PanelSlot>
          {!lanLive && <PanelSlot id="opening" prefs={prefs} setPrefs={setPrefs}><OpeningCard view={view} canPlay={interactive} onPlay={(uci) => act(api.play(uci, !humanTurn)).then((ok) => { if (ok && humanTurn) setPaused(false); })} /></PanelSlot>}
          <PanelSlot id="moves" prefs={prefs} setPrefs={setPrefs}><MovesCard view={view} classes={classes} exporting={exporting}
            preview={(ply) => { resetFrames(`${view.boardId}:${view.history.length}:${view.history.at(-1)?.uci ?? ""}`); return plyPicture(ply, pieces, art); }}
            cinema={cinema} onCinema={learn || lanLive ? undefined : async () => {
              if (cinema) return setCinema(false);
              setPaused(true);
              await act(api.stop());
              if (await act(api.goto(0))) setCinema(true);
            }}
            onExport={async (kind) => {
            const vt = kind === "video" ? await videoType() : null;
            if (kind === "video" && !vt) return fail(t("export.noVideo"));
            const ext = vt ? vt.ext : kind;
            const path = await saveDialog({ title: t("export.title"), defaultPath: `chessforge-game.${ext}`, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
            if (!path) return;
            try {
              setExporting(t("export.working"));
              const frames = await api.gameFrames();
              const bytes = kind === "png"
                ? await exportPng(frames, view.cursor, art, pieces)
                : kind === "video"
                  ? await exportVideo(frames, art, pieces, 900, (d, n) => setExporting(t("export.recording", { done: d, total: n })), (k) => {
                    // Subtitles: who played what, move by move (hex boards included).
                    const san = frames.sans[k], h = view.history[k - 1];
                    return san && h ? t("export.caption", { n: Math.ceil(k / Math.max(1, frames.teams.length)), team: frames.teams[h.team]?.name ?? "", san }) : t("export.captionStart");
                  })
                  : await exportGif(frames, art, pieces, (d, n) => setExporting(t("export.progress", { done: d, total: n })));
              await api.saveBytes(path, bytes);
              toast(t("export.saved", { path }));
            } catch (e) { fail(e); } finally { setExporting(null); }
          }} onGoto={(p) => act(api.goto(p))} onType={(uci) => act(api.play(uci, !humanTurn)).then((ok) => {
            if (ok && humanTurn) setPaused(false);
            if (ok) tourSignal("move");
          })} /></PanelSlot>
          <AdSlot mode={prefs.ads} url={prefs.adsUrl} onAction={(a) => (a === "ads" ? openDrawer("settings", "ads") : openDrawer(a))} />
        </aside>
        </>)}
      </main>

      <Drawer open={drawer !== null} title={drawerMeta[shown].title} eyebrow={drawerMeta[shown].eyebrow} wide={drawerMeta[shown].wide} onClose={() => setDrawer(null)}>
        {shown === "play" && <>
          <PlayPanel catalog={catalog} view={view} onApply={(seats) => act(api.setSeats(seats))} onNew={(board, seats) => newGame(board, seats).then(() => setDrawer(null))}
            timeControl={prefs.timeControl} setTimeControl={(tc) => setPrefs({ timeControl: tc })} />
          <hr className="divider" />
          <RivalsPanel catalog={catalog} refreshKey={`${view.outcome.type}:${view.history.length}:${view.gen}`} onError={fail}
            onPlay={(seats) => {
              setCampaign(null); setLearn(null);
              newGame("standard", seats).then(async () => {
                setDrawer(null); setPaused(false);
                // A rival greets you with what it remembers of your games.
                const hello = await api.rivalHello().catch(() => []);
                if (hello.length) setRtFeed((old) => [...old, ...hello]);
              });
            }}
            onCampaign={async (id) => {
              setLearn(null); setAnalysis(null); setReview(null); setShowReview(false);
              if (await act(api.campaignStart(id))) { setCampaign(id); setDrawer(null); setPaused(false); }
            }} />
        </>}
        {shown === "engines" && <>
          <EnginesPanel catalog={catalog} onChange={(engines) => setCatalog({ ...catalog, engines })} onError={fail} />
          <hr className="divider" />
          <CompareCard catalog={catalog} onError={fail} />
          <hr className="divider" />
          <BalanceCard catalog={catalog} onError={fail} />
        </>}
        {shown === "challenges" && <ChallengesPanel onError={fail} />}
        {shown === "tournaments" && <TournamentPanel catalog={catalog} onError={fail} onWatch={() => { setWatching(true); setDrawer(null); }} />}
        {shown === "learn" && <LearnPanel onPuzzle={startPuzzle} onTrainer={(team) => startTrainer(team)} onEndgame={startEndgame} teacher={prefs.teacher} setTeacher={(v) => setPrefs({ teacher: v })} onError={fail}
          act={trainAct} veil={veil} view={view}
          onOpenGame={async (id, ply) => {
            try {
              await api.storedOpen(id);
              setView(await api.goto(ply));
              setAnalysis(null); setReview(null); setLearn(null); setPaused(true); setDrawer(null);
            } catch (e) { fail(e); }
          }} />}
        {shown === "learn" && <>
          <hr className="divider" />
          <StudyPlanCard onDo={planDo} onError={fail} />
          <hr className="divider" />
          <ExamStartCard onStart={() => void startExam()} />
          <hr className="divider" />
          <ClassicsCard onOpen={(n) => void openClassic(n)} onGuess={(n, side) => trainAct.guess(side, n)} onError={fail} />
          <hr className="divider" />
          <HoeCard onError={fail} />
        </>}
        {shown === "database" && <>
          <GamesBrowser boards={catalog.boards} onError={fail} onOpened={(v) => { setView(v); setAnalysis(null); setReview(null); setLearn(null); setPaused(true); setDrawer(null); }} />
          <hr className="divider" />
          <VisualStatsCard onError={fail} />
          <hr className="divider" />
          <h3>{t("vision.title")}</h3>
          <Suspense fallback={null}><VisionCard art={(id) => art(pieces.get(id))} onError={fail} onOpen={(fen) => api.setupFromFen("standard", fen).then(() => { setDrawer(null); setEditFen(fen); setEditing(true); }, fail)} /></Suspense>
          <hr className="divider" />
          <ClockStatsCard onError={fail} />
          <hr className="divider" />
          <CorrCard toast={toast} onError={fail} onOpened={(v) => { setView(v); setAnalysis(null); setReview(null); setLearn(null); setPaused(true); setDrawer(null); }} />
          <hr className="divider" />
          <StatsPanel admin={!!license?.admin} onError={fail} />
        </>}
        {shown === "lan" && <LanPanel catalog={catalog} view={view} timeControl={prefs.timeControl} setTimeControl={(tc) => setPrefs({ timeControl: tc })}
          name={prefs.lanName} setName={(n) => setPrefs({ lanName: n })} onError={fail} />}
        {shown === "lan" && <><hr className="divider" /><BughousePanel bug={bug} name={prefs.lanName} timeControl={prefs.timeControl}
          setTimeControl={(tc) => setPrefs({ timeControl: tc })} onBug={(v) => { setBug(v); if (v.role !== "off") setDrawer(null); }} onError={fail} /></>}
        {shown === "lan" && <><hr className="divider" /><SwissLanCard name={prefs.lanName} onError={fail} /></>}
        {shown === "mods" && <Suspense fallback={<p className="dim">{t("common.loading")}</p>}><ModsHub catalog={catalog} setCatalog={setCatalog} onError={fail} toast={toast} /></Suspense>}
        {shown === "themes" && <>
          <Appearance themes={themes} sets={sets} prefs={prefs} setPrefs={setPrefs} />
          <hr className="divider" />
          <h3>{t("themeEd.title")}</h3>
          <ThemeEditorCard setCatalog={setCatalog} onError={fail} />
          <hr className="divider" />
          <h3>{t("pgen.title")}</h3>
          <PieceGenCard setCatalog={setCatalog} onError={fail} />
          <hr className="divider" />
          <h3>{t("poster.title")}</h3>
          <PosterCard view={view} pieces={pieces} art={art} onError={fail} toast={toast} />
          <hr className="divider" />
          <h3>{t("wall.title")}</h3>
          <WallpaperCard view={view} pieces={pieces} art={art} onError={fail} toast={toast} />
        </>}
        {shown === "settings" && (
          <SettingsPanel themes={themes} sets={sets} prefs={prefs} setPrefs={setPrefs} license={license} setLicense={setLicense} onError={fail}
            onUpdate={setUpdate} focus={settingsFocus} onResetPrefs={() => setPrefs({ ...defaultPrefs, lang: prefs.lang, lanName: prefs.lanName })} onReplayTour={() => { localStorage.removeItem(TOUR_KEY); startTour(); }} />
        )}
      </Drawer>

      <Toasts items={toasts} onClose={closeToast} />
      {summary && view.outcome.type !== "ongoing" && <GameSummary view={view} onClose={() => setSummary(false)} onNew={() => openDrawer("play")} />}
      {palette && <CommandPalette onClose={() => setPalette(false)} actions={[
        ...rail.map((r): PaletteAction => ({ id: `open-${r.k}`, label: r.label, group: t("palette.open"),
          run: () => (r.k === "analysis" ? setPrefs({ sideOpen: !prefs.sideOpen }) : r.k === "lab" ? setLab(true) : openDrawer(r.k)) })),
        { id: "focus", label: t("keys.focus"), group: t("palette.view"), keys: keyFor(prefs.keys, "focus"), run: () => setPrefs({ focus: !prefs.focus }) },
        { id: "flip", label: t("keys.flip"), group: t("palette.view"), keys: keyFor(prefs.keys, "flip"), run: () => setPrefs({ rot: prefs.rot === 2 ? 0 : 2 }) },
        { id: "board3d", label: t("keys.board3d"), group: t("palette.view"), keys: keyFor(prefs.keys, "board3d"), run: () => setPrefs({ board3d: !prefs.board3d }) },
        { id: "epic", label: t("vis.epic"), group: t("palette.view"), run: () => setPrefs({ epic: !prefs.epic }) },
        { id: "animated", label: t("vis.animated"), group: t("palette.view"), run: () => setPrefs({ animatedPieces: !prefs.animatedPieces }) },
        { id: "table", label: t("vis.table"), group: t("palette.view"), run: () => setPrefs({ tableMode: !prefs.tableMode }) },
        { id: "zoomIn", label: t("palette.zoomIn", { n: Math.min(200, prefs.zoom + 10) }), group: t("palette.view"), run: () => setPrefs({ zoom: Math.min(200, prefs.zoom + 10) }) },
        { id: "zoomOut", label: t("palette.zoomOut", { n: Math.max(75, prefs.zoom - 10) }), group: t("palette.view"), run: () => setPrefs({ zoom: Math.max(75, prefs.zoom - 10) }) },
        { id: "zoomReset", label: t("palette.zoomReset"), group: t("palette.view"), run: () => setPrefs({ zoom: 100 }) },
        { id: "dark", label: t("palette.dark"), group: t("palette.view"), run: () => setPrefs({ theme: { ...prefs.theme, background: isDark(themes, prefs.theme) ? "mono" : "mono-dark" } }) },
        { id: "back", label: t("keys.back"), group: t("palette.game"), keys: keyFor(prefs.keys, "back"), run: () => { if (view.cursor > 0) void act(api.goto(view.cursor - 1)); } },
        { id: "forward", label: t("keys.forward"), group: t("palette.game"), keys: keyFor(prefs.keys, "forward"), run: () => { if (view.cursor < view.history.length) void act(api.goto(view.cursor + 1)); } },
        { id: "start", label: t("palette.start"), group: t("palette.game"), run: () => void act(api.goto(0)) },
        { id: "end", label: t("palette.end"), group: t("palette.game"), run: () => void act(api.goto(view.history.length)) },
        { id: "fullscreen", label: t("palette.fullscreen"), group: t("palette.view"), keys: "F11", run: () => void isFullscreen().then((f) => setFullscreen(!f)).catch(fail) },
        { id: "read", label: t("palette.read"), group: t("palette.view"), keys: "Alt+B", run: () => void say(boardText(view, pieces), prefs.lang) },
        ...(["visual", "appearance", "board", "gameplay", "data"] as const).map((sec): PaletteAction => ({ id: `set-${sec}`, label: t(`set.${sec}`), group: t("rail.settings"), run: () => openDrawer("settings", sec) })),
      ]} />}

      {welcome && (
        <Welcome boards={catalog.boards} show={prefs.welcome} setShow={(v) => setPrefs({ welcome: v })} onClose={() => setWelcome(false)}
          onQuick={async () => {
            setWelcome(false);
            await newGame("standard", [{ human: true, engine: null }, { human: false, engine: newSpec({ elo: 1500 }) }]);
          }}
          onContinue={async () => {
            setWelcome(false);
            if (await act(api.continueLast())) { setAnalysis(null); setReview(null); setPaused(true); }
          }} />
      )}

      {tour && <Tutorial onDone={() => setTour(false)} />}

    </div>
  );
}

function statusText(view: GameView, thinking: boolean, paused: boolean, godAllowed: boolean): string {
  const o = view.outcome;
  const team = view.teams[view.side];
  const seat = view.seats[view.side];
  let text: string;
  const tn = teamName(team?.name ?? "");
  if (o.type === "win") text = t("status.wins", { team: teamName(view.teams[o.team].name), reason: reasonText(o.reason) });
  else if (o.type === "draw") text = t("status.draw", { reason: reasonText(o.reason) });
  else if (seat?.human) text = t("status.youToMove", { team: tn });
  else if (seat?.remote) text = t("status.waitingFor", { name: seat.remote });
  else if (thinking) text = t("status.thinking", { name: seat?.engine ? engineName(seat.engine) : tn });
  else if (paused) text = godAllowed ? t("status.pausedGod", { team: tn }) : t("status.paused");
  else text = t("status.toMove", { team: tn });
  const out = view.teams.filter((_, i) => !view.alive[i]).map((x) => teamName(x.name));
  return out.length ? t("status.out", { text, teams: out.join(", ") }) : text;
}
