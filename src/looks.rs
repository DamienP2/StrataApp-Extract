//! Regarder une page avant de l'extraire : ce qu'elle dit, puis une petite version à lire et une
//! bande d'images. Jeté quand la fenêtre se ferme, ou au bout de deux heures.
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use crate::{encode, new_id, proc::Stop, ytdlp::Meta, App};

const KEPT: Duration = Duration::from_secs(2 * 3600);

struct Look {
    id: String,
    url: String,
    at: Instant,
    stop: Stop,
    meta: Option<Meta>,
    error: Option<String>,
    /// La petite version : prête, ou impossible.
    preview: Option<Result<(), String>>,
    strip: bool,
}

pub struct Looks {
    dir: PathBuf,
    list: Mutex<Vec<Look>>,
}

impl Looks {
    /// `dir` : à elles seules, vidé au départ.
    pub fn open(dir: PathBuf) -> Looks {
        let _ = std::fs::remove_dir_all(&dir);
        Looks { dir, list: Mutex::new(Vec::new()) }
    }

    fn change(&self, id: &str, f: impl FnOnce(&mut Look)) {
        if let Some(l) = self.list.lock().unwrap().iter_mut().find(|l| l.id == id) {
            f(l);
        }
    }

    /// Regarde une page (sans attendre) ; rend l'identifiant à suivre.
    pub fn start(app: &Arc<App>, url: String) -> Result<String, String> {
        let s = &app.looks;
        let old: Vec<String> = {
            let l = s.list.lock().unwrap();
            l.iter().filter(|l| l.at.elapsed() > KEPT).map(|l| l.id.clone()).collect()
        };
        old.iter().for_each(|id| s.close(id));
        let id = new_id();
        let dir = s.dir.join(&id);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let stop: Stop = Arc::new(AtomicBool::new(false));
        s.list.lock().unwrap().push(Look {
            id: id.clone(),
            url: url.clone(),
            at: Instant::now(),
            stop: stop.clone(),
            meta: None,
            error: None,
            preview: None,
            strip: false,
        });
        let (app, me) = (app.clone(), id.clone());
        std::thread::spawn(move || {
            let s = &app.looks;
            let meta = match app.ytdlp().look(&url, &dir, &stop) {
                Ok(m) => m,
                Err(e) => return s.change(&me, |l| l.error = Some(e)),
            };
            s.change(&me, |l| l.meta = Some(meta.clone()));
            let small = match app.ytdlp().preview(&url, &dir, &stop) {
                Ok(p) => p,
                Err(e) => return s.change(&me, |l| l.preview = Some(Err(e))),
            };
            let real = encode::probe(&small).map(|i| i.duration).unwrap_or(0.0);
            s.change(&me, |l| {
                l.preview = Some(Ok(()));
                // La durée du fichier, plus juste que celle que dit la page.
                if let Some(m) = l.meta.as_mut().filter(|_| real > 0.0) {
                    m.duration = real;
                }
            });
            if meta.video {
                let thumb = dir.join("thumb.jpg");
                if !thumb.is_file() {
                    let _ = encode::picture_at(&small, real * 0.2, &thumb, &stop);
                }
                let ok = encode::strip(&small, real, &dir.join("strip.jpg"), &stop).is_ok();
                s.change(&me, |l| l.strip = ok);
            }
        });
        Ok(id)
    }

    pub fn view(&self, id: &str) -> Option<Value> {
        let l = self.list.lock().unwrap();
        let l = l.iter().find(|l| l.id == id)?;
        let dir = self.dir.join(id);
        Some(json!({
            "id": l.id, "url": l.url, "site": crate::site::name(&l.url), "meta": l.meta, "error": l.error,
            "preview": match &l.preview { None => "wait", Some(Ok(())) => "ok", Some(Err(_)) => "none" },
            "strip": l.strip, "thumb": dir.join("thumb.jpg").is_file(),
        }))
    }

    /// Un fichier d'un regard encore ouvert.
    pub fn file(&self, id: &str, name: &str) -> Option<PathBuf> {
        self.list.lock().unwrap().iter().find(|l| l.id == id)?;
        Some(self.dir.join(id).join(name)).filter(|p| p.is_file())
    }

    /// Ce que disait la page, si c'est bien celle-là, et où est son image.
    pub fn meta(&self, id: &str, url: &str) -> Option<(Meta, PathBuf)> {
        let l = self.list.lock().unwrap();
        let m = l.iter().find(|l| l.id == id && l.url == url)?.meta.clone()?;
        Some((m, self.dir.join(id).join("thumb.jpg")))
    }

    pub fn close(&self, id: &str) {
        let mut l = self.list.lock().unwrap();
        let Some(i) = l.iter().position(|l| l.id == id) else { return };
        l.remove(i).stop.store(true, Ordering::SeqCst);
        drop(l);
        let dir: &Path = &self.dir.join(id);
        let _ = std::fs::remove_dir_all(dir);
    }
}
