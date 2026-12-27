// La fenêtre « Nouvel extrait » : le lien, ce que dit la page, IN et OUT, le profil du Core, le cadrage, le serveur.
import { useCallback, useEffect, useRef, useState } from 'react';
import { ArrowDownToLine, Link2, LoaderCircle, Pause, Play, TriangleAlert, X } from 'lucide-react';
import { Dropdown } from '@strata/ui';
import { api, report, said } from './api';
import { useLive } from './live';
import { Site } from './Site';
import type { Framing, Look } from './types';
import { clock, keep, last, links, shape, size, today } from './util';

const FRAMES: [Framing, string][] = [['bars', 'Bandes'], ['blur', 'Fond flou'], ['crop', 'Recadrer']];

/** Un regard sur la page, suivi jusqu'à ce que son aperçu soit là ; fermé avec la fenêtre. */
function useLook(url: string): { look: Look | null; error: string } {
  const [look, setLook] = useState<Look | null>(null);
  const [error, setError] = useState('');
  useEffect(() => {
    setLook(null);
    setError('');
    if (!url) return;
    let on = true;
    let id = '';
    let timer = 0;
    const see = () =>
      api<Look>('GET', `/api/looks/${id}`).then(
        (l) => {
          if (!on) return;
          setLook(l);
          const done = l.error || l.preview === 'none' || (l.preview === 'ok' && (l.strip || !l.meta?.video));
          if (!done) timer = window.setTimeout(see, 500);
        },
        (e: Error) => on && setError(e.message),
      );
    api<{ id: string }>('POST', '/api/looks', { url }).then(
      (r) => {
        id = r.id;
        if (on) void see();
        else void api('DELETE', `/api/looks/${id}`).catch(() => {});
      },
      (e: Error) => on && setError(e.message),
    );
    return () => {
      on = false;
      clearTimeout(timer);
      if (id) void api('DELETE', `/api/looks/${id}`).catch(() => {});
    };
  }, [url]);
  return { look, error: error || look?.error || '' };
}

export function Extract({ text, sends, onClose }: { text: string; sends: boolean; onClose: (made?: string) => void }) {
  const { profiles, servers: all } = useLive();
  const servers = sends ? all : [];
  const [link, setLink] = useState(text.trim());
  const urls = links(link);
  const many = urls.length > 1;
  const { look, error } = useLook(many ? '' : (urls[0] ?? ''));
  const url = urls[0] ?? '';
  const [k, setK] = useState(() => {
    const l = last(profiles, servers);
    return { ...l, dir: l.dir || today() };
  });
  const [name, setName] = useState<string | null>(null);
  const [a, setA] = useState(0);
  const [b, setB] = useState<number | null>(null);
  const [at, setAt] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [sending, setSending] = useState(false);
  const el = useRef<HTMLVideoElement>(null);
  const bar = useRef<HTMLDivElement>(null);
  const drag = useRef<'a' | 'b' | 'h' | null>(null);

  // Un autre lien : son nom et ses points à lui.
  useEffect(() => {
    setName(null);
    setA(0);
    setB(null);
    setAt(0);
  }, [url]);

  const m = look?.meta;
  const d = m?.duration ?? 0;
  const out = b ?? d;
  const profile = profiles.find((p) => p.id === k.profile);
  const video = profile?.kind !== 'audio';
  const has = look?.preview === 'ok';
  const box = shape(profile);
  const other = !!m?.width && Math.abs(m.width / m.height / box - 1) >= 0.015;
  const pct = (t: number) => (d ? `${(t / d) * 100}%` : '0%');

  const seek = useCallback((t: number) => {
    if (el.current) el.current.currentTime = t;
    setAt(t);
  }, []);
  const toggle = useCallback(() => {
    const p = el.current;
    if (!p) return;
    if (!p.paused) return p.pause();
    // Seulement ce qui sera gardé.
    if (p.currentTime < a || p.currentTime >= out - 0.05) p.currentTime = a;
    void p.play().catch(report);
  }, [a, out]);
  const setIn = useCallback((t: number) => setA(Math.max(0, Math.min(t, out - 0.2))), [out]);
  const setOut = useCallback((t: number) => setB(t >= d - 0.05 ? null : Math.max(a + 0.2, t)), [a, d]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (!has || (e.target as HTMLElement).closest('input, button, .st-dd') || e.ctrlKey || e.metaKey) return;
      if (e.key === ' ') toggle();
      else if (e.key.toLowerCase() === 'i') setIn(el.current?.currentTime ?? 0);
      else if (e.key.toLowerCase() === 'o') setOut(el.current?.currentTime ?? 0);
      else return;
      e.preventDefault();
    };
    addEventListener('keydown', key);
    return () => removeEventListener('keydown', key);
  }, [has, toggle, setIn, setOut]);

  function grab(e: React.PointerEvent) {
    if (!d || !bar.current) return;
    const r = bar.current.getBoundingClientRect();
    const x = e.clientX - r.left;
    const t = Math.min(d, Math.max(0, (x / r.width) * d));
    if (e.type === 'pointerdown') {
      bar.current.setPointerCapture(e.pointerId);
      const near = (v: number) => Math.abs((v / d) * r.width - x);
      drag.current = Math.min(near(a), near(out)) > 12 ? 'h' : near(a) <= near(out) ? 'a' : 'b';
    }
    if (!drag.current) return;
    if (drag.current === 'a') setIn(t);
    if (drag.current === 'b') setOut(t);
    seek(t);
  }

  async function go() {
    if ((!many && (!m || error)) || !url || sending) return;
    setSending(true);
    keep(k);
    if (many) {
      let first = '';
      for (const u of urls) await api<{ id: string }>('POST', '/api/videos', { url: u, profile: k.profile, framing: k.framing, server: k.server, dir: k.dir }).then((r) => (first ||= r.id), report);
      return onClose(first || undefined);
    }
    try {
      const r = await api<{ id: string }>('POST', '/api/videos', { url, look: look!.id, name: name ?? m!.title, profile: k.profile, framing: k.framing, start: a, end: b, server: k.server, dir: k.dir });
      onClose(r.id);
    } catch (e) {
      report(e);
      setSending(false);
    }
  }

  const form = (
    <div className="ed">
      <span>Profil</span>
      <Dropdown value={k.profile} onChange={(profile) => setK({ ...k, profile })} options={(['video', 'audio'] as const).flatMap((kind) => profiles.filter((p) => p.kind === kind).map((p) => ({ value: p.id, label: p.name, detail: p.summary, group: kind === 'video' ? 'Vidéo' : 'Son' })))} />
      {(other || many) && video && (
        <>
          <span>Cadrage</span>
          <div className="seg">{FRAMES.map(([f, label]) => <button key={f} type="button" aria-pressed={k.framing === f} className={k.framing === f ? 'on' : ''} onClick={() => setK({ ...k, framing: f })}>{label}</button>)}</div>
        </>
      )}
      {servers.length > 0 && (
        <>
          <span>Serveur</span>
          <Dropdown value={k.server} onChange={(server) => setK({ ...k, server })} options={[...servers.map((s) => ({ value: s.id, label: s.name })), { value: '', label: 'Aucun' }]} />
        </>
      )}
      {servers.length > 0 && k.server && (
        <>
          <span>Dossier</span>
          <input className="inp" value={k.dir} onChange={(e) => setK({ ...k, dir: e.target.value })} />
        </>
      )}
    </div>
  );
  const src = look && m ? `/api/looks/${look.id}` : '';
  return (
    <div className="veil st-modal-back" onPointerDown={() => onClose()}>
      <form className={`dlg${url && !many ? '' : ' md'}`} role="dialog" aria-modal="true" aria-label="Nouvel extrait" onPointerDown={(e) => e.stopPropagation()} onSubmit={(e) => (e.preventDefault(), void go())}>
        <h2>Nouvel extrait<button type="button" className="x" aria-label="Fermer" onClick={() => onClose()}><X size={17} /></button></h2>
        <label className="lnk">
          <Link2 size={17} />
          <textarea autoFocus={!link} rows={1} placeholder="Coller un lien" value={link} spellCheck={false} onChange={(e) => setLink(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && e.preventDefault()} />
        </label>
        {many && <div className="many">{urls.map((u) => <span key={u}><Link2 size={13} />{u.replace(/^https?:\/\/(www\.)?/, '')}</span>)}</div>}
        {url && !many && (
        <div className="cols">
          <div>
            <div className="mon">
              <div className={`frame ${other && video ? k.framing : 'bars'}`} style={{ aspectRatio: video ? box : 16 / 9, [box < 16 / 9 && video ? 'height' : 'width']: '100%' }}>
                {look?.thumb && <img className="back" src={`${src}/thumb`} alt="" />}
                {has ? (
                  <video ref={el} src={`${src}/preview`} poster={look?.thumb ? `${src}/thumb` : undefined} playsInline onClick={toggle} onPlay={() => setPlaying(true)} onPause={() => setPlaying(false)}
                    onTimeUpdate={(e) => {
                      const t = e.currentTarget.currentTime;
                      setAt(t);
                      if (!e.currentTarget.paused && t >= out) e.currentTarget.pause();
                    }} />
                ) : (
                  look?.thumb && <img className="pic" src={`${src}/thumb`} alt="" />
                )}
              </div>
              {error ? <span className="why"><TriangleAlert size={24} />{said(error)}</span> : !has && look?.preview !== 'none' && <LoaderCircle size={26} className="spin load" />}
            </div>
            <div className={`rg${d ? '' : ' no'}`} ref={bar} onPointerDown={grab} onPointerMove={grab} onPointerUp={() => (drag.current = null)}>
              <div className="strip" style={look?.strip ? { backgroundImage: `url(${src}/strip)` } : undefined} />
              {d > 0 && (
                <>
                  <i className="off" style={{ left: 0, width: pct(a) }} />
                  <i className="off" style={{ left: pct(out), right: 0 }} />
                  <span className="sel" style={{ left: pct(a), width: pct(out - a) }} />
                  {has && <i className="hd" style={{ left: pct(at) }} />}
                </>
              )}
            </div>
            <div className="tc">
              <button type="button" className="btn sq" disabled={!has} aria-label={playing ? 'Pause' : 'Lire'} onClick={toggle}>{playing ? <Pause size={14} fill="currentColor" /> : <Play size={14} fill="currentColor" />}</button>
              <button type="button" className="io" disabled={!has} onClick={() => setIn(at)}><small>IN</small>{clock(a)}</button>
              <button type="button" className="io" disabled={!has} onClick={() => setOut(at)}><small>OUT</small>{clock(out)}</button>
              <span className="sp" />
              <b>{clock(out - a)}</b>
            </div>
          </div>
          <div>
            <input className="inp nm" aria-label="Nom" placeholder={m ? 'Nom' : ''} value={name ?? m?.title ?? ''} disabled={!m} maxLength={200} onChange={(e) => setName(e.target.value)} />
            <dl className={m || error ? '' : 'wait'}>
              <dt>Source</dt><dd><Site s={look?.site ?? ''} /><span className="cut">{m ? m.author || look?.site : ''}</span></dd>
              <dt>Publiée</dt><dd>{m && (m.published ? m.published.split('-').reverse().join('/') : '—')}</dd>
              <dt>Durée</dt><dd>{m && (d ? clock(d) : '—')}</dd>
              <dt>Définition</dt><dd>{m && (m.video ? (m.width ? [`${m.width}×${m.height}`, m.fps ? `${Math.round(m.fps * 100) / 100} i/s` : ''].filter(Boolean).join(' · ') : '—') : 'Son seul')}</dd>
              <dt>Poids</dt><dd>{m && (m.bytes ? size(m.bytes) : '—')}</dd>
            </dl>
            {form}
          </div>
        </div>
        )}
        {many && form}
        <div className="end">
          <button type="button" className="btn" onClick={() => onClose()}>Annuler</button>
          <button type="submit" className="btn pri" disabled={(many ? false : !m || !!error) || sending || !k.profile}><ArrowDownToLine size={15} />{many ? `Extraire ${urls.length} vidéos` : 'Extraire'}</button>
        </div>
      </form>
    </div>
  );
}
