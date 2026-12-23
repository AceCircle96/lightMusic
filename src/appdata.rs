//! App-data folder migration for the rename to lightMusic.
//!
//! Data now lives in %APPDATA%\lightMusic\. On first run, if that
//! folder does not exist yet but the old %APPDATA%\NorthriqMusic\
//! does, session.bin (QR login) and config.txt (quality choice) are
//! copied over so nothing is lost. The old folder is left untouched.

use std::path::Path;

/// Ensure `new_dir` exists, copying session/config from `old_dir`
/// first when `new_dir` is being created and `old_dir` exists.
/// Returns true when a migration copy happened.
pub fn ensure_data_dir(old_dir: &Path, new_dir: &Path) -> bool {
    if new_dir.exists() {
        return false;
    }
    let migrate = old_dir.is_dir();
    if std::fs::create_dir_all(new_dir).is_err() {
        return false;
    }
    if !migrate {
        return false;
    }
    for name in ["session.bin", "config.txt"] {
        let src = old_dir.join(name);
        if src.is_file() {
            let _ = std::fs::copy(&src, new_dir.join(name));
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "lightmusic-appdata-test-{tag}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn migrates_session_and_config_once() {
        let root = temp_root("migrate");
        let old = root.join("NorthriqMusic");
        let new = root.join("lightMusic");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("session.bin"), b"blob").unwrap();
        std::fs::write(old.join("config.txt"), b"quality=low\n").unwrap();
        std::fs::write(old.join("startup.log"), b"old log").unwrap();

        assert!(ensure_data_dir(&old, &new));
        assert_eq!(std::fs::read(new.join("session.bin")).unwrap(), b"blob");
        assert_eq!(
            std::fs::read_to_string(new.join("config.txt")).unwrap(),
            "quality=low\n"
        );
        // Log is not migrated; old folder is left untouched.
        assert!(!new.join("startup.log").exists());
        assert!(old.join("session.bin").exists());

        // Second run: new folder exists, no re-migration/overwrite.
        std::fs::write(new.join("config.txt"), b"quality=high\n").unwrap();
        assert!(!ensure_data_dir(&old, &new));
        assert_eq!(
            std::fs::read_to_string(new.join("config.txt")).unwrap(),
            "quality=high\n"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fresh_install_creates_empty_dir() {
        let root = temp_root("fresh");
        let old = root.join("NorthriqMusic");
        let new = root.join("lightMusic");
        assert!(!ensure_data_dir(&old, &new));
        assert!(new.is_dir());
        let _ = std::fs::remove_dir_all(&root);
    }
}
