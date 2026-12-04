//! Keeping your data safe and in step, all on this computer:
//! - automatic backups on a schedule, into a folder you choose (the newest N kept);
//! - folder sync: each device writes its games to `<folder>/ChessForge-sync/<device>.json`
//!   and reads the other devices' files. Pick a folder your other computer can
//!   see (a USB stick, a shared network folder, a folder another program syncs).
//!   ChessForge itself sends nothing over the network.
use crate::app::{lock, AppState, Inner};
use crate::data::SyncGame;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::State;

type Res<T> = Result<T, String>;

pub const BACKUP_KEY: &str = "autoBackup";
const BACKUP_LAST: &str = "autoBackupLast";
const BACKUP_PREFIX: &str = "chessforge-auto-";
pub const SYNC_KEY: &str = "sync";
const SYNC_LAST: &str = "syncLast";
const DEVICE_KEY: &str = "deviceId";
const SYNC_DIR: &str = "ChessForge-sync";
const MAX_SYNC_FILE: u64 = 64 * 1024 * 1024;

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn folder_ok(folder: &str) -> Res<PathBuf> {
    let p = PathBuf::from(folder);
    if folder.trim().is_empty() || !p.is_absolute() || !p.is_dir() {
        return Err("choose an existing folder".into());
    }
    Ok(p)
}

// ---------------- automatic backups ----------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackupConfig {
    pub enabled: bool,
    /// 1 = daily, 7 = weekly.
    pub every_days: u32,
    pub folder: String,
    /// Newest automatic backups kept in the folder (older ones are deleted).
    pub keep: u32,
}

impl Default for BackupConfig {
    fn default() -> Self {
        BackupConfig { enabled: false, every_days: 7, folder: String::new(), keep: 5 }
    }
}

pub fn backup_due(c: &BackupConfig, now: i64, last: Option<i64>) -> bool {
    c.enabled && !c.folder.is_empty() && last.is_none_or(|l| now - l >= c.every_days.max(1) as i64 * 86_400)
}

/// Delete our own automatic backups beyond the newest `keep` (names sort by date).
pub fn prune(folder: &Path, keep: usize) -> Res<usize> {
    let mut ours: Vec<PathBuf> = std::fs::read_dir(folder)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(BACKUP_PREFIX) && n.ends_with(".zip")))
        .collect();
    ours.sort();
    let extra = ours.len().saturating_sub(keep.max(1));
    for p in &ours[..extra] {
        std::fs::remove_file(p).map_err(|e| e.to_string())?;
    }
    Ok(extra)
}

fn stamp(now: i64) -> String {
    let s = now.rem_euclid(86_400);
    format!("{}-{:02}{:02}", crate::nightly::ymd(now.div_euclid(86_400)), s / 3600, (s % 3600) / 60)
}

fn backup_config(inner: &Inner) -> BackupConfig {
    lock(&inner.db).get(BACKUP_KEY).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupState {
    config: BackupConfig,
    last: Option<i64>,
}

fn backup_state(inner: &Inner) -> BackupState {
    BackupState { config: backup_config(inner), last: lock(&inner.db).get(BACKUP_LAST).and_then(|v| v.parse().ok()) }
}

pub(crate) fn backup_now_in(inner: &Inner, version: &str) -> Res<String> {
    let c = backup_config(inner);
    let folder = folder_ok(&c.folder)?;
    let now = now_secs();
    let out = folder.join(format!("{}{}.zip", BACKUP_PREFIX, stamp(now)));
    {
        let db = lock(&inner.db);
        crate::backup::create(&db, &inner.paths.user_mods, &out, version)?;
        db.set(BACKUP_LAST, &now.to_string())?;
    }
    prune(&folder, c.keep as usize)?;
    Ok(out.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn auto_backup_get(state: State<'_, AppState>) -> BackupState {
    backup_state(&state.0)
}

#[tauri::command]
pub fn auto_backup_set(state: State<'_, AppState>, config: BackupConfig) -> Res<BackupState> {
    if config.enabled {
        folder_ok(&config.folder)?;
    }
    if !matches!(config.every_days, 1 | 7) || !(1..=50).contains(&config.keep) {
        return Err("choose daily or weekly, and keep 1 to 50 backups".into());
    }
    lock(&state.0.db).set(BACKUP_KEY, &serde_json::to_string(&config).map_err(|e| e.to_string())?)?;
    Ok(backup_state(&state.0))
}

#[tauri::command]
pub fn auto_backup_now(app: tauri::AppHandle, state: State<'_, AppState>) -> Res<String> {
    backup_now_in(&state.0, &app.package_info().version.to_string())
}

// ---------------- folder sync ----------------

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncConfig {
    pub folder: String,
    /// Sync when the app starts, every 15 minutes and after each finished game.
    pub auto: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncFile {
    app: String,
    format: u32,
    device: String,
    games: Vec<SyncGame>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub at: i64,
    /// Games written to this device's file.
    pub exported: usize,
    /// Games added here from other devices.
    pub imported: usize,
    /// Other devices found in the folder.
    pub devices: usize,
    /// Files that could not be read (damaged or not ChessForge's).
    pub skipped: usize,
}

fn device_id(inner: &Inner) -> Res<String> {
    let db = lock(&inner.db);
    if let Some(id) = db.get(DEVICE_KEY) {
        return Ok(id);
    }
    let id = format!("{:016x}", crate::engines::styles::Rng::from_time().next_u64());
    db.set(DEVICE_KEY, &id)?;
    Ok(id)
}

/// One sync round: write our games, then add the other devices' new games.
pub(crate) fn sync_in(inner: &Inner, folder: &Path) -> Res<SyncReport> {
    let dir = folder.join(SYNC_DIR);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let me = device_id(inner)?;
    let games = lock(&inner.db).games_export();
    let file = SyncFile { app: "ChessForge".into(), format: 1, device: me.clone(), games };
    let tmp = dir.join(format!("{}.json.tmp", me));
    std::fs::write(&tmp, serde_json::to_vec(&file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(format!("{}.json", me))).map_err(|e| e.to_string())?;
    let mut report = SyncReport { at: now_secs(), exported: file.games.len(), ..Default::default() };
    for e in std::fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let p = e.map_err(|e| e.to_string())?.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        if !name.ends_with(".json") || name == format!("{}.json", me) {
            continue;
        }
        let read = std::fs::metadata(&p)
            .ok()
            .filter(|m| m.len() <= MAX_SYNC_FILE)
            .and_then(|_| std::fs::read(&p).ok())
            .and_then(|b| serde_json::from_slice::<SyncFile>(&b).ok())
            .filter(|f| f.app == "ChessForge" && f.format == 1 && f.device != me);
        match read {
            Some(f) => {
                report.devices += 1;
                report.imported += lock(&inner.db).games_import(&f.games)?;
            }
            None => report.skipped += 1,
        }
    }
    lock(&inner.db).set(SYNC_LAST, &serde_json::to_string(&report).map_err(|e| e.to_string())?)?;
    Ok(report)
}

fn sync_config(inner: &Inner) -> SyncConfig {
    lock(&inner.db).get(SYNC_KEY).and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncState {
    config: SyncConfig,
    device: String,
    last: Option<SyncReport>,
}

fn sync_state(inner: &Inner) -> Res<SyncState> {
    let last = lock(&inner.db).get(SYNC_LAST).and_then(|j| serde_json::from_str(&j).ok());
    Ok(SyncState { config: sync_config(inner), device: device_id(inner)?, last })
}

#[tauri::command]
pub fn sync_get(state: State<'_, AppState>) -> Res<SyncState> {
    sync_state(&state.0)
}

#[tauri::command]
pub fn sync_set(state: State<'_, AppState>, config: SyncConfig) -> Res<SyncState> {
    if !config.folder.is_empty() {
        folder_ok(&config.folder)?;
    }
    lock(&state.0.db).set(SYNC_KEY, &serde_json::to_string(&config).map_err(|e| e.to_string())?)?;
    sync_state(&state.0)
}

#[tauri::command]
pub async fn sync_now(state: State<'_, AppState>) -> Res<SyncReport> {
    let inner = state.0.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let c = sync_config(&inner);
        sync_in(&inner, &folder_ok(&c.folder)?)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn wake() -> &'static (std::sync::Mutex<bool>, std::sync::Condvar) {
    static W: std::sync::OnceLock<(std::sync::Mutex<bool>, std::sync::Condvar)> = std::sync::OnceLock::new();
    W.get_or_init(|| (std::sync::Mutex::new(false), std::sync::Condvar::new()))
}

/// After a finished game: wake the background thread (it syncs if automatic sync is on).
pub(crate) fn after_game() {
    let (m, cv) = wake();
    *m.lock().unwrap_or_else(|e| e.into_inner()) = true;
    cv.notify_one();
}

/// Background thread: automatic backups when due, automatic sync every 15
/// minutes and right after each finished game.
pub fn start(app: tauri::AppHandle, inner: Arc<Inner>) {
    let version = app.package_info().version.to_string();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(30));
        loop {
            let b = backup_config(&inner);
            let last = lock(&inner.db).get(BACKUP_LAST).and_then(|v| v.parse().ok());
            if backup_due(&b, now_secs(), last) {
                if let Err(e) = backup_now_in(&inner, &version) {
                    eprintln!("automatic backup: {}", e);
                }
            }
            let c = sync_config(&inner);
            if c.auto {
                if let Ok(f) = folder_ok(&c.folder) {
                    if let Err(e) = sync_in(&inner, &f) {
                        eprintln!("sync: {}", e);
                    }
                }
            }
            let (m, cv) = wake();
            let flag = m.lock().unwrap_or_else(|e| e.into_inner());
            let (mut flag, _) = cv.wait_timeout_while(flag, std::time::Duration::from_secs(15 * 60), |woken| !*woken).unwrap_or_else(|e| e.into_inner());
            *flag = false;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backups_are_due_on_schedule_and_old_ones_pruned() {
        let mut c = BackupConfig { enabled: true, every_days: 1, folder: "x".into(), keep: 2 };
        assert!(backup_due(&c, 100_000, None));
        assert!(!backup_due(&c, 100_000, Some(100_000 - 3_600)));
        assert!(backup_due(&c, 100_000, Some(100_000 - 86_400)));
        c.every_days = 7;
        assert!(!backup_due(&c, 100_000, Some(100_000 - 86_400)));
        c.enabled = false;
        assert!(!backup_due(&c, 100_000, None));
        assert_eq!(stamp(1_796_265_000), "2026-12-03-0230");

        let dir = std::env::temp_dir().join(format!("cf-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["chessforge-auto-2026-01-01-0000.zip", "chessforge-auto-2026-02-01-0000.zip", "chessforge-auto-2026-03-01-0000.zip", "my-own.zip"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        assert_eq!(prune(&dir, 2).unwrap(), 1);
        assert!(!dir.join("chessforge-auto-2026-01-01-0000.zip").exists(), "the oldest automatic one goes");
        assert!(dir.join("my-own.zip").exists(), "files that are not ours stay");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_devices_sync_their_games_through_a_folder() {
        let base = std::env::temp_dir().join(format!("cf-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let shared = base.join("shared");
        std::fs::create_dir_all(&shared).unwrap();
        let a = crate::app::test_inner(&base.join("a"));
        let b = crate::app::test_inner(&base.join("b"));
        let game = |ts: i64, pgn: &str| SyncGame { ts, board_id: Some("standard".into()), result: Some("1-0".into()), seats: Some("Human vs Internal".into()), plies: Some(1), pgn: Some(pgn.into()), settings: None, eco: None, opening: None, clocks: None };
        lock(&a.db).games_import(&[game(1, "1. e4 1-0")]).unwrap();
        lock(&b.db).games_import(&[game(2, "1. d4 1-0")]).unwrap();
        let ra = sync_in(&a, &shared).unwrap();
        assert_eq!((ra.exported, ra.imported, ra.devices), (1, 0, 0));
        let rb = sync_in(&b, &shared).unwrap();
        assert_eq!((rb.imported, rb.devices), (1, 1), "B gets A's game");
        let ra = sync_in(&a, &shared).unwrap();
        assert_eq!(ra.imported, 1, "A gets B's game");
        // Nothing is added twice.
        assert_eq!(sync_in(&b, &shared).unwrap().imported, 0);
        assert_eq!(lock(&a.db).games_export().len(), 2);
        assert_eq!(lock(&b.db).games_export().len(), 2);
        // A damaged file is skipped, not fatal.
        std::fs::write(shared.join(SYNC_DIR).join("junk.json"), b"{not json").unwrap();
        assert_eq!(sync_in(&a, &shared).unwrap().skipped, 1);
        let _ = std::fs::remove_dir_all(&base);
    }
}
