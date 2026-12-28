# Delta de Especificación: switch-local-backend-to-polystrata

## MODIFIED Requirements

### Requirement: Ruta local de Qwen4 sobre Strata

El gateway SHALL exponer la ruta `local-qwen4` cuyo primer backend es `kind: static` con `base_url: http://127.0.0.1:8082/v1` y el `model` servido por PolyStrata (esperado `qwen4-35b-a3b-ud-q4_k_xl`), seguido de al menos un backend `static` de OpenRouter como respaldo. Las rutas `local-writer`, `local-coder`, `local-agent`, `local-dime` y `local-oneshot` SHALL usar el mismo backend local primario.

#### Scenario: Petición al modelo Qwen4 local resuelve contra Strata

- **GIVEN** un `gateway.yaml` con la ruta `local-qwen4` cuyo primer backend apunta a `http://127.0.0.1:8082/v1` con el `model` servido por PolyStrata
- **WHEN** llega una petición a la ruta `local-qwen4`
- **THEN** el gateway responde `200` desde PolyStrata
- **AND** la cabecera `x-gateway-backend` indica `http://127.0.0.1:8082/v1#<model>`

#### Scenario: Strata caído hace failover al backend OpenRouter

- **GIVEN** la ruta `local-qwen4` con PolyStrata (`:8082`) caído y un backend OpenRouter de respaldo
- **WHEN** llega una petición a la ruta `local-qwen4`
- **THEN** el gateway reintenta con el siguiente backend de la cadena
- **AND** la respuesta proviene del backend OpenRouter
- **AND** la cabecera `x-gateway-backend` indica el backend de OpenRouter usado
