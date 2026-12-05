// Engine Lab: the search tree of one position, node by node. Every recorded node says
// why the search stopped there (a cut, a pruning, the table...), its window, and
// whether it was reduced, extended or searched again.
import { useMemo, useState, type ReactNode } from "react";
import { ChevronDown, ChevronRight, Play } from "lucide-react";
import { api, type LabProfile, type LabView, type TreeView } from "./api";
import { choiceFrom, ConfigPicker, FenBoard, num, type ConfigChoice } from "./labkit";
import { t } from "./i18n";

const CUT = new Set(["failHigh", "ttCut", "reverseFutility", "nullMove", "probcut", "razored"]);
const PRUNED = new Set(["lateMovePruned", "futilityPruned", "hangingPruned", "seePruned"]);
const tone = (c: string) => (CUT.has(c) ? "cut" : PRUNED.has(c) ? "pruned" : c === "quiescence" ? "q" : c === "failLow" ? "low" : "plain");
const score = (s: number) => (Math.abs(s) >= 30000 ? (s > 0 ? "M" : "−M") : `${s >= 0 ? "+" : "−"}${(Math.abs(s) / 100).toFixed(2)}`);

export function TreeExplorer({ lab, fen, profiles, art, onError }: { lab: LabView; fen: string; profiles: LabProfile[]; art: (id: string) => string | null; onError: (e: unknown) => void }) {
  const [text, setText] = useState(fen);
  const [depth, setDepth] = useState(4);
  const [cfg, setCfg] = useState<ConfigChoice>(() => choiceFrom("current", lab, profiles));
  const [tree, setTree] = useState<TreeView | null>(null);
  const [busy, setBusy] = useState(false);
  const [open, setOpen] = useState<Set<number>>(new Set([0]));
  const [sel, setSel] = useState(0);
  const [only, setOnly] = useState("");

  const kids = useMemo(() => {
    const m = new Map<number, number[]>();
    tree?.nodes.forEach((n, i) => { if (n.parent >= 0) { const a = m.get(n.parent) ?? []; a.push(i); m.set(n.parent, a); } });
    return m;
  }, [tree]);
  const counts = useMemo(() => {
    const c = new Map<string, number>();
    tree?.nodes.forEach((n) => c.set(n.cause, (c.get(n.cause) ?? 0) + 1));
    return [...c.entries()].sort((a, b) => b[1] - a[1]);
  }, [tree]);

  const run = async () => {
    setBusy(true);
    try {
      const v = await api.labTree(text.trim(), depth, cfg.features);
      setTree(v); setOpen(new Set([0])); setSel(0); setOnly("");
    } catch (e) { onError(e); } finally { setBusy(false); }
  };
  const path = (i: number) => {
    const out: string[] = [];
    for (let k = i; k > 0 && tree; k = tree.nodes[k].parent) out.unshift(tree.nodes[k].singular ? `(${tree.nodes[k].san}?)` : tree.nodes[k].san);
    return out;
  };
  // With a cause filter, open every ancestor of a matching node so it can be seen.
  const shown = useMemo(() => {
    if (!tree || !only) return null;
    const s = new Set<number>();
    tree.nodes.forEach((n, i) => { if (n.cause === only) for (let k = i; k >= 0 && !s.has(k); k = tree.nodes[k].parent) s.add(k); });
    return s;
  }, [tree, only]);

  const row = (i: number, level: number): ReactNode => {
    if (!tree) return null;
    const n = tree.nodes[i];
    if (shown && !shown.has(i)) return null;
    const ch = kids.get(i) ?? [];
    const isOpen = open.has(i) || !!shown;
    return (
      <li key={i}>
        <div className={`tree-row t-${tone(n.cause)}${sel === i ? " on" : ""}`} style={{ paddingLeft: level * 14 }}>
          {ch.length ? (
            <button className="tree-x" aria-expanded={isOpen} aria-label={t(isOpen ? "lab.tree.fold" : "lab.tree.unfold")} onClick={() => setOpen((o) => { const x = new Set(o); if (x.has(i)) x.delete(i); else x.add(i); return x; })}>
              {isOpen ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
            </button>
          ) : <span className="tree-x" />}
          <button className="tree-name" onClick={() => setSel(i)}>
            <b className="mono">{i === 0 ? t("lab.tree.root") : n.singular ? `${n.san} ${t("lab.tree.singularCheck")}` : n.san}</b>
            <span className="lab-tag">{t(`lab.tree.c.${n.cause}`)}</span>
            {n.reduced > 0 && <span className="tree-badge">−{n.reduced}</span>}
            {n.extended > 0 && <span className="tree-badge ext">+{n.extended}</span>}
            {n.research && !n.singular && <span className="tree-badge re">{t("lab.tree.re")}</span>}
            <span className="mono dim small">{t("lab.tree.d", { d: n.depth })} · {score(n.score)}</span>
            {ch.length > 0 && <span className="dim small">({ch.length})</span>}
          </button>
        </div>
        {isOpen && ch.length > 0 && <ul>{ch.map((c) => row(c, level + 1))}</ul>}
      </li>
    );
  };

  const n = tree?.nodes[sel];
  return (
    <div className="lab-note wide">
      <h2>{t("lab.v.tree")}</h2>
      <p className="small">{t("lab.tree.intro")}</p>
      <div className="lab-two">
        <div className="stack tight">
          <label className="field"><span>{t("lab.fen")}</span><input className="mono" value={text} onChange={(e) => setText(e.target.value)} spellCheck={false} /></label>
          <div className="chips" role="radiogroup" aria-label={t("lab.bench.depth")}>
            {[2, 3, 4, 5, 6, 7, 8, 9].map((d) => <button key={d} className="chip" role="radio" aria-checked={depth === d} onClick={() => setDepth(d)}>{t("lab.bench.depthN", { d })}</button>)}
          </div>
          <ConfigPicker label={t("lab.cfg.config")} value={cfg} onChange={setCfg} lab={lab} profiles={profiles} />
          <button className="btn small primary" disabled={busy || !text.trim()} onClick={run}><Play size={14} /> {busy ? t("lab.bench.running") : t("lab.tree.run")}</button>
          <p className="hint small">{t("lab.tree.hint")}</p>
        </div>
        <FenBoard fen={text} art={art} size={240} label={t("lab.fen")} arrows={tree?.best && tree.best.length >= 4 ? [{ from: tree.best.slice(0, 2), to: tree.best.slice(2, 4) }] : []} />
      </div>
      {tree && (
        <>
          {tree.totalNodes === 0 && <p className="small bad">{t("lab.noMoves")}</p>}
          <p className="small">{t("lab.tree.summary", { shown: num(tree.nodes.length), total: num(tree.totalNodes), dropped: num(tree.dropped), score: score(tree.score) })}</p>
          <div className="chips" role="radiogroup" aria-label={t("lab.tree.filter")}>
            <button className="chip" role="radio" aria-checked={!only} onClick={() => setOnly("")}>{t("lab.tree.all")}</button>
            {counts.map(([c, k]) => <button key={c} className={`chip t-${tone(c)}`} role="radio" aria-checked={only === c} onClick={() => setOnly(c)}>{t(`lab.tree.c.${c}`)} · {num(k)}</button>)}
          </div>
          <div className="lab-two">
            <ul className="tree-list lab-scroll" role="tree" aria-label={t("lab.v.tree")}>{row(0, 0)}</ul>
            {n && (
              <aside className="tree-detail">
                <p className="eyebrow">{t("lab.tree.node")}</p>
                <p className="mono small">{path(sel).join(" ") || t("lab.tree.root")}</p>
                <table className="lab-props">
                  <tbody>
                    <tr><th>{t("lab.tree.cause")}</th><td>{t(`lab.tree.c.${n.cause}`)}</td></tr>
                    <tr><th>{t("lab.tree.depthLeft")}</th><td className="mono">{sel === 0 ? tree!.depth : n.depth}</td></tr>
                    {sel > 0 && <tr><th>{t("lab.tree.window")}</th><td className="mono">[{score(n.alpha)}, {score(n.beta)}]</td></tr>}
                    <tr><th>{t("lab.tree.score")}</th><td className="mono">{score(sel === 0 ? tree!.score : n.score)}</td></tr>
                    {sel > 0 && <tr><th>{t("lab.tree.order")}</th><td className="mono">{n.order + 1}</td></tr>}
                    {n.reduced > 0 && <tr><th>{t("lab.tree.reduced")}</th><td className="mono">{n.reduced}</td></tr>}
                    {n.extended > 0 && <tr><th>{t("lab.tree.extended")}</th><td className="mono">{n.extended}</td></tr>}
                    {n.research && <tr><th>{t("lab.tree.research")}</th><td>{t(n.singular ? "lab.tree.singularWhy" : "lab.tree.researchWhy")}</td></tr>}
                  </tbody>
                </table>
                {sel > 0 && <p className="small">{t(`lab.tree.why.${tone(n.cause)}`)}</p>}
              </aside>
            )}
          </div>
        </>
      )}
    </div>
  );
}
