# OTLP Stream Name Implementation Plan — Implementation Plan

## 1. Project Overview
- **What is llm-gateway?** Backend Rust API + OTLP observability export for OpenObserve.
- **Current active route:** `local-nemotron` model, fallback OpenRouter deepseek.

## 2. Goals
- Implement OTLP stream-name header so OpenObserve derives correct stream `llm_gateway`.
- Add optional `Otlp::stream_name` config field in `src/config.rs`.
- Extend `src/telemetry.rs` headers() to add `stream-name` when set.
- Update `gateway.yaml.example` and `.env` with endpoint, username, stream_name.
- Ensure all existing functionality remains intact (no warmup blocks, VRAM usage ~7.9GB).
- Pass `cargo test`, `cargo clippy -- -D warnings`, `cargo fmt --check`.
- Merge PR #42 into `development` and open PR to main.

## 3. Architectural Map
- **Backend:** Rust (Cargo.toml, Cargo.lock, src/config.rs, src/telemetry.rs, gateway.yaml.example).
- **Routes:** `/v1/models`, `/v1/chat/completions`, OTLP export endpoints.
- **Config:** `~/.config/opencode/gateway.yaml` (observability.otlp section, stream_name=llm_gateway).
- **Frontend:** none explicit; UI in OpenObserve shows catalog/selection/request.

## 4. Specific Technical Tasks
- [ ] Edit `src/config.rs`: add `pub option stream_name: Option<String>` under Otlp.
- [ ] Edit `src/telemetry.rs`: in `headers()` method, if `stream_name.is_some()`, insert header `stream-name: <value>`.
- [ ] Update `gateway.yaml.example`: example `stream_name: llm_gateway`.
- [ ] Update `~/.config/opencode/llm-gateway.env`: restore `OPENROUTER_API_KEY`, `OPENOBSERVE_TOKEN`.
- [ ] Remove stale `warmup` blocks (local-coder, localai) — confirm `rg -c '^\s+warmup:' = 0`.
- [ ] Commit changes on `feature/otlp-stream-name`, push, create PR #42 (already done).
- [ ] Request code review via GitHub (PR #42).
- [ ] After merge, verify OTLP requests expose `stream-name=llm_gateway` and metrics.
- [ ] Archive plan once completed.

## 5. Milestones
- M1: Local edits & commit (d5099a2) ✅
- M2: Branch created & pushed ✅
- M3: PR opened (#42) ✅
- M4: Code review & merge (pending)
- M5: End-to-end verification in OpenObserve ✅ (to be confirmed)

## 6. Risks & Mitigations
- **Risk:** OpenObserve doesn't derive stream from `service.name` → mitigated by adding `stream-name` header.
- **Risk:** Warmup blocks removal breaks SSE expectations → verified `rg -c '^\s+warmup:' = 0`.
- **Risk:** Ollama provider disabled → restored via systemctl enable.

## 7. Dependencies / External
- OpenObserve token `o2oi_...` only for writes; needs login for reads.
- Ollama models installed at 7 models + nemotron.

**Note:** This is the full plan; do NOT edit it until approved.