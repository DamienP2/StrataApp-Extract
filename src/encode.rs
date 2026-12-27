//! ffmpeg : la vidéo prise sur le site mise au format d'un profil du Core (Production › Profils),
//! coupée à ses points d'entrée et de sortie, cadrée ; les images et la petite version à regarder.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::Path, process::Command, sync::atomic::AtomicBool, time::Duration};

use crate::proc::{self, Fail};

/// Une image d'une autre forme que le profil (une vidéo verticale…).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Framing {
    Bars,
    #[default]
    Blur,
    Crop,
}

/// Ce qu'il y a dans un fichier.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Info {
    /// Le codec de l'image (vide : que du son) et du son (vide : muet).
    pub video: String,
    pub audio: String,
    pub width: u32,
    pub height: u32,
    /// « 25p », « 50i ».
    pub fps: String,
    pub duration: f64,
    #[serde(skip)]
    pub pixels: String,
    #[serde(skip)]
    pub container: String,
    /// Le débit du fichier (bits par seconde ; 0 : pas dit).
    #[serde(skip)]
    pub rate: f64,
    /// Une cadence régulière, des pixels carrés.
    #[serde(skip)]
    pub plain: bool,
}

fn failed(e: Fail) -> String {
    match e {
        Fail::Stopped => "stopped".into(),
        Fail::Missing => "ffmpeg is not on this server".into(),
        Fail::TimedOut => "ffmpeg does not answer".into(),
        Fail::Failed(m) => {
            let l = m.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
            tracing::warn!("WARN ffmpeg: {}", l.chars().take(300).collect::<String>());
            if m.contains("No space left") {
                "the storage is full".into()
            } else {
                "the conversion failed".into()
            }
        }
    }
}

pub fn probe(file: &Path) -> Result<Info, String> {
    let mut c = Command::new("ffprobe");
    c.args(["-v", "error", "-show_format", "-show_streams", "-of", "json"]).arg(file);
    let mut out = String::new();
    let stop = AtomicBool::new(false);
    proc::run(&mut c, "Extraction · lecture du fichier", &stop, Some(Duration::from_secs(60)), |l| out.push_str(l))
        .map_err(failed)?;
    let v: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    Ok(info(&v))
}

fn info(v: &Value) -> Info {
    let none = Vec::new();
    let streams = v["streams"].as_array().unwrap_or(&none);
    // Une pochette (l'image d'un fichier son) n'est pas une vidéo.
    let pic = streams.iter().find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
    let snd = streams.iter().find(|s| s["codec_type"] == "audio");
    let codec = |s: Option<&Value>| s.and_then(|s| s["codec_name"].as_str()).unwrap_or("").to_string();
    let n = |k: &str| pic.and_then(|p| p[k].as_u64()).unwrap_or(0) as u32;
    let rate = |k: &str| {
        let (a, b) = pic?[k].as_str()?.split_once('/')?;
        Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?).filter(|r| r.is_finite() && *r > 0.0)
    };
    let steady =
        matches!((rate("r_frame_rate"), rate("avg_frame_rate")), (Some(a), Some(b)) if (a / b - 1.0).abs() < 0.001);
    let square = pic.and_then(|p| p["sample_aspect_ratio"].as_str()).is_none_or(|s| matches!(s, "1:1" | "0:1"));
    let rate = rate("r_frame_rate");
    let fields = pic.and_then(|p| p["field_order"].as_str()).is_some_and(|f| !matches!(f, "progressive" | "unknown"));
    let fps = rate.map_or(String::new(), |r| {
        let (r, k) = if fields { (r * 2.0, 'i') } else { (r, 'p') };
        let t = format!("{r:.2}");
        format!("{}{k}", t.trim_end_matches('0').trim_end_matches('.'))
    });
    let sec = |x: &Value| x["duration"].as_str().and_then(|d| d.parse::<f64>().ok());
    Info {
        video: codec(pic),
        audio: codec(snd),
        width: n("width"),
        height: n("height"),
        fps,
        duration: sec(&v["format"]).or_else(|| pic.and_then(sec)).unwrap_or(0.0),
        pixels: pic.and_then(|p| p["pix_fmt"].as_str()).unwrap_or("").into(),
        container: v["format"]["format_name"].as_str().unwrap_or("").into(),
        rate: v["format"]["bit_rate"].as_str().and_then(|r| r.parse().ok()).unwrap_or(0.0),
        plain: steady && square,
    }
}

impl Info {
    /// Un navigateur sait-il le lire tel quel ?
    pub fn plays(&self) -> bool {
        let mp4 = self.container.contains("mp4");
        let sound = matches!(self.audio.as_str(), "" | "aac" | "mp3" | "opus");
        match self.video.as_str() {
            "" => (mp4 && sound) || (self.container == "wav" && self.audio == "pcm_s16le"),
            "h264" => mp4 && sound && self.pixels == "yuv420p" && !self.fps.ends_with('i'),
            _ => false,
        }
    }
}

/// L'image d'un profil : sa taille, sa cadence d'images entières, entrelacée ou non.
struct Picture {
    w: u32,
    h: u32,
    interlaced: bool,
    /// Deux fois la cadence (une image par trame), pour l'entrelacé.
    fields: &'static str,
}

fn picture(p: &Value) -> Picture {
    let size = p["size"].as_str().and_then(|s| s.split_once('×'));
    let (w, h) = size.and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1920, 1080));
    let fps = p["fps"].as_str().unwrap_or("25p");
    Picture { w, h, interlaced: fps.ends_with('i'), fields: if fps.starts_with("59.94") { "60000/1001" } else { "50" } }
}

/// Le nombre de lignes qu'il faut à un profil (None : que du son).
pub fn lines(p: &Value) -> Option<u32> {
    let i = picture(p);
    (p["kind"] == "video").then(|| i.w.min(i.h))
}

/// L'image a déjà la forme du profil, à un cheveu près : elle le remplit, sans bord ni fond.
fn same_shape(p: &Value, i: &Info) -> bool {
    let (t, w, h) = (picture(p), f64::from(i.width), f64::from(i.height));
    h > 0.0 && (w / h / (f64::from(t.w) / f64::from(t.h)) - 1.0).abs() < 0.015
}

/// Le filtre d'image : la taille du profil, le cadrage, l'entrelacement.
fn filter(p: &Value, framing: Framing) -> String {
    let Picture { w, h, interlaced, fields } = picture(p);
    let square = "scale='trunc(iw*sar/2)*2':ih,setsar=1";
    let color = "out_color_matrix=bt709:out_range=tv";
    let grow = "force_original_aspect_ratio=increase";
    let fit = "force_original_aspect_ratio=decrease:force_divisible_by=2";
    let mut f = match framing {
        Framing::Bars => {
            format!("{square},scale={w}:{h}:{fit}:{color},pad={w}:{h}:(ow-iw)/2:(oh-ih)/2")
        }
        Framing::Crop => format!("{square},scale={w}:{h}:{grow}:{color},crop={w}:{h}"),
        // Le fond : la même image, petite, floue et assombrie.
        Framing::Blur => {
            let (sw, sh) = (w / 8 * 2, h / 8 * 2);
            format!(
                "{square},split[a][b];\
                 [a]scale={sw}:{sh}:{grow},crop={sw}:{sh},gblur=sigma=12,eq=brightness=-0.12,\
                 scale={w}:{h}:{color}[bg];\
                 [b]scale={w}:{h}:{fit}:{color}[fg];\
                 [bg][fg]overlay=(W-w)/2:(H-h)/2"
            )
        }
    };
    f.push_str(",setsar=1");
    if interlaced {
        f.push_str(&format!(",fps={fields},interlace=scan=tff:lowpass=complex"));
    }
    f
}

/// La valeur d'un réglage du profil (`-b:v`…).
fn setting<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    let l = p["ffmpeg"].as_array()?;
    l.get(l.iter().position(|a| a == key)? + 1)?.as_str()
}

/// Le codec de l'image d'un profil, au nom que lui donne ffprobe (vide : ni H.264 ni H.265).
pub fn codec(p: &Value) -> &'static str {
    match setting(p, "-c:v") {
        Some("libx264") => "h264",
        Some("libx265") => "hevc",
        _ => "",
    }
}

/// « 12M », « 800k » : en bits par seconde.
fn bits(s: &str) -> Option<f64> {
    let (n, k) = match s.strip_suffix(['M', 'k']) {
        Some(n) => (n, if s.ends_with('M') { 1e6 } else { 1e3 }),
        None => (s, 1.0),
    };
    Some(n.parse::<f64>().ok()? * k)
}

/// L'image est déjà celle du profil (codec, taille, cadence, débit), prise depuis son début : elle
/// se copie, sans être recompressée. Un débit constant ne se garantit pas en copiant.
fn already(p: &Value, i: &Info, start: f64) -> bool {
    let t = picture(p);
    let most = setting(p, "-maxrate").or_else(|| setting(p, "-b:v")).and_then(bits).unwrap_or(0.0);
    p["kind"] == "video"
        && start == 0.0
        && !i.video.is_empty()
        && i.video == codec(p)
        && (i.width, i.height) == (t.w, t.h)
        && !t.interlaced
        && p["fps"] == *i.fps
        && setting(p, "-pix_fmt") == Some(&i.pixels)
        && setting(p, "-minrate").is_none()
        && i.plain
        && i.rate > 0.0
        && i.rate <= most
}

/// Les réglages du profil pour une image copiée : ceux du son et du fichier.
fn copied(p: &Value) -> Vec<String> {
    let mut o = vec!["-c:v".to_string(), "copy".into()];
    for k in ["-tag:v", "-c:a", "-b:a", "-ar", "-ac", "-movflags", "-f"] {
        if let Some(v) = setting(p, k) {
            o.extend([k.to_string(), v.to_string()]);
        }
    }
    o
}

/// Les arguments de ffmpeg pour ce profil, sans son filtre d'image : celui d'Extract prend la place.
/// x264 et x265 au réglage `veryfast` : trois à quatre fois plus vite, au même débit.
fn output(p: &Value) -> Vec<String> {
    let mut l = p["ffmpeg"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let mut o = Vec::new();
    while let Some(a) = l.next() {
        if matches!(a, "-vf" | "-filter:v") {
            l.next();
        } else if a == "-preset" && !codec(p).is_empty() {
            l.next();
            o.extend(["-preset".to_string(), "veryfast".into()]);
        } else {
            o.push(a.to_string());
        }
    }
    o
}

/// Ce qu'on garde de la source : de `start` à `end` (secondes ; None : sa fin).
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    pub start: f64,
    pub end: Option<f64>,
}

impl Cut {
    /// (début, durée) dans un fichier de cette durée.
    fn within(&self, duration: f64) -> Result<(f64, f64), String> {
        let end = self.end.unwrap_or(duration).min(duration);
        let start = self.start.max(0.0);
        if end - start < 0.04 {
            return Err("nothing between IN and OUT".into());
        }
        Ok((start, end - start))
    }
}

/// `framing` None : l'image est copiée.
fn arguments(p: &Value, src: &Path, i: &Info, cut: (f64, f64), framing: Option<Framing>, to: &Path) -> Vec<String> {
    let (start, len) = cut;
    let mut a: Vec<String> =
        ["-nostdin", "-hide_banner", "-v", "error", "-progress", "pipe:1", "-y"].map(String::from).to_vec();
    if start > 0.0 {
        a.extend(["-ss".into(), format!("{start:.3}")]);
    }
    a.extend(["-i".into(), src.to_string_lossy().into_owned()]);
    let silent = i.audio.is_empty();
    if silent {
        a.extend(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo"].map(String::from));
    }
    if p["kind"] == "video" {
        a.extend(["-map".into(), "0:v:0".into()]);
        if let Some(f) = framing {
            a.extend(["-vf".into(), filter(p, f)]);
        }
    }
    a.extend(["-map", if silent { "1:a:0" } else { "0:a:0" }].map(String::from));
    // Le son calé sur l'image, et jamais plus court qu'elle.
    a.extend(["-af", "aresample=async=1:first_pts=0,apad"].map(String::from));
    a.extend(["-t".into(), format!("{len:.3}")]);
    a.extend(if framing.is_some() { output(p) } else { copied(p) });
    if p["kind"] == "video" && framing.is_some() {
        for k in ["-color_primaries", "-color_trc", "-colorspace"] {
            a.extend([k.into(), "bt709".into()]);
        }
    }
    a.extend(["-map_metadata".into(), "-1".into(), to.to_string_lossy().into_owned()]);
    a
}

fn ffmpeg(args: &[String], task: &str, len: f64, stop: &AtomicBool, mut on: impl FnMut(f64)) -> Result<(), String> {
    let mut c = Command::new("ffmpeg");
    c.args(args);
    proc::run(&mut c, task, stop, None, |l| {
        let us = l.strip_prefix("out_time_us=").and_then(|v| v.parse::<f64>().ok());
        if let Some(us) = us.filter(|_| len > 0.0) {
            on((us / 1e6 / len).clamp(0.0, 1.0));
        }
    })
    .map_err(failed)
}

/// Met `src` au format du profil ; `on` : la part faite (0 à 1).
pub fn convert(
    p: &Value,
    src: &Path,
    cut: Cut,
    framing: Framing,
    to: &Path,
    stop: &AtomicBool,
    mut on: impl FnMut(f64),
) -> Result<(), String> {
    let i = probe(src)?;
    if p["kind"] == "video" && i.video.is_empty() {
        return Err("there is only sound on this page".into());
    }
    if p["kind"] != "video" && i.audio.is_empty() {
        return Err("this video has no sound".into());
    }
    let cut = cut.within(i.duration)?;
    let framing = if same_shape(p, &i) { Framing::Crop } else { framing };
    let task = format!("Conversion · {}", p["name"].as_str().unwrap_or(""));
    if already(p, &i, cut.0) {
        match ffmpeg(&arguments(p, src, &i, cut, None, to), &task, cut.1, stop, &mut on) {
            Err(e) if !stop.load(std::sync::atomic::Ordering::SeqCst) => tracing::info!("not copied ({e}): converted"),
            r => return r,
        }
    }
    let args = arguments(p, src, &i, cut, Some(framing), to);
    ffmpeg(&args, &task, cut.1, stop, on)
}

/// Une version que tout navigateur lit : la source telle quelle si elle l'est déjà, sinon en petit.
pub fn preview(src: &Path, to: &Path, stop: &AtomicBool) -> Result<(), String> {
    let i = probe(src)?;
    let mut a: Vec<String> = ["-nostdin", "-hide_banner", "-v", "error", "-y", "-i"].map(String::from).to_vec();
    a.push(src.to_string_lossy().into_owned());
    let copy = matches!(i.video.as_str(), "" | "h264")
        && matches!(i.audio.as_str(), "" | "aac" | "mp3")
        && matches!(i.pixels.as_str(), "" | "yuv420p")
        && !i.fps.ends_with('i');
    if !i.video.is_empty() {
        a.extend(["-map", "0:v:0"].map(String::from));
    }
    a.extend(["-map", "0:a:0?"].map(String::from));
    if copy {
        a.extend(["-c", "copy"].map(String::from));
    } else {
        let deint = if i.fps.ends_with('i') { "bwdif=mode=send_frame," } else { "" };
        let vf = format!("{deint}scale='trunc(iw*sar*min(1,540/ih)/2)*2':'min(540,trunc(ih/2)*2)',setsar=1");
        a.extend(["-vf", &vf, "-c:v", "libx264", "-preset", "veryfast", "-crf", "25"].map(String::from));
        a.extend(["-pix_fmt", "yuv420p", "-g", "50", "-c:a", "aac", "-b:a", "128k", "-ac", "2"].map(String::from));
    }
    a.extend(["-movflags", "+faststart", "-f", "mp4"].map(String::from));
    a.push(to.to_string_lossy().into_owned());
    ffmpeg(&a, "Extraction · aperçu", i.duration, stop, |_| {})
}

/// Une image du fichier, à `at` secondes, en JPEG.
pub fn picture_at(src: &Path, at: f64, to: &Path, stop: &AtomicBool) -> Result<(), String> {
    let mut a: Vec<String> = ["-nostdin", "-hide_banner", "-v", "error", "-y", "-ss"].map(String::from).to_vec();
    a.extend([format!("{:.3}", at.max(0.0)), "-i".into(), src.to_string_lossy().into_owned()]);
    let vf = "scale='trunc(iw*sar*min(1,360/ih)/2)*2':'min(360,trunc(ih/2)*2)',setsar=1";
    a.extend(["-frames:v", "1", "-vf", vf, "-q:v", "4", "-f", "image2"].map(String::from));
    a.push(to.to_string_lossy().into_owned());
    ffmpeg(&a, "Extraction · image", 0.0, stop, |_| {})?;
    to.is_file().then_some(()).ok_or_else(|| "no picture".into())
}

/// Une bande de douze images prises tout au long.
pub fn strip(src: &Path, duration: f64, to: &Path, stop: &AtomicBool) -> Result<(), String> {
    const N: usize = 12;
    let mut a: Vec<String> = ["-nostdin", "-hide_banner", "-v", "error", "-y"].map(String::from).to_vec();
    let mut f = String::new();
    for i in 0..N {
        let at = duration * (i as f64 + 0.5) / N as f64;
        a.extend(["-ss".into(), format!("{at:.3}"), "-i".into(), src.to_string_lossy().into_owned()]);
        f.push_str(&format!("[{i}:v:0]trim=end_frame=1,scale=128:72:force_original_aspect_ratio=increase,"));
        f.push_str(&format!("crop=128:72,setsar=1,setpts=0[v{i}];"));
    }
    f.push_str(&(0..N).map(|i| format!("[v{i}]")).collect::<String>());
    f.push_str(&format!("hstack=inputs={N}"));
    a.extend(["-filter_complex", &f, "-frames:v", "1", "-q:v", "4", "-f", "image2"].map(String::from));
    a.push(to.to_string_lossy().into_owned());
    ffmpeg(&a, "Extraction · images", 0.0, stop, |_| {})?;
    to.is_file().then_some(()).ok_or_else(|| "no picture".into())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    /// Les profils d'un Core neuf (`StrataCore` : `profiles::defaults`), tels qu'il les donne.
    pub fn web() -> Value {
        json!({ "id": "web", "name": "Web", "kind": "video", "codec": "H.264", "size": "1920×1080", "fps": "25p", "ext": "mp4",
            "ffmpeg": ["-vf", "scale=1920:1080", "-r", "25", "-c:v", "libx264", "-preset", "fast", "-pix_fmt", "yuv420p", "-g", "50",
                "-b:v", "8M", "-maxrate", "12M", "-bufsize", "16M", "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-ac", "2",
                "-movflags", "+faststart", "-f", "mp4"] })
    }

    pub fn antenne() -> Value {
        json!({ "id": "antenne-hd", "name": "Antenne HD", "kind": "video", "codec": "XDCAM HD422", "size": "1920×1080", "fps": "50i", "ext": "mxf",
            "ffmpeg": ["-vf", "scale=1920:1080:interl=1", "-r", "25", "-c:v", "mpeg2video", "-pix_fmt", "yuv422p", "-g", "12", "-b:v", "50M",
                "-minrate", "50M", "-maxrate", "50M", "-bufsize", "17825792", "-rc_init_occupancy", "17825792", "-sc_threshold", "1000000000",
                "-bf", "2", "-flags", "+ildct+ilme", "-top", "1", "-c:a", "pcm_s24le", "-ar", "48000", "-ac", "8", "-f", "mxf"] })
    }

    pub fn son() -> Value {
        json!({ "id": "web-stereo", "name": "Web stéréo", "kind": "audio", "codec": "AAC", "ext": "mp4",
            "ffmpeg": ["-vn", "-c:a", "aac", "-b:a", "192k", "-ar", "48000", "-ac", "2", "-f", "mp4"] })
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("extract-{name}-{}", crate::new_id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Une source d'essai de 4 s à cette taille, avec ou sans son.
    pub fn source(to: &Path, size: &str, sound: bool) {
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("testsrc2=s={size}:r=30:d=4")]);
        if sound {
            c.args(["-f", "lavfi", "-i", "sine=f=440:r=44100:d=4", "-c:a", "aac"]);
        }
        c.args(["-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]).arg(to);
        assert!(c.status().unwrap().success());
    }

    fn has_ffmpeg() -> bool {
        Command::new("ffmpeg").arg("-version").output().is_ok()
    }

    #[test]
    fn already_right_is_copied() {
        let good = Info {
            video: "h264".into(),
            audio: "opus".into(),
            width: 1920,
            height: 1080,
            fps: "25p".into(),
            duration: 4.0,
            pixels: "yuv420p".into(),
            rate: 5e6,
            plain: true,
            ..Info::default()
        };
        assert!(already(&web(), &good, 0.0) && !already(&web(), &good, 1.0));
        for bad in [
            Info { video: "av1".into(), ..good.clone() },
            Info { height: 1088, ..good.clone() },
            Info { fps: "30p".into(), ..good.clone() },
            Info { rate: 13e6, ..good.clone() },
            Info { rate: 0.0, ..good.clone() },
            Info { plain: false, ..good.clone() },
        ] {
            assert!(!already(&web(), &bad, 0.0), "{bad:?}");
        }
        assert!(!already(&antenne(), &good, 0.0) && !already(&son(), &good, 0.0));
        // Pour de vrai : l'image est la même, le son est au profil.
        let d = dir("copie");
        let src = d.join("s.mkv");
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=25:d=3", "-f", "lavfi", "-i", "sine=d=3"]);
        c.args(["-c:v", "libx264", "-preset", "ultrafast", "-b:v", "4M", "-maxrate", "5M", "-bufsize", "5M"]);
        c.args(["-pix_fmt", "yuv420p", "-c:a", "libopus"]).arg(&src);
        assert!(c.status().unwrap().success());
        let to = d.join("t.mp4");
        assert!(already(&web(), &probe(&src).unwrap(), 0.0), "{:?}", probe(&src));
        convert(&web(), &src, Cut { start: 0.0, end: Some(2.0) }, Framing::Blur, &to, &Default::default(), |_| {})
            .unwrap();
        let i = probe(&to).unwrap();
        assert!(i.plays() && i.audio == "aac" && (i.duration - 2.0).abs() < 0.15, "{i:?}");
        let first = |f: &Path| {
            let mut c = Command::new("ffmpeg");
            c.args(["-v", "error", "-i"]).arg(f).args(["-map", "0:v", "-frames:v", "10", "-f", "framemd5", "-"]);
            let o = String::from_utf8(c.output().unwrap().stdout).unwrap();
            o.lines()
                .filter(|l| !l.starts_with('#'))
                .map(|l| l.rsplit(',').next().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(first(&src), first(&to));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn follows_the_profile() {
        let o = output(&web());
        assert!(!o.iter().any(|a| a == "-vf" || a.starts_with("scale")));
        assert!(o.contains(&"libx264".to_string()) && o.contains(&"8M".to_string()));
        assert_eq!((lines(&web()), lines(&son())), (Some(1080), None));
        let vertical = json!({ "kind": "video", "size": "1080×1920", "fps": "25p" });
        assert_eq!(lines(&vertical), Some(1080));
        assert!(filter(&antenne(), Framing::Crop).ends_with("fps=50,interlace=scan=tff:lowpass=complex"));
        assert!(!filter(&web(), Framing::Bars).contains("interlace"));
        let i = |width, height| Info { width, height, ..Info::default() };
        assert!(same_shape(&web(), &i(848, 480)) && same_shape(&web(), &i(1280, 720)));
        assert!(
            !same_shape(&web(), &i(1080, 1920)) && !same_shape(&web(), &i(1280, 660)) && !same_shape(&web(), &i(0, 0))
        );
        let c = Cut { start: 1.0, end: Some(9.0) };
        assert_eq!(c.within(4.0), Ok((1.0, 3.0)));
        assert!(Cut { start: 5.0, end: None }.within(4.0).is_err());
    }

    #[test]
    fn converts_for_real() {
        if !has_ffmpeg() {
            return;
        }
        let d = dir("conv");
        let stop = AtomicBool::new(false);
        let (tall, mute) = (d.join("tall.mp4"), d.join("mute.mp4"));
        source(&tall, "360x640", true);
        source(&mute, "640x360", false);
        let cut = Cut { start: 1.0, end: Some(3.0) };
        for (k, f) in [Framing::Bars, Framing::Blur, Framing::Crop].into_iter().enumerate() {
            let to = d.join(format!("{k}.mp4"));
            let mut seen = 0.0;
            convert(&web(), &tall, cut, f, &to, &stop, |p| seen = p).unwrap();
            let i = probe(&to).unwrap();
            assert_eq!((i.width, i.height, i.fps.as_str(), i.video.as_str()), (1920, 1080, "25p", "h264"));
            assert!((i.duration - 2.0).abs() < 0.1 && i.audio == "aac" && i.plays(), "{i:?}");
            assert!(seen > 0.5, "{seen}");
        }
        // L'antenne : entrelacé, huit pistes ; une source muette reçoit du silence.
        let to = d.join("a.mxf");
        convert(&antenne(), &mute, cut, Framing::Blur, &to, &stop, |_| {}).unwrap();
        let i = probe(&to).unwrap();
        assert_eq!((i.width, i.video.as_str(), i.audio.as_str()), (1920, "mpeg2video", "pcm_s24le"));
        assert_eq!(i.fps, "50i");
        assert!((i.duration - 2.0).abs() < 0.1 && !i.plays());
        let small = d.join("p.mp4");
        preview(&to, &small, &stop).unwrap();
        assert!(probe(&small).unwrap().plays());
        // Le son seul.
        let to = d.join("s.mp4");
        convert(&son(), &tall, Cut { start: 0.0, end: None }, Framing::Bars, &to, &stop, |_| {}).unwrap();
        let i = probe(&to).unwrap();
        assert!(i.video.is_empty() && i.plays() && (i.duration - 4.0).abs() < 0.2, "{i:?}");
        let e = convert(&son(), &mute, cut, Framing::Bars, &to, &stop, |_| {});
        assert_eq!(e.unwrap_err(), "this video has no sound");
        strip(&tall, 4.0, &d.join("b.jpg"), &stop).unwrap();
        picture_at(&tall, 1.0, &d.join("i.jpg"), &stop).unwrap();
        assert_eq!(probe(&d.join("b.jpg")).unwrap().width, 128 * 12);
        let _ = std::fs::remove_dir_all(d);
    }
}
