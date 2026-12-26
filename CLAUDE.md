# Strata Extract

Prend une vidéo sur un site internet, la met au format d'un profil du Core, l'envoie vers ses serveurs.
Plugin du Core (contrat : `StrataCore/docs/APPLIS.md`). Rust (axum) + React (`web/`, @strata/ui).
Textes et commits en français.

- `src/videos.rs` : `videos.json`, deux files (`start` : 2 extractions, 1 conversion), envois. États
  `wait → download → taken → convert → ready | error` ; un arrêt remet en `wait`. Une vidéo effacée en
  cours est rangée par son fil (`end`).
- `src/ytdlp.rs` : yt-dlp (`<données>/bin`, installé et mis à jour seul) ; `reason` ramène ses erreurs à
  quelques phrases, traduites dans `web/src/api.ts`. `src/encode.rs` : ffmpeg, les arguments viennent du
  profil (`ffmpeg`), seul `-vf` est remplacé par le cadrage. `src/proc.rs` : tout programme passe par là
  (groupe, `nice`, arrêt).
- `src/looks.rs` : la fenêtre « Extraire » (petite version, bande d'images), jetée à la fermeture.
- `src/accounts.rs` : comptes, jamais rendus ni passés sur une ligne de commande.
- `src/site.rs` : `check` refuse les adresses de ce serveur (l'API du Core y répond sans session).
- `web/src` : `App.tsx`, `Side.tsx`, `Extract.tsx` (fenêtre), `Accounts.tsx` (`/comptes`, onglet du Core).

## Essais

- `cargo fmt --check`, `cargo clippy --release --all-targets -- -D warnings`, `cargo test --release`
  (ffmpeg requis ; `src/api/tests.rs` simule yt-dlp et le Core).
- Web : `cd web && npm run build`.
- Release : Actions › Release (`workflow_dispatch`, `inputs[version]`).
