//! Ce qu'Extract demande au Core, sur la machine (`STRATA_CORE_URL`) : ce qu'il lui règle
//! (`/api/apps/<id>/runtime` : son dossier, les serveurs d'envoi, les profils de fichiers), les
//! envois vers les serveurs, le fuseau.
use serde_json::Value;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// L'en-tête qui nomme l'appli auprès du Core.
const APP_HEADER: &str = "X-Strata-App";

/// L'identifiant du plugin (`STRATA_APP_ID`, donné par le Core).
pub fn app_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| std::env::var("STRATA_APP_ID").unwrap_or_else(|_| "extract".into()))
}

pub struct Core {
    base: String,
    agent: ureq::Agent,
    runtime: Mutex<Option<(Instant, Arc<Value>)>>,
    groups: Mutex<Option<(Instant, Vec<Value>)>>,
}

impl Core {
    pub fn new(base: &str) -> Core {
        Core {
            base: base.trim_end_matches('/').to_string(),
            agent: ureq::Agent::config_builder()
                .timeout_global(Some(Duration::from_secs(5)))
                .http_status_as_error(false)
                .build()
                .into(),
            runtime: Mutex::new(None),
            groups: Mutex::new(None),
        }
    }

    fn read(path: &str, r: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value, String> {
        let mut r = r.map_err(|e| format!("Core {path}: {e}"))?;
        let status = r.status();
        let text = r.body_mut().read_to_string().unwrap_or_default();
        if !status.is_success() {
            let said = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["error"].as_str().map(str::to_string))
                .unwrap_or(text);
            return Err(if said.trim().is_empty() {
                format!("Core {path}: {status}")
            } else {
                said.trim().chars().take(200).collect()
            });
        }
        Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        let url = format!("{}{path}", self.base);
        Self::read(path, self.agent.get(&url).header(APP_HEADER, app_id()).call())
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        let url = format!("{}{path}", self.base);
        let r = self.agent.post(&url).header(APP_HEADER, app_id()).send_json(body);
        Self::read(path, r)
    }

    /// Ce que le Core règle pour Extract (gardé 10 s).
    pub fn runtime(&self) -> Result<Arc<Value>, String> {
        if let Some((t, v)) = &*self.runtime.lock().unwrap() {
            if t.elapsed() < Duration::from_secs(10) {
                return Ok(v.clone());
            }
        }
        let v = Arc::new(self.get(&format!("/api/apps/{}/runtime", app_id()))?);
        *self.runtime.lock().unwrap() = Some((Instant::now(), v.clone()));
        Ok(v)
    }

    /// Les groupes du Core, `{id, name}` (gardés 10 s ; les derniers connus s'il ne répond pas).
    pub fn groups(&self) -> Vec<Value> {
        let old = self.groups.lock().unwrap().clone();
        if let Some((_, v)) = old.as_ref().filter(|(t, _)| t.elapsed() < Duration::from_secs(10)) {
            return v.clone();
        }
        match self.get("/api/people/shared") {
            Ok(v) => {
                let v = v["groups"].as_array().cloned().unwrap_or_default();
                *self.groups.lock().unwrap() = Some((Instant::now(), v.clone()));
                v
            }
            Err(_) => old.map(|(_, v)| v).unwrap_or_default(),
        }
    }

    /// Oublie ce qui est gardé (le Core a changé les réglages d'Extract).
    pub fn forget(&self) {
        *self.runtime.lock().unwrap() = None;
    }

    /// Un profil de fichiers du Core (Production › Profils), tel qu'il est maintenant.
    pub fn profile(&self, id: &str) -> Result<Value, String> {
        self.runtime()?["profiles"]
            .as_array()
            .and_then(|l| l.iter().find(|p| p["id"] == id && usable(p)).cloned())
            .ok_or_else(|| "this profile no longer exists".into())
    }
}

/// Un profil qu'Extract peut suivre : vidéo ou son.
pub fn usable(p: &Value) -> bool {
    matches!(p["kind"].as_str(), Some("video" | "audio"))
}
