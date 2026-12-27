// Partager un extrait, comme dans LiveCut : à personne, à tous, ou à des groupes.
import { useState, type ReactNode } from 'react';
import { Globe2, Lock, Share2, UsersRound, X } from 'lucide-react';
import { api, report } from './api';
import { useLive } from './live';
import type { Video } from './types';

type Mode = 'none' | 'all' | 'groups';

export const shared = (v: Video): Mode => (v.share.all ? 'all' : v.share.groups.length ? 'groups' : 'none');

export function Share({ v, onClose }: { v: Video; onClose: () => void }) {
  const groups = useLive((s) => s.groups);
  const [mode, setMode] = useState<Mode>(shared(v));
  const [on, setOn] = useState(v.share.groups);
  const [busy, setBusy] = useState(false);
  const save = () => {
    setBusy(true);
    api('PUT', `/api/videos/${v.id}/share`, { all: mode === 'all', groups: mode === 'groups' ? on : [] }).then(onClose, (e) => (report(e), setBusy(false)));
  };
  const opt = (id: Mode, icon: ReactNode, name: string, said: string, off = false) => (
    <label className={`opt${mode === id ? ' on' : ''}${off ? ' none' : ''}`}>
      <input type="radio" name="share" checked={mode === id} disabled={off} onChange={() => setMode(id)} />
      <span className="ic">{icon}</span>
      <span><b>{name}</b><small>{said}</small></span>
    </label>
  );
  return (
    <div className="veil st-modal-back" onPointerDown={onClose}>
      <form className="dlg sm" role="dialog" aria-modal="true" aria-label="Partager" onPointerDown={(e) => e.stopPropagation()} onSubmit={(e) => (e.preventDefault(), save())}>
        <h2><span className="cut">Partager « {v.name} »</span><button type="button" className="x" aria-label="Fermer" onClick={onClose}><X size={17} /></button></h2>
        <div className="opts">
          {opt('none', <Lock size={15} />, 'Privé', 'Seulement toi (et les administrateurs).')}
          {opt('all', <Globe2 size={15} />, 'Tous les utilisateurs', 'Chacun le trouve dans « Partagés ».')}
          {opt('groups', <UsersRound size={15} />, 'Des groupes', groups.length ? 'Leurs membres le trouvent dans « Partagés ».' : 'Aucun groupe dans Strata Core.', !groups.length)}
        </div>
        {mode === 'groups' && (
          <div className="grps">
            {groups.map((g) => (
              <label key={g.id} className={on.includes(g.id) ? 'on' : ''}>
                <input type="checkbox" checked={on.includes(g.id)} onChange={() => setOn(on.includes(g.id) ? on.filter((x) => x !== g.id) : [...on, g.id])} />
                <UsersRound size={14} /><b>{g.name}</b>
              </label>
            ))}
          </div>
        )}
        <div className="end">
          <button type="button" className="btn" onClick={onClose}>Annuler</button>
          <button type="submit" className="btn pri" disabled={busy || (mode === 'groups' && !on.length)}><Share2 size={14} />Enregistrer</button>
        </div>
      </form>
    </div>
  );
}
