# Intent
En el tier de pago, si el representante elegido por el dedup canónico está en blacklist o lo excluye el gate, el grupo entero de alias equivalentes se pierde aunque otro alias del mismo `canonical_slug` sea elegible. Este change aplica blacklist y gate ANTES de deduplicar para que el representante se elija entre supervivientes.

# Scope
- Reordenar filtros en `expand_paid` (src/discovery.rs): classify_paid -> blacklist -> gate -> dedup_by_canonical -> selección sticky/histéresis.
- Solo tier de pago. `dedup_by_canonical` sin cambios de firma ni de rank (sticky > canónico > primero); blacklist y free_gate sin cambios de API.

# Non-Goals
- Sin cambios en el flujo del tier free.
- Sin cambios en config, coste/markup (#98), API externa, ni persistencia de selección entre reinicios.

# Impact
- `src/discovery.rs`: reordenación en `expand_paid` y actualización de comentarios sobre el orden dedup/elegibilidad.
- Tests en `src/discovery.rs` y/o `tests/discovery.rs`.
- Posible ajuste de conteos de exclusión del gate (ahora por alias excluido, no por representante); informativo, sin efecto en decisiones.
