# Spec Delta

## Purpose

Esta capacidad define el motor de inferencia local **STRATA**, un servidor OpenAI-compatible en `http://127.0.0.1:8082/v1` que sirve el modelo `qwen4-35b-a3b-ud-q4_k_xl` con 262144 tokens de contexto (`strata-qwen4.service`). Sustituye a la pila `llama-swap`/`llama-server` en `:9292` como backend local del gateway.

## Contractos

- `GET /v1/models` SHALL devolver un cuerpo con un modelo cuyo `id` es `qwen4-35b-a3b-ud-q4_k_xl`.
- El modelo SHALL exponer `max_context` (o `context_length`) `262144`.
- El endpoint de chat (`POST /v1/chat/completions`) SHALL ser compatible con la API de OpenAI.

## ADDED Requirements

### Requirement: Motor de inferencia local Strata

El sistema SHALL servir el modelo `qwen4-35b-a3b-ud-q4_k_xl` mediante STRATA en `http://127.0.0.1:8082/v1`, con una API compatible con OpenAI, y SHALL anunciarlo en `GET /v1/models`.

#### Scenario: Strata anuncia el modelo servido

- **GIVEN** el servicio `strata-qwen4.service` en marcha
- **WHEN** se ejecuta `GET http://127.0.0.1:8082/v1/models`
- **THEN** la respuesta `200` incluye un modelo con `id: qwen4-35b-a3b-ud-q4_k_xl`

#### Scenario: Contexto de al menos 200k tokens disponible

- **GIVEN** el modelo `qwen4-35b-a3b-ud-q4_k_xl` servido por Strata
- **WHEN** se consulta su ventana de contexto en `GET /v1/models`
- **THEN** el valor declarado es `262144`
- **AND** es suficiente para el requisito duro de ≥200000 tokens

### Requirement: Sustitución de llama-swap como backend local

STRATA SHALL ser el único backend de inferencia local de chat para la ruta `local-qwen4`, dejando `llama-swap` (`127.0.0.1:9292`) fuera de la pila local.

#### Scenario: llama-swap retirado

- **WHEN** se inventarían los backends locales de chat del gateway
- **THEN** ninguno apunta a `127.0.0.1:9292`
- **AND** el backend local de `local-qwen4` es `http://127.0.0.1:8082/v1`

#### Scenario: Caída de Strata no deja sin servicio

- **GIVEN** Strata parado
- **WHEN** llega una petición a `local-qwen4`
- **THEN** el gateway sirve la respuesta desde el backend cloud de respaldo
