# Delta de Especificación: fix-404-failover-free-tier

## MODIFIED Requirements

### Requirement: Failover antes del primer token

Ante fallo de conexión, timeout, `429`, `5xx`, o un `403`/`404` de un backend del tier free (`openrouter_free`) **antes de emitir el primer byte**, el gateway SHALL reintentar con el siguiente backend de la cadena. Un `403` o `404` de un backend de pago (`openrouter_paid`) o de un backend `static` NO SHALL considerarse reintentable y SHALL devolverse al cliente tal cual. El resto de `4xx` distintos de `429` (p. ej. `401`) tampoco SHALL reintentarse.

**Scenarios:**

#### Scenario: Primario caído
- **GIVEN** `mech-writer` con el primario local caído y un fallback remoto
- **WHEN** llega la petición
- **THEN** intenta el primario, falla, y responde desde el fallback
- **AND** la respuesta incluye la cabecera `x-gateway-backend` con el fallback usado

#### Scenario: Primario OK
- **GIVEN** que el primario responde `200`
- **THEN** NO se usa el fallback
- **AND** `x-gateway-backend` indica el primario

#### Scenario: Todos los backends fallan
- **GIVEN** todos los backends caídos
- **THEN** responde `502` con un error estilo OpenAI

#### Scenario: Corte a mitad de stream
- **GIVEN** que el primario empieza a emitir y se corta
- **THEN** NO se reintenta (limitación documentada)
- **AND** se cierra el stream con error

#### Scenario: 403 de un modelo free hace failover
- **GIVEN** una ruta cuyo primer backend es `openrouter_free` y devuelve `403` ("not available in your region")
- **WHEN** llega la petición
- **THEN** el gateway reintenta con el siguiente backend (de pago o estático)
- **AND** la respuesta proviene del siguiente backend, no del 403

#### Scenario: 403 de un backend estático no hace failover
- **GIVEN** una ruta con dos backends `static` y el primero responde `403`
- **WHEN** llega la petición
- **THEN** el gateway devuelve el `403` al cliente sin reintentar
- **AND** el segundo backend no se contacta

#### Scenario: 404 de un modelo free hace failover
- **GIVEN** una ruta cuyo primer backend es `openrouter_free` y el endpoint roto devuelve `404`
- **WHEN** llega la petición
- **THEN** el gateway reintenta con el siguiente backend (de pago, CheaperInference o estático)
- **AND** la respuesta proviene del siguiente backend, no del 404

#### Scenario: 404 de un backend de pago o estático no hace failover
- **GIVEN** una ruta con dos backends `openrouter_paid`/`static` y el primero responde `404`
- **WHEN** llega la petición
- **THEN** el gateway devuelve el `404` al cliente sin reintentar
- **AND** el segundo backend no se contacta

### Requirement: Blacklist dinámica de modelos

El gateway SHALL marcar un modelo como no elegible durante `blacklist_cooldown_ms` cuando una petición dirigida a ese modelo devuelva `429`, un código `5xx`, un `403` o un `404` en un backend del tier free (`openrouter_free`) o un encabezado `Retry-After`, y SHALL compartir esa blacklist entre todas las rutas.

**Scenarios:**

#### Scenario: 429 marca el modelo
- **GIVEN** una petición a un modelo que responde `429`
- **WHEN** se procesa la respuesta
- **THEN** el modelo entra en blacklist durante `blacklist_cooldown_ms`

#### Scenario: 5xx marca el modelo
- **GIVEN** una petición a un modelo que responde `503`
- **WHEN** se procesa la respuesta
- **THEN** el modelo entra en blacklist

#### Scenario: 403 de un modelo free marca el modelo
- **GIVEN** una petición a un modelo `openrouter_free` que responde `403`
- **WHEN** se procesa la respuesta
- **THEN** el modelo entra en blacklist durante `blacklist_cooldown_ms`
- **AND** una petición posterior no vuelve a intentarlo

#### Scenario: 404 de un modelo free marca el modelo
- **GIVEN** una petición a un modelo `openrouter_free` que responde `404`
- **WHEN** se procesa la respuesta
- **THEN** el modelo entra en blacklist durante `blacklist_cooldown_ms`
- **AND** una petición posterior no vuelve a intentarlo

#### Scenario: Retry-After respetado
- **GIVEN** una respuesta con encabezado `Retry-After`
- **WHEN** se calcula el cooldown
- **THEN** el modelo queda en blacklist al menos durante el tiempo indicado

#### Scenario: Expiración del cooldown
- **GIVEN** un modelo en blacklist cuyo cooldown ha vencido
- **WHEN** se expande un backend dinámico
- **THEN** ese modelo vuelve a ser elegible

#### Scenario: Blacklist compartida
- **GIVEN** un modelo marcado en blacklist por una ruta
- **WHEN** otra ruta intenta usar el mismo modelo
- **THEN** el modelo sigue excluido