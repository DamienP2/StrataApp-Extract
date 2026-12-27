//! L'API de l'interface : regarder une page, extraire, la liste en direct, les fichiers, les
//! comptes.
use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocket},
        Path as UrlPath, Request, State, WebSocketUpgrade,
    },
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::{
    accounts, blocking, core,
    looks::Looks,
    site,
    user::{self, User},
    videos, ApiResult, App,
};

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/api/live", get(live))
        .route("/api/looks", post(look))
        .route("/api/looks/{id}", get(see_look).delete(end_look))
        .route("/api/looks/{id}/{file}", get(look_file))
        .route("/api/videos", post(add))
        .route("/api/videos/{id}", axum::routing::patch(rename).delete(remove))
        .route("/api/videos/{id}/retry", post(retry))
        .route("/api/videos/{id}/send", post(send))
        .route("/api/videos/{id}/share", axum::routing::put(share))
        .route("/api/videos/{id}/{file}", get(file))
        .route("/api/accounts", get(accounts_list).post(accounts_add))
        .route("/api/accounts/{id}", axum::routing::put(accounts_put).delete(accounts_remove))
}

fn bad(m: impl Into<String>) -> (StatusCode, String) {
    (StatusCode::BAD_REQUEST, m.into())
}

fn gone() -> (StatusCode, String) {
    (StatusCode::NOT_FOUND, "this video is no longer here".into())
}

/// Refuse le geste sans ce droit.
fn need(me: &User, right: &str) -> ApiResult<()> {
    me.can(right).then_some(()).ok_or((StatusCode::FORBIDDEN, "you are not allowed to do this".into()))
}

/// Une vidéo que cette personne voit ; les autres n'existent pas pour elle.
fn seen(s: &App, me: &User, id: &str) -> ApiResult<videos::Video> {
    s.videos.get(id).filter(|v| v.seen(me)).ok_or_else(gone)
}

/// Refuse le geste que cette personne ne peut pas faire sur cette vidéo.
fn may(s: &App, me: &User, id: &str, what: impl Fn(videos::May) -> bool) -> ApiResult<()> {
    let ok = what(seen(s, me, id)?.may(me));
    ok.then_some(()).ok_or((StatusCode::FORBIDDEN, "you are not allowed to do this".into()))
}

// ---- le direct -----------------------------------------------------------------------------

/// Ce que cette personne voit de la liste ; les profils, les serveurs et les groupes du Core.
fn all(s: &App, me: &User) -> Value {
    let r = s.core.runtime().ok();
    let list = |k: &str| r.as_ref().and_then(|r| r[k].as_array().cloned()).unwrap_or_default();
    let profiles: Vec<Value> = list("profiles")
        .iter()
        .filter(|p| core::usable(p))
        .map(|p| {
            json!({ "id": p["id"], "name": p["name"], "kind": p["kind"], "codec": p["codec"], "summary": p["summary"],
                "size": p["size"], "ext": p["ext"] })
        })
        .collect();
    let servers: Vec<Value> = list("sends").iter().map(|x| json!({ "id": x["id"], "name": x["name"] })).collect();
    json!({ "t": "all", "videos": s.videos.seen(me), "profiles": profiles, "servers": servers, "groups": s.core.groups(),
        "core": r.is_some(), "full": s.videos.full() })
}

async fn live(State(s): State<Arc<App>>, me: User, up: WebSocketUpgrade) -> Response {
    up.on_upgrade(move |sock| push(s, me, sock))
}

async fn push(s: Arc<App>, me: User, sock: WebSocket) {
    let (mut tx, mut rx) = sock.split();
    let mut tick = tokio::time::interval(Duration::from_millis(200));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let (mut seen, mut last, mut quiet) = (0, String::new(), 0u32);
    loop {
        tokio::select! {
            m = rx.next() => match m {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                _ => {}
            },
            _ = tick.tick() => {
                quiet += 1;
                let v = s.videos.version();
                // Relu toutes les 30 s aussi : le Core pouvait ne pas répondre.
                if v != seen || quiet.is_multiple_of(150) {
                    seen = v;
                    let (a, me) = (s.clone(), me.clone());
                    let Ok(m) = blocking(move || all(&a, &me).to_string()).await else { break };
                    if tx.send(Message::Text(m.into())).await.is_err() {
                        break;
                    }
                }
                let now = json!({ "t": "run", "p": s.videos.progress(&me) }).to_string();
                if now != last || quiet.is_multiple_of(25) {
                    if tx.send(Message::Text(now.clone().into())).await.is_err() {
                        break;
                    }
                    last = now;
                }
            }
        }
    }
}

// ---- regarder une page ---------------------------------------------------------------------

#[derive(Deserialize)]
struct Url {
    url: String,
}

async fn look(State(s): State<Arc<App>>, me: User, Json(b): Json<Url>) -> ApiResult<Json<Value>> {
    need(&me, user::CREATE)?;
    let id = blocking(move || {
        let url = site::check(&b.url, s.local_sites)?;
        Looks::start(&s, url)
    })
    .await?
    .map_err(bad)?;
    Ok(Json(json!({ "id": id })))
}

async fn see_look(State(s): State<Arc<App>>, me: User, UrlPath(id): UrlPath<String>) -> ApiResult<Json<Value>> {
    need(&me, user::CREATE)?;
    s.looks.view(&id).map(Json).ok_or((StatusCode::NOT_FOUND, "this preview has expired".into()))
}

async fn end_look(State(s): State<Arc<App>>, me: User, UrlPath(id): UrlPath<String>) -> ApiResult<StatusCode> {
    need(&me, user::CREATE)?;
    blocking(move || s.looks.close(&id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn look_file(
    State(s): State<Arc<App>>,
    me: User,
    UrlPath((id, f)): UrlPath<(String, String)>,
    r: Request,
) -> ApiResult<Response> {
    need(&me, user::CREATE)?;
    let name = match f.as_str() {
        "thumb" => "thumb.jpg",
        "strip" => "strip.jpg",
        "preview" => "preview.mp4",
        _ => return Err(gone()),
    };
    let p = s.looks.file(&id, name).ok_or_else(gone)?;
    Ok(serve(p, r).await)
}

/// Un fichier, avec ses plages (la lecture dans une page).
async fn serve(p: PathBuf, r: Request) -> Response {
    let mut a = ServeFile::new(p).oneshot(r).await.map_or_else(|e| match e {}, |a| a.map(Body::new));
    // Le même nom peut recevoir une autre image : à redemander (304 si rien n'a changé).
    a.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    a.headers_mut().insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    a
}

// ---- les vidéos ----------------------------------------------------------------------------

async fn add(State(s): State<Arc<App>>, me: User, Json(b): Json<videos::Ask>) -> ApiResult<Json<Value>> {
    need(&me, user::CREATE)?;
    if !b.server.is_empty() {
        need(&me, user::SEND)?;
    }
    let v = blocking(move || videos::add(&s, b, &me)).await?.map_err(bad)?;
    tracing::info!("{} asked for {} ({})", v.by, v.site, v.id);
    Ok(Json(json!({ "id": v.id })))
}

#[derive(Deserialize)]
struct Name {
    name: String,
}

async fn rename(
    State(s): State<Arc<App>>,
    me: User,
    UrlPath(id): UrlPath<String>,
    Json(b): Json<Name>,
) -> ApiResult<StatusCode> {
    may(&s, &me, &id, |m| m.change)?;
    let name = videos::clean_name(&b.name);
    if name.is_empty() {
        return Err(bad("give a name"));
    }
    s.videos.edit(&id, |v| v.name = name).then_some(StatusCode::NO_CONTENT).ok_or_else(gone)
}

async fn remove(State(s): State<Arc<App>>, me: User, UrlPath(id): UrlPath<String>) -> ApiResult<StatusCode> {
    may(&s, &me, &id, |m| m.change)?;
    blocking(move || s.videos.remove(&id)).await?.then_some(StatusCode::NO_CONTENT).ok_or_else(gone)
}

async fn retry(State(s): State<Arc<App>>, me: User, UrlPath(id): UrlPath<String>) -> ApiResult<StatusCode> {
    need(&me, user::CREATE)?;
    let v = seen(&s, &me, &id)?;
    if !v.mine(&me) {
        need(&me, user::OTHERS)?;
    }
    s.videos.retry(&id).then_some(StatusCode::NO_CONTENT).ok_or_else(gone)
}

#[derive(Deserialize)]
struct To {
    server: String,
    #[serde(default)]
    dir: String,
}

async fn send(
    State(s): State<Arc<App>>,
    me: User,
    UrlPath(id): UrlPath<String>,
    Json(b): Json<To>,
) -> ApiResult<StatusCode> {
    may(&s, &me, &id, |m| m.send)?;
    blocking(move || videos::ask_send(&s, &id, &b.server, &b.dir)).await?.map_err(bad)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Partage une vidéo avec tous, avec des groupes, ou plus avec personne.
async fn share(
    State(s): State<Arc<App>>,
    me: User,
    UrlPath(id): UrlPath<String>,
    Json(mut b): Json<videos::Share>,
) -> ApiResult<StatusCode> {
    may(&s, &me, &id, |m| m.share)?;
    b.groups.sort();
    b.groups.dedup();
    if b.all {
        b.groups.clear();
    }
    if b.groups.len() > 500 || b.groups.iter().any(|g| g.is_empty() || g.len() > 100) {
        return Err(bad("this group does not exist"));
    }
    s.videos.edit(&id, |v| v.share = b).then_some(StatusCode::NO_CONTENT).ok_or_else(gone)
}

/// Un nom dans un en-tête HTTP (RFC 5987).
fn percent(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b if b.is_ascii_alphanumeric() || b"-._~".contains(&b) => (b as char).to_string(),
            b => format!("%{b:02X}"),
        })
        .collect()
}

/// `thumb`, `play` (ce que le navigateur sait lire) ou `file` (à télécharger).
async fn file(
    State(s): State<Arc<App>>,
    me: User,
    UrlPath((id, f)): UrlPath<(String, String)>,
    r: Request,
) -> ApiResult<Response> {
    let v = seen(&s, &me, &id)?;
    if f == "file" {
        need(&me, user::DOWNLOAD)?;
    }
    let dir = s.videos.folder(&v.id);
    let p = match f.as_str() {
        "thumb" => Some(dir.join("thumb.jpg")),
        "play" if v.small => s.videos.path(&v).map(|_| dir.join("preview.mp4")),
        "play" | "file" => s.videos.path(&v),
        _ => None,
    }
    .filter(|p| p.is_file())
    .ok_or_else(gone)?;
    let ext = p.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let mut a = serve(p, r).await;
    if f == "file" {
        let said = format!("attachment; filename*=UTF-8''{}", percent(&videos::file_name(&v.name, &ext)));
        if let Ok(h) = HeaderValue::from_str(&said) {
            a.headers_mut().insert(header::CONTENT_DISPOSITION, h);
        }
    } else if f == "play" && v.info.video.is_empty() && ext == "mp4" {
        a.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("audio/mp4"));
    }
    Ok(a.into_response())
}

// ---- les comptes ---------------------------------------------------------------------------

async fn accounts_list(State(s): State<Arc<App>>, me: User) -> ApiResult<Json<Value>> {
    need(&me, user::ACCOUNTS)?;
    Ok(Json(json!(s.accounts.view())))
}

async fn accounts_add(State(s): State<Arc<App>>, me: User, Json(b): Json<accounts::Input>) -> ApiResult<Json<Value>> {
    need(&me, user::ACCOUNTS)?;
    s.accounts.put(None, b).map(Json).map_err(bad)
}

async fn accounts_put(
    State(s): State<Arc<App>>,
    me: User,
    UrlPath(id): UrlPath<String>,
    Json(b): Json<accounts::Input>,
) -> ApiResult<Json<Value>> {
    need(&me, user::ACCOUNTS)?;
    s.accounts.put(Some(&id), b).map(Json).map_err(bad)
}

async fn accounts_remove(State(s): State<Arc<App>>, me: User, UrlPath(id): UrlPath<String>) -> ApiResult<StatusCode> {
    need(&me, user::ACCOUNTS)?;
    s.accounts.remove(&id).map_err(bad)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests;
