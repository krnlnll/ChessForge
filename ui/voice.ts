// Voice chat between the two players of a LAN game. WebRTC with no STUN/TURN
// servers: only local addresses, the audio goes straight between the two
// computers. The app's LAN link only carries the set-up messages (offer,
// answer, ice, hangup). Off until a player starts it; the other must accept.
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";

export type VoiceState = "off" | "calling" | "incoming" | "on";

export class VoiceLink {
  private pc: RTCPeerConnection | null = null;
  private mic: MediaStream | null = null;
  private pendingOffer: RTCSessionDescriptionInit | null = null;
  private early: RTCIceCandidateInit[] = [];
  private audio = new Audio();
  private unlisten: Promise<() => void>;
  muted = false;

  constructor(private onState: (s: VoiceState) => void, private onError: (e: unknown) => void) {
    this.audio.autoplay = true;
    this.unlisten = listen<{ kind: string; data: string }>("lan-signal", (e) => void this.signal(e.payload.kind, e.payload.data));
  }

  private async open(): Promise<RTCPeerConnection> {
    const pc = new RTCPeerConnection({ iceServers: [] });
    this.mic = await navigator.mediaDevices.getUserMedia({ audio: { echoCancellation: true, noiseSuppression: true } });
    this.mic.getTracks().forEach((tr) => pc.addTrack(tr, this.mic!));
    pc.onicecandidate = (ev) => { if (ev.candidate) void api.lanSignal("ice", JSON.stringify(ev.candidate.toJSON())).catch(() => undefined); };
    pc.ontrack = (ev) => { this.audio.srcObject = ev.streams[0]; };
    pc.onconnectionstatechange = () => {
      if (pc.connectionState === "connected") this.onState("on");
      if (pc.connectionState === "failed" || pc.connectionState === "closed") this.close(false);
    };
    this.pc = pc;
    return pc;
  }

  async call() {
    try {
      const pc = await this.open();
      const offer = await pc.createOffer();
      await pc.setLocalDescription(offer);
      await api.lanSignal("offer", JSON.stringify(offer));
      this.onState("calling");
    } catch (e) { this.close(false); this.onError(e); }
  }

  async accept() {
    if (!this.pendingOffer) return;
    try {
      const pc = await this.open();
      await pc.setRemoteDescription(this.pendingOffer);
      for (const c of this.early) await pc.addIceCandidate(c);
      this.early = [];
      const answer = await pc.createAnswer();
      await pc.setLocalDescription(answer);
      await api.lanSignal("answer", JSON.stringify(answer));
      this.pendingOffer = null;
      this.onState("calling");
    } catch (e) { this.close(true); this.onError(e); }
  }

  private async signal(kind: string, data: string) {
    try {
      if (kind === "hangup") return this.close(false);
      const body = JSON.parse(data);
      if (kind === "offer" && !this.pc) { this.pendingOffer = body; this.onState("incoming"); }
      else if (kind === "answer" && this.pc) await this.pc.setRemoteDescription(body);
      else if (kind === "ice") {
        if (this.pc?.remoteDescription) await this.pc.addIceCandidate(body);
        else if (this.early.length < 64) this.early.push(body);
      }
    } catch (e) { this.onError(e); }
  }

  setMuted(m: boolean) {
    this.muted = m;
    this.mic?.getAudioTracks().forEach((tr) => { tr.enabled = !m; });
  }

  close(tell = true) {
    if (tell && (this.pc || this.pendingOffer)) void api.lanSignal("hangup", "{}").catch(() => undefined);
    this.pc?.close();
    this.pc = null;
    this.mic?.getTracks().forEach((tr) => tr.stop());
    this.mic = null;
    this.pendingOffer = null;
    this.early = [];
    this.audio.srcObject = null;
    this.onState("off");
  }

  dispose() {
    this.close(true);
    void this.unlisten.then((f) => f());
  }
}

export const EMOTES: Record<string, string> = {
  gg: "🤝", wow: "😮", oops: "😅", think: "🤔", laugh: "😂", fire: "🔥", clap: "👏", hello: "👋", thanks: "🙏", sad: "😢",
};
