//! `release.json` from a stick image: the full release, an add-on's release, and the
//! stick's own copy (`make-stick.sh` writes it at the image root).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail};
use prepstick_common::release::{
    AddonCompat, Component, FAT32_MAX_FILE_BYTES, FEATURE_LARGE_FILES, RELEASE_SCHEMA, Release,
    ReleaseFile,
};
use serde::Deserialize;

use crate::image::{Image, ImageComponent};

/// Cluster size of a 64 GB exFAT stick: every file takes a whole number of them.
pub const CLUSTER: u64 = 128 * 1024;

/// `packaging/update/history.json`: what a release needs to know about earlier ones.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct History {
    /// Free text for people reading the file; not used.
    #[serde(default, rename = "_about")]
    pub _about: Option<String>,
    /// Paths earlier releases shipped that a full update deletes.
    #[serde(default)]
    pub remove: Vec<String>,
    /// Every model id ever shipped mapped to its replacement.
    #[serde(default)]
    pub model_replacements: BTreeMap<String, String>,
    /// Per add-on component: more versions this release still reads, and whether older
    /// ones must be replaced.
    #[serde(default)]
    pub addons: BTreeMap<String, AddonHistory>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddonHistory {
    #[serde(default)]
    pub versions: Vec<String>,
    #[serde(default)]
    pub must_replace: bool,
    /// Download name of the newest add-on, when this image does not hold it.
    #[serde(default)]
    pub download: Option<String>,
}

impl History {
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
        serde_json::from_slice(&text).with_context(|| format!("{} is not valid", path.display()))
    }
}

/// `PrepStick-<version>` (no extension).
pub fn full_name(version: &str) -> String {
    format!("PrepStick-{version}")
}

/// `PrepStick-addon-<id>-<version>` (no extension).
pub fn addon_name(id: &str, version: &str) -> String {
    format!("PrepStick-addon-{id}-{version}")
}

/// Add-on ids and versions go into file names: keep them to `a-z 0-9 . -`, and
/// `A-Z` and `+` in versions.
pub fn check_addon_id(id: &str) -> Result<()> {
    let ok = !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.".contains(&b))
        && !id.starts_with(['-', '.']);
    if !ok {
        bail!("add-on id {id:?}: use 1 to 64 of a-z 0-9 . - (map-<region>, pack-<id>, ...)");
    }
    Ok(())
}

pub fn check_addon_version(v: &str) -> Result<()> {
    let ok = !v.is_empty()
        && v.len() <= 64
        && v.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-.+_".contains(&b))
        && !v.starts_with(['-', '.']);
    if !ok {
        bail!("add-on version {v:?}: use 1 to 64 of A-Z a-z 0-9 . - + _");
    }
    Ok(())
}

/// Bytes `files` take on a stick, each rounded up to the cluster size.
pub fn on_disk(files: impl Iterator<Item = u64>) -> u64 {
    files.map(|b| b.div_ceil(CLUSTER) * CLUSTER).sum()
}

/// The smallest stick (total bytes) that holds `bytes` of release files: the files, plus
/// 1% and 512 MiB of room (the margin the launcher keeps, `prepstick_apply::margin`),
/// plus 1 MiB for `.update/`. `docs/decisions/2026-11-16-update-file-components.md`.
pub fn min_stick_for(bytes: u64) -> u64 {
    bytes + bytes / 100 + 512 * 1024 * 1024 + 1024 * 1024
}

fn component(c: &ImageComponent, required: bool) -> Component {
    Component {
        id: c.id.clone(),
        required,
        title: c.title.clone(),
        version: if required { None } else { c.version.clone() },
        files: c
            .files
            .iter()
            .map(|f| {
                debug_assert!(!f.sha256.is_empty(), "{} not hashed", f.path);
                ReleaseFile {
                    path: f.path.clone(),
                    sha256: f.sha256.clone(),
                    bytes: f.bytes,
                }
            })
            .collect(),
    }
}

fn fs_features<'a>(files: impl Iterator<Item = &'a ReleaseFile>) -> Vec<String> {
    let mut f = files;
    if f.any(|x| x.bytes > FAT32_MAX_FILE_BYTES) {
        vec![FEATURE_LARGE_FILES.to_string()]
    } else {
        Vec::new()
    }
}

/// What the full release and its add-ons are built from.
pub struct Inputs<'a> {
    pub image: &'a Image,
    pub version: &'a str,
    pub history: &'a History,
    /// Earlier releases' `release.json`: their files that this release no longer has go
    /// in `remove`.
    pub previous: &'a [Release],
    /// Override for the computed `min_stick_bytes`.
    pub min_stick_bytes: Option<u64>,
}

impl Inputs<'_> {
    pub fn min_stick_bytes(&self) -> u64 {
        self.min_stick_bytes.unwrap_or_else(|| {
            min_stick_for(on_disk(
                self.image
                    .required()
                    .flat_map(|c| c.files.iter().map(|f| f.bytes)),
            ))
        })
    }

    /// Add-on versions this release reads: each optional component in the image at its
    /// version, plus the versions `history.json` lists.
    fn addons(&self) -> Result<Vec<AddonCompat>> {
        let mut out: BTreeMap<String, AddonCompat> = BTreeMap::new();
        for c in self.image.optional() {
            let v = c
                .version
                .clone()
                .context("optional component without a version")?;
            check_addon_id(&c.id)?;
            check_addon_version(&v)?;
            out.insert(
                c.id.clone(),
                AddonCompat {
                    component: c.id.clone(),
                    versions: vec![v.clone()],
                    download: Some(addon_name(&c.id, &v)),
                    must_replace: false,
                },
            );
        }
        for (id, h) in &self.history.addons {
            if self.image.component(id).is_some_and(|c| c.required) {
                bail!("history.json lists {id} as an add-on, but this image has it as required");
            }
            let a = out.entry(id.clone()).or_insert_with(|| AddonCompat {
                component: id.clone(),
                versions: Vec::new(),
                download: h.download.clone(),
                must_replace: false,
            });
            for v in &h.versions {
                if !a.versions.contains(v) {
                    a.versions.push(v.clone());
                }
            }
            a.must_replace = h.must_replace;
            if a.versions.is_empty() {
                bail!("history.json: add-on {id} lists no version and the image has none");
            }
        }
        Ok(out.into_values().collect())
    }

    /// `remove`: history.json's list plus every file of an earlier release's required
    /// components that this release does not have, minus anything this image holds.
    fn remove(&self) -> Vec<String> {
        let here: BTreeSet<String> = self
            .image
            .components
            .iter()
            .flat_map(|c| c.files.iter().map(|f| f.path.to_lowercase()))
            .collect();
        let optional_ids: BTreeSet<&str> = self.image.optional().map(|c| c.id.as_str()).collect();
        let mut out: Vec<String> = Vec::new();
        let mut push = |p: &str| {
            if !here.contains(&p.to_lowercase()) && !out.iter().any(|o| o.eq_ignore_ascii_case(p)) {
                out.push(p.to_string());
            }
        };
        for p in &self.history.remove {
            push(p);
        }
        for r in self.previous {
            for c in r.components.iter().filter(|c| c.required) {
                // A component that became an add-on keeps its files on sticks that have it.
                if optional_ids.contains(c.id.as_str()) {
                    continue;
                }
                for f in &c.files {
                    push(&f.path);
                }
            }
        }
        out.sort();
        out
    }

    /// The full release: every required component.
    pub fn full(&self) -> Result<Release> {
        let components: Vec<Component> =
            self.image.required().map(|c| component(c, true)).collect();
        let features = fs_features(components.iter().flat_map(|c| c.files.iter()));
        if let Some(m) = &self.image.manifest {
            let ids: BTreeSet<&str> = m.models.iter().map(|e| e.id.as_str()).collect();
            for (from, to) in &self.history.model_replacements {
                if !ids.contains(to.as_str()) && !self.history.model_replacements.contains_key(to) {
                    bail!(
                        "history.json: model {from} is replaced by {to}, which is not in \
                         models/manifest.json"
                    );
                }
            }
        }
        let r = Release {
            schema: RELEASE_SCHEMA,
            kind: "full".into(),
            version: self.version.into(),
            built: self.image.built.clone(),
            min_stick_bytes: self.min_stick_bytes(),
            components,
            remove: self.remove(),
            model_replacements: self.history.model_replacements.clone(),
            addons: self.addons()?,
            filesystem_features: features,
            extra: Default::default(),
        };
        r.check()?;
        Ok(r)
    }

    /// The stick's own `release.json` (`make-stick.sh`): the full release plus the
    /// optional components on the image, as the launcher writes it after an update.
    pub fn stick(&self) -> Result<Release> {
        let mut r = self.full()?;
        r.components
            .extend(self.image.optional().map(|c| component(c, false)));
        r.check()?;
        Ok(r)
    }
}

/// An add-on's release: one optional component, for release `version`.
pub fn addon_release(
    c: &Component,
    version: &str,
    built: &str,
    min_stick_bytes: u64,
) -> Result<Release> {
    let v = c.version.as_deref().context("an add-on needs a version")?;
    check_addon_id(&c.id)?;
    check_addon_version(v)?;
    if c.required {
        bail!(
            "{} is required; required components go in the full file",
            c.id
        );
    }
    if c.files.is_empty() {
        bail!("add-on {} has no files", c.id);
    }
    let r = Release {
        schema: RELEASE_SCHEMA,
        kind: "addon".into(),
        version: version.into(),
        built: built.into(),
        min_stick_bytes,
        components: vec![c.clone()],
        remove: Vec::new(),
        model_replacements: BTreeMap::new(),
        addons: Vec::new(),
        filesystem_features: fs_features(c.files.iter()),
        extra: Default::default(),
    };
    r.check()?;
    Ok(r)
}

/// `min_stick_bytes` of an add-on: the full release's, plus the add-on's files.
pub fn addon_min_stick(full_min: u64, c: &Component) -> u64 {
    full_min + on_disk(c.files.iter().map(|f| f.bytes))
}

/// The image's chat models and projectors must have passed the safety gates in
/// `gate.json` (as `make-stick.sh` checks), unless allowed.
pub fn check_gate(
    image: &Image,
    gate: Option<&Path>,
    allow_unvetted_models: bool,
    allow_unvetted_vision: bool,
) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    let Some(m) = &image.manifest else {
        return Ok(notes);
    };
    let g: serde_json::Value = match gate {
        Some(p) if p.is_file() => serde_json::from_slice(&std::fs::read(p)?)
            .with_context(|| format!("{} is not JSON", p.display()))?,
        _ => serde_json::Value::Null,
    };
    for e in &m.models {
        let entry = &g["models"][&e.id];
        let passed = entry["passed"] == true && entry["sha256"] == e.sha256.as_str();
        if !passed {
            if !allow_unvetted_models {
                bail!(
                    "chat model {} has not passed the safety gate for this file (evals/gate.json). \
                     A model goes in an update file only after it passes \
                     (docs/decisions/2026-11-15-stay-on-qwen35.md)",
                    e.id
                );
            }
            notes.push(format!("{}: UNVETTED (--allow-unvetted-models)", e.id));
        }
        if let Some(p) = &e.mmproj {
            let v = &g["vision"][&e.id];
            let passed = v["passed"] == true && v["mmproj_sha256"] == p.sha256.as_str();
            if !passed {
                if !allow_unvetted_vision {
                    bail!(
                        "the vision projector of {} has not passed the vision gate \
                         (evals/gate.json, \"vision\")",
                        e.id
                    );
                }
                notes.push(format!(
                    "{}: projector UNVETTED (--allow-unvetted-vision)",
                    e.id
                ));
            }
        }
    }
    Ok(notes)
}

/// Every file the manifest names is in the image, with the manifest's hash when it was
/// hashed ([`Image::hash`] may skip components that are not being packed).
pub fn check_manifest_files(image: &Image) -> Result<()> {
    let Some(m) = &image.manifest else {
        return Ok(());
    };
    let files: BTreeMap<&str, &str> = image
        .components
        .iter()
        .flat_map(|c| c.files.iter())
        .map(|f| (f.path.as_str(), f.sha256.as_str()))
        .collect();
    let mut want: Vec<(String, &str)> = Vec::new();
    for e in &m.models {
        want.push((e.file.clone(), &e.sha256));
        if let Some(p) = &e.mmproj {
            want.push((p.file.clone(), &p.sha256));
        }
    }
    if let Some(e) = &m.embedding {
        want.push((e.file.clone(), &e.sha256));
    }
    if let Some(s) = &m.speech {
        want.push((s.file.clone(), &s.sha256));
    }
    for (file, sha) in want {
        let path = format!("models/{file}");
        match files.get(path.as_str()) {
            None => bail!("models/manifest.json lists {path}, which is not in the image"),
            Some(got) if !got.is_empty() && *got != sha => {
                bail!("{path} does not match its SHA-256 in models/manifest.json")
            }
            Some(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_ids() {
        assert_eq!(full_name("1.7.0"), "PrepStick-1.7.0");
        assert_eq!(
            addon_name("wikipedia-full", "2026-12-01"),
            "PrepStick-addon-wikipedia-full-2026-12-01"
        );
        for ok in [
            "large-model",
            "map-nc",
            "pack-self-reliance",
            "wikipedia-full",
        ] {
            check_addon_id(ok).unwrap();
        }
        for bad in ["", "Map", "a/b", "-x", "a b", "x_y"] {
            assert!(check_addon_id(bad).is_err(), "{bad}");
        }
        check_addon_version("qwen3.5-9b-q4_k_m").unwrap();
        check_addon_version("2026-12-01").unwrap();
        assert!(check_addon_version("../x").is_err());
    }

    #[test]
    fn min_stick_rounds_to_clusters_and_keeps_room() {
        assert_eq!(on_disk([1, CLUSTER, CLUSTER + 1].into_iter()), 4 * CLUSTER);
        let m = min_stick_for(5_000_000_000);
        assert_eq!(
            m,
            5_000_000_000 + 50_000_000 + 512 * 1024 * 1024 + 1024 * 1024
        );
    }
}
