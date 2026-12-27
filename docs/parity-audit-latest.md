# Automated parity audit — client-python vs mistral-sdk-rust

- Python SDK: `mistralai/client-python` @ `b53a00c8` (`src/mistralai/client` + `src/mistralai/extra`)
- Rust SDK: `mistral-sdk-rust` @ `affc3fc` (`crates/*/src`)
- Python routes: **311** (client + extra), Rust routes: **352**
- Missing in Rust (`client/`): **0**, method mismatches: **0**, extra in Rust: 44, query-param drift: 23, unresolved Rust call sites: 0
- Held by owner ruling (recorded in `HELD_ROUTES`, reported below, not gated): **1**
- `extra/` backlog (W3-2..W3-5 scope, not gated): 0 routes

Generated deterministically by `scripts/parity_audit.py` (stdlib only, no network).

## Missing in Rust — client/ routes (gate: must be 0) (0)

None.

## Held — owner-ruling one-way doors (recorded in HELD_ROUTES, not gated) (1)

| method | path | status | ref | reason | files |
|---|---|---|---|---|---|
| POST | /v1/api-keys/self-revoke | held_owner_t2 | plan seq 90079 | Owner T2 one-way door: irreversible server-side caller API-key revocation with zero internal consumer demand; requires Kevin's explicit Owner sign-off. CoS hold: answer:w10-7-self-revoke-ruling (plan seq 94511); queued in Kevin's Owner T2 decision batch. Do not implement without that ruling. | ['src/mistralai/client/api_keys.py::self_revoke'] |

## Method mismatch (same path, different HTTP method) (0)

None.

## extra/ backlog — Python extra routes not yet in Rust (W3-2..W3-5) (0)

None.

## Extra in Rust (no Python route at that path) (44)

| method | path | files |
|---|---|---|
| POST | /v2/agents/agents | ['crates/mistral-agents/src/agents/mod.rs:70'] |
| GET | /v2/agents/agents | ['crates/mistral-agents/src/agents/mod.rs:87'] |
| GET | /v2/agents/agents/{} | ['crates/mistral-agents/src/agents/mod.rs:114'] |
| GET | /v2/agents/agents/by-name/{} | ['crates/mistral-agents/src/agents/mod.rs:135'] |
| DELETE | /v2/agents/agents/{} | ['crates/mistral-agents/src/agents/mod.rs:158'] |
| POST | /v2/agents/agents/register | ['crates/mistral-agents/src/agents/mod.rs:183'] |
| GET | /v2/agents/agents/{}/live-session-count | ['crates/mistral-agents/src/agents/mod.rs:207'] |
| GET | /v2/agents/sessions/{}/callbacks | ['crates/mistral-agents/src/callbacks/mod.rs:77'] |
| GET | /v2/agents/sessions/{}/callbacks/stream | ['crates/mistral-agents/src/callbacks/mod.rs:104'] |
| POST | /v2/agents/sessions/{}/callbacks/{} | ['crates/mistral-agents/src/callbacks/mod.rs:136'] |
| GET | /v2/agents/controller | ['crates/mistral-agents/src/controller.rs:43'] |
| POST | /v2/agents/sessions/{}/fork | ['crates/mistral-agents/src/session_protocol.rs:91'] |
| POST | /v2/agents/sessions/{}/instructions/upsert | ['crates/mistral-agents/src/session_protocol.rs:114'] |
| POST | /v2/agents/sessions/{}/instructions/delete | ['crates/mistral-agents/src/session_protocol.rs:137'] |
| POST | /v2/agents/sessions/{}/plugins/set | ['crates/mistral-agents/src/session_protocol.rs:156'] |
| POST | /v2/agents/sessions/{}/tool/call | ['crates/mistral-agents/src/session_protocol.rs:175'] |
| POST | /v2/agents/sessions/{}/turn/start | ['crates/mistral-agents/src/session_protocol.rs:195'] |
| POST | /v2/agents/sessions/{}/turn/steer | ['crates/mistral-agents/src/session_protocol.rs:214'] |
| POST | /v2/agents/sessions/{}/turn/interrupt | ['crates/mistral-agents/src/session_protocol.rs:237'] |
| POST | /v2/agents/sessions/{}/cancel | ['crates/mistral-agents/src/session_protocol.rs:256'] |
| POST | /v2/agents/sessions/{}/callback/result | ['crates/mistral-agents/src/session_protocol.rs:279'] |
| POST | /v2/agents/sessions | ['crates/mistral-agents/src/sessions/mod.rs:98'] |
| GET | /v2/agents/sessions | ['crates/mistral-agents/src/sessions/mod.rs:115'] |
| GET | /v2/agents/sessions/{} | ['crates/mistral-agents/src/sessions/mod.rs:148'] |
| POST | /v2/agents/sessions/{}/rename | ['crates/mistral-agents/src/sessions/mod.rs:174'] |
| POST | /v2/agents/sessions/{}/archive | ['crates/mistral-agents/src/sessions/mod.rs:195'] |
| POST | /v2/agents/sessions/{}/metadata | ['crates/mistral-agents/src/sessions/mod.rs:224'] |
| POST | /v2/agents/sessions/{}/terminate | ['crates/mistral-agents/src/sessions/mod.rs:247'] |
| POST | /v2/agents/sessions/{}/commands | ['crates/mistral-agents/src/sessions/mod.rs:272'] |
| POST | /v2/agents/sessions/{}/message/send | ['crates/mistral-agents/src/sessions/mod.rs:296'] |
| GET | /v2/agents/sessions/{}/events/history | ['crates/mistral-agents/src/sessions/mod.rs:322'] |
| GET | /v2/agents/sessions/{}/events | ['crates/mistral-agents/src/sessions/mod.rs:346'] |
| POST | /v2/agents/uploads | ['crates/mistral-agents/src/uploads/mod.rs:78'] |
| GET | /v2/agents/uploads/{} | ['crates/mistral-agents/src/uploads/mod.rs:100'] |
| GET | /v2/agents/sessions/{}/uploads/{} | ['crates/mistral-agents/src/uploads/mod.rs:164'] |
| GET | /v2/agents/sessions/{}/uploads/{}/content | ['crates/mistral-agents/src/uploads/mod.rs:198'] |
| GET | /v1/connectors-gateway/{}/{} | ['crates/mistral-api/src/connectors_gateway/mod.rs:293'] |
| POST | /v1/connectors-gateway/{}/{} | ['crates/mistral-api/src/connectors_gateway/mod.rs:308'] |
| PUT | /v1/connectors-gateway/{}/{} | ['crates/mistral-api/src/connectors_gateway/mod.rs:323'] |
| PATCH | /v1/connectors-gateway/{}/{} | ['crates/mistral-api/src/connectors_gateway/mod.rs:338'] |
| DELETE | /v1/connectors-gateway/{}/{} | ['crates/mistral-api/src/connectors_gateway/mod.rs:352'] |
| POST | /v1/observability/evaluations_v2/{}/runs/compare | ['crates/mistral-api/src/evaluations.rs:1059'] |
| POST | /v1/audio/workers/registration-token | ['crates/mistral-voice-agents/src/worker.rs:143'] |
| GET | /v1/workflows/workers/whoami | ['crates/mistral-workflows/src/whoami.rs:65'] |

## Query-param drift (same route, different query params) (23)

| method | path | scope | python_only | rust_only | files |
|---|---|---|---|---|---|
| GET | /v1/agents/{} | client | ['agent_version'] | [] | ['src/mistralai/client/beta_agents.py::get'] |
| GET | /v1/agents/{}/versions | client | ['page', 'page_size'] | [] | ['src/mistralai/client/beta_agents.py::list_versions'] |
| GET | /v1/observability/logs/fields/{}/options | client | ['from', 'to'] | [] | ['src/mistralai/client/logs.py::fetch_options'] |
| GET | /v1/observability/spans/evaluations/fields/{}/options | client | ['from', 'to'] | [] | ['src/mistralai/client/spans.py::fetch_span_eval_field_options'] |
| GET | /v1/observability/spans/fields/{}/options | client | ['from', 'to'] | [] | ['src/mistralai/client/spans.py::fetch_span_field_options'] |
| GET | /v1/observability/traces/fields/{}/options | client | ['from', 'to'] | [] | ['src/mistralai/client/traces.py::fetch_options'] |
| GET | /v1/observability/traces/{}/spans | client | ['cursor', 'from', 'page_size', 'to'] | [] | ['src/mistralai/client/traces.py::get_trace_spans'] |
| GET | /v1/observability/traces/{}/spans/{} | client | ['from', 'to'] | [] | ['src/mistralai/client/traces.py::get_span_by_id'] |
| GET | /v1/users/me/workspaces | client | ['organization_id'] | [] | ['src/mistralai/client/users.py::list_workspaces'] |
| GET | /v1/workflows | client | ['sort_by'] | [] | ['src/mistralai/client/workflows.py::get_workflows'] |
| GET | /v1/workflows/events/stream | client | [] | ['last_event_id'] | ['src/mistralai/client/events.py::get_stream_events', 'src/mistralai/client/workflows_events.py::get_stream_events'] |
| POST | /v1/observability/evaluation-runs_v2/search | client | ['page', 'page_size'] | [] | ['src/mistralai/client/evaluations_runs.py::search_all'] |
| POST | /v1/observability/evaluation-runs_v2/{}/records/search | client | ['page', 'page_size'] | [] | ['src/mistralai/client/evaluations_records.py::search'] |
| POST | /v1/observability/evaluations_v2/{}/runs/search | client | ['page', 'page_size'] | [] | ['src/mistralai/client/evaluations_runs.py::search'] |
| POST | /v1/observability/logs/search | client | ['cursor', 'from', 'page_size', 'to'] | [] | ['src/mistralai/client/logs.py::search'] |
| POST | /v1/observability/pipeline-results/search | client | ['cursor', 'from', 'page_size', 'to'] | [] | ['src/mistralai/client/spans.py::search_pipeline_results'] |
| POST | /v1/observability/spans/aggregate | client | ['from', 'to'] | [] | ['src/mistralai/client/spans.py::aggregate'] |
| POST | /v1/observability/spans/evaluations/aggregate | client | ['from', 'to'] | [] | ['src/mistralai/client/spans.py::aggregate_span_evaluations'] |
| POST | /v1/observability/spans/evaluations/search | client | ['cursor', 'from', 'page_size', 'to'] | [] | ['src/mistralai/client/spans.py::search_span_evaluations'] |
| POST | /v1/observability/spans/evaluations/search/latest | client | ['cursor', 'from', 'page_size', 'to'] | [] | ['src/mistralai/client/spans.py::search_latest_span_evaluations'] |
| POST | /v1/observability/spans/search | client | ['cursor', 'from', 'page_size', 'to'] | [] | ['src/mistralai/client/spans.py::search_spans'] |
| POST | /v1/observability/traces/aggregate | client | ['from', 'to'] | [] | ['src/mistralai/client/traces.py::aggregate'] |
| POST | /v1/observability/traces/search | client | ['cursor', 'from', 'page_size', 'to'] | [] | ['src/mistralai/client/traces.py::search'] |

