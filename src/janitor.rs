use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Result;
use tokio::sync::watch;

use crate::config::AppConfig;
use crate::models::CleanupResultDto;

pub const MEDIA_SUBDIRS: &[&str] = &[
    "documents",
    "videos",
    "photos",
    "voice",
    "audio",
    "animations",
    "stickers",
    "video_notes",
    "temp",
];

#[derive(Debug, Clone)]
struct MediaFileEntry {
    path: PathBuf,
    size: u64,
    modified: SystemTime,
}

/// Run TTL and max-size cleanup across `MEDIA_SUBDIRS` inside each bot directory under `tg_data_dir`.
/// Never touches `.binlog` or TDLib database files outside `MEDIA_SUBDIRS`.
pub async fn run_cleanup(
    tg_data_dir: &Path,
    ttl_hours: u64,
    max_mb: u64,
) -> Result<CleanupResultDto> {
    let dir = tg_data_dir.to_path_buf();
    tokio::task::spawn_blocking(move || run_cleanup_sync(&dir, ttl_hours, max_mb)).await?
}

/// Calculate the total byte size of all files inside `MEDIA_SUBDIRS` under `tg_data_dir`.
pub async fn calculate_media_size(tg_data_dir: &Path) -> Result<u64> {
    let dir = tg_data_dir.to_path_buf();
    tokio::task::spawn_blocking(move || -> Result<u64> {
        let files = collect_media_files(&dir)?;
        Ok(files.iter().map(|f| f.size).sum())
    })
    .await?
}

/// Calculate the total byte size of all files under `dir`.
pub async fn calculate_dir_size(dir: &Path) -> Result<u64> {
    let dir = dir.to_path_buf();
    tokio::task::spawn_blocking(move || dir_size_sync(&dir)).await?
}

/// Spawn the periodic media janitor task running every `config.janitor_interval_mins`.
pub fn spawn(config: Arc<AppConfig>, mut shutdown: watch::Receiver<bool>) {
    let interval_mins = config.janitor_interval_mins.max(1);
    let interval = Duration::from_secs(interval_mins * 60);

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = tokio::time::sleep(interval) => {
                    match run_cleanup(
                        &config.tg_data_dir,
                        config.file_cache_ttl_hours,
                        config.file_cache_max_mb,
                    ).await {
                        Ok(res) => {
                            if res.removed_files > 0 {
                                tracing::info!(
                                    removed_files = res.removed_files,
                                    freed_bytes = res.freed_bytes,
                                    remaining_bytes = res.remaining_bytes,
                                    "Janitor completed media cache cleanup"
                                );
                            }
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, "Janitor media cache cleanup failed");
                        }
                    }
                }
                res = shutdown.changed() => {
                    if res.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    });
}

fn run_cleanup_sync(tg_data_dir: &Path, ttl_hours: u64, max_mb: u64) -> Result<CleanupResultDto> {
    if !tg_data_dir.exists() {
        return Ok(CleanupResultDto {
            removed_files: 0,
            freed_bytes: 0,
            remaining_bytes: 0,
        });
    }

    let files = collect_media_files(tg_data_dir)?;
    let mut removed_files = 0usize;
    let mut freed_bytes = 0u64;
    let mut survivors: Vec<MediaFileEntry> = Vec::with_capacity(files.len());

    let ttl_cutoff = if ttl_hours > 0 {
        SystemTime::now().checked_sub(Duration::from_secs(ttl_hours * 3600))
    } else {
        None
    };

    for entry in files {
        let expired = ttl_cutoff.is_some_and(|cutoff| entry.modified < cutoff);
        if expired && std::fs::remove_file(&entry.path).is_ok() {
            removed_files += 1;
            freed_bytes += entry.size;
            continue;
        }
        survivors.push(entry);
    }

    let mut remaining_bytes: u64 = survivors.iter().map(|f| f.size).sum();

    if max_mb > 0 {
        let max_bytes = max_mb.saturating_mul(1024 * 1024);
        if remaining_bytes > max_bytes {
            survivors.sort_by_key(|f| f.modified);
            for entry in survivors {
                if remaining_bytes <= max_bytes {
                    break;
                }
                if std::fs::remove_file(&entry.path).is_ok() {
                    removed_files += 1;
                    freed_bytes += entry.size;
                    remaining_bytes = remaining_bytes.saturating_sub(entry.size);
                }
            }
        }
    }

    Ok(CleanupResultDto {
        removed_files,
        freed_bytes,
        remaining_bytes,
    })
}

fn collect_media_files(tg_data_dir: &Path) -> Result<Vec<MediaFileEntry>> {
    if !tg_data_dir.exists() {
        return Ok(Vec::new());
    }

    let mut out = Vec::new();
    for bot_entry in std::fs::read_dir(tg_data_dir)? {
        let bot_entry = bot_entry?;
        let bot_path = bot_entry.path();
        if !bot_path.is_dir() {
            continue;
        }
        for sub in MEDIA_SUBDIRS {
            let media_dir = bot_path.join(sub);
            if media_dir.is_dir() {
                collect_files_recursive(&media_dir, &mut out)?;
            }
        }
    }
    Ok(out)
}

fn collect_files_recursive(dir: &Path, out: &mut Vec<MediaFileEntry>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            collect_files_recursive(&path, out)?;
        } else if meta.is_file() {
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            out.push(MediaFileEntry {
                path,
                size: meta.len(),
                modified,
            });
        }
    }
    Ok(())
}

fn dir_size_sync(dir: &Path) -> Result<u64> {
    if !dir.exists() {
        return Ok(0);
    }
    let mut total = 0u64;
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let meta = std::fs::symlink_metadata(&path)?;
        if meta.is_dir() {
            total = total.saturating_add(dir_size_sync(&path)?);
        } else if meta.is_file() {
            total = total.saturating_add(meta.len());
        }
    }
    Ok(total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::TempDir;

    fn write_file_with_age(path: &Path, size: usize, age_secs: u64) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(&vec![b'x'; size]).unwrap();
        f.flush().unwrap();
        let mtime = SystemTime::now() - Duration::from_secs(age_secs);
        f.set_modified(mtime).unwrap();
    }

    #[tokio::test]
    async fn test_ttl_and_max_mb_cleanup_preserves_tdlib_files() {
        let dir = TempDir::new().unwrap();
        let bot_dir = dir.path().join("123456_bot");

        // Protected TDLib / binlog files in bot root (must NEVER be deleted, even if very old)
        let binlog = bot_dir.join("db.binlog");
        let td_db = bot_dir.join("td.sqlite");
        write_file_with_age(&binlog, 2 * 1024 * 1024, 365 * 24 * 3600);
        write_file_with_age(&td_db, 512 * 1024, 365 * 24 * 3600);

        // Expired media file (older than 2 hours)
        let expired_doc = bot_dir.join("documents/old.pdf");
        write_file_with_age(&expired_doc, 1024, 3 * 3600);

        // Recent media files totaling ~1.5 MB to test max_mb = 1 eviction (oldest deleted first)
        let older_video = bot_dir.join("videos/older.mp4");
        let newer_photo = bot_dir.join("photos/nested/newer.jpg");
        write_file_with_age(&older_video, 800 * 1024, 600);
        write_file_with_age(&newer_photo, 700 * 1024, 60);

        let initial_media = calculate_media_size(dir.path()).await.unwrap();
        assert_eq!(initial_media, (1024 + 800 * 1024 + 700 * 1024) as u64);
        let initial_total = calculate_dir_size(dir.path()).await.unwrap();
        assert!(initial_total > initial_media);

        let res = run_cleanup(dir.path(), 2, 1).await.unwrap();
        assert_eq!(res.removed_files, 2);
        assert_eq!(res.freed_bytes, (1024 + 800 * 1024) as u64);
        assert_eq!(res.remaining_bytes, (700 * 1024) as u64);

        assert!(!expired_doc.exists());
        assert!(!older_video.exists());
        assert!(newer_photo.exists());
        assert!(binlog.exists(), "binlog must never be deleted");
        assert!(td_db.exists(), "TDLib database must never be deleted");
    }

    #[tokio::test]
    async fn test_missing_dir_is_noop() {
        let dir = TempDir::new().unwrap();
        let missing = dir.path().join("nonexistent");
        let res = run_cleanup(&missing, 24, 100).await.unwrap();
        assert_eq!(res.removed_files, 0);
        assert_eq!(res.freed_bytes, 0);
        assert_eq!(res.remaining_bytes, 0);
        assert_eq!(calculate_media_size(&missing).await.unwrap(), 0);
        assert_eq!(calculate_dir_size(&missing).await.unwrap(), 0);
    }
}
