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

export interface Server {
  id: string;
  name: string;
}

export interface Me {
  user: { name: string; display: string; admin: boolean; theme: string };
  create: boolean;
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
