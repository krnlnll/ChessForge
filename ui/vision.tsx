// Position from a picture: a screenshot, a photo of a book diagram or a webcam
// frame. All local: the picture is split into 8 x 8 squares; each square is
// compared with its own border colour to see if a piece is there, the piece's
// brightness gives its colour, and its silhouette is matched against the
// silhouettes of the app's own piece set. The result is a FEN the player
// checks and fixes in the position editor before anything is played.
import { useEffect, useRef, useState } from "react";
import { api } from "./api";
import { t } from "./i18n";
import { Slider } from "./ui";

const N = 32;
type Mask = Float32Array;
const KINDS: [string, string][] = [["pawn", "p"], ["knight", "n"], ["bishop", "b"], ["rook", "r"], ["queen", "q"], ["king", "k"]];

/** A silhouette scaled to fill an N x N box (aspect kept, centred at the bottom). */
function normalise(on: (x: number, y: number) => boolean, w: number, h: number): Mask | null {
  let x0 = w, y0 = h, x1 = -1, y1 = -1;
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) if (on(x, y)) { x0 = Math.min(x0, x); y0 = Math.min(y0, y); x1 = Math.max(x1, x); y1 = Math.max(y1, y); }
  if (x1 < 0) return null;
  const bw = x1 - x0 + 1, bh = y1 - y0 + 1, s = Math.max(bw, bh);
  const m = new Float32Array(N * N);
  const ox = (s - bw) / 2, oy = s - bh;
  for (let j = 0; j < N; j++) for (let i = 0; i < N; i++) {
    const x = Math.floor(x0 - ox + ((i + 0.5) * s) / N), y = Math.floor(y0 - oy + ((j + 0.5) * s) / N);
    m[j * N + i] = x >= x0 && x <= x1 && y >= y0 && y <= y1 && on(x, y) ? 1 : 0;
  }
  return m;
}

/** Overlap of two silhouettes (intersection over union). */
export function iou(a: Mask, b: Mask): number {
  let both = 0, any = 0;
  for (let i = 0; i < a.length; i++) { both += Math.min(a[i], b[i]); any += Math.max(a[i], b[i]); }
  return any ? both / any : 0;
}

/** Silhouettes of the current piece set, drawn once. */
async function templates(art: (id: string) => string | null): Promise<[string, Mask][]> {
  const out: [string, Mask][] = [];
  for (const [id, letter] of KINDS) {
    const svg = art(id);
    if (!svg) continue;
    const solid = svg.replace(/currentColor/g, "#000").replace(/var\(--pc-outline[^)]*\)/g, "#000").replace(/var\([^)]*\)/g, "#000");
    const img = await new Promise<HTMLImageElement>((res, rej) => {
      const im = new Image();
      im.onload = () => res(im);
      im.onerror = () => rej(new Error("piece art could not be drawn"));
      im.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(solid.includes(" width=") ? solid : solid.replace("<svg", '<svg width="100" height="100"'))}`;
    });
    const c = document.createElement("canvas");
    c.width = c.height = 64;
    const ctx = c.getContext("2d")!;
    ctx.drawImage(img, 0, 0, 64, 64);
    const d = ctx.getImageData(0, 0, 64, 64).data;
    const m = normalise((x, y) => d[(y * 64 + x) * 4 + 3] > 100, 64, 64);
    if (m) out.push([letter, m]);
  }
  return out;
}

export interface Seen { fen: string; sure: number }

/**
 * Read an 8 x 8 board from `img` inside the square (x, y, size), in source pixels.
 * `whiteBottom` = white plays up the picture.
 */
export async function readBoard(img: CanvasImageSource, x: number, y: number, size: number, whiteBottom: boolean, art: (id: string) => string | null): Promise<Seen> {
  const S = 512, cell = S / 8;
  const c = document.createElement("canvas");
  c.width = c.height = S;
  const ctx = c.getContext("2d", { willReadFrequently: true })!;
  ctx.drawImage(img, x, y, size, size, 0, 0, S, S);
  const data = ctx.getImageData(0, 0, S, S).data;
  const px = (u: number, v: number) => { const k = (v * S + u) * 4; return [data[k], data[k + 1], data[k + 2]]; };
  const lum = (p: number[]) => 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2];
  const tpl = await templates(art);
  const rows: string[][] = [];
  let sure = 0, pieces = 0;
  for (let r = 0; r < 8; r++) {
    const row: string[] = [];
    for (let f = 0; f < 8; f++) {
      const u0 = Math.round(f * cell), v0 = Math.round(r * cell), n = Math.round(cell);
      // Square colour: the median brightness of a thin ring just inside the edge.
      const ring: number[][] = [];
      const m = Math.max(2, Math.round(n * 0.06));
      for (let i = m; i < n - m; i += 2) ring.push(px(u0 + i, v0 + m), px(u0 + i, v0 + n - 1 - m), px(u0 + m, v0 + i), px(u0 + n - 1 - m, v0 + i));
      ring.sort((a, b) => lum(a) - lum(b));
      const bg = ring[ring.length >> 1];
      const diff = (p: number[]) => Math.abs(p[0] - bg[0]) + Math.abs(p[1] - bg[1]) + Math.abs(p[2] - bg[2]);
      const inner = Math.round(n * 0.12);
      let fg = 0, total = 0;
      const on = (a: number, b: number) => diff(px(u0 + inner + a, v0 + inner + b)) > 90;
      const span = n - 2 * inner;
      for (let b = 0; b < span; b++) for (let a = 0; a < span; a++) {
        total++;
        const p = px(u0 + inner + a, v0 + inner + b);
        if (diff(p) > 90) fg++;
      }
      if (fg / total < 0.07) { row.push(""); continue; }
      pieces++;
      const mask = normalise(on, span, span);
      let best = "p", score = -1;
      for (const [letter, tm] of tpl) {
        const sc = mask ? iou(mask, tm) : 0;
        if (sc > score) { score = sc; best = letter; }
      }
      sure += Math.max(0, score);
      // Colour from the piece's body (lower middle of the square), not its outline:
      // a white piece on a light square differs from the square only by its outline.
      const body: number[] = [];
      for (let b = Math.round(n * 0.45); b < Math.round(n * 0.75); b++) for (let a = Math.round(n * 0.4); a < Math.round(n * 0.6); a++) body.push(lum(px(u0 + a, v0 + b)));
      body.sort((p, q) => p - q);
      const white = body[body.length >> 1] > 128;
      row.push(white ? best.toUpperCase() : best);
    }
    rows.push(row);
  }
  const ordered = whiteBottom ? rows : rows.map((r) => [...r].reverse()).reverse();
  const fen = ordered.map((r) => {
    let s = "", gap = 0;
    for (const p of r) { if (!p) gap++; else { if (gap) s += gap; gap = 0; s += p; } }
    return s + (gap ? gap : "");
  }).join("/") + " w - - 0 1";
  return { fen, sure: pieces ? sure / pieces : 0 };
}

export function VisionCard({ art, onOpen, onError }: { art: (id: string) => string | null; onOpen: (fen: string) => void; onError: (e: unknown) => void }) {
  const [src, setSrc] = useState<string | null>(null);
  const [dims, setDims] = useState<[number, number]>([0, 0]);
  const [crop, setCrop] = useState({ x: 0, y: 0, s: 100 });
  const [whiteBottom, setWhiteBottom] = useState(true);
  const [seen, setSeen] = useState<Seen | null>(null);
  const [fen, setFen] = useState("");
  const [cam, setCam] = useState<MediaStream | null>(null);
  const video = useRef<HTMLVideoElement>(null);
  const img = useRef<HTMLImageElement>(null);
  useEffect(() => () => cam?.getTracks().forEach((tr) => tr.stop()), [cam]);
  useEffect(() => { if (video.current && cam) video.current.srcObject = cam; }, [cam]);

  const take = (url: string) => { setSrc(url); setSeen(null); setFen(""); setCrop({ x: 0, y: 0, s: 100 }); };
  const side = Math.min(dims[0], dims[1]);
  const box = { x: (crop.x / 100) * (dims[0] - (side * crop.s) / 100), y: (crop.y / 100) * (dims[1] - (side * crop.s) / 100), s: (side * crop.s) / 100 };
  return (
    <div className="stack">
      <p className="hint">{t("vision.hint")}</p>
      <div className="row wrap">
        <label className="btn small">
          {t("vision.file")}
          <input type="file" accept="image/png,image/jpeg,image/webp,image/bmp" hidden onChange={(e) => {
            const f = e.target.files?.[0];
            if (!f) return;
            if (f.size > 20 * 1024 * 1024) return onError(t("vision.tooBig"));
            const r = new FileReader();
            r.onload = () => take(String(r.result));
            r.readAsDataURL(f);
          }} />
        </label>
        {!cam ? (
          <button className="btn small" onClick={async () => {
            try { setCam(await navigator.mediaDevices.getUserMedia({ video: { width: 1280, height: 720 } })); } catch (e) { onError(e); }
          }}>{t("vision.webcam")}</button>
        ) : (<>
          <button className="btn small primary" onClick={() => {
            const v = video.current;
            if (!v || !v.videoWidth) return;
            const c = document.createElement("canvas");
            c.width = v.videoWidth; c.height = v.videoHeight;
            c.getContext("2d")!.drawImage(v, 0, 0);
            take(c.toDataURL("image/png"));
            cam.getTracks().forEach((tr) => tr.stop());
            setCam(null);
          }}>{t("vision.snap")}</button>
          <button className="btn small" onClick={() => { cam.getTracks().forEach((tr) => tr.stop()); setCam(null); }}>{t("common.cancel")}</button>
        </>)}
      </div>
      {cam && <video ref={video} autoPlay muted playsInline className="vision-video" aria-label={t("vision.webcam")} />}
      {src && (
        <>
          <div className="vision-frame">
            <img ref={img} src={src} alt={t("vision.picture")} onLoad={(e) => setDims([e.currentTarget.naturalWidth, e.currentTarget.naturalHeight])} />
            {dims[0] > 0 && <div className="vision-crop" style={{ left: `${(box.x / dims[0]) * 100}%`, top: `${(box.y / dims[1]) * 100}%`, width: `${(box.s / dims[0]) * 100}%`, height: `${(box.s / dims[1]) * 100}%` }} aria-hidden />}
          </div>
          <Slider label={t("vision.size")} min={20} max={100} value={crop.s} onChange={(v) => setCrop({ ...crop, s: v })} format={(v) => `${v} %`} />
          <Slider label={t("vision.left")} min={0} max={100} value={crop.x} onChange={(v) => setCrop({ ...crop, x: v })} format={(v) => `${v} %`} />
          <Slider label={t("vision.top")} min={0} max={100} value={crop.y} onChange={(v) => setCrop({ ...crop, y: v })} format={(v) => `${v} %`} />
          <label className="row"><input type="checkbox" checked={whiteBottom} onChange={(e) => setWhiteBottom(e.target.checked)} /> {t("vision.whiteBottom")}</label>
          <button className="btn primary" disabled={!dims[0]} onClick={async () => {
            try {
              const s = await readBoard(img.current!, box.x, box.y, box.s, whiteBottom, art);
              setSeen(s); setFen(s.fen);
              void api.challengeUsed("recognize").catch(() => undefined);
            } catch (e) { onError(e); }
          }}>{t("vision.read")}</button>
        </>
      )}
      {seen && (
        <>
          <p className={`small${seen.sure < 0.5 ? " error" : " dim"}`}>{t("vision.sure", { p: Math.round(seen.sure * 100) })}</p>
          <input className="mono" value={fen} onChange={(e) => setFen(e.target.value)} aria-label={t("vision.fen")} spellCheck={false} />
          <button className="btn" onClick={() => onOpen(fen.trim())}>{t("vision.open")}</button>
        </>
      )}
    </div>
  );
}
