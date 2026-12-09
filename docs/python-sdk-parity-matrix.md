# Python SDK parity matrix — `mistralai/client-python` v3.11.0 vs `mistral-sdk-rust`

Status: Unit 1 deliverable of plan `1bcf1918-0490-5c6d-9ea6-55bb2ca023ba` (team `v2-mistral-sdk`), run 1, 2026-12-09.

Sources:

- Reference (read-only): `/opt/team/work/client-python` = `mistralai/client-python` @ `5af31d9b`, `src/mistralai/_version.py` = **3.11.0**. 70 files in `src/mistralai/client/` (51 with endpoints, ~586 `path=` call sites incl. async + `#stream` variants), 1259 generated models in `client/models/`.
- Target: `/opt/team/work/mistral-sdk-rust` = `platelk/mistral-sdk-rust` @ `b24bdf1`, workspace version **0.2.1**, crates `mistral-api`, `mistral-agents`, `mistral-workflows`, `mistral-test-support`.

Method: every client module's endpoints extracted (`def <name>` + `method=`/`path=`/`operation_id=` in `_build_request`), cross-checked against the Rust crates' typed surface (grep of `PATH` consts, `RawRequest::*`, `pub async fn`, request/response struct fields). Each module classified and prioritized. Async (`*_async`) variants mirror the sync method and are not listed separately.

## How to read

- **Status** — `Complete`: every endpoint + request/response fields typed in Rust. `Partial`: endpoint(s) exist but fields/endpoints are missing (gaps listed). `Missing`: no typed Rust surface; reachable only through the untyped `Client::send(RawRequest)` / `Client::stream(RawRequest)` escape hatch (WebSocket surfaces have no path at all).
- **Priority** — `P0`: AxiomRift / Hivemind-V2 consumer surfaces (chat, models, files, embeddings, ocr, agents, conversations, workflows incl. executions/runs/events/schedules/deployments, responses). `P1`: core platform APIs (batch, fim, classifiers/moderation, jobs, libraries/documents/rag/search-indexes, audio/speech/transcriptions, webhooks, connectors, observability logs/spans/traces, triggers, accesses). `P2`: specialized/admin (billing, users, service accounts, skills, prompts, voices, realtime, watermarking, evaluations, datasets, optimizations).

## Executive summary

| # | Python module | Class | Status | Priority | Endpoints | Rust coverage |
|---|---|---|---|---|---|---|
| 1 | chat.py | Chat | Partial | P0 | 2 (+parse helpers) | `mistral-api::chat` non-streaming; ~17 request fields + entire typed SSE chunk model missing |
| 2 | responses.py | Responses | Missing | P0 | 2 | none |
| 3 | fim.py | Fim | Missing | P1 | 2 | none |
| 4 | embeddings.py | Embeddings | Partial | P0 | 1 | `mistral-api::embeddings`; missing `metadata`, `encoding_format` |
| 5 | models_.py | Models | Partial | P0 | 6 | list/get typed; delete, update, archive, unarchive + list filters missing |
| 6 | ocr.py | Ocr | Partial | P0 | 1 | `mistral-api::ocr`; 9 option fields missing |
| 7 | files.py | Files | Partial | P0 | 6 | 4/6 endpoints typed; signed-url missing; upload/list params missing |
| 8 | agents.py | Agents | Missing | P0 | 2 | none (`/v1/agents/completions` + stream) |
| 9 | beta_agents.py | BetaAgents | Missing | P0 | 13 | v1 agents CRUD absent (Rust has v2 `/v2/agents/agents` only) |
| 10 | conversations.py | Conversations | Missing | P0 | 11 | none (v2 sessions are a different API) |
| 11 | connectors.py | Connectors | Missing | P1 | 21 | none |
| 12 | skills.py | Skills | Missing | P2 | 9 | none (`/v2/skills`) |
| 13 | beta_prompts.py | BetaPrompts | Missing | P2 | 9 | none (`/v2/prompts`) |
| 14 | workflows.py | Workflows | Missing | P0 | 12 | none (crate covers worker boot only) |
| 15 | workflows_events.py | WorkflowsEvents | Missing | P0 | 2 | untyped SSE only |
| 16 | workflows_runs.py | WorkflowsRuns | Missing | P0 | 3 | none |
| 17 | executions.py | Executions | Missing | P0 | 17 | none |
| 18 | triggers.py | Triggers | Missing | P1 | 5 | none |
| 19 | batch.py + jobs.py | Batch/Jobs | Missing | P1 | 5 | none (`/v1/batch/jobs`) |
| 20 | schedules.py | Schedules | Missing | P0 | 8 | none (`/v1/workflows/schedules`) |
| 21 | optimizations.py | Optimizations | Missing | P1 | 3 | none |
| 22 | classifiers.py | Classifiers | Missing | P1 | 4 | none (moderations/classifications) |
| 23 | scorers.py | Scorers | Missing | P1 | 4 | none (`/v1/observability/scorers`) |
| 24 | audio.py | Audio | Missing | P1 | (aggregator) | none; WS realtime unreachable |
| 25 | audio_agents.py | AudioAgents | Missing | P1 | 7 | none |
| 26 | audio_sessions.py | AudioSessions | Missing | P1 | 4 | none |
| 27 | speech.py | Speech | Missing | P1 | 1 (+stream) | none (TTS) |
| 28 | transcriptions.py | Transcriptions | Missing | P1 | 2 | none (STT) |
| 29 | realtime.py + realtime_sessions.py | Realtime | Missing | P2 | 1 + WS | none; no WS transport in Rust SDK |
| 30 | voices.py | Voices | Missing | P2 | 7 | none |
| 31 | watermarking.py | Watermarking | Missing | P2 | 2 | none |
| 32 | libraries.py | Libraries | Missing | P1 | 6 + share 3 | none (`/v1/libraries`) |
| 33 | documents.py | Documents | Missing | P1 | 11 | none (library documents ≠ `/v1/files`) |
| 34 | rag.py | Rag | Missing | P1 | (aggregator) | none |
| 35 | search_indexes.py | SearchIndexes | Missing | P1 | 15 | none (`/v1/context/search-indexes`) |
| 36 | ingestion_pipeline_configurations.py | IngestionPipelineConfigurations | Missing | P1 | 3 | none (`/v1/rag/...`) |
| 37 | observability.py | Observability | Missing | P1 | (aggregator) | none |
| 38 | evaluations*.py (4) | Evaluations* | Missing | P2 | 17 | none |
| 39 | datasets.py + datasets_records.py | Datasets* | Missing | P2 | 19 | none |
| 40 | events.py | Events | Missing | P0 | 2 | none (`/v1/workflows/events/*`) |
| 41 | logs.py | Logs | Missing | P1 | 3 | none |
| 42 | metrics.py | Metrics | Missing | P0 | 1 | none (`/v1/workflows/{name}/metrics`) |
| 43 | spans.py | Spans | Missing | P1 | 11 | none |
| 44 | traces.py | Traces | Missing | P1 | 7 | none |
| 45 | accesses.py | Accesses | Missing | P1 | 3 | none (library share ACLs) |
| 46 | billing.py | Billing | Missing | P2 | 2 | none |
| 47 | deployments.py | Deployments | Missing | P0 | 14 | none (`/v1/workflows/deployments/*`) |
| 48 | service_accounts.py | ServiceAccounts | Missing | P2 | 8 | none |
| 49 | users.py | Users | Missing | P2 | 4 | none (`/v1/users/me`, `/v1/whoami`) |
| 50 | webhooks.py | Webhooks | Missing | P1 | 5 | none |

Excluded as SDK infrastructure (not API surface): `basesdk.py`, `httpclient.py`, `sdk.py`, `sdkconfiguration.py`, `_hooks/`, `_version.py`, `errors/`, `types/`, `utils/`, `models/` (generated types), `__init__.py`. `beta.py` / `beta_context.py` are namespace containers (agents/context/prompts).

**Totals:** 50 API module groups, ~230 distinct endpoints. **Complete: 0. Partial: 5 (chat, embeddings, models, ocr, files — all P0). Missing: 45.**

## Current Rust coverage (baseline)

- `mistral-api`: `POST /v1/chat/completions` (non-streaming typed; `create`/`create_json`/`create_value`), `POST /v1/embeddings`, `/v1/files` (upload/list/get/delete/download-content), `GET /v1/models` + `GET /v1/models/{id}` (`ModelCard` incl. `resolved_id`, `assistant_tool_calls`, `parallel_tool_calls`), `POST /v1/ocr`; generic `Client::send(RawRequest)` / `Client::stream(RawRequest)` escape hatch; `mistral-test-support::StubServer` for contract tests.
- `mistral-agents`: `/v2/agents/agents` (create/list/get/get_by_name/delete), `/v2/agents/sessions` (create/list/get/rename/archive/commands/message-send/events-history/events SSE), `/v2/agents/sessions/{id}/callbacks` (list/stream/submit/get), `sse::SseDecoder`.
- `mistral-workflows`: `GET /v1/workflows/workers/whoami`, `POST /v1/workflows/register` (worker boot), `wf_v1` codec.
- No WebSocket transport anywhere (realtime audio/speech unreachable even via escape hatch).

## P0 gap rollup (recommended order for Units 2..N)

1. **chat streaming + field parity** — typed `CompletionChunk`/`DeltaMessage` SSE (tool-call deltas, thinking/reasoning parts with signature, logprob deltas) + missing request fields (`n`, penalties, `prediction`, `safe_prompt`, `prompt_mode`, `guardrails`, `service_tier`, `watermarking`, `metadata`, logprobs family, `min_tokens`, `repetition_penalty`, `top_k`). Partial today.
2. **Conversations API** (`/v1/conversations*`, 11 endpoints incl. 3 SSE streams) + **v1 Agents** (`/v1/agents`, `/v1/agents/completions` + stream) — the Agents/Conversations surface with handoffs and built-in connectors.
3. **Responses API** (`/v1/responses`, `/v1/responses/input_tokens`, streaming frames).
4. **Workflows control plane** — `workflows.py` (12), `executions.py` (17), `workflows_runs.py` (3), `workflows_events.py` (2), `events.py` (2), `metrics.py` (1), `schedules.py` (8), `deployments.py` (14): ~59 endpoints, all in/around `mistral-workflows`.
5. **models/files/embeddings/ocr completion** — models delete + fine-tuned lifecycle (update/archive/unarchive) + list filters; files signed-url + upload/list params; embeddings `metadata`/`encoding_format`; ocr option fields.

P1 next: batch jobs, FIM, classifiers/moderation + scorers, libraries/documents/rag/search-indexes, audio (speech/transcriptions/audio agents+sessions), webhooks, connectors, triggers, observability (logs/spans/traces/optimizations), accesses. P2 last: billing, users, service accounts, skills, prompts, voices, realtime (needs WS transport), watermarking, evaluations, datasets.

## Detailed module tables

### Core inference

#### chat.py — `Chat` — Partial — P0
| method | HTTP | path | operation_id | Rust equivalent | status | notes |
|---|---|---|---|---|---|---|
| complete | POST | /v1/chat/completions | chat_completion_v1_chat_completions_post | `mistral-api::chat::Chat::create/create_json/create_value` | Partial | typed: model, messages, temperature, top_p, max_tokens, random_seed, stop, response_format, tools, tool_choice, parallel_tool_calls, reasoning_effort. Missing typed fields (extra map only): presence_penalty, frequency_penalty, min_tokens, repetition_penalty, top_k, logprobs, top_logprobs, prompt_logprobs, top_prompt_logprobs, n, prediction, prompt_mode, guardrails, prompt_cache_key, service_tier, watermarking, safe_prompt, metadata. Choice-level logprobs only via extra. |
| stream | POST | /v1/chat/completions#stream | stream_chat | none typed (`Client::stream(RawRequest)` raw bytes only) | Missing (typed) | no typed `CompletionChunk`/`DeltaMessage`: tool-call deltas, thinking/ThinkChunk parts (with signature), logprob deltas must be hand-decoded; `SseDecoder` exists only in `mistral-agents::sse`; `ChatRequest` rejects `stream` in extra |
| parse / parse_stream (+async) | — | local helpers over complete/stream | — | n/a | n/a | structured-outputs convenience wrappers, not endpoints |

#### responses.py — `Responses` — Missing — P0
| method | HTTP | path | operation_id | Rust equivalent | status | notes |
|---|---|---|---|---|---|---|
| create (stream=True → SSE on same path) | POST | /v1/responses | create_response_v1_responses_post | none | Missing | request: model, input, instructions, parallel_tool_calls, previous_response_id, truncation, tools, tool_choice, reasoning, conversation, prompt, text, background, stream, store, max_output_tokens, temperature, top_p, metadata, prompt_cache_key, max_tool_calls, moderation, top_logprobs; stream frames `ResponsesStreamFrame` union |
| count_input_tokens | POST | /v1/responses/input_tokens | count_input_tokens_v1_responses_input_tokens_post | none | Missing | `CountResponseInputTokensRequest/Response` |

#### fim.py — `Fim` — Missing — P1
| method | HTTP | path | operation_id | Rust equivalent | status | notes |
|---|---|---|---|---|---|---|
| complete | POST | /v1/fim/completions | fim_completion_v1_fim_completions_post | none | Missing | model, prompt, suffix, temperature, top_p, max/min_tokens, stop, random_seed, metadata, prompt_cache_key, stream |
| stream | POST | /v1/fim/completions#stream | stream_fim | none | Missing | SSE chunks, `data: [DONE]` terminator |

#### embeddings.py — `Embeddings` — Partial — P0
| method | HTTP | path | operation_id | Rust equivalent | status | notes |
|---|---|---|---|---|---|---|
| create | POST | /v1/embeddings | embeddings_v1_embeddings_post | `mistral-api::embeddings::Embeddings::create/embed_all` | Partial | typed: model, input (One/Many), output_dimension, output_dtype. Missing: metadata, encoding_format. Response matches |

#### models_.py — `Models` — Partial — P0
| method | HTTP | path | operation_id | Rust equivalent | status | notes |
|---|---|---|---|---|---|---|
| list | GET | /v1/models | list_models_v1_models_get | `models::Models::list` | Partial | query params provider, model not supported |
| retrieve | GET | /v1/models/{model_id} | retrieve_model_v1_models__model_id__get | `models::Models::get` → `ModelCard` | Partial | extra capability flags (embedding, audio_*, unified_resources) only via extra |
| delete | DELETE | /v1/models/{model_id} | delete_model_v1_models__model_id__delete | none | Missing | `DeleteModelResponse` |
| update | PATCH | /v1/fine_tuning/models/{model_id} | jobs_api_routes_fine_tuning_update_fine_tuned_model | none | Missing | body: name, description |
| archive | POST | /v1/fine_tuning/models/{model_id}/archive | jobs_api_routes_fine_tuning_archive_fine_tuned_model | none | Missing | `ArchiveModelResponse` |
| unarchive | DELETE | /v1/fine_tuning/models/{model_id}/archive | jobs_api_routes_fine_tuning_unarchive_fine_tuned_model | none | Missing | |

#### ocr.py — `Ocr` — Partial — P0
| method | HTTP | path | operation_id | Rust equivalent | status | notes |
|---|---|---|---|---|---|---|
| process | POST | /v1/ocr | ocr_v1_ocr_post | `mistral-api::ocr::Ocr::process` | Partial | typed: model, document (url/image/file/other), pages, include_image_base64, table_format. Missing: image_limit, image_min_size, bbox_annotation_format, document_annotation_format, document_annotation_prompt, extract_header, extract_footer, include_blocks, confidence_scores_granularity. Response (pages, blocks, dimensions, images, usage) covered |

#### files.py — `Files` — Partial — P0
| method | HTTP | path | operation_id | Rust equivalent | status | notes |
|---|---|---|---|---|---|---|
| upload | POST | /v1/files (multipart) | files_api_routes_upload_file | `files::Files::upload` | Partial | missing multipart fields expiry, visibility |
| list | GET | /v1/files | files_api_routes_list_files | `files::Files::list` | Partial | missing query params include_total, sample_type, source, search, mimetypes |
| retrieve | GET | /v1/files/{file_id} | files_api_routes_retrieve_file | `files::Files::get` | Complete | `FileObject` full |
| delete | DELETE | /v1/files/{file_id} | files_api_routes_delete_file | `files::Files::delete` | Complete | `DeletedFile` |
| download | GET | /v1/files/{file_id}/content | files_api_routes_download_file | `files::Files::download` → `RawStream` | Complete | |
| get_signed_url | GET | /v1/files/{file_id}/url | files_api_routes_get_signed_url | none | Missing | query expiry (hours, 1–168, default 24); `GetSignedURLResponse` |

### Agents & conversations

#### agents.py — `Agents` — Missing — P0
| method | HTTP | path | operation_id | Rust equivalent | status | notes |
|---|---|---|---|---|---|---|
| complete | POST | /v1/agents/completions | agents_completion_v1_agents_completions_post | none | Missing | `AgentsCompletionRequest`: agent_id, messages, max/min_tokens, stop, random_seed, metadata, response_format, tools, tool_choice, penalties, top_k, logprobs family, n, prediction, parallel_tool_calls, reasoning_effort, prompt_mode, guardrails, prompt_cache_key, service_tier |
| stream | POST | /v1/agents/completions#stream | stream_agents | none | Missing | SSE `CompletionEvent` chunks |

#### beta_agents.py — `BetaAgents` — Missing — P0 (v1 agents CRUD; Rust has only v2 `/v2/agents/agents` with a different shape)
| method | HTTP | path | operation_id |
|---|---|---|---|
| create | POST | /v1/agents | agents_api_v1_agents_create |
| list | GET | /v1/agents | agents_api_v1_agents_list |
| list_pages | GET | /v1/agents/pages | agents_api_v1_agents_list_pages |
| get | GET | /v1/agents/{agent_id} | agents_api_v1_agents_get |
| update | PATCH | /v1/agents/{agent_id} | agents_api_v1_agents_update |
| delete | DELETE | /v1/agents/{agent_id} | agents_api_v1_agents_delete |
| update_version | PATCH | /v1/agents/{agent_id}/version | agents_api_v1_agents_update_version |
| list_versions | GET | /v1/agents/{agent_id}/versions | agents_api_v1_agents_list_versions |
| get_version | GET | /v1/agents/{agent_id}/versions/{version} | agents_api_v1_agents_get_version |
| create_version_alias | PUT | /v1/agents/{agent_id}/aliases | agents_api_v1_agents_create_or_update_alias |
| list_version_aliases | GET | /v1/agents/{agent_id}/aliases | agents_api_v1_agents_list_version_aliases |
| delete_version_alias | DELETE | /v1/agents/{agent_id}/aliases | agents_api_v1_agents_delete_alias |

All Missing in Rust. v1 `CreateAgentRequest`: model, name, instructions, tools, completion_args, guardrails, description, handoffs, metadata, version_message.

#### conversations.py — `Conversations` — Missing — P0
| method | HTTP | path | operation_id | notes |
|---|---|---|---|---|
| start | POST | /v1/conversations | agents_api_v1_conversations_start | `ConversationRequest`: inputs, store, handoff_execution, instructions, tools, completion_args, guardrails, name, description, metadata, agent_id, agent_version, model |
| list | GET | /v1/conversations | agents_api_v1_conversations_list | |
| get | GET | /v1/conversations/{conversation_id} | agents_api_v1_conversations_get | |
| delete | DELETE | /v1/conversations/{conversation_id} | agents_api_v1_conversations_delete | |
| append | POST | /v1/conversations/{conversation_id} | agents_api_v1_conversations_append | inputs, store, handoff_execution, completion_args, tool_confirmations |
| get_history | GET | /v1/conversations/{conversation_id}/history | agents_api_v1_conversations_history | |
| get_messages | GET | /v1/conversations/{conversation_id}/messages | agents_api_v1_conversations_messages | |
| restart | POST | /v1/conversations/{conversation_id}/restart | agents_api_v1_conversations_restart | from_entry_id, inputs, store, … |
| start_stream | POST | /v1/conversations#stream | agents_api_v1_conversations_start_stream | SSE `ConversationEvents` |
| append_stream | POST | /v1/conversations/{conversation_id}#stream | agents_api_v1_conversations_append_stream | SSE |
| restart_stream | POST | /v1/conversations/{conversation_id}/restart#stream | agents_api_v1_conversations_restart_stream | SSE |

All Missing; nearest Rust analog is v2 `sessions` (`/v2/agents/sessions`) — different version, paths, fields (no delete/messages/restart).

#### connectors.py — `Connectors` — Missing — P1 (21 endpoints, all `/v1/connectors*`)
create/list/get/update/delete; get_auth_url; share/unshare (+organization variants); activate/deactivate_for_consumer; call_tool; list_tools; get_authentication_methods; list/delete/create/update credentials (organization/workspace/user); MCP/HTTP client factories are local helpers. Rust models connectors only as opaque `connectors: Vec<Value>` on v2 `CreateAgent`.

#### skills.py — `Skills` — Missing — P2 (9 endpoints on `/v2/skills` + versions)
#### beta_prompts.py — `BetaPrompts` — Missing — P2 (9 endpoints on `/v2/prompts` + versions)

### Workflows & executions

#### workflows.py — `Workflows` — Missing — P0 (12 endpoints)
| method | HTTP | path |
|---|---|---|
| get_workflows | GET | /v1/workflows |
| get_workflow_registrations | GET | /v1/workflows/registrations |
| execute_workflow | POST | /v1/workflows/{workflow_identifier}/execute |
| execute_workflow_registration | POST | /v1/workflows/registrations/{workflow_registration_id}/execute |
| get_workflow | GET | /v1/workflows/{workflow_identifier} |
| update_workflow | PUT | /v1/workflows/{workflow_identifier} |
| get_workflow_registration | GET | /v1/workflows/registrations/{workflow_registration_id} |
| bulk_archive_workflows | PUT | /v1/workflows/archive |
| bulk_unarchive_workflows | PUT | /v1/workflows/unarchive |
| add_workflow_tags | POST | /v1/workflows/{workflow_identifier}/tags |
| archive_workflow | PUT | /v1/workflows/{workflow_identifier}/archive |
| unarchive_workflow | PUT | /v1/workflows/{workflow_identifier}/unarchive |

`execute_workflow_and_wait` / `wait_for_workflow_completion` are client-side polling wrappers, not routes.

#### executions.py — `Executions` — Missing — P0 (17 endpoints, all `/v1/workflows/executions*`)
get/history; signal, query, terminate, cancel, reset, update (+ batch terminate/cancel); trace info/otel/summary/events; stream (SSE); logs + logs/stream (SSE). Bodies: `SignalInvocationBody`, `QueryInvocationBody`, `ResetInvocationBody`, `UpdateInvocationBody`, `BatchExecutionBody`.

#### workflows_runs.py — `WorkflowsRuns` — Missing — P0
list_runs `GET /v1/workflows/runs`; get_run `GET /v1/workflows/runs/{run_id}`; get_run_history `GET /v1/workflows/runs/{run_id}/history`.

#### workflows_events.py — `WorkflowsEvents` — Missing — P0
get_stream_events `GET /v1/workflows/events/stream` (SSE, Last-Event-ID resume); get_workflow_events `GET /v1/workflows/events/list`.

#### events.py — `Events` — Missing — P0
Same `/v1/workflows/events/stream` + `/v1/workflows/events/list` surface (duplicate mount of workflows_events).

#### metrics.py — `Metrics` — Missing — P0
get_workflow_metrics `GET /v1/workflows/{workflow_name}/metrics`.

#### schedules.py — `Schedules` — Missing — P0 (8 endpoints on `/v1/workflows/schedules`)
get_schedules, schedule_workflow, get_schedule, unschedule_workflow, update_schedule, pause_schedule, resume_schedule, trigger_schedule.

#### deployments.py — `Deployments` — Missing — P0 (14 endpoints on `/v1/workflows/deployments*`)
unharden, list, create, update, delete, get, stop, start, restart, list workers, get/create archive, get/stream logs (SSE).

#### triggers.py — `Triggers` — Missing — P1 (5 endpoints on `/v1/triggers` + `/{id}/events`)

### Batch, jobs, classifiers

#### batch.py + jobs.py — `Batch`/`Jobs` — Missing — P1 (5 endpoints on `/v1/batch/jobs`)
list, create (`CreateBatchJobRequest`: endpoint enum incl. /v1/chat/completions, /v1/embeddings, /v1/fim/completions, /v1/moderations, /v1/ocr, /v1/classifications, /v1/conversations, /v1/audio/transcriptions; input_files, requests, model, agent_id, metadata, timeout_hours), get, delete, cancel.

#### classifiers.py — `Classifiers` — Missing — P1 (4 endpoints)
moderate `POST /v1/moderations`; moderate_chat `POST /v1/chat/moderations`; classify `POST /v1/classifications`; classify_chat `POST /v1/chat/classifications`.

#### scorers.py — `Scorers` — Missing — P1 (4 endpoints on `/v1/observability/scorers`)
list, create (llm_judge config), get, update (PATCH).

#### optimizations.py — `Optimizations` — Missing — P1 (3 endpoints on `/v1/observability/optimizations` + trials)

### Audio / speech / realtime

All Missing; no WS transport in the Rust SDK, so `wss://…/v1/audio/transcriptions/realtime` and `wss://…/v1/audio/speech/realtime` are unreachable even via the escape hatch.

| module | priority | endpoints |
|---|---|---|
| audio.py (aggregator: speech/transcriptions/voices/sessions/agents + realtime WS) | P1 | — |
| audio_agents.py `/v1/audio/agents*` | P1 | 7 (list/create/get/update/delete/list_versions/list_sessions) |
| audio_sessions.py `/v1/audio/sessions*` | P1 | 4 (create/get/update/close) |
| speech.py `POST /v1/audio/speech` (+stream SSE) | P1 | 1 — TTS; input, model, voice_id, ref_audio, response_format, watermarking, expressiveness, phoneme_hints, conversation_history, stream |
| transcriptions.py `POST /v1/audio/transcriptions` (+#stream) | P1 | 2 — STT multipart; model, file/file_url/file_id, language, diarize, speaker_references, timestamp_granularities |
| realtime.py + realtime_sessions.py `POST /v1/client/sessions` + WS | P2 | 1 + WS |
| voices.py `/v1/audio/voices*` + `/v2/audio/voices` | P2 | 7 |
| watermarking.py `POST /v1/watermarking/detect` (json + multipart) | P2 | 2 |

### Libraries / documents / RAG

All Missing (P1); `/v1/libraries` is distinct from `/v1/files`.

| module | endpoints |
|---|---|
| libraries.py `/v1/libraries*` | 6 CRUD + deprecated PUT alias + share list/create/delete (via accesses.py) |
| documents.py `/v1/libraries/{library_id}/documents*` | 11 (list/upload/get/update/delete/text_content/status/signed-url/extracted-text-signed-url/reprocess + deprecated PUT) |
| rag.py | aggregator (ingestion_pipeline_configurations) |
| search_indexes.py `/v1/context/search-indexes*` | 15 (CRUD, ingest/delete documents, search, navigate, read, grep, get_chunk, summary get/generate/set) |
| ingestion_pipeline_configurations.py `/v1/rag/ingestion_pipeline_configurations*` | 3 (list, register PUT, update_run_info) |
| accesses.py `/v1/libraries/{library_id}/share` | 3 (list/update_or_create/delete) — P1 |

### Observability / evaluations / datasets

All Missing; everything under `/v1/observability/*` reachable only via `Client::send(RawRequest)`.

| module | priority | endpoints |
|---|---|---|
| observability.py | P1 | aggregator |
| logs.py `/v1/observability/logs*` | P1 | 3 (search POST, fields, field options) |
| spans.py `/v1/observability/spans*` | P1 | 11 (search/aggregate/evaluations search+aggregate/latest, pipeline-results, fields+options) |
| traces.py `/v1/observability/traces*` | P1 | 7 (search/aggregate/fields/get/spans/span/options) |
| evaluations.py + evaluations_projects/records/runs | P2 | 17 (pipelines CRUD, evaluations_v2, runs search/compare/statistics, records) |
| datasets.py + datasets_records.py | P2 | 19 (dataset CRUD, records CRUD/bulk, imports from file/spans/dataset, export jsonl, tasks) |

### Platform / admin

| module | priority | endpoints | notes |
|---|---|---|---|
| webhooks.py `/v1/webhooks*` | P1 | 5 | list/create/get/delete/get_signing_secret — signing secret is the blocker for verifying inbound webhooks |
| billing.py `/v1/billing/*` | P2 | 2 | get_budget, get_subscription |
| users.py | P2 | 4 | `/v1/users/me`, organizations, workspaces, `/v1/whoami` |
| service_accounts.py `/v1/service-accounts*` | P2 | 8 | CRUD + roles |

## Conventions for bridging (Units 2..N)

Follow the repo's existing conventions (see `docs/design/interfaces/*.md`): Rust 2024, `unsafe_code = "forbid"`, `unwrap_used`/`expect_used` denied, `clippy::all = "deny"`, lenient decoding + `extra: Map<String, Value>` round-trip, serialized key order `model` first on requests, `TYPED_FIELDS` collision checks, and `mistral-test-support::StubServer` contract tests per endpoint with fixtures copied from `client-python` models (record file + sha256 in `tests/fixtures/SOURCES.md`). New modules land as new files under `crates/mistral-api/src/<module>/` (or a new crate for large families like Conversations/Observability), keeping `sdk-v0.2.x`/`v0.3.x` backward-compatible for hivemind-v2 and axiomrift. One focused PR per unit, `gh pr create` + `gh pr merge <n> --merge --auto`.
