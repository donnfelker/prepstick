//! The hand-off (frozen): the old launcher verifies the file, decrypts the new launcher
//! for this computer from the start of the body, and runs it with `--apply`.

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::error::UpdateError;
use crate::format::UpdateFile;
use crate::keys::Keys;

/// `<os>-<arch>` for this build, as Rust names them (`macos-aarch64`, `linux-x86_64`,
/// `windows-x86_64`). This is the `platform` of a header `launchers` entry.
pub fn this_platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

/// The new launcher, written to the computer's temp folder, and how to run it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandOff {
    pub program: PathBuf,
    /// `--apply <file> --stick-root <root>`: the command-line contract every future
    /// launcher must accept.
    pub args: Vec<OsString>,
    /// The private temp folder holding `program`; delete it when the run ends.
    pub temp_dir: PathBuf,
}

impl HandOff {
    pub fn command(&self) -> std::process::Command {
        let mut c = std::process::Command::new(&self.program);
        c.args(&self.args);
        c
    }
}

/// A writer that hashes and counts what passes through it.
struct Hashing<W> {
    inner: W,
    hash: Sha256,
    bytes: u64,
}

impl<W: Write> Write for Hashing<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hash.update(&buf[..n]);
        self.bytes += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn private_dir(temp: &Path) -> io::Result<PathBuf> {
    let mut rnd = [0u8; 8];
    rand::fill(&mut rnd);
    let dir = temp.join(format!("prepstick-update-{}", hex::encode(rnd)));
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(&dir)?;
    Ok(dir)
}

/// Verify `file`, unwrap its content key, decrypt the launcher for `platform` to a new
/// private folder under `temp`, check it against the signed header, and return the
/// command that runs it with `--apply <file> --stick-root <stick_root>`.
///
/// Only the start of the body is read. The launcher's SHA-256 is in the signed header, so
/// it is trusted without the whole-body hash; the new launcher checks the rest itself.
pub fn hand_off(
    file: &Path,
    stick_root: &Path,
    keys: &Keys,
    platform: &str,
    temp: &Path,
) -> Result<HandOff, UpdateError> {
    let verified = UpdateFile::open(file)?.verify(keys)?;
    let entry = verified
        .header()
        .launchers
        .iter()
        .find(|l| l.platform == platform)
        .cloned()
        .ok_or_else(|| UpdateError::NoLauncherForPlatform(platform.to_string()))?;
    let mut expected = [0u8; 32];
    hex::decode_to_slice(&entry.sha256, &mut expected)
        .map_err(|_| UpdateError::damaged("launcher sha256"))?;
    let key = verified.unwrap_key(keys)?;
    let body = verified.body(&key)?;
    let mut archive = tar::Archive::new(body);
    let tar_err = |e: io::Error| match UpdateError::from_io(e) {
        UpdateError::Io(e) => UpdateError::damaged(format!("body tar: {e}")),
        other => other,
    };
    for item in archive.entries().map_err(tar_err)? {
        let mut item = item.map_err(tar_err)?;
        let path = item
            .path()
            .map_err(tar_err)?
            .to_string_lossy()
            .replace('\\', "/");
        if !path.starts_with("launcher/") {
            // The launchers come first; past them, ours is not in this file.
            break;
        }
        if path != entry.path {
            continue;
        }
        if !item.header().entry_type().is_file() {
            return Err(UpdateError::damaged("the launcher entry is not a file"));
        }
        let dir = private_dir(temp)?;
        let name = Path::new(&entry.path)
            .file_name()
            .ok_or_else(|| UpdateError::damaged("the launcher path has no file name"))?;
        let program = dir.join(name);
        let result = (|| {
            let mut out = Hashing {
                inner: File::create(&program)?,
                hash: Sha256::new(),
                bytes: 0,
            };
            io::copy(&mut item, &mut out).map_err(tar_err)?;
            out.flush()?;
            out.inner.sync_all()?;
            let got: [u8; 32] = out.hash.finalize().into();
            if got != expected || out.bytes != entry.bytes {
                return Err(UpdateError::damaged(
                    "the new launcher does not match its signed hash",
                ));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700))?;
            }
            Ok(())
        })();
        if let Err(e) = result {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        return Ok(HandOff {
            program,
            args: vec![
                "--apply".into(),
                file.as_os_str().to_owned(),
                "--stick-root".into(),
                stick_root.as_os_str().to_owned(),
            ],
            temp_dir: dir,
        });
    }
    Err(UpdateError::damaged(format!(
        "the launcher for {platform} is listed but not in the body"
    )))
}
