// Export the current game as a still image (PNG) or an animated GIF. Frames
// come from the core (`game_frames`); this only draws them. GIF encoding uses
// the MIT-licensed `gifenc` package (see CREDITS.md).
import { GIFEncoder, applyPalette, quantize } from "gifenc";
import type { Frames, PieceView } from "./api";
import { outlineFor } from "./geometry";

const css = (name: string, fallback: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;

/** Make piece SVG self-contained: resolve currentColor and CSS variables. */
function standalone(svg: string, color: string): string {
  const outline = outlineFor(color);
  let s = svg.replace(/currentColor/g, color).replace(/var\((--[\w-]+)(?:\s*,\s*([^)]+))?\)/g, (_, name: string, fb?: string) =>
    name === "--pc-outline" ? outline : css(name, (fb ?? "#000").trim()));
  if (!/\swidth=/.test(s.slice(0, s.indexOf(">")))) s = s.replace("<svg", '<svg width="100" height="100"');
  return s;
}

const images = new Map<string, Promise<HTMLImageElement>>();
function load(svg: string): Promise<HTMLImageElement> {
  let p = images.get(svg);
  if (!p) {
    p = new Promise((res, rej) => {
      const img = new Image();
      img.onload = () => res(img);
      img.onerror = () => rej(new Error("piece art could not be drawn"));
      img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
    });
    images.set(svg, p);
  }
  return p;
}

async function draw(ctx: CanvasRenderingContext2D, f: Frames, k: number, size: number, art: (p: PieceView | undefined) => string | null, pieces: Map<string, PieceView>) {
  const sq = size / Math.max(f.width, f.height);
  const light = css("--sq-light", "#e6e6e6"), dark = css("--sq-dark", "#a3a3a3"), frame = css("--sq-border", "#3d3d3d"), hl = css("--hl-last", "rgba(255,214,10,.34)");
  ctx.fillStyle = frame;
  ctx.fillRect(0, 0, size, size);
  const at = (c: number): [number, number] => [(c % f.width) * sq, (f.height - 1 - Math.floor(c / f.width)) * sq];
  f.active.forEach((on, c) => {
    if (!on) return;
    const [x, y] = at(c);
    ctx.fillStyle = (c % f.width + Math.floor(c / f.width)) % 2 ? light : dark;
    ctx.fillRect(x, y, sq, sq);
  });
  const last = f.last[k];
  if (last) {
    ctx.fillStyle = hl;
    for (const c of last) if (c < f.active.length) { const [x, y] = at(c); ctx.fillRect(x, y, sq, sq); }
  }
  for (const [c, cell] of f.frames[k].entries()) {
    if (!cell) continue;
    const markup = art(pieces.get(cell.piece));
    const color = f.teams[cell.team]?.color ?? "#888";
    const [x, y] = at(c);
    if (markup) {
      ctx.drawImage(await load(standalone(markup, color)), x + sq * 0.04, y + sq * 0.04, sq * 0.92, sq * 0.92);
    } else {
      ctx.fillStyle = color;
      ctx.font = `bold ${sq * 0.6}px sans-serif`;
      ctx.textAlign = "center";
      ctx.fillText(pieces.get(cell.piece)?.symbol ?? "?", x + sq / 2, y + sq * 0.72);
    }
  }
}

export async function exportPng(f: Frames, ply: number, art: (p: PieceView | undefined) => string | null, pieces: Map<string, PieceView>): Promise<Uint8Array> {
  const size = 720;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d")!;
  await draw(ctx, f, Math.min(ply, f.frames.length - 1), size, art, pieces);
  const blob = await new Promise<Blob>((res, rej) => canvas.toBlob((b) => (b ? res(b) : rej(new Error("PNG encoding failed"))), "image/png"));
  return new Uint8Array(await blob.arrayBuffer());
}

export async function exportGif(f: Frames, art: (p: PieceView | undefined) => string | null, pieces: Map<string, PieceView>, onProgress?: (done: number, total: number) => void): Promise<Uint8Array> {
  const size = 360;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  const gif = GIFEncoder();
  for (let k = 0; k < f.frames.length; k++) {
    await draw(ctx, f, k, size, art, pieces);
    const { data } = ctx.getImageData(0, 0, size, size);
    const palette = quantize(data, 128);
    const index = applyPalette(data, palette);
    // Hold the first and last positions a little longer.
    const delay = k === 0 || k === f.frames.length - 1 ? 1500 : 700;
    gif.writeFrame(index, size, size, { palette, delay });
    onProgress?.(k + 1, f.frames.length);
  }
  gif.finish();
  return gif.bytes();
}

/** The video format this computer can record: MP4 when the system has an encoder, else WebM. */
const VIDEO_SIZE = 720;
let probed: Promise<{ mime: string; ext: "mp4" | "webm" } | null> | null = null;

/** Record a short test clip: some encoders accept a format and then give no data (seen with MP4 above ~600 px in WebView2). */
async function records(mime: string): Promise<boolean> {
  const c = document.createElement("canvas");
  c.width = c.height = VIDEO_SIZE;
  const x = c.getContext("2d")!;
  const stream = c.captureStream(30);
  const rec = new MediaRecorder(stream, { mimeType: mime });
  let bytes = 0;
  rec.ondataavailable = (e) => { bytes += e.data.size; };
  const stopped = new Promise<void>((res) => { rec.onstop = () => res(); });
  rec.start(100);
  for (let i = 0; i < 4; i++) {
    x.fillStyle = i % 2 ? "#222" : "#ddd";
    x.fillRect(0, 0, VIDEO_SIZE, VIDEO_SIZE);
    await new Promise((res) => setTimeout(res, 80));
  }
  rec.stop();
  await stopped;
  stream.getTracks().forEach((tr) => tr.stop());
  return bytes > 0;
}

/** The first video format this computer really records (MP4 first, then WebM); probed once. */
export function videoType(): Promise<{ mime: string; ext: "mp4" | "webm" } | null> {
  probed ??= (async () => {
    if (typeof MediaRecorder === "undefined") return null;
    for (const [mime, ext] of [["video/mp4;codecs=avc1.42E01E", "mp4"], ["video/mp4", "mp4"], ["video/webm;codecs=vp9", "webm"], ["video/webm", "webm"]] as const) {
      if (MediaRecorder.isTypeSupported(mime) && (await records(mime).catch(() => false))) return { mime, ext };
    }
    return null;
  })();
  return probed;
}

/**
 * Record the game as a video, in real time (about `msPerMove` per move), with
 * the browser engine's own encoder (no download, nothing bundled).
 */
export async function exportVideo(f: Frames, art: (p: PieceView | undefined) => string | null, pieces: Map<string, PieceView>, msPerMove = 900, onProgress?: (done: number, total: number) => void): Promise<Uint8Array> {
  const type = await videoType();
  if (!type) throw new Error("this system cannot record video");
  const size = VIDEO_SIZE;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d")!;
  await draw(ctx, f, 0, size, art, pieces);
  const stream = canvas.captureStream(30);
  const rec = new MediaRecorder(stream, { mimeType: type.mime, videoBitsPerSecond: 2_500_000 });
  const chunks: Blob[] = [];
  rec.ondataavailable = (e) => { if (e.data.size) chunks.push(e.data); };
  const stopped = new Promise<void>((res) => { rec.onstop = () => res(); });
  const wait = (ms: number) => new Promise((res) => setTimeout(res, ms));
  rec.start(1000);
  for (let k = 0; k < f.frames.length; k++) {
    await draw(ctx, f, k, size, art, pieces);
    onProgress?.(k + 1, f.frames.length);
    await wait(k === 0 || k === f.frames.length - 1 ? msPerMove * 2 : msPerMove);
  }
  rec.stop();
  await stopped;
  stream.getTracks().forEach((tr) => tr.stop());
  if (!chunks.length) throw new Error("the video encoder produced no data");
  return new Uint8Array(await new Blob(chunks, { type: type.mime }).arrayBuffer());
}
