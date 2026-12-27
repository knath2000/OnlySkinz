use crate::state::DownloadedSkin;
use crate::workspace::Workspace;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadItem {
    pub url: String,
    pub champion_name: String,
    pub skin_name: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadProgress {
    /// Skins handled so far, whether or not they downloaded.
    current: usize,
    total: usize,
    skin_name: String,
}

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchDownload {
    downloaded: usize,
    /// Names of the skins that did not download.
    failed: Vec<String>,
}

/// Skin names like "K/DA Kai'Sa" contain '/', which is a path separator.
/// Encode it for on-disk folder/file names and decode when reading back,
/// so the logical skin name stays intact everywhere else.
fn encode_path(s: &str) -> String {
    s.replace('/', "%2F")
}

fn decode_path(s: &str) -> String {
    s.replace("%2F", "/")
}

fn skins_dir(app: &AppHandle) -> PathBuf {
    let dir = app
        .path()
        .app_data_dir()
        .expect("failed to get app data dir")
        .join("skins");
    fs::create_dir_all(&dir).ok();
    dir
}

/// Flatten a spawn_blocking result into our String error type.
fn flatten<T>(res: Result<Result<T, String>, impl std::fmt::Display>) -> Result<T, String> {
    match res {
        Ok(inner) => inner,
        Err(e) => Err(e.to_string()),
    }
}

/// Waits between tries at the first source. GitHub regularly answers 503 for
/// files it has, and the next try usually works.
const RETRY_WAITS: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(1)];

/// After this many skins in a row fail, the rest get one try per source, so a
/// long batch does not crawl while offline.
const FAILURES_BEFORE_SINGLE_TRIES: usize = 5;

/// The same file on jsDelivr, which mirrors public GitHub repositories. It can
/// lag behind the repository, so it is only used when GitHub fails.
fn mirror_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://raw.githubusercontent.com/")?;
    let mut parts = rest.splitn(4, '/');
    let (owner, repo, reference, path) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    Some(format!("https://cdn.jsdelivr.net/gh/{owner}/{repo}@{reference}/{path}"))
}

struct FetchError {
    message: String,
    /// Whether the same request may work if it is sent again.
    temporary: bool,
}

struct Fetched {
    bytes: Vec<u8>,
    retried: bool,
    from_mirror: bool,
}

struct Downloader {
    agent: ureq::Agent,
    waits: Vec<Duration>,
    mirror: fn(&str) -> Option<String>,
}

impl Downloader {
    fn new() -> Self {
        Self {
            agent: ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(10))
                .timeout_read(Duration::from_secs(30))
                .build(),
            waits: RETRY_WAITS.to_vec(),
            mirror: mirror_url,
        }
    }

    fn fetch_once(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let temporary = |message| FetchError { message, temporary: true };
        let response = self.agent.get(url).call().map_err(|e| match e {
            ureq::Error::Status(code, _) => FetchError {
                message: format!("HTTP {code}"),
                temporary: code == 429 || code >= 500,
            },
            e => temporary(e.to_string()),
        })?;
        let mut bytes = Vec::new();
        response
            .into_reader()
            .read_to_end(&mut bytes)
            .map_err(|e| temporary(format!("read failed: {e}")))?;
        if bytes.is_empty() {
            return Err(temporary("the file is empty".into()));
        }
        Ok(bytes)
    }

    /// Fetch `url`, retrying temporary errors unless `single_try`, then fall
    /// back to the mirror.
    fn fetch(&self, url: &str, single_try: bool) -> Result<Fetched, String> {
        let mut waits = if single_try { [].iter() } else { self.waits.iter() };
        let mut retried = false;
        let error = loop {
            match self.fetch_once(url) {
                Ok(bytes) => return Ok(Fetched { bytes, retried, from_mirror: false }),
                Err(e) if !e.temporary => break e,
                Err(e) => match waits.next() {
                    Some(wait) => std::thread::sleep(*wait),
                    None => break e,
                },
            }
            retried = true;
        };
        let Some(mirror) = (self.mirror)(url) else {
            return Err(format!("Download failed: {}", error.message));
        };
        self.fetch_once(&mirror)
            .map(|bytes| Fetched { bytes, retried, from_mirror: true })
            .map_err(|e| format!("Download failed: {}; mirror: {}", error.message, e.message))
    }
}

/// Write a downloaded skin into `base` and return the path of its zip.
///
/// The zip appears under its final name only once it is complete, so an
/// interrupted download is never listed as a downloaded skin.
fn save_skin(base: &Path, item: &DownloadItem, bytes: &[u8]) -> Result<PathBuf, String> {
    let name = encode_path(&item.skin_name);
    let dir = base.join(encode_path(&item.champion_name)).join(&name);
    let zip = dir.join(format!("{name}.zip"));
    let partial = dir.join(format!("{name}.zip.part"));
    fs::create_dir_all(&dir)
        .and_then(|_| fs::write(&partial, bytes))
        .and_then(|_| fs::rename(&partial, &zip))
        .map_err(|e| {
            let _ = fs::remove_file(&partial);
            format!("Write failed: {e}")
        })?;
    Ok(zip)
}

fn describe_failure(item: &DownloadItem, error: &str) -> String {
    format!("failed: {} / {}: {} ({})", item.champion_name, item.skin_name, error, item.url)
}

fn fetch_skins(
    downloader: &Downloader,
    base: &Path,
    items: &[DownloadItem],
    on_progress: impl Fn(DownloadProgress),
    log: impl Fn(String),
) -> BatchDownload {
    let mut result = BatchDownload::default();
    let (mut retried, mut from_mirror, mut failures_in_a_row) = (0, 0, 0);
    for (i, item) in items.iter().enumerate() {
        let single_try = failures_in_a_row >= FAILURES_BEFORE_SINGLE_TRIES;
        let saved = downloader.fetch(&item.url, single_try).and_then(|fetched| {
            save_skin(base, item, &fetched.bytes)?;
            Ok(fetched)
        });
        match saved {
            Ok(fetched) => {
                result.downloaded += 1;
                failures_in_a_row = 0;
                if fetched.from_mirror {
                    from_mirror += 1;
                } else if fetched.retried {
                    retried += 1;
                }
            }
            Err(e) => {
                log(describe_failure(item, &e));
                result.failed.push(item.skin_name.clone());
                failures_in_a_row += 1;
            }
        }
        on_progress(DownloadProgress {
            current: i + 1,
            total: items.len(),
            skin_name: item.skin_name.clone(),
        });
    }
    log(format!(
        "batch: {} of {} downloaded ({retried} after a retry, {from_mirror} from the mirror), {} failed",
        result.downloaded,
        items.len(),
        result.failed.len()
    ));
    result
}

/// Download a single skin zip. Runs blocking I/O on a background thread.
#[tauri::command]
pub async fn download_skin(
    app: AppHandle,
    url: String,
    champion_name: String,
    skin_name: String,
) -> Result<String, String> {
    let base = skins_dir(&app);
    let item = DownloadItem { url, champion_name, skin_name };
    flatten(
        tauri::async_runtime::spawn_blocking(move || {
            Downloader::new()
                .fetch(&item.url, false)
                .and_then(|fetched| save_skin(&base, &item, &fetched.bytes))
                .map(|zip| zip.to_string_lossy().into_owned())
                .inspect_err(|e| Workspace::open(&app).log_download(describe_failure(&item, e)))
        })
        .await,
    )
}

/// Download multiple skins in one call. Runs entirely on a background thread,
/// emitting progress events so the UI stays responsive.
#[tauri::command]
pub async fn download_multiple_skins(
    app: AppHandle,
    items: Vec<DownloadItem>,
) -> Result<BatchDownload, String> {
    let base = skins_dir(&app);
    flatten(
        tauri::async_runtime::spawn_blocking(move || {
            let workspace = Workspace::open(&app);
            Ok(fetch_skins(
                &Downloader::new(),
                &base,
                &items,
                |progress| {
                    app.emit("download-progress", progress).ok();
                },
                |line| workspace.log_download(line),
            ))
        })
        .await,
    )
}

#[tauri::command]
pub async fn list_downloaded_skins(app: AppHandle) -> Result<Vec<DownloadedSkin>, String> {
    let base = skins_dir(&app);
    flatten(
        tauri::async_runtime::spawn_blocking(move || {
            let mut skins = Vec::new();

            let entries = match fs::read_dir(&base) {
                Ok(e) => e,
                Err(_) => return Ok(skins),
            };

            for champion_entry in entries.flatten() {
                if !champion_entry
                    .file_type()
                    .map(|t| t.is_dir())
                    .unwrap_or(false)
                {
                    continue;
                }
                let champion_dir_name = champion_entry.file_name().to_string_lossy().to_string();
                let champion_name = decode_path(&champion_dir_name);

                if let Ok(skin_entries) = fs::read_dir(champion_entry.path()) {
                    for skin_entry in skin_entries.flatten() {
                        if !skin_entry
                            .file_type()
                            .map(|t| t.is_dir())
                            .unwrap_or(false)
                        {
                            continue;
                        }
                        let skin_dir_name = skin_entry.file_name().to_string_lossy().to_string();
                        let zip_path = skin_entry.path().join(format!("{}.zip", &skin_dir_name));

                        // Return the size here so the frontend can total it without
                        // a second recursive walk of the skins tree.
                        if let Ok(meta) = fs::metadata(&zip_path) {
                            if meta.is_file() {
                                skins.push(DownloadedSkin {
                                    champion_name: champion_name.clone(),
                                    skin_name: decode_path(&skin_dir_name),
                                    zip_path: zip_path.to_string_lossy().into_owned(),
                                    size: meta.len(),
                                });
                            }
                        }
                    }
                }
            }

            Ok(skins)
        })
        .await,
    )
}

#[tauri::command]
pub async fn delete_downloaded_skin(
    app: AppHandle,
    champion_name: String,
    skin_name: String,
) -> Result<(), String> {
    let base = skins_dir(&app);
    flatten(
        tauri::async_runtime::spawn_blocking(move || {
            let skin_dir = base
                .join(encode_path(&champion_name))
                .join(encode_path(&skin_name));
            if skin_dir.exists() {
                fs::remove_dir_all(&skin_dir).map_err(|e| e.to_string())?;
            }

            let champion_dir = base.join(encode_path(&champion_name));
            if champion_dir.exists() {
                if champion_dir
                    .read_dir()
                    .map(|mut d| d.next().is_none())
                    .unwrap_or(false)
                {
                    fs::remove_dir(&champion_dir).ok();
                }
            }

            Ok(())
        })
        .await,
    )
}

#[tauri::command]
pub async fn get_skins_dir_size(app: AppHandle) -> Result<u64, String> {
    let base = skins_dir(&app);
    flatten(
        tauri::async_runtime::spawn_blocking(move || Ok(dir_size(&base))).await,
    )
}

#[tauri::command]
pub async fn clear_all_skins(app: AppHandle) -> Result<(), String> {
    let base = skins_dir(&app);
    flatten(
        tauri::async_runtime::spawn_blocking(move || {
            if base.exists() {
                fs::remove_dir_all(&base).map_err(|e| e.to_string())?;
                fs::create_dir_all(&base).ok();
            }
            Ok(())
        })
        .await,
    )
}

use super::dir_size;

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    struct Server {
        address: String,
        requests: Arc<Mutex<Vec<String>>>,
    }

    impl Server {
        fn requests_for(&self, path: &str) -> usize {
            self.requests.lock().unwrap().iter().filter(|p| *p == path).count()
        }
    }

    /// Serves one canned response per path, for as long as the test runs.
    fn serve() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let seen = requests.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|line| line.is_ok_and(|line| !line.is_empty())) {}
                let path = request.split(' ').nth(1).unwrap().to_string();
                let tries = {
                    let mut seen = seen.lock().unwrap();
                    seen.push(path.clone());
                    seen.iter().filter(|p| **p == path).count()
                };
                let good = "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nzip!";
                let response = match path.as_str() {
                    "/good" | "/mirror/mirrored" => good,
                    "/busy-twice" if tries > 2 => good,
                    // Promises more than it sends, like a dropped connection.
                    "/cut-off" => "HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nzip!",
                    "/gone" => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    _ => "HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                };
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        Server { address, requests }
    }

    /// Retries without waiting, and has no mirror.
    fn downloader() -> Downloader {
        Downloader { waits: vec![Duration::ZERO; 2], mirror: |_| None, ..Downloader::new() }
    }

    fn with_mirror() -> Downloader {
        Downloader { mirror: |url| Some(url.replace("/origin/", "/mirror/")), ..downloader() }
    }

    fn run(downloader: &Downloader, base: &Path, items: &[DownloadItem]) -> (BatchDownload, Vec<String>) {
        let log = RefCell::new(Vec::new());
        let result = fetch_skins(downloader, base, items, |_| {}, |line| log.borrow_mut().push(line));
        (result, log.into_inner())
    }

    fn item(server: &Server, path: &str, skin_name: &str) -> DownloadItem {
        DownloadItem {
            url: format!("{}/{path}", server.address),
            champion_name: "Kai'Sa".into(),
            skin_name: skin_name.into(),
        }
    }

    fn temp_base(name: &str) -> PathBuf {
        let base = std::env::temp_dir().join(format!("onlyskinz-skins-{name}"));
        let _ = fs::remove_dir_all(&base);
        base
    }

    #[test]
    fn batch_reports_which_skins_failed_and_keeps_going() {
        let server = serve();
        let base = temp_base("batch");
        let items = [
            item(&server, "missing", "Broken"),
            item(&server, "cut-off", "Cut Off"),
            item(&server, "good", "K/DA"),
        ];
        let progress = RefCell::new(Vec::new());
        let result = fetch_skins(
            &downloader(),
            &base,
            &items,
            |p| progress.borrow_mut().push((p.current, p.total)),
            |_| {},
        );

        assert_eq!(
            result,
            BatchDownload { downloaded: 1, failed: vec!["Broken".into(), "Cut Off".into()] }
        );
        assert_eq!(*progress.borrow(), [(1, 3), (2, 3), (3, 3)]);
        assert_eq!(fs::read(base.join("Kai'Sa/K%2FDA/K%2FDA.zip")).unwrap(), b"zip!");
    }

    #[test]
    fn a_failed_download_leaves_the_existing_zip_alone() {
        let server = serve();
        let base = temp_base("existing");
        let zip = base.join("Kai'Sa/Skin/Skin.zip");
        assert_eq!(run(&downloader(), &base, &[item(&server, "good", "Skin")]).0.downloaded, 1);
        assert_eq!(run(&downloader(), &base, &[item(&server, "cut-off", "Skin")]).0.downloaded, 0);
        assert_eq!(fs::read(&zip).unwrap(), b"zip!");
        assert_eq!(fs::read_dir(zip.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn a_busy_server_is_tried_again() {
        let server = serve();
        let base = temp_base("busy");
        let (result, log) = run(&downloader(), &base, &[item(&server, "busy-twice", "Skin")]);
        assert_eq!(result, BatchDownload { downloaded: 1, failed: vec![] });
        assert_eq!(server.requests_for("/busy-twice"), 3);
        assert_eq!(log, ["batch: 1 of 1 downloaded (1 after a retry, 0 from the mirror), 0 failed"]);
    }

    #[test]
    fn the_mirror_is_used_when_the_first_source_stays_busy() {
        let server = serve();
        let base = temp_base("mirror");
        let (result, log) = run(&with_mirror(), &base, &[item(&server, "origin/mirrored", "Skin")]);
        assert_eq!(result, BatchDownload { downloaded: 1, failed: vec![] });
        assert_eq!(server.requests_for("/origin/mirrored"), 3);
        assert_eq!(server.requests_for("/mirror/mirrored"), 1);
        assert_eq!(log, ["batch: 1 of 1 downloaded (0 after a retry, 1 from the mirror), 0 failed"]);
    }

    #[test]
    fn a_missing_file_is_not_tried_again() {
        let server = serve();
        let base = temp_base("gone");
        let (result, _) = run(&downloader(), &base, &[item(&server, "gone", "Skin")]);
        assert_eq!(result.failed, ["Skin"]);
        assert_eq!(server.requests_for("/gone"), 1);
    }

    #[test]
    fn a_skin_both_sources_refuse_is_logged_and_the_batch_continues() {
        let server = serve();
        let base = temp_base("both");
        let items = [item(&server, "origin/busy", "Broken"), item(&server, "good", "Fine")];
        let (result, log) = run(&with_mirror(), &base, &items);
        assert_eq!(result, BatchDownload { downloaded: 1, failed: vec!["Broken".into()] });
        assert_eq!(
            log,
            [
                format!(
                    "failed: Kai'Sa / Broken: Download failed: HTTP 503; mirror: HTTP 503 ({})",
                    items[0].url
                ),
                "batch: 1 of 2 downloaded (0 after a retry, 0 from the mirror), 1 failed".to_string(),
            ]
        );
    }

    #[test]
    fn retries_stop_after_a_run_of_failures_and_resume_after_a_success() {
        let server = serve();
        let base = temp_base("run");
        let mut items: Vec<_> = (0..7).map(|i| item(&server, &format!("busy{i}"), "Skin")).collect();
        items.push(item(&server, "good", "Fine"));
        items.push(item(&server, "busy8", "Skin"));
        run(&downloader(), &base, &items);
        let tries: Vec<_> = [0, 4, 5, 6, 8]
            .iter()
            .map(|i| server.requests_for(&format!("/busy{i}")))
            .collect();
        assert_eq!(tries, [3, 3, 1, 1, 3]);
    }

    #[test]
    fn mirror_url_covers_only_github_files() {
        assert_eq!(
            mirror_url("https://raw.githubusercontent.com/Alban1911/LeagueSkins/main/skins/1/a%20b.zip").unwrap(),
            "https://cdn.jsdelivr.net/gh/Alban1911/LeagueSkins@main/skins/1/a%20b.zip"
        );
        assert_eq!(mirror_url("https://raw.githubusercontent.com/Alban1911/LeagueSkins"), None);
        assert_eq!(mirror_url("https://example.com/a/b/c/d.zip"), None);
    }

    /// Needs the network: `cargo test --lib -- --ignored --nocapture diana`.
    #[test]
    #[ignore]
    fn downloads_real_diana_skins() {
        let base = temp_base("diana");
        let items: Vec<_> = [
            "131001", "131002", "131002/131004", "131002/131005", "131002/131006", "131002/131007",
            "131002/131008", "131002/131009", "131002/131010", "131003", "131011", "131012",
            "131012/131013", "131012/131014", "131012/131015", "131012/131016", "131012/131017",
            "131018", "131018/131019", "131018/131020", "131018/131021", "131018/131022",
            "131018/131023", "131018/131024", "131025", "131026", "131027", "131037", "131047",
            "131054", "131064", "131065", "131076", "131076/131078", "131077",
        ]
        .iter()
        .map(|path| {
            let id = path.rsplit('/').next().unwrap();
            DownloadItem {
                url: format!(
                    "https://raw.githubusercontent.com/Alban1911/LeagueSkins/main/skins/131/{path}/{id}.fantome"
                ),
                champion_name: "Diana".into(),
                skin_name: id.into(),
            }
        })
        .collect();
        let (result, log) = run(&Downloader::new(), &base, &items);
        println!("{}", log.join("\n"));
        assert_eq!(result, BatchDownload { downloaded: 35, failed: vec![] });
        for item in &items {
            let zip = base.join(format!("Diana/{0}/{0}.zip", item.skin_name));
            assert!(fs::read(zip).unwrap().starts_with(b"PK"));
        }
    }
}
