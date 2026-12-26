//! Lancer yt-dlp et ffmpeg : chacun dans son groupe de processus (les programmes qu'il lance
//! s'arrêtent avec lui), derrière tout le reste du serveur (`nice`), arrêté quand on le demande.
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Read},
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

/// Extract s'arrête : plus rien ne se lance, ce qui tourne est arrêté.
static CLOSING: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// Ce qu'on demande d'arrêter.
pub type Stop = Arc<AtomicBool>;

#[derive(Debug, PartialEq)]
pub enum Fail {
    /// Arrêté parce qu'on l'a demandé.
    Stopped,
    /// Le programme n'est pas là.
    Missing,
    TimedOut,
    /// Il a échoué ; la fin de ce qu'il a dit.
    Failed(String),
}

/// Arrête tout (`SIGTERM` reçu) et attend un instant que ce soit fait.
pub fn close() {
    CLOSING.store(true, Ordering::SeqCst);
    let until = Instant::now() + Duration::from_secs(5);
    while RUNNING.load(Ordering::SeqCst) > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn closing() -> bool {
    CLOSING.load(Ordering::SeqCst)
}

/// Lance un programme et donne chaque ligne de sa sortie ; `task` le nomme dans le Core.
pub fn run(
    cmd: &mut Command,
    task: &str,
    stop: &AtomicBool,
    limit: Option<Duration>,
    mut line: impl FnMut(&str),
) -> Result<(), Fail> {
    let asked = || closing() || stop.load(Ordering::SeqCst);
    if asked() {
        return Err(Fail::Stopped);
    }
    cmd.env("STRATA_TASK", task).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0);
    // SAFETY : entre fork et exec, seulement des appels au noyau.
    unsafe {
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            libc::setpriority(libc::PRIO_PROCESS, 0, 15);
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Fail::Missing,
        _ => Fail::Failed(e.to_string()),
    })?;
    RUNNING.fetch_add(1, Ordering::SeqCst);
    let kill = |pid: u32| {
        // SAFETY : un signal au groupe du programme, encore là (pas encore attendu).
        unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
    };
    let (tx, rx) = mpsc::channel::<String>();
    let out = child.stdout.take().map(|o| {
        std::thread::spawn(move || {
            for l in BufReader::new(o).split(b'\n').map_while(Result::ok) {
                if tx.send(String::from_utf8_lossy(&l).trim_end().to_string()).is_err() {
                    break;
                }
            }
        })
    });
    let err = child.stderr.take().map(|e| {
        std::thread::spawn(move || {
            let mut tail: VecDeque<u8> = VecDeque::new();
            let (mut e, mut b) = (e, [0u8; 4096]);
            while let Ok(n @ 1..) = e.read(&mut b) {
                tail.extend(&b[..n]);
                let over = tail.len().saturating_sub(16 << 10);
                tail.drain(..over);
            }
            String::from_utf8_lossy(&tail.into_iter().collect::<Vec<_>>()).into_owned()
        })
    });
    let until = limit.map(|l| Instant::now() + l);
    let mut end = Ok(());
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(l) => line(&l),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if asked() {
            end = Err(Fail::Stopped);
        } else if until.is_some_and(|u| Instant::now() > u) {
            end = Err(Fail::TimedOut);
        }
        if end.is_err() {
            kill(child.id());
            break;
        }
    }
    // Sa sortie est fermée : il finit (ou il vient d'être arrêté).
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if asked() || until.is_some_and(|u| Instant::now() > u) {
                    kill(child.id());
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(_) => break None,
        }
    };
    RUNNING.fetch_sub(1, Ordering::SeqCst);
    if let Some(t) = out {
        let _ = t.join();
    }
    let said = err.and_then(|t| t.join().ok()).unwrap_or_default();
    end?;
    match status {
        Some(s) if s.success() => Ok(()),
        _ if asked() => Err(Fail::Stopped),
        _ => Err(Fail::Failed(said)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(s: &str) -> Command {
        let mut c = Command::new("sh");
        c.args(["-c", s]);
        c
    }

    #[test]
    fn lines_failure_and_stop() {
        let stop = AtomicBool::new(false);
        let mut l = Vec::new();
        run(&mut sh("echo a; echo b"), "t", &stop, None, |x| l.push(x.to_string())).unwrap();
        assert_eq!(l, ["a", "b"]);
        let e = run(&mut sh("echo non >&2; exit 3"), "t", &stop, None, |_| {});
        assert_eq!(e, Err(Fail::Failed("non\n".into())));
        let e = run(&mut Command::new("rien-de-tel"), "t", &stop, None, |_| {});
        assert_eq!(e, Err(Fail::Missing));
        // Ce qu'il a lancé s'arrête avec lui.
        let t = Instant::now();
        let ms = Duration::from_millis(300);
        let e = run(&mut sh("sleep 30 & sleep 30"), "t", &stop, Some(ms), |_| {});
        assert_eq!(e, Err(Fail::TimedOut));
        assert!(t.elapsed() < Duration::from_secs(5));
        stop.store(true, Ordering::SeqCst);
        assert_eq!(run(&mut sh("true"), "t", &stop, None, |_| {}), Err(Fail::Stopped));
    }
}
