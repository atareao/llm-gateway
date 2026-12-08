---
# Exclusión de modelos por backend dinámico (CheaperInference)

## Qué es

Permite **excluir modelos concretos** de un backend `kind: cheaperinference` por
configuración, reutilizando `discovery.overrides.exclude` con **coincidencia
exacta de id**. Es el change `add-cheaperinference-model-exclusions`
(issue #86).

## Por qué

`beam-contributor` (free de CheaperInference) anuncia `tool-use` en su ficha
pero **rechaza cualquier conversación con historial de tool-calls**
(`assistant.tool_calls` + `role:"tool"`) con HTTP 400 `request_rejected`
(«Every route for beam-contributor rejected this request as invalid»),
verificado contra la API en vivo.

Con el gate free dinámico (`free_priority: [openrouter, cheaperinference]`),
agotada la cuota free de OpenRouter la petición saltaba al free de
CheaperInference y elegía `beam-contributor` (selección pegajosa). Como el `400`
**no es reintentable** (`is_retryable`), no había failover al tier de pago y el
cliente recibía el 400: el agente de opencode que usa `gateway/code` se rompía.

El gateway no podía mitigarlo por config: `expand_cheaperinference` **ignoraba**
`discovery.overrides.exclude` (que sí se aplica a los backends OpenRouter vía
`classify`).

## Ficheros implicados

| Fichero | Papel |
|---|---|
| `src/free_gate.rs` | Helper puro `excluded_by_config(id, Option<&[String]>)` y motivo `reasons::CONFIG_EXCLUDE` (`config_exclude`). |
| `src/proxy.rs` | `expand_cheaperinference` aplica la lista de exclusión antes de los filtros de elegibilidad y contabiliza cada descarte. |
| `tests/cheaperinference.rs` | Tests de integración de los escenarios de la spec. |
| `~/.config/opencode/gateway.yaml` | Config de producción (NO versionada): `beam-contributor` en el `exclude` de los 3 backends CI. |
| `openspec/changes/add-cheaperinference-model-exclusions/` | Propuesta, spec delta y tareas del change. |

## Cómo funciona

1. Al expandir su catálogo, el backend `cheaperinference` lee
   `backend.discovery.overrides.exclude` (ya existente en el esquema, antes solo
   usado por OpenRouter).
2. Cada modelo cuyo `id` coincida **exactamente** con una entrada de la lista se
   descarta como candidato (`crate::free_gate::excluded_by_config`).
3. El descarte se contabiliza en la métrica
   `llm_gateway_candidate_exclusions_total{reason="config_exclude"}`.
4. La exclusión es **por backend** (cada backend lee su propio `discovery`), no
   global: no afecta a un backend OpenRouter que ofrezca el mismo id.
5. Se aplica **antes** de los criterios de elegibilidad, tras el check de
   `tool-use` exigido por la petición.

La semántica de coincidencia es de **id exacto** (no glob ni prefijo), la misma
que ya usaba OpenRouter en `classify`.

## Configuración

En el bloque del backend CI de cada ruta (`code`, `architect`, `writer`):

```yaml
      - kind: cheaperinference
        base_url: "https://api.cheaperinference.com"
        timeout_ms: 30000
        discovery:
          refresh_interval_ms: 300000
          blacklist_cooldown_ms: 60000
          overrides:
            exclude:
              - "beam-contributor"
```

## Cómo habilitar / desplegar

1. `cargo build --release`.
2. Instalar el binario: `install -m755 target/release/llm-gateway ~/.local/bin/llm-gateway`.
3. Añadir los ids a `discovery.overrides.exclude` de los backends CI en
   `~/.config/opencode/gateway.yaml`.
4. `systemctl --user restart llm-gateway.service`.
5. Verificar: petición con historial de tool-calls a la ruta `code` → HTTP 200 y
   `llm_gateway_candidate_exclusions_total{reason="config_exclude"}` > 0.

## Decisiones

- **Exclusión por config, no por código**: no se excluye ningún modelo por
  defecto; la curación vive en la config de producción. El código solo habilita
  el mecanismo.
- **Reutilizar `discovery.overrides.exclude`** en vez de crear un campo nuevo:
  el esquema ya existía y su semántica (id exacto) era la deseada.
- **Motivo de métrica propio** (`config_exclude`) para distinguir el descarte
  por configuración del de elegibilidad (`capabilities`, `min_context`, …).
- **No se toca `is_retryable` ni se añade failover ante `400`**: el 400 de CI no
  es reintentable por diseño; el arreglo es no elegir el modelo.

## Follow-ups

- **#87**: blacklistear con cooldown transitorio ante `first_byte_timeout` y
  errores de transporte, para que cualquier modelo muerto (no solo
  `beam-contributor`) se aparte solo de la selección pegajosa.
- Revisar el catálogo de CheaperInference si reaparece el fallo: el modelo
  podría cambiar de id.
---