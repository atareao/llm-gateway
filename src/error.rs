//! Error tipado del gateway, con respuesta JSON en el formato de OpenAI.
//!
//! El cuerpo de error sigue la forma
//! `{"error": {"message": ..., "type": ..., "code": ...}}`, idéntica a la de
//! la API de OpenAI para que los clientes existentes la interpreten sin cambios.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// Error de la capa HTTP del gateway.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// La petición no trae un `model` utilizable (ausente o no-string).
    #[error("invalid request: {0}")]
    InvalidRequest(String),

    /// El `model` pedido por el cliente no corresponde a ninguna ruta lógica.
    #[error("the model '{0}' does not exist")]
    ModelNotFound(String),

    /// Fallo de transporte hacia un backend (conexión, timeout, lectura).
    ///
    /// Se conserva el `reqwest::Error` como `source` para no perder la cadena
    /// de causas; el failover decide si puede reintentar con otro backend.
    #[error("upstream backend error")]
    Upstream(#[source] reqwest::Error),

    /// Todos los backends de la cadena fallaron antes del primer byte.
    #[error("all {attempts} backend(s) failed for model '{model}'")]
    AllBackendsFailed { model: String, attempts: usize },

    /// La petición exigía un `tool_call` y ningún backend lo devolvió.
    #[error("no backend returned a tool call for model '{model}' after {attempts} attempt(s)")]
    NoToolCallFromAllBackends { model: String, attempts: usize },

    /// El cuerpo de la petición supera `limits.max_request_bytes`.
    #[error(
        "request body exceeds the configured limit of {limit} bytes; raise limits.max_request_bytes"
    )]
    PayloadTooLarge { limit: usize },

    /// El presupuesto diario está agotado (`budget.on_exceed: degrade`) y la
    /// petición resolvería a un proveedor remoto; las locales siguen pasando.
    #[error(
        "daily budget exhausted: {spent:.4} USD spent of {daily} USD limit; remote routes are degraded until tomorrow"
    )]
    BudgetExceeded { spent: f64, daily: f64 },
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, error_type, code) = match &self {
            AppError::InvalidRequest(_) => (
                StatusCode::BAD_REQUEST,
                "invalid_request_error",
                "invalid_request",
            ),
            AppError::ModelNotFound(_) => (
                StatusCode::NOT_FOUND,
                "invalid_request_error",
                "model_not_found",
            ),
            AppError::Upstream(_) | AppError::AllBackendsFailed { .. } => {
                (StatusCode::BAD_GATEWAY, "api_error", "upstream_error")
            }
            AppError::NoToolCallFromAllBackends { .. } => {
                (StatusCode::BAD_GATEWAY, "api_error", "no_tool_call")
            }
            AppError::PayloadTooLarge { .. } => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "invalid_request_error",
                "payload_too_large",
            ),
            AppError::BudgetExceeded { .. } => (
                StatusCode::TOO_MANY_REQUESTS,
                "insufficient_quota",
                "budget_exceeded",
            ),
        };

        let body = Json(json!({
            "error": {
                "message": self.to_string(),
                "type": error_type,
                "code": code,
            }
        }));

        (status, body).into_response()
    }
}
