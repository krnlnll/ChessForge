// Rivals (personality bots) and the campaign. The bots are roundtable
// personalities playing at their ELO with their style; they talk during the
// game. Campaign progress and unlocks are decided in the core.
import { useEffect, useState } from "react";
import { Check, Lock, Swords, Trophy } from "lucide-react";
import { api, newSpec, type CatalogView, type LevelView, type Persona, type Seat } from "./api";
import { styleLabel, t, teamName } from "./i18n";
import { Avatar, personaName } from "./roundtable";

export function RivalsPanel({ catalog, onPlay, onCampaign, onError }: {
  catalog: CatalogView; onPlay: (seats: Seat[]) => void; onCampaign: (id: string) => void; onError: (e: unknown) => void;
}) {
  const [color, setColor] = useState<"0" | "1" | "random">("0");
  const [levels, setLevels] = useState<LevelView[] | null>(null);
  useEffect(() => { api.campaignList().then(setLevels).catch(onError); }, [catalog]); // eslint-disable-line react-hooks/exhaustive-deps
  const rivals = catalog.personalities.filter((p) => p.elo !== null).sort((a, b) => (a.elo ?? 0) - (b.elo ?? 0));
  const play = (p: Persona) => {
    const me = color === "random" ? (Math.random() < 0.5 ? 0 : 1) : Number(color);
    const bot: Seat = { human: false, engine: newSpec({ name: personaName(p), style: p.style, elo: p.elo, persona: p.id }) };
    const seats: Seat[] = me === 0 ? [{ human: true, engine: null }, bot] : [bot, { human: true, engine: null }];
    onPlay(seats);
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
            <span className="grow"><b>{personaName(p)}</b><br /><span className="hint">{styleName(p.style)} · {p.elo}</span></span>
            <button className="btn small primary" onClick={() => play(p)}>{t("rival.play")}</button>
          </li>
        ))}
      </ul>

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
