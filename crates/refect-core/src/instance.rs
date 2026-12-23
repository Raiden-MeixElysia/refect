//! The lock that keeps Refect single; the system releases it when the process ends, however it ends.

use std::fs::{DirBuilder, File, TryLockError};
use std::io::{ErrorKind, Result};
use std::path::Path;

pub struct Instance {
    _lock: File,
}

impl Instance {
    /// Takes the lock in `dir`; nothing while another Refect holds it.
    pub fn take(dir: &Path) -> Result<Option<Instance>> {
        let mut folder = DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.recursive(true).create(dir)?;
        let lock = File::options().write(true).create(true).truncate(false).open(dir.join("refect.lock"))?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(Instance { _lock: lock })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }

    /// Whether a running Refect holds the lock in `dir`.
    pub fn held(dir: &Path) -> Result<bool> {
        let lock = match File::open(dir.join("refect.lock")) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            lock => lock?,
        };
        match lock.try_lock_shared() {
            Ok(()) => Ok(false),
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(e)) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_holder_at_a_time_and_a_failure_is_not_taken_for_a_holder() {
        let dir = std::env::temp_dir().join(format!("refect-instance-{}", std::process::id()));
        assert!(!Instance::held(&dir).unwrap());
        let first = Instance::take(&dir).unwrap();
        assert!(first.is_some() && Instance::held(&dir).unwrap());
        assert!(Instance::take(&dir).unwrap().is_none());
        drop(first);
        assert!(!Instance::held(&dir).unwrap());
        assert!(Instance::take(&dir).unwrap().is_some());
        assert!(Instance::take(&dir.join("refect.lock")).is_err(), "a file is no folder");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
