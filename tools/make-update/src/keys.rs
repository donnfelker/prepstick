//! Private key files: reading them safely, making new keys, printing the public halves.
//!
//! A key file is text, one key per line: `<id>:<64 hex digits>`. Blank lines and lines
//! starting with `#` are skipped. Ids follow the launcher's rules (`a-z 0-9 - _ .`, 1 to
//! 64 characters, `docs/update-file-format.md`, "Keys").
//!
//! - `signing.keys`: Ed25519 private keys (32-byte seeds). Every key in the file signs
//!   every update file, so old launchers keep finding a key they trust.
//! - `launcher.keys`: XChaCha20-Poly1305 launcher keys. Every key ever shipped stays in
//!   the file, so every launcher ever sold can open new files. The last line is the key
//!   new launchers get.
//!
//! Private keys never go in git or CI (plan D1, `docs/update-keys-runbook.md`). Reading
//! refuses a key file inside a Prep Stick checkout, a file other users can read (Unix),
//! and production keys when a CI variable is set. Test keys (ids `test-...`, from
//! `prepstick_update::test_keys`) are read only with `allow_test`, and never mixed with
//! production keys.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use prepstick_update::builder::Ed25519SigningKey;
use prepstick_update::keys::{Keys, LauncherKey, SigningPublicKey};
use prepstick_update::keyspec::{TEST_KEY_PREFIX, valid_key_id};

/// One line of a key file.
#[derive(Clone)]
pub struct KeyLine {
    pub id: String,
    pub bytes: [u8; 32],
}

impl std::fmt::Debug for KeyLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyLine")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// The keys an update file is built with.
pub struct BuildKeys {
    /// Every signing key, in file order (signature order).
    pub signing: Vec<(String, Ed25519SigningKey)>,
    /// Every launcher key, in file order.
    pub launcher: Vec<(String, [u8; 32])>,
}

impl BuildKeys {
    pub fn load(signing: &Path, launcher: &Path, allow_test: bool) -> Result<Self> {
        let s = read_key_file(signing, allow_test)?;
        let l = read_key_file(launcher, allow_test)?;
        if s.is_empty() {
            bail!("{} holds no signing key", signing.display());
        }
        if l.is_empty() {
            bail!("{} holds no launcher key", launcher.display());
        }
        let test_s = s.iter().any(|k| k.id.starts_with(TEST_KEY_PREFIX));
        let test_l = l.iter().any(|k| k.id.starts_with(TEST_KEY_PREFIX));
        if test_s != test_l {
            bail!("the signing and launcher key files mix test keys and production keys");
        }
        Ok(Self {
            signing: s
                .iter()
                .map(|k| (k.id.clone(), Ed25519SigningKey::from_bytes(&k.bytes)))
                .collect(),
            launcher: l.into_iter().map(|k| (k.id, k.bytes)).collect(),
        })
    }

    /// The keys one launcher would hold to read files built with these: `signing` and
    /// `launcher` index into the lists.
    pub fn reader(&self, signing: usize, launcher: usize) -> Keys {
        let (sid, sk) = &self.signing[signing];
        let (lid, lk) = &self.launcher[launcher];
        Keys {
            signing: vec![SigningPublicKey {
                id: sid.clone(),
                key: sk.verifying_key(),
            }],
            launcher: vec![LauncherKey::new(lid.clone(), *lk)],
        }
    }
}

/// True when a CI system is running this (GitHub Actions and most others set `CI`).
pub fn in_ci() -> bool {
    ["CI", "GITHUB_ACTIONS"].iter().any(|v| {
        std::env::var(v)
            .map(|x| !x.is_empty() && x != "false" && x != "0")
            .unwrap_or(false)
    })
}

/// The Prep Stick checkout holding `path`, if any: an ancestor folder with a `.git` entry
/// and `crates/update` (the main checkout or a worktree).
pub fn checkout_holding(path: &Path) -> Option<PathBuf> {
    let full = fs::canonicalize(path).ok()?;
    checkout_holding_dir(full.parent()?)
}

/// The Prep Stick checkout that is `dir` or holds it, if any. `dir` must exist.
fn checkout_holding_dir(dir: &Path) -> Option<PathBuf> {
    let full = fs::canonicalize(dir).ok()?;
    full.ancestors()
        .find(|d| d.join(".git").exists() && d.join("crates/update").is_dir())
        .map(Path::to_path_buf)
}

fn check_location(path: &Path) -> Result<()> {
    if let Some(repo) = checkout_holding(path) {
        bail!(
            "{} is inside the Prep Stick checkout {}. Private keys must live outside the repo \
             (docs/update-keys-runbook.md)",
            path.display(),
            repo.display()
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(path)?.permissions().mode();
        if mode & 0o077 != 0 {
            bail!(
                "{} can be read by other users (mode {:o}). Run: chmod 600 {}",
                path.display(),
                mode & 0o777,
                path.display()
            );
        }
    }
    Ok(())
}

fn hex32(s: &str) -> Option<[u8; 32]> {
    let v = hex::decode(s).ok()?;
    v.try_into().ok()
}

/// Parse key file text. `what` names the file in errors.
pub fn parse_key_text(text: &str, what: &str, allow_test: bool) -> Result<Vec<KeyLine>> {
    let mut out: Vec<KeyLine> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (id, hex) = line
            .split_once(':')
            .with_context(|| format!("{what} line {}: no ':'", n + 1))?;
        if !valid_key_id(id) {
            bail!("{what} line {}: bad key id {id:?}", n + 1);
        }
        let test = id.starts_with(TEST_KEY_PREFIX);
        if test && !allow_test {
            bail!(
                "{what} line {}: {id:?} is a test key; test keys never sign real files",
                n + 1
            );
        }
        if !test && allow_test {
            bail!(
                "{what} line {}: {id:?} is a production key, but --allow-test-keys is set",
                n + 1
            );
        }
        let bytes = hex32(hex.trim())
            .with_context(|| format!("{what} line {}: key {id:?} is not 64 hex digits", n + 1))?;
        if out.iter().any(|k| k.id == id) {
            bail!("{what}: key id {id:?} is listed twice");
        }
        out.push(KeyLine {
            id: id.to_string(),
            bytes,
        });
    }
    Ok(out)
}

/// Read a key file after the location, permission and CI checks.
pub fn read_key_file(path: &Path, allow_test: bool) -> Result<Vec<KeyLine>> {
    check_location(path)?;
    let text =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let keys = parse_key_text(&text, &path.display().to_string(), allow_test)?;
    if !allow_test && in_ci() {
        bail!(
            "production keys are never used in CI (CI is set). Update files are built on \
             Donn's computer only"
        );
    }
    Ok(keys)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    Signing,
    Launcher,
}

/// Make a new random key and add it to `file` (a new file unless `append`). Returns the
/// line for the launcher build: the public key for a signing key, the key itself for a
/// launcher key.
pub fn keygen(kind: KeyKind, id: &str, file: &Path, append: bool) -> Result<String> {
    if !valid_key_id(id) || id.starts_with(TEST_KEY_PREFIX) {
        bail!("key id {id:?}: use 1 to 64 of a-z 0-9 - _ . and not the test- prefix");
    }
    if in_ci() {
        bail!("keys are never made in CI (CI is set)");
    }
    let parent = file
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // The file may not exist yet, so test the folder it goes in (which must exist).
    if !parent.is_dir() {
        bail!("folder {} does not exist", parent.display());
    }
    if let Some(repo) = checkout_holding_dir(parent) {
        bail!(
            "{} is inside the Prep Stick checkout {}; keep keys outside the repo",
            file.display(),
            repo.display()
        );
    }
    if append {
        if !file.is_file() {
            bail!(
                "{} does not exist (leave out --append to make it)",
                file.display()
            );
        }
        let have = read_key_file(file, false)?;
        if have.iter().any(|k| k.id == id) {
            bail!("{} already holds a key {id:?}", file.display());
        }
    } else if file.exists() {
        bail!(
            "{} exists. Pass --append to add a key to it",
            file.display()
        );
    }
    let mut seed = [0u8; 32];
    rand::fill(&mut seed);
    let public = match kind {
        KeyKind::Signing => {
            let sk = Ed25519SigningKey::from_bytes(&seed);
            format!("{id}:{}", hex::encode(sk.verifying_key().to_bytes()))
        }
        KeyKind::Launcher => format!("{id}:{}", hex::encode(seed)),
    };
    let mut opts = fs::OpenOptions::new();
    if append {
        opts.append(true);
    } else {
        opts.create_new(true).write(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(file)
        .with_context(|| format!("cannot write {}", file.display()))?;
    if !append {
        let what = match kind {
            KeyKind::Signing => "Prep Stick update signing keys (Ed25519 private). Secret.",
            KeyKind::Launcher => "Prep Stick launcher keys (XChaCha20-Poly1305). Secret.",
        };
        writeln!(f, "# {what} See docs/update-keys-runbook.md.")?;
    }
    writeln!(f, "{id}:{}", hex::encode(seed))?;
    f.sync_all()?;
    Ok(public)
}

/// `PREPSTICK_SIGNING_PUBKEYS` for a launcher build: every signing key's public half.
pub fn signing_pubkeys(lines: &[KeyLine]) -> String {
    lines
        .iter()
        .map(|k| {
            let pk = Ed25519SigningKey::from_bytes(&k.bytes).verifying_key();
            format!("{}:{}", k.id, hex::encode(pk.to_bytes()))
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX: &str = "0101010101010101010101010101010101010101010101010101010101010101";

    #[test]
    fn parses_lines_and_comments() {
        let t = format!("# keys\n\nsign-2026a:{HEX}\n  sign-2027a:{HEX}  \n");
        let k = parse_key_text(&t, "f", false).unwrap();
        assert_eq!(k.len(), 2);
        assert_eq!(k[1].id, "sign-2027a");
    }

    #[test]
    fn refuses_bad_lines_and_mixed_keys() {
        for bad in [
            "nocolon".to_string(),
            format!("Upper:{HEX}"),
            "a:00".to_string(),
            format!("a:{HEX}\na:{HEX}"),
        ] {
            assert!(parse_key_text(&bad, "f", false).is_err(), "{bad}");
        }
        assert!(parse_key_text(&format!("test-sign-1:{HEX}"), "f", false).is_err());
        assert!(parse_key_text(&format!("sign-1:{HEX}"), "f", true).is_err());
        assert!(parse_key_text(&format!("test-sign-1:{HEX}"), "f", true).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_readable_files_and_files_in_the_repo() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("k");
        fs::write(&p, format!("test-sign-1:{HEX}\n")).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        let e = read_key_file(&p, true).unwrap_err().to_string();
        assert!(e.contains("chmod 600"), "{e}");
        fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read_key_file(&p, true).unwrap().len(), 1);

        // This crate's own folder is inside the checkout.
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(checkout_holding(&here).is_some());
        let e = check_location(&here).unwrap_err().to_string();
        assert!(e.contains("outside the repo"), "{e}");
    }

    #[test]
    fn keygen_makes_working_keys() {
        if in_ci() {
            // keygen refuses to run in CI by design.
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let s = dir.path().join("signing.keys");
        let public = keygen(KeyKind::Signing, "sign-a", &s, false).unwrap();
        assert!(
            keygen(KeyKind::Signing, "sign-b", &s, false).is_err(),
            "exists"
        );
        keygen(KeyKind::Signing, "sign-b", &s, true).unwrap();
        assert!(
            keygen(KeyKind::Signing, "sign-b", &s, true).is_err(),
            "same id"
        );
        let lines = read_key_file(&s, false).unwrap();
        assert_eq!(lines.len(), 2);
        let pubs = signing_pubkeys(&lines);
        assert!(pubs.starts_with(&public), "{pubs}");
        // The launcher's own parser accepts the line.
        let k = Keys::from_lists(&pubs, "").unwrap();
        assert_eq!(k.signing.len(), 2);
        let l = dir.path().join("launcher.keys");
        let line = keygen(KeyKind::Launcher, "launch-a", &l, false).unwrap();
        let k = Keys::from_lists("", &line).unwrap();
        assert_eq!(k.launcher.len(), 1);
        assert!(keygen(KeyKind::Launcher, "test-x", &l, true).is_err());
    }

    #[test]
    fn keygen_refuses_a_folder_inside_a_checkout() {
        if in_ci() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();
        fs::create_dir_all(dir.path().join("crates/update")).unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        for f in [
            dir.path().join("signing.keys"),
            dir.path().join("sub/signing.keys"),
        ] {
            let e = keygen(KeyKind::Signing, "sign-probe", &f, false)
                .unwrap_err()
                .to_string();
            assert!(e.contains("keep keys outside the repo"), "{e}");
            assert!(!f.exists(), "{} was written", f.display());
        }
    }
}
