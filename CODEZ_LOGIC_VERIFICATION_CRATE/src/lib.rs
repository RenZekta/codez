//! Standalone mirror of the pure logic added to the real Codez fork.
//!
//! The actual patched workspace lives in `codex-rs/` and pins
//! `rust-toolchain.toml` to Rust 1.95, which isn't installable in this
//! sandbox (no matching apt package, and rustup's download domain is not on
//! the network allowlist). This crate has *no* dependency on that workspace
//! and reimplements, verbatim, the handful of pure functions that carry the
//! actual behavioral changes requested:
//!
//!   1. Building the `-c`-style config overrides that register the
//!      "codez-local" OSS provider from `--url`/`--api-key`.
//!   2. Resolving which provider id `--oss` uses (bypassing the LM Studio /
//!      Ollama picker unless `--local-provider` is given explicitly).
//!   3. Resolving the default model label when `--oss` is used without
//!      `--model` ("Local Model", never an auto-downloaded model).
//!   4. The `CODEZ_HOME` / `~/.codez` default-directory resolution logic.
//!
//! This is compiled and tested for real with `cargo test` (Rust 1.75, via
//! apt) as a stand-in for the full workspace build, which the user will run
//! themselves with a matching toolchain.

pub const LOCAL_OSS_PROVIDER_ID: &str = "codez-local";
pub const DEFAULT_LOCAL_OSS_BASE_URL: &str = "http://localhost:1234/v1";
pub const LOCAL_OSS_PROVIDER_NAME: &str = "Local Model";
pub const LOCAL_OSS_API_KEY_ENV_VAR: &str = "CODEZ_OSS_API_KEY";

/// Mirrors `codex_utils_oss::register_local_oss_provider_overrides`.
pub fn register_local_oss_provider_overrides(
    raw_overrides: &mut Vec<String>,
    url: Option<&str>,
    api_key: Option<&str>,
) {
    let base_url = url.unwrap_or(DEFAULT_LOCAL_OSS_BASE_URL);
    raw_overrides.push(format!(
        "model_providers.{LOCAL_OSS_PROVIDER_ID}.name=\"{LOCAL_OSS_PROVIDER_NAME}\""
    ));
    raw_overrides.push(format!(
        "model_providers.{LOCAL_OSS_PROVIDER_ID}.base_url=\"{escaped}\"",
        escaped = base_url.replace('"', "\\\"")
    ));
    raw_overrides.push(format!(
        "model_providers.{LOCAL_OSS_PROVIDER_ID}.wire_api=\"responses\""
    ));
    if let Some(api_key) = api_key {
        std::env::set_var(LOCAL_OSS_API_KEY_ENV_VAR, api_key);
        raw_overrides.push(format!(
            "model_providers.{LOCAL_OSS_PROVIDER_ID}.env_key=\"{LOCAL_OSS_API_KEY_ENV_VAR}\""
        ));
    }
}

/// Mirrors the `model_provider_override` resolution in
/// `tui/src/startup_orchestration.rs` and `exec/src/lib.rs`: when `--oss`
/// is set, always resolve to an explicit `--local-provider`, or else the
/// fixed "codez-local" id - never probe ports, never show a picker.
pub fn resolve_oss_provider_id(oss: bool, explicit_local_provider: Option<&str>) -> Option<String> {
    if !oss {
        return None;
    }
    Some(
        explicit_local_provider
            .map(str::to_string)
            .unwrap_or_else(|| LOCAL_OSS_PROVIDER_ID.to_string()),
    )
}

/// Mirrors the `model` resolution in both entry points: `--model` always
/// wins; otherwise `--oss` defaults to the literal "Local Model" label
/// (never a specific upstream model that would need downloading); otherwise
/// no override (the app's own default model is used).
pub fn resolve_oss_model_default(oss: bool, explicit_model: Option<&str>) -> Option<String> {
    if let Some(model) = explicit_model {
        return Some(model.to_string());
    }
    if oss {
        return Some(LOCAL_OSS_PROVIDER_NAME.to_string());
    }
    None
}

/// Mirrors `codex_utils_home_dir::find_codex_home_from_env`, minus the
/// filesystem checks (those are exercised with `tempfile` in the real
/// crate's own tests, which this crate intentionally does not duplicate).
pub fn codez_home_dir_name() -> &'static str {
    ".codez"
}

pub fn codez_home_env_var_name() -> &'static str {
    "CODEZ_HOME"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // std::env::set_var/remove_var are process-global; serialize the tests
    // that touch CODEZ_OSS_API_KEY so they can't race each other.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn default_url_no_api_key_produces_exactly_three_overrides() {
        let _guard = ENV_LOCK.lock().unwrap();
        std::env::remove_var(LOCAL_OSS_API_KEY_ENV_VAR);
        let mut overrides = Vec::new();
        register_local_oss_provider_overrides(&mut overrides, None, None);
        assert_eq!(
            overrides,
            vec![
                "model_providers.codez-local.name=\"Local Model\"".to_string(),
                "model_providers.codez-local.base_url=\"http://localhost:1234/v1\""
                    .to_string(),
                "model_providers.codez-local.wire_api=\"responses\"".to_string(),
            ]
        );
        assert!(std::env::var(LOCAL_OSS_API_KEY_ENV_VAR).is_err());
    }

    #[test]
    fn custom_url_is_used_verbatim() {
        let mut overrides = Vec::new();
        register_local_oss_provider_overrides(
            &mut overrides,
            Some("http://127.0.0.1:8080/v1"),
            None,
        );
        assert!(
            overrides
                .contains(&"model_providers.codez-local.base_url=\"http://127.0.0.1:8080/v1\""
                    .to_string())
        );
    }

    #[test]
    fn api_key_sets_env_var_and_env_key_override() {
        let _guard = ENV_LOCK.lock().unwrap();
        let mut overrides = Vec::new();
        register_local_oss_provider_overrides(&mut overrides, None, Some("sk-test-123"));
        assert_eq!(
            std::env::var(LOCAL_OSS_API_KEY_ENV_VAR).as_deref(),
            Ok("sk-test-123")
        );
        assert!(overrides.contains(&format!(
            "model_providers.{LOCAL_OSS_PROVIDER_ID}.env_key=\"{LOCAL_OSS_API_KEY_ENV_VAR}\""
        )));
        std::env::remove_var(LOCAL_OSS_API_KEY_ENV_VAR);
    }

    #[test]
    fn no_api_key_never_touches_env_key_override() {
        let mut overrides = Vec::new();
        register_local_oss_provider_overrides(&mut overrides, Some("http://x:1/v1"), None);
        assert!(!overrides.iter().any(|o| o.contains("env_key")));
    }

    #[test]
    fn base_url_double_quotes_are_escaped() {
        let mut overrides = Vec::new();
        register_local_oss_provider_overrides(
            &mut overrides,
            Some("http://example.com/\"weird\"/v1"),
            None,
        );
        assert!(overrides.iter().any(|o| o.contains("\\\"weird\\\"")));
    }

    // --- provider id resolution: the actual "bypass the picker" behavior ---

    #[test]
    fn oss_false_never_resolves_a_provider() {
        assert_eq!(resolve_oss_provider_id(false, None), None);
        assert_eq!(resolve_oss_provider_id(false, Some("ollama")), None);
    }

    #[test]
    fn oss_true_defaults_to_codez_local_with_no_explicit_provider() {
        assert_eq!(
            resolve_oss_provider_id(true, None),
            Some("codez-local".to_string())
        );
    }

    #[test]
    fn oss_true_respects_explicit_local_provider_for_back_compat() {
        assert_eq!(
            resolve_oss_provider_id(true, Some("ollama")),
            Some("ollama".to_string())
        );
        assert_eq!(
            resolve_oss_provider_id(true, Some("lmstudio")),
            Some("lmstudio".to_string())
        );
    }

    // --- model default: "Local Model", never an auto-downloaded model ---

    #[test]
    fn explicit_model_always_wins() {
        assert_eq!(
            resolve_oss_model_default(true, Some("qwen2.5-coder:32b")),
            Some("qwen2.5-coder:32b".to_string())
        );
        assert_eq!(
            resolve_oss_model_default(false, Some("gpt-5")),
            Some("gpt-5".to_string())
        );
    }

    #[test]
    fn oss_without_model_defaults_to_local_model_label() {
        assert_eq!(
            resolve_oss_model_default(true, None),
            Some("Local Model".to_string())
        );
    }

    #[test]
    fn oss_default_is_never_the_old_gpt_oss_models() {
        let resolved = resolve_oss_model_default(true, None).unwrap();
        assert_ne!(resolved, "gpt-oss:20b");
        assert_ne!(resolved, "openai/gpt-oss-20b");
    }

    #[test]
    fn no_oss_no_model_means_no_override() {
        assert_eq!(resolve_oss_model_default(false, None), None);
    }

    // --- home dir identity: coexistence with the real Codex CLI ---

    #[test]
    fn codez_uses_its_own_home_dir_name() {
        assert_eq!(codez_home_dir_name(), ".codez");
        assert_ne!(codez_home_dir_name(), ".codex");
    }

    #[test]
    fn codez_uses_its_own_env_var_name() {
        assert_eq!(codez_home_env_var_name(), "CODEZ_HOME");
        assert_ne!(codez_home_env_var_name(), "CODEX_HOME");
    }
}
