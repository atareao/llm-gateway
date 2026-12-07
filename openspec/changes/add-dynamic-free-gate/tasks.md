# Tasks: add-dynamic-free-gate

## 1. Spec / tests (RED)
- [ ] 1.1 Tests de tier free por candidato (catálogo).
- [ ] 1.2 Tests de `free_priority` (orden, proveedor no configurado, desempate).
- [ ] 1.3 Tests del gate por proveedor (agotamiento independiente, proveedor sin cuota, salto).
- [ ] 1.4 Tests de salto a pago solo con todo el free agotado.
- [ ] 1.5 Tests de blacklist persistente (marca por capacidad, persistencia entre reinicios, independencia del cooldown).
- [ ] 1.6 Tests de métricas (saltos por proveedor, tamaño blacklist persistente).

## 2. Implementación (GREEN)
- [ ] 2.1 Config `free_priority` (parse + validación + ejemplo).
- [ ] 2.2 Gate de cuota por proveedor (generalizar el global actual).
- [ ] 2.3 Selección en `expand_backends`/arbitraje: preferir free por prioridad, salto por agotamiento, pago al final.
- [ ] 2.4 Blacklist persistente en disco (clave proveedor+modelo) + carga/persistencia.
- [ ] 2.5 Métricas y eventos del gate por proveedor y blacklist persistente.

## 3. Calidad
- [ ] 3.1 `cargo test` verde; `clippy -D warnings`; `fmt --check`.

## 4. Docs y cierre
- [ ] 4.1 `docs/dynamic-free-gate.md` + README.
- [ ] 4.2 Despliegue y verificación (free de OR → free de CI → pago).
- [ ] 4.3 `openspec archive` tras el merge.
