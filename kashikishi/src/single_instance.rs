//! 炊紙の多重起動を防ぐ。
//!
//! OS のファイルロック（Windows: `LockFileEx`, Unix: `flock`）で判定する。
//! ロックはプロセスの終了時に（異常終了でも）OS が解放するため、
//! ロックファイルが残っていても次回の起動は妨げられない。
//! ロックファイル自体は削除しない。削除すると別のプロセスが新しいファイルでロックを取れてしまうため。

use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use thiserror::Error;

const LOCK_FILE_NAME: &str = "kashikishi.lock";
/// Windows ではロック中のファイルを他のプロセスから読めないため、PID は別ファイルに書く
const PID_FILE_NAME: &str = "kashikishi.pid";
/// プロセス終了直後はロックの解放が遅れることがあるため、少し待ってから起動中と判定する
const RETRY_COUNT: u32 = 10;
const RETRY_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug, Error)]
pub(crate) enum SingleInstanceError {
    #[error("kashikishi is already running{}", .pid.map(|pid| format!(" (PID: {pid})")).unwrap_or_default())]
    AlreadyRunning { pid: Option<u32> },
    #[error("failed to lock {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// 保持している間だけ他の炊紙の起動を防ぐ
pub(crate) struct InstanceLock {
    _file: File,
}

pub(crate) fn acquire() -> Result<InstanceLock, SingleInstanceError> {
    acquire_in(&lock_dir(), RETRY_COUNT, RETRY_INTERVAL)
}

/// 同期フォルダやネットワークドライブではロックの解放が遅れることがあるため、ローカル専用の場所に置く
fn lock_dir() -> PathBuf {
    dirs::data_local_dir()
        .map(|dir| dir.join("kashikishi"))
        .unwrap_or_else(|| crate::paths::data_dir().to_path_buf())
}

fn acquire_in(
    dir: &Path,
    retry_count: u32,
    retry_interval: Duration,
) -> Result<InstanceLock, SingleInstanceError> {
    let io_error = |path: &Path| {
        let path = path.to_path_buf();
        move |source| SingleInstanceError::Io { path, source }
    };
    fs::create_dir_all(dir).map_err(io_error(dir))?;
    let lock_path = dir.join(LOCK_FILE_NAME);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(io_error(&lock_path))?;

    for attempt in 0..=retry_count {
        match file.try_lock() {
            Ok(()) => {
                // PID は表示用なので、書けなくても起動は続ける
                let _ = fs::write(dir.join(PID_FILE_NAME), std::process::id().to_string());
                return Ok(InstanceLock { _file: file });
            }
            Err(fs::TryLockError::WouldBlock) => {
                if attempt < retry_count {
                    thread::sleep(retry_interval);
                }
            }
            Err(fs::TryLockError::Error(source)) => {
                return Err(SingleInstanceError::Io {
                    path: lock_path,
                    source,
                });
            }
        }
    }
    Err(SingleInstanceError::AlreadyRunning { pid: read_pid(dir) })
}

fn read_pid(dir: &Path) -> Option<u32> {
    fs::read_to_string(dir.join(PID_FILE_NAME))
        .ok()?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_lock_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "kashikishi-single-instance-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn second_acquire_fails_while_lock_is_held() {
        let dir = temp_lock_dir("held");
        let lock = acquire_in(&dir, 0, Duration::ZERO).unwrap();

        let err = acquire_in(&dir, 1, Duration::from_millis(10))
            .err()
            .unwrap();
        assert!(matches!(
            err,
            SingleInstanceError::AlreadyRunning { pid: Some(pid) } if pid == std::process::id()
        ));

        drop(lock);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lock_is_reacquired_even_if_lock_file_remains() {
        let dir = temp_lock_dir("reacquire");
        drop(acquire_in(&dir, 0, Duration::ZERO).unwrap());
        assert!(dir.join(LOCK_FILE_NAME).exists());

        let lock = acquire_in(&dir, 0, Duration::ZERO);
        assert!(lock.is_ok());

        drop(lock);
        let _ = fs::remove_dir_all(&dir);
    }
}
