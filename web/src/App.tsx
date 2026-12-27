// La page : le lien à coller, les vidéos, et à droite celle qu'on a choisie.
import { useEffect, useMemo, useRef, useState } from 'react';
import { ArrowDownToLine, ArrowUpRight, Link2, Play, Search, Settings, TriangleAlert } from 'lucide-react';
import { StatusPill, TopBar, UserMenu, setTheme, toast, type ThemePref } from '@strata/ui';
import { api, report, said } from './api';
import { Extract } from './Extract';
import { connect, useLive } from './live';
import { Side } from './Side';
import { Site } from './Site';
import type { Me, Right, Video } from './types';
import { clock, hms, last, links, setZone, size, today, when } from './util';

/** L'heure du serveur, dans son fuseau. */
function Clock({ me }: { me: Me }) {
  const offset = useMemo(() => me.now - Date.now(), [me.now]);
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(id);
  }, []);
  return <span className="clk">{hms(new Date(now + offset))}</span>;
}

export const WORD = { wait: 'En attente', download: 'Extraction', taken: 'En attente', convert: 'Conversion', ready: '', error: 'Échec' } as const;
const busy = (v: Video) => v.state !== 'ready' && v.state !== 'error';

function Card({ v, on, pick }: { v: Video; on: boolean; pick: () => void }) {
  const [part, speed] = useLive((s) => s.run[v.id]) ?? [0, 0];
  const d = v.state === 'ready' ? v.info.duration : v.end !== null ? v.end - v.start : v.meta.duration - v.start;
  const running = v.state === 'download' || v.state === 'convert';
  return (
    <button type="button" className={`card ${v.state}${on ? ' on' : ''}`} onClick={pick}>
      <div className="th">
        {v.picture && <img src={`/api/videos/${v.id}/thumb?${v.state}`} alt="" loading="lazy" />}
        {v.state === 'error' && <TriangleAlert className="big" />}
        {v.state === 'ready' && <span className="hov"><Play size={18} fill="currentColor" /></span>}
        {busy(v) && <span className="st">{WORD[v.state]}{running && <b>{Math.round(part * 100)} %</b>}</span>}
        {d > 0 && <time>{clock(d)}</time>}
        {running && <i className="pb"><i style={{ width: `${part * 100}%` }} /></i>}
      </div>
      <b className="tt">{v.name || v.url}</b>
      <span className="mt">
        <Site s={v.site} />
        <span>{v.meta.author || v.site}</span>
        {v.state === 'error' ? <em className="ko">{said(v.error)}</em> : <em>{v.state === 'ready' ? when(v.at) : speed > 0 ? `${size(speed)}/s` : ''}</em>}
      </span>
    </button>
  );
}

const TABS = [
  ['all', 'Tout', () => true],
  ['busy', 'En cours', busy],
  ['ready', 'Prêtes', (v: Video) => v.state === 'ready'],
  ['error', 'Échecs', (v: Video) => v.state === 'error'],
] as const;

export function App() {
  const [me, setMe] = useState<Me | null>(null);
  const { connected, loaded, videos, profiles, servers, full } = useLive();
  const [link, setLink] = useState('');
  const [open, setOpen] = useState<string | null>(null);
  const [tab, setTab] = useState<(typeof TABS)[number][0]>('all');
  const [find, setFind] = useState('');
  const [on, setOn] = useState<string | null>(null);
  const field = useRef<HTMLInputElement>(null);

  useEffect(() => {
    connect();
    const load = () => api<Me>('GET', '/api/me').then((m) => (setZone(m.timezone), setMe(m))).catch(report);
    void load();
    const id = setInterval(load, 60_000);
    return () => clearInterval(id);
  }, []);
  useEffect(() => {
    if (me?.user.theme) setTheme(me.user.theme as ThemePref);
  }, [me?.user.theme]);
  useEffect(() => {
    if (full) toast('Stockage plein', 'error');
  }, [full]);

  const shown = useMemo(() => {
    const words = find.toLowerCase().split(/\s+/).filter(Boolean);
    const keep = TABS.find((t) => t[0] === tab)![2];
    return videos.filter((v) => keep(v) && words.every((w) => `${v.name} ${v.meta.author} ${v.site} ${v.url}`.toLowerCase().includes(w)));
  }, [videos, tab, find]);
  const picked = videos.find((v) => v.id === on) ?? shown[0];

  if (!me) return null;
  const can = (r: Right) => me.rights.includes(r);
  const sends = can('extract.send') ? servers : [];

  /** Un lien ouvre la fenêtre ; plusieurs partent avec les derniers réglages. */
  async function go(text: string) {
    const l = links(text);
    const one = l[0] ?? text.trim();
    if (!one) return field.current?.focus();
    if (l.length < 2) return setOpen(one);
    setLink('');
    const k = last(profiles, sends);
    let n = 0;
    for (const url of l) {
      await api('POST', '/api/videos', { url, profile: k.profile, framing: k.framing, server: k.server, dir: k.dir || today() }).then(() => n++, report);
    }
    if (n) toast(`${n} vidéos ajoutées`);
  }

  return (
    <div className="ex">
      <TopBar
        module="Extract"
        end={
          <>
            <Clock me={me} />
            <StatusPill connected={connected} />
            <UserMenu name={me.user.display || me.user.name} role={me.user.admin ? 'Administrateur des serveurs' : undefined} named onSignOut={() => (location.href = me.cockpit ? `${me.cockpit}?logout=1` : '/')} />
          </>
        }
      />
      <div className="shell">
        <nav className="rail">
          <button type="button" className="on" title="Extraire" aria-label="Extraire"><ArrowDownToLine size={19} /></button>
          <span className="sp" />
          {me.user.admin && me.cockpit ? (
            <button type="button" title="Réglages (dans Strata Core)" aria-label="Réglages (dans Strata Core)" onClick={() => (location.href = new URL('reglages/applis/extract', new URL(me.cockpit!, location.href)).toString())}>
              <Settings size={18} />
              <ArrowUpRight size={10} className="outw" />
            </button>
          ) : (
            // Qui n'est pas administrateur n'entre pas dans les réglages du Core : la page des comptes, à part.
            can('extract.accounts') && (
              <button type="button" title="Comptes" aria-label="Comptes" onClick={() => window.open('/comptes', '_blank')}>
                <Settings size={18} />
                <ArrowUpRight size={10} className="outw" />
              </button>
            )
          )}
        </nav>
        <main>
          {can('extract.create') && (
            <form className="paste" onSubmit={(e) => (e.preventDefault(), void go(link))}>
              <label>
                <Link2 size={18} />
                <input
                  ref={field}
                  autoFocus
                  placeholder="Coller un lien"
                  value={link}
                  onChange={(e) => setLink(e.target.value)}
                  onPaste={(e) => {
                    const text = e.clipboardData.getData('text');
                    if (!links(text).length || link.trim()) return;
                    e.preventDefault();
                    if (links(text).length === 1) setLink(links(text)[0]);
                    void go(text);
                  }}
                />
              </label>
              <button type="submit" className="btn pri lg"><ArrowDownToLine size={16} />Extraire</button>
            </form>
          )}
          <div className="bar">
            <div className="tabs" role="tablist">
              {TABS.map(([k, label, f]) => (
                <button key={k} type="button" role="tab" aria-selected={tab === k} className={tab === k ? 'on' : ''} onClick={() => setTab(k)}>
                  {label}<small>{videos.filter(f).length}</small>
                </button>
              ))}
            </div>
            <span className="sp" />
            <label className="find"><Search size={14} /><input placeholder="Rechercher" value={find} onChange={(e) => setFind(e.target.value)} /></label>
          </div>
          <div className="grid">{loaded && shown.map((v) => <Card key={v.id} v={v} on={v.id === picked?.id} pick={() => setOn(v.id)} />)}</div>
        </main>
        <Side key={picked?.id ?? ''} v={picked} me={me} />
      </div>
      {open && (
        <Extract
          url={open}
          sends={can('extract.send')}
          onClose={(id) => {
            setOpen(null);
            if (id) {
              setLink('');
              setTab('all');
              setFind('');
              setOn(id);
            }
          }}
        />
      )}
    </div>
  );
}
