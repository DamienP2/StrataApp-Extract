import type { Framing, Profile } from './types';

/** « 1:08 », « 1:02:33 ». */
export function clock(s: number): string {
  const t = Math.max(0, Math.floor(s + 0.001));
  const two = (n: number) => String(n).padStart(2, '0');
  const h = Math.floor(t / 3600);
  const m = Math.floor(t / 60) % 60;
  return h ? `${h}:${two(m)}:${two(t % 60)}` : `${m}:${two(t % 60)}`;
}

export function size(b: number): string {
  if (b < 1e6) return `${Math.max(1, Math.round(b / 1e3))} Ko`;
  if (b < 1e9) return `${Math.round(b / 1e6)} Mo`;
  return `${(b / 1e9).toFixed(1).replace('.', ',')} Go`;
}

const day = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;

/** Le fuseau du serveur (celui de la page quand il n'est pas connu). */
let zone: string | undefined;

export function setZone(tz: string | null) {
  try {
    new Intl.DateTimeFormat('fr-FR', { timeZone: tz ?? undefined });
    zone = tz ?? undefined;
  } catch {
    zone = undefined;
  }
}

export const hms = (d: Date) => d.toLocaleTimeString('fr-FR', { timeZone: zone });

/** L'heure d'aujourd'hui, sinon la date. */
export function when(ms: number): string {
  const date = (d: Date) => d.toLocaleDateString('fr-FR', { day: '2-digit', month: '2-digit', timeZone: zone });
  const d = new Date(ms);
  if (date(d) !== date(new Date())) return date(d);
  return d.toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit', timeZone: zone });
}

/** Le dossier proposé. */
export const today = () => `Web/${day(new Date())}`;

/** Les liens d'un texte collé. */
export function links(text: string): string[] {
  return [...new Set((text.match(/https?:\/\/[^\s<>"]+/gi) ?? []).map((l) => l.replace(/[),.;]+$/, '')))];
}

/** Les derniers réglages, gardés dans le navigateur. */
export interface Last {
  profile: string;
  framing: Framing;
  server: string;
  /** Vide : le dossier du jour. */
  dir: string;
}

const KEY = 'extract.last';

export function last(profiles: Profile[], servers: { id: string }[]): Last {
  let k: Partial<Last> = {};
  try {
    k = JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<Last>;
  } catch {
    /* rien de gardé */
  }
  const h264 = profiles.find((p) => p.id === 'web') ?? profiles.find((p) => p.kind === 'video' && p.codec === 'H.264') ?? profiles[0];
  return {
    profile: profiles.find((p) => p.id === k.profile)?.id ?? h264?.id ?? '',
    framing: k.framing ?? 'blur',
    server: k.server === '' || servers.some((s) => s.id === k.server) ? k.server! : (servers[0]?.id ?? ''),
    dir: k.dir ?? '',
  };
}

export function keep(l: Last) {
  try {
    localStorage.setItem(KEY, JSON.stringify({ ...l, dir: l.dir === today() ? '' : l.dir }));
  } catch {
    /* rien à garder */
  }
}

/** La forme de l'image d'un profil (largeur / hauteur). */
export function shape(p?: Profile): number {
  const [w, h] = (p?.size ?? '').split('×').map(Number);
  return w && h ? w / h : 16 / 9;
}

/** La cadence d'un fichier (« 25p », « 50i », « 59.94p ») : ses images par seconde. */
export function fps(said: string): number {
  const n = parseFloat(said) || 25;
  return said.endsWith('i') ? n / 2 : n;
}

/** « 00:01:08:12 » : heures, minutes, secondes, images. */
export function timecode(frame: number, rate: number): string {
  const base = Math.max(1, Math.round(rate));
  const s = Math.floor(frame / base);
  return [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60, frame % base].map((n) => String(n).padStart(2, '0')).join(':');
}
