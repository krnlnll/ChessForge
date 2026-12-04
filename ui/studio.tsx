// Study and engine tools added in wave 7: the 19th-century library, the level
// exam, "human or engine?", the weekly study plan, clock statistics, the variant
// balancer (self-play + self-made book), engines side by side, personal
// challenges and Swiss tournaments over the LAN. The core computes everything.
import { useEffect, useState } from "react";
import { BookOpen, Bot, CalendarRange, Clock, Columns2, GraduationCap, Medal, Play, Scale, Trophy, User, X } from "lucide-react";
import {
  api, type BalanceView, type CatalogView, type ChallengesView, type ClassicInfo, type ClockStats, type CompareSide, type HoeGame, type HoeResult,
  type StudyPlan, type SwissDirector, type SwissPlayerMsg,
} from "./api";
import { boardName, engineName, t, teamName } from "./i18n";
import { listen } from "@tauri-apps/api/event";

type Err = (e: unknown) => void;

const scoreText = (cp: number, mate: boolean) => (mate ? `#${cp > 0 ? "" : "-"}` : `${cp > 0 ? "+" : ""}${(cp / 100).toFixed(2)}`);

// ------------------------------------------------------------------ library

export function ClassicsCard({ onOpen, onGuess, onError }: { onOpen: (nick: string) => void; onGuess: (nick: string, side: number) => void; onError: Err }) {
  const [list, setList] = useState<ClassicInfo[]>([]);
  useEffect(() => { api.classicsList().then(setList).catch(onError); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <div className="stack">
      <div className="section-title"><h3><BookOpen size={16} /> {t("classics.title")}</h3></div>
      <p className="hint">{t("classics.hint")}</p>
      <ul className="list classics">
        {list.map((g) => (
          <li key={g.nick}>
            <span className="grow"><b>{g.white}</b> – <b>{g.black}</b> <span className="hint">{g.site}, {g.date.slice(0, 4)} · {g.result} · {t("classics.moves", { n: g.moves })}</span></span>
            <button className="btn small" onClick={() => onOpen(g.nick)}>{t("classics.open")}</button>
            <button className="btn small ghost" data-tip={t("classics.guessTip")} onClick={() => onGuess(g.nick, g.result === "0-1" ? 1 : 0)}>{t("classics.guess")}</button>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function ExamStartCard({ onStart }: { onStart: () => void }) {
  return (
    <div className="stack">
      <div className="section-title"><h3><GraduationCap size={16} /> {t("exam.title")}</h3></div>
      <p className="hint">{t("exam.intro")}</p>
      <div className="row"><button className="btn" onClick={onStart}><Play size={14} /> {t("exam.start")}</button></div>
    </div>
  );
}

// ------------------------------------------------------------------ human or engine?

export function HoeCard({ onError }: { onError: Err }) {
  const [g, setG] = useState<HoeGame | null>(null);
  const [w, setW] = useState<boolean | null>(null);
  const [b, setB] = useState<boolean | null>(null);
  const [res, setRes] = useState<HoeResult | null>(null);
  const pick = async () => { setRes(null); setW(null); setB(null); try { setG(await api.hoePick()); } catch (e) { onError(e); } };
  const choice = (label: string, v: boolean | null, set: (x: boolean) => void) => (
    <div className="row" role="group" aria-label={label}>
      <span className="grow">{label}</span>
      <button className="chip" aria-pressed={v === true} onClick={() => set(true)}><User size={13} /> {t("hoe.human")}</button>
      <button className="chip" aria-pressed={v === false} onClick={() => set(false)}><Bot size={13} /> {t("hoe.engine")}</button>
    </div>
  );
  const moves = g ? g.sans.map((s, i) => (i % 2 === 0 ? `${i / 2 + 1}. ${s}` : s)).join(" ") : "";
  return (
    <div className="stack">
      <div className="section-title"><h3><Bot size={16} /> {t("hoe.title")}</h3></div>
      <p className="hint">{t("hoe.hint")}</p>
      {!g ? <div className="row"><button className="btn" onClick={pick}>{t("hoe.pick")}</button></div> : (
        <>
          <p className="mono small hoe-moves">{moves} <b>{g.result}</b></p>
          {choice(teamName("White"), w, setW)}
          {choice(teamName("Black"), b, setB)}
          {res ? (
            <p className={res.correct === 2 ? "ok" : res.correct === 1 ? "" : "error"}>{t("hoe.result", { n: res.correct, white: res.white, black: res.black })}</p>
          ) : (
            <div className="row"><button className="btn primary" disabled={w === null || b === null} onClick={async () => { try { setRes(await api.hoeAnswer(g.id, !!w, !!b)); } catch (e) { onError(e); } }}>{t("hoe.check")}</button></div>
          )}
          {res && <div className="row"><button className="btn" onClick={pick}>{t("hoe.another")}</button></div>}
        </>
      )}
    </div>
  );
}

// ------------------------------------------------------------------ weekly plan

export function StudyPlanCard({ onDo, onError }: { onDo: (kind: string) => void; onError: Err }) {
  const [p, setP] = useState<StudyPlan | null>(null);
  useEffect(() => { api.studyPlan().then(setP).catch(onError); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  if (!p) return null;
  const days = [t("day.mon"), t("day.tue"), t("day.wed"), t("day.thu"), t("day.fri"), t("day.sat"), t("day.sun")];
  return (
    <div className="stack">
      <div className="section-title"><h3><CalendarRange size={16} /> {t("plan.title")}</h3>
        <span className="hint">{p.days.filter((d) => d.done).length}/7</span></div>
      <p className="hint">{p.focus ? t("plan.focus", { phase: t(`phase.${p.focus}`) }) : t("plan.general")}</p>
      <ul className="list plan">
        {p.days.map((d, i) => (
          <li key={i} className={d.done ? "done" : ""}>
            <label className="row grow">
              <input type="checkbox" checked={d.done} onChange={async (e) => { try { setP(await api.studyPlanMark(i, e.target.checked)); } catch (er) { onError(er); } }} />
              <span className="hint plan-day">{days[i]}</span> {t(`plan.k.${d.kind}`)}
            </label>
            {!d.done && <button className="btn small" onClick={() => onDo(d.kind)}>{t("train.go")}</button>}
          </li>
        ))}
      </ul>
    </div>
  );
}

// ------------------------------------------------------------------ clock statistics

export function ClockStatsCard({ onError }: { onError: Err }) {
  const [s, setS] = useState<ClockStats | null>(null);
  useEffect(() => { api.clockStats().then(setS).catch(onError); void api.challengeUsed("clock").catch(() => undefined); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  if (!s) return null;
  return (
    <div className="stack">
      <div className="section-title"><h3><Clock size={16} /> {t("clockStats.title")}</h3></div>
      {s.games === 0 ? <p className="hint">{t("clockStats.none")}</p> : (
        <>
          <table className="kv-table">
            <tbody>
              <tr><th>{t("clockStats.games")}</th><td className="mono">{s.games} · {t("clockStats.moves", { n: s.moves })}</td></tr>
              <tr><th>{t("phase.opening")}</th><td className="mono">{s.avgSecs[0].toFixed(1)} s</td></tr>
              <tr><th>{t("phase.middlegame")}</th><td className="mono">{s.avgSecs[1].toFixed(1)} s</td></tr>
              <tr><th>{t("phase.endgame")}</th><td className="mono">{s.avgSecs[2].toFixed(1)} s</td></tr>
              <tr><th>{t("clockStats.low")}</th><td className="mono">{s.lowMoves}</td></tr>
              <tr><th>{t("clockStats.flagged")}</th><td className="mono">{s.flagged}</td></tr>
              {s.longest && <tr><th>{t("clockStats.longest")}</th><td className="mono">{t("clockStats.longestVal", { s: s.longest[0].toFixed(0), n: s.longest[2], san: s.longest[3] })}</td></tr>}
            </tbody>
          </table>
          <p className="hint">{t("clockStats.note")}</p>
        </>
      )}
    </div>
  );
}

// ------------------------------------------------------------------ engines: balancer, compare

export function BalanceCard({ catalog, onError }: { catalog: CatalogView; onError: Err }) {
  const boards = catalog.boards.filter((b) => b.teams.length === 2 && !b.humansOnly && !b.bughouse);
  const [board, setBoard] = useState(boards.find((b) => !b.standard)?.id ?? "standard");
  const [games, setGames] = useState(8);
  const [busy, setBusy] = useState(false);
  const [r, setR] = useState<BalanceView | null>(null);
  return (
    <div className="stack">
      <div className="section-title"><h3><Scale size={16} /> {t("balance.title")}</h3></div>
      <p className="hint">{t("balance.hint")}</p>
      <div className="row wrap">
        <select value={board} onChange={(e) => { setBoard(e.target.value); setR(null); }} aria-label={t("balance.board")}>
          {boards.map((b) => <option key={b.id} value={b.id}>{boardName(b.id, b.name)}</option>)}
        </select>
        <label className="row">{t("balance.games")} <input type="number" min={2} max={40} value={games} onChange={(e) => setGames(Number(e.target.value))} style={{ width: 64 }} /></label>
        <button className="btn primary" disabled={busy} onClick={async () => {
          setBusy(true);
          try { setR(await api.balance(board, games, 60)); } catch (e) { onError(e); } finally { setBusy(false); }
        }}>{busy ? t("balance.running") : t("balance.run")}</button>
      </div>
      {r && (() => {
        const b = catalog.boards.find((x) => x.id === r.board);
        const names = b ? b.teams.map((x) => teamName(x.name)) : ["1", "2"];
        const verdict = Math.abs(r.firstScore - 0.5) < 0.1 ? t("balance.even") : t("balance.favours", { team: names[r.firstScore > 0.5 ? 0 : 1] });
        return (
          <>
            <div className="balance-bar" role="img" aria-label={t("balance.aria", { a: r.wins[0], d: r.draws, b: r.wins[1] })}>
              <span style={{ flex: r.wins[0] || 0.001 }} className="w0">{r.wins[0] > 0 && r.wins[0]}</span>
              <span style={{ flex: r.draws || 0.001 }} className="dr">{r.draws > 0 && r.draws}</span>
              <span style={{ flex: r.wins[1] || 0.001 }} className="w1">{r.wins[1] > 0 && r.wins[1]}</span>
            </div>
            <p className="small">{names[0]} {r.wins[0]} · {t("balance.draws")} {r.draws} · {names[1]} {r.wins[1]} — <b>{verdict}</b></p>
            <p className="hint">{t("balance.more", { moves: r.avgMoves.toFixed(0), book: r.bookPositions })}</p>
            <div className="row"><button className="btn small ghost" onClick={async () => { try { await api.selfbookClear(r.board); setR({ ...r, bookPositions: 0 }); } catch (e) { onError(e); } }}>{t("balance.clear")}</button></div>
          </>
        );
      })()}
    </div>
  );
}

export function CompareCard({ catalog, onError }: { catalog: CatalogView; onError: Err }) {
  const engines = catalog.engines;
  const [a, setA] = useState(engines[0]?.id ?? "");
  const [b, setB] = useState(engines[1]?.id ?? engines[0]?.id ?? "");
  const [ms, setMs] = useState(1500);
  const [busy, setBusy] = useState(false);
  const [res, setRes] = useState<[CompareSide, CompareSide] | null>(null);
  const pickE = (v: string, set: (x: string) => void, label: string) => (
    <select value={v} onChange={(e) => set(e.target.value)} aria-label={label}>{engines.map((e) => <option key={e.id} value={e.id}>{engineName(e)}</option>)}</select>
  );
  return (
    <div className="stack">
      <div className="section-title"><h3><Columns2 size={16} /> {t("compare.title")}</h3></div>
      <p className="hint">{t("compare.hint")}</p>
      <div className="row wrap">
        {pickE(a, setA, t("compare.a"))}{pickE(b, setB, t("compare.b"))}
        <select value={ms} onChange={(e) => setMs(Number(e.target.value))} aria-label={t("compare.time")}>
          {[500, 1500, 3000, 6000].map((v) => <option key={v} value={v}>{v / 1000} s</option>)}
        </select>
        <button className="btn primary" disabled={busy || !a || !b} onClick={async () => {
          setBusy(true);
          try { setRes(await api.compare(a, b, ms)); } catch (e) { onError(e); } finally { setBusy(false); }
        }}>{busy ? t("compare.thinking") : t("compare.run")}</button>
      </div>
      {res && (
        <div className="compare-grid">
          {res.map((s, i) => (
            <div key={i} className="compare-col">
              <b>{s.name}</b>
              {s.error ? <p className="error small">{s.error}</p> : (
                <>
                  <p className="compare-best"><span className="mono">{s.best}</span> <span className="mono hint">{scoreText(s.score, s.mate)}</span></p>
                  <p className="hint small">{t("compare.stats", { d: s.depth, n: s.nodes.toLocaleString(), ms: s.millis })}</p>
                  <p className="mono small">{s.line.slice(0, 8).join(" ")}</p>
                </>
              )}
            </div>
          ))}
          {!res[0].error && !res[1].error && <p className="compare-verdict">{res[0].best === res[1].best ? t("compare.agree") : t("compare.differ")}</p>}
        </div>
      )}
    </div>
  );
}

// ------------------------------------------------------------------ challenges

const GROUPS = ["engines", "learning", "play", "lan", "visual", "workspace"];

export function ChallengesPanel({ onError }: { onError: Err }) {
  const [v, setV] = useState<ChallengesView | null>(null);
  useEffect(() => { api.challenges().then(setV).catch(onError); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  if (!v) return null;
  const w = v.weekly;
  const done = v.items.filter((c) => c.done).length;
  return (
    <div className="stack challenges">
      <section className={`weekly${w.done ? " done" : ""}`} aria-label={t("ch.weekly")}>
        <p className="eyebrow"><Trophy size={14} /> {t("ch.weekly")} · {t("ch.daysLeft", { n: w.daysLeft })}</p>
        <p className="weekly-goal">{t(`ch.w.${w.kind}`, { param: w.kind === "variant" ? boardName(w.param, w.param) : w.param, n: w.target })}</p>
        <progress max={w.target} value={w.have} aria-label={t("ch.progress", { have: w.have, target: w.target })} />
        <p className="hint">{w.done ? t("ch.weeklyDone") : t("ch.progress", { have: w.have, target: w.target })} · {t("ch.weeksDone", { n: v.weeksDone })}</p>
      </section>
      <p className="hint"><Medal size={14} /> {t("ch.count", { done, total: v.items.length })}</p>
      {GROUPS.map((g) => (
        <div key={g}>
          <h3 className="ch-group">{t(`ch.g.${g}`)}</h3>
          <ul className="list ch-list">
            {v.items.filter((c) => c.group === g).map((c) => (
              <li key={c.id} className={c.done ? "done" : ""}>
                <span className="ch-medal" aria-hidden>{c.done ? "★" : "☆"}</span>
                <span className="grow">{t(`ch.${c.id}`, { n: c.target })}</span>
                <span className="hint mono">{c.target > 1 ? `${c.have}/${c.target}` : c.done ? "✓" : ""}</span>
              </li>
            ))}
          </ul>
        </div>
      ))}
    </div>
  );
}

// ------------------------------------------------------------------ Swiss over the LAN

export function SwissLanCard({ name, onError }: { name: string; onError: Err }) {
  const [dir, setDir] = useState<SwissDirector | null>(null);
  const [rounds, setRounds] = useState(5);
  const [addr, setAddr] = useState("");
  const [joined, setJoined] = useState(false);
  const [pairing, setPairing] = useState<Extract<SwissPlayerMsg, { t: "pairing" }> | null>(null);
  const [bye, setBye] = useState<number | null>(null);
  const [table, setTable] = useState<Extract<SwissPlayerMsg, { t: "standings" }> | null>(null);
  const [reported, setReported] = useState<number | null>(null);
  useEffect(() => {
    api.swissView().then((d) => d.open && setDir(d)).catch(() => undefined);
    const un1 = listen<SwissDirector>("swiss", (e) => setDir(e.payload));
    const un2 = listen<SwissPlayerMsg>("swiss-player", (e) => {
      const m = e.payload;
      if (m.t === "pairing") { setPairing(m); setBye(null); setReported(null); }
      else if (m.t === "bye") { setBye(m.round); setPairing(null); }
      else if (m.t === "standings") setTable(m);
      else { setJoined(false); onError(m.reason); }
    });
    return () => { void un1.then((f) => f()); void un2.then((f) => f()); };
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  const standings = (rows: { name: string; score: number; games: number }[]) => (
    <table className="kv-table"><tbody>{rows.map((r, i) => <tr key={r.name}><th>{i + 1}. {r.name}</th><td className="mono">{r.score} / {r.games}</td></tr>)}</tbody></table>
  );
  return (
    <div className="stack">
      <div className="section-title"><h3><Trophy size={16} /> {t("swiss.title")}</h3></div>
      <p className="hint">{t("swiss.hint")}</p>
      {dir?.open ? (
        <div className="stack">
          <p><b>{t("swiss.directing", { round: dir.round, rounds: dir.rounds, port: dir.port })}</b></p>
          {dir.players.length === 0 ? <p className="hint">{t("swiss.waiting")}</p> : standings(dir.players)}
          {dir.pairs.length > 0 && (
            <ul className="list">
              {dir.pairs.map((p, i) => (
                <li key={i} className={p.disputed ? "error" : ""}>
                  <span className="grow">{p.white} – {p.black} {p.disputed && <span className="hint">· {t("swiss.disputed")}</span>}</span>
                  {[1, 0.5, 0].map((v) => (
                    <button key={v} className="chip" aria-pressed={p.result === v} onClick={() => api.swissResult(i, v).then(setDir).catch(onError)}>{v === 1 ? "1-0" : v === 0 ? "0-1" : "½"}</button>
                  ))}
                </li>
              ))}
            </ul>
          )}
          {dir.bye && <p className="hint">{t("swiss.byeFor", { name: dir.bye })}</p>}
          <div className="row">
            <button className="btn primary" disabled={!dir.roundDone || dir.round >= dir.rounds || dir.players.length < 2} onClick={() => api.swissPair().then(setDir).catch(onError)}>{t("swiss.pair")}</button>
            <button className="btn ghost" onClick={() => api.swissClose().then(() => setDir(null)).catch(onError)}><X size={14} /> {t("swiss.close")}</button>
          </div>
        </div>
      ) : joined ? (
        <div className="stack">
          {pairing && (
            <div className="notice">
              <p><b>{t("swiss.round", { n: pairing.round })}</b> {t(pairing.color === 0 ? "swiss.youHost" : "swiss.youJoin", { name: pairing.opponent, ip: pairing.hostIp })}</p>
              <div className="row">
                <span className="grow hint">{t("swiss.report")}</span>
                {[1, 0.5, 0].map((v) => (
                  <button key={v} className="chip" aria-pressed={reported === v} onClick={() => api.swissReport(pairing.round, v).then(() => setReported(v)).catch(onError)}>{t(v === 1 ? "swiss.won" : v === 0 ? "swiss.lost" : "swiss.drew")}</button>
                ))}
              </div>
            </div>
          )}
          {bye !== null && <p className="ok">{t("swiss.bye", { n: bye })}</p>}
          {table && standings(table.rows)}
          <div className="row"><button className="btn ghost" onClick={() => { void api.swissLeave(); setJoined(false); setPairing(null); setTable(null); }}>{t("swiss.leave")}</button></div>
        </div>
      ) : (
        <div className="stack">
          <div className="row wrap">
            <label className="row">{t("swiss.rounds")} <input type="number" min={1} max={15} value={rounds} onChange={(e) => setRounds(Number(e.target.value))} style={{ width: 56 }} /></label>
            <button className="btn" onClick={() => api.swissOpen(rounds).then(setDir).catch(onError)}>{t("swiss.open")}</button>
          </div>
          <form className="row wrap" onSubmit={async (e) => {
            e.preventDefault();
            try { await api.swissJoin(addr, name); setJoined(true); } catch (er) { onError(er); }
          }}>
            <input className="grow mono" value={addr} onChange={(e) => setAddr(e.target.value)} placeholder="192.168.1.20" aria-label={t("swiss.address")} />
            <button className="btn" disabled={!addr.trim() || !name.trim()}>{t("swiss.join")}</button>
          </form>
          {!name.trim() && <p className="hint">{t("swiss.needName")}</p>}
        </div>
      )}
    </div>
  );
}
