# Delta de Especificación: switch-local-backend-to-strata

## Contractos

Configuración de la ruta local de Qwen4 sobre Strata (reutiliza los tipos existentes `Route` / `Backend`, sin campos nuevos):

- `Route { name: "local-qwen4", backend: Vec<Backend> }`
- `Backend { kind: static, base_url: "http://127.0.0.1:8082/v1", model: "qwen4-35b-a3b-ud-q4_k_xl", timeout_ms: 600000 }`
- `Backend { kind: static, base_url: "https://openrouter.ai/api/v1", model: "<modelo-fallback>", api_key_env: "OPENROUTER_API_KEY", timeout_ms: 120000 }`

Ningún `Backend.base_url` de `gateway.yaml.example` SHALL contener `127.0.0.1:9292`.

## ADDED Requirements

### Requirement: Ruta local de Qwen4 sobre Strata

El gateway SHALL exponer la ruta `local-qwen4` cuyo primer backend es `kind: static` con `base_url: http://127.0.0.1:8082/v1` y `model: qwen4-35b-a3b-ud-q4_k_xl` (el nombre servido por STRATA), seguido de al menos un backend `static` de OpenRouter como respaldo.

#### Scenario: Petición al modelo Qwen4 local resuelve contra Strata

- **GIVEN** un `gateway.yaml` con la ruta `local-qwen4` cuyo primer backend apunta a `http://127.0.0.1:8082/v1` con `model: qwen4-35b-a3b-ud-q4_k_xl`
- **WHEN** llega una petición a la ruta `local-qwen4`
- **THEN** el gateway responde `200` desde Strata
- **AND** la cabecera `x-gateway-backend` indica `http://127.0.0.1:8082/v1#qwen4-35b-a3b-ud-q4_k_xl`

#### Scenario: Strata caído hace failover al backend OpenRouter

- **GIVEN** la ruta `local-qwen4` con Strata (`:8082`) caído y un backend OpenRouter de respaldo
- **WHEN** llega una petición a la ruta `local-qwen4`
- **THEN** el gateway reintenta con el siguiente backend de la cadena
- **AND** la respuesta proviene del backend OpenRouter
- **AND** la cabecera `x-gateway-backend` indica el backend de OpenRouter usado

### Requirement: Ausencia de rutas llama-swap

Ninguna ruta de `gateway.yaml.example` SHALL apuntar a `127.0.0.1:9292`, y las rutas que antes lo hacían SHALL estar retiradas o convertidas a solo-cloud.

#### Scenario: El ejemplo no apunta a llama-swap

- **GIVEN** el fichero `gateway.yaml.example` tras el cambio
- **WHEN** se busca `127.0.0.1:9292` en su contenido
- **THEN** no hay ninguna coincidencia

#### Scenario: Ruta local convertida a solo-cloud

- **GIVEN** una ruta `local-*` que apuntaba a `:9292` y que se conserva
- **WHEN** se carga la config
- **THEN** su cadena de backends no incluye `base_url: http://127.0.0.1:9292/v1`

### Requirement: Cobertura de la ruta nemotron-local

La ruta `nemotron-local` SHALL eliminarse o SHALL incluir al menos un backend cloud de respaldo; no SHALL quedar configurada únicamente con un backend local en `:9292`.

#### Scenario: nemotron-local ausente

- **GIVEN** la config tras el cambio
- **WHEN** se busca la ruta `nemotron-local`
- **THEN** no existe ninguna ruta con ese `name`

#### Scenario: nemotron-local con fallback cloud

- **GIVEN** que se conserva la ruta `nemotron-local`
- **WHEN** se carga la config
- **THEN** su lista `backend` contiene al menos un backend cloud (p. ej. OpenRouter)
- **AND** el failover está garantizado ante caída del backend local
