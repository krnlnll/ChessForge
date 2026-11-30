// Annotations (comment, symbol, arrows, circles) for the current move, and the
// visual statistics and correspondence tools of the Database drawer. The core
// validates annotations, writes them into the PGN and computes the stats.
import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { Eraser, Map as MapIcon, MessageSquareText, Send } from "lucide-react";
import { api, type Annotation, type GameView, type VisualStats } from "./api";
import { t } from "./i18n";

export const NAGS = ["!", "?", "!!", "??", "!?", "?!"] as const;
export const ANN_COLORS: Record<string, string> = { G: "var(--ann-g)", R: "var(--ann-r)", B: "var(--ann-b)", Y: "var(--ann-y)" };
export const emptyNote = (): Annotation => ({ comment: "", nag: null, arrows: [], circles: [] });

export function AnnotCard({ view, onView, onError }: { view: GameView; onView: (v: GameView) => void; onError: (e: unknown) => void }) {
  const ply = view.cursor;
  const note = view.notes?.[ply] ?? emptyNote();
  const [text, setText] = useState(note.comment);
  useEffect(() => setText(note.comment), [ply, note.comment]);
  const save = async (n: Annotation) => { try { onView(await api.annotate(ply, n)); } catch (e) { onError(e); } };
  const label = ply === 0 ? t("ann.start") : t("ann.after", { n: Math.ceil(ply / (view.variant.includes("duck") ? 4 : 2)), san: view.history[ply - 1]?.san ?? "" });
  return (
    <section className="card" aria-label={t("ann.title")}>
      <div className="card-head"><h3><MessageSquareText size={16} /> {t("ann.title")}</h3><span className="hint">{label}</span></div>
      {ply > 0 && (
        <div className="chips" role="group" aria-label={t("ann.symbol")}>
          {NAGS.map((g) => (
            <button key={g} className="chip mono" aria-pressed={note.nag === g} onClick={() => save({ ...note, nag: note.nag === g ? null : g })}>{g}</button>
          ))}
        </div>
      )}
      <textarea rows={2} value={text} maxLength={2000} placeholder={t("ann.comment")} aria-label={t("ann.comment")}
        onChange={(e) => setText(e.target.value)} onBlur={() => { if (text !== note.comment) save({ ...note, comment: text }); }} />
      <div className="row wrap">
        <span className="hint grow">{t("ann.drawHint")}</span>
        {(note.arrows.length > 0 || note.circles.length > 0) && (
          <button className="btn small ghost" onClick={() => save({ ...note, arrows: [], circles: [] })}><Eraser size={13} /> {t("ann.clearDrawings")}</button>
        )}
      </div>
    </section>
  );
}

/** Square heat map + results by opening + score by month. Sequential single hue. */
export function VisualStatsCard({ onError }: { onError: (e: unknown) => void }) {
  const [v, setV] = useState<VisualStats | null>(null);
  const [hover, setHover] = useState<string | null>(null);
  useEffect(() => { api.statsVisual().then(setV).catch(onError); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  if (!v) return null;
  const max = Math.max(1, ...v.heat);
  const files = "abcdefgh";
  return (
    <div className="stack">
      <div className="section-title"><h3><MapIcon size={16} /> {t("vstats.title")}</h3><span className="hint">{t("vstats.games", { n: v.games })}</span></div>
      {v.games === 0 ? <p className="hint">{t("vstats.none")}</p> : (<>
        <div className="vs-grid">
          <figure className="vs-heat">
            <figcaption className="hint">{t("vstats.heat")}</figcaption>
            <div className="heat" role="img" aria-label={t("vstats.heatAria")}>
              {Array.from({ length: 64 }, (_, i) => {
                const r = 7 - Math.floor(i / 8), f = i % 8, c = r * 8 + f, n = v.heat[c];
                const sq = `${files[f]}${r + 1}`;
                return <span key={i} className="heat-cell" style={{ background: n ? `color-mix(in srgb, var(--text) ${Math.round(12 + 80 * n / max)}%, var(--surface-2))` : undefined }}
                  onMouseEnter={() => setHover(t("vstats.cell", { sq, n }))} onMouseLeave={() => setHover(null)} title={t("vstats.cell", { sq, n })} />;
              })}
            </div>
            <div className="heat-legend hint"><span>{t("vstats.less")}</span><i /><span>{t("vstats.more")}</span></div>
            <p className="hint" aria-live="polite">{hover ?? " "}</p>
          </figure>
          <div className="vs-months">
            <p className="hint">{t("vstats.months")}</p>
            <table className="tbl">
              <thead><tr><th>{t("vstats.month")}</th><th>{t("vstats.score")}</th><th className="num">{t("vstats.gamesCol")}</th></tr></thead>
              <tbody>{v.months.slice(-8).map((m) => (
                <tr key={m.month}><td className="mono small">{m.month}</td>
                  <td><span className="pf-bar"><span style={{ width: `${m.score}%` }} /></span> <span className="mono small">{Math.round(m.score)}%</span></td>
                  <td className="num small">{m.games}</td></tr>
              ))}</tbody>
            </table>
          </div>
        </div>
        {v.openings.length > 0 && (
          <table className="tbl">
            <caption className="hint">{t("vstats.openings")}</caption>
            <thead><tr><th>{t("vstats.opening")}</th><th className="num">{t("vstats.gamesCol")}</th><th>{t("vstats.wdl")}</th></tr></thead>
            <tbody>{v.openings.map((o) => (
              <tr key={o.name}>
                <td className="small"><b>{o.eco}</b> {o.name}</td>
                <td className="num small">{o.games}</td>
                <td>
                  <span className="wdl" title={t("vstats.wdlTip", { w: o.wins, d: o.draws, l: o.losses })}>
                    <i className="w" style={{ flexGrow: o.wins }} /><i className="d" style={{ flexGrow: o.draws }} /><i className="l" style={{ flexGrow: o.losses }} />
                  </span>
                  <span className="mono small"> {o.wins}/{o.draws}/{o.losses}</span>
                </td>
              </tr>
            ))}</tbody>
          </table>
        )}
      </>)}
    </div>
  );
}

/** Correspondence without a network: save the game as a file, send it however you like. */
export function CorrCard({ onOpened, onError, toast }: { onOpened: (v: GameView) => void; onError: (e: unknown) => void; toast: (s: string) => void }) {
  const [white, setWhite] = useState("");
  const [black, setBlack] = useState("");
  return (
    <div className="stack">
      <div className="section-title"><h3><Send size={16} /> {t("corr.title")}</h3></div>
      <p className="hint">{t("corr.hint")}</p>
      <div className="row wrap">
        <label>{t("corr.white")}<input value={white} maxLength={40} onChange={(e) => setWhite(e.target.value)} /></label>
        <label>{t("corr.black")}<input value={black} maxLength={40} onChange={(e) => setBlack(e.target.value)} /></label>
      </div>
      <div className="row wrap">
        <button className="btn" onClick={async () => {
          const path = await save({ title: t("corr.saveTitle"), defaultPath: "chessforge-move.cfcorr", filters: [{ name: t("corr.fileKind"), extensions: ["cfcorr"] }] });
          if (!path) return;
          try { await api.corrExport(path, white, black); toast(t("corr.saved", { path })); } catch (e) { onError(e); }
        }}>{t("corr.save")}</button>
        <button className="btn" onClick={async () => {
          const path = await open({ multiple: false, directory: false, title: t("corr.openTitle"), filters: [{ name: t("corr.fileKind"), extensions: ["cfcorr"] }] });
          if (typeof path !== "string") return;
          try {
            const r = await api.corrImport(path);
            setWhite(r.white); setBlack(r.black);
            onOpened(r.view);
            toast(t("corr.opened", { white: r.white || "?", black: r.black || "?", n: r.plies }));
          } catch (e) { onError(e); }
        }}>{t("corr.open")}</button>
      </div>
    </div>
  );
}
