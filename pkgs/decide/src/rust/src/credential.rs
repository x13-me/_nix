// Credential files: the only credential source. No environment variables,
// no fallback, no creative lookups. The file holds exactly one raw key,
// trimmed; it must be a regular file at an absolute path, readable by its
// owner only (no group, other or special bits on POSIX), nonempty, and no
// larger than KEY_CAP bytes.

use std::fs;
use std::io::Read;
use std::path::Path;

use crate::failure::Failure;

/// A raw key is small; anything bigger is not a key file.
pub const KEY_CAP: u64 = 4096;

/// Reads and validates the credential file of a route.
pub fn load(path: &str) -> Result<String, Failure> {
    if !path.starts_with('/') {
        return Err(Failure::local(format!(
            "credentialFile must be an absolute path, got '{path}'"
        )));
    }
    let file = fs::File::open(Path::new(path))
        .map_err(|e| Failure::local(format!("cannot open credential file {path}: {e}")))?;
    let meta = file
        .metadata()
        .map_err(|e| Failure::local(format!("cannot stat credential file {path}: {e}")))?;
    if !meta.is_file() {
        return Err(Failure::local(format!(
            "credential file {path} is not a regular file"
        )));
    }
    check_mode(path, &meta)?;
    if meta.len() > KEY_CAP {
        return Err(Failure::local(format!(
            "credential file {path} is {} bytes, over the {KEY_CAP} byte cap",
            meta.len()
        )));
    }
    let mut raw = String::new();
    // The metadata check races a growing file, so the read stays bounded too.
    file.take(KEY_CAP + 1)
        .read_to_string(&mut raw)
        .map_err(|e| Failure::local(format!("cannot read credential file {path}: {e}")))?;
    if raw.len() as u64 > KEY_CAP {
        return Err(Failure::local(format!(
            "credential file {path} exceeds the {KEY_CAP} byte cap"
        )));
    }
    let key = raw.trim();
    if key.is_empty() {
        return Err(Failure::local(format!(
            "credential file {path} is empty"
        )));
    }
    if key.chars().any(|c| c.is_control()) {
        return Err(Failure::local(format!(
            "credential file {path} must contain only the raw key (control characters found)"
        )));
    }
    Ok(key.to_string())
}

#[cfg(unix)]
fn check_mode_bits(path: &str, mode: u32) -> Result<(), Failure> {
    if (mode & 0o077) != 0 {
        return Err(Failure::local(format!(
            "credential file {path} must be owner-only (no group/other bits; e.g. 0400 or 0600), got mode {:o}",
            mode
        )));
    }
    if (mode & 0o7000) != 0 {
        return Err(Failure::local(format!(
            "credential file {path} must have no special bits (setuid/setgid/sticky), got mode {:o}",
            mode
        )));
    }
    Ok(())
}

#[cfg(unix)]
fn check_mode(path: &str, meta: &fs::Metadata) -> Result<(), Failure> {
    use std::os::unix::fs::MetadataExt;
    check_mode_bits(path, meta.mode() & 0o7777)
}

#[cfg(not(unix))]
fn check_mode(_path: &str, _meta: &fs::Metadata) -> Result<(), Failure> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Scratch;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    fn write_key(scratch: &Scratch, name: &str, body: &[u8], mode: u32) -> String {
        let path = scratch.path(name);
        let mut file = fs::File::create(&path).unwrap();
        file.write_all(body).unwrap();
        drop(file);
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        path.to_str().unwrap().to_string()
    }

    #[test]
    fn loads_trimmed_key_from_0600_file() {
        let scratch = Scratch::new("cred-ok");
        let path = write_key(&scratch, "key", b"  dummy-key-0123456789abcdef \n", 0o600);
        assert_eq!(load(&path).unwrap(), "dummy-key-0123456789abcdef");
    }

    #[test]
    fn accepts_owner_only_modes() {
        let scratch = Scratch::new("cred-owner-only");
        for mode in [0o400, 0o600, 0o700] {
            let path = write_key(&scratch, &format!("key-{mode:o}"), b"dummy-key", mode);
            assert_eq!(load(&path).unwrap(), "dummy-key", "mode {:o}", mode);
        }
    }

    #[test]
    fn rejects_relative_path() {
        let scratch = Scratch::new("cred-relative");
        let path = scratch.path("key");
        fs::write(&path, b"dummy-key").unwrap();
        let relative = path.to_str().unwrap().trim_start_matches('/');
        assert!(load(relative).is_err());
    }

    #[test]
    fn rejects_missing_file() {
        let scratch = Scratch::new("cred-missing");
        let err = load(&scratch.path_str("definitely-missing.key")).unwrap_err();
        assert!(err.message().contains("cannot open"));
    }

    #[test]
    fn rejects_directory() {
        let scratch = Scratch::new("cred-directory");
        let err = load(scratch.dir.to_str().unwrap()).unwrap_err();
        assert!(err.message().contains("not a regular file"));
    }

    #[test]
    fn rejects_group_other_modes() {
        let scratch = Scratch::new("cred-loose");
        // Every mode here keeps the owner's read bit, so open() succeeds and
        // the mode check is what rejects the file.
        for mode in [0o644, 0o640, 0o604, 0o666] {
            let path = write_key(&scratch, &format!("loose-{mode:o}.key"), b"dummy-key", mode);
            let err = load(&path).unwrap_err();
            assert!(err.message().contains("owner-only"), "mode {:o}", mode);
        }
    }

    #[test]
    fn rejects_special_bits_without_chmod() {
        // Sandboxes may forbid chmod of special bits; the policy itself is
        // pure and does not depend on that filesystem capability.
        for mode in [0o4600, 0o2600, 0o1600] {
            let err = check_mode_bits("dummy", mode).unwrap_err();
            assert!(err.message().contains("special bits"), "mode {:o}", mode);
        }
    }

    #[test]
    fn rejects_ownerless_modes_at_open() {
        let scratch = Scratch::new("cred-ownerless");
        for mode in [0o044, 0o006] {
            let path = write_key(&scratch, &format!("ownerless-{mode:o}.key"), b"dummy-key", mode);
            let err = load(&path).unwrap_err();
            assert!(
                err.message().contains("cannot open") || err.message().contains("owner-only"),
                "mode {:o}: {}",
                mode,
                err.message()
            );
        }
    }

    #[test]
    fn rejects_empty_file() {
        let scratch = Scratch::new("cred-empty");
        let path = write_key(&scratch, "empty.key", b"   \n", 0o600);
        let err = load(&path).unwrap_err();
        assert!(err.message().contains("empty"));
    }

    #[test]
    fn rejects_control_characters() {
        let scratch = Scratch::new("cred-control");
        let path = write_key(&scratch, "ctl.key", b"dummy-key\r\nsecond-line", 0o600);
        let err = load(&path).unwrap_err();
        assert!(err.message().contains("raw key"));
    }

    #[test]
    fn rejects_non_utf8_key() {
        let scratch = Scratch::new("cred-utf8");
        let path = write_key(&scratch, "binary.key", b"dummy-key\xff\xfe", 0o600);
        let err = load(&path).unwrap_err();
        assert!(err.message().contains("cannot read"));
    }

    #[test]
    fn rejects_oversized_file() {
        let scratch = Scratch::new("cred-cap");
        let big = vec![b'a'; (KEY_CAP + 1) as usize];
        let path = write_key(&scratch, "big.key", &big, 0o600);
        let err = load(&path).unwrap_err();
        assert!(err.message().contains("byte cap"), "got: {}", err.message());
    }

    #[test]
    fn accepts_key_at_the_cap() {
        let scratch = Scratch::new("cred-cap-edge");
        let exact = vec![b'k'; KEY_CAP as usize];
        let path = write_key(&scratch, "exact.key", &exact, 0o600);
        assert_eq!(load(&path).unwrap().len(), KEY_CAP as usize);
    }
}
