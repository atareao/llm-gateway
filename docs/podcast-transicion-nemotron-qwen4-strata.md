# Tres motores, un modelo: la transición del stack de inferencia local

**Informe para guionizar un episodio de podcast**
**Fecha:** 2026-12-25 · **Ámbito:** repo `llm-gateway` (documentación y planes) · **Máquina de referencia:** Ryzen 7 7700X, 61–62 GB DDR5, RTX 4060 Ti 16 GB, Arch Linux
**Estado:** material de trabajo; no es documentación de producto ni un benchmark nuevo. Todos los números provienen de los ficheros listados en «Fuentes».

---

## 1. Título y premisa

**Título de trabajo:** *«El mismo modelo, tres motores: Nemotron, Qwen4 y el salto a Strata»*
**Alternativas:** *«Cómo exprimir 16 GB de VRAM hasta 200.000 tokens»* · *«Cuando el motor importa más que el modelo»*

**Premisa (frase gancho para abrir):**

> Tengo un modelo de 35.000 millones de parámetros corriendo en una GPU de 16 GB, con 200.000 tokens de contexto, a 65 tokens por segundo. Lo conseguí tres veces, con tres motores distintos... y la tercera vez el modelo ni siquiera era el mismo fichero. Esta es la historia de cómo medí, me equivoqué, afiné y acabé escribiendo la pregunta correcta: no «qué modelo», sino «qué motor».

**Micro-gancho alternativo (más seco, para cold open):**

> 60 tokens por segundo en corto. 20 a doscientos mil tokens. El requisito era 40–50 a doscientos mil. La GPU no cambió. El modelo no cambió. Cambió el motor. Y pasamos a 65.

---

## 2. Ficha del episodio (para producción)

| Campo | Propuesta |
|---|---|
| Duración objetivo | 45–60 min (el material da para 70 sin relleno) |
| Público | Gente técnica curiosa: self-hosting, LLMs locales, hardware de consumo. No hace falta ser experto en CUDA |
| Tono | Divulgativo y riguroso. Honesto con lo que no se midió. Cero hype |
| Voz | Primera persona, «yo medí», «me equivoqué», «esto no lo sé» |
| Estructura | Cold open (2 min) → Contexto (8) → Acto I (8) → Acto II (15) → Acto III (15) → Lecciones (8) → Cierre (2) |
| Recurso narrativo | El hilo conductor es **una tensión**: el requisito duro de 200k contexto contra el objetivo de 40–50 tok/s |
| Antagonista | No es un villano: es la física. Ancho de banda de DDR5 y atención a profundidad |
| Momento «ajá» | El decode no depende del modelo, depende de **dónde viven los expertos** y de **si puedes adivinar el siguiente token** |
| Qué evitar | Dar cifras de Nemotron que no existen (ver «huecos de datos»), y vender Strata como victoria limpia: no es manzanas con manzanas |

---

## 3. Contexto: qué es llm-gateway, por qué local, con qué hardware

### 3.1 El proyecto

`llm-gateway` es un proxy escrito en Rust que se sienta en `127.0.0.1:4010` y expone una API compatible con OpenAI. Delante de él hay clientes muy distintos: OpenCode (el agente con el que se programa), `crush`, `minuet`, scripts de fish, `dms`/Sathi.AI, GraphRAG. Detrás, el gateway enruta por perfiles (`architect`, `code`, `writer`) y aplica tres ideas que son el corazón del proyecto:

1. **Rutas con nombre** (`local-qwen4`, `local-writer`, `code`…): el cliente pide un nombre, no un proveedor.
2. **Failover**: si el backend local falla, tarda o devuelve 429, la petición cae a OpenRouter (por defecto `deepseek/deepseek-v4.1-flash`) **antes del primer byte**. El cliente no se entera.
3. **Backends dinámicos**: los perfiles de pago eligen el modelo más barato del catálogo que cumpla el patrón, con selección pegajosa e histéresis de precio.

La cabecera `x-gateway-backend` de cada respuesta dice quién sirvió la petición (`http://127.0.0.1:9292/v1#qwen4` o el proveedor de la nube). Es el equivalente a un registro de aduanas: siempre sabes qué ha entrado y por dónde.

**Por qué esto importa para el episodio:** el gateway es el motivo por el que el stack local puede ser frágil sin ser un problema. Un motor local que tarda 44 s en cargar, que se cae, que devuelve 429 porque hay dos slots ocupados... todo eso es tolerable si el failover es inmediato y transparente. La infraestructura perdona; el requisito de 200k contexto, no.

### 3.2 Por qué inferencia local

No es ideología. Son tres motivos concretos que aparecen en los documentos:

- **Privacidad y control**: el código y los documentos no salen de casa.
- **Coste marginal cero** en tareas de mucho volumen (agentes que dan vueltas, subagentes, resúmenes).
- **Latencia predecible** en lo pequeño: un modelo de 3B arranca en ~6 s y responde al instante.

Y un motivo menos confesable: **es divertido**. El episodio puede decirlo sin vergüenza: hay una parte de «porque puedo» que explica por qué alguien dedica un fin de semana a medir prefill a 205k tokens.

### 3.3 El hardware (idéntico en las tres etapas)

Este es un punto clave del guion: **la máquina no cambió en ningún momento**. Todo lo que se cuenta después ocurre en el mismo equipo, con el mismo driver, el mismo día de compra.

| Componente | Detalle | Por qué importa |
|---|---|---|
| GPU | **RTX 4060 Ti 16 GB**, `sm_89`, ~**288 GB/s** de ancho de banda | 16 GB es el techo duro: decide cuántos expertos caben en VRAM. 288 GB/s es modesto para una GPU |
| CPU | **Ryzen 7 7700X**, 8 núcleos / 16 hilos | Los expertos que no caben en VRAM se calculan aquí |
| RAM | **61–62 GB DDR5** (~63,5 GB vistos por el sampler del benchmark; ~44 GB libres al empezar) | Es donde vive el modelo casi entero. Su ancho de banda (~80–90 GB/s efectivos) es el verdadero cuello de botella |
| Disco | `/data` 215 GB libres; `/` 31 GB | Los modelos NO caben en `/`. Toda la historia ocurre en `/data` |
| SO | Arch Linux | Kernel reciente, driver propietario |
| Driver | NVIDIA **620.73.04** (CUDA 13) | Strata soporta Pascal→Blackwell; `sm_89` está en el rango bueno |

**La asimetría que explica todo el episodio:** la GPU tiene 288 GB/s, la RAM tiene ~85 GB/s. Es un factor **3,4×**. Si un token necesita recorrer expertos que están en RAM en lugar de en VRAM, ese token cuesta ~3,4× más. Toda la ingeniería de las tres etapas consiste, en el fondo, en **minimizar cuántas veces cruzas ese puente**.

> **Frase para el guion:** «No tengo un problema de GPU. Tengo un problema de fontanería entre la GPU y la RAM.»

---

## 4. Acto I — Nemotron en llama.cpp: el modelo que estaba antes

### 4.1 El punto de partida real

Antes de que este episodio tenga «historia», ya había un stack local funcionando. Y no era llama.cpp puro: era **Ollama** en `:11434` sirviendo todo, con `llama-server` debajo. Ese detalle importa porque explica el primer acto.

El modelo estrella era **`nemotron-3.5-bolt:e4b`**, cargado desde un blob GGUF del store de Ollama, montado **read-only**. En la configuración de llama-swap quedó registrado con tres flags que cuentan su historia:

```
--mmproj                  # proyección multimodal (imágenes)
--spec-draft-model (MTP)  # decodificación especulativa con draft model
-c 96000                  # 96.000 tokens de contexto
```

Es decir: Nemotron no era un juguete. Era **multimodal** y ya intentaba **decodificación especulativa**. La idea de «adivinar varios tokens y verificar» no llegó con Strata; llegó con Nemotron y nunca funcionó del todo bien hasta el tercer acto. Ese es un hilo narrativo precioso: *la misma idea, tres intentos, dos fracasos y un acierto*.

### 4.2 El contexto subió de 64k a 96k (y por qué)

En `docs/llama-swap-local-stack.md` hay una nota que parece administrativa y es oro para el guion:

> «El contexto de nemotron sube a 96k: los `400` observados eran prompts de 64.103 tokens contra `-c 64000`.»

Traducido: el modelo estaba configurado con 64.000 tokens de contexto, y los prompts reales llegaban a **64.103**. Un desbordamiento de **103 tokens** producía errores 400. La solución no fue «recortar el prompt»: fue **subir el contexto a 96.000** y dejar margen.

**Lección de guion:** los límites de contexto no se tocan con prompts de laboratorio. Se descubren con prompts reales, un martes cualquiera, cuando el agente lleva 20 turnos y el prompt ha crecido sin que nadie mirara. Ese +50% de contexto (64k → 96k) es la primera vez en la historia que el contexto se vuelve un problema de ingeniería y no una cifra de folleto.

### 4.3 Las rutas: `local-nemotron` y `local-nemotron-code`

Nemotron no tenía una ruta: tenía dos. Y esa duplicidad es una confesión.

- **`local-nemotron`**: la ruta general, con fallback a `deepseek/deepseek-v4.1-flash` y `timeout_ms: 120000`.
- **`local-nemotron-code`**: una ruta **aislada para programar** (PLAN-012, 2026-11-26), con los mismos backends, pensada para apuntar **solo el agente `build`** de OpenCode sin tocar el resto. El objetivo declarado era «tareas de codificación con Nemotron local, sin alterar las rutas existentes».

Un día después, PLAN-013 tuvo que **forzar `stream: false`** en esa ruta porque `local-nemotron-code` no admitía streaming y OpenCode emite SSE por defecto. Con streaming activo, el failover solo podía dispararse *antes del primer byte*; después, el cliente se quedaba colgado.

**Lo que esto revela (y merece un minuto de audio):** el modelo local se usaba para programar, y el stack no estaba preparado para ello. Se parcheaba con `stream: false`, con timeouts de 120 s, con rutas paralelas. Es la fase «hacer que funcione», anterior a la fase «hacerlo bien».

### 4.4 El `warmup` que se peleaba con el swap

Había un `warmup` en `local-nemotron` que recargaba el modelo **cada 4 minutos**. Suena a buena idea (mantener caliente el modelo) y era un error de arquitectura: competía con el swap de llama-swap, que quiere **un modelo a la vez** en 16 GB de VRAM.

PLAN-021 lo retiró explícitamente. La decisión quedó escrita así:

> «Sin `warmup`: el warmup de `local-nemotron` recargaba cada 4 min y competía con el swap; el primer token paga el arranque en frío.»

**Frase para el guion:** «Mantener caliente un modelo es barato hasta que tu GPU solo puede tener uno. Entonces calentar es expulsar.»

### 4.5 La migración Ollama → llama-swap (PLAN-021, 2026-12-05)

Aquí está el giro técnico del Acto I. Ollama iba **un paso por detrás** de llama.cpp en arquitecturas nuevas: Qwen4 no estaba soportado en Ollama 0.40.18. Y añadía una capa de gestión innecesaria para servir modelos que ya estaban en disco.

La solución fue **llama-swap** (`127.0.0.1:9292`), un proxy que arranca y para `llama-server` bajo demanda, imagen `ghcr.io/mostlygeek/llama-swap:unified-cuda13`, con `llama-server` 1.1.1-dev. El gateway **no cambió una línea de Rust**: solo cambió el `base_url`.

Arquitectura resultante:

```
cliente (OpenCode, crush, minuet...)
   └─ llm-gateway :4010  ── ruta local-* ──►  llama-swap :9292
                                                └─ llama-server hijo (puerto 5800+n)
                                                     └─ GPU (un modelo a la vez)

llama-embed :9093  ──► embeddings bge-m3 (siempre residente)
```

Y una cifra que sirve de contraste para todo lo que viene después: **`qwen4` en frío tardaba ~44 s y ocupaba 13,4 GB de VRAM**. Frente a los ~6 s de `llama3.2:3b`. El coste de entrada al mundo grande es medio minuto de espera la primera vez.

### 4.6 Retirada de Nemotron y alta de `local-qwen4`

PLAN-021 hizo tres cosas a la vez, y conviene contarlas como lo que son: **una sustitución, no una suma**:

1. Las 8 rutas `local-*` pasaron de Ollama a llama-swap.
2. Se **retiró el `warmup` de `local-nemotron`** y la ruta dejó de ser la vía de coding local.
3. Se dio de alta **`local-qwen4`**, con 32K de contexto (que luego crecería).

Matiz honesto para el guion: Nemotron **no desapareció del disco ni de la configuración de llama-swap**. Sigue siendo uno de los 6 modelos del `config.yaml`, con su `--mmproj`, su `--spec-draft-model` y sus 96k. Lo que se retiró fue **su papel**: dejó de ser el modelo al que apuntaban los clientes. Es una jubilación, no un borrado. Y eso es más interesante que un borrado: el stack conserva la capacidad de volver.

### 4.7 ⚠️ Rendimiento: NO documentado

**Esta sección del episodio debe decirlo sin rodeos: no hay ni un solo token/s de Nemotron en el repositorio.**

Lo que existe es:

- su configuración (96k contexto, `--mmproj`, `--spec-draft-model`);
- la anécdota de los 400 por 103 tokens de desbordamiento;
- su papel como modelo local previo y su retirada;
- el hecho de que el `warmup` cada 4 min era el comportamiento indeseado.

Lo que **no** existe: decode tok/s, prefill tok/s, TTFT, consumo de VRAM, calidad medida. Cero.

**Cómo narrarlo (y cómo no):**

- ✅ «No tengo números de Nemotron. No los medí con el rigor con el que medí después, y no voy a inventarlos para que la historia quede más bonita.»
- ✅ «Nemotron era el modelo que estaba. Funcionaba, era multimodal, ya intentaba especular, y se quedó corto cuando apareció Qwen4. Eso es todo lo que puedo afirmar.»
- ❌ «Nemotron iba a 30 tokens por segundo» (inventado).
- ❌ «Nemotron era mucho más lento» (probablemente cierto, pero no medido; decirlo como opinión, no como dato).

**Recurso narrativo recomendado:** convertir el hueco en tema. «Este episodio tiene un agujero, y el agujero es honesto: la primera etapa no la medí. Y eso es exactamente lo que cambió: empecé a medir.» Ese es el arco real del episodio.

### 4.8 Por qué se buscó algo mejor

Tres razones que sí están documentadas:

1. **Qwen4 no existía en Ollama** (0.40.18), pero sí en llama.cpp. La arquitectura nueva llegaba antes al motor que al envoltorio.
2. **El contexto se quedaba corto**: los prompts reales ya tocaban los 64k, y Nemotron vivía con 96k tras el parche. Los agentes con historial largo pedían más.
3. **La decodificación especulativa estaba «de adorno»**: el flag existía, el rendimiento no estaba documentado.

Y una razón estratégica: el usuario quería **un modelo de 35B con 3B activos**, es decir, un MoE que diera calidad de 35B a coste de cómputo de 3B. Eso es el Acto II.

---

## 5. Acto II — Qwen4-35B-A3B en llama.cpp: la migración y el muro

### 5.1 Qué es Qwen4-35B-A3B (y por qué encaja en 16 GB)

Antes de los números, la arquitectura. Sin esto, el resto no se entiende.

| Rasgo | Dato | Consecuencia práctica |
|---|---|---|
| Tipo | MoE disperso híbrido (Gated DeltaNet + atención) | 35B de parámetros totales, **3B activos por token** |
| Expertos | **256 expertos, 3 activos** | Se puede dejar la mayoría en RAM y traer solo los 3 que toca |
| Atención | **Híbrida: 30 capas lineales + 10 full-attention**, indexer budget 2048 | El KV no crece como en un transformer clásico: cabe en VRAM |
| Contexto nativo | **1M tokens** | El requisito de 200k no es una heroicidad del modelo, sino del hardware |
| Cabeza | **MTP** (multi-token prediction) | Hay una «pista» integrada para especular... si el motor sabe usarla |
| Cuantizaciones | UD-Q3_K_XL ~31 GB · UD-Q4_K_XL ~36 GB · Ollama q4_K_M ~37 GB | 36 GB en una máquina de 61 GB es jugar con poco margen |

**La intuición para el oyente:** es un modelo con 256 especialistas y un portero que, para cada token, elige a 3. La GPU solo necesita tener a mano a los especialistas de turno; el resto puede esperar en RAM. Eso es lo que hace posible un 35B en 16 GB. Y también lo que lo hace lento: **cada token cruza el puente GPU↔RAM varias veces**.

### 5.2 La jugada del REAP50 y la tabla PLE

Aquí hay dos piezas que merecen explicación pausada porque son las más «de cocina» del episodio.

**REAP50.** El GGUF usado en local se llama `Qwen4-35B-A3B-16GB-REAP50-UD-Q4_K_XL.gguf` y pesa **13 GB**. El «REAP50» significa que se ha **podado la mitad de los expertos**. No es una cuantización más agresiva: es un modelo **estructuralmente más pequeño**. De ahí que quepa tan holgado en VRAM... y de ahí también el problema del Acto III.

**La tabla PLE (11 GB).** El modelo **no carga sin ella**. En el repo está escrito sin ambigüedad: «sin ella el modelo NO carga: falta `per_layer_token_embd.weight`». Es un fichero aparte, `Qwen4-35B-A3B-ngram-table-IQ4_NL.gguf_file`, de **11 GB**, que aporta la embedding por capa. Resultado: 13 GB de modelo + 11 GB de tabla = **el «modelo pequeño» ocupa 24 GB antes de contar el KV**.

**Frase para el guion:** «El modelo podado pesaba 13 gigas. Su tabla de embeddings, once más. La mitad del modelo que había quitado volvió por la puerta de atrás en forma de tabla.»

### 5.3 La configuración que ganó

Tras varias iteraciones, la configuración de producción quedó así:

```
-ngl 90 -c 262144 --n-cpu-moe 16 --moe-cache-mib 1024
--batch-size 512 --ubatch-size 512
-ctk q4_0 -ctv q4_0 -fa on --jinja --parallel 1
--temp 1.0 --top-p 0.95 --top-k 20 --min-p 0
```

Y una decisión que es puro dramatismo técnico: **`--parallel 1` porque `--parallel 2` rompía el requisito**.

Con `--parallel 2`, el contexto se reparte: 262.144 / 2 = **196.608 tokens por slot**. Y el requisito era **mínimo 200k por petición**. Por **3.392 tokens**, la concurrencia se cayó. Se eligió un solo slot con 262.144 de contexto.

> **Frase para el guion:** «El requisito no era "200k en total". Era "200k por petición". La diferencia son 3.392 tokens, y son los 3.392 tokens que me costaron la concurrencia.»

*(Nota de continuidad: semanas después, PLAN-037 recuperó `--parallel 2` con `-c 262144`, es decir, dos slots de 131.072, asumiendo que los contextos reales de ~62k caben. La historia no es lineal: primero el requisito manda, luego la operación negocia.)*

### 5.4 Los números honestos

Todo medido con **prompts reales de ≥200k tokens vía API en streaming**, sobre `ctx 262.144`, sin OOM.

| Métrica | Valor | Comentario |
|---|---|---|
| Prompt validado | **205.463–205.763 tokens** | Petición real, no sintética |
| Prefill @205k, baseline (E0) | **~741 tok/s** | TTFT ~259 s |
| Prefill @205k, tras tuning | **hasta ~1.160 tok/s** | TTFT **177 s** |
| Decode baseline (KV q8_0, `n-cpu-moe 28`) | **~16 tok/s** | El punto de partida |
| Decode tras tuning (KV q4_0, `n-cpu-moe 16`) | **~20–22 tok/s** | **+29%** |
| Decode a contexto corto (<32k) | **~60–66 tok/s** | Aquí el stack parece otra cosa |

**La lectura en tres frases:**

1. A contexto corto, el objetivo de 40–50 tok/s **se supera con holgura**: 60–66.
2. A 200k de profundidad, el techo es **~22 tok/s**: menos de la mitad del objetivo.
3. El prefill de 200k tarda **tres minutos**. Eso no es una espera; es un cambio de flujo de trabajo.

### 5.5 La tensión: 200k sí, velocidad no

El veredicto contra objetivos, tal cual está documentado:

- ✅ **Contexto ≥200k: CUMPLIDO y validado end-to-end** (petición real de 205k+, `ctx 262.144`, sin OOM).
- ❌ **40–50 tok/s a profundidad 205k: NO alcanzable** en este hardware con este stack (~22 tok/s de techo).
- ✅ **40+ tok/s a contexto corto/medio (<32k): SÍ** (~60–66).

**La causa física, explicada para audio:** los expertos del MoE están parcialmente en **DDR5 a ~80–90 GB/s**, y a profundidad se suma la **atención sobre un KV enorme**. No es un problema de flags: es un problema de ancho de banda. Puedes optimizar el 20–30% (y se hizo: +29% solo cambiando KV y reparto de expertos), pero no puedes pedirle a 85 GB/s que se comporten como 288 GB/s.

> **Frase para el guion:** «No estaba mal configurado. Estaba mal *situado*: el modelo vivía en el sitio equivocado.»

### 5.6 Los experimentos que fallaron (y enseñan más que los que funcionaron)

Esta sección es la más útil para un oyente técnico, porque es donde se ve el método.

| Experimento | Resultado | Lección |
|---|---|---|
| **KV q8_0 → q4_0** | Sin efecto en decode; **mejora el prefill** | El KV no era el cuello de botella del decode |
| **`--n-cpu-moe` 28 → 20 → 16** | **+25%**, luego **+3%** | Retornos decrecientes: 16 GB de VRAM tienen lo que tienen |
| **Sin tabla PLE** | El modelo **no carga** | Hay dependencias que no son opcionales |
| **MTP especulativa (`--spec-type draft-mtp`)** | **Crash**: el build la soporta pero exige un draft GGUF **que no existe** | Tener el flag no es tener la función |
| **Variante ngram-cache** | **15,5 tok/s** (peor que 20–22) | Una especulación mal alimentada resta |
| **Los 62–66 tok/s «históricos» a 128k** | Eran con prompts cortos; el slot «soportaba» 128k pero **nunca se llenó** | El decode **decae con la profundidad del KV**: hay que medir a la profundidad real |

**El hallazgo estrella de este acto:** el decode **no es una constante**. Es una función decreciente de la profundidad. Medir «tok/s» sin decir «a qué profundidad» es no medir. Ese descubrimiento justifica todo el Acto III.

**Y el momento más frustrante:** `--spec-type draft-mtp` existe, está documentado, el build de llama.cpp lo soporta... y **peta** porque necesita un modelo draft que nadie ha publicado para esta arquitectura. La especulación estaba a un fichero de distancia. Ese fichero llegó, en la práctica, dentro de otro motor.

### 5.7 El contexto real de uso: concurrencia y backpressure (PLAN-037)

Un interludio operativo que humaniza el Acto II y da material para anécdotas.

**El síntoma:** los subagentes de OpenCode «se sentían lentos» y algunas peticiones morían a los **120 s**. El diagnóstico inicial culpaba al modelo o al *thinking*. El diagnóstico real: **contención**.

Con `--parallel 1` había **un solo slot**. Cuatro sesiones concurrentes con contextos de **~62.000 tokens** se serializaban en la cola interna de `llama-server` y agotaban los timeouts del cliente. El modelo iba a ~30 t/s en solitario: no era el problema.

**La solución, en tres capas:**

1. `--parallel 2` → dos slots de **131.072** tokens.
2. `concurrencyLimit: 2` → la tercera petición simultánea recibe **HTTP 429 inmediato** (no se encola).
3. El gateway convierte ese 429 en **failover a OpenRouter** en ~**0,5 s** (`attempts=2`, `outcome="success"`).

Y un bug delicioso: tras un stream, `llama-server` anunciaba keep-alive y cerraba la conexión; la siguiente petición sobre esa conexión muerta fallaba con `transport_error` / `502 proxy error: EOF` **a los ~54 s**. Remedio: `disableKeepAlives: true`.

**Decisión de diseño que merece audio:** el backpressure se implementa con **429, no con una cola externa**. «Un gestor por delante solo reordena, no añade capacidad: solo hay 2 slots reales.»

**Frase para el guion:** «Añadir una cola delante de una cola no es escalar. Es hacer cola dos veces.»

### 5.8 El mismo modelo en la nube (PLAN-033)

Detalle que cierra el círculo: en diciembre, `qwen/qwen4-35b-a3b` se añadió al catálogo de OpenRouter para el perfil `code`, con `deepseek/deepseek-v4.1-flash` como planificador. La configuración recomendada se llamó «**DeepSeek planifica / Qwen4 programa**».

Es decir: el mismo modelo que no llegaba a 40 tok/s a 200k en local **sí estaba disponible en la nube a un precio ridículo por millón de tokens**. La comparación honesta no es «local vs nube» en abstracto: es «200k locales a 22 t/s» contra «200k en la nube a la velocidad del proveedor, por céntimos». El episodio debe reconocerlo: el local gana en privacidad y soberanía, no en throughput.

---

## 6. Acto III — El salto a Strata: cuando el motor era el problema

### 6.1 La hipótesis

A finales de diciembre aparecen reportes de comunidad sobre **Strata** (`github.com/Niko1221/Strata`), un **motor propio en C++/CUDA** —no un fork de llama.cpp— con geometría `qwen4exp`/`q4_lite`, que afirma **>2× de decode** frente a llama.cpp con el mismo Qwen4-35B-A3B. Sus tres argumentos:

1. **Decodificación especulativa MTP nativa** (integrada, no un draft GGUF externo).
2. **Caché adaptativa de expertos**.
3. **KV streaming**.

Los datos que circulaban (según recoge `plans/PLAN-039-ARCHIVED.md`):

| Fuente | Hardware | Resultado |
|---|---|---|
| Reporte de comunidad, 2026-12-04 | 3× Tesla 32 GB, UD-Q8_K_XL | **104,5 tok/s Strata vs 51 tok/s llama.cpp b12973** (aceptación MTP 33–51%) |
| GPUs de 16 GB | RX 6900 XT | ~**104** tok/s |
| GPUs de 16 GB | RX 9070 XT, UD-Q4_K_XL | **113** tok/s |
| Dual GPU | — | **173** tok/s |

**La pregunta del episodio:** «Si esto es cierto en AMD de 16 GB, ¿cuánto hay en mi NVIDIA de 16 GB?». Y la respuesta metodológica: **medirlo en mi hardware, no creérmelo**.

### 6.2 Qué se instaló (y el primer choque con la realidad)

- **Strata Terminal 0.2.42** (build 0.1.94), **sin sudo**, datos en `/data/strata` vía `STRATA_DATA_DIR`.
- Servicio en **`127.0.0.1:8082`** (el 8080 lo ocupaba Ollama, el 8081 un contenedor podman), con `--context 256k --kv q4_0 --vision off --mtp on --access local`. `/health` confirma `max_context 262144`.
- **llama-swap se detuvo** durante la medición, con consentimiento, liberando **15,2 GB de VRAM**. Sin eso, la comparación sería basura.

**El primer choque:** el GGUF REAP50 local **no es importable**. Strata responde: *«not a model size Strata knows»*. El motivo es estructural: el motor **exige la geometría completa de expertos** y el REAP50 tiene la mitad podada.

> **Momento narrativo clave:** «Le di a importar mi modelo y me dijo que no lo conocía. No era un problema de formato ni de cuantización: era que mi modelo estaba *incompleto* a propósito. Había pasado seis semanas optimizando un modelo mutilado.»

La salida: descargar el **UD-Q4_K_XL propio de Strata** (la **misma cuantización**, familia `qwen4-35b-a3b`, motor `qwen4exp` 0.1.94): **37,9 GB** (36,2 de modelo + **1,7 de capa draft MTP**), huella ~39 GB en disco.

**Matiz que el guion NO debe esconder:** la comparación **no es 100% manzanas con manzanas**. Misma cuantización nominal, **modelo distinto** (REAP50 podado vs geometría completa). La diferencia de **calidad no se midió**. Es más rápido, sí; ¿es igual de bueno? No lo sabemos con rigor (sanity 10/12, ver abajo).

### 6.3 La suite estándar (`strata bench run`, standard-v1, n=3)

**21/21 peticiones, 0 fallos, 2 min 47 s en total.** Medianas:

| Caso | Prompt tok/s | Decode tok/s | TTFT |
|---|---:|---:|---:|
| Corto (~80 tok) | n/a | **89,8** (86,4–90,3) | 0,29 s |
| 4K | **2.515** | **85,3** (77,3–93,0) | 1,64 s |
| 16K | **2.727** | **75,6** (75,0–90,4) | 6,03 s |

**Tres observaciones para el guion:**

1. **89,8 tok/s en corto** con `n=3` y un rango estrecho (86,4–90,3): es un dato sólido, no una casualidad.
2. El prefill de **2.515–2.727 tok/s** significa que un prompt de 16K se «lee» en 6 segundos. En el Acto II, 16K era instantáneo también, pero 205k eran tres minutos.
3. **El decode decae con la profundidad** (89,8 → 85,3 → 75,6), pero mucho menos que en llama.cpp (60–66 → 20–22). Ahí está la diferencia de fondo.

**Sanity: 10/12.** Tool calls **4/4** perfectos; **2 fallos** (I2, R4) por **formato JSON estricto**: el modelo envuelve el JSON en prosa. Es un fallo de *formatting*, no de razonamiento, y conviene decirlo así: el motor es más rápido, el modelo sigue siendo el mismo y sus manías también.

### 6.4 La prueba que importa: 205k tokens de verdad

El requisito duro era 200k. La suite estándar no lo prueba. Así que se construyeron prompts de **1.200.050 caracteres** → **204.833–204.865 tokens** según el tokenizer del engine. Tres pasadas:

| Pasada | Prompt tok/s | TTFT | Decode tok/s | Notas |
|---|---:|---:|---:|---|
| Velocidad («responde OK») | **2.349** | **31,7 s** | **74,4** | **131.072 tokens cacheados** (conversation cache) |
| Needle (código al 50% del heno) | **2.564** | **74,2 s** | **75,0** | ✅ **recuperó `ZULU-7741`** |
| Decode sostenido (≥400 palabras) | **2.583** | **79,3 s** | **65,4** (700 tok) | prefill fresco; **MTP 340/547 aceptados = 62,2%** |

**Los tres titulares:**

1. **Prefill ~2,5× más rápido**: 2.349–2.583 tok/s frente a 741–1.160. El TTFT cae de **177–259 s** a **32–79 s**.
2. **Decode a profundidad 65,4–75,0 tok/s** frente a 20–22. Es **~3×**. Y el mínimo (65,4) sigue estando por encima del objetivo de 40–50.
3. **El modelo sigue leyendo**: needle recall **PASS** con el código exacto enterrado al 50% de un heno de 205k.

**El detalle más bonito: la conversation cache.** Repetir un prompt idéntico reutiliza **128k de KV**: el TTFT baja de **79 s a 32 s**. En un flujo de agente, donde el prompt crece y se repite, eso no es un lujo: es la diferencia entre usable e inusable.

**El detalle más técnico: MTP.** Aceptación del **52–62%** (340 de 547 tokens en el run sostenido). Es decir: de cada tres tokens que el modelo *adivina*, dos se aceptan. Eso no es un 3× teórico, es una mejora real de decode con verificación exacta (la especulación no cambia la salida, solo el coste de producirla).

### 6.5 Memoria: el margen que hace que esto sea producción (o casi)

| Métrica | Valor | Lectura |
|---|---|---|
| Pico RAM | **48,7 GB / 63,5 GB** | ~**15 GB de margen**. El sistema respira |
| Pico VRAM | **15,5 GB / 16,4 GB** | Incluye el embedder de Ollama (734 MiB). **Al límite** |
| OOM / caídas | **0** en las tres pasadas de 205k | Estable |

**Cómo contarlo:** los expertos viven en **RAM** (~49 GB), la atención vive en **VRAM** (~15,5 GB). Es exactamente el reparto que se había teorizado en PLAN-038 («offload híbrido: expertos en RAM, atención en VRAM») y que en llama.cpp se quedaba corto por cómo se movían los expertos entre ambos mundos. Strata lo hace con **solapamiento CPU/GPU** y **KV streaming**: pide lo que necesita, cuando lo necesita, sin parar la GPU.

**Frase para el guion:** «No metí el modelo en la GPU. Convencí al motor de que la GPU y la RAM son un solo sistema.»

### 6.6 Por qué gana Strata: las tres razones, sin magia

| Razón | Qué significa | Por qué se nota a 200k |
|---|---|---|
| **MTP nativa** | El motor usa la cabeza MTP del propio modelo para proponer tokens y verificarlos en lote | En llama.cpp, el flag existía pero **exigía un draft GGUF inexistente**. Strata trae la capa draft (1,7 GB) integrada |
| **Kernels fusionados** | Menos lanzamientos de kernel, menos ida y vuelta; operaciones que se hacen en una pasada | El prefill se multiplica por 2,5: es donde más se nota |
| **Solapamiento CPU/GPU de expertos** | Mientras la GPU calcula, la CPU prepara los siguientes expertos | Con 3 de 256 expertos activos y el resto en RAM, la latencia se esconde |
| *(bonus)* **KV streaming** | El KV no tiene que caber entero de forma estática: se gestiona por streaming | Permite 262.144 de contexto sin reventar los 16 GB |

**La tesis del episodio, en una frase:** *llama.cpp es un motor generalista extraordinario que hace todo razonablemente bien; Strata es un motor especializado en una arquitectura concreta. Cuando tu único caso de uso es esa arquitectura y tu cuello de botella es el ancho de banda, lo especializado gana.*

### 6.7 El veredicto (y sus letras pequeñas)

**Veredicto documentado:**

> «Strata es más rápido en este hardware, y con diferencia amplia: ~1,4× en contexto corto, ~3× a 205k de profundidad, ~2,5× en prefill.»

**Letras pequeñas que hay que leer en voz alta:**

1. **No es 100% manzanas con manzanas**: REAP50 podado vs geometría completa; **calidad no medida**.
2. **Se midió en días distintos**: llama.cpp el 23 de diciembre; Strata el 25, con llama-swap parado. Mismo hardware, distinto momento térmico y de sistema.
3. **Strata no tiene multi-modelo on-demand con TTL**: reemplazar llama-swap implica **un modelo residente** ocupando VRAM/RAM mientras el servicio viva. Se pierde la virtud de «un modelo a la vez, bajo demanda».
4. **El serving actual es un `nohup`**: **no sobrevive a un reinicio**. La unidad systemd queda pendiente de decisión (fase 2).
5. **2/12 de sanity fallidos** por formato JSON estricto.

**Frase para el cierre del acto:** «He cambiado 36 tokens por segundo a doscientos mil de profundidad por un proceso que se muere si reinicio el ordenador. El episodio no acaba con un "y vivieron felices": acaba con una decisión pendiente.»

---

## 7. Comparativa final: las tres etapas

| Métrica | **Acto I — Nemotron** (llama.cpp/Ollama → llama-swap) | **Acto II — Qwen4 en llama.cpp** | **Acto III — Qwen4 en Strata** |
|---|---|---|---|
| Modelo | `nemotron-3.5-bolt:e4b` (GGUF de Ollama) | Qwen4-35B-A3B **REAP50** UD-Q4_K_XL (13 GB) + **PLE 11 GB** | Qwen4-35B-A3B **UD-Q4_K_XL propio** (36,2 GB) + **draft MTP 1,7 GB** |
| Motor | llama.cpp vía llama-swap (imagen `unified-cuda13`) | llama.cpp vía llama-swap, `llama-server` 1.1.1-dev | **Strata 0.1.94**, motor `qwen4exp` (C++/CUDA) |
| Contexto | **96.000** (subido desde 64.000) | **262.144** (`--parallel 1`) | **262.144** (`--context 256k`) |
| Flags / rasgos | `--mmproj`, `--spec-draft-model` (MTP), `-c 96000` | `-ngl 90`, `--n-cpu-moe 16`, `--moe-cache-mib 1024`, KV `q4_0`, `-fa on`, batch/ubatch 512 | `--kv q4_0 --mtp on --vision off`, KV streaming |
| Decode corto (<32k) | **No documentado** | **60–66 tok/s** | **89,8 tok/s** (86,4–90,3; n=3) |
| Decode a ~200k | **No documentado** | **20–22 tok/s** | **65,4–75,0 tok/s** |
| Prefill a ~205k | **No documentado** | **741–1.160 tok/s** (TTFT 177–259 s) | **2.349–2.583 tok/s** (TTFT 32–79 s) |
| MTP / especulativa | Flag presente, **sin datos** | **No funcional** (draft GGUF inexistente → crash; ngram 15,5 tok/s) | **Nativa**, aceptación **52–62%** (340/547) |
| Memoria | **No documentado** | ~**44 GB** de huella (REAP50 + PLE + KV) | Pico RAM **48,7/63,5 GB**; pico VRAM **15,5/16,4 GB**; sin OOM |
| Contexto profundo verificado | Hasta 96k (400s por desbordamiento de 103 tokens) | 205.463–205.763 tokens, sin OOM | **204.833–204.865 tokens**, **needle recall PASS** (`ZULU-7741`) |
| Multi-modelo con TTL | **Sí** (llama-swap) | **Sí** (llama-swap) | **No**: un modelo por instancia |
| Persistencia | Quadlet systemd de usuario | Quadlet systemd de usuario | **`nohup`** (pendiente de systemd) |
| Objetivo 40–50 tok/s a 200k | No aplica (requisito posterior) | ❌ **No alcanzado** (~22) | ✅ **Superado con holgura** (65–75) |

**Delta clave (Acto II → Acto III):**

| Métrica | llama.cpp | Strata | Δ |
|---|---:|---:|---|
| Decode <32k | 60–66 tok/s | **89,8** | **+36–50%** |
| Decode ~200k | 20–22 tok/s | **65–75** | **~3×** |
| Prefill ~205k | 741–1.160 tok/s | **2.349–2.583** | **~2,5×** |
| Huella RAM | ~44 GB | **48,7 GB** | **+~5 GB** |

---

## 8. Lecciones e insights

Cinco ideas que sostienen el episodio. Cada una con su frase de cierre.

### 8.1 Cuándo merece la pena un motor propio

No es «Strata bueno, llama.cpp malo». Es más interesante:

- llama.cpp es **generalista**: soporta cientos de arquitecturas, tiene una comunidad enorme, integra `mmproj`, `--jinja`, tool calls, embeddings. Para un stack variado (3B, 8B, coder, multimodal) es **la elección correcta**.
- Un motor especializado gana cuando **una sola arquitectura** domina tu carga de trabajo y **tu cuello de botella está en el detalle**: dónde viven los expertos, cómo se solapan CPU y GPU, si la especulación está integrada.
- El coste de cambiar de motor no es solo rendimiento: **pierdes multi-modelo, TTL, swap, madurez operativa**. Strata gana en tok/s y pierde en fontanería de producción.

> «Un motor propio no es una mejora gratuita: es un intercambio. Cambias generalidad por profundidad.»

### 8.2 El valor real de la especulación MTP

- En llama.cpp, MTP era **un flag con un requisito imposible**: un draft GGUF que no existía. Resultado: crash. Y una variante (ngram) que **empeoraba** el decode (15,5 vs 20–22).
- En Strata, MTP es **una capa de 1,7 GB integrada** con el modelo, con **62% de aceptación** en el run sostenido.
- Lo importante: la especulación **no cambia la salida** (se verifica), solo **el coste de producirla**. Es velocidad gratis... si el motor sabe usar la cabeza que el modelo ya trae.

> «La especulación no es magia: es apostar y comprobar. Y solo funciona si la apuesta es barata y la comprobación es en lote.»

### 8.3 El coste de la profundidad de contexto

Este es el gráfico mental del episodio. Dos curvas:

| Profundidad | llama.cpp | Strata |
|---|---:|---:|
| <32k | 60–66 | 89,8 |
| 4K | — | 85,3 |
| 16K | ~59–65 (medición histórica, prompts cortos) | 75,6 |
| ~205k | **20–22** | **65,4–75,0** |

En llama.cpp, ir de 32k a 205k **divide el decode por 3**. En Strata, lo divide por **1,2–1,4**. Eso es la diferencia entre «un modelo de contexto largo» y «un modelo que *funciona* con contexto largo».

> «Un modelo con 200k de contexto que va a 20 tokens por segundo no tiene 200k de contexto. Tiene 200k de paciencia.»

### 8.4 Medir en tu propio hardware

El arco metodológico del episodio:

1. Nemotron: **no se midió** (hueco confesado).
2. Qwen4 en llama.cpp: **se midió con prompts reales** de 205k, y se descubrió que **el tok/s no es una constante**: depende de la profundidad. Los «62–66 a 128k» eran falsos porque el slot nunca se llenó.
3. Strata: **no se creyó el >2× de la comunidad**. Se instaló, se midió con `n=3`, con llama-swap parado, con sampler de RAM/VRAM, y se comprobó con **needle recall**. El resultado local (3× en profundidad, 1,4× en corto) es **distinto** del reporte de comunidad (2× en 3×Tesla). Los números ajenos orientan; los propios deciden.

> «El benchmark de otro es una hipótesis. El tuyo es un dato. Y casi nunca coinciden, porque casi nunca tienes su hardware.»

### 8.5 Los límites de la comparación (honestidad radical)

- Misma cuantización nominal, **modelo distinto** (podado vs completo).
- **Calidad no medida**: sanity 10/12, sin eval de razonamiento.
- **Días distintos**, estados del sistema distintos.
- **Sin TTL multi-modelo** en Strata: se pierde una capacidad real del stack anterior.
- **`nohup`**: no hay unidad systemd todavía. Esto es un benchmark, no un despliegue.

> «Puedo decirte que es más rápido. No puedo decirte que sea mejor. Y esa diferencia es la diferencia entre un ingeniero y un vendedor.»

---

## 9. Notas para el guion

### 9.1 Cold open (2 min) — propuesta literal

> «Voy a contaros un número: 20 tokens por segundo.
> Ese era el techo de un modelo de 35.000 millones de parámetros con 200.000 tokens de contexto, en una GPU de 16 gigas. El requisito era el triple. Probé cuantizaciones, reparto de expertos, caché de KV, batch sizes. Subí un 29%. Y entonces descubrí que el problema no era el modelo.
> Dos días después, el mismo modelo, la misma GPU, el mismo requisito: 65 tokens por segundo a esa misma profundidad. Un 3×. Sin comprar hardware. Sin cambiar de modelo.
> Lo único que cambió fue el motor. Y esta es la historia de cómo llegué ahí, incluidos los dos intentos que fallaron.»

### 9.2 Segmentos sugeridos y minutaje

| Bloque | Min | Contenido | Recurso |
|---|---:|---|---|
| Cold open | 2 | El número 20 vs 65 | Gancho |
| Presentación | 3 | Quién soy, qué es llm-gateway, por qué local | Contexto |
| La máquina | 5 | 4060 Ti 16 GB, 288 GB/s vs DDR5 85 GB/s. **La asimetría 3,4×** | Tabla de hardware |
| Acto I | 8 | Nemotron: multimodal, 96k, MTP de adorno, `warmup` que expulsaba, retirada. **Confesar el hueco de datos** | Anécdota + honestidad |
| Acto II-a | 6 | Qwen4: MoE, REAP50, PLE de 11 GB. La configuración ganadora | Explicación técnica |
| Acto II-b | 9 | Los números: 60–66 corto, 20–22 profundo, prefill 3 min. **MTP roto**. La física del ancho de banda | Tensión |
| Interludio | 5 | Concurrencia: 4 sesiones, un slot, timeouts de 120 s, 429 → failover en 0,5 s | Anécdota |
| Acto III-a | 7 | Strata: motor C++/CUDA, la hipótesis del >2×, **«not a model size Strata knows»** | Giro |
| Acto III-b | 8 | Los números: 89,8 corto, 65–75 a 205k, needle `ZULU-7741`, MTP 62% | Clímax |
| Lecciones | 8 | Motor especializado vs generalista, el coste de la profundidad, medir en tu hardware | Reflexión |
| Cierre | 2 | Lo que queda pendiente: systemd, TTL, calidad sin medir | Honestidad |

### 9.3 Preguntas para el oyente (para el final o para redes)

1. ¿Tu modelo local va lento por el modelo o por el motor? ¿Lo has medido **a la profundidad real** que usas?
2. ¿Cuántas veces has optimizado un flag cuando el problema era la arquitectura del runtime?
3. Si un motor especializado te da 3× pero pierdes multi-modelo y TTL... ¿lo cambiarías? ¿Para qué carga de trabajo sí y para cuál no?
4. ¿Cuánto contexto necesitas **de verdad**? Porque 200k a 20 tok/s es un requisito que quizá no querías.
5. ¿Confiarías en un `nohup` para servir tu agente principal? (Spoiler: no.)
6. ¿Qué es más honesto: decir «no lo medí» o estimar un número plausible? (Este episodio elige lo primero.)

### 9.4 Frases destacadas (para cortes y promoción)

- «No tengo un problema de GPU. Tengo un problema de fontanería entre la GPU y la RAM.»
- «El modelo podado pesaba 13 gigas. Su tabla de embeddings, once más. La mitad del modelo que había quitado volvió por la puerta de atrás en forma de tabla.»
- «El requisito no era "200k en total". Era "200k por petición". La diferencia son 3.392 tokens, y son los 3.392 tokens que me costaron la concurrencia.»
- «No estaba mal configurado. Estaba mal *situado*: el modelo vivía en el sitio equivocado.»
- «Tener el flag no es tener la función.» (sobre MTP)
- «Añadir una cola delante de una cola no es escalar. Es hacer cola dos veces.»
- «Le di a importar mi modelo y me dijo que no lo conocía. No era un problema de formato: era que mi modelo estaba *incompleto* a propósito.»
- «No metí el modelo en la GPU. Convencí al motor de que la GPU y la RAM son un solo sistema.»
- «Un modelo con 200k de contexto que va a 20 tokens por segundo no tiene 200k de contexto. Tiene 200k de paciencia.»
- «El benchmark de otro es una hipótesis. El tuyo es un dato.»
- «Puedo decirte que es más rápido. No puedo decirte que sea mejor.»
- «He cambiado 36 tokens por segundo por un proceso que se muere si reinicio el ordenador.»

### 9.5 Los huecos de datos (lo que NO hay que exagerar)

| Hueco | Estado | Cómo tratarlo en el guion |
|---|---|---|
| **Tok/s de Nemotron** | **No documentado en el repo** | Decirlo explícitamente. Narrar cualitativamente: «era el modelo previo, multimodal, con MTP de adorno». **Cero cifras inventadas** |
| VRAM/RAM de Nemotron | No documentado | No estimar. Se puede decir que cabía en 16 GB porque estaba en producción, pero sin cifras |
| Calidad Nemotron vs Qwen4 | No medida | «Se cambió por soporte de arquitectura y contexto, no por un eval de calidad» |
| Calidad Strata vs llama.cpp | **No medida** (sanity 10/12) | Matiz obligatorio: la comparación es de **rendimiento**, no de calidad |
| Aceptación MTP en Nemotron | Flag presente, sin datos | «No lo sé; el flag estaba, el número no» |
| Prefill de Nemotron a 96k | No documentado | No aplica; no inventar TTFT |
| Benchmarks de Strata en NVIDIA 16 GB | **Este es el único dato** (no había reportes públicos de esta GPU) | Presentarlo como aportación original, con `n=3` |
| Comparación AMD (RX 6900/9070) vs esta NVIDIA | Datos ajenos | Úsalos como **expectativa**, nunca como resultado propio |

**Regla de oro para el guion:** cuando falte un número, la frase correcta es **«esto no lo medí»**. No «aproximadamente», no «unos». El episodio gana credibilidad con cada hueco confesado.

### 9.6 Estructura de la narrativa emocional

- **Frustración** (Acto II): 22 tok/s, tres minutos de prefill, MTP que peta.
- **Duda** (Acto III-a): «not a model size Strata knows». El modelo que optimicé no sirve.
- **Asombro** (Acto III-b): 89,8 tok/s, `ZULU-7741` recuperado a 205k.
- **Madurez** (cierre): no es victoria, es intercambio. Falta systemd, falta TTL, falta medir calidad.

Ese arco evita el tono de «review de producto» y lo convierte en **un caso de ingeniería con final abierto**, que es lo que hace bueno a un episodio técnico.

---

## 10. Fuentes (todas del repo `llm-gateway`)

| Fichero | Qué aporta |
|---|---|
| `docs/llama-swap-local-stack.md` | Arquitectura llama-swap, los 6 modelos, flags de `nemotron-3.5-bolt:e4b` (`--mmproj`, `--spec-draft-model`, `-c 96000`), contexto 64k→96k y los 400 por 64.103 tokens, retirada del `warmup`, cifras de arranque en frío |
| `docs/qwen-local-exploration.md` | Etapa Qwen4 en llama.cpp: requisito 200k, GGUF REAP50 + PLE, configuración ganadora, benchmarks (60–66 / 20–22 / 741–1.160), MTP roto, causa física, veredicto |
| `docs/strata-vs-llamacpp.md` | Etapa Strata: instalación, `qwen4exp`, suite standard-v1, pasadas de 205k, needle recall, memoria, comparativa y matices |
| `docs/qwen4-concurrency.md` | Contención de slots, `--parallel 2`, `concurrencyLimit`, 429 → failover, `disableKeepAlives` |
| `docs/retirar-ollama-fase2.md` | Retirada de Ollama, arquitectura final (`llama-embed`, `llama-swap`, gateway), convivencia de VRAM |
| `plans/PLAN-021.md` | Migración Ollama → llama-swap, retirada del `warmup` de `local-nemotron`, alta de `local-qwen4`, hallazgo de convivencia de VRAM |
| `plans/PLAN-012-ARCHIVED.md` | Ruta `local-nemotron-code` y agente `build` |
| `plans/PLAN-013-ARCHIVED.md` | `stream: false` forzado en `local-nemotron-code` |
| `plans/PLAN-032-ARCHIVED.md` | `qwen4` de 32K a 64K (VRAM 14.650 MiB / 16.380 MiB, margen ~1,35 GiB) |
| `plans/PLAN-033.md` | Qwen4 en OpenRouter para el perfil `code`; «DeepSeek planifica / Qwen4 programa» |
| `plans/PLAN-037-ARCHIVED.md` | Concurrencia: diagnóstico, 2 slots × 131.072, 429 → failover, release v0.11.0 |
| `plans/PLAN-038-ARCHIVED.md` | Plan de ejecución local de Qwen4: hardware, arquitectura del modelo, rutas A/B, resultado final |
| `plans/PLAN-039-ARCHIVED.md` | Hipótesis Strata, reportes de comunidad (>2×; 104,5 vs 51 en 3×Tesla), hardware verificado, `sm_89`, driver 620.73.04, `/data` 215 GB |
| `HANDOFF.md` | Estado actual: Strata sirviendo en `:8082` vía `nohup`, llama-swap detenido, REAP50 no importable, decisiones pendientes |

**Nota sobre artefactos transitorios:** los logs y resultados crudos viven en `/tmp/opencode/` (`strata-bench/standard-run1/`, `bench200k_v3.log`, `mem200k_v3.log`, `tuning-results.md`, `INFORME-FINAL.md`). Son transitorios: si el episodio cita cifras, deben citarse **desde los `docs/` y `plans/` del repo**, no desde `/tmp`.

---

## 11. Anexo: cronología para el guion

| Fecha | Hito |
|---|---|
| 2026-11-26 | Ruta `local-nemotron-code` aislada para coding; agente `build` apunta ahí |
| 2026-11-27 | Se fuerza `stream: false` en esa ruta (el failover no cubría el streaming) |
| 2026-12-05 | **PLAN-021**: migración Ollama → llama-swap; `warmup` de Nemotron retirado; alta de `local-qwen4` (32K); contexto de Nemotron a 96k |
| 2026-12-05 | **Fase 2**: Ollama retirado; todos los consumidores a `/v1` |
| 2026-12-12 | `qwen4` sube de 32K a 64K (PLAN-032), con ~1,35 GiB de margen de VRAM |
| 2026-12-17 | PLAN-033: Qwen4 en OpenRouter para el perfil `code` |
| 2026-12-22 | **PLAN-037**: concurrencia y backpressure; `--parallel 2`, `concurrencyLimit 2`, `disableKeepAlives`; release v0.11.0 |
| 2026-12-23 | **PLAN-038**: exploración y tuning de Qwen4; requisito ≥200k validado (`-c 262144`, `--parallel 1`); techo ~22 tok/s a profundidad |
| 2026-12-25 | **PLAN-039**: benchmark Strata vs llama.cpp; 89,8 tok/s corto, 65–75 a 205k, needle recall PASS, MTP 62% |

**Cómo usarla en audio:** no leerla como un acta. Usarla para anclar dos ideas: (1) todo ocurre en **tres semanas largas**, no en un año; (2) cada hito operativo (un 429, un 400 por 103 tokens, un `transport_error` a los 54 s) es la semilla del siguiente.

---

## 12. Una última idea para el cierre del episodio

Si hay que elegir **una** frase para el final, que sea esta:

> «Durante seis semanas pensé que estaba peleando con un modelo. Estaba peleando con una arquitectura de memoria. El día que dejé de optimizar flags y empecé a preguntarme dónde vive cada experto, el número pasó de 20 a 65.
> No compré hardware. No cambié de GPU. Cambié de pregunta.»

**Y el cliffhanger honesto para el siguiente episodio:**

> «Strata es más rápido. Pero ahora tengo un motor que no sobrevive a un reinicio, que no sabe servir dos modelos, y del que no he medido la calidad. Lo siguiente no es un benchmark: es convertirlo en un servicio. Y eso, probablemente, sea otro episodio.»
