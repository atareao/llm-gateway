//! Proveedor OpenRouter (change `add-cheaperinference-provider`, D1/D2.2):
//! obtención del catálogo `GET {base_url}/models`.
//!
//! # Migración por fases
//!
//! - **Fase 1 (actual)**: el catálogo de OpenRouter pasa por este módulo
//!   (`fetch_models` + `provider_model`), mientras `discovery.rs` conserva la
//!   caché (`CatalogCache`), el sondeo de cuota free y el gate. La expansión y
//!   el arbitraje de proxy siguen consumiendo el snapshot de `discovery`
//!   (`Registry::expand` + `candidate_price`).
//! - **Fase 2 (follow-up)**: integración completa del pipeline OR vía el trait
//!   `Provider` — que `expand_backends` use `OpenRouterProvider::fetch_catalog`
//!   para el catálogo y el arbitraje consuma directamente los
//!   [`ProviderModel`] del proveedor, retirando el camino paralelo de
//!   `discovery`. Queda como follow-up del change; no se cablea ahora para no
//!   tocar la cuota free ni la selección pegajosa en esta fase.
//!
//! La petición HTTP vive aquí (migrada de `discovery.rs`, que la reutiliza vía
//! [`fetch_models`]); la normalización a [`ProviderModel`]
//! (precios por token ×1_000_000, `0` en ambos → `is_free`, `tools` +
//! `tool_choice` → `tool_use`) es la conversión D1.

use crate::discovery::{DiscoveryError, ModelEntry, TOKENS_PER_MILLION};
use crate::providers::ProviderModel;

/// Descarga el catálogo `GET {base_url}/models` de OpenRouter.
///
/// Migrado desde `discovery::fetch_catalog` (2.2): la obtención vive en el
/// provider y `discovery.rs` delega.
///
/// # Errors
/// Devuelve [`DiscoveryError`] en fallo de transporte, status no exitoso o
/// cuerpo no decodificable.
pub async fn fetch_models(
    client: &reqwest::Client,
    base_url: &str,
    timeout: std::time::Duration,
) -> Result<Vec<ModelEntry>, DiscoveryError> {
    let response = client
        .get(crate::discovery::models_url(base_url))
        .timeout(timeout)
        .send()
        .await
        .map_err(DiscoveryError::Transport)?;

    let status = response.status();
    if !status.is_success() {
        return Err(DiscoveryError::Status(status.as_u16()));
    }

    let body = response
        .json::<crate::discovery::ModelsResponse>()
        .await
        .map_err(DiscoveryError::Decode)?;
    Ok(body.data)
}

/// Convierte una entrada del catálogo de OpenRouter a la forma normalizada
/// (D1): `pricing.prompt`/`completion` (USD por token) ×1_000_000 → USD/1M;
/// `0` en ambos → `is_free`; `tools` + `tool_choice` en
/// `supported_parameters` → `tool_use`. OpenRouter no expone streaming por
/// modelo: los modelos de chat lo soportan (`streaming: true`).
#[must_use]
pub fn provider_model(entry: &ModelEntry) -> ProviderModel {
    let prompt = entry
        .pricing
        .as_ref()
        .and_then(|pricing| pricing.prompt.as_ref())
        .and_then(value_as_f64)
        .unwrap_or(0.0);
    let completion = entry
        .pricing
        .as_ref()
        .and_then(|pricing| pricing.completion.as_ref())
        .and_then(value_as_f64)
        .unwrap_or(0.0);
    ProviderModel {
        id: entry.id.clone(),
        context_length: entry.context_length,
        tool_use: crate::discovery::supports_tool_calling(entry),
        streaming: true,
        is_free: prompt == 0.0 && completion == 0.0,
        input_price_per_m: TOKENS_PER_MILLION * prompt,
        output_price_per_m: TOKENS_PER_MILLION * completion,
        // OpenRouter no publica etiquetas de capacidades por modelo: las
        // features finas (`structured_output`, `implicit_caching`) se derivan
        // de `supported_parameters` en `free_gate::CandidateFeatures`.
        features: Vec::new(),
    }
}

/// Precio de OpenRouter como `f64`: llega como cadena (`"0.000002"`) o número
/// según el proveedor.
fn value_as_f64(value: &serde_json::Value) -> Option<f64> {
    match value {
        serde_json::Value::Number(number) => number.as_f64(),
        serde_json::Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// Proveedor OpenRouter: implementa [`Provider`] reutilizando la petición
/// migrada.
#[derive(Debug, Clone)]
pub struct OpenRouterProvider {
    client: reqwest::Client,
    base_url: String,
    timeout: std::time::Duration,
}

impl OpenRouterProvider {
    /// Proveedor contra `base_url` (que incluye `/v1`).
    pub fn new(client: reqwest::Client, base_url: String, timeout: std::time::Duration) -> Self {
        Self {
            client,
            base_url,
            timeout,
        }
    }
}

impl crate::providers::Provider for OpenRouterProvider {
    fn name(&self) -> &'static str {
        "openrouter"
    }

    async fn fetch_catalog(&self) -> Result<Vec<ProviderModel>, DiscoveryError> {
        Ok(fetch_models(&self.client, &self.base_url, self.timeout)
            .await?
            .iter()
            .map(provider_model)
            .collect())
    }
}
