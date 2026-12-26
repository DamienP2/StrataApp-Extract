//! Les comptes des sites qui demandent une connexion (*Réglages › Extract › Comptes*) : des
//! cookies (cookies.txt au format Netscape), ou un identifiant et un mot de passe. Gardés dans un
//! fichier privé, jamais rendus au navigateur ; yt-dlp les reçoit par un fichier privé effacé
//! après, jamais sur sa ligne de commande.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::Write,
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::Mutex,
};

use crate::{new_id, now_ms, site};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Account {
    pub id: String,
    /// Un site connu (« YouTube ») ou un domaine.
    pub site: String,
    /// Le nom montré.
    pub name: String,
    pub cookies: String,
    pub user: String,
    pub password: String,
    /// Le dernier essai : `ok`, `refused`, ou rien.
    pub last: String,
}

/// Ce qu'on reçoit de la page ; un champ absent ou vide : gardé.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Input {
    pub site: String,
    pub name: String,
    pub cookies: String,
    pub user: String,
    pub password: String,
}

/// Les cookies d'un fichier Netscape : (domaine, expiration en secondes ; 0 : de session).
fn cookies(text: &str) -> Vec<(String, i64)> {
    text.lines()
        .map(|l| l.strip_prefix("#HttpOnly_").unwrap_or(l))
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (f.len() == 7).then(|| (f[0].trim_start_matches('.').to_string(), f[4].parse().unwrap_or(0)))
        })
        .collect()
}

impl Account {
    /// `ok` (a servi), `refused` (le site n'en veut plus), `expired`, `new` (pas encore servi).
    pub fn state(&self, now_s: i64) -> &'static str {
        let l = cookies(&self.cookies);
        if self.user.is_empty() && !l.is_empty() && l.iter().all(|(_, e)| *e > 0 && *e < now_s) {
            return "expired";
        }
        match self.last.as_str() {
            "ok" => "ok",
            "refused" => "refused",
            _ => "new",
        }
    }

    fn view(&self) -> Value {
        json!({ "id": self.id, "site": self.site, "name": self.name, "user": self.user,
            "kind": if self.user.is_empty() { "cookies" } else { "login" },
            "state": self.state(now_ms() / 1000) })
    }
}

pub struct Accounts {
    file: PathBuf,
    /// Où sont écrits les fichiers donnés à yt-dlp.
    run: PathBuf,
    list: Mutex<Vec<Account>>,
}

/// Un compte prêt pour yt-dlp : ses options, et ses fichiers, effacés à la fin.
pub struct Lent {
    pub id: String,
    pub args: Vec<String>,
    cookies: Option<PathBuf>,
    files: Vec<PathBuf>,
}

impl Drop for Lent {
    fn drop(&mut self) {
        for f in &self.files {
            let _ = std::fs::remove_file(f);
        }
    }
}

fn private(path: &Path, text: &str) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    let mut f = o.write(true).create(true).truncate(true).mode(0o600).open(path)?;
    f.write_all(text.as_bytes())
}

/// Une valeur entre apostrophes, pour le fichier de réglages de yt-dlp (lu comme par un shell).
fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\"'\"'"))
}

impl Accounts {
    pub fn open(data: &Path) -> Accounts {
        let run = data.join("run");
        // Ce qu'un arrêt brutal aurait laissé.
        let _ = std::fs::remove_dir_all(&run);
        let _ = std::fs::create_dir_all(&run);
        let file = data.join("accounts.json");
        let list = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Accounts { file, run, list: Mutex::new(list) }
    }

    fn save(&self, l: &[Account]) -> Result<(), String> {
        let tmp = self.file.with_extension("json.tmp");
        private(&tmp, &serde_json::to_string_pretty(l).unwrap_or_default())
            .and_then(|_| std::fs::rename(&tmp, &self.file))
            .map_err(|e| e.to_string())
    }

    pub fn view(&self) -> Vec<Value> {
        self.list.lock().unwrap().iter().map(Account::view).collect()
    }

    /// Ajoute un compte (`id` : None) ou le change.
    pub fn put(&self, id: Option<&str>, v: Input) -> Result<Value, String> {
        let site = site::clean(&v.site).ok_or("give a site")?;
        let mut l = self.list.lock().unwrap();
        let old = match id {
            Some(id) => Some(l.iter().position(|a| a.id == id).ok_or("no such account")?),
            None => None,
        };
        if l.iter().enumerate().any(|(i, a)| a.site == site && Some(i) != old) {
            return Err("this site already has an account".into());
        }
        let mut a = old.map(|i| l[i].clone()).unwrap_or_default();
        a.site = site;
        a.name = v.name.trim().chars().take(80).collect();
        if !v.cookies.trim().is_empty() {
            if cookies(&v.cookies).is_empty() {
                return Err("this is not a cookies.txt file".into());
            }
            a.cookies = v.cookies;
            (a.user, a.password, a.last) = Default::default();
        } else if !v.user.trim().is_empty() {
            let user = v.user.trim().to_string();
            if user.chars().chain(v.password.chars()).any(char::is_control) {
                return Err("the password is not valid".into());
            }
            if !v.password.is_empty() || user != a.user {
                (a.password, a.last) = (v.password, String::new());
            }
            if a.password.is_empty() {
                return Err("give a password".into());
            }
            (a.user, a.cookies) = (user, String::new());
        }
        if a.cookies.is_empty() && a.user.is_empty() {
            return Err("give cookies or a login".into());
        }
        if a.name.is_empty() {
            a.name = a.user.clone();
        }
        if a.id.is_empty() {
            a.id = new_id();
        }
        let shown = a.view();
        match old {
            Some(i) => l[i] = a,
            None => l.push(a),
        }
        self.save(&l)?;
        Ok(shown)
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        let mut l = self.list.lock().unwrap();
        l.retain(|a| a.id != id);
        self.save(&l)
    }

    /// Le compte à donner à yt-dlp pour cette adresse, s'il y en a un.
    pub fn lend(&self, url: &str) -> Option<Lent> {
        let a = self.list.lock().unwrap().iter().find(|a| site::covers(&a.site, url)).cloned()?;
        let path = self.run.join(format!("{}.txt", new_id()));
        let login = !a.user.is_empty();
        let text = match login {
            true => format!("--username {}\n--password {}\n", quoted(&a.user), quoted(&a.password)),
            false => a.cookies.clone(),
        };
        if let Err(e) = private(&path, &text) {
            tracing::warn!("WARN account {}: {e}", a.site);
            return None;
        }
        let flag = if login { "--config-locations" } else { "--cookies" };
        Some(Lent {
            id: a.id,
            args: vec![flag.into(), path.to_string_lossy().into_owned()],
            cookies: (!login).then(|| path.clone()),
            files: vec![path],
        })
    }

    /// Ce qu'a donné un compte prêté : il a servi (ses cookies renouvelés par le site sont
    /// gardés), ou le site n'en veut plus.
    pub fn back(&self, lent: &Lent, works: bool) {
        let fresh = lent
            .cookies
            .as_ref()
            .filter(|_| works)
            .and_then(|p| std::fs::read_to_string(p).ok())
            .filter(|t| !cookies(t).is_empty());
        let mut l = self.list.lock().unwrap();
        let Some(a) = l.iter_mut().find(|a| a.id == lent.id) else { return };
        let before = a.clone();
        a.last = if works { "ok" } else { "refused" }.into();
        if let Some(t) = fresh.filter(|_| a.user.is_empty()) {
            a.cookies = t;
        }
        if *a != before {
            if let Err(e) = self.save(&l) {
                tracing::warn!("WARN accounts: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const JAR: &str = "# Netscape HTTP Cookie File\n.agence.fr\tTRUE\t/\tTRUE\t4102444800\tsid\tabc\n";

    #[test]
    fn kept_private_and_lent() {
        let dir = std::env::temp_dir().join(format!("extract-acc-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = Accounts::open(&dir);
        let inp = |site: &str, cookies: &str, user: &str, password: &str| Input {
            site: site.into(),
            cookies: cookies.into(),
            user: user.into(),
            password: password.into(),
            ..Input::default()
        };
        assert!(s.put(None, inp("agence.fr", "bonjour", "", "")).unwrap_err().contains("cookies.txt"));
        assert!(s.put(None, inp("agence.fr", "", "", "")).is_err());
        assert_eq!(s.put(None, inp("agence.fr", "", "moi", "")).unwrap_err(), "give a password");
        let v = s.put(None, inp("https://www.agence.fr/", JAR, "", "")).unwrap();
        assert_eq!((v["site"].as_str(), v["state"].as_str()), (Some("agence.fr"), Some("new")));
        assert!(!serde_json::to_string(&s.view()).unwrap().contains("abc"));
        assert!(s.put(None, inp("agence.fr", JAR, "", "")).unwrap_err().contains("already"));
        assert!(s.lend("https://ailleurs.fr/x").is_none());
        let lent = s.lend("https://video.agence.fr/x").unwrap();
        assert_eq!(lent.args[0], "--cookies");
        let path = PathBuf::from(&lent.args[1]);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        // Le site a renouvelé un cookie : gardé.
        std::fs::write(&path, JAR.replace("abc", "neuf")).unwrap();
        s.back(&lent, true);
        drop(lent);
        assert!(!path.exists());
        let s = Accounts::open(&dir);
        assert_eq!(s.view()[0]["state"], "ok");
        assert!(std::fs::read_to_string(dir.join("accounts.json")).unwrap().contains("neuf"));
        // Un identifiant : dans le fichier de réglages, jamais dans les options.
        let id = s.view()[0]["id"].as_str().unwrap().to_string();
        s.put(Some(&id), inp("agence.fr", "", "moi", "l'été")).unwrap();
        let lent = s.lend("https://agence.fr/x").unwrap();
        assert!(!lent.args.join(" ").contains("été"));
        let text = std::fs::read_to_string(&lent.args[1]).unwrap();
        assert_eq!(text, "--username 'moi'\n--password 'l'\"'\"'été'\n");
        s.back(&lent, false);
        assert_eq!(s.view()[0]["state"], "refused");
        s.put(Some(&id), inp("agence.fr", "", "moi", "")).unwrap();
        s.remove(&id).unwrap();
        assert!(s.view().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn expired() {
        let a = Account { cookies: JAR.replace("4102444800", "1000"), last: "ok".into(), ..Default::default() };
        assert_eq!(a.state(2000), "expired");
        assert_eq!(a.state(500), "ok");
    }
}
