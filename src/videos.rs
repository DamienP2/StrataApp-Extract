//! Les vidéos : leur liste (`videos.json`), à qui elles sont et avec qui elles sont partagées, les
//! deux files (deux extractions et deux conversions à la fois), les envois vers les serveurs. Une vidéo a son dossier dans l'espace `videos` : le
//! fichier au format du profil, son image, et une petite version quand le navigateur ne lit pas le
//! format.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};

use crate::{
    encode::{self, Cut, Framing, Info},
    now_ms, proc,
    proc::Stop,
    user::{self, User},
    ytdlp::{Meta, PAGE},
    App,
};

const WORKERS: usize = 2;
/// Deux conversions à la fois : une courte n'attend pas la fin d'une longue.
const CONVERTERS: usize = 2;
/// Autant de vidéos prises et pas encore converties : les extractions attendent (le disque).
const AHEAD: usize = 8;
const WORK: &str = "work";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    Wait,
    Download,
    /// Prise, attend sa conversion.
    Taken,
    Convert,
    Ready,
    Error,
}

/// Un envoi vers un serveur de fichiers.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Sent {
    pub server: String,
    /// Le nom du serveur, tel qu'il était.
    pub name: String,
    pub dir: String,
    /// Le nom du fichier là-bas.
    pub file: String,
    /// `wait`, `ok`, `error`.
    pub state: String,
    pub error: String,
}

/// Avec qui une vidéo est partagée : tous, ou des groupes du Core ; sinon personne.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Share {
    pub all: bool,
    pub groups: Vec<String>,
}

/// Une vidéo d'avant le partage : tous la voyaient, tous la gardent.
fn before() -> Share {
    Share { all: true, groups: Vec::new() }
}

/// Ce qu'une personne peut faire d'une vidéo.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct May {
    /// Renommer, supprimer.
    pub change: bool,
    pub share: bool,
    pub send: bool,
    pub download: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Video {
    pub id: String,
    pub url: String,
    pub site: String,
    /// Le nom donné (vide : pas encore lu, celui de la page le remplit).
    pub name: String,
    pub meta: Meta,
    pub profile: String,
    /// Le nom et le détail du profil, tels qu'ils étaient à la conversion.
    pub profile_name: String,
    pub format: String,
    pub framing: Framing,
    /// IN et OUT, en secondes.
    pub start: f64,
    pub end: Option<f64>,
    pub state: State,
    pub error: String,
    pub sent: Vec<Sent>,
    pub by: String,
    /// L'identifiant de qui l'a demandée (vide : d'avant qu'on le garde).
    pub owner: String,
    #[serde(default = "before")]
    pub share: Share,
    pub at: i64,
    /// Le nom du fichier dans son dossier, sa taille, ce qu'il contient.
    pub file: String,
    pub size: u64,
    pub info: Info,
    /// Une petite version à lire (`preview.mp4`) ; sinon le fichier lui-même.
    pub small: bool,
    pub picture: bool,
}

impl Video {
    pub fn mine(&self, me: &User) -> bool {
        !self.owner.is_empty() && self.owner == me.id
    }

    /// Partagée avec cette personne (la sienne ne l'est pas).
    fn shared_with(&self, me: &User) -> bool {
        !self.mine(me) && (self.share.all || self.share.groups.iter().any(|g| me.groups.contains(g)))
    }

    /// La voit-elle ?
    pub fn seen(&self, me: &User) -> bool {
        self.mine(me) || self.shared_with(me) || me.can(user::OTHERS)
    }

    pub fn may(&self, me: &User) -> May {
        let (mine, others) = (self.mine(me), me.can(user::OTHERS));
        May {
            change: others || (mine && me.can(user::OWN)),
            share: others || (mine && me.can(user::SHARE)),
            send: self.seen(me) && me.can(user::SEND),
            download: self.seen(me) && me.can(user::DOWNLOAD),
        }
    }

    /// Ce que cette personne en voit.
    fn view(&self, me: &User) -> Value {
        let mut v = json!(self);
        let may = self.may(me);
        v["mine"] = json!(self.mine(me));
        v["sharedWithMe"] = json!(self.shared_with(me));
        v["may"] = json!(may);
        if !may.share && !self.mine(me) {
            v["share"] = json!(Share::default());
        }
        v
    }
}

/// Où en est une vidéo : la part faite (0 à 1), le débit (octets par seconde).
type Progress = HashMap<String, (f64, f64)>;

pub struct Videos {
    pub dir: PathBuf,
    file: PathBuf,
    list: Mutex<Vec<Video>>,
    progress: Mutex<Progress>,
    stops: Mutex<HashMap<String, Stop>>,
    version: AtomicU64,
    full: AtomicBool,
}

/// Une vidéo demandée.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Ask {
    pub url: String,
    /// Le regard ouvert sur la page (`looks`), s'il y en a un.
    pub look: String,
    pub name: String,
    pub profile: String,
    pub framing: Framing,
    pub start: f64,
    pub end: Option<f64>,
    /// Le serveur où l'envoyer une fois prête (vide : aucun), et le dossier.
    pub server: String,
    pub dir: String,
}

/// Un nom de fichier sûr partout (Windows, SMB) à partir du nom d'une vidéo.
pub fn file_name(name: &str, ext: &str) -> String {
    let s: String =
        name.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { ' ' } else { c }).take(110).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let s = s.trim_matches(|c: char| c == '.' || c == ' ');
    format!("{}.{ext}", if s.is_empty() { "Video" } else { s })
}

/// Un nom donné par quelqu'un.
pub fn clean_name(n: &str) -> String {
    let n: String = n.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    n.trim().chars().take(200).collect()
}

/// Un dossier sur un serveur : relatif, sans remonter.
pub fn clean_dir(d: &str) -> Result<String, String> {
    let d = d.trim().trim_matches('/');
    let parts: Vec<&str> = d.split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
    let bad = |p: &&str| *p == ".." || *p == "." || p.contains('\\') || p.chars().any(char::is_control);
    if d.chars().count() > 300 || parts.iter().any(bad) {
        return Err("the folder is not valid".into());
    }
    Ok(parts.join("/"))
}

impl Videos {
    pub fn open(dir: PathBuf, data: &Path) -> Videos {
        if let Err(e) = std::fs::create_dir_all(dir.join(WORK)) {
            tracing::error!("ERROR cannot create {}: {e}", dir.display());
        }
        let file = data.join("videos.json");
        let mut list: Vec<Video> = match std::fs::read(&file) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
                // Jamais écrasée : gardée à côté.
                tracing::error!("ERROR {}: {e}", file.display());
                let _ = std::fs::rename(&file, file.with_extension("json.bad"));
                Vec::new()
            }),
            Err(_) => Vec::new(),
        };
        for v in &mut list {
            // Extract s'est arrêté pendant : reprise là où elle en était.
            if matches!(v.state, State::Download | State::Taken | State::Convert) {
                v.state = State::Wait;
            }
            for s in v.sent.iter_mut().filter(|s| s.state == "wait" && v.state == State::Ready) {
                (s.state, s.error) = ("error".into(), "stopped".into());
            }
        }
        // Les restes d'une vidéo effacée pendant qu'Extract s'arrêtait.
        for e in std::fs::read_dir(dir.join(WORK)).into_iter().flatten().flatten() {
            if !list.iter().any(|v| e.file_name() == *v.id && v.state != State::Ready) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        Videos {
            dir,
            file,
            list: Mutex::new(list),
            progress: Mutex::default(),
            stops: Mutex::default(),
            version: AtomicU64::new(1),
            full: AtomicBool::new(false),
        }
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::SeqCst)
    }

    pub fn touch(&self) {
        self.version.fetch_add(1, Ordering::SeqCst);
    }

    #[cfg(test)]
    pub fn list(&self) -> Vec<Video> {
        self.list.lock().unwrap().clone()
    }

    /// Celles que cette personne voit.
    pub fn seen(&self, me: &User) -> Vec<Value> {
        self.list.lock().unwrap().iter().filter(|v| v.seen(me)).map(|v| v.view(me)).collect()
    }

    pub fn get(&self, id: &str) -> Option<Video> {
        self.list.lock().unwrap().iter().find(|v| v.id == id).cloned()
    }

    /// L'avancement de celles que cette personne voit.
    pub fn progress(&self, me: &User) -> Value {
        let mut p = self.progress.lock().unwrap().clone();
        if !p.is_empty() {
            let l = self.list.lock().unwrap();
            p.retain(|id, _| l.iter().any(|v| v.id == *id && v.seen(me)));
        }
        // Au millième : rien n'est envoyé aux pages quand rien ne bouge.
        let l = p.iter().map(|(id, (p, s))| (id.clone(), json!([(p * 1000.0).round() / 1000.0, s.round()])));
        Value::Object(l.collect())
    }

    /// Change la liste et l'enregistre.
    fn change<T>(&self, f: impl FnOnce(&mut Vec<Video>) -> T) -> T {
        let mut l = self.list.lock().unwrap();
        let r = f(&mut l);
        let tmp = self.file.with_extension("json.tmp");
        let done = std::fs::write(&tmp, serde_json::to_vec_pretty(&*l).unwrap_or_default())
            .and_then(|_| std::fs::rename(&tmp, &self.file));
        if let Err(e) = done {
            tracing::error!("ERROR {}: {e}", self.file.display());
        }
        drop(l);
        self.touch();
        r
    }

    /// Change une vidéo ; false : elle n'est plus là.
    pub fn edit(&self, id: &str, f: impl FnOnce(&mut Video)) -> bool {
        self.change(|l| l.iter_mut().find(|v| v.id == id).map(f).is_some())
    }

    pub fn folder(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }

    fn work(&self, id: &str) -> PathBuf {
        self.dir.join(WORK).join(id)
    }

    pub fn path(&self, v: &Video) -> Option<PathBuf> {
        (v.state == State::Ready).then(|| self.folder(&v.id).join(&v.file)).filter(|p| p.is_file())
    }

    /// Le Core dit que la place manque (ou qu'elle est revenue).
    pub fn set_full(&self, full: bool) {
        self.full.store(full, Ordering::SeqCst);
        if full {
            // Ce qui écrit s'arrête ; « Réessayer » le reprendra.
            self.stops.lock().unwrap().values().for_each(|s| s.store(true, Ordering::SeqCst));
        }
        self.touch();
    }

    pub fn full(&self) -> bool {
        self.full.load(Ordering::SeqCst)
    }

    /// Efface une vidéo (en cours : arrêtée) et ses fichiers ici ; ceux des serveurs restent.
    pub fn remove(&self, id: &str) -> bool {
        let was = self.change(|l| l.iter().position(|v| v.id == id).map(|i| l.remove(i).state));
        if let Some(s) = self.stops.lock().unwrap().get(id) {
            s.store(true, Ordering::SeqCst);
        }
        // En cours : son fil l'arrête, puis range derrière lui (`end`).
        if !matches!(was, None | Some(State::Download | State::Convert)) {
            self.clear(id);
        }
        was.is_some()
    }

    fn clear(&self, id: &str) {
        for d in [self.folder(id), self.work(id)] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// Remet une vidéo en échec dans la file.
    pub fn retry(&self, id: &str) -> bool {
        self.change(|l| match l.iter_mut().find(|v| v.id == id && v.state == State::Error) {
            Some(v) => {
                (v.state, v.error) = (State::Wait, String::new());
                true
            }
            None => false,
        })
    }

    /// Prend la plus ancienne vidéo de la file.
    fn take(&self) -> Option<(Video, Stop)> {
        let count = |s: State| self.list.lock().unwrap().iter().filter(|v| v.state == s).count();
        if self.full() || count(State::Wait) == 0 || count(State::Taken) >= AHEAD {
            return None;
        }
        self.change(|l| {
            // En tête de liste : la plus récente.
            let v = l.iter_mut().rev().find(|v| v.state == State::Wait)?;
            v.state = State::Download;
            let stop: Stop = Arc::new(AtomicBool::new(false));
            self.stops.lock().unwrap().insert(v.id.clone(), stop.clone());
            self.progress.lock().unwrap().insert(v.id.clone(), (0.0, 0.0));
            Some((v.clone(), stop))
        })
    }
}

/// Demande une vidéo.
pub fn add(app: &App, a: Ask, me: &User) -> Result<Video, String> {
    let url = crate::site::check(&a.url, app.local_sites)?;
    let p = app.core.profile(&a.profile)?;
    if a.start < 0.0 || !a.start.is_finite() || a.end.is_some_and(|e| !e.is_finite() || e - a.start < 0.04) {
        return Err("nothing between IN and OUT".into());
    }
    let mut sent = Vec::new();
    if !a.server.is_empty() {
        let dir = clean_dir(&a.dir)?;
        sent.push(Sent {
            name: server_name(app, &a.server)?,
            server: a.server,
            dir,
            state: "wait".into(),
            ..Sent::default()
        });
    }
    // La limite donnée par le Core, tenue sans rien effacer.
    let limit = app.core.runtime()?["storage"]["videos"]["limit"].as_u64().unwrap_or(0);
    let used: u64 = app.videos.list.lock().unwrap().iter().map(|v| v.size).sum();
    if app.videos.full() || (limit > 0 && used >= limit) {
        return Err("the storage is full".into());
    }
    let looked = app.looks.meta(&a.look, &url);
    let mut v = Video {
        id: crate::new_id(),
        site: crate::site::name(&url),
        name: clean_name(&a.name),
        profile: a.profile,
        profile_name: p["name"].as_str().unwrap_or("").into(),
        format: p["summary"].as_str().unwrap_or("").into(),
        framing: a.framing,
        start: a.start,
        end: a.end,
        sent,
        by: me.shown(),
        owner: me.id.clone(),
        at: now_ms(),
        url,
        ..Video::default()
    };
    if let Some((m, thumb)) = looked {
        if v.name.is_empty() {
            v.name = m.title.clone();
        }
        v.meta = m;
        let dir = app.videos.folder(&v.id);
        v.picture = std::fs::create_dir_all(&dir).is_ok() && std::fs::copy(&thumb, dir.join("thumb.jpg")).is_ok();
        // La page déjà lue n'est pas relue.
        let _ = std::fs::copy(thumb.with_file_name(PAGE), dir.join(PAGE));
    }
    app.videos.change(|l| l.insert(0, v.clone()));
    if !a.look.is_empty() {
        app.looks.close(&a.look);
    }
    Ok(v)
}

fn server_name(app: &App, id: &str) -> Result<String, String> {
    app.core.runtime()?["sends"]
        .as_array()
        .and_then(|l| l.iter().find(|s| s["id"] == id))
        .map(|s| s["name"].as_str().unwrap_or(id).to_string())
        .ok_or_else(|| "this file server is not allowed for Extract".into())
}

/// Une vidéo prise sur son site, à mettre au format de son profil.
struct Job {
    v: Video,
    stop: Stop,
    src: PathBuf,
}

/// Les fils des deux files.
pub fn start(app: &Arc<App>) {
    let (tx, rx) = mpsc::channel::<Job>();
    let rx = Arc::new(Mutex::new(rx));
    for _ in 0..WORKERS {
        let (app, tx) = (app.clone(), tx.clone());
        std::thread::spawn(move || {
            while !proc::closing() {
                let Some((v, stop)) = app.videos.take() else {
                    std::thread::sleep(Duration::from_millis(300));
                    continue;
                };
                let id = v.id.clone();
                match download(&app, v, &stop) {
                    Ok((v, src)) => {
                        app.videos.progress.lock().unwrap().remove(&id);
                        app.videos.edit(&id, |x| x.state = State::Taken);
                        if tx.send(Job { v, stop, src }).is_err() {
                            return;
                        }
                    }
                    Err(e) => end(&app, &id, Err(e)),
                }
            }
        });
    }
    for _ in 0..CONVERTERS {
        let (app, rx) = (app.clone(), rx.clone());
        std::thread::spawn(move || loop {
            let next = rx.lock().unwrap().recv();
            let Ok(j) = next else { return };
            let r = convert(&app, &j);
            end(&app, &j.v.id, r);
        });
    }
}

/// La fin d'une vidéo : prête (elle part vers son serveur), en échec, ou effacée entre-temps.
fn end(app: &Arc<App>, id: &str, r: Result<(), String>) {
    if proc::closing() {
        // Extract s'arrête : elle reste dans la file, reprise au prochain départ.
        return;
    }
    let s = &app.videos;
    s.stops.lock().unwrap().remove(id);
    s.progress.lock().unwrap().remove(id);
    match r {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(s.work(id));
            for i in 0..s.get(id).map_or(0, |v| v.sent.len()) {
                send(app, id, i);
            }
        }
        Err(e) => {
            let e = if s.full() { "the storage is full".into() } else { e };
            tracing::warn!("WARN {id}: {e}");
            s.edit(id, |v| (v.state, v.error) = (State::Error, e));
        }
    }
    if s.get(id).is_none() {
        s.clear(id);
    }
}

/// Lit la page si ce n'est pas fait, puis prend la vidéo : la rend avec son fichier.
fn download(app: &App, mut v: Video, stop: &AtomicBool) -> Result<(Video, PathBuf), String> {
    let s = &app.videos;
    let (id, work, dir) = (v.id.clone(), s.work(&v.id), s.folder(&v.id));
    std::fs::create_dir_all(&work).and_then(|_| std::fs::create_dir_all(&dir)).map_err(|e| e.to_string())?;
    let p = app.core.profile(&v.profile)?;
    if v.meta.title.is_empty() {
        v.meta = app.ytdlp().look(&v.url, &dir, stop)?;
        s.edit(&id, |x| {
            if x.name.is_empty() {
                x.name = v.meta.title.clone();
            }
            x.meta = v.meta.clone();
            x.picture = dir.join("thumb.jpg").is_file();
        });
    }
    let on = |part: f64, speed: f64| {
        s.progress.lock().unwrap().insert(id.clone(), (part, speed));
    };
    let page = dir.join(PAGE);
    let again = page.is_file() || std::fs::read_dir(&work).is_ok_and(|mut l| l.next().is_some());
    let take = || app.ytdlp().download(&v.url, &page, &work, encode::lines(&p), encode::codec(&p), stop, on);
    let src = match take() {
        // Les morceaux d'une prise coupée net ne se recollent pas toujours, une page lue il y a
        // longtemps n'est plus bonne : reprise de zéro.
        Err(e) if again && !stop.load(Ordering::SeqCst) && !proc::closing() => {
            tracing::info!("{id}: {e}, taken again from the start");
            let _ = std::fs::remove_file(&page);
            std::fs::remove_dir_all(&work).and_then(|_| std::fs::create_dir_all(&work)).map_err(|e| e.to_string())?;
            take()?
        }
        r => r?,
    };
    let _ = std::fs::remove_file(&page);
    Ok((v, src))
}

/// Met une vidéo prise au format de son profil.
fn convert(app: &App, Job { v, stop, src }: &Job) -> Result<(), String> {
    let s = &app.videos;
    if stop.load(Ordering::SeqCst) {
        return Err("stopped".into());
    }
    let (id, work, dir) = (&v.id, s.work(&v.id), s.folder(&v.id));
    let on = |part: f64| {
        s.progress.lock().unwrap().insert(id.clone(), (part, 0.0));
    };
    on(0.0);
    s.edit(id, |x| x.state = State::Convert);
    // Le profil tel qu'il est maintenant.
    let p = app.core.profile(&v.profile)?;
    let ext: String = p["ext"].as_str().unwrap_or("mp4").chars().filter(char::is_ascii_alphanumeric).collect();
    let made = work.join(format!("made.{ext}"));
    encode::convert(&p, src, Cut { start: v.start, end: v.end }, v.framing, &made, stop, on)?;
    let info = encode::probe(&made)?;
    let small = !info.plays();
    if small {
        encode::preview(&made, &work.join("preview.mp4"), stop)?;
    }
    let thumb = dir.join("thumb.jpg");
    if !info.video.is_empty() {
        let _ = encode::picture_at(&made, info.duration * 0.2, &thumb, stop);
    }
    let file = format!("video.{ext}");
    std::fs::rename(&made, dir.join(&file)).map_err(|e| e.to_string())?;
    if small {
        std::fs::rename(work.join("preview.mp4"), dir.join("preview.mp4")).map_err(|e| e.to_string())?;
    }
    let size = dir.join(&file).metadata().map(|m| m.len()).unwrap_or(0);
    s.edit(id, |x| {
        (x.state, x.error, x.at) = (State::Ready, String::new(), now_ms());
        (x.file, x.size, x.info, x.small) = (file, size, info, small);
        x.picture = thumb.is_file();
        x.profile_name = p["name"].as_str().unwrap_or("").into();
        x.format = p["summary"].as_str().unwrap_or("").into();
    });
    Ok(())
}

/// Demande l'envoi d'une vidéo prête vers un serveur.
pub fn ask_send(app: &Arc<App>, id: &str, server: &str, dir: &str) -> Result<(), String> {
    let new = Sent {
        name: server_name(app, server)?,
        server: server.into(),
        dir: clean_dir(dir)?,
        state: "wait".into(),
        ..Sent::default()
    };
    let at = app.videos.change(|l| {
        let v = l.iter_mut().find(|v| v.id == id && v.state == State::Ready).ok_or("this video is not ready")?;
        match v.sent.iter().position(|s| s.server == server) {
            Some(i) if v.sent[i].state == "wait" => Err("already being sent"),
            Some(i) => {
                v.sent[i] = new;
                Ok(i)
            }
            None => {
                v.sent.push(new);
                Ok(v.sent.len() - 1)
            }
        }
    })?;
    send(app, id, at);
    Ok(())
}

/// Confie un envoi au Core et le suit.
fn send(app: &Arc<App>, id: &str, at: usize) {
    let (app, id) = (app.clone(), id.to_string());
    std::thread::spawn(move || {
        let Some(v) = app.videos.get(&id) else { return };
        let Some(s) = v.sent.get(at).cloned() else { return };
        let r = copy(&app, &v, &s);
        app.videos.edit(&id, |v| {
            // L'envoi de ce serveur, s'il n'a pas été redemandé depuis.
            if let Some(x) = v.sent.iter_mut().find(|x| **x == s) {
                match r {
                    Ok(name) => (x.state, x.file) = ("ok".into(), name),
                    Err(e) => (x.state, x.error) = ("error".into(), e),
                }
            }
        });
    });
}

fn copy(app: &App, v: &Video, s: &Sent) -> Result<String, String> {
    let file = app.videos.path(v).ok_or("this video is not ready")?;
    let ext = file.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let base = format!("/api/apps/{}/sends", crate::core::app_id());
    let ask = json!({ "server": s.server, "file": file, "dir": s.dir, "name": file_name(&v.name, &ext) });
    let r = app.core.post(&base, &ask)?;
    let job = r["id"].as_str().ok_or("the Core did not take the file")?.to_string();
    let mut lost = 0;
    loop {
        std::thread::sleep(Duration::from_millis(700));
        if proc::closing() {
            return Err("stopped".into());
        }
        match app.core.get(&format!("{base}/{job}")) {
            Ok(r) => {
                lost = 0;
                match r["state"].as_str() {
                    Some("done") => return Ok(r["name"].as_str().unwrap_or("").to_string()),
                    Some("error") => return Err(r["error"].as_str().unwrap_or("the copy failed").to_string()),
                    _ => {}
                }
            }
            Err(e) if lost > 20 => return Err(e),
            Err(_) => lost += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_folders() {
        assert_eq!(file_name("But : la 93ᵉ / tribune ?", "mp4"), "But la 93ᵉ tribune.mp4");
        assert_eq!(file_name(" ..", "mxf"), "Video.mxf");
        assert_eq!(file_name(&"é".repeat(300), "mp4").chars().count(), 114);
        assert_eq!(clean_dir("/Web//2026-12-26/ ").unwrap(), "Web/2026-12-26");
        assert_eq!(clean_dir("").unwrap(), "");
        for d in ["../x", "a/../b", "a\\..\\b", "a\nb/c"] {
            assert!(clean_dir(d).is_err(), "{d}");
        }
    }

    #[test]
    fn who_sees_it() {
        let me = |id: &str, rights: &[&str], groups: &[&str]| User {
            id: id.into(),
            rights: rights.iter().map(|r| r.to_string()).collect(),
            groups: groups.iter().map(|r| r.to_string()).collect(),
            ..User::default()
        };
        let (ann, bob) =
            (me("a", &[user::OWN, user::SHARE, user::SEND], &[]), me("b", &[user::OWN, user::DOWNLOAD], &["jt"]));
        let chief = me("c", &[user::OTHERS], &[]);
        let mut v = Video { owner: "a".into(), ..Video::default() };
        // Privée : à elle, et à qui gère celles des autres.
        assert!(v.seen(&ann) && !v.seen(&bob) && v.seen(&chief));
        assert_eq!(v.may(&ann), May { change: true, share: true, send: true, download: false });
        assert_eq!(v.may(&bob), May { change: false, share: false, send: false, download: false });
        assert!(v.may(&chief).change && v.may(&chief).share);
        v.share.groups = vec!["jt".into()];
        assert!(v.seen(&bob) && !v.seen(&me("d", &[], &["sport"])));
        assert_eq!(v.may(&bob), May { change: false, share: false, send: false, download: true });
        let said = v.view(&bob);
        assert_eq!(
            (&said["mine"], &said["sharedWithMe"], &said["share"]["groups"]),
            (&json!(false), &json!(true), &json!([]))
        );
        assert_eq!(v.view(&ann)["share"]["groups"], json!(["jt"]));
        // D'avant le partage : tous la gardent ; sans propriétaire, elle n'est à personne.
        let old: Video = serde_json::from_value(json!({ "id": "x" })).unwrap();
        assert!(old.share.all && old.seen(&bob) && !old.mine(&User::default()));
    }

    #[test]
    fn kept_and_taken_back() {
        let d = std::env::temp_dir().join(format!("extract-vid-{}", crate::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        let s = Videos::open(d.join("v"), &d);
        for id in ["a", "b"] {
            s.change(|l| l.insert(0, Video { id: id.into(), ..Video::default() }));
        }
        // La plus ancienne d'abord ; reprise après un arrêt.
        let (v, stop) = s.take().unwrap();
        assert_eq!(v.id, "a");
        assert_eq!(s.get("a").unwrap().state, State::Download);
        assert_eq!(Videos::open(d.join("v"), &d).get("a").unwrap().state, State::Wait);
        // Pleine : rien de neuf ne part, ce qui écrit s'arrête.
        s.set_full(true);
        assert!(stop.load(Ordering::SeqCst) && s.take().is_none());
        s.set_full(false);
        // Prise, elle attend sa conversion : effacée, elle ne laisse rien.
        std::fs::create_dir_all(s.work("a")).unwrap();
        s.edit("a", |v| v.state = State::Taken);
        assert!(s.remove("a") && !s.remove("a") && !s.work("a").exists());
        s.edit("b", |v| v.state = State::Error);
        assert!(s.retry("b") && !s.retry("b"));
        assert_eq!(s.take().unwrap().0.id, "b");
        std::fs::write(d.join("videos.json"), "{").unwrap();
        assert!(Videos::open(d.join("v"), &d).list().is_empty());
        assert!(d.join("videos.json.bad").is_file());
        let _ = std::fs::remove_dir_all(d);
    }
}
