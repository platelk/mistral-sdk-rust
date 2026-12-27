# Python SDK parity matrix — `mistralai/client-python` v3.11.0 vs `mistral-sdk-rust`

Status: Unit 1 deliverable of plan `1bcf1918-0490-5c6d-9ea6-55bb2ca023ba` (team `v2-mistral-sdk`), audited run 1 (2026-12-09); **coverage column refreshed run 19 (2026-12-10) against `main` @ `0ded8ae`** after PRs #6–#53 landed; **run 23 (2026-12-10) re-audit per Kevin charter `kevin-charter-20261210-parity-bugfix-and-wave2-ergonomics`: voices 3/7 → 7/7 and the deployments archive path bug fixed in the P1 bugfix PR (branch `feat/v2-mistral-sdk-parity-bugfix-voices-deployments`); **run 26 (2026-12-11) Wave-3 W3-0: automated audit `scripts/parity_audit.py` (deterministic, stdlib-only) now gates route/method parity — full report in `docs/parity-audit-latest.md`. It caught one real drift class: `PUT /v1/workflows/{archive,unarchive}` (bulk + single, 4 routes) were sent as `POST` in `mistral-workflows::control_plane`; fixed to `PUT` (new `RawRequest::put_json`) matching client-python. After the fix: 278 Python routes vs 328 Rust routes, missing-in-Rust `client/` = 0, method mismatches = 0.** **Run 98 (2026-12-26) w10-7 (dispatch GO seq 94510): parity-audit return-annotation blind spot fixed — `scripts/parity_audit.py` now captures defs WITHOUT a `->` annotation (balanced-paren signature scan), surfacing 17 previously hidden route keys (16 already implemented in Rust, `POST /v1/api-keys/self-revoke` recorded as `held_owner_t2` per seq 90079/94511, `DELETE /v1/observability/scorers/{}` newly surfaced as a genuine gap with ruling requested); regression tests added in `scripts/test_parity_audit.py` (12 stdlib tests incl. a false-green guard); this matrix + `docs/parity-audit-latest.md` refreshed at main `0c15c40` / upstream `b53a00c8` (Python routes 294 → 311).** **Run 102 (2026-12-26) w10-8 (GO seq 94530, option a): PR #97 (w10-7) merged by CoS at `03281b5` first, then `Scorers::delete` (DELETE /v1/observability/scorers/{scorer_slug}) added mirroring the `update()` path-building (`encode_segment`) + 204-empty pattern, with StubServer contract test `delete_sends_delete_and_returns_unit_on_204` + invalid-slug coverage; audit restored to exit 0 (method mismatches 1 → 0, Rust routes 351 → 352, only self_revoke held); this matrix + `docs/parity-audit-latest.md` refreshed at main `03281b5` / upstream `b53a00c8`.** **Run 106 (2026-12-26) w10-9 docs-final (GO answer seq 94873): PR #98 (w10-8) merged by CoS exact-head at `9c05ba1` (2026-12-26T18:46:11Z) — Wave-10 closeout. Audit at main `9c05ba1` / upstream `b53a00c8`: Python routes 311, Rust routes 352, missing in Rust client 0, method mismatches 0, held 1 (`POST /v1/api-keys/self-revoke`, held_owner_t2 per seq 90079/94511, still awaiting Kevin Owner T2), extra in Rust 44, query-param drift 173 (standing, not gated), unresolved 0; audit exit 0 — wire-route parity complete, no non-T2 route gap remains. This matrix + `docs/parity-audit-latest.md` refreshed at main `9c05ba1` / upstream `b53a00c8`.**

Sources:

- Reference (read-only): `/opt/team/work/client-python` = `mistralai/client-python` @ `5af31d9b`, `src/mistralai/_version.py` = **3.11.0**. 70 files in `src/mistralai/client/` (51 with endpoints, ~586 `path=` call sites incl. async + `#stream` variants), 1259 generated models in `client/models/`.
- Target: `/opt/team/work/mistral-sdk-rust` = `platelk/mistral-sdk-rust` @ `0ded8ae` (run 19 refresh), workspace version **0.2.1**, crates `mistral-api`, `mistral-agents`, `mistral-conversations`, `mistral-workflows`, `mistral-test-support`.

Method: every client module's endpoints extracted (`def <name>` + `method=`/`path=`/`operation_id=` in `_build_request`), cross-checked against the Rust crates' typed surface (grep of `PATH` consts, `RawRequest::*`, `pub async fn`, request/response struct fields). Each module classified and prioritized. Async (`*_async`) variants mirror the sync method and are not listed separately.

## How to read

- **Status** — `Complete`: every endpoint + request/response fields typed in Rust. `Partial`: endpoint(s) exist but fields/endpoints are missing (gaps listed). `Missing`: no typed Rust surface; reachable only through the untyped `Client::send(RawRequest)` / `Client::stream(RawRequest)` escape hatch (WebSocket surfaces have no path at all). `In flight`: implemented on an open PR, not yet merged.
- **Priority** — `P0`: AxiomRift / Hivemind-V2 consumer surfaces (chat, models, files, embeddings, ocr, agents, conversations, workflows incl. executions/runs/events/schedules/deployments, responses). `P1`: core platform APIs (batch, fim, classifiers/moderation, jobs, libraries/documents/rag/search-indexes, audio/speech/transcriptions, webhooks, connectors, observability logs/spans/traces, triggers, accesses). `P2`: specialized/admin (billing, users, service accounts, skills, prompts, voices, realtime, watermarking, evaluations, datasets, optimizations).

## Executive summary (refreshed run 19, main @ 0ded8ae)

| # | Python module | Class | Status | Priority | Endpoints | Rust coverage |
|---|---|---|---|---|---|---|
| 1 | chat.py | Chat | Complete | P0 | 2 (+parse helpers) | `mistral-api::chat`: create + typed SSE `ChatStream` of `CompletionChunk` (tool-call deltas, thinking parts w/ signature, logprobs, usage, [DONE]); full v3.11 request field parity (PR #7) |
| 2 | responses.py | Responses | Complete | P0 | 2 | `mistral-api::responses`: create, stream (16 tagged `ResponseStreamEvent` variants), count_input_tokens (PR #19) |
| 3 | fim.py | Fim | Complete | P1 | 2 | `mistral-api::fim`: complete + stream (PR #13) |
| 4 | embeddings.py | Embeddings | Complete | P0 | 1 | `mistral-api::embeddings` incl. `metadata`, `encoding_format` (PR #12) |
| 5 | models_.py | Models | Complete | P0 | 6 | `mistral-api::models`: list (provider/model filters), get, delete, update, archive, unarchive (PR #8) |
| 6 | ocr.py | Ocr | Complete | P0 | 1 | `mistral-api::ocr` incl. all 9 option fields (PR #12) |
| 7 | files.py | Files | Complete | P0 | 6 | `mistral-api::files`: upload/list/get/delete/download + signed_url w/ expiry (PR #9) |
| 8 | agents.py | Agents | Complete | P0 | 2 | `mistral-conversations::agents_v1`: complete + stream (PR #11) |
| 9 | beta_agents.py | BetaAgents | Complete | P0 | 13 | `mistral-conversations::agents_crud`: all 12 `/v1/agents*` CRUD/version/alias endpoints (PR #15) |
| 10 | conversations.py | Conversations | Complete | P0 | 11 | `mistral-conversations`: all 11 `/v1/conversations*` incl. 3 SSE streams (PR #10) |
| 11 | connectors.py | Connectors | Complete | P1 | 21 | `mistral-api::connectors` (PR #41) |
| 12 | skills.py | Skills | Complete | P2 | 9 | `mistral-api::skills` `/v2/skills*` (PR #44) |
| 13 | beta_prompts.py | BetaPrompts | Complete | P2 | 9 | `mistral-api::prompts` `/v2/prompts*` (PR #45) |
| 14 | workflows.py | Workflows | Complete | P0 | 12 | `mistral-workflows::control_plane` (12 fns) |
| 15 | workflows_events.py | WorkflowsEvents | Complete | P0 | 2 | `mistral-workflows::runs_events` (SSE stream + list) |
| 16 | workflows_runs.py | WorkflowsRuns | Complete | P0 | 3 | `mistral-workflows::runs_events` |
| 17 | executions.py | Executions | Complete | P0 | 17 | `mistral-workflows::executions` (17 fns incl. SSE stream + logs) |
| 18 | triggers.py | Triggers | Complete | P1 | 5 | `mistral-workflows::triggers` (PR #28, merged 0ded8ae): create/list/get/delete + `/{id}/events` |
| 19 | batch.py + jobs.py | Batch/Jobs | Complete | P1 | 5 | `mistral-api::batch` (jobs.py aliases `/v1/batch/jobs*`) (PR #17) |
| 20 | schedules.py | Schedules | Complete | P0 | 8 | `mistral-workflows::schedules` (8 fns) |
| 21 | optimizations.py | Optimizations | Complete | P1 | 3 | `mistral-api::optimizations` (PR #31) |
| 22 | classifiers.py | Classifiers | Complete | P1 | 4 | `mistral-api::classifiers`: moderate/classify + chat variants (PR #14, #16) |
| 23 | scorers.py | Scorers | Complete | P1 | 5 | `mistral-api::scorers` (PR #30; delete added w10-8) |
| 24 | audio.py | Audio | Complete | P1 | (aggregator) | submodules below; WS realtime excepted (row 29) |
| 25 | audio_agents.py | AudioAgents | Complete | P1 | 7 | `mistral-api::audio_agents` (PR #42) |
| 26 | audio_sessions.py | AudioSessions | Complete | P1 | 4 | `mistral-api::audio_sessions` (PR #50) |
| 27 | speech.py | Speech | Complete | P1 | 1 (+stream) | `mistral-api::speech`: complete + stream (TTS) |
| 28 | transcriptions.py | Transcriptions | Complete | P1 | 2 | `mistral-api::transcriptions`: complete (multipart) + stream SSE (PR #18) |
| 29 | realtime.py + realtime_sessions.py | Realtime | Complete | P2 | 1 + WS | `POST /v1/client/sessions` (`mistral-api::realtime_sessions`, PR #39); `wss://…/v1/audio/transcriptions/realtime` + `/v1/audio/speech/realtime` (`mistral-api::realtime_ws`, PR #52, tokio-tungstenite WS transport) |
| 30 | voices.py | Voices | Complete | P2 | 7 | `mistral-api::voices`: list/create/delete + **get/update/get_sample/list_v2 added in run 23 P1 bugfix PR** (`GET/PATCH /v1/audio/voices/{id}`, `GET …/sample` raw bytes, `GET /v2/audio/voices` cursor page) |
| 31 | watermarking.py | Watermarking | Complete | P2 | 2 | `mistral-api::watermarking`: detect JSON + multipart (PR #49) |
| 32 | libraries.py | Libraries | Complete | P1 | 6 + share 3 | `mistral-api::libraries` CRUD + share/accesses (PR #35) |
| 33 | documents.py | Documents | Complete | P1 | 11 | `mistral-api::documents` `/v1/libraries/{id}/documents*` (PR #36) |
| 34 | rag.py | Rag | Complete | P1 | (aggregator) | via `ingestion_pipelines` (PR #40) |
| 35 | search_indexes.py | SearchIndexes | Complete | P1 | 15 | `mistral-api::search_indexes` `/v1/context/search-indexes*` (PR #37) |
| 36 | ingestion_pipeline_configurations.py | IngestionPipelineConfigurations | Complete | P1 | 3 | `mistral-api::ingestion_pipelines` `/v1/rag/ingestion_pipeline_configurations*` (PR #40) |
| 37 | observability.py | Observability | Complete | P1 | (aggregator) | logs/spans/traces/scorers/optimizations/evaluations/datasets below |
| 38 | evaluations*.py (4) | Evaluations* | Complete | P2 | 17 | `mistral-api::evaluations` `/v1/observability/{pipelines,projects,evaluations_v2,evaluation-runs_v2}*` (PR #47) |
| 39 | datasets.py + datasets_records.py | Datasets* | Complete | P2 | 19 | `mistral-api::datasets` `/v1/observability/{datasets,dataset-records}*` (PR #48) |
| 40 | events.py | Events | Complete | P0 | 2 | `mistral-workflows::runs_events` (`/v1/workflows/events/*`) |
| 41 | logs.py | Logs | Complete | P1 | 3 | `mistral-api::logs` (PR #33) |
| 42 | metrics.py | Metrics | Complete | P0 | 1 | `mistral-workflows::runs_events` (`/v1/workflows/{name}/metrics`) |
| 43 | spans.py | Spans | Complete | P1 | 11 | `mistral-api::spans` (PR #34) |
| 44 | traces.py | Traces | Complete | P1 | 7 | `mistral-api::traces` (PR #32) |
| 45 | accesses.py | Accesses | Complete | P1 | 3 | library share ACLs in `mistral-api::libraries` (PR #35) |
| 46 | billing.py | Billing | Complete | P2 | 2 | `mistral-api::billing` `/v1/billing*` (PR #38) |
| 47 | deployments.py | Deployments | Complete | P0 | 14 | `mistral-workflows::deployments` (14 fns); **run 23 P1 bugfix: `create_deployment_archive` now sends `POST /v1/workflows/deployments/archives` (collection-level, body `{"size"}`) matching client-python, was wrongly `POST …/{name}/archive`** |
| 48 | service_accounts.py | ServiceAccounts | Complete | P2 | 8 | `mistral-api::service_accounts` (PR #43) |
| 49 | users.py | Users | Complete | P2 | 4 | `mistral-api::users` `/v1/users/me*`, `/v1/whoami` (PR #46) |
| 50 | webhooks.py | Webhooks | Complete | P1 | 5 | `mistral-workflows::webhooks` `/v1/webhooks*` (PR #29) |

Excluded as SDK infrastructure (not API surface): `basesdk.py`, `httpclient.py`, `sdk.py`, `sdkconfiguration.py`, `_hooks/`, `_version.py`, `errors/`, `types/`, `utils/`, `models/` (generated types), `__init__.py`. `beta.py` / `beta_context.py` are namespace containers (agents/context/prompts).

**Totals (run 19, main @ 0ded8ae):** 50 API module groups, ~230 distinct endpoints. **Complete: 50. In flight: 0. Partial: 0. Missing: 0.** Run 23 re-audit confirmed the count but caught 2 real bugs (voices 3/7, deployments archive path) — both fixed in the run-23 P1 bugfix PR, so REST parity is genuinely 50/50 after it lands.

## Current Rust coverage (main @ 0ded8ae, run 19)

- `mistral-api` (35 modules): chat (typed SSE), responses, fim, embeddings, models, ocr, files, batch, classifiers, connectors, datasets, documents, evaluations, ingestion_pipelines, libraries, logs, optimizations, prompts, realtime_sessions, realtime_ws (PR #52), scorers, search_indexes, service_accounts, skills, spans, speech, traces, transcriptions, users, voices, watermarking, audio_agents, audio_sessions, billing + generic `Client::send(RawRequest)` / `Client::stream(RawRequest)` escape hatch + `mistral-api::sse` (`RawSseDecoder`/`SseDecoder<T>`); `mistral-test-support::StubServer` contract tests per endpoint.
- `mistral-conversations`: all 11 `/v1/conversations*` (3 SSE streams), `agents_v1` (`/v1/agents/completions` + stream), `agents_crud` (12 `/v1/agents*` CRUD/version/alias).
- `mistral-agents`: `/v2/agents/agents` (CRUD + `register` + `live-session-count`, W2-0a), `/v2/agents/controller` (W2-0a), `/v2/agents/sessions*` incl. `metadata`/`terminate`, full `session_protocol` (W2-0a) and callbacks, `/v2/agents/uploads*` (reserve + raw-bytes content PUT + session-scoped read/download, W2-0b), typed `ApprovalCallback`/`AuthCallback` views + `ApprovalAnswer`/`AuthResult` answers (W2-0b), `sse` re-export; see the `/v2/agents` table below.
- `mistral-workflows`: control_plane (12), executions (17), deployments (14), schedules (8), runs_events (runs 3 + events 2 + metrics 1), webhooks (5), triggers (5, PR #28), whoami, worker_boot, `wf_v1` codec.
- ~54 distinct `/v1|/v2` path templates typed across the workspace. Gates on main @ 0ded8ae (run 19, incl. triggers PR #28): `cargo fmt --all -- --check` clean, `cargo clippy --workspace --all-targets -- -D warnings` clean (51s), `cargo test --workspace` exit 0 (all test binaries ok incl. doctests). Prior run 16 gates on 2c920dc (merged as 9eb9139): nextest **559/559 passed, 8 skipped (live)**.
- **WebSocket transport (PR #52, merged):** `mistral-api::realtime_ws` is a tokio-tungstenite client (rustls platform verifier, `https`→`wss` / `http`→`ws`) for `wss://…/v1/audio/transcriptions/realtime` and `wss://…/v1/audio/speech/realtime`: typed handshake (`session.created`), `input_audio.*` / `input_text.*` / `session.update` messages, lenient event enums with an `Unknown` fallback and `extra` round-trip, loopback WS stub tests.

## Remaining gaps

**2026-12-26 re-audit (run 106, main @ `9c05ba1`, Python @ `b53a00c8`, Wave-10 closeout):** PR #98 (w10-8 `Scorers::delete`) merged by CoS exact-head at `9c05ba1` (2026-12-26T18:46:11Z, gates=1005s 100% green). Python routes **311**, Rust routes **352**, missing in Rust client **0**, method mismatches **0**, held by owner ruling **1** (`POST /v1/api-keys/self-revoke` — held_owner_t2 per plan seq 90079 / CoS hold seq 94511, still queued for Kevin's Owner T2 decision; deliberately NOT implemented), extra in Rust 44, query-param drift 173 (standing, not gated), unresolved 0. Audit exit 0; full report: `docs/parity-audit-latest.md` (stamp refreshed `03281b5` → `9c05ba1`, all counts unchanged). **Wave-10 wire-route parity is COMPLETE — no non-T2 route gap remains.** The only open items are the standing non-gated query-param drift inventory (173 items) and the held self_revoke route.

**2026-12-26 re-audit (run 98, main @ `0c15c40`, Python @ `b53a00c8`, fixed audit):** Python routes **311** (was 294 — the pre-fix `DEF_RE` required a `->` return annotation and hid 17 route keys from unannotated defs), Rust routes 351, missing in Rust client **0**, method mismatches **1**, held by owner ruling **1**, extra in Rust 44, query-param drift 173 (standing, not gated), unresolved 0. The two non-green items, both surfaced by the w10-7 blind-spot fix: (1) `POST /v1/api-keys/self-revoke` (upstream `api_keys.py::self_revoke`/`self_revoke_async`, unannotated) — **held_owner_t2**, Owner T2 one-way door per plan seq 90079 (CoS hold seq 94511), recorded in `HELD_ROUTES` in `scripts/parity_audit.py`, deliberately NOT implemented; (2) `DELETE /v1/observability/scorers/{scorer_slug}` (upstream `scorers.py::delete`/`delete_async`, unannotated) — **genuine gap newly surfaced**: Rust `mistral-api::scorers` serves list/create/get/update/templates/versions but has no delete; a new wire route, so per the one-way-door rule it is NOT implemented in w10-7 and a ruling is requested from Kevin via director-core (plan question `w10-7-scorers-delete-gap`; recommended: approve a small additive follow-up slice). Full report: `docs/parity-audit-latest.md` (audit exit 1 while item 2 is unruled — honest red, not a false green); regression tests: `scripts/test_parity_audit.py` (12 tests, lead-side gate `python3 scripts/test_parity_audit.py` — `.woodpecker/gates.yaml` is frozen per seq 93094).

**2026-12-26 re-audit (run 102, main @ `03281b5`, Python @ `b53a00c8`, post-w10-8):** Kevin ruled on the scorers-delete gap (answer seq 94530, option a: small additive slice after PR #97 merges); PR #97 merged by CoS exact-head at `03281b5` (2026-12-26T16:47Z) and w10-8 adds `Scorers::delete` (DELETE /v1/observability/scorers/{scorer_slug}) — Python routes **311**, Rust routes **352** (was 351), missing in Rust client **0**, method mismatches **0** (was 1), held by owner ruling **1** (self_revoke only, still held_owner_t2 per seq 90079/94511), extra in Rust 44, query-param drift 173 (standing, not gated), unresolved 0. Audit exit 0; full report: `docs/parity-audit-latest.md`.

**2026-12-23 re-audit (Python @ `b53a00c8`):** route-level gate green after W10-0 (PR #81, merged `3f52434` on 2026-12-24; post-merge re-audit @ `3f52434` green) — missing in Rust client 0 (was 5), Rust routes 351, method mismatches 0. Field/model-level upstream drift from syncs #667/#671 (vs last bridged `9c155667`) — speech, transcriptions flush, evaluations_runs, beta_prompts, observability, `extra/` helpers — is held for the W10 charter decision; full inventory in the W10 charter question on the team plan.

### Run 23 (historical)

**None — 50/50 module groups Complete, now genuinely verified.** Run 23 re-audit (Kevin charter `kevin-charter-20261210-parity-bugfix-and-wave2-ergonomics`) found 2 real REST bugs that the run-19 matrix had marked Complete; both are fixed in the run-23 P1 bugfix PR on branch `feat/v2-mistral-sdk-parity-bugfix-voices-deployments`:

1. ~~triggers.py (P1, 5 endpoints `/v1/triggers*`)~~ — **done in run 19**: merged as PR #28 (merge commit 0ded8ae, merged by Kevin 2026-12-10T05:59:29Z; local gates green on c8fc34e in run 18: fmt clean, clippy -D warnings clean, cargo test --workspace exit 0).
2. ~~realtime WS (P2)~~ — **done in run 16**: merged as PR #52 (`mistral-api::realtime_ws`, WS transport + typed transcription/speech connections + loopback stub tests; gates green: fmt, clippy -D warnings, nextest 559/559).
3. ~~voices.py was 3/7~~ — **fixed in run 23 P1 PR**: added `get` (`GET /v1/audio/voices/{voice_id}`), `update` (`PATCH …/{voice_id}`, `VoiceUpdateRequest` with Nullable fields + typed-key guard), `get_sample` (`GET …/{voice_id}/sample`, raw `audio/wav` bytes), `list_v2` (`GET /v2/audio/voices`, cursor-paginated `VoiceListPage` with exploded `gender`/`language` filters) + StubServer contract tests in `crates/mistral-api/tests/voices.rs` (12 tests).
4. ~~deployments archive path bug~~ — **fixed in run 23 P1 PR**: `create_deployment_archive` sent `POST /v1/workflows/deployments/{name}/archive`; client-python sends `POST /v1/workflows/deployments/archives` (collection-level, body `{"size"}`). Path + signature fixed, contract test updated in `crates/mistral-workflows/tests/deployments.rs`.

Everything else in `client-python` v3.11.0 `client/` modules is typed in Rust on main.

## SDK Ergonomics & Extras (`extra/`, `_hooks/`, `packages/`) — Wave 2 tracking (chartered run 23)

The REST matrix above covers `client/` endpoints only. The Python SDK's ergonomics layer is tracked here per Kevin's charter; each unit lands as one focused PR.

| unit | surface | client-python reference | status |
|---|---|---|---|
| W2-0a | `/v2/agents` parity: register, live-session-count, controller, session metadata/terminate, all 10 session_protocol routes | `agents_controller` routes | Complete (PR #59, merged ee4354d) |
| W2-0b | `/v2/agents/uploads*` client (reserve, raw-bytes content PUT, session-scoped read + streaming download) + typed `ApprovalCallback`/`AuthCallback` helpers on `callbacks` | `api/routes/uploads.py`, `schemas/uploads.py`, harness `models/callbacks.py` | Complete (PR #60, merged b839caa): `mistral-agents::uploads` + `RawBody::Bytes`/`RawRequest::put_bytes` in mistral-api + `callbacks::{ApprovalCallback, AuthCallback, ApprovalAnswer, AuthResult}` |
| W2-1 | Service-Account OAuth2 auth (client_credentials token exchange + auto-refresh on `ClientBuilder`, additive over static `ApiKey`) | `client/_hooks/service_account_auth.py` | Complete (PR #56, merged 0ffbdcf) |
| W2-2 | Workflows wait helpers (`execute_workflow_and_wait` / `wait_for_workflow_completion` polling/SSE) + `wf_v1` payload compression (gzip/zstd) + pluggable `BlobStorage` offload trait | `extra/workflows/encoding/` | Complete (PR #57, merged f60daf7) |
| W2-3 | Webhook HMAC signature verification (constant-time compare, `WebhookSigningSecret` / `SignatureHashAlgorithm` / `SignatureEncoding`) in `mistral-workflows::webhooks` | webhook signing models | Complete (PR #58, merged bd934d8) |
| W2-4 | Typed structured outputs `Chat::parse<T>` / `parse_stream` (feature-gated `schemars` JSON Schema; `create_json` unchanged) | `extra/struct_chat.py` | Complete (PR #61, merged c3437d3): `mistral-api` feature `schemars` → `chat::{Chat::parse, Chat::parse_stream, ParsedChatResponse<T>}`; gates pipeline builds/tests the feature explicitly |
| W2-5 | OpenTelemetry + W3C `traceparent` propagation + configurable redaction hooks (feature-gated `otel`) | `_hooks/tracing.py`, `_hooks/traceparent.py`, `extra/observability/` | Complete (PR #62, merged 8eae40f): `mistral-api::traceparent` (`Traceparent`, `TraceparentMode::{ExecuteOnly default, All, Off}`, injected header + execute-body field, caller value wins) + `mistral-api::observability::redaction` (`RedactionPolicy`, regex default policy with the Python sensitive-key/fragment/token tables, `CallbackRedactionPolicy`) + feature `otel` `observability::otel::Tracing` (one span per request, `"{METHOD} {path}"`, redacted attributes, status/error recorded) |
| W5 | Streaming/tool-calling ergonomics: fold a `ChatStream` of `CompletionChunk` deltas back into one `ChatResponse` | `extra/observability/streaming.py` (`accumulate_chunks_to_response_dict`) | Complete (PR #73): `mistral-api::chat::StreamAccumulator` (`new`/`push`/`finish`) + `ChatStream::collect_response()` — envelope `id`/`model`/`created`/`usage` first-wins, choices keyed by `index` (default 0, sorted at finish), text fragments concatenated per the `content_text` rule (non-text parts skipped, like the Python helper), tool-call deltas merged by `index` (appended when absent) with `id` last-wins and `function.name`/`arguments` fragments concatenated, `extra` maps merged first-wins; `object` set to `"chat.completion"` |
| W6 | OTEL GenAI convention formatting helpers: Mistral payloads → input/output message + tool-definition dicts (pure, no OTEL deps) | `extra/observability/formatting.py` (`_content_to_parts`, `_tool_calls_to_parts`, `format_input_message`, `format_output_message`, `format_tool_definition`) | Complete (PR #74, merged a49e19c): `mistral-api::observability::formatting` on `serde_json::Value` — `content_to_parts`/`tool_calls_to_parts`/`format_input_message`/`format_output_message`/`format_tool_definition`, Python `str()`/truthiness fallbacks mirrored (`py_str`/`is_truthy`), `function.result` entries mapped to the OTEL `tool` role, 42 unit tests ported from `extra/tests/test_formatting.py` |
| W7 | Opt-in telemetry config layer: mode resolution (`dedicated`/`global`/`false`, bool or string), `MISTRAL_SDK_TELEMETRY` env, OTLP endpoint resolution (`MISTRAL_OTLP_TRACES_ENDPOINT` override else `{server_url}/telemetry/v1/traces`), bearer formatting | `extra/observability/telemetry.py` (`_resolve_telemetry_mode`, `_resolve_provider_mode`, `_resolve_mistral_telemetry_env`, `_resolve_mistral_telemetry_endpoint`, `_as_bearer_token`) | Complete (PR #75, branch `feat/v2-mistral-sdk-w7-telemetry-config`): `mistral-api::observability::telemetry` (ungated, pure) — `TelemetryMode`/`TelemetrySetting`/`TelemetryConfigurationError`, `resolve_telemetry_mode`/`resolve_provider_mode`/`resolve_telemetry_env[_with]`/`resolve_telemetry_endpoint[_with]`/`as_bearer_token` + consts (`MISTRAL_SDK_TELEMETRY_ENV`, `MISTRAL_OTLP_TRACES_ENDPOINT_ENV`, `MISTRAL_TELEMETRY_PATH`, `DEFAULT_TELEMETRY_SERVER`, `OTEL_SERVICE_NAME`); env reads injectable (`*_with`) so tests are deterministic (no env mutation); 12 unit tests ported from `extra/tests/test_telemetry.py`. Exporter/provider lifecycle (opentelemetry-otlp) deferred — Rust attaches providers via `otel::Tracing::new`/`::global` (W2-5) |

| W8 | Strict JSON-schema helpers for structured outputs: recursive `additionalProperties: false` on object schemas (keeping existing ones, e.g. dict value schemas), the `json_schema` response-format wrapper, and object-checked JSON→model decoding with the Python error message | `extra/utils/response_format.py` (`response_format_from_pydantic_model`, `pydantic_model_from_json`) + `extra/utils/_pydantic_helper.py` (`rec_strict_json_schema`, `_json_type_name`) | Complete (PR #76, merged caca6cd): `mistral-api::chat::{strict_json_schema, response_format_json_schema, parse_json_object, json_type_name}` (ungated, pure `serde_json::Value` fns); `Chat::parse`/`parse_stream` now send `schemars::schema_for!(T)` made strict via `response_format_json_schema` (W2-4 previously sent the raw schema), and parse each choice's text via `parse_json_object` (non-object JSON → `Error::Decode` "Expected a JSON object to parse into …, got a JSON …"); 10 unit tests ported from `extra/tests/test_utils.py` + 2 StubServer tests in `tests/chat_parse.rs` (nested `$defs` strictness, non-object content error) |

| W9 | The rest of `extra/observability/redaction_policies.py`: the opt-in key-oriented `AttributeRedactionPolicy` (whole-value redaction for sensitive keys/fragments/non-primitives + optional redaction metadata), the `DEFAULT_PII_SECRET_PATTERNS` set (token patterns + email + credit-card + IPv4), the `redact_text`/`redact_value` (+counting) helpers, and span-name/status-description scanning on the regex policy | `extra/observability/redaction_policies.py` (`AttributeRedactionPolicy`, `DEFAULT_PII_SECRET_PATTERNS`, `_redact_text[_counting]`, `_redact_value[_counting]`, `_is_redaction_metadata`, `_redaction_metadata`) | Complete (PR #77, merged 248b349): `mistral-api::observability::redaction` gains `AttributeRedactionPolicy` (Value-based `redact_attributes_value` with `{key}.redacted_length`/`.redacted_count`/`.redacted_type`/`.redacted_matches` metadata, dash/dot-normalized fragment matching, `redact_status_description` → redacted value; plus a `RedactionPolicy` trait impl for the string view), `RedactionPattern` (plain regex or `card_like` — the credit-card pattern's Python look-around is enforced with manual `\w`/`-` boundary checks because the Rust `regex` crate has no look-around), `DEFAULT_PII_SECRET_PATTERNS`/`EMAIL_PATTERN`/`CREDIT_CARD_PATTERN`/`IPV4_PATTERN`, `default_pii_secret_patterns()`, `redact_text[_counting]`/`redact_value[_counting]`, `is_redaction_metadata`/`redaction_metadata`; `RegexRedactionPolicy` now defaults to the PII set and scans span name + status description (previously no-op, so tokens leaked into exported spans); the default stays the stricter key+content hybrid from W2-5. 31 unit tests ported from `extra/tests/test_redaction_policies.py` |

| W10-0 | New upstream module `client/destinations.py` (tag `beta.observability.destinations`, upstream syncs #667/#671): the 5 observability-destinations routes (create/list/get/update/delete) and their wire models (`ObservabilityDestination`, `CreateDestinationRequest`, `UpdateDestinationRequest`, `PipelineConfigSelector`, `PipelineConfigSampling`, `DestinationsResponse`) | `src/mistralai/client/destinations.py` @ `b53a00c8` | Complete (PR #81, merged `3f52434` on 2026-12-24, gates green on head `abf3fa7`): `mistral-api::destinations` — open enums `SourceKind`/`DestinationProtocol`/`DestinationsScope` with `Unknown(String)` preservation, lenient `extra` round-trip, `TYPED_KEYS` collision guards on create/update, `PipelineConfigSampling` open union kept as a lenient struct, `CreateDestinationRequest::new` defaulting `insecure=false`/`enabled=true` as in client-python; 3 StubServer contract tests; standing audit gate green (missing in Rust client 5 → 0, Rust routes 346 → 351, method mismatches 0) |

| W10-1 | Kevin-approved Option B minimal route-referenced wire drift (ruling relayed on plan note seq 90139, 2026-12-24; full inventory in plan question `w10-field-extra-drift-charter`): runs response fields + statuses/histogram, classifiers `ModerationContentChunk` inputs, documents `process_error_code`, error-body `code` field, and the 5 models `RunProgressSnapshot`, `RecordExecutionStatus`, `ModerationContentChunk`, `DocumentProcessErrorCode`, `HttpValidationErrorCode` | upstream field/model drift from syncs #667/#671 vs last bridged `9c155667` @ `b53a00c8` | Complete (PR #83, merged `b54d043` on 2026-12-24, gates green on head `b31a6ec`): `mistral-api` — `evaluations::{RecordExecutionStatus, ActiveRecordProgress, RunProgressSnapshot, HistogramBin, NumericStatistics}` + `EvaluationRun::{input_record_count, last_heartbeat_at, status_reason, progress_snapshot}`; `classifiers::ModerationContentChunk` (lenient struct, unknown chunk types preserved in `extra`) + `ClassifierInput::{Chunks, ChunkBatches}`; `documents::DocumentProcessErrorCode` + `Document::process_error_code`; `HttpValidationErrorCode` + `Error::validation_code()` (`Error::Validation` shape unchanged); 7 StubServer contract tests in `tests/w10_1.rs`; audit regen green (missing in Rust client 0, method mismatches 0, Rust routes 351 unchanged) |

| W10-2 | Kevin-approved Option A wire drift, slices 1-3 of 3 (ruling on plan note seq 90255, 2026-12-24): slice 1 audio cluster — speech `voice_locale`/`language` (request + session update), transcriptions `languages` (repeated multipart fields) + `transcription.flush_done` event / `input_audio.flush_now` client event, realtime WS `SpeechSession.language` / `SpeechSessionUpdate.{language,voice_locale}` / `TranscriptionSessionUpdate.languages` / `TranscriptionConnectRequest.languages`; slice 2 misc cluster — prompts `search` query, models base-card/capabilities fields, service-accounts `kind`, triggers `state`, webhooks `Gitlab` provider, billing `included`/`windows`/`merged`, connectors `linear_app`/`scopes_outdated`/`ConnectorErrorCode`, workflow stream error fields, error-body validation accessors; slice 3 observability cluster — `ObservabilityErrorCode` 65-literal open enum + nested `detail.error_code`/`detail.message` error-body accessors + `compare_runs` deprecation | upstream field drift from syncs #667/#671 @ `b53a00c8` | Slices 1+2+3 Complete (PR #84 merged `64eea0b` on 2026-12-24, gates green; PR #85 merged `165596b` on 2026-12-24, gates green; PR #87 merged `c1a2f82` on 2026-12-24, gates green): slice 1 — `mistral-api` `SpeechRequest::{voice_locale, language}` as `Nullable<String>` skip-if-absent with `TYPED_KEYS` 12→14 collision guard; `TranscriptionRequest.languages: Nullable<Vec<String>>` (repeated multipart fields per the crate's `context_bias` convention — upstream list-encoding VERIFIED 2026-12-26 at encoder level vs client-python @ `b53a00c8` (`forms.py` `serialize_multipart_form` List branch → `form[name] = [values]` under one field name → httpx2 `data=` per `basesdk.py:233` → repeated same-name parts in order; no upstream wire test exists; Rust order/count/stream pins in `tests/w10_2_languages_hardening.rs`)); `realtime_ws.rs` `TranscriptionFlushDone` (extra-flatten) + `TranscriptionEvent::FlushDone` parse/serialize arms + `TranscriptionConnection::flush_audio_now()`; 7 StubServer/loopback-WS contract tests in `tests/w10_2.rs`. Slice 2 — prompts `ListPromptsQuery.search`; models `BaseModelCard`/`ModelCapabilities` += audio/reasoning/billing fields; service_accounts `ServiceAccountKind` incl `app` + `kind` filter; triggers `TriggerState` incl `deactivated_by_mistral`; webhooks `WebhookProvider::Gitlab`; billing `BudgetDetail.{included,windows}` + `Budget.merged`; connectors `AuthenticationType::LinearApp`, `scopes_outdated`, `ConnectorErrorCode` + `Error::connector_code()`; workflow stream error fields (`ExecutionLogStreamData::Error(WorkflowStreamError)`, `RunHistoryStreamFrame::stream_error()`); error-body `Error::validation_{message,object,param,type}()`; 20 contract tests in `tests/w10_2_misc.rs` (12 api + 8 workflows). Slice 3 — `common.rs` `ObservabilityErrorCode` open enum (65 UPPER_SNAKE literals verified verbatim vs client-python @ `b53a00c8` + `Unknown(String)` round-trip, placed next to `HttpValidationErrorCode`, re-exported from lib.rs) + Api-scoped `Error::observability_code()`/`Error::observability_message()` parsing the NESTED `detail.error_code`/`detail.message` of the observability error body (`{"detail": {message, error_code}}`, raised on 400/404/408/409/422 — a 422 with object-shaped detail fails the Validation parse and lands in `Error::Api`); `Evaluations::compare_runs` marked `#[deprecated(since = "0.2.1")]` (no upstream counterpart, kept for backward compat pending a removal ruling, flagged for Kevin veto); 2 contract tests in `tests/w10_2_slice3.rs`. Voice-agent `timeout_ms` tree intentionally NOT typed (passthrough-JSON parents in `audio_sessions.rs`; needs own ruling); `self_revoke` excluded; Group C out |

| W10-3 | Wire-enum hardening: pin all 44 previously unpinned `wire_enum!` literal tables (168 literals) against upstream @ `b53a00c8` | upstream wire enums @ `b53a00c8` | Complete (PR #93, merged `742a799` on 2026-12-26, gates green; CI fix commit `88db509` for clippy `doc_lazy_continuation`): generator `/opt/team/runs/w10_3_gen.py` + pinned test file; `w10_3_verify.py` ALL CHECKS PASSED 44/44 tables, 168/168 literals |

| W10-4 | Wire-literal hardening for workflows + voice-agents: generated test files pinning wire literals against upstream @ `b53a00c8` (both halves in ONE non-draft PR per answer seq 93805) | upstream workflows/voice-agents wire literals @ `b53a00c8` | Complete (PR #94, merged `bf96823` on 2026-12-26, gates green on exact head `0e165fb`, CoS merged exact-head on green): workflows test file (956 lines) + voice-agents test file; generators `w10_4_gen.py` / `w10_4_voice_gen.py`; verifies `w10_4_verify.py` / `w10_4_voice_verify.py` ALL CHECKS PASSED |

| W10-5 | Close upstream parity gaps: `WebhookProvider::GooglePubsub` literal, `Destination::AmazonConnect` + `Unknown(Value)` open union, typed `AmazonConnectContact` view + session accessor | upstream syncs #667/#671 @ `b53a00c8` | Complete (PR #95, merged `1a9c8f9` on 2026-12-26, gates green on exact head `f141929`; delivered per answer seq 94041): `mistral-workflows::webhooks` GooglePubsub, `mistral-voice-agents` Destination AmazonConnect open union, additive `mistral-api` AmazonConnectContact + session accessor; `w10_5_verify.py` ALL CHECKS PASSED on main `0c15c40` |

| W10-6 | Voice-agent timeout-tree + tool-union wire models: `AudioTurnConfig`/`AudioInactivityConfig`/`AudioSTTConfig`/`AudioTurnDetectionConfig`, 6-variant tool union with `ToolFiller` open union + `Unknown(Value)`, function-tool `timeout_ms`, update twins, response accessors | upstream voice-agents wire models @ `b53a00c8` | Complete (PR #96, merged `0c15c40` on 2026-12-26, gates green on exact head `4ea9de2`; commits `1a10977` + `4ea9de2`; delivered per seq 94214 + seq 94242 Option A): `mistral-api::audio_config` placement with collision-free `mistral-voice-agents` re-exports, passthrough `Option<Value>` fields untouched (zero downstream breakage); `w10_6_verify.py` ALL CHECKS PASSED on main `0c15c40` |

| W10-7 | Parity-audit return-annotation blind-spot fix + regression tests + docs refresh (dispatch GO seq 94510; self_revoke HOLD seq 94511): `scripts/parity_audit.py` captures unannotated defs via balanced-paren signature scan (17 previously hidden route keys surfaced: 16 already implemented, self_revoke held, scorers DELETE newly surfaced); new `HELD_ROUTES` owner-ruling allow-list records `POST /v1/api-keys/self-revoke` as `held_owner_t2` (ref plan seq 90079) with a dedicated report section + stale-hold detection, instead of shipping the route; new `scripts/test_parity_audit.py` (12 stdlib tests incl. false-green guard and pre-fix reproduction) | `scripts/parity_audit.py`, upstream `client/` @ `b53a00c8` | Complete (PR #97, merged `03281b5` on 2026-12-26 by CoS exact-head on green CI, gates=987s): audit at main `0c15c40` reported Python routes 311, missing 0, method mismatch 1 (`DELETE /v1/observability/scorers/{}` — genuine gap, ruled via answer seq 94530), held 1 (self_revoke), extra 44, drift 173; local gates: 12/12 py tests pass, audit regenerated deterministically |

| W10-8 | Additive `Scorers::delete` (DELETE /v1/observability/scorers/{scorer_slug}) closing the gap surfaced by w10-7 (Kevin GO answer seq 94530, option a — small additive slice after PR #97 merges): `delete` mirroring the `update()` path-building (`encode_segment`) + 204-empty pattern, StubServer contract test `delete_sends_delete_and_returns_unit_on_204` + invalid-slug coverage | `crates/mistral-api/src/scorers.rs`, upstream `scorers.py` @ `b53a00c8` | Complete (PR #98, merged `9c05ba1` on 2026-12-26 by CoS exact-head on green CI, gates=1005s, exact head `ada787e`): audit at main `9c05ba1` reports Python routes 311, missing 0, method mismatches 0, held 1 (self_revoke), Rust routes 352, extra 44, drift 173; local gates green |

| W10-12 | Query-param drift residue, slice A — audit tooling precision per CoS ruling `answer:w10-12-query-param-drift-residue` (plan seq 95385, OPTION A APPROVED 2026-12-26T23:45Z): (1) Rust-side bracket-base attribution — map params sent as `request.query(format!("base[{key}]"), ..)` (batch list `metadata[{key}]`, workflow event stream `metadata_filters[{key}]`) now attribute their base wire family, previously invisible to the literal-only `QUERY_RE`; (2) Python-side nested-query-model flattening — a query field typed as a nested model attributes the inner model's query wire names, mirroring `utils/forms.py::_populate_form`'s BaseModel explode branch (verified @ `b53a00c8`: `query_filters=ConnectorsQueryFilters(supports_mcp=True)` serializes to top-level `supports_mcp=true`, never `query_filters=...`) | `scripts/parity_audit.py`, `scripts/test_parity_audit.py` | In flight (slice A PR): drift 25 → 23 at main `affc3fc` / upstream `b53a00c8`, zero wire change — GET /v1/batch/jobs + GET /v1/connectors rows cleared (params already on the Rust wire), GET /v1/workflows/events/stream now rust_only=`last_event_id` only (documented backward-compatible superset, ruling point 2; `supports_mcp` kept untouched); remaining 23 = 10 genuinely-missing scalar GET params (slice B) + 12 POST search/aggregate rows HELD for Kevin's Owner T2 wire-contract ruling (ruling point 3); 34/34 stdlib tests pass, audit exit 0, missing 0 |

**Intentionally deferred (out of scope unless chartered later):** `packages/azure`, `packages/gcp`. (`extra/voice_agents` was chartered as W3-6 by `kevin-charter-20261211-wave3-addendum-voice-agents-w3-6` and ported — see below.)

### `/v2/agents` (agents_controller) coverage — Wave 2 W2-0

Consumer HTTP/SSE parity of `crates/mistral-agents` with live `mistralai/dashboard` `agents_controller` (Kevin charter addendum 2026-12-10, W2-0a/W2-0b). The Rust authoring/runtime SDK (`Agent`/`PermissionPolicy`/`Sandbox`/local harness) stays out of scope.

| Route | Method | Rust accessor | Status |
| --- | --- | --- | --- |
| `/v2/agents/agents` | POST/GET | `agents::AgentsApi::create`/`list` | Complete (pre-W2) |
| `/v2/agents/agents/{id}` | GET/DELETE | `get`/`delete` | Complete (pre-W2) |
| `/v2/agents/agents/by-name/{name}` | GET | `get_by_name` | Complete (pre-W2) |
| `/v2/agents/agents/register` | POST | `agents::AgentsApi::register` → `RegisteredAgent` | Complete (W2-0a, PR #59) |
| `/v2/agents/agents/{id}/live-session-count` | GET | `agents::AgentsApi::live_session_count` → `AgentLiveSessionCount` | Complete (W2-0a, PR #59) |
| `/v2/agents/controller` | GET | `controller::Controller::info` → `ControllerInfo` (open `ControllerFeature` enum) | Complete (W2-0a, PR #59) |
| `/v2/agents/sessions` | POST/GET | `sessions::Sessions::create`/`list` (+ `permission_policy`, `metadata`, `agent_settings` on create) | Complete (W2-0a, PR #59) |
| `/v2/agents/sessions/{id}` | GET | `get` | Complete (pre-W2) |
| `/v2/agents/sessions/{id}/rename` | POST | `rename` | Complete (pre-W2) |
| `/v2/agents/sessions/{id}/archive` | POST | `archive` | Complete (pre-W2) |
| `/v2/agents/sessions/{id}/metadata` | POST | `sessions::Sessions::update_metadata` (RFC 7396 merge patch) | Complete (W2-0a, PR #59) |
| `/v2/agents/sessions/{id}/terminate` | POST | `sessions::Sessions::terminate` | Complete (W2-0a, PR #59) |
| `/v2/agents/sessions/{id}/commands` | POST | `send_command` (deprecated on the server) | Complete (pre-W2) |
| `/v2/agents/sessions/{id}/message/send` | POST | `send_message` | Complete (pre-W2) |
| `/v2/agents/sessions/{id}/events` + `/events/history` | GET | `events` (SSE) / `history` | Complete (pre-W2) |
| `/v2/agents/sessions/{id}/fork` | POST | `session_protocol::SessionProtocol::fork` → `ForkedSession` | Complete (W2-0a, PR #59) |
| `/v2/agents/sessions/{id}/instructions/upsert` + `/delete` | POST | `session_protocol::upsert_instructions`/`delete_instructions` → `Accepted` | Complete (W2-0a, PR #59) |
| `/v2/agents/sessions/{id}/plugins/set` | POST | `session_protocol::set_plugins` → `PluginsSetResult` | Complete (W2-0a, PR #59) |
| `/v2/agents/sessions/{id}/tool/call` | POST | `session_protocol::call_tool` → `ToolCallResult` | Complete (W2-0a, PR #59) |
| `/v2/agents/sessions/{id}/turn/start` + `/steer` + `/interrupt` | POST | `session_protocol::start_turn`/`steer_turn`/`interrupt_turn` | Complete (W2-0a, PR #59) |
| `/v2/agents/sessions/{id}/cancel` | POST | `session_protocol::cancel` → `Accepted` | Complete (W2-0a, PR #59) |
| `/v2/agents/sessions/{id}/callback/result` | POST | `session_protocol::callback_result` → `AcceptedWithEvent` | Complete (W2-0a, PR #59) |
| `/v2/agents/uploads` + `/uploads/{id}` + `/uploads/{id}/content` | POST/GET/PUT | `uploads` client | Complete (W2-0b, PR #60) |
| typed `ApprovalCallback`/`AuthCallback` helpers | — | `callbacks` module | Complete (W2-0b, PR #60) |

## Detailed module tables

Endpoint inventories below are unchanged from the run-1 audit; the per-module status headers reflect main @ f7ec62d.

### Core inference

#### chat.py — `Chat` — Complete — P0 (PR #7)
| method | HTTP | path | Rust equivalent | status | notes |
|---|---|---|---|---|---|
| complete | POST | /v1/chat/completions | `mistral-api::chat::Chat::create/create_json/create_value` | Complete | full v3.11 request field parity: metadata, penalties, min_tokens, top_k, logprobs family, n, prediction, prompt_mode, guardrails, prompt_cache_key, service_tier, watermarking, safe_prompt |
| stream | POST | /v1/chat/completions#stream | `Chat::stream` → `ChatStream` of `CompletionChunk` | Complete | typed tool-call deltas, thinking/ThinkChunk parts (with signature), logprob deltas, usage, [DONE]; SSE decoder in `mistral-api::sse` |
| parse / parse_stream (+async) | — | local helpers over complete/stream | — | n/a | structured-outputs convenience wrappers, not endpoints |

#### responses.py — `Responses` — Complete — P0 (PR #19)
| method | HTTP | path | Rust equivalent | status | notes |
|---|---|---|---|---|---|
| create (stream=True → SSE on same path) | POST | /v1/responses | `responses::Responses::create` / `stream` → `ResponseStream` | Complete | lenient `ResponseObject` (message/function_call/reasoning output items, usage, extra round-trip); 16 tagged `ResponseStreamEvent` variants + Unknown, [DONE] sentinel; full request parity (tools, tool_choice, reasoning, conversation, prompt, text, truncation, …) |
| count_input_tokens | POST | /v1/responses/input_tokens | `responses::Responses::count_input_tokens` | Complete | |

#### fim.py — `Fim` — Complete — P1 (PR #13)
| method | HTTP | path | Rust equivalent | status | notes |
|---|---|---|---|---|---|
| complete | POST | /v1/fim/completions | `fim::Fim::complete` → chat `ChatResponse` | Complete | model, prompt, suffix, temperature, top_p, max/min_tokens, stop, random_seed, metadata, prompt_cache_key |
| stream | POST | /v1/fim/completions#stream | `Fim::stream` → `ChatStream` | Complete | SSE chunks, [DONE] terminator |

#### embeddings.py — `Embeddings` — Complete — P0 (PR #12)
| method | HTTP | path | Rust equivalent | status | notes |
|---|---|---|---|---|---|
| create | POST | /v1/embeddings | `embeddings::Embeddings::create/embed_all` | Complete | model, input (One/Many), output_dimension, output_dtype, metadata, encoding_format |

#### models_.py — `Models` — Complete — P0 (PR #8)
| method | HTTP | path | Rust equivalent | status | notes |
|---|---|---|---|---|---|
| list | GET | /v1/models | `models::Models::list` | Complete | query params provider, model |
| retrieve | GET | /v1/models/{model_id} | `models::Models::get` → `ModelCard` | Complete | full capability flags |
| delete | DELETE | /v1/models/{model_id} | `models::Models::delete` | Complete | `DeleteModelResponse` |
| update | PATCH | /v1/fine_tuning/models/{model_id} | `models::Models::update` | Complete | body: name, description |
| archive | POST | /v1/fine_tuning/models/{model_id}/archive | `models::Models::archive` | Complete | `ArchiveModelResponse` |
| unarchive | DELETE | /v1/fine_tuning/models/{model_id}/archive | `models::Models::unarchive` | Complete | |

#### ocr.py — `Ocr` — Complete — P0 (PR #12)
| method | HTTP | path | Rust equivalent | status | notes |
|---|---|---|---|---|---|
| process | POST | /v1/ocr | `ocr::Ocr::process` | Complete | all option fields: image_limit, image_min_size, bbox/document_annotation_format, document_annotation_prompt, extract_header/footer, include_blocks, confidence_scores_granularity, pages, include_image_base64; response (pages, blocks, dimensions, images, usage) covered |

#### files.py — `Files` — Complete — P0 (PR #9)
| method | HTTP | path | Rust equivalent | status | notes |
|---|---|---|---|---|---|
| upload | POST | /v1/files (multipart) | `files::Files::upload` | Complete | incl. expiry, visibility |
| list | GET | /v1/files | `files::Files::list` | Complete | include_total, sample_type, source, search, mimetypes |
| retrieve | GET | /v1/files/{file_id} | `files::Files::get` | Complete | `FileObject` full |
| delete | DELETE | /v1/files/{file_id} | `files::Files::delete` | Complete | `DeletedFile` |
| download | GET | /v1/files/{file_id}/content | `files::Files::download` → `RawStream` | Complete | |
| get_signed_url | GET | /v1/files/{file_id}/url | `files::Files::signed_url` | Complete | query expiry (hours, 1–168, default 24); `SignedUrlResponse` |

### Agents & conversations

#### agents.py — `Agents` — Complete — P0 (PR #11)
| method | HTTP | path | Rust equivalent | status | notes |
|---|---|---|---|---|---|
| complete | POST | /v1/agents/completions | `mistral-conversations::agents_v1::AgentsV1::complete` → chat `ChatResponse` | Complete | agent_id + chat messages + white-listed completion fields |
| stream | POST | /v1/agents/completions#stream | `AgentsV1::stream` → `ChatStream` | Complete | SSE `CompletionChunk` chunks, [DONE] sentinel |

#### beta_agents.py — `BetaAgents` — Complete — P0 (PR #15)
All 12 `/v1/agents*` CRUD/version/alias endpoints typed in `mistral-conversations::agents_crud` (create, list, list_pages, get, update PATCH, delete, update_version, list_versions, get_version, create_version_alias PUT, list_version_aliases, delete_version_alias), reusing `CompletionArgs`/`ConversationTool`/`GuardrailConfig`; lenient `Agent`/`AgentListPage`/`AgentAliasResponse`; `AgentListFilter` shared by list+list_pages. v1 `CreateAgentRequest`: model, name, instructions, tools, completion_args, guardrails, description, handoffs, metadata, version_message.

#### conversations.py — `Conversations` — Complete — P0 (PR #10)
All 11 `/v1/conversations*` endpoints in the new `mistral-conversations` crate incl. 3 SSE streams (start/append/restart + `_stream` variants injecting `stream: true` with `Accept: text/event-stream` → `ConversationStream` of `ConversationEvent`): start, list, get, delete, append, get_history, get_messages, restart, start_stream, append_stream, restart_stream. Typed requests (Nullable tri-state, extra round-trip, TYPED_FIELDS guards), `Entry` union (6 variants + Unknown), Conversation Agent/Model union, `CompletionArgs`, `ConversationTool` union, `ToolCallConfirmation`.

#### connectors.py — `Connectors` — Complete — P1 (PR #41)
All 22 `/v1/connectors*` endpoints in `mistral-api::connectors`: create/list/get/update/delete; get_auth_url; share/unshare (+organization variants); activate/deactivate_for_consumer; call_tool; list_tools; get_authentication_methods; list/delete/create/update credentials (organization/workspace/user). MCP/HTTP client factories remain local helpers in Python (not routes).

#### extra/connectors_gateway.py + connectors_gateway_errors.py — connectors gateway — Complete — P1 (W3-3)
`mistral-api::connectors_gateway` (port of client-python `extra/connectors_gateway.py` + `extra/connectors_gateway_errors.py`): `gateway_url` builds `{base}/v1/connectors-gateway/{quote(connector, safe="")}/{http|mcp}`; `ensure_allowed_url` rejects any request leaving the gateway base (different origin, non-subpath, dot segments after percent-decoding — checked on the raw path before the URL parser normalises `%2e%2e`, plus on the parsed URL for `..%2F`; encoded slashes `heads%2Fmain` allowed) as `Error::InvalidConfig` before any request; `ConnectorsGateway` (via `Client::connectors_gateway`, `.mcp()`, `.with_credentials_name()`) validates each path, sends the `x-credentials-name` header and goes through the new `Client::send_raw` (one attempt, any status returned, no status-based retry — matching client-python's gateway transport), with `get`/`post_json`/`put_json`/`patch_json`/`delete` conveniences. `errors` holds the RFC 9209 `Proxy-Status` parser (`parse_proxy_status`, token|string members + parameters, anchored cursor like Python's `match(s, pos)`) and the typed `ConnectorsGatewayError { status, proxy_status, proxy_error, proxy_status_code: Option<u16> (decimal only), details }` raised when an error response carries a `connectors-gateway` member with an `error` param; other error statuses map to `Error::Api`, 3xx passes through (no redirect following). StubServer contract tests in `crates/mistral-api/tests/connectors_gateway.rs` (27 tests). The MCP session layer (`mcp_client`, needs the `mcp` package) stays with W3-5 `extra/mcp`.

#### skills.py — `Skills` — Complete — P2 (PR #44)
9 endpoints on `/v2/skills` + versions in `mistral-api::skills`.

#### extra/workflows/connector_auth.py + connector_slot.py — workflow connector OAuth handshake — Complete — P1 (W3-3b)
`mistral-workflows::connector_auth` (port of client-python `extra/workflows/connector_auth.py` + `connector_slot.py`): `ConnectorSlot` / `ConnectorBindings` / `ConnectorExtension` / `WorkflowExtensions` with `from_connectors` + `to_dict` serialising to `{"mistralai": {"connectors": {"bindings": [...]}}}` (exclude_none), sent as the `extensions` of the execute request; `ConnectorAuthTaskState` (connector_name, connector_id, credentials_name, auth_url, message + extra round-trip) validated from the `attributes.payload.value` of `CUSTOM_TASK_STARTED` events with `custom_task_type == "connector_auth"`; `Workflows::execute_with_connector_auth` starts the execution, streams `GET /v1/workflows/events/stream` (`root_workflow_exec_id=exec`, `workflow_exec_id=*`, `parent_workflow_exec_id=*`, resuming at `start_seq = broker_sequence + 1`), invokes the `on_auth_required` callback per auth event, ends on the root's terminal event only (child terminal events don't end the run), reconnects with `min(2^attempt, 30)`s back-off on dropped connections / typed SSE error frames (max 10 attempts, then warns and falls through), and finally polls `GET /v1/workflows/executions/{id}` via the existing `wait_for_workflow_completion` — non-`COMPLETED` status maps to `ConnectorAuthError::Failed` (Python `RuntimeError`), exhausted `max_polling_attempts` to `ConnectorAuthError::TimedOut` (Python `TimeoutError`). StubServer contract tests in `crates/mistral-workflows/tests/connector_auth.rs` (11 tests, `start_paused` time for the back-off, no sleep races).

#### extra/workflows/encoding/storage — cloud BlobStorage adapters (S3/GCS/Azure) — Complete — P1 (W3-4)
`mistral-workflows::encoding::storage` (port of client-python `extra/workflows/encoding/storage/blob_storage.py` + `_s3.py` / `_gcs.py` / `_azure.py`), each adapter behind its own cargo feature (`s3` / `gcs` / `azure`, off by default, gated in `.woodpecker/gates.yaml`): all implement the pluggable `encoding::BlobStorage` trait over the provider REST API with reqwest (rustls only). `S3BlobStorage` — path-style `{endpoint}/{bucket}/{key}` with AWS Signature Version 4 signing (`signing::sigv4_authorization`, pinned to the AWS documented IAM vector), `endpoint_url` or `https://s3.{region|us-east-1}.amazonaws.com`, credentials from config or `AWS_ACCESS_KEY_ID`/`AWS_SECRET_ACCESS_KEY`/`AWS_SESSION_TOKEN`, upload returns the raw `{endpoint}/{bucket}/{key}` URL, `NoSuchKey`/404 → `EncodingError::BlobNotFound` (Python `BlobNotFoundError`). `GcsBlobStorage` — GCS JSON API (`{api_root}/storage/v1/b/{bucket}/o/...`, default `https://storage.googleapis.com`, custom `api_root` = emulator), media upload via `POST /upload/storage/v1/b/{bucket}/o?uploadType=media&name=…` returning `selfLink`, optional bearer token, `size` parsed from the JSON string, 404 → not found. `AzureBlobStorage` — connection-string parsing (`AccountName`/`AccountKey`/`BlobEndpoint`/`EndpointSuffix`, mutual exclusivity of connection string vs account URL enforced as in Python) with `SharedKey` HMAC-SHA256 signing (`x-ms-date` RFC 1123, `x-ms-version: 2020-12-06`, `x-ms-blob-type: BlockBlob` on upload), or account URL + bearer token (the `DefaultAzureCredential` path); upload returns `blob_client.url`. `get_blob_storage(&BlobStorageConfig)` is the port of Python's `get_blob_storage` factory: validates the provider-required field (`bucket_name` / `bucket_id` / `container_name` → `EncodingError::Offloading`, Python `WorkflowPayloadOffloadingException`) and returns `Arc<dyn BlobStorage>`; `BlobStorageConfig` now carries all provider fields (serde `exclude_none`, `StorageProvider` serialises lowercase `s3`/`gcs`/`azure` like Python). StubServer contract tests in `crates/mistral-workflows/tests/encoding_storage.rs` (21 tests) + signing known-answer unit tests.

#### extra/run + extra/mcp — client-side run loop + MCP client — Complete — P1 (W3-5)
`mistral-conversations::run` (feature `run`, port of client-python `extra/run/` + the custom `run_async`/`run_stream_async` of `client/conversations.py`): `RunContext` (model XOR agent_id, conversation_id, output_format, request_count, continue_on_fn_error) with `register_fn` (explicit `ToolSpec` name/description/parameters + async executor closure — the Rust counterpart of Python's docstring-parsing `create_tool_call`), `execute_function_calls`, `get_tools`, `prepare_agent_request` (fetches the agent via `AgentsV1::get`, PATCHes it with the context's tools replacing same-named function tools + the output format) and `prepare_model_request` (output format injected into `completion_args`). `Conversations::run` loops start/append, executes registered tools and appends their `function.result` entries until no function calls remain; `Conversations::run_stream` streams every conversation event plus `function.result` events and ends with `RunStreamItem::Done(RunResult)`. Tool calls needing confirmation (or server-side `confirmation_status: "pending"`) stop the run with `RunError::Deferred(DeferredToolCalls)`; `DeferredToolCallResponse` confirmations/rejections passed back as `RunInputs` are processed by `process_deferred_responses` (confirm → execute or `allow`, reject → result entry or `deny`). `RunResult` carries input/output entries, conversation id and files, with `output_as_text` + stream reconstitution (`reconstitute_entries` groups events by `output_index`). Feature `mcp` adds `run::mcp` (port of `extra/mcp/`): a JSON-RPC 2.0 `McpSession` over a split sink/source `Transport` — stdio (child process, newline-delimited), SSE (GET stream + POST to the announced endpoint) and streamable-HTTP (POST, JSON or SSE response, `mcp-session-id` header) — with `McpClient` (`McpStdioClient`/`McpSseClient`/`McpStreamableHttpClient`) converting `tools/list` to Mistral function tools and `tools/call` text content, `RunMcpTool` registering MCP tools into a `RunContext`, and the OAuth2 helpers of `extra/mcp/auth.py` (well-known metadata discovery + spec fallback endpoints, dynamic client registration, authorization URL, token/refresh form POSTs; `McpSseClient` auth flow: `get_auth_url_and_state`, `get_token_from_auth_response`, `refresh_auth_token`, `requires_auth`). StubServer contract tests in `crates/mistral-conversations/tests/run.rs` (11 tests) and `tests/run_mcp.rs` (9 tests).

#### extra/voice_agents — session & worker runtime — Complete — P1 (W3-6)
New crate `crates/mistral-voice-agents` (port of client-python `extra/voice_agents/`: `audio.py`, `client.py`, `errors.py`, `events.py`, `session.py`, `tools.py`, `transport.py`, `utils.py`, `worker.py`), layered so `cargo test --workspace` stays portable with zero native audio/WebRTC deps. Core (default features): typed `VoiceAgentError` hierarchy (Connection with the fatal `error_event`, Dependency, Configuration, Rest); typed events (`parse_voice_agent_event` for `tool_call.started`/`tool_call.ended`/`transcription.segment`/`agent.state.changed`/`error` + SDK-local `connected`/`disconnected`/`unhandled_tool`/`unknown`/raw audio, lenient `extra` round-trip); tools (`ToolDeclaration` web_search/document_library/connector/function/transfer_call/hang_up with destinations + fillers, `VoiceAgentTool` wrapper with `to_wire`/`from_value` and the function-only `timeout_ms` rule, `FunctionHandler` trait + `function_tool` closure builder, `check_function_handlers` mismatch/unpaired checks); pluggable `AudioInterface` and `VoiceTransport` ports (BoxFuture async ports like `BlobStorage`); `VoiceAgentSession` lifecycle (connect-once, `wait` raising the fatal error, idempotent `close` deleting the remote session via `audio_sessions().close`, transcript accumulation by segment id, input pump, fatal-error auto-close); `FunctionCallDispatcher` for the `mistral.function_tool` RPC with codes 2400/2404/1 + `unhandled_tool` emission; LiveKit disconnect-reason mapping, connect-error messages, `PcmBuffer` + 20 ms mixer; `WorkerTokenClient` (`POST /v1/audio/workers/registration-token`, https-unless-loopback guard for `base_url`/`ws_url`); `init()` building the session through `mistral-api::audio_sessions` with tool/handler merging and `agent_version` validation. Feature `livekit`: `LiveKitTransport` over a `RoomDriver` port + `livekit_transport_factory` + `run_worker` (the native WebRTC binding needs clang 21+/webrtc-sys, unavailable in headless CI, so consumers plug their own `RoomDriver`). Feature `audio-device`: cpal-backed `DefaultAudioInterface` (48 kHz mono i16, 20 ms frames, bounded output buffer). Tests: 10 fake-transport session integration tests + 8 unit tests (events/tools/mixer/URL guard) + doctests; live create/close smoke `#[ignore]`d in `tests/live.rs`.

#### beta_prompts.py — `BetaPrompts` — Complete — P2 (PR #45)
9 endpoints on `/v2/prompts` + versions in `mistral-api::prompts`.

### Workflows & executions

#### workflows.py — `Workflows` — Complete — P0 (12 endpoints)
`mistral-workflows::control_plane` (12 fns): get_workflows, get_workflow_registrations, execute_workflow, execute_workflow_registration, get_workflow, update_workflow, get_workflow_registration, bulk_archive_workflows, bulk_unarchive_workflows, add_workflow_tags, archive_workflow, unarchive_workflow. `execute_workflow_and_wait` / `wait_for_workflow_completion` are client-side polling wrappers, not routes.

#### executions.py — `Executions` — Complete — P0 (17 endpoints, all `/v1/workflows/executions*`)
`mistral-workflows::executions` (17 fns): get/history; signal, query, terminate, cancel, reset, update (+ batch terminate/cancel); trace info/otel/summary/events; stream (SSE); logs + logs/stream (SSE). Bodies: `SignalInvocationBody`, `QueryInvocationBody`, `ResetInvocationBody`, `UpdateInvocationBody`, `BatchExecutionBody`.

#### workflows_runs.py — `WorkflowsRuns` — Complete — P0
`mistral-workflows::runs_events`: list_runs `GET /v1/workflows/runs`; get_run `GET /v1/workflows/runs/{run_id}`; get_run_history `GET /v1/workflows/runs/{run_id}/history`.

#### workflows_events.py + events.py — Complete — P0
`mistral-workflows::runs_events`: get_stream_events `GET /v1/workflows/events/stream` (SSE, Last-Event-ID resume); get_workflow_events `GET /v1/workflows/events/list` (events.py is a duplicate mount of the same surface).

#### metrics.py — `Metrics` — Complete — P0
`mistral-workflows::runs_events`: get_workflow_metrics `GET /v1/workflows/{workflow_name}/metrics`.

#### schedules.py — `Schedules` — Complete — P0 (8 endpoints on `/v1/workflows/schedules`)
`mistral-workflows::schedules` (8 fns): get_schedules, schedule_workflow, get_schedule, unschedule_workflow, update_schedule, pause_schedule, resume_schedule, trigger_schedule.

#### deployments.py — `Deployments` — Complete — P0 (14 endpoints on `/v1/workflows/deployments*`)
`mistral-workflows::deployments` (14 fns): unharden, list, create, update, delete, get, stop, start, restart, list workers, get/create archive, get/stream logs (SSE). **Run 23 P1 bugfix:** `create_deployment_archive` now posts to the collection-level `POST /v1/workflows/deployments/archives` with body `{"size": …}` (no `{name}` path param), matching `client-python` `create_deployment_archive`; the old `POST /v1/workflows/deployments/{name}/archive` path was wrong. Contract test updated in `crates/mistral-workflows/tests/deployments.rs`.

#### triggers.py — `Triggers` — Complete — P1 (5 endpoints on `/v1/triggers` + `/{id}/events`) — PR #28
`mistral-workflows::triggers` (5 fns: create_trigger, list_triggers, get_trigger, delete_trigger, list_trigger_events) merged as PR #28 = 0ded8ae on main (run 19; Kevin merged directly at 2026-12-10T05:59:29Z). Typed `CreateTrigger`/`Trigger`/`TriggerEvent`/`TriggerEventList`/`ListTriggers`/`ListTriggerEvents` + `OwnerType`; lenient decoding with extra round-trip; StubServer contract tests in `crates/mistral-workflows/tests/triggers.rs`. Local gates green on c8fc34e (run 18).

### Batch, jobs, classifiers

#### batch.py + jobs.py — `Batch`/`Jobs` — Complete — P1 (5 endpoints on `/v1/batch/jobs`)
`mistral-api::batch` (PR #17): list (filters incl. repeated status, metadata[key]=value, order_by), create (`ApiEndpoint` enum incl. /v1/chat/completions, /v1/embeddings, /v1/fim/completions, /v1/moderations, /v1/ocr, /v1/classifications, /v1/conversations, /v1/audio/transcriptions; input_files or inline request lines), get, delete, cancel. `jobs.py` in client-python v3.11 aliases the same `/v1/batch/jobs*` paths. Lenient `BatchJob`/`BatchError`/`ListBatchJobsResponse`/`DeleteBatchJobResponse` with extra round-trip.

#### extra/batch/client.py — high-level batch helper — Complete — P1 (W3-2)
`mistral-api::batch::extra` (port of client-python `extra/batch/client.py`, 1066 lines): pure wire format `BatchInput` (from_payload / from_jsonl_bytes / from_jsonl_str / to_jsonl_bytes / to_requests / len, compact `{"custom_id":…,"body":…}` lines) and `BatchOutput<R>` (from_jsonl_bytes typed parser; responses / request_errors / response_errors; results() / ordered() with fail-loud `BatchError`); `BatchRequestError` / `BatchResponseError` / `BatchFailure`; `BatchJobHandle` snapshot; `BatchClient<'a, R = Value>` lifecycle primitives (upload purpose=batch, download, signed_url, delete, create from `BatchSource::Input|File`, get, refresh, cancel, wait with tokio paused-clock-deterministic polling, stream_results, output, error_output) plus end-to-end `run` (inline vs upload over `inline_threshold`, whole-job retry, quiet cancel + input cleanup on abort, optional result-file cleanup) returning a settled `BatchResult<R>` (by_id / errors / response_errors / ordered). StubServer contract tests in `crates/mistral-api/tests/batch_extra.rs` (17 tests, `start_paused` time, no sleep races).

#### classifiers.py — `Classifiers` — Complete — P1 (4 endpoints)
`mistral-api::classifiers` (PR #14, #16): moderate `POST /v1/moderations`; moderate_chat `POST /v1/chat/moderations`; classify `POST /v1/classifications`; classify_chat `POST /v1/chat/classifications`. Text sent under wire key `input` (str|list), metadata/queries Nullable, extra round-trip, TYPED_KEYS guards; lenient responses.

#### scorers.py — `Scorers` — Complete — P1 (5 endpoints on `/v1/observability/scorers`)
`mistral-api::scorers` (PR #30; delete added w10-8): list, create (llm_judge config), get, update (PATCH), delete (DELETE, 204-empty).

#### optimizations.py — `Optimizations` — Complete — P1 (3 endpoints on `/v1/observability/optimizations` + trials)
`mistral-api::optimizations` (PR #31).

### Audio / speech / realtime

| module | status | priority | endpoints | Rust coverage |
|---|---|---|---|---|
| audio.py (aggregator: speech/transcriptions/voices/sessions/agents + realtime WS) | Complete | P1 | — | submodules below; WS realtime excepted |
| audio_agents.py `/v1/audio/agents*` | Complete | P1 | 7 | `mistral-api::audio_agents` (PR #42): list/create/get/update/delete/list_versions/list_sessions |
| audio_sessions.py `/v1/audio/sessions*` | Complete | P1 | 4 | `mistral-api::audio_sessions` (PR #50): create/get/update/close |
| speech.py `POST /v1/audio/speech` (+stream SSE) | Complete | P1 | 1 | `mistral-api::speech`: complete + stream — TTS; input, model, voice_id, ref_audio, response_format, watermarking, expressiveness, phoneme_hints, conversation_history, stream |
| transcriptions.py `POST /v1/audio/transcriptions` (+#stream) | Complete | P1 | 2 | `mistral-api::transcriptions` (PR #18): STT multipart (model, file/file_url/file_id, language, diarize, speaker_references, timestamp_granularities, context_bias) + SSE stream |
| realtime.py + realtime_sessions.py `POST /v1/client/sessions` + WS | Complete | P2 | 1 + WS | `mistral-api::realtime_sessions` (PR #39) covers `POST /v1/client/sessions`; `mistral-api::realtime_ws` (PR #52) covers `wss://…/v1/audio/transcriptions/realtime` + `/v1/audio/speech/realtime` |
| voices.py `/v1/audio/voices*` + `/v2/audio/voices` | Complete | P2 | 7 | `mistral-api::voices`: list (v1, deprecated upstream), create, delete, **get, update (PATCH), get_sample (raw `audio/wav` bytes), list_v2 (`GET /v2/audio/voices` cursor page `VoiceListPage{data,next_page_token}` with exploded `gender`/`language` query) — the last 4 landed in the run 23 P1 bugfix PR** |
| watermarking.py `POST /v1/watermarking/detect` (json + multipart) | Complete | P2 | 2 | `mistral-api::watermarking` (PR #49) |

### Libraries / documents / RAG

| module | status | endpoints | Rust coverage |
|---|---|---|---|
| libraries.py `/v1/libraries*` | Complete (P1) | 6 CRUD + deprecated PUT alias + share list/create/delete (via accesses.py) | `mistral-api::libraries` (PR #35) |
| documents.py `/v1/libraries/{library_id}/documents*` | Complete (P1) | 11 (list/upload/get/update/delete/text_content/status/signed-url/extracted-text-signed-url/reprocess + deprecated PUT) | `mistral-api::documents` (PR #36) |
| rag.py | Complete (P1) | aggregator (ingestion_pipeline_configurations) | `mistral-api::ingestion_pipelines` (PR #40) |
| search_indexes.py `/v1/context/search-indexes*` | Complete (P1) | 15 (CRUD, ingest/delete documents, search, navigate, read, grep, get_chunk, summary get/generate/set) | `mistral-api::search_indexes` (PR #37) |
| ingestion_pipeline_configurations.py `/v1/rag/ingestion_pipeline_configurations*` | Complete (P1) | 3 (list, register PUT, update_run_info) | `mistral-api::ingestion_pipelines` (PR #40) |
| accesses.py `/v1/libraries/{library_id}/share` | Complete (P1) | 3 (list/update_or_create/delete) | `mistral-api::libraries` share ACLs (PR #35) |

### Observability / evaluations / datasets

| module | status | priority | endpoints | Rust coverage |
|---|---|---|---|---|
| observability.py | Complete | P1 | aggregator | submodules below |
| logs.py `/v1/observability/logs*` | Complete | P1 | 3 (search POST, fields, field options) | `mistral-api::logs` (PR #33) |
| spans.py `/v1/observability/spans*` | Complete | P1 | 11 (search/aggregate/evaluations search+aggregate/latest, pipeline-results, fields+options) | `mistral-api::spans` (PR #34) |
| traces.py `/v1/observability/traces*` | Complete | P1 | 7 (search/aggregate/fields/get/spans/span/options) | `mistral-api::traces` (PR #32) |
| evaluations.py + evaluations_projects/records/runs | Complete | P2 | 17 (pipelines CRUD, evaluations_v2, runs search/compare/statistics, records) | `mistral-api::evaluations` (PR #47) |
| datasets.py + datasets_records.py | Complete | P2 | 19 (dataset CRUD, records CRUD/bulk, imports from file/spans/dataset, export jsonl, tasks) | `mistral-api::datasets` (PR #48) |
| destinations.py `/v1/observability/destinations*` | Complete (PR #81, merged `3f52434` on 2026-12-24) | P2 | 5 (list/create/get/update/delete) | `mistral-api::destinations` (PR #81) |

### Platform / admin

| module | status | priority | endpoints | notes |
|---|---|---|---|---|
| webhooks.py `/v1/webhooks*` | Complete | P1 | 5 | `mistral-workflows::webhooks` (PR #29): list/create/get/delete/get_signing_secret |
| billing.py `/v1/billing/*` | Complete | P2 | 2 | `mistral-api::billing` (PR #38): get_budget, get_subscription |
| users.py | Complete | P2 | 4 | `mistral-api::users` (PR #46): `/v1/users/me`, organizations, workspaces, `/v1/whoami` |
| service_accounts.py `/v1/service-accounts*` | Complete | P2 | 8 | `mistral-api::service_accounts` (PR #43): CRUD + roles |

## Conventions for bridging (Units 2..N)

Follow the repo's existing conventions (see `docs/design/interfaces/*.md`): Rust 2024, `unsafe_code = "forbid"`, `unwrap_used`/`expect_used` denied, `clippy::all = "deny"`, lenient decoding + `extra: Map<String, Value>` round-trip, serialized key order `model` first on requests, `TYPED_FIELDS` collision checks, and `mistral-test-support::StubServer` contract tests per endpoint with fixtures copied from `client-python` models (record file + sha256 in `tests/fixtures/SOURCES.md`). New modules land as new files under `crates/mistral-api/src/<module>/` (or a new crate for large families like Conversations/Observability), keeping `sdk-v0.2.x`/`v0.3.x` backward-compatible for hivemind-v2 and axiomrift. One focused PR per unit, `gh pr create` + `gh pr merge <n> --merge --auto`.
