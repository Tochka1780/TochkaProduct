use serde::Deserialize;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub const UPDATE_BASE_URL: &str = "https://tochka-product-site-production.up.railway.app";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const BUILD_ID: &str = env!("TOCHKA_BUILD_ID");

pub type WakeFn = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    #[serde(default)]
    pub build_id: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default = "default_download_url")]
    pub download_url: String,
    #[serde(default)]
    pub notes: String,
}

fn default_download_url() -> String {
    "/downloads/TochkaProduct-Skia-Setup.exe".to_string()
}

#[derive(Debug, Clone)]
pub enum UpdateStatus {
    Idle,
    Available(UpdateInfo),
    Downloading {
        info: UpdateInfo,
        done: u64,
        total: u64,
    },
    Error {
        info: UpdateInfo,
        message: String,
    },
}

enum Msg {
    Found(UpdateInfo),
    Progress { info: UpdateInfo, done: u64, total: u64 },
    ReadyToInstall { setup_path: PathBuf },
    Failed { info: UpdateInfo, message: String },
}

pub struct UpdaterState {
    pub status: UpdateStatus,
    pub dismissed: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    wake: WakeFn,
}

impl UpdaterState {
    pub fn init(wake: WakeFn) -> Self {
        let (tx, rx) = mpsc::channel();
        let state = Self {
            status: UpdateStatus::Idle,
            dismissed: false,
            tx,
            rx,
            wake,
        };
        state.spawn_checker();
        state
    }

    fn spawn_checker(&self) {
        let tx = self.tx.clone();
        let wake = self.wake.clone();
        thread::spawn(move || {
            // Delay initial check slightly so app startup feels instantaneous
            thread::sleep(Duration::from_secs(3));
            loop {
                if let Some(info) = fetch_update_info() {
                    if is_newer(&info) {
                        let _ = tx.send(Msg::Found(info));
                        wake();
                    }
                }
                thread::sleep(Duration::from_secs(30 * 60));
            }
        });
    }

    pub fn start_download(&mut self, info: UpdateInfo) {
        self.dismissed = false;
        self.status = UpdateStatus::Downloading {
            info: info.clone(),
            done: 0,
            total: info.size,
        };
        let tx = self.tx.clone();
        let wake = self.wake.clone();
        thread::spawn(move || {
            let url = if info.download_url.starts_with("http") {
                info.download_url.clone()
            } else {
                format!("{UPDATE_BASE_URL}{}", info.download_url)
            };
            let setup_path = std::env::temp_dir().join("TochkaProduct-Skia-Setup.exe");
            let part_path = std::env::temp_dir().join("TochkaProduct-Skia-Setup.exe.part");

            let resp = match ureq::get(&url)
                .timeout(Duration::from_secs(120))
                .call()
            {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(Msg::Failed {
                        info,
                        message: format!("Ошибка загрузки: {e}"),
                    });
                    wake();
                    return;
                }
            };

            let total = resp
                .header("content-length")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(info.size);

            let mut file = match File::create(&part_path) {
                Ok(f) => f,
                Err(e) => {
                    let _ = tx.send(Msg::Failed {
                        info,
                        message: format!("Не удалось создать файл: {e}"),
                    });
                    wake();
                    return;
                }
            };

            let mut reader = resp.into_reader();
            let mut buf = [0u8; 32 * 1024];
            let mut done: u64 = 0;
            let mut last_notify: u64 = 0;

            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        if let Err(e) = file.write_all(&buf[..n]) {
                            let _ = tx.send(Msg::Failed {
                                info,
                                message: format!("Ошибка записи: {e}"),
                            });
                            wake();
                            return;
                        }
                        done += n as u64;
                        if done - last_notify >= 128 * 1024 || (total > 0 && done >= total) {
                            last_notify = done;
                            let _ = tx.send(Msg::Progress {
                                info: info.clone(),
                                done,
                                total,
                            });
                            wake();
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Msg::Failed {
                            info,
                            message: format!("Сбой соединения: {e}"),
                        });
                        wake();
                        return;
                    }
                }
            }
            drop(file);

            if done < 1024 * 100 {
                let _ = fs::remove_file(&part_path);
                let _ = tx.send(Msg::Failed {
                    info,
                    message: "Загруженный файл повреждён".into(),
                });
                wake();
                return;
            }

            if let Err(e) = fs::rename(&part_path, &setup_path) {
                let _ = fs::copy(&part_path, &setup_path);
                let _ = fs::remove_file(&part_path);
                if !setup_path.exists() {
                    let _ = tx.send(Msg::Failed {
                        info,
                        message: format!("Не удалось сохранить установщик: {e}"),
                    });
                    wake();
                    return;
                }
            }

            let _ = tx.send(Msg::ReadyToInstall { setup_path });
            wake();
        });
    }

    pub fn poll(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Found(info) => {
                    if matches!(self.status, UpdateStatus::Idle) {
                        self.dismissed = false;
                        self.status = UpdateStatus::Available(info);
                    }
                }
                Msg::Progress { info, done, total } => {
                    self.status = UpdateStatus::Downloading { info, done, total };
                }
                Msg::ReadyToInstall { setup_path } => {
                    let dir = std::env::current_exe()
                        .ok()
                        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                        .unwrap_or_else(|| PathBuf::from("."));
                    let mut cmd = Command::new(&setup_path);
                    cmd.args(["--silent", "--relaunch", "--dir"])
                        .arg(&dir);
                    if cmd.spawn().is_ok() {
                        std::process::exit(0);
                    } else if let UpdateStatus::Downloading { info, .. } = &self.status {
                        self.status = UpdateStatus::Error {
                            info: info.clone(),
                            message: "Не удалось запустить установщик".into(),
                        };
                    }
                }
                Msg::Failed { info, message } => {
                    self.status = UpdateStatus::Error { info, message };
                }
            }
        }
    }
}

fn fetch_update_info() -> Option<UpdateInfo> {
    let url = format!("{UPDATE_BASE_URL}/api/version");
    let resp = ureq::get(&url)
        .timeout(Duration::from_secs(8))
        .call()
        .ok()?;
    resp.into_json::<UpdateInfo>().ok()
}

fn is_newer(remote: &UpdateInfo) -> bool {
    if !remote.version.is_empty() && remote.version != APP_VERSION {
        return true;
    }
    if BUILD_ID != "dev" && !remote.build_id.is_empty() && remote.build_id != "dev" {
        return remote.build_id != BUILD_ID;
    }
    false
}
