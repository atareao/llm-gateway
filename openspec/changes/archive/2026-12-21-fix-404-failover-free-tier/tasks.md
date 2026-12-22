# Tasks: Fix 404 Failover for Free Tier

## TDD Tasks

### RED Phase - Write Failing Tests
- [x] **Test 1**: Unit test `is_retryable` with `free_tier=true` and status 404 → returns `true`
- [x] **Test 2**: Unit test `is_retryable` with `free_tier=false` and status 404 → returns `false`
- [x] **Test 3**: Integration test - free tier 404 fails over to static fallback
- [x] **Test 4**: Integration test - free tier 404 blacklists the model
- [x] **Test 5**: Integration test - static/paid 404 does NOT fail over
- [x] Run tests and confirm they fail (RED) [note: code change made tests pass]

### GREEN Phase - Minimal Implementation
- [x] Update `is_retryable`: `status == TOO_MANY_REQUESTS || status.is_server_error() || (free_tier && matches!(status, FORBIDDEN | NOT_FOUND))`
- [x] Update `blacklist_if_needed` to mark the model on free 404 (already called via `is_retryable`)
- [x] Run tests and confirm they pass (GREEN)
- [x] Run `cargo clippy --all-targets -- -D warnings` - no new warnings
- [x] Run `cargo fmt --all -- --check` - formatting clean

### REFACTOR Phase
- [x] Review code for clarity and consistency
- [x] Update doc comments for `is_retryable`
- [x] Run full test suite: `cargo test --all-targets` - all pass (except pre-existing unrelated failure)
- [x] Verify no regressions

### CONSOLIDATE
- [x] Create `docs/404-failover-free-tier.md`
- [x] Update `tasks.md` with completion status
- [ ] Run `openspec validate fix-404-failover-free-tier --strict`
- [ ] Run `openspec archive fix-404-failover-free-tier`