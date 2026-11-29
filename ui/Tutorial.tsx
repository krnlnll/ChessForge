// First-run guided tour: dims and blurs everything except the current target.
// Four shade panels surround a cutout; only the cutout (the real element) and
// the tooltip receive input, so a wrong tap does nothing.
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { t } from "./i18n";

export const TOUR_KEY = "chessforge.tutorial.v1";
const EVENT = "chessforge-tour";

/** Components report user actions; the tour advances when one matches the current step. */
export function tourSignal(name: string) {
  window.dispatchEvent(new CustomEvent(EVENT, { detail: name }));
}

/** `key` names the title/text strings: tour.<key>.title and tour.<key>.text. */
export interface TourStep { target: string; key: string; event: string | null }

export const STEPS: TourStep[] = [
  { target: "board", key: "move", event: "move" },
  { target: "analyze", key: "analyze", event: "analyze" },
  { target: "evalboard", key: "overlay", event: null },
  { target: "rail-play", key: "play", event: "drawer:play" },
  { target: "seat-1", key: "seat", event: "seat" },
  { target: "rail-themes", key: "themes", event: "drawer:themes" },
  { target: "piece-sets", key: "pieces", event: "pieceset" },
  { target: "open-settings", key: "settings", event: "drawer:settings" },
];

interface Rect { top: number; left: number; width: number; height: number }
const PAD = 8;

export function Tutorial({ onDone }: { onDone: () => void }) {
  const [i, setI] = useState(0);
  const [r, setR] = useState<Rect | null>(null);
  const tipRef = useRef<HTMLDivElement>(null);
  const [tipPos, setTipPos] = useState({ top: 0, left: 0 });
  const step = STEPS[i];

  const finish = useCallback(() => {
    localStorage.setItem(TOUR_KEY, "done");
    onDone();
  }, [onDone]);
  const next = useCallback(() => (i + 1 >= STEPS.length ? finish() : setI(i + 1)), [i, finish]);

  // Measure the target; re-measure on DOM, size, scroll and transition changes (no polling loop).
  useLayoutEffect(() => {
    let frame = 0;
    let scrolled = false;
    const measure = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const el = document.querySelector<HTMLElement>(`[data-tour="${step.target}"]`);
        if (!el) return setR(null);
        const b = el.getBoundingClientRect();
        if (b.width === 0 && b.height === 0) return setR(null);
        if (!scrolled && (b.top < 0 || b.bottom > window.innerHeight - 80)) {
          scrolled = true;
          el.scrollIntoView({ block: "center" });
        }
        // Whole pixels: fractional edges leave hairline seams between the shade panels.
        const top = Math.floor(b.top - PAD), left = Math.floor(b.left - PAD);
        const n = { top, left, width: Math.ceil(b.right + PAD) - left, height: Math.ceil(b.bottom + PAD) - top };
        setR((o) => (o && o.top === n.top && o.left === n.left && o.width === n.width && o.height === n.height ? o : n));
      });
    };
    measure();
    const mo = new MutationObserver(measure);
    mo.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["class", "style", "aria-pressed"] });
    const ro = new ResizeObserver(measure);
    ro.observe(document.body);
    window.addEventListener("resize", measure);
    document.addEventListener("transitionend", measure, true);
    document.addEventListener("scroll", measure, true);
    return () => {
      cancelAnimationFrame(frame);
      mo.disconnect();
      ro.disconnect();
      window.removeEventListener("resize", measure);
      document.removeEventListener("transitionend", measure, true);
      document.removeEventListener("scroll", measure, true);
    };
  }, [step.target]);

  // Advance on the matching user action.
  useEffect(() => {
    const on = (e: Event) => {
      if (step.event && (e as CustomEvent<string>).detail === step.event) next();
    };
    window.addEventListener(EVENT, on);
    return () => window.removeEventListener(EVENT, on);
  }, [step.event, next]);

  // Keyboard: Esc skips; focus may not leave the target or the tooltip.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        e.preventDefault();
        finish();
      }
    };
    const onFocus = (e: FocusEvent) => {
      const el = document.querySelector<HTMLElement>(`[data-tour="${step.target}"]`);
      const t = e.target as Node;
      if (tipRef.current?.contains(t) || el?.contains(t)) return;
      const first = el?.matches("button, [tabindex], input, select") ? el : el?.querySelector<HTMLElement>("button, [tabindex], input, select");
      (first ?? tipRef.current?.querySelector<HTMLElement>("button"))?.focus({ preventScroll: true });
    };
    window.addEventListener("keydown", onKey, true);
    document.addEventListener("focusin", onFocus);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      document.removeEventListener("focusin", onFocus);
    };
  }, [step.target, finish]);

  useEffect(() => {
    tipRef.current?.querySelector<HTMLElement>(".tour-primary, .tour-skip")?.focus({ preventScroll: true });
  }, [i]);

  // Tooltip placement: below, above, right or left of the cutout, clamped to the viewport.
  useLayoutEffect(() => {
    const tw = 320;
    const th = tipRef.current?.offsetHeight ?? 180;
    const vw = window.innerWidth, vh = window.innerHeight, m = 16;
    if (!r) return setTipPos({ top: vh / 2 - th / 2, left: vw / 2 - tw / 2 });
    const clampX = (x: number) => Math.min(Math.max(x, m), vw - tw - m);
    const clampY = (y: number) => Math.min(Math.max(y, m), vh - th - m);
    if (r.top + r.height + th + m < vh) return setTipPos({ top: r.top + r.height + 12, left: clampX(r.left + r.width / 2 - tw / 2) });
    if (r.top - th - m > 0) return setTipPos({ top: r.top - th - 12, left: clampX(r.left + r.width / 2 - tw / 2) });
    if (r.left + r.width + tw + m < vw) return setTipPos({ top: clampY(r.top + r.height / 2 - th / 2), left: r.left + r.width + 12 });
    setTipPos({ top: clampY(r.top + r.height / 2 - th / 2), left: Math.max(m, r.left - tw - 12) });
  }, [r, i]);

  const vw = typeof window !== "undefined" ? window.innerWidth : 0;
  const vh = typeof window !== "undefined" ? window.innerHeight : 0;
  const c = r ?? { top: vh / 2, left: vw / 2, width: 0, height: 0 };
  const bottom = c.top + c.height;
  const right = c.left + c.width;

  return (
    <div className="tour" aria-live="polite">
      <div className="tour-shade" style={{ top: 0, left: 0, width: "100vw", height: Math.max(0, c.top) }} />
      <div className="tour-shade" style={{ top: bottom, left: 0, width: "100vw", height: Math.max(0, vh - bottom) }} />
      <div className="tour-shade" style={{ top: c.top, left: 0, width: Math.max(0, c.left), height: c.height }} />
      <div className="tour-shade" style={{ top: c.top, left: right, width: Math.max(0, vw - right), height: c.height }} />
      {r && <div className="tour-ring" style={{ top: c.top, left: c.left, width: c.width, height: c.height }} />}
      <div ref={tipRef} className="tour-tip" role="dialog" aria-labelledby="tour-title" style={tipPos}>
        <div className="tour-steps" aria-hidden>{STEPS.map((_, k) => <i key={k} className={k <= i ? "on" : ""} />)}</div>
        <div className="row between">
          <span className="eyebrow">{t("tour.step", { n: i + 1, total: STEPS.length })}</span>
          <button className="btn small ghost tour-skip" onClick={finish}>{t("tour.skip")}</button>
        </div>
        <h3 id="tour-title">{t(`tour.${step.key}.title`)}</h3>
        <p>{t(`tour.${step.key}.text`)}</p>
        {!r && <p className="hint">{t("tour.waiting")}</p>}
        {step.event === null && <button className="btn primary tour-primary" onClick={next}>{t("tour.gotIt")}</button>}
      </div>
    </div>
  );
}
