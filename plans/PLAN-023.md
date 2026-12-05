# PLAN-021: Alertas sobre métricas de llama-swap

Issue: https://github.com/atareao/podman-quadlets/issues/3
Repo de implementación: `/data/podman-quadlets` (rama `feature/llama-swap-alerts` desde `main`, PR a `main`).
Origen del follow-up: `docs/llama-swap-local-stack.md` (llm-gateway) y `HANDOFF.md` 2026-12-05.

## Contexto

`llama-swap` expone Prometheus en `http://127.0.0.1:9292/metrics`, pero no hay ninguna vigilancia. Un modelo atascado, swap en el host o el contenedor caído pasan desapercibidos hasta que el gateway degrada.

Inventario real verificado (2026-12-05):

- `llamaswap_gpu_memory_{used,total}_bytes`, `llamaswap_gpu_memory_util_percent` (por GPU)
- `llamaswap_gpu_temperature_celsius`, `llamaswap_gpu_power_draw_watts`, `llamaswap_gpu_fan_speed_percent`
- `llamaswap_memory_{total,used,free,available}_bytes`
- `llamaswap_swap_{total,used}_bytes`
- `llamaswap_cpu_util_percent{core}`, `llamaswap_load_average`, `llamaswap_network_bytes_total`

No existe métrica por modelo ni contador de swaps. El estado `loaded`/`unloaded` solo está en `GET /v1/models` (`data[].status.value`, 6 modelos). `ttl: 600` en `llama/config.yaml`.

## Objetivo

Script de vigilancia + systemd user timer que detecte y notifique:

1. `down` — llama-swap no responde (`curl` a `/metrics` falla `ALERT_PROBE_RETRIES` veces seguidas).
2. `vram_high` — `llamaswap_gpu_memory_util_percent` de la GPU NVIDIA >= `ALERT_VRAM_PCT` durante `ALERT_CONSECUTIVE` lecturas consecutivas.
3. `swap` — `llamaswap_swap_used_bytes` > `ALERT_SWAP_BYTES`.
4. `gpu_temp` — `llamaswap_gpu_temperature_celsius` de la GPU NVIDIA > `ALERT_GPU_TEMP_C`.
5. `model_stuck` — un modelo lleva `loaded` más de `ALERT_LOADED_MAX_SECONDS` (default 900 = ttl 600 + 300).
6. `restarted` — cambia `State.StartedAt` del contenedor `llama-swap` respecto al estado guardado.

## Alcance (ficheros)

En `/data/podman-quadlets`:

- `llama/llama-swap-alert.sh` — script principal (bash + curl + jq).
- `llama/llama-swap-alert.env` — umbrales por defecto (versionado, sin secretos).
- `llama/llama-swap-alert.service` — `Type=oneshot`, `ExecStart=/data/podman-quadlets/llama/llama-swap-alert.sh --check`.
- `llama/llama-swap-alert.timer` — cada 5 min, `OnBootSec=2min`, `OnUnitActiveSec=5min`, `Persistent=false`.
- `llama/test-alert.sh` — suite de tests con fixtures (sin red).
- `llama/fixtures/` — `metrics-ok.txt`, `metrics-vram-high.txt`, `metrics-swap.txt`, `metrics-temp-high.txt`, `models-ok.json`, `models-stuck.json`.
- `llama/README.md` — sección "Monitorización y alertas".
- En `/data/rust/llm-gateway`: `docs/llama-swap-local-stack.md` — sustituir el follow-up por la sección operativa (instalación, umbrales, silenciar).

## Contrato

### CLI

```
llama-swap-alert.sh --check        # evalúa, notifica y actualiza estado (idempotente)
llama-swap-alert.sh --print-state  # imprime el JSON de estado y sale 0
llama-swap-alert.sh --reset-state  # borra el estado y sale 0
```

Salidas: `0` sin alarmas nuevas o alarmas emitidas; `2` uso incorrecto; `3` error interno (JSON inválido, jq ausente).

### Variables de entorno (`llama-swap-alert.env`)

| Variable | Default |
|---|---|
| `LLAMA_SWAP_METRICS_URL` | `http://127.0.0.1:9292/metrics` |
| `LLAMA_SWAP_MODELS_URL` | `http://127.0.0.1:9292/v1/models` |
| `LLAMA_SWAP_CONTAINER` | `llama-swap` |
| `ALERT_VRAM_PCT` | `95` |
| `ALERT_SWAP_BYTES` | `0` |
| `ALERT_GPU_TEMP_C` | `85` |
| `ALERT_LOADED_MAX_SECONDS` | `900` |
| `ALERT_CONSECUTIVE` | `3` |
| `ALERT_PROBE_RETRIES` | `2` |
| `ALERT_STATE_DIR` | `${XDG_STATE_HOME:-$HOME/.local/state}/llama-swap-alert` |
| `ALERT_NOTIFY` | `auto` (`auto\|notify-send\|stdout\|none`) |
| `NTFY_URL` | vacío (si se define, `curl -d` al topic) |
| `LLAMA_SWAP_TEST_FIXTURES` | vacío; si apunta a un directorio, lee `metrics.txt` y `models.json` de ahí en vez de la red |

### Estado (`state.json`)

```json
{
  "version": 1,
  "consecutive": { "down": 0, "vram_high": 0 },
  "active": { "down": false, "vram_high": false, "swap": false,
              "gpu_temp": false, "model_stuck": false, "restarted": false },
  "loaded_since": { "modelo": 1796497097 },
  "container_started_at": "2026-12-05T14:49:00Z",
  "last_run": 1796497097
}
```

Reglas: una notificación al entrar en alarma (transición `false -> true`); re-armado al recuperar (`true -> false`); `consecutive` se resetea al recuperar. `state.json` se escribe de forma atómica (`mktemp` + `mv`).

### Mensajes

Formato: `llama-swap: <id> — <detalle>` (p. ej. `llama-swap: vram_high — GPU NVIDIA 96.4% >= 95% (3 lecturas)`). `restarted` no deduplica al re-armarse tras cada reinicio del contenedor.

## Tareas TDD

- [ ] 1. Crear issue (hecho: podman-quadlets#3) y rama `feature/llama-swap-alerts` desde `main`.
- [ ] 2. RED: escribir `llama/test-alert.sh` con casos: ok (sin alarmas), vram_high (1 lectura no alarma, 3 sí), swap, gpu_temp, model_stuck, down (reintentos), restarted, dedup (2ª ejecución no repite), re-armado tras recuperar, `--reset-state`, JSON inválido -> exit 3. Ejecutar `bash llama/test-alert.sh`: debe fallar por script inexistente.
- [ ] 3. GREEN: implementar `llama-swap-alert.sh` mínimo hasta que `bash llama/test-alert.sh` pase entero.
- [ ] 4. REFACTOR: `shellcheck llama/llama-swap-alert.sh llama/test-alert.sh` sin warnings; `bash -n` en ambos; estado atómico y sin `rm -rf` sobre rutas variables.
- [ ] 5. Unidades systemd: `llama-swap-alert.service` + `.timer`, symlinks en `~/.config/containers/systemd/`, `systemctl --user daemon-reload && systemctl --user enable --now llama-swap-alert.timer`.
- [ ] 6. Verificación real: `systemctl --user start llama-swap-alert.service` en estado sano (sin notificación); fixture degradado temporal (`LLAMA_SWAP_TEST_FIXTURES`) -> exactamente una notificación.
- [ ] 7. Docs: `llama/README.md` (instalación, umbrales, silenciar con `systemctl --user stop llama-swap-alert.timer`) y `docs/llama-swap-local-stack.md` (quitar el follow-up, enlazar al README).
- [ ] 8. Commit gitmoji (`✨ feat(llama): ...`) + PR a `main`; actualizar `HANDOFF.md` (pendiente 2 cerrado).

## Riesgos

- `notify-send` requiere sesión gráfica activa; si falla, el script no debe abortar (se registra en journal y sigue).
- El timer corre cada 5 min: `ALERT_LOADED_MAX_SECONDS=900` tolera 3 ciclos de margen sobre el TTL; no bajarlo sin revisar el ttl de `config.yaml`.
- `podman inspect` puede fallar si el contenedor no existe: se trata como `down`, no como error interno.
- Sin métrica de swaps de modelo: `model_stuck` es una aproximación por tiempo cargado (documentarlo).
