# Delta de Especificación: switch-local-backend-to-polystrata

## REMOVED Requirements

### Requirement: Motor de inferencia local Strata

**Reason**: Sustituida por la capacidad `local-inference/polystrata` (PolyStrata / `strata-poly`) el 2026-12-28 (issue #128).

**Migration**: El servicio `strata-qwen4.service` queda deshabilitado como rollback; el servicio activo pasa a ser `polystrata-qwen4.service` en `http://127.0.0.1:8082/v1`. Ver `specs/local-inference/polystrata/spec.md`.

### Requirement: Sustitución de llama-swap como backend local

**Reason**: La capacidad se reescribe en `local-inference/polystrata` con PolyStrata como motor local.

**Migration**: Las condiciones de llama-swap retirado (`127.0.0.1:9292` ausente) y de failover a OpenRouter se conservan en `local-inference/polystrata` y en la ruta `local-qwen4` de `gateway`.
