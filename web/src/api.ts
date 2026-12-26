// Le client de l'API d'Extract : JSON, erreurs en français. Le Core relaie Extract et ajoute
// l'identité ; une session expirée (401) renvoie à la connexion du Core.
import { toast } from '@strata/ui';

export async function api<T = unknown>(method: string, path: string, body?: unknown): Promise<T> {
  let res: Response;
  try {
    res = await fetch(path, { method, credentials: 'same-origin', headers: body === undefined ? {} : { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) });
  } catch {
    throw new Error('the server does not answer');
  }
  if (res.status === 401) location.reload();
  const text = await res.text();
  if (!res.ok) throw new Error(text || res.statusText);
  return (text ? JSON.parse(text) : undefined) as T;
}

const FR: Record<string, string> = {
  'the server does not answer': 'Le serveur ne répond pas',
  'you are not allowed to do this': 'Pas permis',
  'this is not a link': 'Ce n’est pas un lien',
  'this address is not allowed': 'Adresse interdite',
  'this page needs an account': 'Connexion demandée',
  'this video is protected (DRM)': 'Vidéo protégée (DRM)',
  'this video is not available from here': 'Bloquée dans ce pays',
  'this site limits this server': 'Site saturé, à réessayer plus tard',
  'there is no video on this page': 'Aucune vidéo',
  'this video is no longer there': 'Vidéo retirée',
  'this is a live': 'Direct en cours',
  'this video is not out yet': 'Pas encore publiée',
  'the site does not answer': 'Le site ne répond pas',
  'this video cannot be read': 'Lecture impossible',
  'nothing was downloaded': 'Rien n’a été reçu',
  'yt-dlp is not on this server yet': 'yt-dlp en cours d’installation',
  'ffmpeg is not on this server': 'ffmpeg absent du serveur',
  'the conversion failed': 'Conversion en échec',
  'the storage is full': 'Stockage plein',
  'there is only sound on this page': 'Seulement du son',
  'this video has no sound': 'Vidéo sans son',
  'nothing between IN and OUT': 'IN et OUT à revoir',
  'this profile no longer exists': 'Profil supprimé du Core',
  'this file server is not allowed for Extract': 'Serveur retiré d’Extract',
  'the folder is not valid': 'Dossier non valide',
  'give a name': 'Donner un nom',
  'this video is no longer here': 'Vidéo supprimée',
  'this video is not ready': 'Vidéo pas prête',
  'already being sent': 'Envoi déjà en cours',
  stopped: 'Interrompue',
  'give a site': 'Site à préciser',
  'this site already has an account': 'Ce site a déjà un compte',
  'this is not a cookies.txt file': 'Ce n’est pas un fichier cookies.txt',
  'give cookies or a login': 'Cookies ou identifiant à donner',
  'give a password': 'Mot de passe à donner',
};

export const said = (m: string) => FR[m] ?? m;

export const report = (e: unknown) => toast(said((e as Error)?.message ?? String(e)), 'error');

/** Un appel dont l'erreur est dite ; faux : refusé. */
export const call = (method: string, path: string, body?: unknown) =>
  api(method, path, body).then(
    () => true,
    (e) => (report(e), false),
  );
