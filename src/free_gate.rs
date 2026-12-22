//! Criterios y preferencias del gate free dinámico (change
//! `add-dynamic-free-gate`, issue #83).
//!
//! Módulo de lógica pura: nada de red, ni estado compartido, ni relojes. La
//! configuración vive en [`crate::config::FreeGate`]; aquí se evalúa.
//!
//! - [`CandidateFeatures`]: capacidades normalizadas de un candidato, sea del
//!   catálogo de OpenRouter ([`ModelEntry`]) o de CheaperInference
//!   ([`ProviderModel`]).
//! - [`evaluate`]: criterios de exclusión sobre las features + contexto +
//!   estimación de tokens de la petición. Devuelve el **motivo** de exclusión
//!   (`None` = elegible) para las métricas.
//! - [`estimate_request_tokens`]: estimación de tokens de la petición.
//! - [`order_by_preference`]: reordenación estable por preferencias que **no
//!   excluyen** (implicit-caching, salud reciente, latencia).

use serde_json::Value;

use crate::config::{Capability, Eligibility};

use std::time::Duration;

// Fase RED: las firmas públicas existen para tipar los tests; la
// implementación llega en GREEN (mismo patrón que `add-cheaperinference`).

/// Criterios de elegibilidad resueltos (config global o override por backend).
#[derive(Debug, Clone)]
pub struct Criteria {
    /// Capacidades exigidas al modelo; `text` implícito.
    pub capabilities: Vec<Capability>,
    /// Contexto mínimo declarado (tokens).
    pub min_context: u32,
    /// Excluir ids inestables.
    pub exclude_unstable: bool,
}

impl Criteria {
    /// Resuelve los criterios desde la configuración.
    pub fn from_eligibility(eligibility: &Eligibility) -> Self {
        Self {
            capabilities: eligibility.capabilities.clone(),
            min_context: eligibility.min_context,
            exclude_unstable: eligibility.exclude_unstable,
        }
    }
}

/// Capacidades normalizadas de un candidato.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CandidateFeatures {
    /// Modelo de texto (implícito en ambos catálogos).
    pub text: bool,
    /// Llamadas a herramientas.
    pub tool_use: bool,
    /// Streaming.
    pub streaming: bool,
    /// Salida estructurada.
    pub structured_output: bool,
    /// Razonamiento.
    pub reasoning: bool,
    /// Caché implícita (preferencia de orden, no exclusión).
    pub implicit_caching: bool,
}

impl CandidateFeatures {
    /// Deriva las features de una entrada del catálogo de OpenRouter.
    ///
    /// Los modelos de chat de OpenRouter emiten SSE por defecto (no hay marca
    /// de `streaming` en `supported_parameters`), así que `streaming` va a
    /// `true`. `implicit_caching` se toma de `supported_parameters`, igual que
    /// las capacidades declarables.
    pub fn from_openrouter(entry: &crate::discovery::ModelEntry) -> Self {
        let params = entry.supported_parameters.as_deref().unwrap_or(&[]);
        let has = |needle: &str| params.iter().any(|param| param == needle);
        Self {
            text: true,
            tool_use: has("tools") && has("tool_choice"),
            streaming: true,
            structured_output: has("structured_outputs") || has("response_format"),
            reasoning: has("reasoning") || has("reasoning_effort"),
            implicit_caching: has("implicit_caching"),
        }
    }

    /// Deriva las features de un modelo normalizado de CheaperInference.
    ///
    /// El parser de CI conserva su lista cruda de `features`
    /// (`tool-use`, `structured-output`, `implicit-caching`, `reasoning`): lo
    /// que el catálogo no declara queda a `false` (no declarado ⇒ no exigible).
    pub fn from_ci(model: &crate::providers::ProviderModel) -> Self {
        let has = |needle: &str| model.features.iter().any(|feature| feature == needle);
        Self {
            text: true,
            tool_use: model.tool_use,
            streaming: model.streaming,
            structured_output: has("structured-output"),
            reasoning: has("reasoning"),
            implicit_caching: has("implicit-caching"),
        }
    }
}

/// Motivos de exclusión por criterio (etiqueta `reason` de la métrica
/// `llm_gateway_candidate_exclusions_total`).
pub mod reasons {
    /// El modelo no declara alguna capacidad exigida.
    pub const CAPABILITIES: &str = "capabilities";
    /// Contexto declarado por debajo de `min_context`.
    pub const MIN_CONTEXT: &str = "min_context";
    /// Id inestable con `exclude_unstable: true`.
    pub const UNSTABLE: &str = "unstable";
    /// Precio desconocido (no se inventa ni gratuito ni barato).
    pub const UNKNOWN_PRICE: &str = "unknown_price";
    /// Contexto insuficiente para la petición estimada.
    pub const REQUEST_CONTEXT: &str = "request_context";
    /// La petición exige `tool_choice` estricto y el modelo no declara
    /// `tool_use`: requisito de la propia petición, no de la config (que ya
    /// contaría como `capabilities`).
    pub const REQUEST_TOOL_USE: &str = "request_tool_use";
    /// Modelo en la blacklist persistente.
    pub const PERSISTENT_BLACKLIST: &str = "persistent_blacklist";
    /// Modelo excluido por configuración (`discovery.overrides.exclude`).
    pub const CONFIG_EXCLUDE: &str = "config_exclude";
    /// Puntuado con `coding_agent_index` bajo el suelo del gate lite.
    pub const QUALITY_INDEX: &str = "quality_index";
    /// Sin `coding_agent_index` con `exclude_unscored: true`.
    pub const UNSCORED: &str = "unscored";
    /// Escalera anti-desierto del gate lite admitió excluidos.
    pub const QUALITY_GATE_RELAXED: &str = "quality_gate_relaxed";
}

/// Devuelve `true` si `id` está en la lista de exclusión por configuración.
///
/// Coincidencia **exacta** (no patrón). Lista vacía o `None` ⇒ `false`.
#[must_use]
pub fn excluded_by_config(id: &str, exclude: Option<&[String]>) -> bool {
    exclude.is_some_and(|list| list.iter().any(|excluded| excluded == id))
}

/// Evalúa los criterios de exclusión sobre un candidato.
///
/// Devuelve el motivo de la primera exclusión (orden: `unstable`,
/// `capabilities`, `min_context`, `request_context`) o `None` si el candidato
/// es elegible. El precio desconocido y la blacklist persistente se evalúan
/// fuera (el llamante tiene el precio y el proveedor a mano).
pub fn evaluate(
    id: &str,
    features: &CandidateFeatures,
    context_length: Option<u32>,
    criteria: &Criteria,
    request_tokens: Option<u64>,
) -> Option<&'static str> {
    if criteria.exclude_unstable && is_unstable_id(id) {
        return Some(reasons::UNSTABLE);
    }
    let declares = |capability: &Capability| match capability {
        Capability::Text => features.text,
        Capability::ToolUse => features.tool_use,
        Capability::Streaming => features.streaming,
        Capability::StructuredOutput => features.structured_output,
        Capability::Reasoning => features.reasoning,
    };
    if criteria
        .capabilities
        .iter()
        .any(|capability| !declares(capability))
    {
        return Some(reasons::CAPABILITIES);
    }
    // Sin `context_length` declarado se cuenta como 0 (misma semántica que la
    // clasificación previa): no puede demostrar el mínimo.
    let context = u64::from(context_length.unwrap_or(0));
    if context < u64::from(criteria.min_context) {
        return Some(reasons::MIN_CONTEXT);
    }
    if request_tokens.is_some_and(|needed| context < needed) {
        return Some(reasons::REQUEST_CONTEXT);
    }
    None
}

/// `true` si el id del modelo es inestable: algún segmento (separado por `-`,
/// tras quitar `vendor/` y el sufijo `:tag`) es exactamente `alpha`, `beta`,
/// `preview` o `experimental`.
pub fn is_unstable_id(id: &str) -> bool {
    const UNSTABLE_SEGMENTS: [&str; 4] = ["alpha", "beta", "preview", "experimental"];
    // Sin vendor (todo antes del primer `/`) y sin sufijo de variante (`:tag`).
    // `rsplit_once`/`split_once` evitan los `unwrap_or` muertos: `split` siempre
    // rinde al menos un segmento.
    let bare = id.rsplit_once('/').map_or(id, |(_, bare)| bare);
    let bare = bare.split_once(':').map_or(bare, |(bare, _)| bare);
    bare.split('-')
        .any(|segment| UNSTABLE_SEGMENTS.contains(&segment))
}

/// Estimación conservadora de tokens de la petición a partir del cuerpo JSON.
///
/// Cuenta `chars / 4` por cada contenido de texto de los mensajes más la
/// serialización JSON del bloque `tools`: las definiciones de herramientas
/// viajan completas en cada petición y consumen contexto, y es justo con
/// herramientas cuando más importa no subestimar. Heurística habitual para
/// inglés/código. `None` cuando el cuerpo no trae mensajes con contenido
/// textual: sin estimación no se excluye a nadie por contexto de petición.
pub fn estimate_request_tokens(body: &Value) -> Option<u64> {
    let messages = body.get("messages")?.as_array()?;
    let mut chars: u64 = 0;
    let mut any_text = false;
    for message in messages {
        match message.get("content") {
            // Contenido simple: cadena de texto.
            Some(Value::String(text)) => {
                any_text = true;
                chars += text.chars().count() as u64;
            }
            // Contenido multiparte: se suman las partes `{"type": "text", ...}`.
            Some(Value::Array(parts)) => {
                for part in parts {
                    if let Some(text) = part.get("text").and_then(Value::as_str) {
                        any_text = true;
                        chars += text.chars().count() as u64;
                    }
                }
            }
            _ => {}
        }
    }
    // Bloque `tools`: misma heurística `chars / 4` sobre su serialización
    // JSON compacta. Un bloque ausente o no serializable no suma.
    if let Some(tools) = body.get("tools")
        && let Ok(text) = serde_json::to_string(tools)
    {
        chars += text.chars().count() as u64;
    }
    (any_text && chars > 0).then_some(chars / 4)
}

/// Datos de un candidato que participan en la reordenación por preferencias.
#[derive(Debug, Clone)]
pub struct PreferenceModel {
    /// Identificador del modelo.
    pub id: String,
    /// Features del candidato (para `implicit_caching`).
    pub features: CandidateFeatures,
    /// Contexto declarado (desempate final: mayor primero).
    pub context_length: Option<u32>,
}

/// Vista de salud/latencia reciente de un modelo, para la reordenación.
pub trait HealthLookup {
    /// `true` si el modelo falló recientemente (ventana de salud).
    fn recently_failed(&self, model: &str) -> bool;
    /// Latencia reciente observada, si se midió alguna.
    fn latency(&self, model: &str) -> Option<std::time::Duration>;
}

/// Sin datos de salud: todo modelo se considera sano y sin latencia.
impl HealthLookup for () {
    fn recently_failed(&self, _model: &str) -> bool {
        false
    }

    fn latency(&self, _model: &str) -> Option<std::time::Duration> {
        None
    }
}

/// Reordena `models` por preferencias **sin excluir a nadie**.
///
/// Orden resultante: mejor salud reciente primero (sin fallos), luego
/// `implicit-caching`, luego menor latencia reciente medida (sin medición al
/// final), y a igualdad se conserva el orden de entrada (que ya trae contexto
/// desc y blend asc de la clasificación). Reordenación estable.
pub fn order_by_preference(
    models: Vec<PreferenceModel>,
    health: &dyn HealthLookup,
) -> Vec<PreferenceModel> {
    let mut keyed: Vec<(u8, u8, (u8, Duration), PreferenceModel)> = models
        .into_iter()
        .map(|model| {
            let failed = u8::from(health.recently_failed(&model.id));
            let no_caching = u8::from(!model.features.implicit_caching);
            let latency = match health.latency(&model.id) {
                Some(measured) => (0u8, measured),
                None => (1u8, Duration::ZERO),
            };
            (failed, no_caching, latency, model)
        })
        .collect();
    keyed.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then(left.1.cmp(&right.1))
            .then(left.2.cmp(&right.2))
    });
    keyed.into_iter().map(|(_, _, _, model)| model).collect()
}

/// Resultado de aplicar el gate de calidad lite (change `add-free-gate-lite`).
#[derive(Debug, Default)]
pub struct QualityGateOutcome {
    /// Elegibles en el orden final: puntuados por idx descendente y, a
    /// igualdad de idx, el orden de entrada (preferencias); no puntuados al final.
    pub kept: Vec<crate::discovery::ModelEntry>,
    /// Excluidos como `(id, reason)` para las métricas.
    pub excluded: Vec<(String, &'static str)>,
    /// `true` si la escalera anti-desierto admitió excluidos (pool vacío).
    pub relaxed: bool,
}

/// Aplica el suelo de idx + ordenación por idx descendente del gate lite.
///
/// `models` llega ya ordenado por `order_by_preference` (ordenación estable).
/// Semántica completa en «Gate de calidad lite del tier free»
/// (`openspec/changes/add-free-gate-lite/specs/gateway/spec.md`).
pub fn apply_free_quality_gate(
    models: &[crate::discovery::ModelEntry],
    gate: &crate::config::FreeQualityGate,
) -> QualityGateOutcome {
    use std::collections::HashSet;

    // Degradación: catálogo sin ningún `coding_agent_index` ⇒ gate inactivo y
    // la selección sigue el comportamiento free previo (orden de entrada).
    if !models.iter().any(|m| m.coding_agent_index().is_some()) {
        return QualityGateOutcome {
            kept: models.to_vec(),
            excluded: Vec::new(),
            relaxed: false,
        };
    }

    let mut kept: Vec<crate::discovery::ModelEntry> = Vec::new();
    let mut excluded: Vec<(String, &'static str)> = Vec::new();
    for m in models {
        let idx = m.coding_agent_index();
        if idx.is_none() {
            if gate.exclude_unscored {
                excluded.push((m.id.clone(), reasons::UNSCORED));
            } else {
                kept.push(m.clone());
            }
            continue;
        }
        let bypassed = gate
            .bypass
            .iter()
            .any(|pattern| crate::classify::glob_matches(pattern, &m.id));
        if !bypassed && idx < Some(gate.min_index) {
            excluded.push((m.id.clone(), reasons::QUALITY_INDEX));
        } else {
            kept.push(m.clone());
        }
    }

    // Escalera anti-desierto: si no queda ningún candidato elegible, admite
    // los excluidos ordenados por idx descendente (no puntuados al final,
    // orden de entrada estable). El gate nunca provoca 429/502 por sí solo.
    if kept.is_empty() && !excluded.is_empty() {
        let excluded_ids: HashSet<&str> = excluded.iter().map(|(id, _)| id.as_str()).collect();
        let mut admitted: Vec<crate::discovery::ModelEntry> = models
            .iter()
            .filter(|m| excluded_ids.contains(m.id.as_str()))
            .cloned()
            .collect();
        admitted.sort_by_key(|m| std::cmp::Reverse(m.coding_agent_index()));
        return QualityGateOutcome {
            kept: admitted,
            excluded: Vec::new(),
            relaxed: true,
        };
    }

    // Ordenación por idx descendente, estable: a igualdad de idx (y los no
    // puntuados al final) se conserva el orden de entrada = preferencias.
    kept.sort_by_key(|m| std::cmp::Reverse(m.coding_agent_index()));

    QualityGateOutcome {
        kept,
        excluded,
        relaxed: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Eligibility;
    use serde_json::json;
    use std::time::Duration;

    /// Entrada OpenRouter con `supported_parameters` y precios.
    fn or_entry(id: &str, context: u32, params: &[&str]) -> crate::discovery::ModelEntry {
        crate::discovery::ModelEntry {
            canonical_slug: None,
            id: id.to_owned(),
            name: None,
            description: None,
            context_length: Some(context),
            pricing: Some(crate::discovery::Pricing {
                prompt: Some(json!("0")),
                completion: Some(json!("0")),
            }),
            supported_parameters: Some(params.iter().map(|p| (*p).to_owned()).collect()),
            ..Default::default()
        }
    }

    fn or_model(id: &str, context: u32) -> crate::discovery::ModelEntry {
        or_entry(id, context, &["tools", "tool_choice"])
    }

    /// Modelo CI normalizado: free, streaming, con o sin tool-use.
    fn ci_model(id: &str, context: u32, tool_use: bool) -> crate::providers::ProviderModel {
        crate::providers::ProviderModel {
            id: id.to_owned(),
            context_length: Some(context),
            tool_use,
            streaming: true,
            is_free: true,
            input_price_per_m: 0.0,
            output_price_per_m: 0.0,
            features: Vec::new(),
        }
    }

    /// Criterios por defecto (capacidades [tool_use], min_context 128k).
    fn default_criteria() -> Criteria {
        Criteria::from_eligibility(&Eligibility::default())
    }

    fn features(tool_use: bool, caching: bool) -> CandidateFeatures {
        CandidateFeatures {
            text: true,
            tool_use,
            streaming: true,
            structured_output: false,
            reasoning: false,
            implicit_caching: caching,
        }
    }

    /// Feature map de la entrada OpenRouter (tools + tool_choice).
    #[test]
    fn features_from_openrouter_detect_tool_use() {
        let features = CandidateFeatures::from_openrouter(&or_model("a/b:free", 200_000));
        assert!(features.tool_use, "tools+tool_choice ⇒ tool_use");
        assert!(features.text, "los modelos de chat de OR son de texto");
        assert!(
            !CandidateFeatures::from_openrouter(&or_entry("a/b:free", 1, &["temperature"]))
                .tool_use,
            "sin tools+tool_choice no hay tool_use"
        );
    }

    /// `structured_outputs` del catálogo OR mapea a `structured_output`.
    #[test]
    fn features_from_openrouter_detect_structured_output_and_caching() {
        let entry = or_entry(
            "a/b:free",
            1,
            &[
                "tools",
                "tool_choice",
                "structured_outputs",
                "implicit_caching",
            ],
        );
        let features = CandidateFeatures::from_openrouter(&entry);
        assert!(features.structured_output);
        assert!(features.implicit_caching);
    }

    /// Features de CI: `tool_use` viene del flag normalizado; lo no
    /// representado en `ProviderModel` queda a `false` (desconocido).
    #[test]
    fn features_from_ci_map_normalized_flags() {
        let features = CandidateFeatures::from_ci(&ci_model("beam", 128_000, true));
        assert!(features.tool_use);
        assert!(features.text, "CI filtra type=text en el parseo");
        assert!(
            !CandidateFeatures::from_ci(&ci_model("sin-tools", 1, false)).tool_use,
            "sin tool-use no hay tool_use"
        );
    }

    /// El default de min_context es 128000.
    #[test]
    fn default_criteria_use_min_context_128k() {
        assert_eq!(default_criteria().min_context, 128_000);
        assert_eq!(
            default_criteria().capabilities,
            vec![Capability::ToolUse],
            "el default exige tool_use (comportamiento previo)"
        );
        assert!(!default_criteria().exclude_unstable);
    }

    /// Scenario: min_context por defecto 128k — contexto 100000 se excluye.
    #[test]
    fn evaluate_excludes_model_below_default_min_context() {
        let excluded = evaluate(
            "m/model",
            &features(true, false),
            Some(100_000),
            &default_criteria(),
            None,
        );
        assert_eq!(excluded, Some(reasons::MIN_CONTEXT));
        assert_eq!(
            evaluate(
                "m/model",
                &features(true, false),
                Some(128_000),
                &default_criteria(),
                None
            ),
            None,
            "justo en el umbral el modelo es elegible"
        );
    }

    /// Scenario: contexto 1M configurable en la ruta.
    #[test]
    fn evaluate_applies_configured_min_context() {
        let eligibility = Eligibility {
            min_context: 1_000_000,
            ..Default::default()
        };
        let criteria = Criteria::from_eligibility(&eligibility);
        assert_eq!(
            evaluate(
                "m/model",
                &features(true, false),
                Some(262_144),
                &criteria,
                None
            ),
            Some(reasons::MIN_CONTEXT),
            "context-128k queda fuera con min_context 1M"
        );
        assert_eq!(
            evaluate(
                "m/model",
                &features(true, false),
                Some(1_000_000),
                &criteria,
                None
            ),
            None
        );
    }

    /// Scenario: exige tool_use — un modelo free sin tool-use se excluye.
    #[test]
    fn evaluate_requires_declared_tool_use() {
        assert_eq!(
            evaluate(
                "m/model",
                &features(false, false),
                Some(200_000),
                &default_criteria(),
                None
            ),
            Some(reasons::CAPABILITIES)
        );
    }

    /// Scenario: solo texto — sin `tool_use` en capabilities, un modelo sin
    /// herramientas es elegible (el criterio reemplaza al filtro duro).
    #[test]
    fn evaluate_text_only_allows_model_without_tools() {
        let eligibility = Eligibility {
            capabilities: vec![Capability::Text],
            ..Default::default()
        };
        let criteria = Criteria::from_eligibility(&eligibility);
        assert_eq!(
            evaluate(
                "m/model",
                &features(false, false),
                Some(200_000),
                &criteria,
                None
            ),
            None,
            "con capabilities [text] el modelo sin tools es elegible"
        );
    }

    /// Capacidad `structured_output` exigida y no declarada ⇒ exclusión.
    #[test]
    fn evaluate_requires_all_configured_capabilities() {
        let eligibility = Eligibility {
            capabilities: vec![Capability::Text, Capability::StructuredOutput],
            ..Default::default()
        };
        let criteria = Criteria::from_eligibility(&eligibility);
        let mut features = features(true, false);
        features.structured_output = false;
        assert_eq!(
            evaluate("m/model", &features, Some(200_000), &criteria, None),
            Some(reasons::CAPABILITIES)
        );
    }

    /// Scenario: modelos inestables — `tinsel-alpha` se excluye.
    #[test]
    fn evaluate_excludes_unstable_ids_only_when_configured() {
        let eligibility = Eligibility {
            exclude_unstable: true,
            ..Default::default()
        };
        let criteria = Criteria::from_eligibility(&eligibility);
        assert_eq!(
            evaluate(
                "tinsel-alpha",
                &features(true, false),
                Some(200_000),
                &criteria,
                None
            ),
            Some(reasons::UNSTABLE)
        );
        assert_eq!(
            evaluate(
                "m/model",
                &features(true, false),
                Some(200_000),
                &default_criteria(),
                None
            ),
            None,
            "con exclude_unstable: false el id inestable es elegible"
        );
    }

    /// Detección de ids inestables en las variantes habituales.
    #[test]
    fn is_unstable_id_matches_suffix_variants() {
        for id in [
            "tinsel-alpha",
            "acme/tinsel-alpha",
            "acme/model-beta:free",
            "x/y-preview",
            "m/experimental-1",
        ] {
            assert!(is_unstable_id(id), "{id} debe detectarse como inestable");
        }
        for id in [
            "acme/stable-model:free",
            "beta-alanine/large",
            "alpine/model",
        ] {
            assert!(!is_unstable_id(id), "{id} no es inestable");
        }
    }

    /// Scenario: petición mayor que el contexto del modelo (500k vs 262144).
    #[test]
    fn evaluate_excludes_candidate_smaller_than_request_estimate() {
        assert_eq!(
            evaluate(
                "m/model",
                &features(true, false),
                Some(262_144),
                &default_criteria(),
                Some(500_000),
            ),
            Some(reasons::REQUEST_CONTEXT)
        );
        assert_eq!(
            evaluate(
                "m/model",
                &features(true, false),
                Some(500_000),
                &default_criteria(),
                Some(500_000),
            ),
            None,
            "con contexto suficiente la petición no excluye"
        );
        assert_eq!(
            evaluate(
                "m/model",
                &features(true, false),
                Some(262_144),
                &default_criteria(),
                None
            ),
            None,
            "sin estimación disponible no se excluye por contexto de petición"
        );
    }

    /// La estimación cuenta el texto de los mensajes (chars/4) e ignora
    /// cuerpos sin contenido textual.
    #[test]
    fn estimate_request_tokens_counts_message_text() {
        let body = json!({
            "model": "r",
            "messages": [
                {"role": "user", "content": "a".repeat(400)},
                {"role": "assistant", "content": "b".repeat(400)}
            ]
        });
        assert_eq!(estimate_request_tokens(&body), Some(200));
        assert_eq!(
            estimate_request_tokens(&json!({"model": "r"})),
            None,
            "sin mensajes no hay estimación"
        );
        assert_eq!(
            estimate_request_tokens(&json!({"messages": [{"role": "user"}]})),
            None,
            "mensajes sin contenido textual no aportan estimación"
        );
    }

    /// La estimación suma la serialización del bloque `tools` (chars/4): las
    /// definiciones de herramientas consumen contexto y subestimarlas
    /// excluiría de menos justo cuando más importa.
    #[test]
    fn estimate_request_tokens_counts_tools_block() {
        let tools = json!([{"type": "function", "function": {
            "name": "hora", "description": "hora actual",
            "parameters": {"type": "object", "properties": {}}}}]);
        let tool_chars = serde_json::to_string(&tools)
            .expect("serializar tools")
            .chars()
            .count() as u64;
        let body = json!({
            "model": "r",
            "messages": [{"role": "user", "content": "abcd"}],
            "tools": tools
        });
        assert_eq!(estimate_request_tokens(&body), Some(1 + tool_chars / 4));

        // Control: la misma petición sin `tools` estima menos.
        let mut without_tools = body.clone();
        without_tools
            .as_object_mut()
            .expect("objeto")
            .remove("tools");
        assert_eq!(estimate_request_tokens(&without_tools), Some(1));
    }

    /// Salud fingida para los tests de preferencia.
    struct FakeHealth {
        failed: Vec<&'static str>,
        latency: Vec<(&'static str, Duration)>,
    }

    impl HealthLookup for FakeHealth {
        fn recently_failed(&self, model: &str) -> bool {
            self.failed.contains(&model)
        }

        fn latency(&self, model: &str) -> Option<Duration> {
            self.latency
                .iter()
                .find(|(m, _)| *m == model)
                .map(|(_, d)| *d)
        }
    }

    fn pref(id: &str, caching: bool, context: u32) -> PreferenceModel {
        PreferenceModel {
            id: id.to_owned(),
            features: features(true, caching),
            context_length: Some(context),
        }
    }

    /// Scenario: preferir caché implícita a igualdad de salud.
    #[test]
    fn order_by_preference_prefers_implicit_caching() {
        let ordered = order_by_preference(
            vec![
                pref("sin-cache", false, 200_000),
                pref("con-cache", true, 200_000),
            ],
            &(),
        );
        assert_eq!(ordered[0].id, "con-cache");
        assert_eq!(ordered[1].id, "sin-cache");
    }

    /// Scenario: preferir mejor salud — el que falló recientemente baja.
    #[test]
    fn order_by_preference_prefers_healthy_models() {
        let health = FakeHealth {
            failed: vec!["enfermo"],
            latency: Vec::new(),
        };
        let ordered = order_by_preference(
            vec![pref("enfermo", true, 200_000), pref("sano", false, 200_000)],
            &health,
        );
        assert_eq!(ordered[0].id, "sano", "el sano sube aunque no cachee");
        assert_eq!(ordered[1].id, "enfermo", "el que falló baja sin excluirse");
    }

    /// A igualdad de caché y salud: menor latencia reciente primero; sin
    /// medición, se conserva el orden de entrada (contexto desc).
    #[test]
    fn order_by_preference_prefers_lower_latency_then_input_order() {
        let health = FakeHealth {
            failed: Vec::new(),
            latency: vec![
                ("lento", Duration::from_millis(900)),
                ("rapido", Duration::from_millis(10)),
            ],
        };
        let ordered = order_by_preference(
            vec![
                pref("lento", false, 300_000),
                pref("rapido", false, 100_000),
                pref("sin-medir", false, 200_000),
            ],
            &health,
        );
        assert_eq!(ordered[0].id, "rapido", "la menor latencia medida primero");
        assert_eq!(ordered[1].id, "lento", "la latencia mayor, después");
        assert_eq!(
            ordered[2].id, "sin-medir",
            "sin medición: al final, orden de entrada"
        );
    }

    /// La reordenación no excluye: mismos modelos de entrada y salida.
    #[test]
    fn order_by_preference_is_a_permutation() {
        let input = vec![pref("a", false, 1), pref("b", true, 2), pref("c", false, 3)];
        let output = order_by_preference(input.clone(), &());
        let mut ids_in: Vec<&str> = input.iter().map(|m| m.id.as_str()).collect();
        let mut ids_out: Vec<&str> = output.iter().map(|m| m.id.as_str()).collect();
        ids_in.sort_unstable();
        ids_out.sort_unstable();
        assert_eq!(ids_in, ids_out, "es una reordenación, no un filtro");
    }

    /// Helper `excluded_by_config`: coincidencia exacta, lista vacía no excluye.
    #[test]
    fn excluded_by_config_exact_match_only() {
        let exclude = Some(vec![
            "beam-contributor".to_owned(),
            "other-model".to_owned(),
        ]);
        assert!(excluded_by_config("beam-contributor", exclude.as_deref()));
        assert!(excluded_by_config("other-model", exclude.as_deref()));
        assert!(
            !excluded_by_config("beam", exclude.as_deref()),
            "coincidencia exacta, no prefijo"
        );
        assert!(!excluded_by_config("contributor", exclude.as_deref()));
        assert!(!excluded_by_config("unknown", exclude.as_deref()));
        assert!(
            !excluded_by_config("beam-contributor", None),
            "None no excluye"
        );
        assert!(
            !excluded_by_config("beam-contributor", Some(&[][..])),
            "lista vacía no excluye"
        );
    }
}
