//! OSS provider utilities shared between TUI and exec.

use codex_http_client::HttpClientFactory;
use codex_model_provider_info::DEFAULT_LOCAL_OSS_BASE_URL;
use codex_model_provider_info::LMSTUDIO_OSS_PROVIDER_ID;
use codex_model_provider_info::LOCAL_OSS_PROVIDER_ID;
use codex_model_provider_info::LOCAL_OSS_PROVIDER_NAME;
use codex_model_provider_info::ModelProviderInfo;
use codex_model_provider_info::OLLAMA_OSS_PROVIDER_ID;
use std::io;

/// Name of the environment variable Codez sets (from `--api-key`) and reads
/// the bearer token for the "codez-local" provider from.
pub const LOCAL_OSS_API_KEY_ENV_VAR: &str = "CODEZ_OSS_API_KEY";

/// Registers Codez's always-available "codez-local" OSS provider by pushing
/// `-c`-style dotted-path config overrides (the same mechanism `-c
/// key=value` uses) onto `raw_overrides`, and - if an API key was given -
/// setting the environment variable the provider is configured to read it
/// from.
///
/// This exists specifically so that `--oss` never needs to probe local
/// ports or show the upstream "pick LM Studio or Ollama" screen: the
/// provider Codez builds here is registered *before* config.toml is loaded,
/// so by the time the rest of the app asks for a provider by id, it is
/// already present in the merged provider map like any other configured
/// provider would be.
///
/// Idempotent-ish: calling this more than once just appends more overrides
/// for the same keys, and since overrides are applied in order the last one
/// wins, so calling it twice with the same arguments is harmless.
pub fn register_local_oss_provider_overrides(
    raw_overrides: &mut Vec<String>,
    url: Option<&str>,
    api_key: Option<&str>,
) {
    let base_url = url.unwrap_or(DEFAULT_LOCAL_OSS_BASE_URL);
    raw_overrides.push(format!(
        "model_providers.{LOCAL_OSS_PROVIDER_ID}.name=\"{LOCAL_OSS_PROVIDER_NAME}\""
    ));
    // The value is TOML-parsed, so quote it as a TOML string literal;
    // guard against a URL that itself contains a double quote.
    raw_overrides.push(format!(
        "model_providers.{LOCAL_OSS_PROVIDER_ID}.base_url=\"{escaped}\"",
        escaped = base_url.replace('"', "\\\"")
    ));
    raw_overrides.push(format!(
        "model_providers.{LOCAL_OSS_PROVIDER_ID}.wire_api=\"responses\""
    ));
    if let Some(api_key) = api_key {
        // SAFETY: this runs once, single-threaded, before the tokio runtime
        // and any other threads that might read the environment are
        // started, mirroring how the rest of the CLI's early env::set_var
        // calls (e.g. for CODEX_OSS_BASE_URL-style knobs) are used.
        unsafe {
            std::env::set_var(LOCAL_OSS_API_KEY_ENV_VAR, api_key);
        }
        raw_overrides.push(format!(
            "model_providers.{LOCAL_OSS_PROVIDER_ID}.env_key=\"{LOCAL_OSS_API_KEY_ENV_VAR}\""
        ));
    }
}

/// Returns the default model for a given OSS provider.
pub fn get_default_model_for_oss_provider(provider_id: &str) -> Option<&'static str> {
    match provider_id {
        LMSTUDIO_OSS_PROVIDER_ID => Some(codex_lmstudio::DEFAULT_OSS_MODEL),
        OLLAMA_OSS_PROVIDER_ID => Some(codex_ollama::DEFAULT_OSS_MODEL),
        _ => None,
    }
}

/// Ensures the specified OSS provider is ready (models downloaded, service reachable).
pub async fn ensure_oss_provider_ready(
    provider_id: &str,
    provider: Option<&ModelProviderInfo>,
    model: Option<&str>,
    http_client_factory: HttpClientFactory,
) -> io::Result<()> {
    let base_url = || {
        let provider = provider.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("Built-in provider {provider_id} not found"),
            )
        })?;
        provider.base_url.as_deref().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "oss provider must have a base_url",
            )
        })
    };
    let setup_error = |err: io::Error| io::Error::other(format!("OSS setup failed: {err}"));
    match provider_id {
        LMSTUDIO_OSS_PROVIDER_ID => {
            codex_lmstudio::ensure_oss_ready(
                model,
                base_url().map_err(setup_error)?,
                http_client_factory,
            )
            .await
        }
        OLLAMA_OSS_PROVIDER_ID => {
            // Ollama connection and version errors are reported before model setup.
            let client =
                codex_ollama::OllamaClient::connect(base_url()?, http_client_factory).await?;
            codex_ollama::ensure_responses_supported(&client).await?;
            codex_ollama::ensure_oss_ready(model, &client).await
        }
        _ => Ok(()),
    }
    .map_err(setup_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use codex_http_client::OutboundProxyPolicy;
    use pretty_assertions::assert_eq;

    #[tokio::test]
    async fn missing_base_url_preserves_provider_errors() {
        let provider = ModelProviderInfo::default();
        for (provider_id, kind, message) in [
            (
                OLLAMA_OSS_PROVIDER_ID,
                io::ErrorKind::InvalidData,
                "oss provider must have a base_url",
            ),
            (
                LMSTUDIO_OSS_PROVIDER_ID,
                io::ErrorKind::Other,
                "OSS setup failed: oss provider must have a base_url",
            ),
        ] {
            let error = ensure_oss_provider_ready(
                provider_id,
                Some(&provider),
                /*model*/ None,
                HttpClientFactory::new(OutboundProxyPolicy::ReqwestDefault),
            )
            .await
            .expect_err("local provider setup requires a base URL");
            assert_eq!(
                (error.kind(), error.to_string()),
                (kind, message.to_string())
            );
        }
    }

    #[test]
    fn test_get_default_model_for_provider_lmstudio() {
        let result = get_default_model_for_oss_provider(LMSTUDIO_OSS_PROVIDER_ID);
        assert_eq!(result, Some(codex_lmstudio::DEFAULT_OSS_MODEL));
    }

    #[test]
    fn test_get_default_model_for_provider_ollama() {
        let result = get_default_model_for_oss_provider(OLLAMA_OSS_PROVIDER_ID);
        assert_eq!(result, Some(codex_ollama::DEFAULT_OSS_MODEL));
    }

    #[test]
    fn test_get_default_model_for_provider_unknown() {
        let result = get_default_model_for_oss_provider("unknown-provider");
        assert_eq!(result, None);
    }

    #[test]
    fn test_register_local_oss_provider_overrides_default_url_no_key() {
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
    }

    #[test]
    fn test_register_local_oss_provider_overrides_custom_url() {
        let mut overrides = Vec::new();
        register_local_oss_provider_overrides(
            &mut overrides,
            Some("http://127.0.0.1:8080/v1"),
            None,
        );
        assert!(overrides.iter().any(|o| o
            == "model_providers.codez-local.base_url=\"http://127.0.0.1:8080/v1\""));
        assert!(!overrides.iter().any(|o| o.contains("env_key")));
    }

    #[test]
    fn test_register_local_oss_provider_overrides_with_api_key() {
        let mut overrides = Vec::new();
        register_local_oss_provider_overrides(&mut overrides, None, Some("sk-test-123"));
        assert!(overrides.iter().any(|o| o
            == format!("model_providers.codez-local.env_key=\"{LOCAL_OSS_API_KEY_ENV_VAR}\"")));
        assert_eq!(
            std::env::var(LOCAL_OSS_API_KEY_ENV_VAR).as_deref(),
            Ok("sk-test-123")
        );
    }

    #[test]
    fn test_register_local_oss_provider_overrides_uses_local_oss_provider_id() {
        let mut overrides = Vec::new();
        register_local_oss_provider_overrides(&mut overrides, None, None);
        assert!(
            overrides
                .iter()
                .all(|o| o.starts_with(&format!("model_providers.{LOCAL_OSS_PROVIDER_ID}.")))
        );
    }
}
