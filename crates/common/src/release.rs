//! `release.json`: what one release (or one add-on) puts on a stick.
//!
//! It travels inside an update file's encrypted body, right after the launchers
//! (`docs/update-file-format.md`, "Plain body"), and is read by the new launcher in
//! `--apply`, never by the frozen reader in `crates/update`. After an update the launcher
//! writes the release it applied to `<stick>/release.json`, with the add-on components
//! already on the stick merged in, so the next update knows which optional components the
//! stick holds. Schema: `docs/update-file-format.md` ("release.json") and
//! `docs/decisions/2026-11-16-release-json-schema.md`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The `schema` this build reads and writes. A higher one is from a later launcher.
pub const RELEASE_SCHEMA: u32 = 1;
/// File name inside the update body and at the stick root.
pub const RELEASE_FILE: &str = "release.json";
/// The largest file FAT32 can hold (4 GiB minus one byte).
pub const FAT32_MAX_FILE_BYTES: u64 = u32::MAX as u64;
/// `filesystem_features` value: some file is larger than FAT32 can hold.
pub const FEATURE_LARGE_FILES: &str = "large_files";

#[derive(Debug, thiserror::Error)]
pub enum ReleaseError {
    #[error("release.json is not valid: {0}")]
    Invalid(String),
    #[error("release.json schema {0} is newer than this launcher reads ({RELEASE_SCHEMA})")]
    NewerSchema(u32),
}

/// One file of a component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseFile {
    /// Path on the stick, relative to the root, `/` separated (`models/qwen.gguf`).
    pub path: String,
    /// Hex SHA-256 of the file.
    pub sha256: String,
    pub bytes: u64,
}

/// A part of the stick that is installed, replaced and left out as a whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Component {
    /// `app`, `model-standard`, `library-essentials`, `model-large`, `wikipedia-full`,
    /// `map-<region>`, ...
    pub id: String,
    /// Required components are always written. Optional ones (the Large model, Full
    /// Wikipedia, map regions) may be left out to make room.
    pub required: bool,
    /// Name shown on the Update screen (`Full Wikipedia`). Falls back to `id`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Version of this component (add-ons carry their own, `2026-12`). `None` means the
    /// release version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub files: Vec<ReleaseFile>,
}

impl Component {
    pub fn title(&self) -> &str {
        self.title.as_deref().unwrap_or(&self.id)
    }
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }
}

/// Add-on versions a release works with, so the Update screen can name out-of-date ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddonCompat {
    /// Component id (`model-large`, `wikipedia-full`, `map-<region>`).
    pub component: String,
    /// Versions of that component this release reads.
    pub versions: Vec<String>,
    /// The newest add-on's download name (`PrepStick-addon-wikipedia-full-2026-12`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download: Option<String>,
    /// True when older versions stop working with this release (their format changed);
    /// false when they keep working until replaced.
    #[serde(default)]
    pub must_replace: bool,
}

/// `release.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    /// Always [`RELEASE_SCHEMA`] for this build.
    pub schema: u32,
    /// `full` or `addon`, as in the update file header.
    pub kind: String,
    /// Release version (semver); for an add-on, the release it was built with.
    pub version: String,
    /// Build date, `YYYY-MM-DD` (UTC). Line 2 of `VERSION`.
    pub built: String,
    /// The smallest stick (total bytes) this release fits; same as the header's.
    pub min_stick_bytes: u64,
    pub components: Vec<Component>,
    /// Paths a full update deletes if present (files an earlier release shipped).
    #[serde(default)]
    pub remove: Vec<String>,
    /// Every model id ever shipped mapped to its current replacement, so a saved choice
    /// from any earlier version lands on a model that exists.
    #[serde(default)]
    pub model_replacements: BTreeMap<String, String>,
    #[serde(default)]
    pub addons: Vec<AddonCompat>,
    /// Filesystem features the required components need: `large_files` when a file is
    /// over 4 GiB (FAT32 can't hold it).
    #[serde(default)]
    pub filesystem_features: Vec<String>,
    /// Fields added by later schemas within schema 1, kept as they are.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Paths the launcher writes itself; a release must not list them.
pub const GENERATED_PATHS: [&str; 3] = ["VERSION", "SHA256SUMS", RELEASE_FILE];

/// Is `p` a safe relative stick path: `/` separated, no empty, `.` or `..` parts, no
/// drive letters, backslashes or control characters?
pub fn is_safe_path(p: &str) -> bool {
    if p.is_empty() || p.len() > 1024 || p.starts_with('/') {
        return false;
    }
    if p.chars()
        .any(|c| c.is_control() || matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
    {
        return false;
    }
    p.split('/')
        .all(|part| !part.is_empty() && part != "." && part != ".." && !part.ends_with(' '))
}

fn is_hex_sha256(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

impl Release {
    /// Parse and check `release.json`.
    pub fn parse(bytes: &[u8]) -> Result<Self, ReleaseError> {
        // Read the schema first, so a later schema with other fields gets the right error.
        #[derive(Deserialize)]
        struct Probe {
            schema: u32,
        }
        let probe: Probe = serde_json::from_slice(bytes)
            .map_err(|e| ReleaseError::Invalid(format!("no schema: {e}")))?;
        if probe.schema > RELEASE_SCHEMA {
            return Err(ReleaseError::NewerSchema(probe.schema));
        }
        let r: Release =
            serde_json::from_slice(bytes).map_err(|e| ReleaseError::Invalid(e.to_string()))?;
        r.check()?;
        Ok(r)
    }

    /// Rules every release must meet: schema 1, safe and unique paths, hex hashes, unique
    /// component ids, no generated paths.
    pub fn check(&self) -> Result<(), ReleaseError> {
        let bad = |m: String| Err(ReleaseError::Invalid(m));
        if self.schema != RELEASE_SCHEMA {
            return bad(format!("schema {}", self.schema));
        }
        if !matches!(self.kind.as_str(), "full" | "addon") {
            return bad(format!("kind {:?}", self.kind));
        }
        if !crate::stick::is_iso_date(&self.built) {
            return bad(format!("built {:?} is not YYYY-MM-DD", self.built));
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut paths = std::collections::BTreeSet::new();
        for c in &self.components {
            if c.id.is_empty() || !ids.insert(c.id.as_str()) {
                return bad(format!("component id {:?} is empty or repeated", c.id));
            }
            for f in &c.files {
                if !is_safe_path(&f.path) {
                    return bad(format!("unsafe path {:?}", f.path));
                }
                // Compared case-insensitively: exFAT and NTFS fold case.
                let low = f.path.to_lowercase();
                if GENERATED_PATHS
                    .iter()
                    .any(|g| g.eq_ignore_ascii_case(&f.path))
                {
                    return bad(format!("{} is written by the launcher", f.path));
                }
                if ["data/", ".update/", "backups/"]
                    .iter()
                    .any(|d| low.starts_with(d))
                    || low == ".update"
                {
                    return bad(format!("{} is in a folder releases never touch", f.path));
                }
                if !is_hex_sha256(&f.sha256) {
                    return bad(format!("{}: sha256 is not 64 lowercase hex digits", f.path));
                }
                if !paths.insert(low) {
                    return bad(format!("{} is listed twice", f.path));
                }
            }
        }
        for p in &self.remove {
            // Compared case-insensitively: exFAT and NTFS fold case.
            let low = p.to_lowercase();
            if !is_safe_path(p)
                || ["data/", "backups/", ".update/"]
                    .iter()
                    .any(|d| low.starts_with(d))
                || low == ".update"
                || GENERATED_PATHS.iter().any(|g| g.eq_ignore_ascii_case(p))
            {
                return bad(format!("unsafe remove path {p:?}"));
            }
        }
        Ok(())
    }

    pub fn component(&self, id: &str) -> Option<&Component> {
        self.components.iter().find(|c| c.id == id)
    }

    /// Every file with the id of its component.
    pub fn files(&self) -> impl Iterator<Item = (&Component, &ReleaseFile)> {
        self.components
            .iter()
            .flat_map(|c| c.files.iter().map(move |f| (c, f)))
    }

    /// Bytes of every file.
    pub fn total_bytes(&self) -> u64 {
        self.components.iter().map(Component::bytes).sum()
    }

    /// Follow `model_replacements` from `id` to a model that exists now (at most 64
    /// steps, so a cycle can't hang).
    pub fn replacement_for<'a>(&'a self, id: &'a str) -> &'a str {
        let mut cur = id;
        for _ in 0..64 {
            match self.model_replacements.get(cur) {
                Some(next) if next != cur => cur = next,
                _ => break,
            }
        }
        cur
    }

    pub fn to_json(&self) -> String {
        let mut s = serde_json::to_string_pretty(self).expect("release serializes");
        s.push('\n');
        s
    }
}

/// One line of `SHA256SUMS`: `<hex>  ./<path>` (as `scripts/stick-sums.sh` writes it).
pub fn parse_sums(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|l| {
            let (hash, path) = l.split_once("  ").or_else(|| l.split_once(" *"))?;
            let path = path.trim_end_matches('\r');
            let path = path.strip_prefix("./").unwrap_or(path);
            is_hex_sha256(&hash.to_ascii_lowercase())
                .then(|| (path.to_string(), hash.to_ascii_lowercase()))
        })
        .collect()
}

/// `SHA256SUMS` text for `sums`, sorted by path bytes (`LC_ALL=C sort` of `./path`).
pub fn write_sums(sums: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    for (path, hash) in sums {
        out.push_str(hash);
        out.push_str("  ./");
        out.push_str(path);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn sample() -> Release {
        Release {
            schema: 1,
            kind: "full".into(),
            version: "1.7.0".into(),
            built: "2026-12-01".into(),
            min_stick_bytes: 64_000_000_000,
            components: vec![Component {
                id: "app".into(),
                required: true,
                title: None,
                version: None,
                files: vec![ReleaseFile {
                    path: "models/manifest.json".into(),
                    sha256: H.into(),
                    bytes: 10,
                }],
            }],
            remove: vec!["models/old.gguf".into()],
            model_replacements: [("a".into(), "b".into()), ("b".into(), "c".into())].into(),
            addons: vec![],
            filesystem_features: vec![],
            extra: Default::default(),
        }
    }

    #[test]
    fn round_trips_and_keeps_unknown_fields() {
        let mut r = sample();
        r.extra.insert("later".into(), serde_json::json!({"x": 1}));
        let back = Release::parse(r.to_json().as_bytes()).unwrap();
        assert_eq!(back, r);
        assert_eq!(back.replacement_for("a"), "c");
        assert_eq!(back.replacement_for("z"), "z");
    }

    #[test]
    fn refuses_newer_schema_and_bad_paths() {
        let e = Release::parse(br#"{"schema": 2, "anything": true}"#).unwrap_err();
        assert!(matches!(e, ReleaseError::NewerSchema(2)));
        for bad in [
            "../x",
            "/abs",
            "a//b",
            "a/./b",
            "C:/x",
            "a\\b",
            "VERSION",
            "data/app.sqlite",
            "Data/app.sqlite",
            "BACKUPS/x",
            ".Update/journal.json",
            ".update",
            "release.JSON",
            "",
        ] {
            let mut r = sample();
            r.components[0].files[0].path = bad.into();
            assert!(r.check().is_err(), "{bad}");
        }
        // `remove` never names what the launcher writes or what releases never touch.
        for bad in [
            "VERSION",
            "version",
            "SHA256SUMS",
            "release.json",
            ".update/journal.json",
            ".update",
            "Data/app.sqlite",
            "backups/x",
            "../x",
        ] {
            let mut r = sample();
            r.remove = vec![bad.into()];
            assert!(r.check().is_err(), "remove {bad}");
        }
        let mut r = sample();
        r.components[0].files.push(ReleaseFile {
            path: "Models/Manifest.json".into(),
            sha256: H.into(),
            bytes: 1,
        });
        assert!(r.check().is_err(), "case-folded duplicate");
        let mut r = sample();
        r.components[0].files[0].sha256 = "AB".into();
        assert!(r.check().is_err());
    }

    #[test]
    fn replacement_cycles_stop() {
        let mut r = sample();
        r.model_replacements = [("a".into(), "b".into()), ("b".into(), "a".into())].into();
        let _ = r.replacement_for("a");
    }

    #[test]
    fn sums_round_trip_in_stick_sums_format() {
        let text = format!("{H}  ./VERSION\n{H}  ./bin/linux-x64/prepstick\nnot a line\n");
        let sums = parse_sums(&text);
        assert_eq!(sums.len(), 2);
        assert_eq!(sums["VERSION"], H);
        assert_eq!(
            write_sums(&sums),
            format!("{H}  ./VERSION\n{H}  ./bin/linux-x64/prepstick\n")
        );
    }
}
