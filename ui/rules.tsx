// Visual rule editor: "when X, then Y" blocks from a fixed, safe catalog. The
// Rust core compiles and runs them (no code is ever executed from a mod); this
// editor only builds the JSON and shows the core's verdict.
import { Plus, Trash2, Crosshair } from "lucide-react";
import { t } from "./i18n";

export type When =
  | { type: "always" } | { type: "moves" } | { type: "reach"; squares: string[] } | { type: "reachRank"; rank: number }
  | { type: "capture" } | { type: "captured" } | { type: "checks"; n: number } | { type: "turn"; n: number }
  | { type: "promote" } | { type: "castle" } | { type: "piecesLeft"; n: number } | { type: "occupy"; squares: string[]; count: number };
export type Then =
  | { type: "win" } | { type: "lose" } | { type: "draw" } | { type: "changeSide" } | { type: "cloneCaptured" } | { type: "extraMove" }
  | { type: "forbid"; squares: string[] } | { type: "explode" } | { type: "fog"; squares: string[] } | { type: "transform"; into: string }
  | { type: "freeze" } | { type: "remove" } | { type: "spawn"; piece: string; square: string }
  | { type: "teleport"; square: string } | { type: "slide" };
export interface RuleJson { when: When; then: Then; piece?: string | null; team?: number | null }

export const WHENS: When["type"][] = ["reach", "reachRank", "capture", "captured", "checks", "turn", "occupy", "piecesLeft", "promote", "castle", "moves", "always"];
export const THENS: Then["type"][] = ["win", "lose", "draw", "changeSide", "cloneCaptured", "extraMove", "transform", "explode", "freeze", "remove", "spawn", "teleport", "slide", "forbid", "fog"];
const STANDING: Then["type"][] = ["forbid", "fog"];
const CAPTURE_ONLY: Then["type"][] = ["cloneCaptured", "explode"];
/** Effects the core accepts for a condition. */
export const thensFor = (w: When["type"]) =>
  THENS.filter((k) => (w === "always") === STANDING.includes(k) && (!CAPTURE_ONLY.includes(k) || w === "capture" || w === "captured") && (k !== "slide" || w === "reach"));
/** Special squares: ready-made rules (lava burns a piece, ice makes it slide on, a portal sends it to another square). */
export const SPECIALS: Record<"lava" | "ice" | "portal", RuleJson> = {
  lava: { when: { type: "reach", squares: [] }, then: { type: "remove" }, piece: null, team: null },
  ice: { when: { type: "reach", squares: [] }, then: { type: "slide" }, piece: null, team: null },
  portal: { when: { type: "reach", squares: [] }, then: { type: "teleport", square: "" }, piece: null, team: null },
};

function defaultWhen(k: When["type"]): When {
  switch (k) {
    case "reach": return { type: k, squares: [] };
    case "reachRank": return { type: k, rank: 8 };
    case "checks": return { type: k, n: 3 };
    case "turn": return { type: k, n: 30 };
    case "piecesLeft": return { type: k, n: 3 };
    case "occupy": return { type: k, squares: [], count: 2 };
    default: return { type: k } as When;
  }
}
function defaultThen(k: Then["type"], pieces: { id: string; royal: boolean }[]): Then {
  const plain = pieces.find((p) => !p.royal)?.id ?? "pawn";
  switch (k) {
    case "forbid": case "fog": return { type: k, squares: [] };
    case "transform": return { type: k, into: plain };
    case "spawn": return { type: k, piece: plain, square: "" };
    case "teleport": return { type: k, square: "" };
    default: return { type: k } as Then;
  }
}

/** Which square list of rule `i` the board grid is picking for. */
export interface Picking { rule: number; field: "when" | "then" | "spawn" | "teleport" }

/** Toggle `sq` in the field being picked (spawn takes a single square). */
export function pickSquare(rules: RuleJson[], p: Picking, sq: string): RuleJson[] {
  return rules.map((r, i) => {
    if (i !== p.rule) return r;
    const toggle = (l: string[]) => (l.includes(sq) ? l.filter((x) => x !== sq) : [...l, sq]);
    if (p.field === "when" && "squares" in r.when) return { ...r, when: { ...r.when, squares: toggle(r.when.squares) } };
    if (p.field === "then" && "squares" in r.then) return { ...r, then: { ...r.then, squares: toggle(r.then.squares) } };
    if (p.field === "spawn" && r.then.type === "spawn") return { ...r, then: { ...r.then, square: r.then.square === sq ? "" : sq } };
    if (p.field === "teleport" && r.then.type === "teleport") return { ...r, then: { ...r.then, square: r.then.square === sq ? "" : sq } };
    return r;
  });
}

/** Squares of the field being picked (highlighted on the grid). */
export function pickedSquares(rules: RuleJson[], p: Picking | null): string[] {
  const r = p ? rules[p.rule] : undefined;
  if (!p || !r) return [];
  if (p.field === "when" && "squares" in r.when) return r.when.squares;
  if (p.field === "then" && "squares" in r.then) return r.then.squares;
  if (p.field === "spawn" && r.then.type === "spawn") return r.then.square ? [r.then.square] : [];
  if (p.field === "teleport" && r.then.type === "teleport") return r.then.square ? [r.then.square] : [];
  return [];
}

export function RulesEditor({ rules, setRules, pieces, teams, picking, setPicking }: {
  rules: RuleJson[]; setRules: (r: RuleJson[]) => void;
  pieces: { id: string; name: string; royal: boolean }[]; teams: { name: string }[];
  picking: Picking | null; setPicking: (p: Picking | null) => void;
}) {
  const set = (i: number, r: RuleJson) => setRules(rules.map((x, j) => (j === i ? r : x)));
  const squaresField = (i: number, field: Picking["field"], list: string[]) => {
    const on = picking?.rule === i && picking.field === field;
    return (
      <span className="rule-squares">
        <button className={`btn small${on ? " primary" : ""}`} aria-pressed={on} onClick={() => setPicking(on ? null : { rule: i, field })}>
          <Crosshair size={13} /> {on ? t("rules.pickDone") : t("rules.pick")}
        </button>
        <span className="mono small">{list.length ? list.join(" ") : t("rules.noSquares")}</span>
      </span>
    );
  };
  const num = (label: string, v: number, min: number, max: number, on: (n: number) => void) => (
    <label className="rule-num">{label}<input type="number" min={min} max={max} value={v} onChange={(e) => on(Math.min(max, Math.max(min, Number(e.target.value) || min)))} /></label>
  );
  const pieceSelect = (value: string, on: (v: string) => void, label: string, allowRoyal = false) => (
    <select value={value} onChange={(e) => on(e.target.value)} aria-label={label}>
      {pieces.filter((p) => allowRoyal || !p.royal).map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
    </select>
  );
  return (
    <div className="stack">
      <div className="section-title"><h3>{t("rules.title")}</h3><span className="hint">{t("rules.count", { n: rules.length, max: 16 })}</span></div>
      <p className="hint">{t("rules.intro")}</p>
      {rules.map((r, i) => {
        const w = r.when, th = r.then;
        const thenChoices = thensFor(w.type);
        return (
          <div key={i} className="rule-card" role="group" aria-label={t("rules.ruleN", { n: i + 1 })}>
            <div className="rule-line">
              <b>{t("rules.when")}</b>
              <select value={w.type} aria-label={t("rules.when")} onChange={(e) => {
                const nw = defaultWhen(e.target.value as When["type"]);
                const ok = thensFor(nw.type);
                set(i, { ...r, when: nw, then: ok.includes(th.type) ? th : defaultThen(ok[0], pieces) });
                setPicking(null);
              }}>
                {WHENS.map((k) => <option key={k} value={k}>{t(`rules.w.${k}`)}</option>)}
              </select>
              {w.type === "reach" && squaresField(i, "when", w.squares)}
              {w.type === "occupy" && <>{squaresField(i, "when", w.squares)}{num(t("rules.count2"), w.count, 1, 64, (n) => set(i, { ...r, when: { ...w, count: n } }))}</>}
              {w.type === "reachRank" && num(t("rules.rank"), w.rank, 1, 16, (n) => set(i, { ...r, when: { ...w, rank: n } }))}
              {(w.type === "checks" || w.type === "turn" || w.type === "piecesLeft") && num(t("rules.n"), w.n, w.type === "piecesLeft" ? 0 : 1, 999, (n) => set(i, { ...r, when: { ...w, n } }))}
            </div>
            <div className="rule-line">
              <b>{t("rules.then")}</b>
              <select value={th.type} aria-label={t("rules.then")} onChange={(e) => { set(i, { ...r, then: defaultThen(e.target.value as Then["type"], pieces) }); setPicking(null); }}>
                {thenChoices.map((k) => <option key={k} value={k}>{t(`rules.t.${k}`)}</option>)}
              </select>
              {(th.type === "forbid" || th.type === "fog") && squaresField(i, "then", th.squares)}
              {th.type === "transform" && pieceSelect(th.into, (v) => set(i, { ...r, then: { ...th, into: v } }), t("rules.into"))}
              {th.type === "spawn" && <>{pieceSelect(th.piece, (v) => set(i, { ...r, then: { ...th, piece: v } }), t("rules.spawnPiece"))}{squaresField(i, "spawn", th.square ? [th.square] : [])}</>}
              {th.type === "teleport" && <><span className="hint">{t("rules.portalTo")}</span>{squaresField(i, "teleport", th.square ? [th.square] : [])}</>}
            </div>
            <div className="rule-line">
              <span className="hint">{t(w.type === "captured" ? "rules.onlyCaptured" : "rules.onlyPiece")}</span>
              <select value={r.piece ?? ""} aria-label={t("rules.onlyPiece")} onChange={(e) => set(i, { ...r, piece: e.target.value || null })}>
                <option value="">{t("rules.anyPiece")}</option>
                {pieces.map((p) => <option key={p.id} value={p.id}>{p.name}</option>)}
              </select>
              <span className="hint">{t(w.type === "turn" ? "rules.forTeam" : "rules.onlyTeam")}</span>
              <select value={r.team ?? ""} aria-label={t("rules.onlyTeam")} onChange={(e) => set(i, { ...r, team: e.target.value === "" ? null : Number(e.target.value) })}>
                <option value="">{t("rules.anyTeam")}</option>
                {teams.map((tm, ti) => <option key={ti} value={ti}>{tm.name}</option>)}
              </select>
              <span className="grow" />
              <button className="btn icon small danger" aria-label={t("rules.remove")} data-tip={t("rules.remove")} onClick={() => { setRules(rules.filter((_, j) => j !== i)); setPicking(null); }}><Trash2 size={14} /></button>
            </div>
            <p className="hint small">{t(`rules.th.${th.type}`)}</p>
          </div>
        );
      })}
      <div className="row wrap">
        <button className="btn" disabled={rules.length >= 16} onClick={() => setRules([...rules, { when: { type: "reach", squares: [] }, then: { type: "win" }, piece: null, team: null }])}>
          <Plus size={15} /> {t("rules.add")}
        </button>
        {(["lava", "ice", "portal"] as const).map((k) => (
          <button key={k} className={`btn small special-btn sp-${k}`} disabled={rules.length >= 16} title={t(`rules.sp.${k}Hint`)}
            onClick={() => { setRules([...rules, SPECIALS[k]]); setPicking({ rule: rules.length, field: "when" }); }}>
            {t(`rules.sp.${k}`)}
          </button>
        ))}
      </div>
      <p className="hint small">{t("rules.honest")}</p>
    </div>
  );
}
