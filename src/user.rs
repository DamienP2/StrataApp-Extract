//! Qui fait la requête : le Core l'a vérifié et le dit par ses en-têtes (`X-Strata-*`) ; Extract
//! n'a ni page de connexion ni comptes. Sans ces en-têtes (lancé à part, en développement avec
//! `STRATA_EXTRACT_DEV=1`), un administrateur local.
use axum::{
    extract::FromRequestParts,
    http::{request::Parts, HeaderMap, StatusCode},
};
use serde::Serialize;

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: String,
    /// Le nom d'utilisateur.
    pub name: String,
    /// Le nom affiché.
    pub display: String,
    /// Administrateur des serveurs.
    pub admin: bool,
    pub theme: String,
    #[serde(skip)]
    pub rights: Vec<String>,
    /// Les identifiants de ses groupes.
    #[serde(skip)]
    pub groups: Vec<String>,
}

/// Un en-tête encodé en pourcentage.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%' && i + 2 < b.len())
            .then(|| std::str::from_utf8(&b[i + 1..i + 3]).ok())
            .flatten()
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Les droits d'Extract (`[[rights]]` de la fiche), donnés groupe par groupe dans le Core.
pub const CREATE: &str = "extract.create";
pub const DOWNLOAD: &str = "extract.download";
/// Renommer et supprimer les siennes.
pub const OWN: &str = "extract.own";
/// Partager les siennes.
pub const SHARE: &str = "extract.share";
/// Voir celles des autres, les renommer, les partager, les supprimer.
pub const OTHERS: &str = "extract.others";
pub const SEND: &str = "extract.send";
pub const ACCOUNTS: &str = "extract.accounts";
pub const RIGHTS: [&str; 7] = [CREATE, DOWNLOAD, OWN, SHARE, OTHERS, SEND, ACCOUNTS];

impl User {
    pub fn from_headers(h: &HeaderMap) -> Option<User> {
        let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or_default();
        let list = |k: &str| get(k).split(',').map(|r| r.trim().to_string()).filter(|r| !r.is_empty()).collect();
        let id = get("x-strata-user-id");
        (!id.is_empty()).then(|| User {
            id: id.to_string(),
            name: decode(get("x-strata-user")),
            display: decode(get("x-strata-user-name")),
            admin: get("x-strata-admin") == "1",
            theme: get("x-strata-theme").to_string(),
            rights: list("x-strata-rights"),
            groups: list("x-strata-groups"),
        })
    }

    /// A-t-il ce droit ? Un administrateur les a tous.
    pub fn can(&self, right: &str) -> bool {
        self.admin || self.rights.iter().any(|r| r == right)
    }

    /// Le nom montré à côté d'une vidéo.
    pub fn shown(&self) -> String {
        if self.display.is_empty() {
            self.name.clone()
        } else {
            self.display.clone()
        }
    }
}

/// Extract lancé à part, pour l'essayer.
pub fn dev() -> bool {
    std::env::var("STRATA_EXTRACT_DEV").is_ok_and(|v| v == "1")
}

impl<S: Send + Sync> FromRequestParts<S> for User {
    type Rejection = (StatusCode, String);

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        if let Some(u) = User::from_headers(&parts.headers) {
            return Ok(u);
        }
        if dev() {
            return Ok(User {
                id: "dev".into(),
                name: "dev".into(),
                display: "Développement".into(),
                admin: true,
                ..User::default()
            });
        }
        Err((StatusCode::UNAUTHORIZED, "open Extract from Strata Core".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers() {
        let mut h = HeaderMap::new();
        assert!(User::from_headers(&h).is_none());
        h.insert("x-strata-user-id", "u1".parse().unwrap());
        h.insert("x-strata-user-name", "Ann%20L%C3%A9vy".parse().unwrap());
        let u = User::from_headers(&h).unwrap();
        assert_eq!((u.shown().as_str(), u.can(CREATE)), ("Ann Lévy", false));
        h.insert("x-strata-rights", "extract.access,extract.create".parse().unwrap());
        let u = User::from_headers(&h).unwrap();
        assert!(u.can(CREATE) && !u.can(SEND));
        assert_eq!(decode("100%é%"), "100%é%");
    }
    /// Les droits vérifiés ici sont ceux de la fiche, ni plus ni moins.
    #[test]
    fn the_rights_of_the_manifest() {
        let ids: Vec<&str> = include_str!("../strata-app.toml")
            .split("[[rights]]")
            .skip(1)
            .filter_map(|b| b.split("id = \"").nth(1)?.split('"').next())
            .filter(|id| *id != "extract.access")
            .collect();
        assert_eq!(ids, RIGHTS);
    }
}
