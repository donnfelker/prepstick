//! Where everything sits on the stick. See the USB layout in
//! `docs/plans/2026-11-05-prep-stick-v1.md`.

use std::path::{Path, PathBuf};

use crate::engine::EngineBackend;

/// Folder under `bin/` for this build's platform.
pub const PLATFORM_DIR: &str = if cfg!(windows) {
    "windows-x64"
} else if cfg!(target_os = "macos") {
    "macos"
} else {
    "linux-x64"
};

pub const ENGINE_EXE: &str = if cfg!(windows) {
    "llama-server.exe"
} else {
    "llama-server"
};

/// The speech engine (whisper.cpp `whisper-server`) for voice input.
pub const SPEECH_EXE: &str = if cfg!(windows) {
    "whisper-server.exe"
} else {
    "whisper-server"
};

/// Folder of the speech engine, beside the `engine-<backend>/` folders.
pub const SPEECH_FOLDER: &str = "engine-speech";

/// Env var that overrides stick-root discovery (dev runs, tests).
pub const ROOT_ENV: &str = "PREPSTICK_ROOT";

#[derive(Debug, thiserror::Error)]
pub enum PathError {
    #[error("could not find the Prep Stick root (no models/manifest.json above {searched_from})")]
    NotFound { searched_from: String },
    #[error("cannot locate the running executable: {0}")]
    CurrentExe(std::io::Error),
}

fn absolute(p: PathBuf) -> PathBuf {
    std::path::absolute(&p).unwrap_or(p)
}

/// Paths on the stick, all relative to its root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StickPaths {
    pub root: PathBuf,
}

impl StickPaths {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Find the stick root: `explicit` (from `--stick-root`), then `$PREPSTICK_ROOT`,
    /// then walk up from the executable. The walk covers the root launcher
    /// (`Start Prep Stick.exe`), `bin/<platform>/`, and the macOS bundle
    /// (`Prep Stick.app/Contents/MacOS/`).
    pub fn discover(explicit: Option<PathBuf>) -> Result<Self, PathError> {
        // Relative roots are made absolute: the engine runs from its own folder,
        // so a relative path would no longer resolve.
        if let Some(root) = explicit {
            return Ok(Self::new(absolute(root)));
        }
        if let Some(root) = std::env::var_os(ROOT_ENV) {
            return Ok(Self::new(absolute(root.into())));
        }
        let exe = std::env::current_exe().map_err(PathError::CurrentExe)?;
        let start = exe.parent().unwrap_or(&exe).to_path_buf();
        Self::find_upward(&start).ok_or(PathError::NotFound {
            searched_from: start.display().to_string(),
        })
    }

    /// Look in `start` and up to four parents for a folder holding `models/manifest.json`.
    pub fn find_upward(start: &Path) -> Option<Self> {
        start
            .ancestors()
            .take(5)
            .find(|dir| Self::is_stick_root(dir))
            .map(Self::new)
    }

    pub fn is_stick_root(dir: &Path) -> bool {
        dir.join("models").join("manifest.json").is_file()
    }

    pub fn models(&self) -> PathBuf {
        self.root.join("models")
    }
    pub fn manifest(&self) -> PathBuf {
        self.models().join("manifest.json")
    }
    pub fn model_file(&self, file: &str) -> PathBuf {
        self.models().join(file)
    }
    pub fn library(&self) -> PathBuf {
        self.root.join("library")
    }
    /// Folder of the prebuilt, read-only FTS5 index: one `<pack>.sqlite` per pack,
    /// each with its passage vectors in `<pack>.vectors.bin` (`library-build`).
    /// Older sticks have one `library.sqlite` and `vectors.bin` for every pack
    /// ([`StickPaths::library_index`]), still read when no per-pack file is there.
    pub fn library_index_dir(&self) -> PathBuf {
        self.library().join("index")
    }
    /// The index file of one pack.
    pub fn library_pack_index(&self, pack: &str) -> PathBuf {
        self.library_index_dir().join(format!("{pack}.sqlite"))
    }
    /// The passage vectors of one pack, for hybrid search (`library-build embed`).
    pub fn library_pack_vectors(&self, pack: &str) -> PathBuf {
        self.library_index_dir().join(format!("{pack}.vectors.bin"))
    }
    /// The single index file of older sticks (read-only layout, every pack in one file).
    pub fn library_index(&self) -> PathBuf {
        self.library_index_dir().join("library.sqlite")
    }
    /// The vector file of older sticks, beside [`StickPaths::library_index`].
    pub fn library_vectors(&self) -> PathBuf {
        self.library_index_dir().join("vectors.bin")
    }
    /// Does the index folder hold any passage vectors (per pack or the older file)?
    pub fn has_library_vectors(&self) -> bool {
        std::fs::read_dir(self.library_index_dir())
            .map(|entries| {
                entries.flatten().any(|e| {
                    let name = e.file_name().to_string_lossy().into_owned();
                    !name.starts_with('.')
                        && (name == "vectors.bin" || name.ends_with(".vectors.bin"))
                })
            })
            .unwrap_or(false)
    }
    pub fn library_packs(&self) -> PathBuf {
        self.library().join("packs")
    }
    /// Danger list for the answer self-check (`tools/library-build/data/hazards.json`).
    pub fn library_hazards(&self) -> PathBuf {
        self.library().join("hazards.json")
    }
    pub fn library_licenses(&self) -> PathBuf {
        self.library().join("LICENSES.md")
    }
    pub fn maps(&self) -> PathBuf {
        self.root.join("maps")
    }
    pub fn licenses(&self) -> PathBuf {
        self.root.join("licenses")
    }
    /// `VERSION`: the stick version and build date (`crate::stick`).
    pub fn version_file(&self) -> PathBuf {
        self.root.join("VERSION")
    }
    /// `updates/`: one place the launcher looks for `*.prepstick-update` files.
    pub fn updates(&self) -> PathBuf {
        self.root.join("updates")
    }
    /// `.update/journal.json`: present while an update is being committed.
    pub fn update_journal(&self) -> PathBuf {
        self.root.join(".update").join("journal.json")
    }
    /// `.update/`: staging and the journal while an update is applied.
    pub fn update_dir(&self) -> PathBuf {
        self.root.join(".update")
    }
    /// `backups/`: `pre-update-<from>-<to>/` copies of `data/`.
    pub fn backups(&self) -> PathBuf {
        self.root.join("backups")
    }
    /// `release.json`: the release on this stick (written by `--apply`).
    pub fn release_file(&self) -> PathBuf {
        self.root.join(crate::release::RELEASE_FILE)
    }
    /// `SHA256SUMS`: every file but `data/`, for checking the stick.
    pub fn sums_file(&self) -> PathBuf {
        self.root.join("SHA256SUMS")
    }
    /// `bin/<platform>/`.
    pub fn bin(&self) -> PathBuf {
        self.root.join("bin").join(PLATFORM_DIR)
    }
    /// The stick's own data folder. The launcher may swap in a temporary one
    /// when the stick is read-only or full.
    pub fn data(&self) -> DataPaths {
        DataPaths::new(self.root.join("data"))
    }

    /// Where a backend's llama-server may live, in search order: `bin/<platform>/engine-<slug>/`
    /// on the stick, then `engine-<slug>/` next to the executable (macOS app bundle,
    /// or the Linux copy in `~/.cache/prepstick/`).
    pub fn engine_candidates(
        &self,
        backend: EngineBackend,
        exe_dir: Option<&Path>,
    ) -> Vec<PathBuf> {
        let folder = format!("engine-{}", backend.slug());
        let mut out = vec![self.bin().join(&folder).join(ENGINE_EXE)];
        if let Some(dir) = exe_dir {
            out.push(dir.join(&folder).join(ENGINE_EXE));
        }
        out
    }

    /// Where the speech engine may live, in search order: `bin/<platform>/engine-speech/`
    /// on the stick, then `engine-speech/` next to the executable (macOS app bundle, or
    /// the Linux copy in `~/.cache/prepstick/`).
    pub fn speech_candidates(&self, exe_dir: Option<&Path>) -> Vec<PathBuf> {
        let mut out = vec![self.bin().join(SPEECH_FOLDER).join(SPEECH_EXE)];
        if let Some(dir) = exe_dir {
            out.push(dir.join(SPEECH_FOLDER).join(SPEECH_EXE));
        }
        out
    }
}

/// Paths inside a data folder (normally `<stick>/data`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataPaths {
    pub dir: PathBuf,
}

impl DataPaths {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }
    /// Chats and messages (SQLite, WAL mode).
    pub fn app_db(&self) -> PathBuf {
        self.dir.join("prepstick.sqlite")
    }
    pub fn settings(&self) -> PathBuf {
        self.dir.join("settings.json")
    }
    /// Files the user dropped in.
    pub fn documents(&self) -> PathBuf {
        self.dir.join("documents")
    }
    /// FTS5 index of the user's documents.
    pub fn documents_index(&self) -> PathBuf {
        self.dir.join("documents.sqlite")
    }
    pub fn logs(&self) -> PathBuf {
        self.dir.join("logs")
    }
    /// Map pins and other small user records.
    pub fn pins(&self) -> PathBuf {
        self.dir.join("pins.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_root_from_bin_and_app_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("models")).unwrap();
        std::fs::write(root.join("models/manifest.json"), "{}").unwrap();
        let bin = root.join("bin").join(PLATFORM_DIR);
        let bundle = root.join("Prep Stick.app/Contents/MacOS");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&bundle).unwrap();
        assert_eq!(StickPaths::find_upward(root).unwrap().root, root);
        assert_eq!(StickPaths::find_upward(&bin).unwrap().root, root);
        assert_eq!(StickPaths::find_upward(&bundle).unwrap().root, root);
    }

    #[test]
    fn library_index_files_per_pack_and_older_layout() {
        let dir = tempfile::tempdir().unwrap();
        let p = StickPaths::new(dir.path());
        assert!(!p.has_library_vectors());
        std::fs::create_dir_all(p.library_index_dir()).unwrap();
        assert_eq!(
            p.library_pack_index("essentials"),
            dir.path().join("library/index/essentials.sqlite")
        );
        std::fs::write(p.library_pack_index("essentials"), b"").unwrap();
        std::fs::write(p.library_index_dir().join("._essentials.vectors.bin"), b"").unwrap();
        assert!(!p.has_library_vectors());
        std::fs::write(p.library_pack_vectors("essentials"), b"").unwrap();
        assert!(p.has_library_vectors());
        std::fs::remove_file(p.library_pack_vectors("essentials")).unwrap();
        std::fs::write(p.library_vectors(), b"").unwrap();
        assert!(p.has_library_vectors());
    }

    #[test]
    fn explicit_relative_root_becomes_absolute() {
        let p = StickPaths::discover(Some(PathBuf::from("some-stick"))).unwrap();
        assert!(p.root.is_absolute());
        assert!(p.root.ends_with("some-stick"));
    }

    #[test]
    fn engine_candidates_order() {
        let p = StickPaths::new("/stick");
        let c = p.engine_candidates(EngineBackend::CpuAvx2, Some(Path::new("/exe")));
        assert_eq!(
            c[0],
            Path::new("/stick/bin")
                .join(PLATFORM_DIR)
                .join("engine-cpu-avx2")
                .join(ENGINE_EXE)
        );
        assert_eq!(c[1], Path::new("/exe/engine-cpu-avx2").join(ENGINE_EXE));
    }

    #[test]
    fn speech_candidates_order() {
        let p = StickPaths::new("/stick");
        let c = p.speech_candidates(Some(Path::new("/exe")));
        assert_eq!(
            c[0],
            Path::new("/stick/bin")
                .join(PLATFORM_DIR)
                .join("engine-speech")
                .join(SPEECH_EXE)
        );
        assert_eq!(c[1], Path::new("/exe/engine-speech").join(SPEECH_EXE));
        assert_eq!(p.speech_candidates(None).len(), 1);
    }
}
