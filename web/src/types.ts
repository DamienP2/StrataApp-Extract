export type Framing = 'bars' | 'blur' | 'crop';

export interface Meta {
  title: string;
  author: string;
  link: string;
  /** AAAA-MM-JJ */
  published: string;
  /** Secondes ; 0 : pas dite. */
  duration: number;
  width: number;
  height: number;
  /** Images par seconde ; 0 : pas dites. */
  fps: number;
  /** Le poids annoncé de la vidéo entière, en octets ; 0 : pas dit. */
  bytes: number;
  video: boolean;
}

export interface Sent {
  server: string;
  name: string;
  dir: string;
  file: string;
  state: 'wait' | 'ok' | 'error';
  error: string;
}

export interface Video {
  id: string;
  url: string;
  site: string;
  name: string;
  meta: Meta;
  profile: string;
  profileName: string;
  format: string;
  state: 'wait' | 'download' | 'taken' | 'convert' | 'ready' | 'error';
  error: string;
  sent: Sent[];
  start: number;
  end: number | null;
  by: string;
  /** L'identifiant de qui l'a demandée. */
  owner: string;
  share: { all: boolean; groups: string[] };
  /** À moi ; partagé avec moi. */
  mine: boolean;
  sharedWithMe: boolean;
  /** Ce que j'en peux faire. */
  may: { change: boolean; share: boolean; send: boolean; download: boolean };
  at: number;
  size: number;
  info: { video: string; width: number; height: number; fps: string; duration: number };
  picture: boolean;
}

export interface Profile {
  id: string;
  name: string;
  kind: 'video' | 'audio';
  codec: string;
  summary: string;
  size: string;
  ext: string;
}

export interface Group {
  id: string;
  name: string;
}

export interface Server {
  id: string;
  name: string;
}

export type Right = 'extract.create' | 'extract.download' | 'extract.own' | 'extract.share' | 'extract.others' | 'extract.send' | 'extract.accounts';

export interface Me {
  user: { id: string; name: string; display: string; admin: boolean; theme: string };
  /** Ses droits (`src/user.rs`). */
  rights: Right[];
  timezone: string | null;
  now: number;
  cockpit: string | null;
}

export interface Look {
  id: string;
  url: string;
  site: string;
  meta: Meta | null;
  error: string | null;
  preview: 'wait' | 'ok' | 'none';
  strip: boolean;
  thumb: boolean;
}
