//! Proveedores de modelos del gateway (change `add-cheaperinference-provider`,
//! issue #77).
//!
//! - D1: trait [`Provider`] con `fetch_catalog`; cada proveedor normaliza su
//!   catálogo a [`ProviderModel`] con precios en **USD por millón de tokens**,
//!   la misma unidad del ledger y de los eventos
//!   `gateway_catalog`/`gateway_selection`.
//! - D2: identidad canónica ([`canonical_id`]) + tabla opcional
//!   `model_aliases` ([`build_alias_table`]).
//! - D3: arbitraje de precio ([`arbitrate`]), consumido por
//!   `proxy::expand_backends`.

use std::collections::{BTreeMap, HashMap};
use std::future::Future;

use crate::config::BackendKind;

pub mod cheaperinference;
pub mod openrouter;

/// Entrada normalizada del catálogo de un proveedor (D1). Los precios van en
/// **USD por millón de tokens**.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderModel {
    /// Identificador del modelo en el proveedor (p. ej. `deepseek-v3.1`).
    pub id: String,
    /// Longitud de contexto declarada, si se conoce.
    pub context_length: Option<u32>,
    /// El modelo soporta llamadas a herramientas (`tool-use` en CI, `tools` +
    /// `tool_choice` en OpenRouter).
    pub tool_use: bool,
    /// El modelo soporta streaming (`capabilities.streaming` en CI).
    pub streaming: bool,
    /// El modelo es gratuito (`is_free` en CI; precios `0` en OpenRouter).
    pub is_free: bool,
    /// Precio efectivo de entrada en USD/1M (NO el de lista con descuento).
    pub input_price_per_m: f64,
    /// Precio efectivo de salida en USD/1M (NO el de lista con descuento).
    pub output_price_per_m: f64,
}

/// Proveedor de modelos (D1): obtención normalizada del catálogo.
///
/// RPITIT nativo (Rust ≥ 1.75, edition 2024): evita la dependencia
/// `async-trait` y declara el futuro `Send` explícitamente, de modo que las
/// implementaciones puedan `.await`-arse dentro de handlers de axum. El trait
/// no necesita object safety (no hay `dyn Provider` en el gateway; los
/// proveedores son tipos concretos con config propia).
pub trait Provider: Send + Sync {
    /// Nombre estable del proveedor, tal y como aparece en el atributo
    /// `provider` de las métricas (D4).
    fn name(&self) -> &'static str;

    /// Descarga y normaliza el catálogo del proveedor.
    ///
    /// # Errors
    /// Devuelve [`crate::discovery::DiscoveryError`] en fallo de transporte,
    /// status no exitoso o cuerpo no decodificable.
    fn fetch_catalog(
        &self,
    ) -> impl Future<Output = Result<Vec<ProviderModel>, crate::discovery::DiscoveryError>> + Send;
}

/// Nombre del proveedor de un backend, tal y como aparece en el atributo
/// `provider` de las métricas (D4): `static`, `openrouter` o
/// `cheaperinference`.
pub fn provider_name(kind: BackendKind) -> &'static str {
    match kind {
        BackendKind::Static => "static",
        BackendKind::OpenrouterFree | BackendKind::OpenrouterPaid => "openrouter",
        BackendKind::CheaperInference => "cheaperinference",
    }
}

/// Identidad canónica de un modelo (D2): OpenRouter pierde `vendor/` y `:tag`,
/// CheaperInference usa el id tal cual, y todo se compara en minúsculas. Con
/// `aliases`, el slug cualificado `"<proveedor>:<id>"` presente en la tabla
/// (con el id **sin** canonicalizar, tal y como lo declara la config) se mapea
/// a su identidad canónica declarada.
pub fn canonical_id(kind: BackendKind, id: &str, aliases: Option<&AliasTable>) -> String {
    if let Some(table) = aliases
        && let Some(canonical) = table.get(&qualified_slug(kind, id))
    {
        return canonical.to_owned();
    }
    natural_canonical(kind, id)
}

/// Slug cualificado de un modelo: `"<proveedor>:<id>"`, con el id tal y como
/// lo declara la config (sin canonicalizar): así la tabla agrupa el nombre
/// nativo del proveedor, p. ej. `openrouter:deepseek/deepseek-chat-v3.1`.
fn qualified_slug(kind: BackendKind, id: &str) -> String {
    format!("{}:{}", provider_name(kind), id.trim())
}

/// Canonicalización natural sin aliases (D2): trim + minúsculas y, en
/// OpenRouter, pérdida del prefijo `vendor/` y del sufijo `:tag`.
fn natural_canonical(kind: BackendKind, id: &str) -> String {
    let trimmed = id.trim();
    let base = match kind {
        BackendKind::OpenrouterFree | BackendKind::OpenrouterPaid => {
            // `vendor/model:tag` → sin tag y sin vendor. `split_once` porque el
            // tag es el primer `:` del id (convención de OpenRouter).
            let without_tag = trimmed.split_once(':').map_or(trimmed, |(base, _)| base);
            without_tag
                .rsplit_once('/')
                .map_or(without_tag, |(_, model)| model)
        }
        BackendKind::Static | BackendKind::CheaperInference => trimmed,
    };
    base.to_lowercase()
}

/// Tabla opcional `model_aliases` (D2): mapa de slug cualificado
/// `"<proveedor>:<slug>"` → identidad canónica. Se construye en el arranque
/// desde la config y nunca permite un slug en dos entradas.
#[derive(Debug, Default, Clone)]
pub struct AliasTable {
    mapping: HashMap<String, String>,
}

impl AliasTable {
    /// Identidad canónica declarada para un slug cualificado, si la hay.
    fn get(&self, slug: &str) -> Option<&str> {
        self.mapping.get(slug).map(String::as_str)
    }
}

/// Error de validación de `model_aliases`: un slug aparece en dos identidades.
#[derive(Debug, thiserror::Error)]
#[error(
    "config: model_aliases: el slug '{slug}' aparece en '{canonical_a}' y '{canonical_b}'; cada slug solo puede declararse en una entrada"
)]
pub struct AliasError {
    /// Slug duplicado, cualificado con proveedor.
    pub slug: String,
    /// Primera identidad canónica que lo declara.
    pub canonical_a: String,
    /// Segunda identidad canónica que lo declara.
    pub canonical_b: String,
}

/// Construye la tabla de aliases desde la config (mapa
/// `<identidad_canónica> → [<proveedor>:<slug>]`), rechazando un slug
/// declarado en dos entradas (D2).
///
/// # Errors
/// Devuelve [`AliasError`] si un mismo slug cualificado aparece en dos
/// identidades canónicas distintas.
pub fn build_alias_table(aliases: &HashMap<String, Vec<String>>) -> Result<AliasTable, AliasError> {
    let mut table = AliasTable::default();
    // Orden determinista por identidad canónica: el error de duplicado
    // (`canonical_a`/`canonical_b`) no puede depender del orden de iteración
    // del `HashMap` de la config.
    let ordered = aliases.iter().collect::<BTreeMap<&String, &Vec<String>>>();
    for (canonical, slugs) in ordered {
        for slug in slugs {
            if let Some(first) = table.mapping.get(slug) {
                return Err(AliasError {
                    slug: slug.clone(),
                    canonical_a: first.clone(),
                    canonical_b: canonical.clone(),
                });
            }
            table.mapping.insert(slug.clone(), canonical.clone());
        }
    }
    Ok(table)
}

/// Candidato de entrada al arbitraje de precio (D3), ya con su identidad
/// canónica asignada por el llamante (`expand_backends`).
#[derive(Debug, Clone)]
pub struct ArbitrationCandidate {
    /// Identidad canónica del modelo.
    pub canonical: String,
    /// Nombre del proveedor ([`provider_name`]).
    pub provider: &'static str,
    /// Identificador del modelo en el proveedor.
    pub model_id: String,
    /// Modelo gratuito (siempre primero de su grupo).
    pub is_free: bool,
    /// Precio efectivo de entrada en USD/1M.
    pub input_price_per_m: f64,
    /// Precio efectivo de salida en USD/1M.
    pub output_price_per_m: f64,
    /// Posición del backend de origen en la config (desempate estable).
    pub config_order: usize,
    /// `false` si un gate (p. ej. cuota free cerrada) lo excluye.
    pub available: bool,
}

impl ArbitrationCandidate {
    /// Precio de comparación del arbitraje: el `blend` del ledger,
    /// `0.75·pin + 0.25·pout` (las mismas ponderaciones de
    /// `classify::blend_price` y de los eventos `gateway_catalog`).
    fn blend(&self) -> f64 {
        crate::classify::PROMPT_WEIGHT * self.input_price_per_m
            + crate::classify::COMPLETION_WEIGHT * self.output_price_per_m
    }
}

/// Arbitraje de precio (D3): agrupa los candidatos por identidad canónica,
/// ordena cada grupo por precio (blend del ledger ascendente, `is_free`
/// primero, desempate por orden de config) y devuelve los grupos en la posición
/// del primer candidato del orden de expansión original (failover estable entre
/// grupos). Los candidatos no disponibles no participan.
///
/// El ordenamiento es estable: a igualdad de grupo, precio y orden de config
/// (p. ej. varios modelos del mismo backend) se conserva el orden de entrada.
pub fn arbitrate(candidates: Vec<ArbitrationCandidate>) -> Vec<ArbitrationCandidate> {
    // Posición del grupo de cada identidad canónica: la del primer candidato
    // disponible que la declara, en orden de expansión.
    let mut group_positions: HashMap<String, usize> = HashMap::new();
    let mut available: Vec<ArbitrationCandidate> = candidates
        .into_iter()
        .filter(|candidate| candidate.available)
        .collect();
    let mut next_group = 0usize;
    for candidate in &available {
        if let std::collections::hash_map::Entry::Vacant(entry) =
            group_positions.entry(candidate.canonical.clone())
        {
            entry.insert(next_group);
            next_group += 1;
        }
    }

    // Clave de orden: (posición del grupo, free primero, blend asc, orden de
    // config asc). `sort_by` es estable: los empates restantes (mismo grupo y
    // backend, mismo precio) conservan el orden de expansión.
    available.sort_by(|a, b| {
        let group_a = group_positions[&a.canonical];
        let group_b = group_positions[&b.canonical];
        group_a
            .cmp(&group_b)
            .then_with(|| b.is_free.cmp(&a.is_free))
            .then_with(|| a.blend().total_cmp(&b.blend()))
            .then_with(|| a.config_order.cmp(&b.config_order))
    });
    available
}
