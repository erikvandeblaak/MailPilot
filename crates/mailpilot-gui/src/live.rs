//! Live updates (GUI_DESIGN § 4): when the database changes (for example a new proposal from
//! Claude through MCP), the main window gets an event without content and refreshes the
//! queue and the activity panel. Detection compares the size and modification time of the
//! database and its WAL file every 1.5 s (with a refresh at least every ~10 s as a safety net):
//! no database connection, no writes, so a refresh can never trigger itself.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter};

type Stamp = Vec<Option<(SystemTime, u64)>>;

fn stamp(db: &Path, config: &Path) -> Stamp {
    let wal = PathBuf::from(format!("{}-wal", db.display()));
    [db.to_path_buf(), wal, config.to_path_buf()]
        .iter()
        .map(|p| {
            std::fs::metadata(p)
                .ok()
                .and_then(|m| Some((m.modified().ok()?, m.len())))
        })
        .collect()
}

/// Also watches the configuration file, so an account added in the account window (or in a
/// terminal) appears in the main window.
pub fn watch(app: AppHandle, db: PathBuf, config: PathBuf) {
    std::thread::spawn(move || {
        let mut last = stamp(&db, &config);
        let mut quiet = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(1500));
            let now = stamp(&db, &config);
            // NTFS may report modification times late and a reused WAL keeps its size, so a
            // change can slip past the stamp: refresh at least every ~10 s regardless
            // (security review phase 2a, finding 10). Refreshing only reads.
            quiet += 1;
            if now != last || quiet >= 7 {
                if now != last {
                    // Debounce: a sync writes in bursts; wait until it settles.
                    std::thread::sleep(Duration::from_millis(300));
                }
                last = stamp(&db, &config);
                quiet = 0;
                if app.emit_to(crate::MAIN_WINDOW, "db-changed", ()).is_err() {
                    break; // window gone: app is closing
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamp_changes_when_the_database_changes() {
        let dir = std::env::temp_dir().join(format!("mp-live-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let db = dir.join("mailpilot.db");
        let _ = std::fs::write(&db, b"a");
        let cfg = dir.join("config.toml");
        let a = stamp(&db, &cfg);
        let _ = std::fs::write(PathBuf::from(format!("{}-wal", db.display())), b"bb");
        let b = stamp(&db, &cfg);
        assert_ne!(a, b);
        assert_eq!(b, stamp(&db, &cfg), "no change, same stamp");
        let _ = std::fs::write(&cfg, b"[accounts]");
        assert_ne!(b, stamp(&db, &cfg), "a new account changes the stamp");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
