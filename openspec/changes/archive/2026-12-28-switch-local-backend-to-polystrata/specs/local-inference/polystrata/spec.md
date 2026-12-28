# Delta de Especificación: switch-local-backend-to-polystrata

## Contractos

- `GET /v1/models` SHALL devolver un cuerpo con el modelo local servido por PolyStrata (id a confirmar en la fase 2; esperado `qwen4-35b-a3b-ud-q4_k_xl` o el alias servido por `strata-poly`).
- El modelo SHALL exponer `context_length` (o `max_context`) `262144`.
- `POST /v1/chat/completions` SHALL ser compatible con la API de OpenAI.
- El servicio SHALL estar gestionado por la unidad systemd de usuario `polystrata.service` en `127.0.0.1:8082`.
- `/health` SHALL responder `status: ok` cuando el modelo está cargado.

## ADDED Requirements

### Requirement: Motor de inferencia local PolyStrata

El sistema SHALL servir el modelo local Qwen4 mediante PolyStrata (`strata-poly`) en `http://127.0.0.1:8082/v1`, con API compatible con OpenAI, y SHALL anunciarlo en `GET /v1/models`.

#### Scenario: PolyStrata anuncia el modelo servido

- **GIVEN** el servicio `polystrata.service` en marcha
- **WHEN** se ejecuta `GET http://127.0.0.1:8082/v1/models`
- **THEN** la respuesta `200` incluye el modelo local servido
- **AND** el id coincide con el configurado en `gateway.yaml` para las rutas `local-*`

#### Scenario: Contexto de al menos 200k tokens disponible

- **GIVEN** el modelo local servido por PolyStrata
- **WHEN** se consulta su ventana de contexto en `GET /v1/models` o `/health`
- **THEN** el valor declarado es `262144`
- **AND** es suficiente para el requisito duro de ≥200000 tokens

### Requirement: Hardening del PLE sin esperas de disco

El arranque de PolyStrata SHALL mantener la tabla PLE fuera de lecturas aleatorias del SSD SATA (RAM o NVMe), con memlock ilimitado y watchdog holgado, de forma que no aparezcan hilos en `state D` ni esperas de I/O durante la inferencia.

#### Scenario: Arranque estable con PLE en RAM o NVMe

- **GIVEN** `polystrata.service` arrancado con el perfil endurecido
- **WHEN** se completan peticiones de humo y de contexto largo
- **THEN** el log no muestra esperas de disco (`threads waiting on the disk (state D)`) ni errores del watchdog
- **AND** la tabla PLE está en RAM o en NVMe, no en el SSD SATA

#### Scenario: Memlock efectivo

- **GIVEN** la unidad `polystrata.service` en marcha
- **WHEN** se inspecciona `/proc/<pid>/limits` del motor
- **THEN** `Max locked memory` es `unlimited`
- **AND** el motor confirma que la tabla o los expertos quedan bloqueados en memoria según su configuración

### Requirement: No regresión de rendimiento frente a Strata 0.1.94

PolyStrata SHALL igualar o mejorar a Strata 0.1.94 en el protocolo de `docs/strata-vs-llamacpp.md` antes de sustituirlo como backend local.

#### Scenario: Benchmark comparable

- **GIVEN** PolyStrata en `:8083` y el protocolo standard-v1 más la pasada de ~205k con needle recall
- **WHEN** se ejecutan las mediciones n=3
- **THEN** decode y prefill quedan dentro o por encima del margen de ±5 % de Strata 0.1.94
- **AND** el needle recall a ~205k es correcto
- **AND** el pico de RAM no supera ~50 GB

### Requirement: Concurrencia configurable

La configuración de arranque de PolyStrata SHALL permitir habilitar varios slots (`parallel`/`--batch`) y acotar la cola (`--max-queue`/`--queue-timeout`) sin romper la API OpenAI-compatible.

#### Scenario: Varios slots configurados

- **GIVEN** `polystrata.service` configurado con más de un slot paralelo
- **WHEN** llegan peticiones concurrentes por `:8082/v1/chat/completions`
- **THEN** el servidor las atiende o rechaza con un estado HTTP definido dentro del timeout de cola
- **AND** el gateway puede aplicar failover ante rechazo o timeout
