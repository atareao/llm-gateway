# Tasks: add-dynamic-free-gate

## 1. Spec / tests (RED)
- [x] 1.1 Tests de tier free por candidato (catálogo).
- [x] 1.2 Tests de `free_priority` (orden, proveedor no configurado, desempate).
- [x] 1.3 Tests del gate por proveedor (agotamiento independiente, proveedor sin cuota, salto).
- [x] 1.4 Tests de salto a pago solo con todo el free agotado.
- [x] 1.5 Tests de blacklist persistente (marca por capacidad, persistencia entre reinicios, independencia del cooldown).
- [x] 1.6 Tests de métricas (saltos por proveedor, tamaño blacklist persistente).

## 2. Implementación (GREEN)
- [x] 2.1 Config `free_priority` (parse + validación + ejemplo).
- [x] 2.2 Gate de cuota por proveedor (generalizar el global actual).
- [x] 2.3 Selección en `expand_backends`/arbitraje: preferir free por prioridad, salto por agotamiento, pago al final.
- [x] 2.4 Blacklist persistente en disco (clave proveedor+modelo) + carga/persistencia.
- [x] 2.5 Métricas y eventos del gate por proveedor y blacklist persistente.

## 3. Calidad
- [x] 3.1 `cargo test` verde; `clippy -D warnings`; `fmt --check`.

## 4. Docs y cierre
- [x] 4.1 `docs/dynamic-free-gate.md` + README.
- [ ] 4.2 Despliegue y verificación (free de OR → free de CI → pago).
- [ ] 4.3 `openspec archive` tras el merge.
