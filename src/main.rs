//! Strata Extract : prend une vidéo sur un site internet (YouTube, TikTok, Facebook…), la met au
//! format d'un profil du Core et l'envoie vers les serveurs de fichiers, où Air et les autres
//! plugins la prennent. Un plugin derrière le Core (docs/APPLIS.md du Core) : il écoute sur
//! `STRATA_APP_BIND`, le Core le relaie et dit qui est connecté.
mod accounts;
mod api;
mod core;
mod encode;
mod looks;
mod proc;
mod site;
mod strata;
mod user;
mod videos;
mod ytdlp;

use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use user::User;

pub type ApiResult<T> = Result<T, (StatusCode, String)>;

/// Du travail bloquant (fichiers, appels au Core) hors des fils d'axum.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// L'heure, en millisecondes.
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Un identifiant neuf, court, sûr dans un chemin.
pub fn new_id() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_micros() as u64);
    format!("{t:x}{:02x}", N.fetch_add(1, Ordering::Relaxed) & 0xff)
}

pub struct App {
    pub data_dir: PathBuf,
    pub core: core::Core,
    pub accounts: accounts::Accounts,
    pub looks: looks::Looks,
    pub videos: videos::Videos,
    /// Les adresses de cette machine lues aussi (les essais).
    pub local_sites: bool,
}

impl App {
    pub fn ytdlp(&self) -> ytdlp::Ytdlp<'_> {
        ytdlp::Ytdlp { data: &self.data_dir, accounts: &self.accounts }
    }
}

#[derive(rust_embed::RustEmbed)]
#[folder = "web/dist"]
#[allow_missing = true]
struct Web;

/// L'interface (React), servie par le binaire ; toute autre adresse rend la page.
async fn web(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let (file, path) = match Web::get(path) {
        Some(f) if !path.is_empty() => (f, path.to_string()),
        _ => match Web::get("index.html") {
            Some(f) => (f, "index.html".to_string()),
            None => return (StatusCode::NOT_FOUND, "the interface is not built (web/dist)").into_response(),
        },
    };
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    ([(header::CONTENT_TYPE, mime.as_ref().to_string()), (header::CACHE_CONTROL, cache.to_string())], file.data)
        .into_response()
}

/// Qui est connecté, ce qu'il peut faire, l'heure du serveur.
async fn me(State(s): State<Arc<App>>, headers: HeaderMap, me: User) -> Json<Value> {
    let tz = blocking(move || {
        let v = s.core.get("/api/hardware/shared").ok()?;
        v["clock"]["timezone"].as_str().map(str::to_string)
    })
    .await
    .ok()
    .flatten();
    Json(json!({
        "user": me,
        "rights": user::RIGHTS.iter().filter(|r| me.can(r)).collect::<Vec<_>>(),
        "version": env!("CARGO_PKG_VERSION"),
        "timezone": tz,
        "now": now_ms(),
        "cockpit": headers.get("x-strata-cockpit").and_then(|v| v.to_str().ok()),
    }))
}

/// Le dossier des vidéos : celui que donne le Core, sinon `<données>/videos`.
fn videos_dir(core: &core::Core, data: &std::path::Path) -> PathBuf {
    if let Some(d) = std::env::var_os("STRATA_STORAGE_VIDEOS").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    let v = core.runtime().ok();
    let dir = v.as_ref().and_then(|v| v["storage"]["videos"]["dir"].as_str());
    dir.map_or_else(|| data.join("videos"), PathBuf::from)
}

pub fn router(app: Arc<App>) -> Router {
    Router::new().route("/api/me", get(me)).merge(strata::routes()).merge(api::routes()).fallback(web).with_state(app)
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,tower_http=warn".into()),
        )
        .with_ansi(false)
        .init();
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("strata-extract {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let bind = env("STRATA_APP_BIND", "127.0.0.1:8112");
    let core_url = env("STRATA_CORE_URL", "http://127.0.0.1:8080");
    let data_dir = PathBuf::from(env("STRATA_APP_DATA", "data"));
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        tracing::error!("ERROR cannot create {}: {e}", data_dir.display());
    }
    let data_dir = data_dir.canonicalize().unwrap_or(data_dir);
    let core = core::Core::new(&core_url);
    let dir = videos_dir(&core, &data_dir);
    let app = Arc::new(App {
        accounts: accounts::Accounts::open(&data_dir),
        looks: looks::Looks::open(dir.join("looks")),
        videos: videos::Videos::open(dir, &data_dir),
        core,
        data_dir: data_dir.clone(),
        local_sites: std::env::var("STRATA_EXTRACT_LOCAL").is_ok_and(|v| v == "1"),
    });
    if app.core.runtime().is_ok_and(|v| v["storage"]["videos"]["full"] == true) {
        app.videos.set_full(true);
    }
    tracing::info!("Strata Extract {} on {bind}, Core {core_url}", env!("CARGO_PKG_VERSION"));
    ytdlp::keep_updated(data_dir);
    videos::start(&app);
    let listener = match tokio::net::TcpListener::bind(&bind).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("ERROR cannot listen on {bind}: {e}");
            std::process::exit(1);
        }
    };
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM");
    // Les pages ouvertes et les téléchargements ne retiennent pas l'arrêt.
    tokio::select! {
        r = async { axum::serve(listener, router(app)).await } => {
            if let Err(e) = r {
                tracing::error!("ERROR {e}");
            }
        }
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    let _ = tokio::task::spawn_blocking(proc::close).await;
    tracing::info!("Strata Extract stopped");
    // Les fils en cours ne sont pas attendus : ce qu'ils faisaient reprend au prochain départ.
    std::process::exit(0);
}
