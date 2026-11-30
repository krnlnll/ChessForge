// Lightweight i18n: flat JSON dictionaries (key -> string) per locale.
// `t` is for UI strings (keys must exist, checked by i18n.test.ts); `tx` is for
// text that arrives as data (mods, the Rust core) and falls back to the original.
import en from "./locales/en.json";
import es from "./locales/es.json";

export type Lang = "en" | "es";
export const LANGS: { id: Lang; name: string }[] = [
  { id: "en", name: "English" },
  { id: "es", name: "Español" },
];

const dicts: Record<Lang, Record<string, string>> = { en, es };
let lang: Lang = "en";

export function setLang(l: Lang) {
  lang = dicts[l] ? l : "en";
  document.documentElement.lang = lang;
}
export const getLang = () => lang;

function fill(s: string, vars?: Record<string, string | number>) {
  return vars ? s.replace(/\{(\w+)\}/g, (m, k: string) => (k in vars ? String(vars[k]) : m)) : s;
}

/** Translate a UI key. `{name}` placeholders are filled from `vars`. */
export function t(key: string, vars?: Record<string, string | number>): string {
  return fill(dicts[lang][key] ?? dicts.en[key] ?? key, vars);
}

/** Translate data text when a key exists, otherwise keep the original. */
export function tx(key: string, fallback: string, vars?: Record<string, string | number>): string {
  return fill(dicts[lang][key] ?? dicts.en[key] ?? fallback, vars);
}

// ---- data coming from boards, pieces, styles and the Rust core ----
/** Built-in engine names are translated; user-named engines stay as typed. */
export const engineName = (e: { id: string; name: string }) => (e.id === "internal" ? t("engine.internalName") : tx(`engine.${e.id}.name`, e.name));
export const engineDesc = (e: { id: string; description?: string | null }) => tx(`engine.${e.id}.desc`, e.description ?? "");
export const teamName = (name: string) => tx(`team.${name}`, name);
export const boardName = (id: string, name: string) => tx(`board.${id}.name`, name);
export const boardDesc = (id: string, d: string) => tx(`board.${id}.desc`, d);
export const pieceName = (id: string, name: string) => tx(`piece.${id}`, name);
export const styleLabel = (id: string, label: string) => tx(`style.${id}.label`, label);
export const styleDesc = (id: string, d: string) => tx(`style.${id}.desc`, d);

/** Outcome reasons from the core ("checkmate", "White resigned", "flag", …). */
export function reasonText(reason: string): string {
  const resigned = /^(.*) resigned$/.exec(reason);
  if (resigned) return t("reason.resigned", { team: teamName(resigned[1]) });
  return tx(`reason.${reason}`, reason);
}

/** Error messages from the core: known ones are translated, others shown as-is. */
export function errorText(msg: string): string {
  const seats = /^this board needs (\d+) seats$/.exec(msg);
  if (seats) return t("error.seats", { n: seats[1] });
  const bookLine = /^book line (.+?): (.+)$/.exec(msg);
  if (bookLine) return t("error.bookLine", { name: bookLine[1], error: errorText(bookLine[2]) });
  const pgnMove = /^move (\d+) \((.+)\) is not legal here$/.exec(msg);
  if (pgnMove) return t("error.pgnMove", { n: pgnMove[1], move: pgnMove[2] });
  const illegal = /^illegal move (.+)$/.exec(msg);
  if (illegal) return t("error.illegalMoveX", { move: illegal[1] });
  const boardProblem = /^board [^:]+: (.+)$/.exec(msg);
  if (boardProblem && tx(`error.${boardProblem[1]}`, "") !== "") return t("error.boardProblem", { msg: t(`error.${boardProblem[1]}`) });
  const file = /^no file at '(.*)'$/.exec(msg);
  if (file) return t("error.noFile", { path: file[1] });
  // Position-editor validation messages.
  const setupErrors: [RegExp, string][] = [
    [/^(.+) has no king$/, "setup.noKing"],
    [/^(.+) has more than one king$/, "setup.twoKings"],
    [/^a (.+) cannot stand on ([a-z]\d+)$/, "setup.badRank"],
    [/^(.+) is in check but it is not their move$/, "setup.checkNotToMove"],
    [/^no castling piece on ([a-z]\d+)$/, "setup.noCastlePiece"],
    [/^castling with ([a-z]\d+) needs the king on the same rank$/, "setup.castleRank"],
    [/^castling with ([a-z]\d+) needs the king and that piece on their starting squares$/, "setup.castleHome"],
    [/^no pawn could have just double-stepped past ([a-z]\d+)$/, "setup.epNoPawn"],
    [/^piece '(.+)' is not available on this board$/, "setup.pieceUnavailable"],
    [/^([a-z]\d+) is not a square of this board$/, "setup.notSquare"],
  ];
  for (const [re, key] of setupErrors) {
    const m = re.exec(msg);
    if (m) return t(key, { a: key === "setup.badRank" ? m[1] : /^[a-z]\d+$/.test(m[1]) || key === "setup.pieceUnavailable" ? m[1] : teamName(m[1]), b: m[2] ?? "" });
  }
  return tx(`error.${msg}`, msg);
}
