// Reading the board aloud with the system's own voices. Only voices that run on
// this computer (`localService`) are used: online voices would send the text to
// a speech service, so they are skipped even when the system offers them.
import type { GameView, PieceView } from "./api";
import { sqName } from "./geometry";
import { pieceName, t, teamName } from "./i18n";

export function localVoice(lang: string): SpeechSynthesisVoice | null {
  if (typeof speechSynthesis === "undefined") return null;
  const local = speechSynthesis.getVoices().filter((v) => v.localService);
  return local.find((v) => v.lang.toLowerCase().startsWith(lang)) ?? null;
}

/** The system loads its voice list late; wait for it once (at most a second). */
function voicesReady(): Promise<void> {
  if (typeof speechSynthesis === "undefined" || speechSynthesis.getVoices().length) return Promise.resolve();
  return new Promise((res) => {
    const done = () => { speechSynthesis.removeEventListener("voiceschanged", done); res(); };
    speechSynthesis.addEventListener("voiceschanged", done);
    setTimeout(done, 1000);
  });
}

/** Speak `text`; false when this computer has no local voice for the language. */
export async function say(text: string, lang: string): Promise<boolean> {
  await voicesReady();
  const voice = localVoice(lang);
  if (!voice) return false;
  speechSynthesis.cancel();
  const u = new SpeechSynthesisUtterance(text);
  u.voice = voice;
  u.lang = voice.lang;
  speechSynthesis.speak(u);
  return true;
}

/** The whole position in words: whose move, then every team's pieces by kind. */
export function boardText(view: GameView, pieces: Map<string, PieceView>): string {
  const parts: string[] = [t("speak.turn", { team: teamName(view.teams[view.side]?.name ?? "") })];
  if (view.check.length) parts.push(t("speak.check"));
  if (view.card) parts.push(t("speak.card", { card: t(`card.${view.card}`) }));
  view.teams.forEach((team, ti) => {
    if (!view.alive[ti]) return;
    const byKind = new Map<string, string[]>();
    view.cells.forEach((c, i) => {
      if (!c || c.team !== ti) return;
      const list = byKind.get(c.piece) ?? [];
      list.push(sqName(i, view.width));
      byKind.set(c.piece, list);
    });
    const groups = [...byKind.entries()]
      .sort((a, b) => (pieces.get(b[0])?.value ?? 0) - (pieces.get(a[0])?.value ?? 0))
      .map(([id, sqs]) => `${pieceName(id, pieces.get(id)?.name ?? id)} ${sqs.join(", ")}`);
    parts.push(t("speak.team", { team: teamName(team.name), list: groups.join("; ") || t("speak.nothing") }));
  });
  return parts.join(". ");
}
