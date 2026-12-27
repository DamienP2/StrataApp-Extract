# Strata Extract

Un plugin de Strata : on colle le lien d'une page (YouTube, TikTok, Facebook, Instagram, X, ou tout
autre site que lit yt-dlp), Extract en prend la vidéo, la met au format d'un **profil du Core**
(*Production › Profils*) et l'envoie vers un **serveur de fichiers**, où Air et les autres plugins la
prennent.

## Extraire

- **Un lien** ouvre la fenêtre : lecture, IN / OUT (glisser les bords, ou `I` et `O`), nom, profil,
  cadrage quand l'image n'a pas la forme du profil (bandes, fond flou, recadrer), serveur, dossier.
- **Plusieurs liens** collés d'un coup partent directement, avec les derniers réglages.
- La meilleure source jusqu'à la taille du profil est prise, puis convertie. Un profil **Son**
  n'extrait que le son.
- Deux extractions à la fois, une conversion à la fois, derrière le reste du serveur (`nice`). Un
  arrêt en cours de route : tout reprend au départ suivant.
- La page, l'auteur, le lien et la date restent avec chaque vidéo. Supprimer une vidéo ici laisse les
  copies déjà envoyées.

## Réglages (dans le Core)

- **Fichiers** : la place des vidéos et les serveurs où Extract envoie.
- **Droits** : un par geste (`src/user.rs`) : extraire (et réessayer), télécharger, renommer et
  supprimer les siennes, celles des autres, envoyer vers un serveur (dès l'extraction aussi), gérer les
  comptes des sites. Une vidéo d'avant la 0.1.1 compte comme celle d'un autre.
- **Comptes** : pour les sites qui demandent une connexion, un fichier `cookies.txt` (exporté d'un
  navigateur connecté) ou un identifiant. Gardés sur le serveur (`accounts.json`, lisible du seul
  service), jamais rendus à la page. YouTube demande souvent un compte à un serveur.

## Limites

Pas de vidéos protégées (DRM), ni de directs. Les droits de diffusion sont à vérifier par la rédaction.

## Sous le capot

- `yt-dlp` : téléchargé dans `<données>/bin` (empreinte vérifiée), mis à jour chaque jour ; sinon celui
  du Core. `ffmpeg` : celui du serveur.
- `src/ytdlp.rs` lire et prendre une page, `src/encode.rs` le format, `src/videos.rs` la liste, les
  files et les envois, `src/looks.rs` la fenêtre, `src/accounts.rs` les comptes, `src/site.rs` les
  adresses acceptées (jamais celles de ce serveur), `src/strata.rs` ce que demande le Core.

```sh
cd web && npm ci && npm run build && cd ..
cargo test                                  # ffmpeg doit être là ; yt-dlp est simulé
STRATA_EXTRACT_DEV=1 STRATA_CORE_URL=http://127.0.0.1:8080 cargo run   # http://127.0.0.1:8112
```
