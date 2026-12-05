# local-inference/embeddings Specification

## Purpose
Esta capacidad define un endpoint de embeddings dedicado y siempre residente en `127.0.0.1:9093` utilizando el modelo `bge-m3`, independiente de `llama-swap`.

## Requirements

### Requirement: Endpoint de embeddings dedicado y residente
El sistema SHALL proveer un endpoint de embeddings en `127.0.0.1:9093/v1/embeddings` con el modelo `bge-m3`.

#### Scenario: Successful embedding request
- **WHEN** se realiza un POST a `/v1/embeddings` con `{"model":"bge-m3","input":"hola"}`
- **THEN** el sistema responde con 200 y el cuerpo contiene `data[0].embedding` de 1024 dimensiones.

### Requirement: Independencia de llama-swap y retirada de Ollama
El endpoint de embeddings SHALL servirse desde un proceso `llama-server --embeddings` propio, siempre residente, sin depender de los ciclos de carga/descarga de llama-swap ni de `ollama.service`, y el volumen `ollama-data` MUST conservarse tras retirar el quadlet de Ollama.

#### Scenario: Embeddings con llama-swap parado
- **WHEN** `llama-swap.service` está parado y se solicita un embedding a `/v1/embeddings`
- **THEN** el servicio responde 200 con 1024 dimensiones.

#### Scenario: Embeddings y chat simultáneos
- **WHEN** `graphrag ask` pide embeddings en `:9093` y generación en `:9292` en la misma operación
- **THEN** ambas peticiones se atienden sin swap que descargue `bge-m3`.

#### Scenario: Ollama retirado
- **WHEN** el quadlet de Ollama se elimina y `ollama.service` se para
- **THEN** nada escucha en `:11434`, los embeddings siguen funcionando y `podman volume inspect ollama-data` existe.
