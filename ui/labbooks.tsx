// Engine Lab: opening books (the 500 named lines, with the creators and players
// behind them; your own books) and saved configurations (switches, margins and a
// book together), which can be exported as mods.
import { useEffect, useMemo, useState } from "react";
import { BookOpen, Copy, FileUp, Package, Pencil, Plus, Save, Trash2 } from "lucide-react";
import { api, type BookInfo, type BookLine, type BookPlan, type LabView } from "./api";
import { BookPlanPicker, defaultPlan, num, useBooks, useProfiles } from "./labkit";
import { t } from "./i18n";

/** Example moves in the add-line form (the Alien Gambit). */
const SAMPLE_MOVES = "1. e4 c6 2. d4 d5 3. Nc3 dxe4 4. Nxe4 Nf6 5. Ng5 h6 6. Nxf7";
type Filter = "all" | "creator" | "played" | "gambit" | "uncredited";
const isGambit = (l: BookLine) => /gambit/i.test(l.name);
const keep = (f: Filter, l: BookLine) =>
  f === "all" || (f === "creator" && l.role === "creator") || (f === "played" && l.role === "played") || (f === "gambit" && isGambit(l)) || (f === "uncredited" && !l.by);

function Credit({ l }: { l: BookLine }) {
  if (!l.by) return null;
  return <span className={`lab-tag credit r-${l.role ?? "named"}`}>{t(`lab.book.role.${l.role ?? "named"}`, { by: l.by })}</span>;
}

function Books({ onError }: { onError: (e: unknown) => void }) {
  const [books, reload] = useBooks(onError);
  const [id, setId] = useState("named");
  const [lines, setLines] = useState<BookLine[]>([]);
  const [q, setQ] = useState("");
  const [filter, setFilter] = useState<Filter>("all");
  const [newName, setNewName] = useState("");
  const [rename, setRename] = useState<string | null>(null);
  const [add, setAdd] = useState<BookLine>({ eco: "", name: "", moves: "", by: "", role: "creator" });
  const [pgn, setPgn] = useState("");
  const [plies, setPlies] = useState(16);
  const [msg, setMsg] = useState("");
  const book: BookInfo | undefined = books.find((b) => b.id === id);

  const loadLines = (bid = id) => { api.booksLines(bid).then(setLines).catch(onError); };
  useEffect(() => loadLines(id), [id]); // eslint-disable-line react-hooks/exhaustive-deps

  const shown = useMemo(() => {
    const s = q.trim().toLowerCase();
    return lines.map((l, i) => ({ l, i })).filter(({ l }) => keep(filter, l) && (!s || `${l.eco} ${l.name} ${l.moves} ${l.by ?? ""}`.toLowerCase().includes(s)));
  }, [lines, q, filter]);
  const put = async (next: BookLine[]) => {
    try { await api.booksPutLines(id, next); loadLines(); reload(); } catch (e) { onError(e); }
  };
  const create = async (copyOf: string | null) => {
    try {
      const b = await api.booksCreate(newName.trim() || t("lab.book.newName"), copyOf);
      setNewName(""); reload(); setId(b.id);
    } catch (e) { onError(e); }
  };
  const importPgn = async (text: string) => {
    try {
      const r = await api.booksImportPgn(id, text, plies);
      setMsg(t("lab.book.imported", { added: r.added, skipped: r.skipped, total: r.total }));
      setPgn(""); loadLines(); reload();
    } catch (e) { onError(e); }
  };
  const label = (b: BookInfo) => (b.builtin ? t(`lab.book.builtin.${b.id}`) : b.name);

  return (
    <section className="lab-section">
      <h3><BookOpen size={15} /> {t("lab.book.title")}</h3>
      <p className="small">{t("lab.book.intro")}</p>
      <div className="row wrap">
        <select aria-label={t("lab.book.book")} value={id} onChange={(e) => { setId(e.target.value); setRename(null); setMsg(""); }}>
          {books.map((b) => <option key={b.id} value={b.id}>{label(b)} ({num(b.lines)})</option>)}
        </select>
        {book && <span className="dim small">{t("lab.book.stats", { lines: num(book.lines), credited: num(book.credited) })}</span>}
        {book?.editable && !book.builtin && (rename === null
          ? <button className="btn icon small ghost" aria-label={t("lab.book.rename")} title={t("lab.book.rename")} onClick={() => setRename(book.name)}><Pencil size={13} /></button>
          : <>
              <input value={rename} onChange={(e) => setRename(e.target.value)} aria-label={t("lab.book.rename")} maxLength={60} />
              <button className="btn small" onClick={() => api.booksRename(id, rename).then(() => { setRename(null); reload(); }, onError)}>{t("common.save")}</button>
            </>)}
        {book && !book.builtin && <button className="btn icon small ghost" aria-label={t("lab.book.delete")} title={t("lab.book.delete")} onClick={() => { if (window.confirm(t("lab.book.deleteAsk", { name: book.name }))) api.booksDelete(id).then(() => { setId("named"); reload(); }, onError); }}><Trash2 size={13} /></button>}
      </div>
      <div className="row wrap">
        <input value={newName} onChange={(e) => setNewName(e.target.value)} placeholder={t("lab.book.newName")} aria-label={t("lab.book.newName")} maxLength={60} />
        <button className="btn small" onClick={() => create(null)}><Plus size={13} /> {t("lab.book.create")}</button>
        <button className="btn small" onClick={() => create(id)}><Copy size={13} /> {t("lab.book.copy", { name: book ? label(book) : "" })}</button>
      </div>
      <div className="row wrap">
        <input value={q} onChange={(e) => setQ(e.target.value)} placeholder={t("lab.book.search")} aria-label={t("lab.book.search")} />
        <div className="chips" role="radiogroup" aria-label={t("lab.book.filter")}>
          {(["all", "creator", "played", "gambit", "uncredited"] as const).map((f) => <button key={f} className="chip" role="radio" aria-checked={filter === f} onClick={() => setFilter(f)}>{t(`lab.book.f.${f}`)}</button>)}
        </div>
        <span className="dim small">{t("lab.book.showing", { n: num(shown.length), of: num(lines.length) })}</span>
      </div>
      <div className="lab-scroll">
        <table className="lab-bench lab-lines">
          <tbody>
            {shown.slice(0, 400).map(({ l, i }) => (
              <tr key={i}>
                <td className="mono small dim">{l.eco}</td>
                <th className="small">{l.name} <Credit l={l} /></th>
                <td className="mono small">{l.moves}</td>
                {book?.editable && <td><button className="btn icon small ghost" aria-label={t("lab.book.removeLine", { name: l.name })} onClick={() => put(lines.filter((_, k) => k !== i))}><Trash2 size={12} /></button></td>}
              </tr>
            ))}
          </tbody>
        </table>
        {shown.length > 400 && <p className="hint small">{t("lab.book.more", { n: num(shown.length - 400) })}</p>}
      </div>
      {book?.editable ? (
        <>
          <fieldset className="lab-config">
            <legend>{t("lab.book.addLine")}</legend>
            <div className="row wrap">
              <input className="mono" style={{ width: "4.5em" }} value={add.eco} onChange={(e) => setAdd({ ...add, eco: e.target.value })} placeholder={"B10"} aria-label={t("lab.book.eco")} maxLength={4} />
              <input value={add.name} onChange={(e) => setAdd({ ...add, name: e.target.value })} placeholder={t("lab.book.lineName")} aria-label={t("lab.book.lineName")} maxLength={80} />
              <input className="mono grow" value={add.moves} onChange={(e) => setAdd({ ...add, moves: e.target.value })} placeholder={SAMPLE_MOVES} aria-label={t("lab.book.moves")} />
            </div>
            <div className="row wrap">
              <input value={add.by ?? ""} onChange={(e) => setAdd({ ...add, by: e.target.value })} placeholder={t("lab.book.by")} aria-label={t("lab.book.by")} maxLength={60} />
              <select aria-label={t("lab.book.roleLabel")} value={add.role ?? "creator"} onChange={(e) => setAdd({ ...add, role: e.target.value as BookLine["role"] })}>
                {(["creator", "played", "named"] as const).map((r) => <option key={r} value={r}>{t(`lab.book.roleName.${r}`)}</option>)}
              </select>
              <button className="btn small primary" disabled={!add.name.trim() || !add.moves.trim()} onClick={() => {
                const by = add.by?.trim();
                void put([...lines, { eco: add.eco.trim(), name: add.name.trim(), moves: add.moves.trim(), ...(by ? { by, role: add.role } : {}) }]).then(() => setAdd({ eco: "", name: "", moves: "", by: "", role: "creator" }));
              }}><Plus size={13} /> {t("lab.book.add")}</button>
            </div>
          </fieldset>
          <fieldset className="lab-config">
            <legend>{t("lab.book.pgn")}</legend>
            <textarea className="mono" rows={3} value={pgn} onChange={(e) => setPgn(e.target.value)} placeholder={t("lab.book.pgnHint")} spellCheck={false} />
            <div className="row wrap">
              <label className="lab-margin"><span>{t("lab.book.plies")}</span><input type="number" min={1} max={60} value={plies} onChange={(e) => setPlies(Math.min(60, Math.max(1, Number(e.target.value) || 1)))} /></label>
              <label className="btn small"><FileUp size={13} /> {t("lab.book.pgnFile")}<input type="file" accept=".pgn,.txt" hidden onChange={async (e) => { const f = e.target.files?.[0]; if (f) { if (f.size > 10 * 1024 * 1024) onError(t("lab.book.pgnBig")); else void importPgn(await f.text()); } }} /></label>
              <button className="btn small" disabled={!pgn.trim()} onClick={() => importPgn(pgn)}>{t("lab.book.import")}</button>
            </div>
          </fieldset>
        </>
      ) : <p className="hint small">{t("lab.book.readOnly")}</p>}
      {msg && <p className="small ok">{msg}</p>}
      <UseInGames books={books} onError={onError} />
    </section>
  );
}

/** The book (and which of its lines) the internal engines open with in normal games. */
function UseInGames({ books, onError }: { books: BookInfo[]; onError: (e: unknown) => void }) {
  const [plan, setPlan] = useState<BookPlan | null>(null);
  const [saved, setSaved] = useState(false);
  useEffect(() => { api.booksActive().then(setPlan).catch(onError); }, [onError]);
  if (!plan || !books.length) return null;
  return (
    <div className="stack tight">
      <BookPlanPicker label={t("lab.book.inGames")} value={plan} onChange={(p) => { setPlan(p); setSaved(false); }} books={books} onError={onError} />
      <div className="row">
        <button className="btn small primary" onClick={() => api.booksSetActive(plan).then((p) => { setPlan(p); setSaved(true); }, onError)}><Save size={13} /> {t("lab.book.useInGames")}</button>
        {saved && <span className="small ok">{t("lab.book.inUse")}</span>}
      </div>
      <p className="hint small">{t("lab.book.inGamesHint")}</p>
    </div>
  );
}

function Profiles({ lab, onError }: { lab: LabView; onError: (e: unknown) => void }) {
  const [profiles, reload] = useProfiles(onError);
  const [books] = useBooks(onError);
  const [name, setName] = useState("");
  const [desc, setDesc] = useState("");
  const [withBook, setWithBook] = useState(false);
  const [plan, setPlan] = useState<BookPlan>(defaultPlan());
  const [msg, setMsg] = useState("");
  const save = async () => {
    try {
      await api.labProfileSave({ id: "", name: name.trim(), description: desc.trim(), features: lab.features, book: withBook ? plan : null, source: "you" });
      setName(""); setDesc(""); reload();
    } catch (e) { onError(e); }
  };
  return (
    <section className="lab-section">
      <h3><Package size={15} /> {t("lab.prof.saved")}</h3>
      <p className="small">{t("lab.prof.intro")}</p>
      {profiles.length > 0 && (
        <table className="lab-bench">
          <tbody>
            {profiles.map((p) => (
              <tr key={p.id}>
                <th>{p.name}{p.book && <span className="lab-tag">{t("lab.prof.withBook")}</span>}{p.source !== "you" && <span className="lab-tag">{t("lab.cfg.fromMod")}</span>}</th>
                <td className="small dim">{p.description}</td>
                <td className="row">
                  <button className="btn small" onClick={() => api.labSet({ ...p.features, threads: lab.features.threads, hashMb: lab.features.hashMb }).catch(onError)}>{t("lab.prof.apply")}</button>
                  {p.source === "you" && <button className="btn icon small ghost" title={t("lab.prof.toMod")} aria-label={t("lab.prof.toMod")} onClick={() => api.labProfileMod(p.id).then((dir) => setMsg(t("lab.prof.modDone", { dir })), onError)}><Package size={13} /></button>}
                  {p.source === "you" && <button className="btn icon small ghost" title={t("lab.prof.delete")} aria-label={t("lab.prof.delete")} onClick={() => api.labProfileDelete(p.id).then(reload, onError)}><Trash2 size={13} /></button>}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <fieldset className="lab-config">
        <legend>{t("lab.prof.saveCurrent")}</legend>
        <div className="row wrap">
          <input value={name} onChange={(e) => setName(e.target.value)} placeholder={t("lab.prof.name")} aria-label={t("lab.prof.name")} maxLength={40} />
          <input className="grow" value={desc} onChange={(e) => setDesc(e.target.value)} placeholder={t("lab.prof.desc")} aria-label={t("lab.prof.desc")} maxLength={300} />
        </div>
        <label className="lab-check"><input type="checkbox" checked={withBook} onChange={(e) => setWithBook(e.target.checked)} /> {t("lab.prof.addBook")}</label>
        {withBook && <BookPlanPicker label={t("lab.prof.book")} value={plan} onChange={setPlan} books={books} onError={onError} />}
        <button className="btn small primary" disabled={!name.trim()} onClick={save}><Save size={13} /> {t("lab.prof.save")}</button>
      </fieldset>
      {msg && <p className="small ok">{msg}</p>}
    </section>
  );
}

export function BooksView({ lab, onError }: { lab: LabView; onError: (e: unknown) => void }) {
  return (
    <div className="lab-note wide">
      <h2>{t("lab.v.books")}</h2>
      <Books onError={onError} />
      <Profiles lab={lab} onError={onError} />
    </div>
  );
}
