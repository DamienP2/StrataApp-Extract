// La page : les extraits (les siens, ceux qu'on partage avec soi), et à droite celui qu'on a choisi.
import { useEffect, useMemo, useState } from 'react';
import { ArrowDownToLine, ArrowUpRight, Globe2, Play, Plus, Search, Settings, TriangleAlert, UsersRound } from 'lucide-react';
import { StatusPill, TopBar, UserMenu, setTheme, toast, type ThemePref } from '@strata/ui';
import { api, report, said } from './api';
import { Extract } from './Extract';
import { connect, useLive } from './live';
import { Side } from './Side';
import { Player } from './Player';
import { Share, shared } from './Share';
import { Site } from './Site';
import type { Me, Right, Video } from './types';
import { clock, hms, links, setZone, size, when } from './util';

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

function Card({ v, on, pick, play }: { v: Video; on: boolean; pick: () => void; play: () => void }) {
  const [part, speed] = useLive((s) => s.run[v.id]) ?? [0, 0];
  const d = v.state === 'ready' ? v.info.duration : v.end !== null ? v.end - v.start : v.meta.duration - v.start;
  const running = v.state === 'download' || v.state === 'convert';
  return (
    <button type="button" className={`card ${v.state}${on ? ' on' : ''}`} onClick={pick} onDoubleClick={play}>
      <div className="th">
        {v.picture && <img src={`/api/videos/${v.id}/thumb?${v.state}`} alt="" loading="lazy" />}
        {v.state === 'error' && <TriangleAlert className="big" />}
        {v.state === 'ready' && <span className="hov" onClick={play}><Play size={18} fill="currentColor" /></span>}
        {busy(v) && <span className="st">{WORD[v.state]}{running && <b>{Math.round(part * 100)} %</b>}</span>}
        {v.mine && shared(v) !== 'none' && <span className="shr" title={shared(v) === 'all' ? 'Partagé avec tous' : 'Partagé avec des groupes'}>{shared(v) === 'all' ? <Globe2 size={13} /> : <UsersRound size={13} />}</span>}
        {d > 0 && <time>{clock(d)}</time>}
        {running && <i className="pb"><i style={{ width: `${part * 100}%` }} /></i>}
      </div>
      <b className="tt">{v.name || v.url}</b>
      <span className="mt">
        <Site s={v.site} />
        <span>{v.mine ? v.meta.author || v.site : v.by}</span>
        {v.state === 'error' ? <em className="ko">{said(v.error)}</em> : <em>{v.state === 'ready' ? when(v.at) : speed > 0 ? `${size(speed)}/s` : ''}</em>}
      </span>
    </button>
  );
}

const TABS = [
  ['mine', 'Mes extraits', (v: Video) => v.mine],
  ['shared', 'Partagés avec moi', (v: Video) => v.sharedWithMe],
  ['all', 'Tous', () => true],
] as const;

export function App() {
  const [me, setMe] = useState<Me | null>(null);
  const { connected, loaded, videos, full } = useLive();
  /** Le texte collé dans la fenêtre « Nouvel extrait » (vide : à coller). */
  const [open, setOpen] = useState<string | null>(null);
  const [play, setPlay] = useState<string | null>(null);
  const [share, setShare] = useState<string | null>(null);
  const [tab, setTab] = useState<(typeof TABS)[number][0]>('mine');
  const [find, setFind] = useState('');
  const [on, setOn] = useState<string | null>(null);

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
  // Un lien collé n'importe où dans la page ouvre la fenêtre.
  useEffect(() => {
    const paste = (e: ClipboardEvent) => {
      const text = e.clipboardData?.getData('text') ?? '';
      if ((e.target as HTMLElement).closest('input, textarea, .veil') || !links(text).length || !me?.rights.includes('extract.create')) return;
      setOpen(text);
    };
    addEventListener('paste', paste);
    return () => removeEventListener('paste', paste);
  }, [me]);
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

  const tabs = TABS.filter(([k]) => k !== 'all' || me.user.admin || can('extract.others'));
  const played = videos.find((v) => v.id === play);
  const sharing = videos.find((v) => v.id === share);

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
          <div className="bar">
            <div className="tabs" role="tablist">
              {tabs.map(([k, label, f]) => (
                <button key={k} type="button" role="tab" aria-selected={tab === k} className={tab === k ? 'on' : ''} onClick={() => setTab(k)}>
                  {label}<small>{videos.filter(f).length}</small>
                </button>
              ))}
            </div>
            <span className="sp" />
            <label className="find"><Search size={14} /><input placeholder="Rechercher" value={find} onChange={(e) => setFind(e.target.value)} /></label>
            {can('extract.create') && <button type="button" className="btn pri new" onClick={() => setOpen('')}><Plus size={16} />Nouvel extrait</button>}
          </div>
          <div className="grid">{loaded && shown.map((v) => <Card key={v.id} v={v} on={v.id === picked?.id} pick={() => setOn(v.id)} play={() => v.state === 'ready' && setPlay(v.id)} />)}</div>
        </main>
        <Side key={picked?.id ?? ''} v={picked} me={me} play={() => setPlay(picked!.id)} share={() => setShare(picked!.id)} />
      </div>
      {open !== null && (
        <Extract
          text={open}
          sends={can('extract.send')}
          onClose={(id) => {
            setOpen(null);
            if (id) {
              setTab('mine');
              setFind('');
              setOn(id);
            }
          }}
        />
      )}
      {played && <Player v={played} share={played.may.share ? () => (setPlay(null), setShare(played.id)) : undefined} onClose={() => setPlay(null)} />}
      {sharing && <Share v={sharing} onClose={() => setShare(null)} />}
    </div>
  );
}
