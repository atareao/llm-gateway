## ADDED Requirements

### Requirement: Filtros antes del dedup en tier de pago
The system SHALL apply the blacklist filter and the free_gate filter to the `classify_paid` eligible entries BEFORE calling `dedup_by_canonical` in the paid tier expansion, and SHALL never deduplicate over the full catalog.

#### Scenario: Orden de filtros
- **WHEN** the paid tier is expanded for a backend
- **THEN** entries are classified, filtered by blacklist and gate, and only then deduplicated by canonical identity

### Requirement: El grupo sobrevive si el representante canónico está en blacklist
The system SHALL keep a canonical group in the paid tier when its canonical representative is blacklisted but another alias of the same `canonical_slug` is eligible after blacklist and gate filtering.

#### Scenario: Canónico bloqueado, alias sano
- **WHEN** the canonical entry of a group is in the blacklist and another alias of the same group is not blacklisted and passes the gate
- **THEN** the paid expansion includes that group represented by the eligible alias

### Requirement: El sticky solo manda si sobrevive
The system SHALL prefer the sticky alias as representative only when it survives blacklist and gate filtering; if the sticky alias is blocked, the representative SHALL fall back to the canonical or first surviving entry of the group.

#### Scenario: Sticky en blacklist
- **WHEN** the sticky model alias is blacklisted and the canonical entry of its group is eligible
- **THEN** the group survives represented by the canonical entry

### Requirement: El grupo sobrevive si el gate excluye al representante
The system SHALL keep a canonical group when the free_gate excludes the representative but another alias of the same group passes the gate.

#### Scenario: Representante excluido por gate
- **WHEN** the gate excludes the representative entry of a group and another alias of the same group passes the gate
- **THEN** the paid expansion includes that group represented by the passing alias

### Requirement: Grupo totalmente bloqueado ausente
The system SHALL exclude a canonical group from the paid tier when every alias in the group is blocked by blacklist or gate filtering.

#### Scenario: Todos los alias bloqueados
- **WHEN** all entries of a canonical group are blacklisted or gate-excluded
- **THEN** no entry of that group appears in the paid expansion output

### Requirement: Sin bloqueos el resultado no cambia
The system SHALL preserve current paid-tier deduplication and sticky behavior when no entry is blocked, including representative rank (sticky, then canonical, then first appearance) and order by first surviving appearance.

#### Scenario: Regresión sin bloqueos
- **WHEN** no eligible entry is blacklisted or gate-excluded
- **THEN** paid expansion returns the same representatives in the same order as before this change
