// Clock face and time-control picker. The Rust core owns the clock; this only
// renders the remaining time it reported, counting down locally between updates,
// and asks the core to re-check when a displayed clock reaches zero.
import { useEffect, useRef, useState } from "react";
import { Timer } from "lucide-react";
import { api, type ClockView, type DelayKind, type TimeControl } from "./api";
import { t } from "./i18n";

export function formatClock(ms: number): string {
  const v = Math.max(0, ms);
  if (v < 10_000) return (Math.floor(v / 100) / 10).toFixed(1);
  const total = Math.ceil(v / 1000);
  const h = Math.floor(total / 3600), m = Math.floor((total % 3600) / 60), s = total % 60;
  const ss = String(s).padStart(2, "0");
  return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

export function tcLabel(tc: TimeControl): string {
  const min = tc.initialMs / 60_000;
  const base = `${Number.isInteger(min) ? min : min.toFixed(1)}+${tc.incrementMs / 1000}`;
  return tc.delayKind === "none" || !tc.delayMs ? base : `${base} ${t(`clock.delay.${tc.delayKind}`)} ${tc.delayMs / 1000}s`;
}

/** Live remaining time for `team` (local countdown between core updates). */
export function ClockFace({ clock, team, receivedAt, onExpire }: { clock: ClockView; team: number; receivedAt: number; onExpire: () => void }) {
  const running = clock.running === team;
  const [now, setNow] = useState(() => performance.now());
  const fired = useRef(false);
  useEffect(() => {
    fired.current = false;
    if (!running) return;
    const h = window.setInterval(() => setNow(performance.now()), 100);
    return () => window.clearInterval(h);
  }, [running, receivedAt]);
  const left = clock.remaining[team] - (running ? Math.max(0, now - receivedAt) : 0);
  useEffect(() => {
    if (running && left <= 0 && !fired.current) {
      fired.current = true;
      onExpire();
    }
  }, [running, left, onExpire]);
  const low = left < Math.max(10_000, clock.tc.initialMs * 0.1);
  return (
    <span className={`clock${running ? " on" : ""}${low ? " low" : ""}`} role="timer" aria-label={t("clock.aria", { time: formatClock(left) })}>
      {formatClock(left)}
    </span>
  );
}

type Preset = [string, TimeControl];

/** Untimed, presets, or a custom control. `twoTeams` gates availability. */
export function TimeControlPicker({ value, onChange, twoTeams }: { value: TimeControl | null; onChange: (tc: TimeControl | null) => void; twoTeams: boolean }) {
  const [presets, setPresets] = useState<Preset[]>([]);
  const [custom, setCustom] = useState(false);
  useEffect(() => { api.timePresets().then(setPresets).catch(() => undefined); }, []);
  const same = (a: TimeControl, b: TimeControl) => a.initialMs === b.initialMs && a.incrementMs === b.incrementMs && a.delayMs === b.delayMs && a.delayKind === b.delayKind;
  const isPreset = !!value && presets.some(([, p]) => same(p, value));
  const showCustom = custom || (!!value && !isPreset);
  const cur: TimeControl = value ?? { initialMs: 300_000, incrementMs: 0, delayMs: 0, delayKind: "none" };
  const set = (x: Partial<TimeControl>) => onChange({ ...cur, ...x });
  if (!twoTeams) return <p className="hint">{t("clock.twoOnly")}</p>;
  return (
    <div className="stack tight">
      <div className="chips" role="radiogroup" aria-label={t("clock.title")}>
        <button className="chip" role="radio" aria-checked={!value} onClick={() => { setCustom(false); onChange(null); }}>{t("clock.untimed")}</button>
        {presets.map(([id, p]) => (
          <button key={id} className="chip" role="radio" aria-checked={!!value && same(p, value) && !custom} title={t(`clock.preset.${id}`)}
            onClick={() => { setCustom(false); onChange(p); }}><Timer size={13} /> {tcLabel(p)}</button>
        ))}
        <button className="chip" role="radio" aria-checked={showCustom} onClick={() => { setCustom(true); onChange(cur); }}>{t("clock.custom")}</button>
      </div>
      {showCustom && (
        <div className="row wrap" style={{ gap: "var(--sp-3)" }}>
          <label>{t("clock.minutes")}<input type="number" min={0.5} max={600} step={0.5} value={cur.initialMs / 60_000} onChange={(e) => set({ initialMs: Math.round(Math.max(0.5, +e.target.value || 0.5) * 60_000) })} style={{ width: 90 }} /></label>
          <label>{t("clock.increment")}<input type="number" min={0} max={600} value={cur.incrementMs / 1000} onChange={(e) => set({ incrementMs: Math.max(0, +e.target.value || 0) * 1000 })} style={{ width: 90 }} /></label>
          <label>{t("clock.delayKind")}
            <select value={cur.delayKind} onChange={(e) => set({ delayKind: e.target.value as DelayKind, delayMs: e.target.value === "none" ? 0 : cur.delayMs || 2000 })}>
              <option value="none">{t("clock.delay.none")}</option>
              <option value="simple">{t("clock.delay.simple")}</option>
              <option value="bronstein">{t("clock.delay.bronstein")}</option>
            </select>
          </label>
          {cur.delayKind !== "none" && <label>{t("clock.delaySeconds")}<input type="number" min={0} max={600} value={cur.delayMs / 1000} onChange={(e) => set({ delayMs: Math.max(0, +e.target.value || 0) * 1000 })} style={{ width: 90 }} /></label>}
        </div>
      )}
      <p className="hint">{t("clock.hint")}</p>
    </div>
  );
}
