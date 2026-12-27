// Le son d'un lecteur, comme dans LiveCut : la <video> passe par Web Audio, pour ses vumètres
// (avant le volume) et son volume, gardé d'une fois sur l'autre.
import { useEffect, useRef, useState, type RefObject } from 'react';

export class AudioOut {
  private readonly ctx = new AudioContext();
  private readonly volume = this.ctx.createGain();
  private readonly meters: AnalyserNode[];
  private readonly data = new Float32Array(2048);

  constructor(media: HTMLMediaElement, gain: number) {
    this.volume.gain.value = gain;
    const src = this.ctx.createMediaElementSource(media);
    // Un son mono compte sur les deux voies.
    const bus = this.ctx.createGain();
    bus.channelCount = 2;
    bus.channelCountMode = 'explicit';
    const split = this.ctx.createChannelSplitter(2);
    this.meters = [0, 1].map((i) => {
      const a = this.ctx.createAnalyser();
      a.fftSize = 2048;
      split.connect(a, i);
      return a;
    });
    src.connect(bus).connect(split);
    bus.connect(this.volume).connect(this.ctx.destination);
  }

  resume() {
    if (this.ctx.state === 'suspended') void this.ctx.resume();
  }

  set(volume: number, muted: boolean) {
    this.volume.gain.setTargetAtTime(muted ? 0 : volume * volume, this.ctx.currentTime, 0.015);
  }

  /** La crête de chaque voie, de 0 à 1. */
  peaks(): [number, number] {
    return this.meters.map((a) => {
      a.getFloatTimeDomainData(this.data);
      return this.data.reduce((p, v) => Math.max(p, Math.abs(v)), 0);
    }) as [number, number];
  }

  close() {
    void this.ctx.close();
  }
}

const KEY = 'extract.sound';

export function useAudioOut(video: RefObject<HTMLVideoElement | null>) {
  const [out, setOut] = useState<AudioOut | null>(null);
  const [{ volume, muted }, setSound] = useState<{ volume: number; muted: boolean }>(() => {
    try {
      return { volume: 0.8, muted: false, ...(JSON.parse(localStorage.getItem(KEY) ?? '{}') as object) };
    } catch {
      return { volume: 0.8, muted: false };
    }
  });
  const now = useRef(0);
  now.current = muted ? 0 : volume ** 2;
  useEffect(() => {
    if (!video.current) return;
    const o = new AudioOut(video.current, now.current);
    setOut(o);
    const wake = () => o.resume();
    addEventListener('pointerdown', wake, true);
    addEventListener('keydown', wake, true);
    return () => {
      removeEventListener('pointerdown', wake, true);
      removeEventListener('keydown', wake, true);
      o.close();
    };
  }, [video]);
  useEffect(() => {
    out?.set(volume, muted);
    try {
      localStorage.setItem(KEY, JSON.stringify({ volume, muted }));
    } catch {
      /* rien à garder */
    }
  }, [out, volume, muted]);
  return { out, volume, muted, setVolume: (v: number) => setSound({ volume: v, muted: false }), setMuted: (m: boolean) => setSound({ volume, muted: m }) };
}
