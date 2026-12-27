// La vidéo choisie : la lire, d'où elle vient, où elle est envoyée.
import { Check, Download, FolderInput, Globe2, Link2, LoaderCircle, Lock, Pencil, Play, RotateCw, Share2, Trash2, TriangleAlert, UsersRound } from 'lucide-react';
import { confirmDialog, promptDialog } from '@strata/ui';
import { api, call, report, said } from './api';
import { WORD } from './App';
import { useLive } from './live';
import { shared } from './Share';
import { Site } from './Site';
import type { Me, Right, Sent, Video } from './types';
import { clock, last, size, today, when } from './util';

function Monitor({ v, play }: { v: Video; play: () => void }) {
  const [part] = useLive((s) => s.run[v.id]) ?? [0];
  const ready = v.state === 'ready';
  const running = v.state === 'download' || v.state === 'convert';
  return (
    <div className="mon">
      {v.picture && <img className={ready ? '' : 'dim'} src={`/api/videos/${v.id}/thumb?${v.state}`} alt="" />}
      {ready && <button type="button" className="pl" aria-label="Lire" onClick={play}><Play size={22} fill="currentColor" /></button>}
      {v.state === 'error' && <span className="why"><TriangleAlert size={22} />{said(v.error)}</span>}
      {!ready && v.state !== 'error' && <span className="st">{WORD[v.state]}{running && <b>{Math.round(part * 100)} %</b>}</span>}
      {running && <i className="pb"><i style={{ width: `${part * 100}%` }} /></i>}
    </div>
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

export function Side({ v, me, play, share }: { v?: Video; me: Me; play: () => void; share: () => void }) {
  if (!v) return <aside className="side" />;
  return <Details v={v} me={me} play={play} share={share} />;
}

function Details({ v, me, play, share }: { v: Video; me: Me; play: () => void; share: () => void }) {
  const can = (r: Right) => me.rights.includes(r);
  const may = v.may.change;
  const groups = useLive((s) => s.groups).filter((g) => v.share.groups.includes(g.id));
  const mode = shared(v);
  const ready = v.state === 'ready';
  async function rename() {
    const name = await promptDialog({ title: 'Renommer', label: 'Nom', value: v.name, confirm: 'Renommer' });
    if (name?.trim() && name.trim() !== v.name) void api('PATCH', `/api/videos/${v.id}`, { name }).catch(report);
  }
  async function remove() {
    if (await confirmDialog({ title: 'Supprimer cette vidéo ?', message: v.name || v.url, confirm: 'Supprimer', danger: true })) void call('DELETE', `/api/videos/${v.id}`);
  }
  return (
    <aside className="side">
      <Monitor v={v} play={play} />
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
        {v.may.share && (
          <section>
            <header>Partage</header>
            <button type="button" className="shb" onClick={share}>
              {mode === 'all' ? <Globe2 size={15} /> : mode === 'groups' ? <UsersRound size={15} /> : <Lock size={15} />}
              <span className="cut">{mode === 'all' ? 'Tous les utilisateurs' : mode === 'groups' ? groups.map((g) => g.name).join(', ') : 'Privé'}</span>
              <Share2 size={14} />
            </button>
          </section>
        )}
        <Servers v={v} may={v.may.send} />
      </div>
      <footer>
        {ready && v.may.download && <a className="btn" href={`/api/videos/${v.id}/file`} download><Download size={15} />Télécharger</a>}
        {v.state === 'error' && can('extract.create') && (v.mine || can('extract.others')) && <button type="button" className="btn" onClick={() => void call('POST', `/api/videos/${v.id}/retry`)}><RotateCw size={15} />Réessayer</button>}
        {may && <button type="button" className="btn red" onClick={() => void remove()}><Trash2 size={15} />Supprimer</button>}
      </footer>
    </aside>
  );
}
