//! Clasificación de modelos free por perfil (`architect` / `code` / `writer`).
//!
//! A partir del catálogo ya filtrado a modelos elegibles, [`classify`] deriva
//! una lista **ordenada** de identificadores por perfil aplicando una heurística
//! sobre `id`/`name`/`description`/`context_length`, con soporte de `min_context`
//! y de reclasificaciones manuales (`exclude`/`include`).

use std::collections::HashSet;

use serde_json::Value;

use crate::config::{ClassifyOverrides, Profile};
use crate::discovery::{ModelEntry, Pricing, supports_tool_calling};

/// Contexto de clasificación: perfil, filtros y procedencia del catálogo.
///
/// `base_url` solo interviene en la trazabilidad del aviso de `include`
/// ignorado; no afecta a la elegibilidad ni al orden.
#[derive(Debug, Clone, Copy)]
pub struct ClassifyContext<'a> {
    /// Perfil de uso al que se clasifica el catálogo.
    pub profile: Profile,
    /// Contexto mínimo (en tokens) exigido a los modelos elegibles.
    pub min_context: Option<u32>,
    /// Reclasificaciones manuales (`exclude`/`include`).
    pub overrides: Option<&'a ClassifyOverrides>,
    /// `base_url` de la que procede el catálogo, usada en los avisos.
    pub base_url: &'a str,
}

impl<'a> ClassifyContext<'a> {
    /// Construye el contexto de clasificación.
    pub const fn new(
        profile: Profile,
        min_context: Option<u32>,
        overrides: Option<&'a ClassifyOverrides>,
        base_url: &'a str,
    ) -> Self {
        Self {
            profile,
            min_context,
            overrides,
            base_url,
        }
    }
}

/// Clasifica `models` según el `context` y devuelve los identificadores ordenados.
///
/// Orden: por *tier* de preferencia del perfil (ascendente), y dentro de cada
/// tier por `context_length` descendente y, a igualdad, por `id` ascendente.
/// Los modelos con `context_length` inferior a `min_context` se descartan. Los
/// `include` de `overrides` se anteponen en su orden; los `exclude` se eliminan.
///
/// Cada `include` no elegible (ausente del catálogo, filtrado por `min_context`
/// o excluido por `exclude`) se descarta y emite un aviso con el modelo, el
/// perfil y la `base_url`, sin alterar la lista resultante.
pub fn classify(models: &[ModelEntry], context: ClassifyContext<'_>) -> Vec<String> {
    let excluded = excluded_ids(context.overrides);

    let mut scored: Vec<(u8, u32, &str)> = models
        .iter()
        .filter(|model| is_eligible(model, context.min_context, &excluded))
        .map(|model| {
            let haystack = haystack(model);
            (
                tier(context.profile, &haystack),
                model.context_length.unwrap_or(0),
                model.id.as_str(),
            )
        })
        .collect();

    scored.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(b.2)));

    let mut ordered: Vec<String> = Vec::new();
    if let Some(overrides) = context.overrides {
        for id in ignored_includes(models, context.min_context, Some(overrides)) {
            tracing::warn!(
                model = %id,
                profile = %context.profile.label(),
                base_url = %context.base_url,
                "include ignorado: modelo no elegible"
            );
        }
        for include in &overrides.include {
            if scored.iter().any(|(_, _, id)| *id == include.as_str())
                && !ordered.iter().any(|id| id == include)
            {
                ordered.push(include.clone());
            }
        }
    }
    for (_, _, id) in scored {
        if !ordered.iter().any(|existing| existing == id) {
            ordered.push(id.to_owned());
        }
    }

    ordered
}

/// Contexto de clasificación de un backend de pago (`openrouter_paid`).
///
/// La curación decide el `quality_gate` y el orden lo decide el precio blend.
/// Los patrones `allow` quedaron deprecados: se acepta en config pero se ignora
/// con aviso de log, y la elegibilidad ahora la gestiona `quality_gate`.
#[derive(Debug, Clone, Copy)]
pub struct PaidContext<'a> {
    /// Contexto mínimo (en tokens) exigido a los modelos elegibles.
    pub min_context: Option<u32>,
    /// Configuración del gate de calidad para filtrar por índice y techo de blend.
    pub quality_gate: &'a crate::config::QualityGate,
    /// Reclasificaciones manuales (`exclude`/`include`).
    pub overrides: Option<&'a crate::config::ClassifyOverrides>,
    /// Markup de coste efectivo del backend (solo selección/routing).
    pub cost_markup: f64,
}

impl<'a> PaidContext<'a> {
    /// Construye el contexto de clasificación de pago.
    pub const fn new(
        min_context: Option<u32>,
        quality_gate: &'a crate::config::QualityGate,
        overrides: Option<&'a crate::config::ClassifyOverrides>,
    ) -> Self {
        Self {
            min_context,
            quality_gate,
            overrides,
            cost_markup: 0.0,
        }
    }

    /// Construye el contexto de clasificación de pago con markup explícito.
    pub const fn with_cost_markup(
        min_context: Option<u32>,
        quality_gate: &'a crate::config::QualityGate,
        overrides: Option<&'a crate::config::ClassifyOverrides>,
        cost_markup: f64,
    ) -> Self {
        Self {
            min_context,
            quality_gate,
            overrides,
            cost_markup,
        }
    }
}

/// `true` si `model_id` coincide con alguno de los patrones de `allow`.
///
/// El comodín `*` coincide con cero o más caracteres; el resto de caracteres se
/// comparan literalmente. Una lista vacía no coincide con nada.
pub fn matches_allow(model_id: &str, allow: &[String]) -> bool {
    allow.iter().any(|pattern| glob_matches(pattern, model_id))
}

/// Coincidencia glob con `*` (cero o más caracteres) sobre el identificador.
///
/// Dos punteros con retroceso al último `*` visto: sin asignaciones por carácter
/// y sin expresiones regulares.
pub(crate) fn glob_matches(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    let mut last_star: Option<usize> = None;
    let mut resume = 0;

    while t < text.len() {
        if p < pattern.len() && pattern[p] == '*' {
            last_star = Some(p);
            resume = t;
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some(star) = last_star {
            p = star + 1;
            resume += 1;
            t = resume;
        } else {
            return false;
        }
    }

    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

/// Peso del precio de prompt en el `blend` (ver [`blend_price`]).
pub(crate) const PROMPT_WEIGHT: f64 = 0.75;
/// Peso del precio de completion en el `blend`.
pub(crate) const COMPLETION_WEIGHT: f64 = 0.25;

/// Precio de referencia de un modelo: `blend = 0.75 · prompt + 0.25 · completion`.
///
/// Un precio ausente o no numérico cuenta como `0`, igual que en el catálogo: un
/// modelo sin precios obtiene `blend = 0` y queda fuera de la elegibilidad por la
/// regla de precio estrictamente positivo.
pub fn blend_price(pricing: &Pricing) -> f64 {
    PROMPT_WEIGHT * price_value(pricing.prompt.as_ref())
        + COMPLETION_WEIGHT * price_value(pricing.completion.as_ref())
}

/// Blend efectivo de selección: blend crudo escalado por el sobrecoste del
/// proveedor. Solo para comparar candidatos; nunca para billing.
pub fn effective_blend_price(pricing: &Pricing, cost_markup: f64) -> f64 {
    blend_price(pricing) * (1.0 + cost_markup)
}

/// Parsea el precio de un campo del catálogo (`0` si falta o no es numérico).
fn price_value(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number.as_f64().unwrap_or(0.0),
        Some(Value::String(text)) => text.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Motivo de decisión del gate de calidad paid, usado como label `reason` en métricas.
///
/// Los valores son el contrato de observabilidad del gate (spec + métricas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaidGateReason {
    /// Admisible (pasó el gate sin bypass ni relajación especial).
    Eligible,
    /// Índice `coding_agent_index` por debajo del suelo efectivo.
    QualityIndex,
    /// Blend efectivo por encima del techo efectivo.
    BlendCap,
    /// Sin `coding_agent_index` y `exclude_unscored: true` (sin bypass).
    Unscored,
    /// Admitido por bypass (exime idx/unscored; el blend ya pasó).
    QualityGateBypass,
    /// Admitido por relajación de la escalera anti-desierto.
    QualityGateRelaxed,
    /// Excluido por `discovery.overrides.exclude` (precedencia máxima).
    ExcludeOverride,
}

impl PaidGateReason {
    /// Etiqueta estable para métricas/logs.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Eligible => "eligible",
            Self::QualityIndex => "quality_index",
            Self::BlendCap => "blend_cap",
            Self::Unscored => "unscored",
            Self::QualityGateBypass => "quality_gate_bypass",
            Self::QualityGateRelaxed => "quality_gate_relaxed",
            Self::ExcludeOverride => "exclude_override",
        }
    }

    /// `true` si el modelo queda excluido por el gate.
    pub const fn is_exclusion(self) -> bool {
        matches!(
            self,
            Self::QualityIndex | Self::BlendCap | Self::Unscored | Self::ExcludeOverride
        )
    }
}

/// Decisión del gate para un modelo evaluado.
#[derive(Debug, Clone, PartialEq)]
pub struct PaidGateDecision {
    /// Identificador del modelo.
    pub model_id: String,
    /// Motivo de la decisión.
    pub reason: PaidGateReason,
}

/// Resultado detallado de `classify_paid`: orden final + decisiones por modelo.
#[derive(Debug, Clone)]
pub struct PaidGateOutcome {
    /// Identificadores ordenados (blend asc, ctx desc, id asc).
    pub ordered: Vec<String>,
    /// Decisiones por modelo (excluidos por override + evaluados por gate).
    pub decisions: Vec<PaidGateDecision>,
    /// `true` si el gate quedó inactivo por ausencia total de puntuaciones.
    pub gate_inactive: bool,
    /// Paso de escalera aplicado (0 = sin relajación). 1/2/3 = relajado.
    pub ladder_step: u8,
}

/// Umbrales efectivos del gate de calidad, calculados a partir del P25 del
/// catálogo (población regular puntuada) y acotados por los absolutos de config.
///
/// Se cachean en el caller (p. ej. `Registry`) con `std::time::Instant` para
/// respetar `quality_gate.recompute_interval_ms`: los umbrales se mantienen
/// estables entre recálculos aunque el catálogo cambie (spec: "entre recalculos
/// los umbrales son estables").
/// `gate_active` es `false` cuando no hay ningún candidato regular puntado en la
/// población (degradación: gate inactivo).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GateThresholds {
    /// `true` si existe al menos un índice puntuado en la población regular.
    pub gate_active: bool,
    /// Suelo efectivo de índice = clamp(P25(idx), min_absolute, max_absolute).
    pub index_floor: u8,
    /// Techo efectivo de blend = clamp(P25(blend efectivo), min_absolute, max_absolute).
    pub blend_ceiling: f64,
}

/// Calcula los umbrales efectivos del gate a partir del catálogo y el contexto.
///
/// Población: candidatos estructuralmente elegibles que son REGULARES (excluye
/// `:free`/`:batch`/`:tee`/`~`) y tienen `coding_agent_index`. La misma
/// población se usa para índice y blend (spec). Pura: sin efectos secundarios,
/// sin reloj; el caller decide cuándo reutilizar el resultado (caché + TTL).
pub fn compute_gate_thresholds(models: &[ModelEntry], context: PaidContext<'_>) -> GateThresholds {
    let quality_gate = context.quality_gate;
    let overrides = context.overrides;
    let cost_markup = context.cost_markup;
    let min_context = context.min_context;

    let mut regular_indices: Vec<u8> = Vec::new();
    let mut regular_blends: Vec<f64> = Vec::new();
    for model in models {
        if !is_paid_structurally_eligible(model, min_context, overrides) {
            continue;
        }
        if is_regular_for_p25(&model.id)
            && let Some(idx) = model.coding_agent_index()
        {
            regular_indices.push(idx);
            let raw = model.pricing.as_ref().map_or(0.0, blend_price);
            regular_blends.push(raw * (1.0 + cost_markup));
        }
    }
    regular_indices.sort_unstable();
    regular_blends.sort_by(f64::total_cmp);
    let gate_active = !regular_indices.is_empty();
    if !gate_active {
        return GateThresholds {
            gate_active: false,
            index_floor: quality_gate.index.min_absolute,
            blend_ceiling: quality_gate.blend.max_absolute,
        };
    }
    let p25_idx = percentile25(&regular_indices);
    let index_floor = p25_idx.clamp(
        quality_gate.index.min_absolute,
        quality_gate.index.max_absolute,
    );
    let p25_blend = percentile25_f64(&regular_blends);
    let blend_ceiling = p25_blend.clamp(
        quality_gate.blend.min_absolute,
        quality_gate.blend.max_absolute,
    );
    GateThresholds {
        gate_active,
        index_floor,
        blend_ceiling,
    }
}

/// Clasifica `models` como candidatos de pago según el `context`.
///
/// Elegibilidad base (todos los candidatos): precio>0, tools+tool_choice, `min_context`,
/// sin `:batch`, sin `~` en el id, y NO en `overrides.exclude` (`exclude_override` vence
/// a bypass y a todo el resto).
///
/// Gate de calidad (`quality_gate`):
/// - P25 sobre índices `coding_agent_index` de candidatos puntuados REGULARES
///   (excluye `:free`/`:batch`/`:tee`/`~`).
/// - Techo de blend = clamp(P25 de blends efectivos de esa misma población,
///   `blend.min_absolute`, `blend.max_absolute`) (misma población que el P25 de idx).
/// - `exclude_unscored` (default true): sin índice => fuera (`unscored`), salvo
///   bypass por glob en `quality_gate.bypass` (`quality_gate_bypass`). El bypass
///   exime de idx+unscored, PERO el techo de blend SIEMPRE aplica.
/// - Índice fuera de `[min_absolute, max_absolute]` => fuera (`quality_index`).
/// - Blend efectivo (`0.75*prompt + 0.25*completion`, con `cost_markup`) por encima
///   del techo efectivo => fuera (`blend_cap`).
/// - Escalera anti-desierto si el pool queda vacío: ① suelo->min_absolute ② techo->max_absolute
///   ③ admitir sin-puntuar más barato. Nunca vacía si hay candidatos estructurales.
/// - Degradación: catálogo sin NINGÚN `coding_agent_index` => gate inactivo (no filtra
///   por idx/unscored ni por blend; pasa todo lo estructuralmente elegible).
///
/// Orden final: blend asc, desempate ctx desc, id asc.
pub fn classify_paid(models: &[ModelEntry], context: PaidContext<'_>) -> Vec<String> {
    classify_paid_detailed(models, context, None).ordered
}

/// Versión detallada de [`classify_paid`] que expone las decisiones por modelo
/// para métricas de exclusión (`reason`) y observabilidad del gate.
///
/// `thresholds`: umbrales precomputados (`index_floor`, `blend_ceiling`) y
/// `gate_active`. Si es `None`, se computan a partir del catálogo actual
/// (comportamiento original, puro). Si es `Some`, se reutilizan TAL CUAL —
/// incluso cuando `gate_active` es `false` — para que el caller pueda cachearlos
/// y mantenerlos estables entre recálculos (`recompute_interval_ms`, spec).
pub fn classify_paid_detailed(
    models: &[ModelEntry],
    context: PaidContext<'_>,
    thresholds: Option<GateThresholds>,
) -> PaidGateOutcome {
    let quality_gate = context.quality_gate;
    let overrides = context.overrides;
    let cost_markup = context.cost_markup;
    let min_context = context.min_context;

    let mut decisions: Vec<PaidGateDecision> = Vec::new();

    // Exclude-override tiene precedencia máxima: se registra aunque no pase el filtro estructural.
    for model in models {
        if is_excluded_override(model, overrides) {
            decisions.push(PaidGateDecision {
                model_id: model.id.clone(),
                reason: PaidGateReason::ExcludeOverride,
            });
        }
    }

    // Base structural eligibility (exclude_override already handled above).
    let base: Vec<&ModelEntry> = models
        .iter()
        .filter(|model| is_paid_structurally_eligible(model, min_context, overrides))
        .collect();

    if base.is_empty() {
        return PaidGateOutcome {
            ordered: Vec::new(),
            decisions,
            gate_inactive: false,
            ladder_step: 0,
        };
    }

    // Resolve thresholds: precomputed (stable cache) or computed from current catalog.
    let th = thresholds.unwrap_or_else(|| compute_gate_thresholds(models, context));
    if !th.gate_active {
        // Gate inactivo (sin puntuaciones en la población): no filtra por idx/blend
        // ni aplica escalera/relajación. Devuelve todos los estructuralmente elegibles.
        return PaidGateOutcome {
            ordered: sort_by_blend(base, cost_markup),
            decisions,
            gate_inactive: true,
            ladder_step: 0,
        };
    }
    let index_floor = th.index_floor;
    let blend_ceiling = th.blend_ceiling;

    // Apply gate with anti-desert ladder.
    let (admitted, ladder_step) = apply_gate_with_ladder_detailed(
        &base,
        quality_gate,
        cost_markup,
        index_floor,
        blend_ceiling,
    );

    // Record decisions for structurally-eligible models based on the final applied step.
    // StepNone (último recurso): admite TODOS los estructuralmente elegibles, así que
    // ninguno queda "excluido" por el gate; no se emiten quality_index/blend_cap/unscored
    // para ellos (solo cuentan exclusiones reales). Los exclude_override ya se registraron
    // arriba (y no están en `base`).
    if ladder_step != LadderStep::StepNone {
        let (final_floor, final_ceiling, admit_unscored) =
            ladder_params(quality_gate, index_floor, blend_ceiling, ladder_step);
        for model in &base {
            let reason = gate_reason_for_model(
                model,
                quality_gate,
                cost_markup,
                final_floor,
                final_ceiling,
                admit_unscored,
                ladder_step,
            );
            // Solo registramos motivos señalados (exclusiones, bypass, relajación).
            // Los elegibles "normales" no generan ruido de cardinalidad.
            if reason != PaidGateReason::Eligible {
                decisions.push(PaidGateDecision {
                    model_id: model.id.clone(),
                    reason,
                });
            }
        }
    }

    PaidGateOutcome {
        ordered: sort_by_blend(admitted, cost_markup),
        decisions,
        gate_inactive: false,
        ladder_step: match ladder_step {
            LadderStep::Step0 => 0,
            LadderStep::Step1 => 1,
            LadderStep::Step2 => 2,
            LadderStep::Step3 => 3,
            LadderStep::StepNone => 4,
        },
    }
}

fn is_excluded_override(model: &ModelEntry, overrides: Option<&ClassifyOverrides>) -> bool {
    overrides.is_some_and(|o| {
        o.exclude
            .iter()
            .any(|pat| glob_matches(pat, &model.id) || model.id == *pat)
    })
}

fn is_regular_for_p25(id: &str) -> bool {
    !id.ends_with(":free") && !id.ends_with(":batch") && !id.ends_with(":tee") && !id.contains('~')
}

fn percentile25(sorted: &[u8]) -> u8 {
    if sorted.is_empty() {
        return 0;
    }
    // P25: index = floor(0.25 * (n-1)) (nearest-rank style, stable enough for this use)
    let idx = ((sorted.len() - 1) as f64 * 0.25).floor() as usize;
    sorted[idx]
}

/// P25 para blends (f64) sobre la misma población que el índice.
/// Devuelve 0.0 si no hay muestras.
fn percentile25_f64(sorted: &[f64]) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * 0.25).floor() as usize;
    sorted[idx]
}

/// Resultado del ladder de gate de pago (qué paso se aplicó).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LadderStep {
    Step0,    // Full gate (no relajación)
    Step1,    // Suelo relajado a min_absolute
    Step2,    // Techo relajado a max_absolute
    Step3,    // Admitir sin-puntuar más barato
    StepNone, // Sin gate activo (inactivo)
}

/// Aplica la escalera anti-desierto y devuelve (admitidos, step).
///
/// A diferencia del `apply_gate_with_ladder` original, esta versión usa los
/// umbrales `index_floor` y `blend_ceiling` ya computados (clamp sobre P25),
/// y registra el paso aplicado para que el caller pueda informar `reason`.
///
/// Secuencia de relajación (cuando el gate deja el pool vacío pero hay candidatos
/// estructuralmente elegibles):
///   0 — **Full gate**: candidatos con idx≥suelo y blend≤techo. Sin relajación.
///   1 — **Suelo relajado**: idx≥`index.min_absolute` (antes P25-clamp). blend igual.
///   2 — **Techo relajado**: blend≤`blend.max_absolute` (antes P25-clamp). idx igual.
///   3 — **Admitir sin-puntuario**: todos los unscored que cumplan blend≤techo.
///      El más barato se elige primero por el orden final (blend asc). No selecciona
///      “el más barato” único; admiten a todos los elegibles que pasan el cap.
///   4 — **StepNone**: último recurso. Devuelve **todos** los candidatos
///      estructuralmente elegibles. Nunca vacía el pool si base no está vacía.
///      Estos modelos NO generan razones de exclusión en métricas (son admisibles,
///      no fueron excluidos por el gate). Sólo `exclude_override` se registra aparte.
fn apply_gate_with_ladder_detailed<'a>(
    base: &[&'a ModelEntry],
    quality_gate: &crate::config::QualityGate,
    cost_markup: f64,
    index_floor: u8,
    blend_ceiling: f64,
) -> (Vec<&'a ModelEntry>, LadderStep) {
    // Ladder step 0: full gate (floor=index_floor, ceiling=blend_ceiling)
    let step0 = filter_gate(
        base,
        quality_gate,
        cost_markup,
        index_floor,
        blend_ceiling,
        false,
    );
    if !step0.is_empty() {
        return (step0, LadderStep::Step0);
    }
    // Step 1: floor -> min_absolute
    let step1 = filter_gate(
        base,
        quality_gate,
        cost_markup,
        quality_gate.index.min_absolute,
        blend_ceiling,
        false,
    );
    if !step1.is_empty() {
        return (step1, LadderStep::Step1);
    }
    // Step 2: ceiling -> max_absolute
    let step2 = filter_gate(
        base,
        quality_gate,
        cost_markup,
        quality_gate.index.min_absolute,
        quality_gate.blend.max_absolute,
        false,
    );
    if !step2.is_empty() {
        return (step2, LadderStep::Step2);
    }
    // Step 3: admit unscored cheapest (structurally eligible) — subject to blend cap
    let step3 = filter_gate(
        base,
        quality_gate,
        cost_markup,
        quality_gate.index.min_absolute,
        quality_gate.blend.max_absolute,
        true,
    );
    if !step3.is_empty() {
        return (step3, LadderStep::Step3);
    }
    // Absolute last resort: return structurally eligible (never empty if base not empty).
    (base.to_vec(), LadderStep::StepNone)
}

/// Parámetros finales del gate según el paso de escalera aplicado.
///
/// Devuelve (effective_floor, effective_ceiling, admit_unscored_flag) que el
/// caller usa para etiquetar razones por modelo.
fn ladder_params(
    quality_gate: &crate::config::QualityGate,
    index_floor: u8,
    blend_ceiling: f64,
    ladder_step: LadderStep,
) -> (u8, f64, bool) {
    // El tercer valor es `admit_unscored_by_ladder`: solo true en Step3, donde la
    // escalera admite explícitamente los modelos sin índice. En el resto de pasos
    // la exclusión por "unscored" la decide `quality_gate.exclude_unscored` dentro
    // de `gate_reason_for_model` (no debe forzarse aquí, o se etiquetan como
    // elegibles modelos que el filtro realmente excluyó).
    match ladder_step {
        LadderStep::Step0 => (index_floor, blend_ceiling, false),
        LadderStep::Step1 => (quality_gate.index.min_absolute, blend_ceiling, false),
        LadderStep::Step2 => (
            quality_gate.index.min_absolute,
            quality_gate.blend.max_absolute,
            false,
        ),
        LadderStep::Step3 => (
            quality_gate.index.min_absolute,
            quality_gate.blend.max_absolute,
            true,
        ),
        LadderStep::StepNone => (index_floor, blend_ceiling, false),
    }
}

/// Motivo de decisión del gate para un modelo individual.
///
/// Se usa después de haber determinado los parámetros finales (floor/ceiling/admit_unscored)
/// y el paso de escalera. Solo devuelve razones "no elegible" o bypass/relaxed;
/// si el modelo es admisible ordinario se devuelve `Eligible`.
fn gate_reason_for_model(
    model: &ModelEntry,
    quality_gate: &crate::config::QualityGate,
    cost_markup: f64,
    final_floor: u8,
    final_ceiling: f64,
    admit_unscored: bool,
    ladder_step: LadderStep,
) -> PaidGateReason {
    let bypass = is_bypass(&model.id, quality_gate);
    let idx = model.coding_agent_index();
    // Exclude-override already handled before calling this; assume not overridden.

    // Si hay bypass: exime idx+unscored pero blend cap SIEMPRE aplica.
    if bypass {
        // blend siempre se chequea
        let raw = model.pricing.as_ref().map_or(0.0, blend_price);
        let effective = raw * (1.0 + cost_markup);
        if effective > final_ceiling {
            return PaidGateReason::BlendCap;
        }
        // blend OK, bypass exime idx y unscored
        return PaidGateReason::QualityGateBypass;
    }

    // Sin bypass: lógica normal
    if idx.is_none() {
        if admit_unscored {
            // Step 3 o exclude_unscored=false: admitir si blend OK
            let raw = model.pricing.as_ref().map_or(0.0, blend_price);
            let effective = raw * (1.0 + cost_markup);
            if effective > final_ceiling {
                return PaidGateReason::BlendCap;
            }
            return PaidGateReason::Eligible;
        }
        if quality_gate.exclude_unscored {
            return PaidGateReason::Unscored;
        }
        // exclude_unscored=false y no index: admitir si blend OK (cae aquí)
        let raw = model.pricing.as_ref().map_or(0.0, blend_price);
        let effective = raw * (1.0 + cost_markup);
        if effective > final_ceiling {
            return PaidGateReason::BlendCap;
        }
        if !matches!(ladder_step, LadderStep::Step0) {
            return PaidGateReason::QualityGateRelaxed;
        }
        return PaidGateReason::Eligible;
    }

    // Scored: índice presente
    if !index_ok(idx.unwrap(), final_floor) {
        return PaidGateReason::QualityIndex;
    }
    // blend cap siempre aplica (incluso bypass)
    let raw = model.pricing.as_ref().map_or(0.0, blend_price);
    let effective = raw * (1.0 + cost_markup);
    if effective > final_ceiling {
        return PaidGateReason::BlendCap;
    }
    PaidGateReason::Eligible
}

fn is_paid_structurally_eligible(
    model: &ModelEntry,
    min_context: Option<u32>,
    overrides: Option<&ClassifyOverrides>,
) -> bool {
    if is_excluded_override(model, overrides) {
        return false;
    }
    if !has_paid_pricing(model) {
        return false;
    }
    if model.id.ends_with(":batch") {
        return false;
    }
    if model.id.contains('~') {
        return false;
    }
    if !supports_tool_calling(model) {
        return false;
    }
    if min_context.is_some_and(|min| model.context_length.unwrap_or(0) < min) {
        return false;
    }
    true
}

fn is_bypass(model_id: &str, quality_gate: &crate::config::QualityGate) -> bool {
    quality_gate
        .bypass
        .iter()
        .any(|pat| glob_matches(pat, model_id) || model_id == pat)
}

fn blend_ok(model: &ModelEntry, cost_markup: f64, blend_ceiling: f64) -> bool {
    let raw = model.pricing.as_ref().map_or(0.0, blend_price);
    let effective = raw * (1.0 + cost_markup);
    effective <= blend_ceiling
}

fn index_ok(index: u8, floor: u8) -> bool {
    index >= floor
}

fn filter_gate<'a>(
    base: &[&'a ModelEntry],
    quality_gate: &crate::config::QualityGate,
    cost_markup: f64,
    index_floor: u8,
    blend_ceiling: f64,
    admit_unscored: bool,
) -> Vec<&'a ModelEntry> {
    base.iter()
        .copied()
        .filter(|model| {
            let bypass = is_bypass(&model.id, quality_gate);
            let idx = model.coding_agent_index();
            // Unscored handling
            if idx.is_none() {
                if bypass {
                    // bypass exempts idx+unscored but blend cap ALWAYS applies
                    return blend_ok(model, cost_markup, blend_ceiling);
                }
                if admit_unscored {
                    // step 3: admit unscored cheapest, but still respect blend cap
                    return blend_ok(model, cost_markup, blend_ceiling);
                }
                if quality_gate.exclude_unscored {
                    return false;
                }
                // exclude_unscored false and no index: admit if blend ok
                return blend_ok(model, cost_markup, blend_ceiling);
            }
            // Scored
            let index = idx.unwrap();
            if !bypass && !index_ok(index, index_floor) {
                return false;
            }
            // blend cap always applies (even bypass)
            blend_ok(model, cost_markup, blend_ceiling)
        })
        .collect()
}

fn sort_by_blend(models: Vec<&ModelEntry>, cost_markup: f64) -> Vec<String> {
    let mut scored: Vec<(f64, u32, &str)> = models
        .into_iter()
        .map(|model| {
            let raw = model.pricing.as_ref().map_or(0.0, blend_price);
            (
                raw * (1.0 + cost_markup),
                model.context_length.unwrap_or(0),
                model.id.as_str(),
            )
        })
        .collect();
    scored.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(b.2)));
    scored.into_iter().map(|(_, _, id)| id.to_owned()).collect()
}

/// `true` si el modelo declara algún precio estrictamente positivo.
///
/// Es la regla que excluye el tier free: `prompt > 0` o `completion > 0`.
fn has_paid_pricing(model: &ModelEntry) -> bool {
    model.pricing.as_ref().is_some_and(|pricing| {
        price_value(pricing.prompt.as_ref()) > 0.0 || price_value(pricing.completion.as_ref()) > 0.0
    })
}

/// Identificadores excluidos por `overrides`.
fn excluded_ids(overrides: Option<&ClassifyOverrides>) -> HashSet<&str> {
    overrides
        .map(|overrides| overrides.exclude.iter().map(String::as_str).collect())
        .unwrap_or_default()
}

/// `true` si `model` es elegible: supera `min_context` y no está en `excluded`.
///
/// Predicado único compartido por la lista resultante y por el cálculo de
/// `include` ignorados, para que ambos apliquen la misma noción de elegibilidad.
fn is_eligible(model: &ModelEntry, min_context: Option<u32>, excluded: &HashSet<&str>) -> bool {
    min_context.is_none_or(|min| model.context_length.unwrap_or(0) >= min)
        && !excluded.contains(model.id.as_str())
}

/// Identificadores de `overrides.include` que no son elegibles (ausentes del
/// catálogo, filtrados por `min_context` o en `exclude`), sin duplicados y en
/// orden de primera aparición.
fn ignored_includes(
    models: &[ModelEntry],
    min_context: Option<u32>,
    overrides: Option<&ClassifyOverrides>,
) -> Vec<String> {
    let Some(overrides) = overrides else {
        return Vec::new();
    };
    let excluded = excluded_ids(Some(overrides));
    let mut ignored: Vec<String> = Vec::new();
    for include in &overrides.include {
        let eligible = models.iter().any(|model| {
            model.id.as_str() == include.as_str() && is_eligible(model, min_context, &excluded)
        });
        if !eligible && !ignored.contains(include) {
            ignored.push(include.clone());
        }
    }
    ignored
}

/// Texto sobre el que se aplica la heurística (`id`, `name` y `description`).
fn haystack(model: &ModelEntry) -> String {
    let mut text = model.id.to_lowercase();
    if let Some(name) = &model.name {
        text.push(' ');
        text.push_str(&name.to_lowercase());
    }
    if let Some(description) = &model.description {
        text.push(' ');
        text.push_str(&description.to_lowercase());
    }
    text
}

/// Tier de preferencia del modelo dentro del perfil (menor = más preferido).
fn tier(profile: Profile, haystack: &str) -> u8 {
    match profile {
        Profile::Architect => {
            if is_reasoning(haystack) {
                0
            } else if is_large_general(haystack) {
                1
            } else {
                2
            }
        }
        Profile::Code => u8::from(!is_coder(haystack)),
        Profile::Writer => u8::from(is_coder(haystack)),
    }
}

/// `true` si el texto apunta a una familia de razonamiento.
fn is_reasoning(haystack: &str) -> bool {
    const NEEDLES: [&str; 5] = ["deepseek-r1", "deepseek/r1", "reasoner", "thinking", "qwq"];
    NEEDLES.iter().any(|needle| haystack.contains(needle)) || has_o_series(haystack)
}

/// `true` si el texto contiene un token de la serie `o` de OpenAI (`o1`, `o3`…):
/// una `o` seguida de un dígito, precedida de un límite no alfanumérico.
fn has_o_series(haystack: &str) -> bool {
    let bytes = haystack.as_bytes();
    bytes.iter().enumerate().any(|(index, byte)| {
        *byte == b'o'
            && bytes.get(index + 1).is_some_and(u8::is_ascii_digit)
            && (index == 0 || !bytes[index - 1].is_ascii_alphanumeric())
    })
}

/// `true` si el texto apunta a un modelo general grande.
fn is_large_general(haystack: &str) -> bool {
    const NEEDLES: [&str; 7] = [
        "70b",
        "72b",
        "235b",
        "405b",
        "deepseek-v3",
        "deepseek/v3",
        "llama-3.3",
    ];
    NEEDLES.iter().any(|needle| haystack.contains(needle))
}

/// `true` si el texto apunta a una familia orientada a código.
fn is_coder(haystack: &str) -> bool {
    const NEEDLES: [&str; 4] = ["coder", "codestral", "devstral", "codeqwen"];
    NEEDLES.iter().any(|needle| haystack.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::{
        ClassifyContext, PaidContext, blend_price, classify, classify_paid, effective_blend_price,
        ignored_includes, matches_allow,
    };
    use crate::config::{ClassifyOverrides, Profile};
    use crate::discovery::{ModelEntry, Pricing};
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use tracing::field::{Field, Visit};
    use tracing::{Event, Level, Subscriber};
    use tracing_subscriber::layer::{Context, Layer, SubscriberExt};
    use tracing_subscriber::registry;

    /// Modelo elegible con nombre y contexto.
    fn model(id: &str, name: &str, context_length: u32) -> ModelEntry {
        ModelEntry {
            canonical_slug: None,
            id: id.to_owned(),
            name: Some(name.to_owned()),
            description: None,
            context_length: Some(context_length),
            pricing: Some(Pricing {
                prompt: Some(json!("0")),
                completion: Some(json!("0")),
            }),
            supported_parameters: Some(vec!["tools".to_owned(), "tool_choice".to_owned()]),
            benchmarks: None,
        }
    }

    /// `base_url` de procedencia usada por los tests.
    const BASE_URL: &str = "https://openrouter.ai/api/v1";

    /// Clasifica con el contexto por defecto de los tests (sin filtros).
    fn classify_with(models: &[ModelEntry], profile: Profile) -> Vec<String> {
        classify(models, ClassifyContext::new(profile, None, None, BASE_URL))
    }

    /// Clasifica aplicando solo `min_context`.
    fn classify_with_min_context(
        models: &[ModelEntry],
        profile: Profile,
        min_context: u32,
    ) -> Vec<String> {
        classify(
            models,
            ClassifyContext::new(profile, Some(min_context), None, BASE_URL),
        )
    }

    /// Clasifica aplicando solo los overrides indicados.
    fn classify_with_overrides(
        models: &[ModelEntry],
        profile: Profile,
        overrides: &ClassifyOverrides,
    ) -> Vec<String> {
        classify(
            models,
            ClassifyContext::new(profile, None, Some(overrides), BASE_URL),
        )
    }

    fn reasoning() -> ModelEntry {
        model("deepseek/deepseek-r1:free", "DeepSeek R1", 64_000)
    }
    fn large_general() -> ModelEntry {
        model(
            "meta-llama/llama-3.3-70b-instruct",
            "Llama 3.3 70B",
            131_072,
        )
    }
    fn coder() -> ModelEntry {
        model("qwen/qwen3-coder:free", "Qwen3 Coder", 262_144)
    }
    fn general() -> ModelEntry {
        model("google/gemma-2-9b-it:free", "Gemma 2 9B", 8_192)
    }

    /// Scenario: `architect` prioriza razonamiento.
    #[test]
    fn architect_prioritizes_reasoning() {
        let models = vec![general(), large_general(), reasoning()];
        let order = classify_with(&models, Profile::Architect);
        assert_eq!(order[0], "deepseek/deepseek-r1:free");
    }

    /// Scenario: `architect` cae a general grande.
    #[test]
    fn architect_falls_back_to_large_general() {
        let models = vec![general(), large_general()];
        let order = classify_with(&models, Profile::Architect);
        assert_eq!(order[0], "meta-llama/llama-3.3-70b-instruct");
    }

    /// Scenario: `code` prioriza familias coder.
    #[test]
    fn code_prioritizes_coder_families() {
        let models = vec![large_general(), coder()];
        let order = classify_with(&models, Profile::Code);
        assert_eq!(order[0], "qwen/qwen3-coder:free");
    }

    /// Scenario: `writer` prioriza instruct general frente a coder.
    #[test]
    fn writer_prioritizes_general_over_coder() {
        let models = vec![coder(), general()];
        let order = classify_with(&models, Profile::Writer);
        assert_eq!(order[0], "google/gemma-2-9b-it:free");
        assert_eq!(order[1], "qwen/qwen3-coder:free");
    }

    /// Scenario: Orden determinista por `context_length` desc y `id` asc.
    #[test]
    fn order_is_by_context_desc_then_id() {
        let models = vec![
            model("b/small:free", "small", 1_000),
            model("a/big:free", "big", 2_000),
            model("c/big:free", "big2", 2_000),
        ];
        let order = classify_with(&models, Profile::Code);
        assert_eq!(
            order,
            vec!["a/big:free", "c/big:free", "b/small:free"],
            "mayor contexto primero y, a igualdad, id ascendente"
        );
    }

    /// Scenario: `min_context` descarta modelos pequeños.
    #[test]
    fn min_context_discards_small_models() {
        let models = vec![general(), large_general()];
        for profile in [Profile::Architect, Profile::Code, Profile::Writer] {
            let order = classify_with_min_context(&models, profile, 32_768);
            assert!(
                !order.contains(&"google/gemma-2-9b-it:free".to_owned()),
                "el modelo por debajo de min_context no debe aparecer en {profile:?}: {order:?}"
            );
            assert!(
                order.contains(&"meta-llama/llama-3.3-70b-instruct".to_owned()),
                "el modelo por encima de min_context debe seguir en {profile:?}: {order:?}"
            );
        }
    }

    /// Scenario: Override manual excluye un modelo del perfil.
    #[test]
    fn override_excludes_model_from_profile() {
        let models = vec![coder(), general()];
        let overrides = ClassifyOverrides {
            exclude: vec!["qwen/qwen3-coder:free".to_owned()],
            include: vec![],
        };
        let order = classify_with_overrides(&models, Profile::Code, &overrides);
        assert!(
            !order.contains(&"qwen/qwen3-coder:free".to_owned()),
            "el modelo excluido no debe aparecer: {order:?}"
        );
    }

    /// Override `include` antepone el modelo indicado.
    #[test]
    fn override_include_pins_model_to_front() {
        let models = vec![coder(), general()];
        let include = "google/gemma-2-9b-it:free";
        let overrides = ClassifyOverrides {
            exclude: vec![],
            include: vec![include.to_owned()],
        };
        let order = classify_with_overrides(&models, Profile::Code, &overrides);
        assert_eq!(order[0], include);
        assert_eq!(
            order.iter().filter(|id| id.as_str() == include).count(),
            1,
            "el include debe aparecer exactamente una vez y no duplicarse: {order:?}"
        );
    }

    /// Overrides con `include`/`exclude` a partir de literales.
    fn overrides(include: &[&str], exclude: &[&str]) -> ClassifyOverrides {
        ClassifyOverrides {
            include: include.iter().map(|id| (*id).to_owned()).collect(),
            exclude: exclude.iter().map(|id| (*id).to_owned()).collect(),
        }
    }

    /// Un `include` presente y elegible no se ignora.
    #[test]
    fn ignored_includes_is_empty_when_include_is_eligible() {
        let models = vec![general()];
        let overrides = overrides(&["google/gemma-2-9b-it:free"], &[]);

        assert_eq!(
            ignored_includes(&models, None, Some(&overrides)),
            Vec::<String>::new()
        );
    }

    /// Un `include` ausente del catálogo se ignora una vez.
    #[test]
    fn ignored_includes_reports_model_absent_from_catalog() {
        let models = vec![general()];
        let overrides = overrides(&["missing/model:free"], &[]);

        assert_eq!(
            ignored_includes(&models, Some(32_768), Some(&overrides)),
            vec!["missing/model:free".to_owned()]
        );
    }

    /// Un `include` filtrado por `min_context` se ignora.
    #[test]
    fn ignored_includes_reports_model_filtered_by_min_context() {
        let models = vec![general()];
        let overrides = overrides(&["google/gemma-2-9b-it:free"], &[]);

        assert_eq!(
            ignored_includes(&models, Some(32_768), Some(&overrides)),
            vec!["google/gemma-2-9b-it:free".to_owned()]
        );
        assert_eq!(
            ignored_includes(&models, Some(8_192), Some(&overrides)),
            Vec::<String>::new(),
            "justo en el umbral el modelo sigue siendo elegible"
        );
    }

    /// Un `include` que también está en `exclude` se ignora (`exclude` gana,
    /// coherente con la lista resultante).
    #[test]
    fn ignored_includes_reports_model_excluded_by_override() {
        let models = vec![general()];
        let overrides = overrides(
            &["google/gemma-2-9b-it:free"],
            &["google/gemma-2-9b-it:free"],
        );

        assert_eq!(
            ignored_includes(&models, None, Some(&overrides)),
            vec!["google/gemma-2-9b-it:free".to_owned()]
        );
    }

    /// Los `include` repetidos se deduplican en el orden de primera aparición.
    #[test]
    fn ignored_includes_deduplicates_repeated_ids() {
        let models = vec![general()];
        let overrides = overrides(&["missing/model:free", "missing/model:free"], &[]);

        assert_eq!(
            ignored_includes(&models, None, Some(&overrides)),
            vec!["missing/model:free".to_owned()]
        );
    }

    /// Sin `overrides` no hay ningún `include` que ignorar.
    #[test]
    fn ignored_includes_is_empty_without_overrides() {
        let models = vec![general()];

        assert!(ignored_includes(&models, None, None).is_empty());
    }

    /// Capa mínima de `tracing` que acumula los eventos con su nivel y sus campos.
    #[derive(Clone)]
    struct CaptureLayer {
        events: Arc<Mutex<Vec<(Level, String)>>>,
    }

    impl<S: Subscriber> Layer<S> for CaptureLayer {
        fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
            let mut visitor = TextVisitor::default();
            event.record(&mut visitor);
            self.events
                .lock()
                .expect("lock captured events")
                .push((*event.metadata().level(), visitor.fields.join(" ")));
        }
    }

    /// Visitante que serializa los campos del evento como `campo=valor`.
    #[derive(Default)]
    struct TextVisitor {
        fields: Vec<String>,
    }

    impl Visit for TextVisitor {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            self.fields.push(format!("{}={value:?}", field.name()));
        }

        fn record_str(&mut self, field: &Field, value: &str) {
            self.fields.push(format!("{}={value}", field.name()));
        }
    }

    /// Subscriber *scoped* (no global) y los eventos que capture.
    struct Capture {
        events: Arc<Mutex<Vec<(Level, String)>>>,
        _guard: tracing::subscriber::DefaultGuard,
    }

    impl Capture {
        /// Campos de los eventos capturados en nivel `WARN`.
        fn warnings(&self) -> Vec<String> {
            self.fields_at(Level::WARN)
        }

        /// Campos de los eventos capturados en nivel `ERROR`.
        fn errors(&self) -> Vec<String> {
            self.fields_at(Level::ERROR)
        }

        /// Campos de los eventos capturados en el nivel indicado.
        fn fields_at(&self, level: Level) -> Vec<String> {
            self.events
                .lock()
                .expect("lock captured events")
                .iter()
                .filter(|(event_level, _)| *event_level == level)
                .map(|(_, fields)| fields.clone())
                .collect()
        }
    }

    /// Instala una captura de avisos solo para el hilo actual.
    fn capture_warnings() -> Capture {
        let events = Arc::new(Mutex::new(Vec::new()));
        let subscriber = registry().with(CaptureLayer {
            events: Arc::clone(&events),
        });
        Capture {
            events,
            _guard: tracing::subscriber::set_default(subscriber),
        }
    }

    /// Scenario: `include` no elegible avisa y se descarta.
    #[test]
    fn non_eligible_include_emits_warning_with_model_profile_and_base_url() {
        let models = vec![general()];
        let overrides = overrides(&["missing/model:free"], &[]);
        let capture = capture_warnings();

        let order = classify(
            &models,
            ClassifyContext::new(Profile::Writer, None, Some(&overrides), BASE_URL),
        );

        assert_eq!(order, vec!["google/gemma-2-9b-it:free".to_owned()]);
        let warnings = capture.warnings();
        let warning = warnings
            .iter()
            .find(|event| event.contains("include ignorado"))
            .unwrap_or_else(|| panic!("no se emitió ningún aviso: {warnings:?}"));
        assert!(
            warning.contains("model=missing/model:free"),
            "el aviso debe incluir el modelo: {warning}"
        );
        assert!(
            warning.contains("profile=writer"),
            "el aviso debe incluir el perfil: {warning}"
        );
        assert!(
            warning.contains(BASE_URL),
            "el aviso debe incluir la base_url: {warning}"
        );
    }

    /// Scenario: `include` antepone un modelo elegible (sin aviso).
    #[test]
    fn eligible_include_does_not_emit_warning() {
        let models = vec![general()];
        let overrides = overrides(&["google/gemma-2-9b-it:free"], &[]);
        let capture = capture_warnings();

        let order = classify(
            &models,
            ClassifyContext::new(Profile::Code, None, Some(&overrides), BASE_URL),
        );

        assert_eq!(order[0], "google/gemma-2-9b-it:free");
        assert!(
            capture.warnings().is_empty(),
            "un include elegible no debe avisar: {:?}",
            capture.warnings()
        );
    }

    /// Scenario: `include` filtrado por `min_context` avisa.
    #[test]
    fn min_context_filtered_include_emits_warning() {
        let models = vec![general()];
        let overrides = overrides(&["google/gemma-2-9b-it:free"], &[]);
        let capture = capture_warnings();

        let order = classify(
            &models,
            ClassifyContext::new(Profile::Code, Some(32_768), Some(&overrides), BASE_URL),
        );

        assert!(order.is_empty(), "el catálogo queda vacío: {order:?}");
        let warnings = capture.warnings();
        assert!(
            warnings
                .iter()
                .any(|event| event.contains("google/gemma-2-9b-it:free")),
            "el aviso debe nombrar el modelo filtrado: {warnings:?}"
        );
    }

    /// Un identificador repetido en `include` produce un único aviso.
    #[test]
    fn duplicate_include_emits_single_warning() {
        let models = vec![general()];
        let overrides = overrides(&["missing/model:free", "missing/model:free"], &[]);
        let capture = capture_warnings();

        classify(
            &models,
            ClassifyContext::new(Profile::Code, None, Some(&overrides), BASE_URL),
        );

        let warnings = capture.warnings();
        assert_eq!(
            warnings.len(),
            1,
            "un aviso por identificador ignorado: {warnings:?}"
        );
    }

    /// Lista curada de los tests (subconjunto de la lista por defecto).
    #[allow(dead_code)]
    fn curated() -> Vec<String> {
        vec![
            "z-ai/glm-5.*-flash".to_owned(),
            "qwen/qwen3.7-flash".to_owned(),
        ]
    }

    /// Modelo de pago con precios, contexto y tool-calling explícitos.
    fn paid_model(id: &str, prompt: &str, completion: &str, context_length: u32) -> ModelEntry {
        ModelEntry {
            canonical_slug: None,
            id: id.to_owned(),
            name: None,
            description: None,
            context_length: Some(context_length),
            pricing: Some(Pricing {
                prompt: Some(json!(prompt)),
                completion: Some(json!(completion)),
            }),
            supported_parameters: Some(vec!["tools".to_owned(), "tool_choice".to_owned()]),
            benchmarks: None,
        }
    }

    /// Clasifica modelos de pago con la lista curada y sin `min_context`.
    fn classify_curated(models: &[ModelEntry]) -> Vec<String> {
        classify_paid(
            models,
            PaidContext::new(None, &crate::config::QualityGate::default(), None),
        )
    }

    /// Scenario: El comodín absorbe versiones menores (y admite cero caracteres).
    #[test]
    fn matches_allow_handles_wildcards() {
        let allow = [
            "z-ai/glm-5.*-flash".to_owned(),
            "qwen/qwen3.7-flash".to_owned(),
        ];

        assert!(
            matches_allow("z-ai/glm-5.3-flash", &allow),
            "el comodín debe cubrir la versión menor"
        );
        assert!(
            matches_allow("qwen/qwen3.7-flash", &allow),
            "un patrón sin comodines es un match literal"
        );
        assert!(
            !matches_allow("z-ai/glm-5-flash", &allow),
            "sin el punto que ancla el comodín no hay coincidencia"
        );
        assert!(
            !matches_allow("qwen/qwen3.7-flash-pro", &allow),
            "el patrón debe cubrir el identificador completo"
        );

        let trailing = ["deepseek/deepseek-v4.1-flash*".to_owned()];
        assert!(
            matches_allow("deepseek/deepseek-v4.1-flash", &trailing),
            "el comodín final admite cero caracteres"
        );
        assert!(matches_allow(
            "deepseek/deepseek-v4.1-flash-2026",
            &trailing
        ));

        assert!(matches_allow("cualquiera/cosa", &["*".to_owned()]));
        assert!(
            !matches_allow("cualquiera/cosa", &[] as &[String]),
            "sin patrones no hay coincidencia posible"
        );
    }

    /// El blend pondera 0.75 el prompt y 0.25 la completion.
    #[test]
    fn blend_price_weights_prompt_and_completion() {
        let pricing = Pricing {
            prompt: Some(json!("0.5")),
            completion: Some(json!("0.25")),
        };
        assert_eq!(blend_price(&pricing), 0.4375);

        let free = Pricing {
            prompt: Some(json!("0")),
            completion: Some(json!("0")),
        };
        assert_eq!(blend_price(&free), 0.0, "un modelo free tiene blend 0");

        assert_eq!(
            blend_price(&Pricing::default()),
            0.0,
            "un modelo sin precios tiene blend 0"
        );
    }

    /// El blend efectivo escala el crudo por `(1 + cost_markup)`; el crudo no cambia.
    #[test]
    fn effective_blend_price_scales_raw_blend() {
        let pricing = Pricing {
            prompt: Some(json!("0.5")),
            completion: Some(json!("0.25")),
        };
        assert_eq!(blend_price(&pricing), 0.4375);

        let effective = effective_blend_price(&pricing, 0.20);

        assert!(
            (effective - 0.525).abs() < 1e-12,
            "0.4375 * 1.2 = 0.525; obtenido {effective}"
        );
        assert_eq!(
            blend_price(&pricing),
            0.4375,
            "el blend crudo de catálogo no depende del markup"
        );
    }

    /// Con markup 0 el blend efectivo coincide con el crudo.
    #[test]
    fn effective_blend_price_with_zero_markup_equals_raw() {
        let pricing = Pricing {
            prompt: Some(json!("0.5")),
            completion: Some(json!("0.25")),
        };

        assert_eq!(effective_blend_price(&pricing, 0.0), blend_price(&pricing));
        assert_eq!(effective_blend_price(&pricing, 0.0), 0.4375);
    }

    /// `PaidContext::new` conserva su firma y deja `cost_markup` a 0.
    #[test]
    fn paid_context_new_defaults_cost_markup_zero() {
        let quality_gate = crate::config::QualityGate::default();
        let context = PaidContext::new(None, &quality_gate, None);

        assert_eq!(context.cost_markup, 0.0);
    }

    /// Con el mismo markup para todos los modelos del backend, el orden de
    /// `classify_paid` es el mismo que con markup 0 (mismo factor).
    #[test]
    fn classify_paid_same_markup_order_unchanged() {
        let models = vec![
            paid_model("qwen/qwen3.7-flash", "0.25", "0.125", 1_000_000),
            paid_model("z-ai/glm-5.3-flash", "0.0625", "0.03125", 131_072),
        ];
        let raw_order = classify_paid(
            &models,
            PaidContext::new(None, &crate::config::QualityGate::default(), None),
        );
        let markup_context = PaidContext {
            min_context: None,
            quality_gate: &crate::config::QualityGate::default(),
            overrides: None,
            cost_markup: 0.20,
        };

        let order = classify_paid(&models, markup_context);

        assert_eq!(order, raw_order, "un único factor no reordena la lista");
        assert_eq!(
            order,
            vec!["z-ai/glm-5.3-flash", "qwen/qwen3.7-flash"],
            "orden por blend ascendente (ambos escalados por 1.2)"
        );
    }

    /// Un modelo free (precio 0) sigue con blend efectivo 0 y fuera del tier
    /// de pago aunque el markup sea 0.20.
    #[test]
    fn classify_paid_free_model_keeps_zero_effective_blend() {
        let free = Pricing {
            prompt: Some(json!("0")),
            completion: Some(json!("0")),
        };
        assert_eq!(effective_blend_price(&free, 0.20), 0.0);

        let models = vec![
            paid_model("z-ai/glm-5.3-flash", "0", "0", 131_072),
            paid_model("z-ai/glm-5.1-flash", "0.0625", "0", 131_072),
        ];
        let context = PaidContext {
            min_context: None,
            quality_gate: &crate::config::QualityGate::default(),
            overrides: None,
            cost_markup: 0.20,
        };

        let order = classify_paid(&models, context);

        assert_eq!(
            order,
            vec!["z-ai/glm-5.1-flash"],
            "el markup no convierte un modelo free en candidato de pago: {order:?}"
        );
    }

    /// Scenario: Orden por precio ascendente.
    #[test]
    fn classify_paid_orders_by_blend_ascending() {
        let models = vec![
            paid_model("qwen/qwen3.7-flash", "0.25", "0.125", 1_000_000),
            paid_model("z-ai/glm-5.3-flash", "0.0625", "0.03125", 131_072),
        ];

        let order = classify_curated(&models);

        assert_eq!(
            order,
            vec!["z-ai/glm-5.3-flash", "qwen/qwen3.7-flash"],
            "el modelo más barato va primero aunque tenga menos contexto"
        );
    }

    /// Scenario: Excluye el tier free.
    #[test]
    fn classify_paid_excludes_free_models() {
        let free_suffix = paid_model("qwen/qwen3.7-flash:free", "0", "0", 131_072);
        let models = vec![
            paid_model("z-ai/glm-5.3-flash", "0", "0", 131_072),
            free_suffix,
            paid_model("z-ai/glm-5.1-flash", "0.0625", "0", 131_072),
        ];

        let order = classify_curated(&models);

        assert_eq!(
            order,
            vec!["z-ai/glm-5.1-flash"],
            "solo entra el modelo con precio estrictamente positivo: {order:?}"
        );
    }

    /// Scenario: Exige tool-calling y contexto mínimo.
    #[test]
    fn classify_paid_requires_tool_calling_and_min_context() {
        let mut only_tools = paid_model("z-ai/glm-5.3-flash", "0.0625", "0.03125", 131_072);
        only_tools.supported_parameters = Some(vec!["tools".to_owned()]);
        let mut without_tools = paid_model("z-ai/glm-5.3-flash", "0.0625", "0.03125", 131_072);
        without_tools.supported_parameters = Some(vec!["temperature".to_owned()]);
        let too_small = paid_model("z-ai/glm-5.4-flash", "0.0625", "0.03125", 1_000);

        let order = classify_paid(
            &[only_tools, without_tools, too_small],
            PaidContext::new(Some(32_768), &crate::config::QualityGate::default(), None),
        );
        assert!(
            order.is_empty(),
            "sin tools+tool_choice o bajo min_context quedan fuera: {order:?}"
        );

        let boundary = paid_model("z-ai/glm-5.5-flash", "0.0625", "0.03125", 32_768);
        let order = classify_paid(
            &[boundary],
            PaidContext::new(Some(32_768), &crate::config::QualityGate::default(), None),
        );
        assert_eq!(
            order,
            vec!["z-ai/glm-5.5-flash"],
            "justo en el umbral el modelo sigue siendo elegible"
        );
    }

    /// Un modelo `:batch` queda excluido aunque algún patrón lo cubra.
    #[test]
    fn classify_paid_excludes_batch_models() {
        let models = vec![
            paid_model("z-ai/glm-5.3-flash", "0.0625", "0.03125", 131_072),
            paid_model("z-ai/glm-5.3-flash:batch", "0.0625", "0.03125", 131_072),
        ];

        let order = classify_paid(
            &models,
            PaidContext::new(None, &crate::config::QualityGate::default(), None),
        );

        assert_eq!(order, vec!["z-ai/glm-5.3-flash"]);
    }

    /// A igualdad de blend: mayor contexto primero y, a igualdad, `id` ascendente.
    #[test]
    fn classify_paid_ties_break_by_context_desc_then_id_asc() {
        let models = vec![
            paid_model("lab/small", "0.0625", "0.03125", 1_000),
            paid_model("lab/big-b", "0.0625", "0.03125", 200_000),
            paid_model("lab/big-a", "0.0625", "0.03125", 200_000),
        ];

        let order = classify_paid(
            &models,
            PaidContext::new(None, &crate::config::QualityGate::default(), None),
        );

        assert_eq!(order, vec!["lab/big-a", "lab/big-b", "lab/small"]);
    }

    /// Sin puntuaciones en catálogo, el gate queda inactivo y admite estructuralmente elegibles.
    #[test]
    fn classify_paid_without_scores_gate_inactive_admits_structural() {
        let models = vec![paid_model(
            "z-ai/glm-5.3-flash",
            "0.0625",
            "0.03125",
            131_072,
        )];

        let quality_gate = crate::config::QualityGate::default();
        let order = classify_paid(&models, PaidContext::new(None, &quality_gate, None));
        assert_eq!(
            order,
            vec!["z-ai/glm-5.3-flash"],
            "sin coding_agent_index en catálogo, el gate queda inactivo y admite elegibles estructurales"
        );
    }

    /// `classify_paid` no emite avisos: el aviso por patrón huérfano vive en el
    /// `Registry`, una vez por `(base_url, patrón)` y fuera del hot path.
    #[test]
    fn classify_paid_does_not_warn_on_unmatched_patterns() {
        let models = vec![paid_model(
            "z-ai/glm-5.3-flash",
            "0.0625",
            "0.03125",
            131_072,
        )];
        let capture = capture_warnings();

        let order = classify_paid(
            &models,
            PaidContext::new(None, &crate::config::QualityGate::default(), None),
        );

        assert_eq!(
            order,
            vec!["z-ai/glm-5.3-flash"],
            "el patrón con coincidencias sigue aportando candidatos"
        );
        assert!(
            capture.warnings().is_empty(),
            "la clasificación no avisa; eso es responsabilidad del Registry: {:?}",
            capture.warnings()
        );
        assert!(
            capture.errors().is_empty(),
            "un patrón sin coincidencias no es un error: {:?}",
            capture.errors()
        );
    }

    fn paid_scored(id: &str, prompt: &str, completion: &str, ctx: u32, idx: u8) -> ModelEntry {
        ModelEntry {
            canonical_slug: None,
            id: id.to_owned(),
            name: None,
            description: None,
            context_length: Some(ctx),
            pricing: Some(Pricing {
                prompt: Some(json!(prompt)),
                completion: Some(json!(completion)),
            }),
            supported_parameters: Some(vec!["tools".to_owned(), "tool_choice".to_owned()]),
            benchmarks: Some(crate::discovery::Benchmarks {
                artificial_analysis: Some(crate::discovery::ArtificialAnalysis {
                    coding_agent_index: Some(idx),
                }),
            }),
        }
    }

    fn gate_cfg() -> crate::config::QualityGate {
        crate::config::QualityGate::default()
    }

    /// (a) Techo de blend = clamp(P25 de blends de candidatos puntuados regulares, min, max).
    /// Un modelo con blend entre P25 y max_absolute queda excluido con reason=blend_cap.
    #[test]
    fn paid_gate_blend_ceiling_uses_p25_of_regular_scored() {
        // Población regular puntuada: 4 modelos baratos (blend 0.10) + 1 caro (blend 0.30).
        // P25(blends) = 0.10 => techo efectivo = clamp(0.10, 0.05, 0.50) = 0.10.
        // El modelo caro (0.30) está entre P25(0.10) y max_absolute(0.50) => excluido blend_cap.
        let models = vec![
            paid_scored("p/cheap1", "0.10", "0.10", 100_000, 50), // blend 0.10
            paid_scored("p/cheap2", "0.10", "0.10", 100_000, 50),
            paid_scored("p/cheap3", "0.10", "0.10", 100_000, 50),
            paid_scored("p/cheap4", "0.10", "0.10", 100_000, 50),
            paid_scored("p/mid", "0.30", "0.30", 100_000, 50), // blend 0.30 > P25(0.10)
        ];
        let outcome = crate::classify::classify_paid_detailed(
            &models,
            PaidContext::new(None, &gate_cfg(), None),
            None,
        );
        assert!(
            !outcome.ordered.contains(&"p/mid".to_owned()),
            "mid (blend 0.30) debe quedar fuera por blend_cap cuando P25=0.10: {:?}",
            outcome.ordered
        );
        assert!(
            outcome.ordered.contains(&"p/cheap1".to_owned()),
            "cheap1 debe ser elegible: {:?}",
            outcome.ordered
        );
        let mid = outcome.decisions.iter().find(|d| d.model_id == "p/mid");
        assert_eq!(
            mid.map(|d| d.reason),
            Some(crate::classify::PaidGateReason::BlendCap),
            "mid debe excluirse con reason=blend_cap: {:?}",
            outcome.decisions
        );
    }

    /// (b) Bypass exime de idx pero el techo de blend SIEMPRE aplica.
    #[test]
    fn paid_gate_bypass_still_subject_to_blend_cap() {
        // P25 blend = 0.10 (de los regulares puntuados). Bypass model tiene blend 0.30 => excluido.
        let models = vec![
            paid_scored("p/cheap1", "0.10", "0.10", 100_000, 50),
            paid_scored("p/cheap2", "0.10", "0.10", 100_000, 50),
            paid_scored("p/cheap3", "0.10", "0.10", 100_000, 50),
            paid_scored("p/cheap4", "0.10", "0.10", 100_000, 50),
            // bypass, sin índice, pero blend 0.30 > techo P25 0.10
            paid_model("special/bypass-expensive", "0.30", "0.30", 100_000),
        ];
        let mut cfg = gate_cfg();
        cfg.bypass = vec!["special/*".to_owned()];
        let outcome = crate::classify::classify_paid_detailed(
            &models,
            PaidContext::new(None, &cfg, None),
            None,
        );
        assert!(
            !outcome
                .ordered
                .contains(&"special/bypass-expensive".to_owned()),
            "bypass no debe saltarse el blend cap: {:?}",
            outcome.ordered
        );
        let d = outcome
            .decisions
            .iter()
            .find(|d| d.model_id == "special/bypass-expensive");
        assert_eq!(
            d.map(|d| d.reason),
            Some(crate::classify::PaidGateReason::BlendCap),
            "bypass caro debe ser blend_cap: {:?}",
            outcome.decisions
        );
    }

    /// (c) Escalera paso ② relaja techo blend a max_absolute.
    /// Con techo P25=0.10 nadie pasa (todos caros), step 1 no ayuda (índice ok),
    /// step 2 sube techo a max_absolute=0.50 y el modelo de 0.30 entra.
    #[test]
    fn paid_gate_ladder_step2_raises_blend_ceiling_to_max_absolute() {
        // Población de referencia: baratos puntuados => P25 blend 0.10.
        // Único candidato "elegible" real para el gate: mid (blend 0.30, idx ok) queda fuera por blend_cap en step 0.
        // Los baratos no son candidatos estructuralmente? sí lo son. Para forzar ladder, hagamos que los baratos
        // fallen por índice (idx bajo) y el mid tenga idx ok pero blend entre P25 y max.
        let models = vec![
            // Baratos pero índice bajo: excluidos por quality_index en step 0 y step 1? step 1 baja floor a min_absolute (30).
            // P25 index de regulares puntuados = 20 (todos 20) => floor clamp(20,30,55)=30.
            // cheap tienen idx 20 < 30 => excluidos por index en step 0. Step 1 baja floor a 30 -> siguen excluidos (20<30).
            paid_scored("p/cheap1", "0.10", "0.10", 100_000, 20),
            paid_scored("p/cheap2", "0.10", "0.10", 100_000, 20),
            paid_scored("p/cheap3", "0.10", "0.10", 100_000, 20),
            paid_scored("p/cheap4", "0.10", "0.10", 100_000, 20),
            // mid: idx 50 (pasa index) pero blend 0.30 > P25 blend 0.10 => excluido step 0 por blend_cap.
            // step 1: floor -> min_absolute (30), idx 50 ok, pero blend still 0.10 ceiling => still excluded.
            // step 2: ceiling -> max_absolute (0.50), blend 0.30 <= 0.50 => admitted.
            paid_scored("p/mid", "0.30", "0.30", 100_000, 50),
        ];
        let outcome = crate::classify::classify_paid_detailed(
            &models,
            PaidContext::new(None, &gate_cfg(), None),
            None,
        );
        assert!(
            outcome.ordered.contains(&"p/mid".to_owned()),
            "step 2 debe relajar techo a max_absolute y admitir mid: {:?}",
            outcome.ordered
        );
        assert_eq!(
            outcome.ladder_step, 2,
            "debe haberse aplicado el paso 2 de la escalera"
        );
        // los baratos siguen fuera por índice (idx 20 < min_absolute 30 incluso en step 2)
        assert!(
            !outcome.ordered.contains(&"p/cheap1".to_owned()),
            "cheap1 no debe entrar: idx 20 < min_absolute 30: {:?}",
            outcome.ordered
        );
    }

    /// (3) exclude_unscored: false => los sin-puntuar son admisibles (sujetos a techo blend)
    /// sin necesidad de bypass; el bypass sigue eximiendo del suelo idx.
    #[test]
    fn paid_gate_exclude_unscored_false_admits_unscored_subject_to_blend() {
        // Población puntuada para activar el gate (P25 blend 0.10, P25 idx 50).
        let scored = paid_scored("p/scored", "0.10", "0.10", 100_000, 50);
        let unscored_ok = paid_model("p/unscored-ok", "0.08", "0.08", 100_000); // blend 0.08 <= 0.10
        let unscored_expensive = paid_model("p/unscored-exp", "0.30", "0.30", 100_000); // blend 0.30 > 0.10
        // Bypass con índice bajo (debería quedar excluido por index si no fuera bypass) pero blend ok.
        let bypass_low_idx = paid_scored("p/bypass-low-idx", "0.08", "0.08", 100_000, 10);

        let mut cfg = gate_cfg();
        cfg.exclude_unscored = false;
        cfg.bypass = vec!["p/bypass-low-idx".to_owned()];

        let outcome = crate::classify::classify_paid_detailed(
            &[scored, unscored_ok, unscored_expensive, bypass_low_idx],
            PaidContext::new(None, &cfg, None),
            None,
        );

        assert!(
            outcome.ordered.contains(&"p/unscored-ok".to_owned()),
            "unscored con blend ok debe admitirse cuando exclude_unscored=false: {:?}",
            outcome.ordered
        );
        assert!(
            !outcome.ordered.contains(&"p/unscored-exp".to_owned()),
            "unscored caro debe quedar fuera por blend_cap aun con exclude_unscored=false: {:?}",
            outcome.ordered
        );
        assert!(
            outcome.ordered.contains(&"p/bypass-low-idx".to_owned()),
            "bypass debe eximir del suelo idx (idx=10 < floor): {:?}",
            outcome.ordered
        );
    }

    /// Bypass exime de índice pero el techo de blend se aplica (caso blend OK => admitido con reason bypass).
    #[test]
    fn paid_gate_bypass_admitted_when_blend_ok_records_reason() {
        let models = vec![
            paid_scored("p/cheap1", "0.10", "0.10", 100_000, 50),
            paid_scored("p/cheap2", "0.10", "0.10", 100_000, 50),
            paid_scored("p/cheap3", "0.10", "0.10", 100_000, 50),
            paid_scored("p/cheap4", "0.10", "0.10", 100_000, 50),
            paid_model("special/bypass-ok", "0.08", "0.08", 100_000), // no index, blend ok
        ];
        let mut cfg = gate_cfg();
        cfg.bypass = vec!["special/*".to_owned()];
        let outcome = crate::classify::classify_paid_detailed(
            &models,
            PaidContext::new(None, &cfg, None),
            None,
        );
        assert!(outcome.ordered.contains(&"special/bypass-ok".to_owned()));
        let d = outcome
            .decisions
            .iter()
            .find(|d| d.model_id == "special/bypass-ok");
        assert_eq!(
            d.map(|d| d.reason),
            Some(crate::classify::PaidGateReason::QualityGateBypass)
        );
    }

    /// Fix 1 (spec): umbrales estables cuando se pasan precomputados, aunque el catálogo cambie.
    /// Simula "entre recalculos los umbrales son estables": se computan sobre A, se reutilizan
    /// sobre B (que daría umbrales distintos) y el resultado refleja A, no B.
    #[test]
    fn paid_gate_thresholds_stable_when_precomputed_even_if_catalog_changes() {
        // Catálogo A: P25 blend 0.10, P25 idx 50.
        let catalog_a = vec![
            paid_scored("p/a1", "0.10", "0.10", 100_000, 50),
            paid_scored("p/a2", "0.10", "0.10", 100_000, 50),
            paid_scored("p/a3", "0.10", "0.10", 100_000, 50),
            paid_scored("p/a4", "0.10", "0.10", 100_000, 50),
        ];
        let cfg = gate_cfg();
        let ctx = PaidContext::new(None, &cfg, None);
        let th = crate::classify::compute_gate_thresholds(&catalog_a, ctx);
        assert!(th.gate_active);
        assert!(
            (th.blend_ceiling - 0.10).abs() < 1e-9,
            "ceiling de A debe ser 0.10"
        );
        assert_eq!(th.index_floor, 50);

        // Catálogo B: si se recalculara, P25 blend sería 0.20 (clamp 0.20) y mid(0.20) entraría.
        // Con umbrales cacheados de A (ceiling 0.10) mid(0.20) queda fuera en step 0, pero
        // "cheap"(0.05) sí pasa step 0 => la escalera NO se relaja y mid sigue excluido.
        let catalog_b = vec![
            paid_scored("p/cheap", "0.05", "0.05", 100_000, 50),
            paid_scored("p/mid", "0.20", "0.20", 100_000, 50),
            paid_scored("p/b1", "0.20", "0.20", 100_000, 50),
            paid_scored("p/b2", "0.20", "0.20", 100_000, 50),
            paid_scored("p/b3", "0.20", "0.20", 100_000, 50),
        ];
        let outcome_cached = crate::classify::classify_paid_detailed(&catalog_b, ctx, Some(th));
        assert!(
            outcome_cached.ordered.contains(&"p/cheap".to_owned()),
            "cheap debe pasar con umbrales cacheados: {:?}",
            outcome_cached.ordered
        );
        assert!(
            !outcome_cached.ordered.contains(&"p/mid".to_owned()),
            "con umbrales cacheados de A (ceiling 0.10) mid(0.20) debe quedar fuera: {:?}",
            outcome_cached.ordered
        );
        assert_eq!(
            outcome_cached.ladder_step, 0,
            "no debe relajarse la escalera"
        );

        // Sin cache (recalculo sobre B) el ceiling sube a 0.20 y mid entra.
        let outcome_fresh = crate::classify::classify_paid_detailed(&catalog_b, ctx, None);
        assert!(
            outcome_fresh.ordered.contains(&"p/mid".to_owned()),
            "sin cache, recalculo sobre B da ceiling 0.20 y mid(0.20) debe entrar: {:?}",
            outcome_fresh.ordered
        );
    }

    /// Fix 1 (spec): un gate inactivo cacheado se respeta (no se recalcula) mientras no expire.
    #[test]
    fn paid_gate_inactive_thresholds_stable_when_precomputed() {
        let cfg = gate_cfg();
        let ctx = PaidContext::new(None, &cfg, None);
        // Catálogo sin puntuaciones => gate inactivo.
        let catalog_no_scores = vec![
            paid_model("p/a", "0.10", "0.10", 100_000),
            paid_model("p/b", "0.20", "0.20", 100_000),
        ];
        let th = crate::classify::compute_gate_thresholds(&catalog_no_scores, ctx);
        assert!(!th.gate_active);

        // Catálogo nuevo que SÍ tendría puntuaciones (recalculo lo activaría).
        let catalog_scored = vec![
            paid_scored("p/a", "0.10", "0.10", 100_000, 10), // idx bajo
            paid_scored("p/b", "0.20", "0.20", 100_000, 10),
        ];
        // Con threshold inactivo cacheado: gate sigue inactivo, no filtra ni relaja.
        let outcome = crate::classify::classify_paid_detailed(&catalog_scored, ctx, Some(th));
        assert!(
            outcome.gate_inactive,
            "debe respetar el gate inactivo cacheado"
        );
        assert_eq!(
            outcome.ladder_step, 0,
            "sin escalera cuando gate inactivo cacheado"
        );
        assert_eq!(
            outcome.ordered.len(),
            2,
            "no debe filtrar con gate inactivo cacheado"
        );

        // Sin cache: recalcula, detecta puntuaciones y activa el gate (ya no inactivo).
        // La escalera termina en StepNone (idx 10 < min_absolute incluso relajado y son scored),
        // pero el gate SÍ se consideró activo y se aplicó la escalera.
        let outcome_fresh = crate::classify::classify_paid_detailed(&catalog_scored, ctx, None);
        assert!(
            !outcome_fresh.gate_inactive,
            "recalculo debe activar el gate"
        );
        assert_eq!(
            outcome_fresh.ladder_step, 4,
            "con idx bajo incluso tras relajar, cae a StepNone"
        );
        // StepNone admite todos los estructurales: pool no vacío.
        assert_eq!(outcome_fresh.ordered.len(), 2);
    }
}
