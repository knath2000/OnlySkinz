use crate::state::DownloadedSkin;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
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

/// Download one skin into `base` and return the path of its zip.
///
/// The zip appears under its final name only once it is complete, so an
/// interrupted download is never listed as a downloaded skin.
fn fetch_skin(base: &Path, item: &DownloadItem) -> Result<PathBuf, String> {
    let response = ureq::get(&item.url)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    let mut bytes = Vec::new();
    response
        .into_reader()
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Read failed: {e}"))?;
    if bytes.is_empty() {
        return Err("Downloaded file is empty".to_string());
    }

    let name = encode_path(&item.skin_name);
    let dir = base.join(encode_path(&item.champion_name)).join(&name);
    let zip = dir.join(format!("{name}.zip"));
    let partial = dir.join(format!("{name}.zip.part"));
    fs::create_dir_all(&dir)
        .and_then(|_| fs::write(&partial, &bytes))
        .and_then(|_| fs::rename(&partial, &zip))
        .map_err(|e| {
            let _ = fs::remove_file(&partial);
            format!("Write failed: {e}")
        })?;
    Ok(zip)
}

fn fetch_skins(base: &Path, items: &[DownloadItem], on_progress: impl Fn(DownloadProgress)) -> BatchDownload {
    let mut result = BatchDownload::default();
    for (i, item) in items.iter().enumerate() {
        match fetch_skin(base, item) {
            Ok(_) => result.downloaded += 1,
            Err(e) => {
                eprintln!("[onlyskinz] {}: {}", item.skin_name, e);
                result.failed.push(item.skin_name.clone());
            }
        }
        on_progress(DownloadProgress {
            current: i + 1,
            total: items.len(),
            skin_name: item.skin_name.clone(),
        });
    }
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
            fetch_skin(&base, &item).map(|zip| zip.to_string_lossy().into_owned())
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
            Ok(fetch_skins(&base, &items, |progress| {
                app.emit("download-progress", progress).ok();
            }))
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

    /// Serves one canned response per path, for as long as the test runs.
    fn serve() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|line| line.is_ok_and(|line| !line.is_empty())) {}
                let response = match request.split(' ').nth(1).unwrap() {
                    "/good" => "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nzip!",
                    // Promises more than it sends, like a dropped connection.
                    "/cut-off" => "HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nzip!",
                    _ => "HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                };
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        address
    }

    fn item(server: &str, path: &str, skin_name: &str) -> DownloadItem {
        DownloadItem {
            url: format!("{server}/{path}"),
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
        let result = fetch_skins(&base, &items, |p| progress.borrow_mut().push((p.current, p.total)));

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
        let zip = fetch_skin(&base, &item(&server, "good", "Skin")).unwrap();
        assert!(fetch_skin(&base, &item(&server, "cut-off", "Skin")).is_err());
        assert_eq!(fs::read(&zip).unwrap(), b"zip!");
        assert_eq!(fs::read_dir(zip.parent().unwrap()).unwrap().count(), 1);
    }
}
