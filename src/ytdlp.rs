//! yt-dlp : lire une page (titre, auteur, durée, image), en prendre une petite version à regarder,
//! puis la vidéo entière. Le programme est celui d'Extract (`<données>/bin/yt-dlp`, téléchargé et
//! tenu à jour), sinon celui du Core ou du système.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::Duration,
};

use crate::{
    accounts::Accounts,
    encode,
    proc::{self, Fail},
};

/// Ce que dit la page.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Meta {
    pub title: String,
    pub author: String,
    /// L'adresse de la page.
    pub link: String,
    /// La date de publication (AAAA-MM-JJ).
    pub published: String,
    /// En secondes (0 : pas dite).
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    /// Images par seconde, et le poids de la vidéo entière en octets (0 : pas dits).
    pub fps: f64,
    pub bytes: u64,
    /// Une image, ou seulement du son.
    pub video: bool,
}

/// Ce que la page a dit, gardé pour ne pas la relire (`--load-info-json`).
pub const PAGE: &str = "page.json";
pub const LOGIN: &str = "this page needs an account";
const RELEASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";

fn on_path(prog: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(prog).is_file()))
}

fn own(data: &Path) -> PathBuf {
    data.join("bin/yt-dlp")
}

/// Le programme à lancer.
fn program(data: &Path) -> PathBuf {
    // <données du Core>/app-data/extract → <données du Core>/bin/yt-dlp, tenu à jour par le Core.
    let core = data.ancestors().nth(2).map(own);
    std::env::var_os("STRATA_YTDLP")
        .map(PathBuf::from)
        .into_iter()
        .chain([own(data)])
        .chain(core)
        .find(|p| p.is_file())
        .unwrap_or_else(|| "yt-dlp".into())
}

/// Télécharge yt-dlp s'il n'y est pas, puis le tient à jour (les sites changent souvent).
pub fn keep_updated(data: PathBuf) {
    if std::env::var_os("STRATA_YTDLP").is_some() {
        return;
    }
    std::thread::spawn(move || loop {
        let there = own(&data).is_file();
        let done = if there {
            let stop = AtomicBool::new(false);
            let mut c = Command::new(own(&data));
            c.args(["--ignore-config", "-U"]);
            proc::run(&mut c, "yt-dlp : mise à jour", &stop, Some(Duration::from_secs(600)), |l| {
                if l.contains("Updated") {
                    tracing::info!("yt-dlp: {l}");
                }
            })
            .map_err(|e| format!("{e:?}"))
        } else {
            install(&data)
        };
        if let Err(e) = &done {
            tracing::warn!("WARN yt-dlp: {e}");
        }
        if proc::closing() {
            return;
        }
        // Pas encore là (serveur sans internet au départ) : réessayé plus vite.
        let wait = if done.is_ok() || there { 24 * 3600 } else { 600 };
        std::thread::sleep(Duration::from_secs(wait));
    });
}

/// Le programme autonome de la dernière version, son empreinte vérifiée.
fn install(data: &Path) -> Result<(), String> {
    let dir = data.join("bin");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tmp = dir.join("yt-dlp.new");
    let stop = AtomicBool::new(false);
    let run = |prog: &str, args: &[&str]| {
        let mut out = String::new();
        proc::run(Command::new(prog).args(args), "yt-dlp : installation", &stop, Some(Duration::from_secs(900)), |l| {
            out.push_str(l);
            out.push('\n');
        })
        .map(|_| out)
        .map_err(|e| format!("{prog}: {e:?}"))
    };
    let path = tmp.to_string_lossy().into_owned();
    run("curl", &["-fsSL", "--retry", "3", "-o", &path, &format!("{RELEASE}/yt-dlp_linux")])?;
    let sums = run("curl", &["-fsSL", "--retry", "3", &format!("{RELEASE}/SHA2-256SUMS")])?;
    let sum = run("sha256sum", &[&path])?;
    let sum = sum.split_whitespace().next().unwrap_or("-").to_string();
    let ok = sums.lines().any(|l| {
        let mut f = l.split_whitespace();
        f.next() == Some(&sum) && f.next() == Some("yt-dlp_linux")
    });
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        return Err("the checksum does not match".into());
    }
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
        .and_then(|_| std::fs::rename(&tmp, own(data)))
        .map_err(|e| e.to_string())?;
    tracing::info!("yt-dlp installed");
    Ok(())
}

pub struct Ytdlp<'a> {
    pub data: &'a Path,
    pub accounts: &'a Accounts,
}

impl Ytdlp<'_> {
    /// Lance yt-dlp sur une page (déjà lue : `page`), avec le compte de ce site s'il y en a un.
    fn run(
        &self,
        url: &str,
        page: Option<&Path>,
        args: &[String],
        stop: &AtomicBool,
        limit: Duration,
        line: impl FnMut(&str),
    ) -> Result<(), String> {
        let mut c = Command::new(program(self.data));
        c.args(["--ignore-config", "--no-warnings", "--no-playlist", "--playlist-items", "1"]);
        c.args(["--socket-timeout", "20", "--cache-dir"]).arg(self.data.join("cache"));
        // YouTube demande un moteur JavaScript : Deno par défaut, sinon Node.
        if !on_path("deno") && on_path("node") {
            c.args(["--js-runtimes", "node"]);
        }
        let lent = self.accounts.lend(url);
        if let Some(l) = &lent {
            c.args(&l.args);
        }
        c.args(args);
        match page.filter(|p| p.is_file()) {
            Some(p) => c.arg("--load-info-json").arg(p),
            None => c.arg("--").arg(url),
        };
        let task = format!("Extraction · {}", crate::site::name(url));
        let r = proc::run(&mut c, &task, stop, Some(limit), line);
        let e = match &r {
            Ok(()) => None,
            Err(Fail::Stopped) => Some("stopped".to_string()),
            Err(Fail::Missing) => Some("yt-dlp is not on this server yet".to_string()),
            Err(Fail::TimedOut) => Some("the site does not answer".to_string()),
            Err(Fail::Failed(said)) => {
                tracing::warn!("WARN yt-dlp {}: {}", crate::site::name(url), last(said));
                Some(reason(said))
            }
        };
        if let Some(l) = &lent {
            if e.is_none() || e.as_deref() == Some(LOGIN) {
                self.accounts.back(l, e.is_none());
            }
        }
        e.map_or(Ok(()), Err)
    }

    /// Lit la page ; ce qu'elle dit est gardé dans `dir/page.json`, son image dans `dir/thumb.jpg`
    /// quand elle en a une.
    pub fn look(&self, url: &str, dir: &Path, stop: &AtomicBool) -> Result<Meta, String> {
        let base = dir.join("thumb").to_string_lossy().replace('%', "%%");
        let args = [
            "-J",
            "--no-simulate",
            "--skip-download",
            "--write-thumbnail",
            "--convert-thumbnails",
            "jpg",
            "-o",
            &format!("{base}.%(ext)s"),
        ]
        .map(String::from);
        let mut doc = Value::Null;
        self.run(url, None, &args, stop, Duration::from_secs(90), |l| {
            if l.starts_with('{') {
                doc = serde_json::from_str(l).unwrap_or(Value::Null);
            }
        })?;
        let m = meta(&doc, url)?;
        let _ = std::fs::write(dir.join(PAGE), doc.to_string());
        Ok(m)
    }

    /// Une petite version que le navigateur sait lire (`dir/preview.mp4`).
    pub fn preview(&self, url: &str, dir: &Path, stop: &AtomicBool) -> Result<PathBuf, String> {
        let base = dir.join("small").to_string_lossy().replace('%', "%%");
        let args = [
            "-q",
            "-f",
            "bv*[vcodec^=avc1]+ba[acodec^=mp4a]/b[vcodec^=avc1]/bv*+ba/b",
            "-S",
            "res:360,+hdr,+br",
            "--merge-output-format",
            "mkv",
            "-N",
            "8",
            "-o",
            &format!("{base}.%(ext)s"),
        ]
        .map(String::from);
        let page = dir.join(PAGE);
        self.run(url, Some(&page), &args, stop, Duration::from_secs(3600), |_| {})?;
        let src = made(dir, "small").ok_or("nothing was downloaded")?;
        let to = dir.join("preview.mp4");
        encode::preview(&src, &to, stop)?;
        let _ = std::fs::remove_file(src);
        Ok(to)
    }

    /// La vidéo (la meilleure, jusqu'à `lines` lignes ; à qualité égale, dans le codec `codec`, plus
    /// vite converti) ou son seul son, dans `dir/source.*` ; `page` : la page si elle est déjà lue ;
    /// `on` : la part prise (0 à 1) et le débit (octets par seconde).
    #[allow(clippy::too_many_arguments)]
    pub fn download(
        &self,
        url: &str,
        page: &Path,
        dir: &Path,
        lines: Option<u32>,
        codec: &str,
        stop: &AtomicBool,
        mut on: impl FnMut(f64, f64),
    ) -> Result<PathBuf, String> {
        let base = dir.join("source").to_string_lossy().replace('%', "%%");
        let mut args: Vec<String> = match lines {
            Some(n) => vec!["-f".into(), "bv*+ba/b".into(), "-S".into(), {
                // Un site donne souvent la même image en H.264, VP9 et AV1 : H.264 se lit le plus vite.
                let codec = if codec == "hevc" { "h265" } else { "h264" };
                format!("res:{n},+hdr,fps,vcodec:{codec}")
            }],
            None => vec!["-f".into(), "ba/b".into()],
        };
        args.extend(
            [
                "--merge-output-format",
                "mkv",
                "-N",
                "16",
                "--newline",
                "--progress",
                "-q",
                "--progress-template",
                PROGRESS,
                "-o",
                &format!("{base}.%(ext)s"),
            ]
            .map(String::from),
        );
        self.run(url, Some(page), &args, stop, Duration::from_secs(12 * 3600), |l| {
            if let Some((p, s)) = progress(l) {
                on(p, s);
            }
        })?;
        made(dir, "source").ok_or_else(|| "nothing was downloaded".into())
    }
}

const PROGRESS: &str = "download:@%(progress.downloaded_bytes)s|%(progress.total_bytes)s|\
%(progress.total_bytes_estimate)s|%(progress.speed)s|%(info.vcodec)s|%(info.acodec)s";

/// La part faite et le débit. Image et son à part : l'image compte pour 92 %.
fn progress(l: &str) -> Option<(f64, f64)> {
    let f: Vec<&str> = l.strip_prefix('@')?.split('|').collect();
    let n = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok()).filter(|v| *v > 0.0);
    let part = (n(0)? / n(1).or(n(2))?).min(1.0);
    let none = |i: usize| matches!(f.get(i), Some(&"none"));
    let part = match (none(4), none(5)) {
        (false, true) => part * 0.92,
        (true, false) => 0.92 + part * 0.08,
        _ => part,
    };
    Some((part, n(3).unwrap_or(0.0)))
}

/// Le fichier `<stem>.<ext>` écrit dans `dir` (pas un morceau).
fn made(dir: &Path, stem: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_stem().is_some_and(|s| s == stem) && p.extension().is_some_and(|x| x != "part"))
}

/// Ce que dit la page, d'après yt-dlp.
fn meta(doc: &Value, url: &str) -> Result<Meta, String> {
    let v = match doc["entries"].as_array() {
        Some(l) => l.iter().find(|e| e.is_object()).ok_or("there is no video on this page")?,
        None => doc,
    };
    let s = |k: &str| v[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    match v["live_status"].as_str() {
        Some("is_live") => return Err("this is a live".into()),
        Some("is_upcoming") => return Err("this video is not out yet".into()),
        _ if v["is_live"] == true => return Err("this is a live".into()),
        _ => {}
    }
    let formats: &[Value] = v["formats"].as_array().map_or(&[], Vec::as_slice);
    if formats.is_empty() && v["url"].is_null() {
        return Err("there is no video on this page".into());
    }
    let sound = |f: &Value| f["vcodec"] == "none" || f["resolution"] == "audio only";
    let video = if formats.is_empty() { !sound(v) } else { formats.iter().any(|f| !sound(f)) };
    let size = |f: &Value| Some((f["width"].as_u64()? as u32, f["height"].as_u64()? as u32));
    let (width, height) =
        size(v).or_else(|| formats.iter().filter_map(size).max_by_key(|(w, h)| w * h)).unwrap_or_default();
    let n = |v: &Value, k: &str| v[k].as_f64().filter(|n| n.is_finite() && *n > 0.0);
    let fps = n(v, "fps").or_else(|| formats.iter().filter_map(|f| n(f, "fps")).max_by(f64::total_cmp)).unwrap_or(0.0);
    let bytes = n(v, "filesize").or_else(|| n(v, "filesize_approx")).unwrap_or(0.0) as u64;
    let day = s("upload_date").or_else(|| s("release_date")).unwrap_or_default();
    let published = match (day.get(..4), day.get(4..6), day.get(6..8)) {
        (Some(y), Some(m), Some(d)) => format!("{y}-{m}-{d}"),
        _ => String::new(),
    };
    Ok(Meta {
        title: s("title").unwrap_or_else(|| crate::site::name(url)),
        author: ["uploader", "channel", "creator", "uploader_id"].iter().find_map(|k| s(k)).unwrap_or_default(),
        link: s("webpage_url").filter(|l| l.starts_with("http")).unwrap_or_else(|| url.into()),
        published,
        duration: v["duration"].as_f64().filter(|d| d.is_finite() && *d > 0.0).unwrap_or(0.0),
        width,
        height,
        fps,
        bytes,
        video,
    })
}

/// La ligne qui dit l'erreur.
fn last(said: &str) -> String {
    let mut l = said.lines().rev().map(str::trim).filter(|l| !l.is_empty());
    let any = l.clone().next().unwrap_or("");
    l.find(|l| l.contains("ERROR")).unwrap_or(any).chars().take(300).collect()
}

/// L'erreur de yt-dlp, en quelques mots connus de l'interface.
fn reason(said: &str) -> String {
    let line = last(said);
    let low = line.to_lowercase();
    let has = |l: &[&str]| l.iter().any(|x| low.contains(x));
    let r = if has(&["drm"]) {
        "this video is protected (DRM)"
    } else if has(&["not a bot", "sign in", "log in", "login", "logged", "cookies", "age-restricted", "password"]) {
        LOGIN
    } else if has(&["geo", "your country", "your location"]) {
        "this video is not available from here"
    } else if has(&["429", "rate-limit", "rate limit", "too many requests"]) {
        "this site limits this server"
    } else if has(&["unsupported url", "no video", "no media", "no formats", "there's no"]) {
        "there is no video on this page"
    } else if has(&["private", "unavailable", "removed", "not exist", "404", "410", "not found", "deleted"]) {
        "this video is no longer there"
    } else if has(&["resolve", "getaddrinfo", "timed out", "refused", "unreachable", "connection"]) {
        "the site does not answer"
    } else if has(&["no such file", "permission denied"]) {
        "this video cannot be read"
    } else if has(&["no space left"]) {
        "the storage is full"
    } else {
        let m = line.trim_start_matches("ERROR:").trim();
        let m = m.split_once("] ").map_or(m, |(_, m)| m);
        return if m.is_empty() { "this video cannot be read".into() } else { m.chars().take(160).collect() };
    };
    r.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_a_page_says() {
        let f = json!([{ "vcodec": "none" }, { "vcodec": "h264", "width": 720, "height": 1280 }]);
        let v = json!({ "title": " Un plongeon ", "uploader": "hautvol", "duration": 41.2, "fps": 29.97, "filesize_approx": 5e6, "upload_date": "20261225",
            "webpage_url": "https://t/x", "formats": f });
        let m = meta(&v, "https://t/x?a=1").unwrap();
        assert_eq!((m.title.as_str(), m.author.as_str(), m.link.as_str()), ("Un plongeon", "hautvol", "https://t/x"));
        assert_eq!((m.published.as_str(), m.width, m.height, m.video), ("2026-12-25", 720, 1280, true));
        assert_eq!((m.fps, m.bytes), (29.97, 5_000_000));
        assert_eq!(meta(&json!({ "entries": [null, v] }), "u").unwrap(), m);
        assert!(meta(&json!({ "entries": [] }), "u").is_err() && meta(&Value::Null, "u").is_err());
        let live = json!({ "live_status": "is_live", "formats": [{}] });
        assert_eq!(meta(&live, "u").unwrap_err(), "this is a live");
        let m = meta(&json!({ "url": "x", "vcodec": "none" }), "https://a.fr/x").unwrap();
        assert_eq!((m.title.as_str(), m.video), ("a.fr", false));
    }

    #[test]
    fn progress_of_both_parts() {
        assert_eq!(progress("@50|100|NA|1000|h264|aac"), Some((0.5, 1000.0)));
        assert_eq!(progress("@50|NA|100|NA|h264|none"), Some((0.46, 0.0)));
        assert_eq!(progress("@100|100|NA|NA|none|aac"), Some((1.0, 0.0)));
        assert_eq!(progress("@NA|NA|NA|NA|NA|NA"), None);
        assert_eq!(progress("autre"), None);
    }

    #[test]
    fn reasons() {
        let r = |s: &str| reason(&format!("WARNING: x\nERROR: [site] abc: {s}\n"));
        assert_eq!(r("Sign in to confirm you're not a bot. Use --cookies"), LOGIN);
        assert_eq!(r("This video is DRM protected"), "this video is protected (DRM)");
        assert_eq!(r("Unsupported URL: https://x"), "there is no video on this page");
        assert_eq!(r("HTTP Error 404: Not Found"), "this video is no longer there");
        assert_eq!(r("autre chose"), "abc: autre chose");
        assert_eq!(reason(""), "this video cannot be read");
    }
}
