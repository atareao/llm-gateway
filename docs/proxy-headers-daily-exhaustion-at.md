# Cabeceras de agotamiento diario con reloj inyectado

## Qué es

Extracción de un helper puro para decidir si las cabeceras de una respuesta de OpenRouter indican **agotamiento diario** de la cuota free (Issue #51, continuación de [quota-gate-clock-hygiene](quota-gate-clock-hygiene.md)). El nuevo `headers_show_daily_exhaustion_at(now, …)` recibe el instante de referencia en lugar de leer el reloj, de modo que la comparación entre el reset y `now` es exacta y testeable. En el mismo change se retira la API pública `next_utc_midnight_system_time()`, que había quedado sin consumidores.

No cambia la política del gate: solo elimina la segunda lectura de reloj y la superficie muerta.

## Ficheros implicados

- `src/proxy.rs` — `headers_show_daily_exhaustion_at` (helper puro) y envoltorio `headers_show_daily_exhaustion`, que lee el reloj una sola vez.
- `src/discovery.rs` — `epoch_ms_to_system_time_at` pasa a `pub(crate)`; se retira `next_utc_midnight_system_time`.
- `src/proxy.rs` (módulo de tests) — escenarios de `headers_show_daily_exhaustion_at` y comprobación de equivalencia con el envoltorio.

## Cómo funciona

| Pieza | Rol |
|---|---|
| `headers_show_daily_exhaustion(headers, reset_ms)` | lee `SystemTime::now()` una vez y delega |
| `headers_show_daily_exhaustion_at(now, headers, reset_ms)` | decide con el `now` recibido; no lee reloj |
| `epoch_ms_to_system_time_at(now, epoch_ms)` | `Some(target)` si el reset es futuro respecto a `now`; si no, `None` |

La condición de agotamiento diario se cumple cuando:

1. `X-RateLimit-Remaining` parsea a `0.0` (se acepta relleno y formato decimal).
2. El reset (`reset_ms`) es futuro respecto a `now`.
3. La distancia `deadline - now` es **estrictamente mayor** que `QUOTA_RESET_HORIZON` (un reset justo en el horizonte no cuenta como diario).

`quota_deadline_at` sigue acotando el deadline resultante a `MAX_QUOTA_GATE` (24 h), así que ningún reset absurdo desplaza el gate más allá de ese tope.

Al no leer el reloj dentro del `_at`, la resta `deadline.duration_since(now)` no puede cruzar dos lecturas distintas: un salto NTP entre ellas ya no puede convertir un reset lejano en cercano (ni al revés).

## Variables y configuración

Ninguna nueva. Se reutilizan las constantes existentes:

- `QUOTA_RESET_HORIZON` — `src/proxy.rs`, `Duration::from_secs(5 * 60)` (5 min).
- `MAX_QUOTA_GATE` — `src/discovery.rs`, `Duration::from_secs(24 * 60 * 60)` (24 h).

Sin cambios en `gateway.yaml` ni variables de entorno.

## Cómo habilitar / desplegar

No requiere configuración. Despliegue estándar:

```bash
cargo build --release
# parar el servicio antes de copiar para evitar ETXTBSY
cp target/release/llm-gateway ~/.local/bin/llm-gateway
systemctl --user restart llm-gateway
```

## Decisiones

- **Retirar `next_utc_midnight_system_time`**: el crate es una aplicación, no una librería publicada, y la función ya no tenía consumidores internos (solo su test). Mantenerla era superficie pública muerta; el equivalente puro `next_utc_midnight_at(now)` sigue disponible.
- **`epoch_ms_to_system_time_at` a `pub(crate)`**: su único uso externo al módulo es `src/proxy.rs`, dentro del mismo crate. Reducir la visibilidad evita exportar un detalle de implementación.
- **`_at` sustituye a `epoch_ms_to_system_time` en esta ruta**: usar el envoltorio público implicaría una segunda lectura de `SystemTime::now()` distinta de la que ya hizo el llamador. Pasar `now` explícitamente mantiene una sola lectura por decisión y hace el helper determinista en tests.

## Follow-ups

- Fuera de alcance: comportamiento del gate (política de apertura/cierre) y cualquier cambio de configuración.
- Fuera de alcance: `quota_deadline` y sus envoltorios, ya cubiertos por [quota-gate-clock-hygiene](quota-gate-clock-hygiene.md).
- Referencia: Issue #51.

## Related

- [quota-gate-clock-hygiene](quota-gate-clock-hygiene.md)
- [quota-gate-suspend-resume](quota-gate-suspend-resume.md)
- [openrouter-free-followups](openrouter-free-followups.md)
