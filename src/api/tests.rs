//! D'un bout à l'autre : un site servi ici, un faux yt-dlp (le vrai lit les sites du dehors), un
//! faux Core qui donne les profils et copie les fichiers, et la vraie conversion.
use super::*;
use crate::{accounts::Accounts, encode::tests as profiles, looks::Looks, videos::Videos};
use axum::http::Method;
use std::{path::Path, process::Command, sync::Mutex};

struct Bench {
    app: Arc<App>,
    dir: PathBuf,
    /// Les envois demandés au Core.
    sent: Arc<Mutex<Vec<Value>>>,
}

/// Se conduit comme yt-dlp : décrit la page, ou écrit la vidéo d'essai là où on le lui dit.
const FAKE: &str = r#"#!/bin/bash
case "$*" in *reserve*) case "$*" in *--cookies*) ;; *) echo "ERROR: [x] a: Sign in to confirm" >&2; exit 1;; esac;; esac
prev=""; out=""; mode=get; for a in "$@"; do [ "$prev" = -o ] && out="$a"; [ "$a" = -J ] && mode=look; [ "$a" = ba/b ] && mode=get; prev="$a"; done
stem="${out%.%(ext)s}"
if [ $mode = look ]; then cp SRC.jpg "$stem.jpg"; echo '{"title":"Le plongeon","uploader":"hautvol","duration":4,"upload_date":"20261225","webpage_url":"https://exemple.fr/v","formats":[{"vcodec":"h264","width":360,"height":640}]}'; exit; fi
echo "@50|100|NA|1000|h264|aac"; cp SRC.mp4 "$stem.mp4"
"#;

async fn bench(name: &str) -> Bench {
    let dir = std::env::temp_dir().join(format!("extract-api-{name}-{}", crate::new_id()));
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let src = dir.join("src");
    profiles::source(&src.with_extension("mp4"), "360x640", true);
    crate::encode::picture_at(&src.with_extension("mp4"), 1.0, &src.with_extension("jpg"), &Default::default())
        .unwrap();
    let bin = dir.join("bin/yt-dlp");
    std::fs::write(&bin, FAKE.replace("SRC", &src.to_string_lossy())).unwrap();
    Command::new("chmod").arg("+x").arg(&bin).status().unwrap();
    let sent = Arc::new(Mutex::new(Vec::new()));
    let runtime = json!({ "profiles": [profiles::web(), profiles::antenne(), profiles::son(), { "id": "img", "kind": "image" }],
        "sends": [{ "id": "nas", "name": "NAS" }], "storage": { "videos": { "limit": 0 } } });
    let keep = sent.clone();
    let core = Router::new()
        .route("/api/apps/extract/runtime", get(move || async move { Json(runtime) }))
        .route(
            "/api/apps/extract/sends",
            post(move |Json(b): Json<Value>| async move {
                assert!(Path::new(b["file"].as_str().unwrap()).is_file());
                keep.lock().unwrap().push(b);
                Json(json!({ "id": "j1" }))
            }),
        )
        .route(
            "/api/apps/extract/sends/j1",
            get(|| async { Json(json!({ "state": "done", "name": "Le plongeon (2).mp4" })) }),
        );
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, core).await });
    let app = Arc::new(App {
        core: crate::core::Core::new(&url),
        accounts: Accounts::open(&dir),
        looks: Looks::open(dir.join("v/looks")),
        videos: Videos::open(dir.join("v"), &dir),
        data_dir: dir.clone(),
        local_sites: false,
    });
    crate::videos::start(&app);
    Bench { app, dir, sent }
}

impl Bench {
    async fn call(&self, m: Method, path: &str, rights: &str, body: Value) -> (StatusCode, Vec<u8>, Response) {
        let r = axum::http::Request::builder()
            .method(m)
            .uri(path)
            .header("x-strata-user-id", if rights.starts_with("autre,") { "u2" } else { "u" })
            .header("x-strata-user-name", "Ann")
            .header("x-strata-rights", rights)
            .header("x-strata-admin", if rights == "admin" { "1" } else { "0" })
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let r = crate::router(self.app.clone()).oneshot(r).await.unwrap();
        let (p, b) = r.into_parts();
        let b = axum::body::to_bytes(b, usize::MAX).await.unwrap().to_vec();
        (p.status, b, Response::from_parts(p, Body::empty()))
    }

    async fn json(&self, m: Method, path: &str, body: Value) -> Value {
        let (s, b, _) = self.call(m, path, EVERY, body).await;
        assert!(s.is_success(), "{path}: {s} {}", String::from_utf8_lossy(&b));
        serde_json::from_slice(&b).unwrap_or(Value::Null)
    }

    async fn until(&self, what: &str, mut f: impl FnMut() -> bool) {
        for _ in 0..600 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("{what}: {:?}", self.app.videos.list());
    }
}

const CREATE: &str = user::CREATE;
/// Tout, sauf les comptes.
const EVERY: &str = "extract.create,extract.download,extract.own,extract.share,extract.others,extract.send";

#[tokio::test(flavor = "multi_thread")]
async fn from_a_link_to_the_server() {
    let b = bench("lien").await;
    let url = json!({ "url": "https://exemple.fr/v" });
    let (s, _, _) = b.call(Method::POST, "/api/looks", "", url.clone()).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _, _) = b.call(Method::POST, "/api/looks", CREATE, json!({ "url": "http://127.0.0.1/x" })).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let id = b.json(Method::POST, "/api/looks", url).await["id"].as_str().unwrap().to_string();
    b.until("look", || b.app.looks.view(&id).unwrap()["strip"] == true).await;
    let v = b.json(Method::GET, &format!("/api/looks/{id}"), Value::Null).await;
    assert_eq!((v["meta"]["title"].as_str(), v["preview"].as_str()), (Some("Le plongeon"), Some("ok")));
    let (s, clip, _) = b.call(Method::GET, &format!("/api/looks/{id}/preview"), CREATE, Value::Null).await;
    assert!(s.is_success() && clip.len() > 1000);

    let ask = json!({ "url": "https://exemple.fr/v", "look": id, "profile": "web", "framing": "blur", "start": 1.0, "end": 3.0,
        "server": "nas", "dir": "/Web/2026-12-26/" });
    let v = b.json(Method::POST, "/api/videos", ask.clone()).await["id"].as_str().unwrap().to_string();
    assert!(b.app.looks.view(&id).is_none());
    b.until("sent", || b.app.videos.get(&v).unwrap().sent[0].state == "ok").await;
    let d = b.app.videos.get(&v).unwrap();
    assert_eq!(
        (d.name.as_str(), d.by.as_str(), d.site.as_str(), d.profile_name.as_str()),
        ("Le plongeon", "Ann", "exemple.fr", "Web")
    );
    assert_eq!((d.info.width, d.info.height, d.small, d.picture), (1920, 1080, false, true));
    assert!((d.info.duration - 2.0).abs() < 0.1);
    assert_eq!(d.sent[0].file, "Le plongeon (2).mp4");
    let job = b.sent.lock().unwrap()[0].clone();
    assert_eq!((job["dir"].as_str(), job["name"].as_str()), (Some("Web/2026-12-26"), Some("Le plongeon.mp4")));

    let (s, _, _) = b.call(Method::GET, &format!("/api/videos/{v}/file"), CREATE, Value::Null).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, f, h) = b.call(Method::GET, &format!("/api/videos/{v}/file"), user::DOWNLOAD, Value::Null).await;
    assert!(s.is_success() && f.len() as u64 == d.size);
    assert_eq!(h.headers()["content-disposition"], "attachment; filename*=UTF-8''Le%20plongeon.mp4");
    let (s, _, _) = b.call(Method::GET, &format!("/api/videos/{v}/thumb"), "", Value::Null).await;
    assert!(s.is_success());
    for bad in [
        json!({ "profile": "img" }),
        json!({ "profile": "web", "server": "autre" }),
        json!({ "profile": "web", "start": 3.0, "end": 1.0 }),
    ] {
        let mut a = ask.clone();
        a.as_object_mut().unwrap().extend(bad.as_object().unwrap().clone());
        assert_eq!(b.call(Method::POST, "/api/videos", EVERY, a).await.0, StatusCode::BAD_REQUEST, "{bad}");
    }
    // Envoyer, dès l'extraction ou après, a son droit.
    assert_eq!(b.call(Method::POST, "/api/videos", CREATE, ask).await.0, StatusCode::FORBIDDEN);
    let one = format!("/api/videos/{v}");
    let to = json!({ "server": "nas" });
    assert_eq!(b.call(Method::POST, &format!("{one}/send"), CREATE, to).await.0, StatusCode::FORBIDDEN);
    // Personnelle : un autre ne la voit pas ; partagée, il la lit sans pouvoir y toucher.
    for (path, m) in [("play", Method::GET), ("thumb", Method::GET), ("file", Method::GET), ("send", Method::POST)] {
        let rights = "autre,extract.download,extract.send";
        let r = b.call(m, &format!("{one}/{path}"), rights, json!({ "server": "nas" })).await;
        assert_eq!(r.0, StatusCode::NOT_FOUND, "{path}");
    }
    let to_all = json!({ "all": true, "groups": ["jt"] });
    for (rights, said) in [
        (user::OWN, StatusCode::FORBIDDEN),
        ("autre,extract.share", StatusCode::NOT_FOUND),
        (user::SHARE, StatusCode::NO_CONTENT),
        ("autre,extract.share", StatusCode::FORBIDDEN),
    ] {
        assert_eq!(b.call(Method::PUT, &format!("{one}/share"), rights, to_all.clone()).await.0, said, "{rights}");
    }
    assert!(b.app.videos.get(&v).unwrap().share.groups.is_empty());
    assert!(b.call(Method::GET, &format!("{one}/play"), "autre,", Value::Null).await.0.is_success());
    assert_eq!(b.call(Method::GET, &format!("{one}/file"), "autre,", Value::Null).await.0, StatusCode::FORBIDDEN);
    // La sienne avec `own`, celle d'un autre avec `others` seulement.
    let named = json!({ "name": "Plongeon" });
    for (rights, said) in [
        (CREATE, StatusCode::FORBIDDEN),
        ("autre,extract.own", StatusCode::FORBIDDEN),
        (user::OWN, StatusCode::NO_CONTENT),
        ("autre,extract.others", StatusCode::NO_CONTENT),
    ] {
        assert_eq!(b.call(Method::PATCH, &one, rights, named.clone()).await.0, said, "{rights}");
    }
    for rights in [CREATE, "autre,extract.own"] {
        assert_eq!(b.call(Method::DELETE, &one, rights, Value::Null).await.0, StatusCode::FORBIDDEN);
    }
    b.json(Method::DELETE, &format!("/api/videos/{v}"), Value::Null).await;
    assert!(!b.app.videos.folder(&v).exists() && b.app.videos.list().is_empty());
    let _ = std::fs::remove_dir_all(&b.dir);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_then_again() {
    let b = bench("compte").await;
    let ask = json!({ "url": "exemple.fr/reserve", "profile": "antenne-hd" });
    let v = b.json(Method::POST, "/api/videos", ask).await["id"].as_str().unwrap().to_string();
    b.until("error", || b.app.videos.get(&v).unwrap().state == videos::State::Error).await;
    assert_eq!(b.app.videos.get(&v).unwrap().error, crate::ytdlp::LOGIN);
    let jar =
        json!({ "site": "exemple.fr", "name": "Rédaction", "cookies": ".exemple.fr\tTRUE\t/\tTRUE\t0\tsid\tsecret" });
    assert_eq!(b.call(Method::POST, "/api/accounts", EVERY, jar.clone()).await.0, StatusCode::FORBIDDEN);
    let (s, r, _) = b.call(Method::POST, "/api/accounts", user::ACCOUNTS, jar).await;
    assert!(s.is_success() && !String::from_utf8_lossy(&r).contains("secret"));
    b.json(Method::POST, &format!("/api/videos/{v}/retry"), Value::Null).await;
    b.until("ready", || b.app.videos.get(&v).unwrap().state == videos::State::Ready).await;
    let d = b.app.videos.get(&v).unwrap();
    // L'antenne : un MXF que le navigateur ne lit pas, donc une petite version.
    assert_eq!((d.file.as_str(), d.small, d.info.fps.as_str()), ("video.mxf", true, "50i"));
    let (s, _, h) = b.call(Method::GET, &format!("/api/videos/{v}/play"), "", Value::Null).await;
    assert!(s.is_success() && h.headers()["content-type"] == "video/mp4");
    assert_eq!(b.app.accounts.view()[0]["state"], "ok");
    assert!(std::fs::read_dir(b.dir.join("run")).unwrap().next().is_none());
    let _ = std::fs::remove_dir_all(&b.dir);
}
