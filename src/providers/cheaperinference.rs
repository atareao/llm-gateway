//! Proveedor CheaperInference (change `add-cheaperinference-provider`, D1):
//! catálogo `GET {base_url}/v1/models` con `Authorization: Bearer`, y caché por
//! `base_url` con TTL y refresco single-flight.
//!
//! El `base_url` es el **host de la API** (p. ej.
//! `https://api.cheaperinference.com`), sin prefijo de ruta: toda la API vive
//! bajo `/v1` ([`api_base`]).
//!
//! De la respuesta solo se considera `type == "text"`; `features` con
//! `tool-use` mapea a `tool_use`, `capabilities.streaming` a `streaming` y
//! `is_free` se toma del campo homónimo. Los precios se parsean de
//! `pricing.input_per_million`/`output_per_million` (strings decimales, precio
//! **efectivo** ya descontado) a USD/1M: nunca se usan los `list_*`. Un precio
//! ausente, no parseable, no finito o negativo es **desconocido**
//! ([`f64::INFINITY`]), nunca gratuito.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::discovery::DiscoveryError;
use crate::providers::{Provider, ProviderModel};

/// Base de la API de CheaperInference a partir del `base_url` de la config: el
/// host de la API (p. ej. `https://api.cheaperinference.com`) **sin** prefijo
/// de ruta, y toda la API vive bajo `/v1`. Es el mismo helper que consume el
/// warmup, de modo que catálogo, chat y warmup comparten el contrato de URL.
#[must_use]
pub(crate) fn api_base(base_url: &str) -> String {
    format!("{}/v1", base_url.trim_end_matches('/'))
}

/// Clave de caché (`host` sin `/v1`) a partir de una base de API del
/// proveedor: inversa de [`api_base`], para consultar el catálogo cacheado
/// desde un candidato (cuya `base_url` es la base de la API).
#[must_use]
pub(crate) fn catalog_key(api_base_url: &str) -> &str {
    api_base_url.strip_suffix("/v1").unwrap_or(api_base_url)
}

/// Parsea el cuerpo de `GET /v1/models` de CheaperInference a entradas
/// normalizadas. Los modelos con `type != "text"` (embedding, image, rerank,
/// …) se descartan; los precios se toman de los campos **efectivos**.
///
/// # Errors
/// Devuelve [`DiscoveryError::Body`] si el cuerpo no es JSON válido.
pub fn parse_catalog(body: &str) -> Result<Vec<ProviderModel>, DiscoveryError> {
    let response: ModelsResponse =
        serde_json::from_str(body).map_err(|err| DiscoveryError::Body(err.to_string()))?;
    Ok(response
        .data
        .into_iter()
        .filter(|model| model.type_.as_deref() == Some("text"))
        .map(|model| ProviderModel {
            id: model.id,
            context_length: model.context_length,
            tool_use: model.features.iter().any(|feature| feature == "tool-use"),
            streaming: model
                .capabilities
                .and_then(|caps| caps.streaming)
                .unwrap_or(false),
            is_free: model.is_free,
            input_price_per_m: parse_price(
                model
                    .pricing
                    .as_ref()
                    .and_then(|p| p.input_per_million.as_ref()),
            ),
            output_price_per_m: parse_price(
                model
                    .pricing
                    .as_ref()
                    .and_then(|p| p.output_per_million.as_ref()),
            ),
            features: model.features,
        })
        .collect())
}

/// String decimal (USD/1M) a `f64`. Un precio ausente, no parseable, no finito
/// (`NaN`, `inf`) o negativo es **desconocido**: `f64::INFINITY`. Igual que
/// `discovery::price_field`, un precio desconocido nunca cuenta como `0`
/// (gratuito): envenenaría el blend del arbitraje y del ledger.
fn parse_price(value: Option<&String>) -> f64 {
    value
        .and_then(|text| text.trim().parse::<f64>().ok())
        .filter(|price| price.is_finite() && *price >= 0.0)
        .unwrap_or(f64::INFINITY)
}

#[derive(Debug, Deserialize)]
struct ModelsResponse {
    #[serde(default)]
    data: Vec<CiModel>,
}

#[derive(Debug, Deserialize)]
struct CiModel {
    id: String,
    #[serde(default)]
    context_length: Option<u32>,
    #[serde(rename = "type")]
    #[serde(default)]
    type_: Option<String>,
    #[serde(default)]
    capabilities: Option<Capabilities>,
    #[serde(default)]
    features: Vec<String>,
    #[serde(default)]
    is_free: bool,
    #[serde(default)]
    pricing: Option<CiPricing>,
}

#[derive(Debug, Deserialize)]
struct Capabilities {
    #[serde(default)]
    streaming: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct CiPricing {
    #[serde(default)]
    input_per_million: Option<String>,
    #[serde(default)]
    output_per_million: Option<String>,
}

/// Proveedor CheaperInference: implementa [`Provider`] con la petición
/// `GET {base_url}/models` autenticada con Bearer.
#[derive(Debug, Clone)]
pub struct CheaperInferenceProvider {
    client: reqwest::Client,
    base_url: String,
    api_key: String,
    timeout: Duration,
}

impl CheaperInferenceProvider {
    /// Proveedor contra el host de la API (`base_url`, **sin** prefijo de
    /// ruta: `https://api.cheaperinference.com`; el prefijo `/v1` lo añade
    /// [`api_base`]) con la API key ya resuelta.
    pub fn new(
        client: reqwest::Client,
        base_url: String,
        api_key: String,
        timeout: Duration,
    ) -> Self {
        Self {
            client,
            base_url,
            api_key,
            timeout,
        }
    }
}

impl Provider for CheaperInferenceProvider {
    fn name(&self) -> &'static str {
        "cheaperinference"
    }

    async fn fetch_catalog(&self) -> Result<Vec<ProviderModel>, DiscoveryError> {
        let url = crate::discovery::models_url(&api_base(&self.base_url));
        let response = self
            .client
            .get(url)
            .bearer_auth(&self.api_key)
            .timeout(self.timeout)
            .send()
            .await
            .map_err(DiscoveryError::Transport)?;

        let status = response.status();
        if !status.is_success() {
            return Err(DiscoveryError::Status(status.as_u16()));
        }

        let body = response.text().await.map_err(DiscoveryError::Transport)?;
        parse_catalog(&body)
    }
}

/// Instantánea cacheada del catálogo de CheaperInference.
struct Cached {
    models: Arc<Vec<ProviderModel>>,
    fetched_at: Instant,
}

/// Gestor de catálogos de CheaperInference por `base_url`: TTL por entrada y
/// refresco single-flight (dos peticiones concurrentes comparten un fetch).
///
/// A diferencia de la caché de OpenRouter (`discovery::CatalogCache`), no hay
/// ticker en segundo plano: el refresco es on-demand al vencer el TTL
/// (`discovery.refresh_interval_ms` del backend).
#[derive(Default, Clone)]
pub struct Catalogs {
    /// Handles por `base_url`; el `Arc` permite `Clone` del estado sin
    /// duplicar cachés (`tokio::sync::Mutex` no es `Clone`).
    handles: std::sync::Arc<tokio::sync::Mutex<HashMap<String, Arc<CatalogHandle>>>>,
}

struct CatalogHandle {
    ttl: Duration,
    snapshot: RwLock<Option<Cached>>,
    /// Serializa los refrescos concurrentes.
    refresh_lock: tokio::sync::Mutex<()>,
}

impl Catalogs {
    /// Devuelve el catálogo para `base_url` (el **host** de la API, sin
    /// prefijo; el prefijo `/v1` lo añade el proveedor), refrescándolo si está
    /// vencido.
    ///
    /// Con una caché previa válida (o vencida, si el refresco falla) se devuelve
    /// el snapshot: un fallo de transporte no deja a la ruta sin candidatos si
    /// hay una copia previa.
    ///
    /// # Errors
    /// Devuelve [`DiscoveryError`] si no hay caché y el fetch falla.
    pub async fn ensure(
        &self,
        client: &reqwest::Client,
        base_url: &str,
        api_key: &str,
        ttl: Duration,
    ) -> Result<Arc<Vec<ProviderModel>>, DiscoveryError> {
        let handle = self.handle(base_url, ttl).await;
        if let Some(cached) = handle.fresh() {
            return Ok(cached);
        }

        // Single-flight: el segundo concurrente reutiliza el fetch del primero.
        let _guard = handle.refresh_lock.lock().await;
        if let Some(cached) = handle.fresh() {
            return Ok(cached);
        }

        let provider = CheaperInferenceProvider::new(
            client.clone(),
            base_url.to_owned(),
            api_key.to_owned(),
            crate::discovery::CATALOG_TIMEOUT,
        );
        match provider.fetch_catalog().await {
            Ok(models) => {
                let models = Arc::new(models);
                *handle
                    .snapshot
                    .write()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Cached {
                    models: Arc::clone(&models),
                    fetched_at: Instant::now(),
                });
                Ok(models)
            }
            Err(err) => {
                // stale-while-error: si hay snapshot previo (vencido), se usa.
                match handle.cached() {
                    Some(models) => Ok(models),
                    None => Err(err),
                }
            }
        }
    }

    /// Instantánea (fresca o vencida) del catálogo cacheado de `base_url`,
    /// **sin refrescar**: lectura para comprobaciones puntuales fuera del hot
    /// path (p. ej. la declaración de capacidades antes de una marca en la
    /// blacklist persistente). `base_url` es el host de la API (sin prefijo),
    /// la misma clave de [`Catalogs::ensure`].
    pub async fn peek(&self, base_url: &str) -> Option<Arc<Vec<ProviderModel>>> {
        let handles = self.handles.lock().await;
        let handle = handles.get(base_url)?;
        handle.cached()
    }

    /// Handle por `base_url`; el TTL efectivo es el del primer backend que lo
    /// declara (convención idéntica a la caché de OpenRouter).
    async fn handle(&self, base_url: &str, ttl: Duration) -> Arc<CatalogHandle> {
        let mut handles = self.handles.lock().await;
        handles
            .entry(base_url.to_owned())
            .or_insert_with(|| {
                Arc::new(CatalogHandle {
                    ttl,
                    snapshot: RwLock::new(None),
                    refresh_lock: tokio::sync::Mutex::new(()),
                })
            })
            .clone()
    }
}

impl CatalogHandle {
    /// Snapshot si está dentro del TTL.
    fn fresh(&self) -> Option<Arc<Vec<ProviderModel>>> {
        let guard = self
            .snapshot
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard
            .as_ref()
            .filter(|cached| cached.fetched_at.elapsed() < self.ttl)
            .map(|cached| Arc::clone(&cached.models))
    }

    /// Snapshot aunque esté vencido.
    fn cached(&self) -> Option<Arc<Vec<ProviderModel>>> {
        self.snapshot
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|cached| Arc::clone(&cached.models))
    }
}
