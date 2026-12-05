# Tasks: Fix 403 Failover for Free Tier

## TDD Tasks

### RED Phase - Write Failing Tests
- [x] **Test 1**: Unit test `is_retryable` with `free_tier=true` and status 403 → returns `true`
- [x] **Test 2**: Unit test `is_retryable` with `free_tier=false` and status 403 → returns `false`
- [x] **Test 3**: Unit test `is_retryable` with `free_tier=true` and status 401/404 → returns `false`
- [x] **Test 4**: Integration test - free tier 403 fails over to paid tier
- [x] **Test 5**: Integration test - free tier 403 fails over to static fallback
- [x] Run tests and confirm they fail (RED)

### GREEN Phase - Minimal Implementation
- [x] Modify `is_retryable` signature to accept `free_tier: bool` parameter
- [x] Update logic: `status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() || (free_tier && status == StatusCode::FORBIDDEN)`
- [x] Update call site in `route_with_failover` to pass `candidate.free_tier`
- [x] Run tests and confirm they pass (GREEN)
- [x] Run `cargo clippy --all-targets -- -D warnings`
- [x] Run `cargo fmt --all -- --check`

### REFACTOR Phase
- [x] Review code for clarity and consistency
- [x] Update doc comments for `is_retryable`
- [x] Run full test suite: `cargo test --all-targets`
- [x] Verify no regressions

### CONSOLIDATE
- [x] Update `tasks.md` with completion status
- [x] Run `openspec validate fix-403-failover-free-tier --strict`
- [x] Run `openspec archive fix-403-failover-free-tier`
- [x] Update `PLAN.md` if needed