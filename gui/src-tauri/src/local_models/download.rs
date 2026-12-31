//! Downloads that survive a lost connection, a pause and a restart.
//!
//! The expected SHA-256 decides whether a file is genuine, not the server it
//! came from, so redirects to a content network are followed. Bytes go into a
//! `.partial` file beside the destination, which later attempts continue. A
//! finished file that doesn't match is deleted, never used.

use std::io::{Read as _, Seek as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const STALL: Duration = Duration::from_secs(60);
/// Failures in a row without new bytes before giving up.
const MOST_FAILURES: u32 = 6;
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 1_500 });
/// Free space left on the disk after a download.
pub const SPARE: u64 = 5_000_000_000;

/// How far a download is, and how to stop it. The bytes stay for next time.
#[derive(Clone, Debug, Default)]
pub struct Handle {
    received: Arc<AtomicU64>,
    stopped: Arc<AtomicBool>,
}

impl Handle {
    pub fn received(&self) -> u64 {
        self.received.load(Ordering::Relaxed)
    }
    /// Counts from nothing again, for the next file of the same download.
    pub fn next_file(&self) {
        self.received.store(0, Ordering::Relaxed);
    }
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
    }
    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
}

/// Said when [`Handle::stop`] ended a download.
pub const STOPPED: &str = "The download was stopped.";

pub struct File<'a> {
    pub url: &'a str,
    /// A read-only access token, for the host of `url` alone.
    pub token: &'a str,
    pub bytes: u64,
    pub sha256: &'a str,
    pub to: &'a Path,
}

enum Failure {
    /// Worth another try.
    Again(String),
    Final(String),
}

pub fn partial(to: &Path) -> PathBuf {
    let mut name = to.file_name().unwrap_or_default().to_os_string();
    name.push(".partial");
    to.with_file_name(name)
}

fn client(token_host: Option<String>) -> Result<reqwest::Client, String> {
    let secure = !cfg!(test);
    crate::http_client::builder()
        .https_only(secure)
        // reqwest drops the token by itself when a redirect changes the host.
        .redirect(reqwest::redirect::Policy::limited(10))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(STALL)
        .user_agent("pipeline-app")
        .build()
        .map_err(|_| {
            let host = token_host.unwrap_or_else(|| "the server".into());
            format!("Couldn’t set up the connection to {host}.")
        })
}

/// Refuses a download of `missing` more bytes that would fill the disk. One
/// that can't be measured isn't refused, because writing to it will tell.
pub fn check_room(folder: &Path, missing: u64) -> Result<(), String> {
    let Ok(free) = crate::disk_space::available_space(folder) else {
        return Ok(());
    };
    let needed = missing.saturating_add(SPARE);
    if free < needed {
        return Err(format!(
            "This needs {:.1} GB of free disk space, and {:.1} GB is free.",
            needed as f64 / 1e9,
            free as f64 / 1e9
        ));
    }
    Ok(())
}

/// Downloads one file and checks it. Returns at once if it is already there.
pub async fn fetch(file: &File<'_>, handle: &Handle) -> Result<(), String> {
    let folder = file.to.parent().ok_or("Nowhere to put the download.")?;
    std::fs::create_dir_all(folder)
        .map_err(|error| format!("Couldn’t create {}: {error}", folder.display()))?;
    let part = partial(file.to);
    let (mut hash, mut have) = resume(&part, file.bytes, handle).await?;
    handle.received.store(have, Ordering::Relaxed);
    check_room(folder, file.bytes.saturating_sub(have))?;
    let host = reqwest::Url::parse(file.url).ok();
    let host = host.and_then(|url| url.host_str().map(str::to_owned));
    let client = client(host.clone())?;
    let mut failures = 0;
    while have < file.bytes {
        let before = have;
        match attempt(&client, file, &part, &mut hash, &mut have, handle).await {
            Ok(()) => break,
            Err(Failure::Final(reason)) => return Err(reason),
            Err(Failure::Again(reason)) => {
                failures = if have > before + 1_000_000 {
                    1
                } else {
                    failures + 1
                };
                if failures >= MOST_FAILURES {
                    return Err(reason);
                }
                let wait = PAUSE * 2u32.pow(failures.min(5));
                let started = Instant::now();
                while started.elapsed() < wait {
                    if handle.is_stopped() {
                        return Err(STOPPED.into());
                    }
                    tokio::time::sleep(wait.min(Duration::from_millis(200))).await;
                }
            }
        }
    }
    let found = hash.hex();
    if have != file.bytes || !found.eq_ignore_ascii_case(file.sha256) {
        let _ = std::fs::remove_file(&part);
        return Err("The downloaded file didn’t match its published checksum, so Pipeline deleted it. Try again.".into());
    }
    std::fs::rename(&part, file.to)
        .map_err(|error| format!("Couldn’t finish the download: {error}"))
}

/// Hashes what an earlier attempt left, so the digest covers what is stored.
async fn resume(
    part: &Path,
    most: u64,
    handle: &Handle,
) -> Result<(crate::sha256::Hasher, u64), String> {
    let part = part.to_path_buf();
    let handle = handle.clone();
    crate::run_scope::blocking(move || {
        let mut hash = crate::sha256::Hasher::new();
        let Ok(mut file) = crate::safety::open_regular_file(&part) else {
            return Ok((hash, 0));
        };
        if file.metadata().map_or(0, |about| about.len()) > most {
            std::fs::remove_file(&part).map_err(|error| error.to_string())?;
            return Ok((hash, 0));
        }
        let mut have = 0;
        let mut chunk = vec![0; 1024 * 1024];
        loop {
            if handle.is_stopped() {
                return Err(STOPPED.into());
            }
            let count = file.read(&mut chunk).map_err(|error| error.to_string())?;
            if count == 0 {
                return Ok((hash, have));
            }
            hash.update(&chunk[..count]);
            have += count as u64;
        }
    })
    .await
}

async fn attempt(
    client: &reqwest::Client,
    file: &File<'_>,
    part: &Path,
    hash: &mut crate::sha256::Hasher,
    have: &mut u64,
    handle: &Handle,
) -> Result<(), Failure> {
    let lost = |_| Failure::Again("The connection was lost. Try again to continue.".into());
    let mut request = client.get(file.url);
    if !file.token.is_empty() {
        request = request.bearer_auth(file.token);
    }
    if *have > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={have}-"));
    }
    let mut response = request.send().await.map_err(lost)?;
    let status = response.status();
    match status.as_u16() {
        200 | 206 => (),
        401 | 403 => {
            return Err(Failure::Final(
                "This download needs permission. Accept the model’s terms on huggingface.co, then add a read token.".into(),
            ))
        }
        404 | 410 => return Err(Failure::Final("This file is no longer published.".into())),
        code => return Err(Failure::Again(format!("The server answered with HTTP {code}."))),
    }
    let mut out = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(part)
        .map_err(|error| Failure::Final(format!("Couldn’t save the download: {error}")))?;
    if status.as_u16() == 200 && *have > 0 {
        // This server starts over instead of continuing.
        *hash = crate::sha256::Hasher::new();
        *have = 0;
        out.set_len(0)
            .map_err(|error| Failure::Final(error.to_string()))?;
    }
    out.seek(std::io::SeekFrom::Start(*have))
        .map_err(|error| Failure::Final(error.to_string()))?;
    while let Some(chunk) = response.chunk().await.map_err(lost)? {
        if handle.is_stopped() {
            return Err(Failure::Final(STOPPED.into()));
        }
        if *have + chunk.len() as u64 > file.bytes {
            return Err(Failure::Final(
                "The file is larger than its publisher said.".into(),
            ));
        }
        out.write_all(&chunk)
            .map_err(|error| Failure::Final(format!("Couldn’t save the download: {error}")))?;
        hash.update(&chunk);
        *have += chunk.len() as u64;
        handle.received.store(*have, Ordering::Relaxed);
    }
    if *have < file.bytes {
        return Err(Failure::Again("The connection ended early.".into()));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Serves `body`, dropping the connection after `cut` bytes the first time.
    pub(crate) fn host(body: Vec<u8>, cut: Option<usize>) -> (String, Arc<Mutex<Vec<String>>>) {
        use std::io::{BufRead as _, BufReader};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model.gguf", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = asked.clone();
        std::thread::spawn(move || {
            let mut cut = cut;
            for stream in listener.incoming().map_while(Result::ok) {
                let mut reader = BufReader::new(stream);
                let mut from = 0;
                let mut head = String::new();
                while reader.read_line(&mut head).unwrap_or(0) > 2 {
                    let line = head.lines().last().unwrap_or_default().to_ascii_lowercase();
                    if let Some(range) = line.strip_prefix("range: bytes=") {
                        from = range.trim_end_matches('-').parse().unwrap();
                    }
                }
                seen.lock().unwrap().push(head);
                let rest = &body[from..];
                let status = if from > 0 { "206 Partial" } else { "200 OK" };
                let mut out = reader.into_inner();
                let _ = write!(
                    out,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    rest.len()
                );
                let end = cut.take().unwrap_or(rest.len()).min(rest.len());
                let _ = out.write_all(&rest[..end]);
            }
        });
        (url, asked)
    }

    #[tokio::test]
    async fn a_lost_connection_continues_where_it_stopped() {
        let body: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let (url, asked) = host(body.clone(), Some(70_000));
        let folder = tempfile::tempdir().unwrap();
        let to = folder.path().join("deep/model.gguf");
        let handle = Handle::default();
        let file = File {
            url: &url,
            token: "",
            bytes: body.len() as u64,
            sha256: &crate::sha256::hex(&body),
            to: &to,
        };
        fetch(&file, &handle).await.unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), body);
        assert_eq!(handle.received(), body.len() as u64);
        assert!(!partial(&to).exists());
        assert_eq!(asked.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_file_that_is_not_the_published_one_is_deleted() {
        let (url, _) = host(b"something else".to_vec(), None);
        let folder = tempfile::tempdir().unwrap();
        let to = folder.path().join("model.gguf");
        let file = File {
            url: &url,
            token: "",
            bytes: 14,
            sha256: &crate::sha256::hex(b"the real model"),
            to: &to,
        };
        let wrong = fetch(&file, &Handle::default()).await.unwrap_err();
        assert!(wrong.contains("checksum"), "{wrong}");
        assert!(!to.exists() && !partial(&to).exists());
    }

    #[tokio::test]
    async fn a_stopped_download_keeps_what_it_has() {
        let body = vec![7; 50_000];
        let (url, asked) = host(body.clone(), None);
        let folder = tempfile::tempdir().unwrap();
        let to = folder.path().join("model.gguf");
        std::fs::write(partial(&to), &body[..20_000]).unwrap();
        let file = File {
            url: &url,
            token: "secret",
            bytes: body.len() as u64,
            sha256: &crate::sha256::hex(&body),
            to: &to,
        };
        let stopped = Handle::default();
        stopped.stop();
        assert_eq!(fetch(&file, &stopped).await.unwrap_err(), STOPPED);
        assert_eq!(std::fs::metadata(partial(&to)).unwrap().len(), 20_000);
        fetch(&file, &Handle::default()).await.unwrap();
        let asked = asked.lock().unwrap();
        let last = asked.last().unwrap().to_ascii_lowercase();
        assert!(last.contains("range: bytes=20000-") && last.contains("bearer secret"));
    }
}
