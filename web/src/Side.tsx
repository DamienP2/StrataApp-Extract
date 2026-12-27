// La vidéo choisie : la lire, d'où elle vient, où elle est envoyée.
import { useRef, useState } from 'react';
import { Check, Download, FolderInput, Link2, LoaderCircle, Pause, Pencil, Play, RotateCw, Trash2, TriangleAlert, Volume2, VolumeX } from 'lucide-react';
import { confirmDialog, promptDialog } from '@strata/ui';
import { api, call, report, said } from './api';
import { WORD } from './App';
import { useLive } from './live';
import { Site } from './Site';
import type { Me, Right, Sent, Video } from './types';
import { clock, last, size, today, when } from './util';

function Monitor({ v }: { v: Video }) {
  const el = useRef<HTMLVideoElement>(null);
  const [on, setOn] = useState(false);
  const [at, setAt] = useState(0);
  const [mute, setMute] = useState(false);
  const [part] = useLive((s) => s.run[v.id]) ?? [0];
  const ready = v.state === 'ready';
  const d = v.info.duration;
  const toggle = () => {
    const p = el.current;
    if (!p) return;
    if (p.paused) void p.play().catch(report);
    else p.pause();
  };
  const seek = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.type === 'pointermove' && !e.currentTarget.hasPointerCapture(e.pointerId)) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    const r = e.currentTarget.getBoundingClientRect();
    const t = Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * d;
    if (el.current) el.current.currentTime = t;
    setAt(t);
  };
  const running = v.state === 'download' || v.state === 'convert';
  return (
    <>
      <div className="mon">
        {ready ? (
          <video ref={el} src={`/api/videos/${v.id}/play`} poster={v.picture ? `/api/videos/${v.id}/thumb?ready` : undefined} preload="metadata" muted={mute} playsInline onClick={toggle} onPlay={() => setOn(true)} onPause={() => setOn(false)} onTimeUpdate={(e) => setAt(e.currentTarget.currentTime)} />
        ) : (
          v.picture && <img className="dim" src={`/api/videos/${v.id}/thumb?${v.state}`} alt="" />
        )}
        {ready && !on && <button type="button" className="pl" aria-label="Lire" onClick={toggle}><Play size={22} fill="currentColor" /></button>}
        {v.state === 'error' && <span className="why"><TriangleAlert size={22} />{said(v.error)}</span>}
        {!ready && v.state !== 'error' && <span className="st">{WORD[v.state]}{running && <b>{Math.round(part * 100)} %</b>}</span>}
        {running && <i className="pb"><i style={{ width: `${part * 100}%` }} /></i>}
      </div>
      {ready && (
        <div className="trk">
          <button type="button" aria-label={on ? 'Pause' : 'Lire'} onClick={toggle}>{on ? <Pause size={14} fill="currentColor" /> : <Play size={14} fill="currentColor" />}</button>
          <div className="sk" onPointerDown={seek} onPointerMove={seek}><span><i style={{ width: `${d ? (at / d) * 100 : 0}%` }} /></span></div>
          <span>{clock(at)} / {clock(d)}</span>
          <button type="button" aria-label="Son" onClick={() => setMute(!mute)}>{mute ? <VolumeX size={15} /> : <Volume2 size={15} />}</button>
        </div>
      )}
    </>
  );
}

function Servers({ v, may }: { v: Video; may: boolean }) {
  const { servers, profiles } = useLive();
  // Ceux qu'Extract n'a plus, s'ils ont reçu la vidéo.
  const gone = v.sent.filter((s) => !servers.some((x) => x.id === s.server));
  const rows = [...servers.map((s) => ({ id: s.id, name: s.name, sent: v.sent.find((x) => x.server === s.id), here: true })), ...gone.map((s) => ({ id: s.server, name: s.name, sent: s as Sent | undefined, here: false }))];
  if (!rows.length) return null;
  const send = (id: string) => void call('POST', `/api/videos/${v.id}/send`, { server: id, dir: last(profiles, servers).dir || today() });
  return (
    <section>
      <header>Serveurs</header>
      {rows.map(({ id, name, sent, here }) => (
        <div className="sv" key={id}>
          {sent?.state === 'ok' ? <Check size={14} className="ok" /> : sent?.state === 'error' ? <TriangleAlert size={14} className="ko" /> : sent && v.state === 'ready' ? <LoaderCircle size={14} className="spin" /> : <FolderInput size={14} />}
          <span title={sent?.state === 'ok' ? sent.file : undefined}>{name}</span>
          {sent && sent.state !== 'error' && <small title={sent.dir}>{sent.dir || '/'}</small>}
          {sent?.state === 'error' && <small className="ko" title={said(sent.error)}>{said(sent.error)}</small>}
          {here && may && v.state === 'ready' && (!sent || sent.state === 'error') && <button type="button" className="btn sm" onClick={() => send(id)}>{sent ? 'Renvoyer' : 'Envoyer'}</button>}
        </div>
      ))}
    </section>
  );
}

export function Side({ v, me }: { v?: Video; me: Me }) {
  if (!v) return <aside className="side" />;
  const can = (r: Right) => me.rights.includes(r);
  const may = can('extract.all') || (can('extract.own') && v.owner === me.user.id);
  const ready = v.state === 'ready';
  async function rename() {
    const name = await promptDialog({ title: 'Renommer', label: 'Nom', value: v!.name, confirm: 'Renommer' });
    if (name?.trim() && name.trim() !== v!.name) void api('PATCH', `/api/videos/${v!.id}`, { name }).catch(report);
  }
  async function remove() {
    if (await confirmDialog({ title: 'Supprimer cette vidéo ?', message: v!.name || v!.url, confirm: 'Supprimer', danger: true })) void call('DELETE', `/api/videos/${v!.id}`);
  }
  return (
    <aside className="side">
      <Monitor v={v} />
      <div className="scroll">
        <section>
          <h3><span>{v.name || v.url}</span>{may && v.name && <button type="button" aria-label="Renommer" title="Renommer" onClick={() => void rename()}><Pencil size={13} /></button>}</h3>
          <dl>
            <dt>Source</dt>
            <dd><Site s={v.site} /><span className="cut">{v.meta.author || v.site}</span><a className="lk" href={v.meta.link || v.url} target="_blank" rel="noreferrer noopener" title="Ouvrir la page" aria-label="Ouvrir la page"><Link2 size={13} /></a></dd>
            {v.meta.published && <><dt>Publiée</dt><dd>{v.meta.published.split('-').reverse().join('/')}</dd></>}
            <dt>Profil</dt><dd>{v.profileName}</dd>
            <dt>Format</dt><dd>{ready && v.info.video ? [v.format.split(' · ')[0], `${v.info.width}×${v.info.height}`, v.info.fps].join(' · ') : v.format}</dd>
            {ready && <><dt>Durée</dt><dd>{clock(v.info.duration)} · {size(v.size)}</dd></>}
            <dt>Par</dt><dd>{v.by} · {when(v.at)}</dd>
          </dl>
        </section>
        <Servers v={v} may={can('extract.send')} />
      </div>
      <footer>
        {ready && can('extract.download') && <a className="btn" href={`/api/videos/${v.id}/file`} download><Download size={15} />Télécharger</a>}
        {v.state === 'error' && can('extract.create') && <button type="button" className="btn" onClick={() => void call('POST', `/api/videos/${v.id}/retry`)}><RotateCw size={15} />Réessayer</button>}
        {may && <button type="button" className="btn red" onClick={() => void remove()}><Trash2 size={15} />Supprimer</button>}
      </footer>
    </aside>
  );
}
