// Le signe d'un site connu ; un globe pour les autres.
import { Globe } from 'lucide-react';
import type { ReactNode } from 'react';

const G: Record<string, ReactNode> = {
  YouTube: <><rect x="1.5" y="4.5" width="21" height="15" rx="4.5" fill="currentColor" /><path d="M10 9v6l5-3z" fill="var(--hole)" /></>,
  TikTok: <path d="M14 3h3c.3 2.300 1.700 3.800 4 4v3c-1.500 0-2.900-.5-4-1.300V15a6 6 0 1 1-6-6v3.200a2.800 2.800 0 1 0 3 2.800z" fill="currentColor" />,
  Facebook: <path d="M13.500 21v-7.500H16l.5-3.200h-3V8.300c0-1 .4-1.700 1.800-1.700h1.400V3.800C16.200 3.700 15.300 3.600 14.500 3.600c-2.600 0-4.200 1.500-4.200 4.300v2.400H7.500v3.200h2.800V21z" fill="currentColor" />,
  Instagram: <g fill="none" stroke="currentColor" strokeWidth="2"><rect x="3.500" y="3.500" width="17" height="17" rx="5" /><circle cx="12" cy="12" r="4" /><circle cx="17" cy="7" r=".6" fill="currentColor" /></g>,
  X: <path d="M4 4l16 16M20 4L4 20" stroke="currentColor" strokeWidth="2.600" fill="none" />,
};

export const SITES = ['YouTube', 'TikTok', 'Facebook', 'Instagram', 'X', 'Dailymotion', 'Vimeo', 'Twitch', 'LinkedIn', 'Snapchat'];

export const Site = ({ s }: { s: string }) => (G[s] ? <svg className="site" viewBox="0 0 24 24" aria-label={s}>{G[s]}</svg> : <Globe className="site" aria-label={s} />);
