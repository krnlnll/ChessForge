// Small shared UI primitives: drawer, modal, accordion, pick cards, toasts.
import { useEffect, useRef, type ReactNode } from "react";
import { Check, ChevronDown, X } from "lucide-react";
import { t } from "./i18n";

export function Drawer({ open, title, eyebrow, wide, onClose, children }: {
  open: boolean; title: string; eyebrow?: string; wide?: boolean; onClose: () => void; children: ReactNode;
}) {
  const ref = useRef<HTMLElement>(null);
  const back = useRef<Element | null>(null);
  useEffect(() => {
    if (open) {
      back.current = document.activeElement;
      // Focus after the slide starts so the browser doesn't scroll the off-screen panel.
      const t = window.setTimeout(() => ref.current?.querySelector<HTMLElement>(".drawer-close")?.focus({ preventScroll: true }), 60);
      return () => window.clearTimeout(t);
    }
    if (back.current instanceof HTMLElement) back.current.focus();
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape") onClose(); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);
  return (
    <>
      <div className={`scrim${open ? " open" : ""}`} onClick={onClose} aria-hidden />
      <aside ref={ref} className={`drawer${wide ? " wide" : ""}${open ? " open" : ""}`} role="dialog" aria-modal="false" aria-label={title} aria-hidden={!open}>
        <header className="drawer-head">
          <div className="stack tight">
            {eyebrow && <p className="eyebrow">{eyebrow}</p>}
            <h2>{title}</h2>
          </div>
          <button className="btn icon ghost drawer-close" onClick={onClose} aria-label={t("common.closePanel")}><X size={18} /></button>
        </header>
        <div className="drawer-body">{children}</div>
      </aside>
    </>
  );
}

export function Modal({ labelledBy, children }: { labelledBy: string; children: ReactNode }) {
  return (
    <div className="modal-back">
      <div className="modal" role="dialog" aria-modal="true" aria-labelledby={labelledBy}>{children}</div>
    </div>
  );
}

export function Accordion({ title, open, onToggle, children, id }: { title: string; open: boolean; onToggle: () => void; children: ReactNode; id: string }) {
  return (
    <section className={`acc${open ? " open" : ""}`} id={id}>
      <button className="acc-head" aria-expanded={open} aria-controls={`${id}-body`} onClick={onToggle}>
        {title} <ChevronDown size={18} />
      </button>
      <div className="acc-body" id={`${id}-body`}>
        <div className="acc-inner" inert={!open}>{children}</div>
      </div>
    </section>
  );
}

export function Pick({ selected, title, sub, preview, onClick, wide, label }: {
  selected: boolean; title: string; sub?: string; preview?: ReactNode; onClick: () => void; wide?: boolean; label?: string;
}) {
  return (
    <button className={`pick${wide ? " wide" : ""}`} aria-pressed={selected} onClick={onClick} aria-label={label}>
      {preview !== undefined && (
        <div className="pick-preview">
          {preview}
          {selected && <span className="pick-check"><Check size={13} strokeWidth={3} /></span>}
        </div>
      )}
      <span className="pick-title">{title}</span>
      {sub && <span className="pick-sub">{sub}</span>}
    </button>
  );
}

export function Slider({ label, min, max, step = 1, value, onChange, format }: {
  label: string; min: number; max: number; step?: number; value: number; onChange: (v: number) => void; format?: (v: number) => string;
}) {
  return (
    <label className="slider">
      <span>{label}</span>
      <input type="range" min={min} max={max} step={step} value={value} onChange={(e) => onChange(+e.target.value)} aria-label={label} />
      <span className="val">{format ? format(value) : value}</span>
    </label>
  );
}

export function Toggle({ label, checked, onChange, hint }: { label: string; checked: boolean; onChange: (v: boolean) => void; hint?: string }) {
  return (
    <label className="check" title={hint}>
      <input type="checkbox" role="switch" checked={checked} onChange={(e) => onChange(e.target.checked)} /> {label}
    </label>
  );
}

export interface ToastMsg { id: number; text: string; kind: "info" | "error" }

export function Toasts({ items, onClose }: { items: ToastMsg[]; onClose: (id: number) => void }) {
  return (
    <div className="toasts" aria-live="polite">
      {items.map((m) => <ToastItem key={m.id} msg={m} onClose={onClose} />)}
    </div>
  );
}

function ToastItem({ msg, onClose }: { msg: ToastMsg; onClose: (id: number) => void }) {
  useEffect(() => {
    if (msg.kind === "error") return;
    const h = window.setTimeout(() => onClose(msg.id), 3500);
    return () => window.clearTimeout(h);
  }, [msg, onClose]);
  return (
    <div className={`toast ${msg.kind}`} role={msg.kind === "error" ? "alert" : "status"}>
      <span className="grow">{msg.text}</span>
      <button className="btn icon small ghost" onClick={() => onClose(msg.id)} aria-label={t("common.dismiss")}><X size={16} /></button>
    </div>
  );
}
