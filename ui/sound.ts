// Move sounds synthesised with Web Audio (no audio files, nothing to license).
// Each theme may pick a profile through the `--sound-profile` CSS variable
// (mod themes too); the user can override it in Settings.
let ctx: AudioContext | null = null;

export const SOUND_PROFILES = ["soft", "wood", "retro", "chime"] as const;
export type SoundProfile = (typeof SOUND_PROFILES)[number];

interface Voice { type: OscillatorType; f0: number; f1: number; gain: number; dur: number }
const VOICES: Record<SoundProfile, { move: Voice; capture: Voice }> = {
  soft: { move: { type: "triangle", f0: 330, f1: 190, gain: 0.14, dur: 0.1 }, capture: { type: "triangle", f0: 220, f1: 110, gain: 0.22, dur: 0.16 } },
  wood: { move: { type: "sine", f0: 520, f1: 260, gain: 0.2, dur: 0.06 }, capture: { type: "sine", f0: 380, f1: 150, gain: 0.28, dur: 0.1 } },
  retro: { move: { type: "square", f0: 660, f1: 660, gain: 0.05, dur: 0.07 }, capture: { type: "square", f0: 440, f1: 220, gain: 0.07, dur: 0.14 } },
  chime: { move: { type: "sine", f0: 880, f1: 870, gain: 0.1, dur: 0.25 }, capture: { type: "sine", f0: 660, f1: 655, gain: 0.14, dur: 0.35 } },
};

/** The profile chosen by the active theme (falls back to "soft"). */
export function themeProfile(): SoundProfile {
  const v = getComputedStyle(document.documentElement).getPropertyValue("--sound-profile").trim().replace(/"/g, "");
  return (SOUND_PROFILES as readonly string[]).includes(v) ? (v as SoundProfile) : "soft";
}

export function playMoveSound(capture: boolean, profile: SoundProfile = themeProfile()) {
  ctx ??= new AudioContext();
  const v = VOICES[profile][capture ? "capture" : "move"];
  const t = ctx.currentTime;
  const osc = ctx.createOscillator();
  const gain = ctx.createGain();
  osc.type = v.type;
  osc.frequency.setValueAtTime(v.f0, t);
  osc.frequency.exponentialRampToValueAtTime(Math.max(1, v.f1), t + v.dur * 0.9);
  gain.gain.setValueAtTime(0.0001, t);
  gain.gain.exponentialRampToValueAtTime(v.gain, t + 0.008);
  gain.gain.exponentialRampToValueAtTime(0.0001, t + v.dur);
  osc.connect(gain).connect(ctx.destination);
  osc.start(t);
  osc.stop(t + v.dur + 0.05);
}
