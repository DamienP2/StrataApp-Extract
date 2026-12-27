// Le temps réel (WebSocket `/api/live`) : la liste, les profils et les serveurs à chaque
// changement, l'avancement tant que ça bouge. Reconnecté tout seul.
import { create } from 'zustand';
import type { Group, Profile, Server, Video } from './types';

interface Live {
  connected: boolean;
  loaded: boolean;
  videos: Video[];
  profiles: Profile[];
  servers: Server[];
  groups: Group[];
  full: boolean;
  /** Par vidéo : la part faite (0 à 1), le débit (octets par seconde). */
  run: Record<string, [number, number]>;
}

export const useLive = create<Live>(() => ({ connected: false, loaded: false, videos: [], profiles: [], servers: [], groups: [], full: false, run: {} }));

let started = false;

export function connect() {
  if (started) return;
  started = true;
  const open = () => {
    const ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/live`);
    ws.onopen = () => useLive.setState({ connected: true });
    ws.onmessage = (e) => {
      const m = JSON.parse(e.data as string);
      if (m.t === 'run') useLive.setState({ run: m.p });
      else if (m.t === 'all') useLive.setState({ videos: m.videos, full: m.full, loaded: true, ...(m.core ? { profiles: m.profiles, servers: m.servers, groups: m.groups } : {}) });
    };
    ws.onclose = () => {
      useLive.setState({ connected: false });
      setTimeout(open, 1000);
    };
  };
  open();
}
