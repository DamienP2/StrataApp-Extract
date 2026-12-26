// Les comptes des sites qui demandent une connexion : un onglet des réglages d'Extract, dans le Core.
import { useCallback, useEffect, useState } from 'react';
import { FileUp, KeyRound, Plus, RotateCw, Trash2, X } from 'lucide-react';
import { confirmDialog, setTheme, type ThemePref } from '@strata/ui';
import { api, call, report } from './api';
import { Site, SITES } from './Site';
import type { Me } from './types';

interface Account {
  id: string;
  site: string;
  name: string;
  user: string;
  kind: 'cookies' | 'login';
  state: 'ok' | 'new' | 'refused' | 'expired';
}

const STATE = { ok: 'Connecté', new: 'Pas encore utilisé', refused: 'Refusé', expired: 'Expiré' } as const;

function Edit({ v, onClose }: { v: Account | null; onClose: () => void }) {
  const [site, setSite] = useState(v?.site ?? '');
  const [name, setName] = useState(v?.name ?? '');
  const [kind, setKind] = useState(v?.kind ?? 'cookies');
  const [file, setFile] = useState<{ name: string; text: string } | null>(null);
  const [user, setUser] = useState(v?.user ?? '');
  const [password, setPassword] = useState('');
  const body = { site, name, ...(kind === 'cookies' ? { cookies: file?.text ?? '' } : { user, password }) };
  const ready = site.trim() && (kind === 'cookies' ? file || v?.kind === 'cookies' : user.trim() && (password || v?.kind === 'login'));
  const save = async () => {
    if (await call(v ? 'PUT' : 'POST', v ? `/api/accounts/${v.id}` : '/api/accounts', body)) onClose();
  };
  return (
    <div className="veil st-modal-back" onPointerDown={onClose}>
      <form className="dlg sm" role="dialog" aria-modal="true" aria-label="Compte" onPointerDown={(e) => e.stopPropagation()} onSubmit={(e) => (e.preventDefault(), void save())}>
        <h2>Compte<button type="button" aria-label="Fermer" onClick={onClose}><X size={17} /></button></h2>
        <div className="ed">
          <span>Site</span>
          <input className="inp" list="sites" autoFocus={!v} placeholder="YouTube, agence.fr…" value={site} onChange={(e) => setSite(e.target.value)} />
          <datalist id="sites">{SITES.map((s) => <option key={s} value={s} />)}</datalist>
          <span>Compte</span>
          <input className="inp" value={name} onChange={(e) => setName(e.target.value)} />
          <span>Accès</span>
          <div className="seg">{([['cookies', 'Cookies'], ['login', 'Identifiant']] as const).map(([k, l]) => <button key={k} type="button" aria-pressed={kind === k} className={kind === k ? 'on' : ''} onClick={() => setKind(k)}>{l}</button>)}</div>
          {kind === 'cookies' ? (
            <>
              <span>Fichier</span>
              <label className="btn file">
                <FileUp size={15} />
                <span className="cut">{file?.name ?? 'cookies.txt'}</span>
                <input type="file" accept=".txt,text/plain" onChange={(e) => {
                  const f = e.target.files?.[0];
                  if (f) void f.text().then((text) => setFile({ name: f.name, text })).catch(report);
                }} />
              </label>
            </>
          ) : (
            <>
              <span>Identifiant</span>
              <input className="inp" autoComplete="off" value={user} onChange={(e) => setUser(e.target.value)} />
              <span>Mot de passe</span>
              <input className="inp" type="password" autoComplete="new-password" placeholder={v?.kind === 'login' ? '••••••••' : ''} value={password} onChange={(e) => setPassword(e.target.value)} />
            </>
          )}
        </div>
        <div className="end">
          <button type="button" className="btn" onClick={onClose}>Annuler</button>
          <button type="submit" className="btn pri" disabled={!ready}>Enregistrer</button>
        </div>
      </form>
    </div>
  );
}

export function Accounts() {
  const [list, setList] = useState<Account[] | null>(null);
  const [edit, setEdit] = useState<Account | null | undefined>(undefined);
  const load = useCallback(() => void api<Account[]>('GET', '/api/accounts').then(setList).catch(report), []);
  useEffect(() => {
    load();
    void api<Me>('GET', '/api/me').then((m) => m.user.theme && setTheme(m.user.theme as ThemePref)).catch(() => {});
    const id = setInterval(load, 15_000);
    return () => clearInterval(id);
  }, [load]);
  async function remove(a: Account) {
    if (await confirmDialog({ title: 'Supprimer ce compte ?', message: a.name ? `${a.site} · ${a.name}` : a.site, confirm: 'Supprimer', danger: true })) {
      await call('DELETE', `/api/accounts/${a.id}`);
      load();
    }
  }
  return (
    <div className="acc">
      <div className="head"><span className="sp" /><button type="button" className="btn" onClick={() => setEdit(null)}><Plus size={15} />Compte</button></div>
      {!!list?.length && (
        <table>
          <thead><tr><th>Site</th><th>Compte</th><th>État</th><th /></tr></thead>
          <tbody>
            {list.map((a) => {
              const ko = a.state === 'refused' || a.state === 'expired';
              return (
                <tr key={a.id} onClick={() => setEdit(a)}>
                  <td><Site s={a.site} /><b>{a.site}</b></td>
                  <td>{a.name}</td>
                  <td><i className={`d ${ko ? 'ko' : a.state}`} />{STATE[a.state]}</td>
                  <td className="r" onClick={(e) => e.stopPropagation()}>
                    {ko && <button type="button" className="btn sm" onClick={() => setEdit(a)}><RotateCw size={13} />Renouveler</button>}
                    <button type="button" className="ico" title="Modifier" aria-label="Modifier" onClick={() => setEdit(a)}><KeyRound size={15} /></button>
                    <button type="button" className="ico" title="Supprimer" aria-label="Supprimer" onClick={() => void remove(a)}><Trash2 size={15} /></button>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {edit !== undefined && <Edit v={edit} onClose={() => (setEdit(undefined), load())} />}
    </div>
  );
}
