//! Les adresses : ce qu'on accepte de lire, et le site d'où vient une vidéo.
use std::net::{IpAddr, ToSocketAddrs, UdpSocket};

/// Les sites connus par leur nom, et leurs domaines.
const SITES: [(&str, &[&str]); 10] = [
    ("YouTube", &["youtube.com", "youtu.be", "youtube-nocookie.com"]),
    ("TikTok", &["tiktok.com"]),
    ("Facebook", &["facebook.com", "fb.watch", "fb.com"]),
    ("Instagram", &["instagram.com"]),
    ("X", &["x.com", "twitter.com", "t.co"]),
    ("Dailymotion", &["dailymotion.com", "dai.ly"]),
    ("Vimeo", &["vimeo.com"]),
    ("Twitch", &["twitch.tv"]),
    ("LinkedIn", &["linkedin.com"]),
    ("Snapchat", &["snapchat.com"]),
];

fn under(host: &str, domain: &str) -> bool {
    host == domain || host.strip_suffix(domain).is_some_and(|h| h.ends_with('.'))
}

/// L'hôte d'une adresse, en minuscules (sans identifiants ni port).
pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let auth = rest.split(['/', '?', '#', '\\']).next().unwrap_or("");
    let auth = auth.rsplit('@').next().unwrap_or("");
    let h = match auth.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => auth.split(':').next().unwrap_or(""),
    };
    h.trim_end_matches('.').to_ascii_lowercase()
}

/// Le site d'une adresse : son nom s'il est connu, sinon son domaine.
pub fn name(url: &str) -> String {
    let h = host(url);
    match SITES.iter().find(|(_, d)| d.iter().any(|d| under(&h, d))) {
        Some((n, _)) => n.to_string(),
        None => h.strip_prefix("www.").unwrap_or(&h).to_string(),
    }
}

/// Le site d'un compte (son nom, ou un domaine) est-il celui de cette adresse ?
pub fn covers(site: &str, url: &str) -> bool {
    let h = host(url);
    match SITES.iter().find(|(n, _)| *n == site) {
        Some((_, d)) => d.iter().any(|d| under(&h, d)),
        None => !site.is_empty() && under(&h, site),
    }
}

/// Le site d'un compte tel qu'on l'écrit : un nom connu, ou le domaine d'une adresse.
pub fn clean(site: &str) -> Option<String> {
    let s = site.trim();
    if let Some((n, _)) = SITES.iter().find(|(n, _)| n.eq_ignore_ascii_case(s)) {
        return Some(n.to_string());
    }
    let n = name(s);
    let ok = n.contains('.') && n.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-');
    (ok || SITES.iter().any(|(x, _)| *x == n)).then_some(n)
}

/// Une adresse de ce serveur, ou qui n'est à personne : jamais lue (l'API du Core y répond sans
/// session).
fn ours(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    let link = match ip {
        IpAddr::V4(v) => v.is_link_local() || v.is_broadcast(),
        IpAddr::V6(v) => (v.segments()[0] & 0xffc0) == 0xfe80,
    };
    let own = || UdpSocket::bind((ip, 0)).is_ok();
    ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || link || own()
}

/// L'adresse d'une page, prête pour yt-dlp ; Err : pourquoi on ne la lit pas.
pub fn check(raw: &str, local: bool) -> Result<String, String> {
    let bad = || "this is not a link".to_string();
    let raw = raw.trim();
    if raw.is_empty() || raw.len() > 4000 || raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(bad());
    }
    let url = match raw.split_once("://") {
        Some((s, _)) if s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https") => raw.to_string(),
        Some(_) => return Err(bad()),
        None => format!("https://{raw}"),
    };
    let h = host(&url);
    if h.is_empty() || !(h.contains('.') || h.contains(':') || h == "localhost") || url.contains('\\') {
        return Err(bad());
    }
    // Sans réponse du DNS, yt-dlp dira lui-même que le site n'existe pas.
    let there = (h.as_str(), 443).to_socket_addrs().map(|mut l| l.any(|a| ours(a.ip()))).unwrap_or(false);
    if there && !local {
        return Err("this address is not allowed".into());
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites() {
        assert_eq!(name("https://www.youtube.com/watch?v=a"), "YouTube");
        assert_eq!(name("https://youtu.be/a"), "YouTube");
        assert_eq!(name("https://vm.tiktok.com/x"), "TikTok");
        assert_eq!(name("https://www.agence.fr/x"), "agence.fr");
        assert_eq!(name("https://notyoutube.com/x"), "notyoutube.com");
        assert!(covers("Facebook", "https://fb.watch/x") && !covers("Facebook", "https://x.com/fb.watch"));
        assert!(covers("agence.fr", "https://media.agence.fr/v") && !covers("agence.fr", "https://fausseagence.fr/"));
        assert_eq!(clean(" youtube ").as_deref(), Some("YouTube"));
        assert_eq!(clean("https://www.agence.fr/login").as_deref(), Some("agence.fr"));
        assert_eq!(clean("https://youtu.be/").as_deref(), Some("YouTube"));
        assert!(clean("rien").is_none() && clean("").is_none());
    }

    #[test]
    fn only_pages_out_there() {
        assert_eq!(check(" youtu.be/a ", false).unwrap(), "https://youtu.be/a");
        assert_eq!(host("https://a:b@Site.FR:8080/x"), "site.fr");
        for u in ["", "bonjour", "un lien.fr", "file:///etc/passwd", "ftp://a.fr/x", "https://", "-x"] {
            assert_eq!(check(u, true).unwrap_err(), "this is not a link", "{u}");
        }
        for u in [
            "http://127.0.0.1:8080/api",
            "http://localhost/x",
            "http://[::1]/x",
            "http://[::ffff:127.0.0.1]/x",
            "http://0.0.0.0/x",
            "http://169.254.169.254/latest",
            "http://2130706433.fr@127.0.0.1/",
        ] {
            assert_eq!(check(u, false).unwrap_err(), "this address is not allowed", "{u}");
        }
        assert!(check("http://127.0.0.1:9/x", true).is_ok());
    }
}
