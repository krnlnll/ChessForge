// Rivals (personality bots) and the campaign. The bots are roundtable
// personalities playing at their ELO with their style; they talk during the
// game. Campaign progress and unlocks are decided in the core.
import { useEffect, useState } from "react";
import { Check, Copy, Lock, Swords, Trophy } from "lucide-react";
import { api, newSpec, type CatalogView, type LevelView, type MirrorView, type Persona, type RivalRecord, type Seat } from "./api";
import { styleLabel, t, teamName } from "./i18n";
import { Avatar, personaName } from "./roundtable";

export function RivalsPanel({ catalog, refreshKey, onPlay, onCampaign, onError }: {
  catalog: CatalogView; refreshKey: string; onPlay: (seats: Seat[]) => void; onCampaign: (id: string) => void; onError: (e: unknown) => void;
}) {
  const [color, setColor] = useState<"0" | "1" | "random">("0");
  const [levels, setLevels] = useState<LevelView[] | null>(null);
  const [memory, setMemory] = useState<Record<string, RivalRecord>>({});
  const [mirror, setMirror] = useState<MirrorView | null>(null);
  const [building, setBuilding] = useState(false);
  useEffect(() => { api.campaignList().then(setLevels).catch(onError); }, [catalog]); // eslint-disable-line react-hooks/exhaustive-deps
  // Re-read after every finished game: records and "studied" levels change.
  useEffect(() => { api.rivalMemory().then(setMemory).catch(onError); api.mirrorGet().then(setMirror).catch(onError); }, [catalog, refreshKey]); // eslint-disable-line react-hooks/exhaustive-deps
  const seatsWith = (bot: Seat): Seat[] => {
    const me = color === "random" ? (Math.random() < 0.5 ? 0 : 1) : Number(color);
    return me === 0 ? [{ human: true, engine: null }, bot] : [bot, { human: true, engine: null }];
  };
  const playMirror = async () => {
    try {
      const spec = await api.mirrorSpec();
      onPlay(seatsWith({ human: false, engine: { ...spec, name: t("mirror.name") } }));
    } catch (e) { onError(e); }
  };
  const rivals = catalog.personalities.filter((p) => p.elo !== null).sort((a, b) => (a.elo ?? 0) - (b.elo ?? 0));
  const play = (p: Persona) => {
    // A rival you keep beating has studied (+ELO); one that keeps beating you eases off.
    const elo = Math.max(400, Math.min(2800, (p.elo ?? 1200) + (memory[p.id]?.grudge ?? 0)));
    onPlay(seatsWith({ human: false, engine: newSpec({ name: personaName(p), style: p.style, elo, persona: p.id }) }));
  };
  const styleName = (id: string) => {
    const st = catalog.styles.find((s) => s.id === id);
    return st ? styleLabel(st.id, st.label) : id;
  };
  return (
    <div className="stack">
      <div className="section-title"><h3><Swords size={16} /> {t("rival.title")}</h3>
        <select value={color} onChange={(e) => setColor(e.target.value as typeof color)} aria-label={t("rival.color")}>
          <option value="0">{t("rival.asWhite")}</option>
          <option value="1">{t("rival.asBlack")}</option>
          <option value="random">{t("rival.asRandom")}</option>
        </select>
      </div>
      <p className="hint">{t("rival.hint")}</p>
      <ul className="list rivals">
        {rivals.map((p) => (
          <li key={p.id}>
            <Avatar p={p} size={34} />
            <span className="grow"><b>{personaName(p)}</b><br /><span className="hint">{styleName(p.style)} · {(p.elo ?? 0) + (memory[p.id]?.grudge ?? 0)}</span>
              {memory[p.id] && <><br /><span className="hint small">{t("rival.record", { w: memory[p.id].wins, d: memory[p.id].draws, l: memory[p.id].losses })}
                {memory[p.id].grudge > 0 ? ` · ${t("rival.studied", { n: memory[p.id].grudge })}` : memory[p.id].grudge < 0 ? ` · ${t("rival.eased", { n: -memory[p.id].grudge })}` : ""}</span></>}
            </span>
            <button className="btn small primary" onClick={() => play(p)}>{t("rival.play")}</button>
          </li>
        ))}
      </ul>

      <div className="section-title"><h3><Copy size={16} /> {t("mirror.title")}</h3></div>
      <p className="hint">{t("mirror.hint")}</p>
      {mirror && (
        <p className="small">
          {t("mirror.stats", { games: mirror.games, positions: mirror.positions, elo: mirror.rating })}<br />
          <span className="hint">{mirror.words.map((w) => t(`mirror.word.${w}`)).join(" · ")} · {t("mirror.traits", { cap: Math.round(mirror.traits.captures * 100), chk: Math.round(mirror.traits.checks * 100), castle: Math.round(mirror.traits.castled * 100) })}</span>
        </p>
      )}
      <div className="row">
        <button className="btn small" disabled={building} onClick={async () => {
          setBuilding(true);
          try { setMirror(await api.mirrorBuild()); } catch (e) { onError(e); } finally { setBuilding(false); }
        }}>{building ? t("mirror.building") : mirror ? t("mirror.rebuild") : t("mirror.build")}</button>
        <button className="btn small primary" disabled={!mirror || mirror.games === 0} onClick={playMirror}>{t("mirror.play")}</button>
      </div>

      <div className="section-title"><h3><Trophy size={16} /> {t("camp.title")}</h3>
        {levels && <span className="hint">{t("camp.progress", { n: levels.filter((l) => l.done).length, total: levels.length })}</span>}</div>
      <p className="hint">{t("camp.hint")}</p>
      <ol className="list campaign">
        {levels?.map((l, i) => {
          const p = catalog.personalities.find((x) => x.id === l.rival);
          const mark = l.done ? <Check size={14} /> : l.unlocked ? String(i + 1) : <Lock size={13} />;
          return (
            <li key={l.id} className={l.done ? "done" : l.unlocked ? "" : "locked"}>
              <span className="camp-n" aria-hidden>{mark}</span>
              <span className="grow">
                <b>{t(`camp.${l.id}.name`)}</b> <span className="hint">· {p ? personaName(p) : "?"} {l.elo} · {t("camp.youPlay", { side: teamName(l.color === 0 ? "White" : "Black") })}</span><br />
                <span className="small">{t(`camp.${l.id}.desc`)} {t(l.goal === "win" ? "camp.goalWin" : "camp.goalDraw")}</span>
                {l.reward && <><br /><span className="hint">{l.done ? t("camp.rewardGot", { name: l.reward }) : t("camp.reward", { name: l.reward })}</span></>}
              </span>
              <button className="btn small" disabled={!l.unlocked} onClick={() => onCampaign(l.id)}>{l.done ? t("camp.replay") : t("camp.play")}</button>
            </li>
          );
        })}
      </ol>
    </div>
  );
}
