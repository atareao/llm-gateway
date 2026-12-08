# Blacklist transitoria de modelos dinámicos ante fallos de transporte

Issue: #87 · Change: `blacklist-transport-timeouts` · Plan: `plans/PLAN-028.md`

## Qué es

Un mecanismo de **blacklist transitoria** que aparta modelos de backends **dinámicos** (OpenRouter free y pago) cuando un intento contra ellos termina en:

- `SendError::FirstByteTimeout` — el backend aceptó la conexión pero no emitio el primer byte dentro del `timeout_ms`.
- `SendError::Transport` — error de transporte de reqwest (conexión cerrada sin respuesta, TLS, rechazo…).

Antes de este cambio, esos dos fallos **solo** se registraban (métrica + log «backend inalcanzable») y **nunca** marcaban la blacklist. La blacklist solo se alimentaba desde respuestas con status (`429`/`5xx`/`403`-free o `Retry-After`) vía `blacklist_if_needed`.

## Ficheros implicados

| Fichero | Papel |
|---|---|
| `src/proxy.rs` | Rama `Err(err)` del bucle de failover (~líneas 1690-1720): marca el modelo dinámico. |
| `src/discovery.rs` | `Blacklist::mark(model, cooldown)` (~línea 996): almacén transitorio global (`RwLock<HashMap<String, Instant>>`), purga perezosa y gauge `llm_gateway_discovery_blacklist`. |
| `src/config.rs` | `discovery.blacklist_cooldown_ms` → `Discovery::blacklist_cooldown()` (`Duration`). |
| `tests/failover.rs` | Cobertura de los 4 escenarios del spec. |
| `openspec/changes/blacklist-transport-timeouts/` | Change SDD (proposal, tasks, spec delta). |

## Cómo funciona

1. El bucle de candidatos envía la petición (`send`). Un candidato dinámico lleva `dynamic_cooldown: Some(cooldown)` (los estáticos llevan `None`).
2. Si `send` devuelve `Err(SendError::Transport | FirstByteTimeout)` y `candidate.dynamic_cooldown` es `Some(cooldown)`, se llama a `state.discovery.blacklist().mark(&candidate.model, cooldown)`.
3. La marca es **por modelo y global** (compartida entre rutas). La selección pegajosa y `order_by_preference` dejan de elegirlo (`retain_eligible`, `BlacklistHealth`).
4. La marca **caduza** al expirar el cooldown; el modelo vuelve a ser elegible automáticamente. No es permanente.

El gate por `dynamic_cooldown` (no por `free_tier`) hace que aplique a dinámicos free **y** de pago, y **nunca** a backends estáticos.

## Configuración

No introduce variables nuevas. Reutiliza el cooldown existente del backend dinámico:

```yaml
route:
  - name: code
    backend:
      - kind: openrouter_free
        profile: code
        api_key_env: "OPENROUTER_API_KEY"
        discovery:
          blacklist_cooldown_ms: 60000   # cooldown de la marca (ms)
```

`blacklist_cooldown_ms` debe ser > 0 (validado en carga de config).

## Cómo habilitar/desplegar

Comportamiento por defecto, sin flags. Para desplegar:

```bash
cargo build --release && install -m755 target/release/llm-gateway ~/.local/bin/llm-gateway
```

## Decisiones

- **Transitoria, no permanente**: una caída momentánea de un modelo no debe excluirlo para siempre; el cooldown da recuperación automática.
- **Gate por `dynamic_cooldown`**: distingue modelos de catálogo dinámico (donde la blacklist tiene sentido) de backends estáticos de config.
- **Sin config ni métricas nuevas**: el gauge global ya refleja el tamaño de la blacklist.

## Follow-ups (no bloqueantes)

- Un error de transporte puede indicar un problema del **proveedor completo**, no solo del modelo; hoy se marca solo el modelo afectado.
- `Blacklist::retain_eligible` es O(N) por petición.
- La detección de capacidad (capacity gate) solo cubre non-streaming.
