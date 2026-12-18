//! Model choice from the host tier, the saved setting, and `--model`.

use prepstick_common::{Manifest, ModelEntry, Tier};

/// The model `id` if the manifest has it and this host can run it.
pub fn runnable<'a>(manifest: &'a Manifest, host_tier: Tier, id: &str) -> Option<&'a ModelEntry> {
    manifest
        .get(id)
        .filter(|m| m.tier.has_chat_model() && host_tier.can_run(m.tier))
}

/// Pick the model to start: `--model`, then the saved choice, then the tier default.
/// Overrides the host cannot run are skipped. Library-only hosts get `None` always.
pub fn choose_model<'a>(
    manifest: &'a Manifest,
    host_tier: Tier,
    cli_model: Option<&str>,
    saved_model: Option<&str>,
) -> Option<&'a ModelEntry> {
    if !host_tier.has_chat_model() {
        return None;
    }
    cli_model
        .and_then(|id| runnable(manifest, host_tier, id))
        .or_else(|| saved_model.and_then(|id| runnable(manifest, host_tier, id)))
        .or_else(|| manifest.default_for(host_tier))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn entry(id: &str, tier: Tier) -> ModelEntry {
        ModelEntry {
            id: id.into(),
            display_name: id.into(),
            base_model: None,
            file: format!("{id}.gguf"),
            tier,
            sha256: String::new(),
            size_bytes: 0,
            license: "Apache-2.0".into(),
            context_length: 8192,
            small_model_notice: false,
            mmproj: None,
        }
    }

    fn manifest() -> Manifest {
        Manifest {
            version: 1,
            repair_url: "https://example.invalid/repair".into(),
            models: vec![entry("small", Tier::Standard), entry("big", Tier::Large)],
            embedding: None,
            speech: None,
        }
    }

    const GIB: u64 = 1 << 30;

    #[test]
    fn tier_defaults() {
        let m = manifest();
        let std_tier = Tier::from_ram_bytes(8 * GIB);
        let large = Tier::from_ram_bytes(32 * GIB);
        assert_eq!(choose_model(&m, std_tier, None, None).unwrap().id, "small");
        assert_eq!(choose_model(&m, large, None, None).unwrap().id, "big");
    }

    #[test]
    fn library_only_never_gets_a_model() {
        let m = manifest();
        let tier = Tier::from_ram_bytes(6 * GIB);
        assert_eq!(tier, Tier::LibraryOnly);
        assert!(choose_model(&m, tier, Some("small"), Some("small")).is_none());
    }

    #[test]
    fn overrides_in_order_and_only_if_runnable() {
        let m = manifest();
        assert_eq!(
            choose_model(&m, Tier::Large, Some("small"), Some("big"))
                .unwrap()
                .id,
            "small"
        );
        assert_eq!(
            choose_model(&m, Tier::Large, None, Some("small"))
                .unwrap()
                .id,
            "small"
        );
        // Too big for a Standard host: fall back to the default.
        assert_eq!(
            choose_model(&m, Tier::Standard, Some("big"), Some("big"))
                .unwrap()
                .id,
            "small"
        );
        // Unknown ids are ignored.
        assert_eq!(
            choose_model(&m, Tier::Standard, Some("nope"), None)
                .unwrap()
                .id,
            "small"
        );
    }
}
