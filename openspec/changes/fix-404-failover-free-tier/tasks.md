# Tasks: Fix 404 Failover for Free Tier

## TDD Tasks

### RED Phase - Write Failing Tests
- [ ] **Test 1**: Unit test `is_retryable` with `free_tier=true` and status 404 → returns `true`
- [ ] **Test 2**: Unit test `is_retryable` with `free_tier=false` and status 404 → returns `false`
- [ ] **Test 3**: Integration test - free tier 404 fails over to static fallback
- [ ] **Test 4**: Integration test - free tier 404 blacklists the model
- [ ] **Test 5**: Integration test - static/paid 404 does NOT fail over
- [ ] Run tests and confirm they fail (RED)

### GREEN Phase - Minimal Implementation
- [ ] Update `is_retryable`: `status == TOO_MANY_REQUESTS || status.is_server_error() || (free_tier && matches!(status, FORBIDDEN | NOT_FOUND))`
- [ ] Update `blacklist_if_needed` to mark the model on free 404
- [ ] Run tests and confirm they pass (GREEN)
- [ ] Run `cargo clippy --all-targets -- -D warnings`
- [ ] Run `cargo fmt --all -- --check`

### REFACTOR Phase
- [ ] Review code for clarity and consistency
- [ ] Update doc comments for `is_retryable`
- [ ] Run full test suite: `cargo test --all-targets`
- [ ] Verify no regressions

### CONSOLIDATE
- [ ] Create `docs/404-failover-free-tier.md`
- [ ] Update `tasks.md` with completion status
- [ ] Run `openspec validate fix-404-failover-free-tier --strict`
- [ ] Run `openspec archive fix-404-failover-free-tier`