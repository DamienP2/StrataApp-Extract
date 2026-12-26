//! Ce qu'Extract dit au Core : qui le voit, ses réglages (*Comptes*, une page d'Extract), l'occupation
//! de son espace ; et ce que le Core lui dit : un réglage changé, un disque plein.
use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::{path::Path, sync::Arc};

use crate::{blocking, user::User, ApiResult, App};

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/strata/access", get(access))
        .route("/strata/settings", get(settings))
        .route("/strata/changed", post(changed))
        .route("/strata/storage/videos", get(usage))
        .route("/strata/storage/full", post(full))
}

/// Le cockpit demande si quelqu'un voit Extract : tous ceux que le Core laisse passer.
async fn access() -> Json<Value> {
    Json(json!({ "access": true }))
}

pub fn admin(me: &User) -> ApiResult<()> {
    me.admin.then_some(()).ok_or((StatusCode::FORBIDDEN, "only the server administrators".into()))
}

async fn settings(me: User) -> ApiResult<Json<Value>> {
    admin(&me)?;
    Ok(Json(json!({ "sections": [
        { "id": "comptes", "name": "Comptes", "icon": "key-round", "page": "/comptes?embed=1", "cards": [] },
    ]})))
}

/// Les profils ou les serveurs ont changé : les pages les relisent.
async fn changed(State(s): State<Arc<App>>) -> StatusCode {
    s.core.forget();
    s.videos.touch();
    StatusCode::NO_CONTENT
}

async fn full(State(s): State<Arc<App>>, Json(b): Json<Value>) -> StatusCode {
    if let Some(f) = b["full"].as_bool().filter(|_| b["space"].as_str().is_none_or(|x| x == "videos")) {
        if f != s.videos.full() {
            s.videos.set_full(f);
        }
    }
    StatusCode::NO_CONTENT
}

fn weigh(dir: &Path) -> u64 {
    let l = std::fs::read_dir(dir).into_iter().flatten().flatten();
    l.map(|e| match e.metadata() {
        Ok(m) if m.is_dir() => weigh(&e.path()),
        Ok(m) => m.len(),
        Err(_) => 0,
    })
    .sum()
}

/// L'occupation de l'espace : les vidéos, et ce qui sert à les faire.
async fn usage(State(s): State<Arc<App>>) -> ApiResult<Json<Value>> {
    let (all, work) = blocking(move || {
        let d = &s.videos.dir;
        (weigh(d), weigh(&d.join("work")) + weigh(&d.join("looks")))
    })
    .await?;
    Ok(Json(json!({ "parts": [
        { "name": "Vidéos", "bytes": all.saturating_sub(work) },
        { "name": "Fichiers de travail", "bytes": work },
    ]})))
}
