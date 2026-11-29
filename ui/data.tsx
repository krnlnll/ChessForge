// Game database browser (search + PGN import) and the opening card. Searching,
// replaying and naming openings happen in the core.
import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { BookMarked, FileUp, Plus, RotateCcw, Search, Trash } from "lucide-react";
import { api, type BookLine, type GameRow, type GameView, type OpeningInfo, type PgnSummary } from "./api";
import { boardName, t } from "./i18n";

export function GamesBrowser({ onOpened, onError, boards }: { onOpened: (v: GameView) => void; onError: (e: unknown) => void; boards: { id: string; name: string }[] }) {
  const [text, setText] = useState("");
  const [result, setResult] = useState("");
  const [board, setBoard] = useState("");
  const [from, setFrom] = useState("");
  const [to, setTo] = useState("");
  const [rows, setRows] = useState<GameRow[] | null>(null);
  const [file, setFile] = useState<{ path: string; games: PgnSummary[] } | null>(null);
  const [msg, setMsg] = useState("");
  const search = async () => {
    try {
      const day = (s: string, end: boolean) => (s ? Math.floor(new Date(`${s}T${end ? "23:59:59" : "00:00:00"}`).getTime() / 1000) : null);
      setRows(await api.gamesSearch({ text: text || null, result: result || null, boardId: board || null, fromTs: day(from, false), toTs: day(to, true), limit: 200 }));
    } catch (e) { onError(e); }
  };
  useEffect(() => { search(); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const results = ["1-0", "0-1", "1/2-1/2"];
  return (
    <div className="stack">
      <div className="section-title"><h3><Search size={16} /> {t("gdb.title")}</h3><span className="hint">{rows ? t("gdb.count", { n: rows.length }) : ""}</span></div>
      <form className="stack tight" onSubmit={(e) => { e.preventDefault(); search(); }}>
        <input value={text} onChange={(e) => setText(e.target.value)} placeholder={t("gdb.textPlaceholder")} aria-label={t("gdb.text")} />
        <div className="row wrap">
          <label>{t("gdb.result")}
            <select value={result} onChange={(e) => setResult(e.target.value)}>
              <option value="">{t("gdb.any")}</option>
              {results.map((r) => <option key={r} value={r}>{r}</option>)}
            </select>
          </label>
          <label>{t("play.board")}
            <select value={board} onChange={(e) => setBoard(e.target.value)}>
              <option value="">{t("gdb.any")}</option>
              {boards.map((b) => <option key={b.id} value={b.id}>{boardName(b.id, b.name)}</option>)}
            </select>
          </label>
          <label>{t("gdb.from")}<input type="date" value={from} onChange={(e) => setFrom(e.target.value)} /></label>
          <label>{t("gdb.to")}<input type="date" value={to} onChange={(e) => setTo(e.target.value)} /></label>
        </div>
        <button className="btn primary" type="submit"><Search size={15} /> {t("gdb.search")}</button>
      </form>
      {rows && rows.length > 0 && (
        <table className="tbl">
          <thead><tr><th>{t("gdb.date")}</th><th>{t("gdb.players")}</th><th>{t("gdb.opening")}</th><th>{t("gdb.result")}</th><th /></tr></thead>
          <tbody>{rows.map((r) => (
            <tr key={r.id}>
              <td className="small">{new Date(r.ts * 1000).toLocaleDateString()}</td>
              <td className="small">{r.seats}</td>
              <td className="small">{r.eco && r.eco !== "-" ? <><b>{r.eco}</b> {r.opening}</> : <span className="dim">{boardName(r.boardId, r.boardId)}</span>}</td>
              <td className="small mono">{r.result.replace(/\s*\(.*\)$/, "")}</td>
              <td><button className="btn small" onClick={async () => { try { onOpened(await api.storedOpen(r.id)); } catch (e) { onError(e); } }}>{t("gdb.open")}</button></td>
            </tr>
          ))}</tbody>
        </table>
      )}
      {rows && rows.length === 0 && <p className="hint">{t("gdb.none")}</p>}

      <div className="section-title"><h3><FileUp size={16} /> {t("gdb.import")}</h3></div>
      <p className="hint">{t("gdb.importHint")}</p>
      <div className="row wrap">
        <button className="btn" onClick={async () => {
          const path = await open({ multiple: false, directory: false, title: t("gdb.pick"), filters: [{ name: "PGN", extensions: ["pgn"] }] });
          if (typeof path !== "string") return;
          try { setFile({ path, games: await api.pgnRead(path) }); setMsg(""); } catch (e) { onError(e); }
        }}>{t("gdb.choose")}</button>
        {file && <button className="btn" onClick={async () => {
          try { const r = await api.pgnImportDb(file.path); setMsg(t("gdb.imported", { n: r.imported, failed: r.failed })); search(); } catch (e) { onError(e); }
        }}>{t("gdb.importAll", { n: file.games.length })}</button>}
      </div>
      {msg && <p className="small">{msg}</p>}
      {file && (
        <ul className="list small">
          {file.games.slice(0, 50).map((g) => (
            <li key={g.index}>
              <span className="grow">{g.white} – {g.black} <span className="dim">{g.event} {g.date} · {g.result} · {t("moves.plies", { n: g.plies })}</span>
                {g.error && <span className="error"> · {g.error}</span>}</span>
              <button className="btn small" disabled={!!g.error} onClick={async () => { try { onOpened(await api.pgnOpen(file.path, g.index)); } catch (e) { onError(e); } }}>{t("gdb.open")}</button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

/** Opening name for the current line and an explorer of next moves. */
export function OpeningCard({ view, onPlay, canPlay }: { view: GameView; onPlay: (uci: string) => void; canPlay: boolean }) {
  const [info, setInfo] = useState<OpeningInfo | null>(null);
  useEffect(() => {
    if (!view.standard) { setInfo(null); return; }
    const h = window.setTimeout(() => { api.openingInfo().then(setInfo).catch(() => setInfo(null)); }, 120);
    return () => window.clearTimeout(h);
  }, [view.hash, view.standard]);
  if (!view.standard || !info || (!info.current && info.moves.length === 0)) return null;
  const pct = (w: number, d: number, g: number) => (g ? `${Math.round(((w + d / 2) / g) * 100)}%` : "");
  return (
    <section className="card" aria-label={t("open.title")}>
      <div className="card-head"><h3><BookMarked size={16} /> {t("open.title")}</h3></div>
      {info.current ? <p><b>{info.current.eco}</b> {info.current.name}</p> : <p className="hint">{t("open.unnamed")}</p>}
      {info.moves.length > 0 && (
        <table className="tbl">
          <thead><tr><th>{t("db.move")}</th><th>{t("open.line")}</th><th>{t("open.yours")}</th></tr></thead>
          <tbody>{info.moves.slice(0, 8).map((m) => (
            <tr key={m.uci}>
              <td><button className="mv" disabled={!canPlay} onClick={() => onPlay(m.uci)}>{m.san}</button></td>
              <td className="small">{m.book ? <><span className="tag info">{t("book.tag")}</span> <b>{m.book.eco}</b> {m.book.name}</> : m.opening ? <><b>{m.opening.eco}</b> {m.opening.name}</> : ""}</td>
              <td className="small">{m.games ? `${m.games} · ${pct(m.wins, m.draws, m.games)}` : ""}</td>
            </tr>
          ))}</tbody>
        </table>
      )}
      <p className="hint">{t("open.credit")}</p>
    </section>
  );
}

/** The default opening book: named main lines engines with "use book" follow. Editable. */
export function BookEditor({ onError }: { onError: (e: unknown) => void }) {
  const [lines, setLines] = useState<BookLine[] | null>(null);
  const [draft, setDraft] = useState<BookLine>({ eco: "", name: "", moves: "" });
  useEffect(() => { api.bookList().then(setLines).catch(onError); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  if (!lines) return null;
  const save = async (next: BookLine[]) => {
    try { setLines(await api.bookSave(next)); return true; } catch (e) { onError(e); return false; }
  };
  return (
    <div className="stack">
      <div className="section-title"><h3><BookMarked size={16} /> {t("book.title")}</h3><span className="hint">{t("book.count", { n: lines.length })}</span></div>
      <p className="hint">{t("book.hint")}</p>
      <ul className="list small book-lines">
        {lines.map((l, i) => (
          <li key={`${l.eco}-${l.name}-${i}`}>
            <span className="col grow"><span><b>{l.eco}</b> {l.name}</span><span className="hint mono">{l.moves}</span></span>
            <button className="btn icon small ghost danger" aria-label={t("book.remove", { name: l.name })} onClick={() => save(lines.filter((_, j) => j !== i))}><Trash size={14} /></button>
          </li>
        ))}
      </ul>
      <form className="stack tight" onSubmit={async (e) => {
        e.preventDefault();
        if (await save([...lines, { eco: draft.eco.trim(), name: draft.name.trim(), moves: draft.moves.trim() }])) setDraft({ eco: "", name: "", moves: "" });
      }}>
        <div className="row">
          <input style={{ width: "6em" }} value={draft.eco} maxLength={8} onChange={(e) => setDraft({ ...draft, eco: e.target.value })} placeholder={t("book.ecoPh")} aria-label={t("book.eco")} />
          <input className="grow" value={draft.name} maxLength={120} onChange={(e) => setDraft({ ...draft, name: e.target.value })} placeholder={t("book.name")} aria-label={t("book.name")} />
        </div>
        <input className="mono" value={draft.moves} onChange={(e) => setDraft({ ...draft, moves: e.target.value })} placeholder={t("book.movesPh")} aria-label={t("book.moves")} />
        <div className="row">
          <button className="btn" type="submit" disabled={!draft.name.trim() || !draft.moves.trim()}><Plus size={14} /> {t("book.add")}</button>
          <button className="btn ghost" type="button" onClick={async () => {
            if (window.confirm(t("book.resetConfirm"))) { try { setLines(await api.bookReset()); } catch (e) { onError(e); } }
          }}><RotateCcw size={14} /> {t("book.reset")}</button>
        </div>
      </form>
      <p className="hint">{t("book.credit")}</p>
    </div>
  );
}
