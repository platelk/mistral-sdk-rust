# Automated parity audit — client-python vs mistral-sdk-rust

- Python SDK: `mistralai/client-python` @ `b53a00c8` (`src/mistralai/client` + `src/mistralai/extra`)
- Rust SDK: `mistral-sdk-rust` @ `0c15c40` (`crates/*/src`)
- Python routes: **311** (client + extra), Rust routes: **351**
- Missing in Rust (`client/`): **0**, method mismatches: **1**, extra in Rust: 44, query-param drift: 173, unresolved Rust call sites: 0
- Held by owner ruling (recorded in `HELD_ROUTES`, reported below, not gated): **1**
- `extra/` backlog (W3-2..W3-5 scope, not gated): 0 routes

Generated deterministically by `scripts/parity_audit.py` (stdlib only, no network).

## Missing in Rust — client/ routes (gate: must be 0) (0)

None.

## Held — owner-ruling one-way doors (recorded in HELD_ROUTES, not gated) (1)

| method | path | status | ref | reason | files |
|---|---|---|---|---|---|
| POST | /v1/api-keys/self-revoke | held_owner_t2 | plan seq 90079 | Owner T2 one-way door: irreversible server-side caller API-key revocation with zero internal consumer demand; requires Kevin's explicit Owner sign-off. CoS hold: answer:w10-7-self-revoke-ruling (plan seq 94511); queued in Kevin's Owner T2 decision batch. Do not implement without that ruling. | ['src/mistralai/client/api_keys.py::self_revoke'] |

## Method mismatch (same path, different HTTP method) (1)

| path | python | rust | operations | files |
|---|---|---|---|---|
| /v1/observability/scorers/{} | DELETE | ['GET', 'PATCH'] | [] | ['src/mistralai/client/scorers.py::delete'] |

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

## Query-param drift (same route, different query params) (173)

| method | path | scope | python_only | rust_only | files |
|---|---|---|---|---|---|
| DELETE | /v1/context/search-indexes/{}/documents | client | ['document_ids'] | [] | ['src/mistralai/client/search_indexes.py::delete_documents'] |
| DELETE | /v1/libraries/{}/share | client | ['org_id', 'share_with_type', 'share_with_uuid'] | [] | ['src/mistralai/client/accesses.py::delete'] |
| GET | /v1/agents | client | ['deployment_chat', 'id', 'metadata', 'name', 'page_size', 'search', 'sources'] | [] | ['src/mistralai/client/beta_agents.py::list'] |
| GET | /v1/agents/pages | client | ['deployment_chat', 'id', 'metadata', 'name', 'page_size', 'search', 'sources'] | [] | ['src/mistralai/client/beta_agents.py::list_pages'] |
| GET | /v1/agents/{} | client | ['agent_version'] | [] | ['src/mistralai/client/beta_agents.py::get'] |
| GET | /v1/agents/{}/versions | client | ['page', 'page_size'] | [] | ['src/mistralai/client/beta_agents.py::list_versions'] |
| GET | /v1/audio/agents | client | ['page_token', 'search'] | [] | ['src/mistralai/client/audio_agents.py::list'] |
| GET | /v1/audio/agents/{} | client | ['version'] | [] | ['src/mistralai/client/audio_agents.py::get'] |
| GET | /v1/audio/agents/{}/sessions | client | ['page_token'] | [] | ['src/mistralai/client/audio_agents.py::list_sessions'] |
| GET | /v1/audio/agents/{}/versions | client | ['page_token'] | [] | ['src/mistralai/client/audio_agents.py::list_versions'] |
| GET | /v1/batch/jobs | client | ['metadata'] | [] | ['src/mistralai/client/jobs.py::list'] |
| GET | /v1/batch/jobs/{} | client | ['inline'] | [] | ['src/mistralai/client/jobs.py::get'] |
| GET | /v1/connectors | client | ['cursor', 'query_filters'] | [] | ['src/mistralai/client/connectors.py::list'] |
| GET | /v1/connectors/{}/auth_url | client | ['app_return_url', 'credentials_name', 'credentials_title'] | [] | ['src/mistralai/client/connectors.py::get_auth_url'] |
| GET | /v1/connectors/{}/tools | client | ['credentials_name'] | [] | ['src/mistralai/client/connectors.py::list_tools'] |
| GET | /v1/libraries | client | ['filter_owned_by_me', 'page_token', 'search'] | [] | ['src/mistralai/client/libraries.py::list'] |
| GET | /v1/libraries/{}/documents | client | ['filters_attributes', 'search'] | [] | ['src/mistralai/client/documents.py::list'] |
| GET | /v1/libraries/{}/documents/{}/text_content | client | ['page_end', 'page_start'] | [] | ['src/mistralai/client/documents.py::text_content'] |
| GET | /v1/models | client | ['model', 'provider'] | [] | ['src/mistralai/client/models_.py::list'] |
| GET | /v1/observability/datasets | client | ['page', 'page_size'] | [] | ['src/mistralai/client/datasets.py::list'] |
| GET | /v1/observability/datasets/{}/records | client | ['page', 'page_size'] | [] | ['src/mistralai/client/datasets.py::list_records'] |
| GET | /v1/observability/datasets/{}/tasks | client | ['page', 'page_size'] | [] | ['src/mistralai/client/datasets.py::list_tasks'] |
| GET | /v1/observability/logs/fields/{}/options | client | ['from', 'to'] | [] | ['src/mistralai/client/logs.py::fetch_options'] |
| GET | /v1/observability/optimizations | client | ['algorithm', 'evaluation', 'project', 'status'] | [] | ['src/mistralai/client/optimizations.py::list'] |
| GET | /v1/observability/pipelines | client | ['page', 'page_size'] | [] | ['src/mistralai/client/evaluations.py::list_pipelines'] |
| GET | /v1/observability/projects | client | ['page', 'page_size'] | [] | ['src/mistralai/client/evaluations_projects.py::list'] |
| GET | /v1/observability/projects/{}/evaluations_v2 | client | ['page', 'page_size'] | [] | ['src/mistralai/client/evaluations.py::list'] |
| GET | /v1/observability/spans/evaluations/fields/{}/options | client | ['from', 'to'] | [] | ['src/mistralai/client/spans.py::fetch_span_eval_field_options'] |
| GET | /v1/observability/spans/fields/{}/options | client | ['from', 'to'] | [] | ['src/mistralai/client/spans.py::fetch_span_field_options'] |
| GET | /v1/observability/traces/fields/{}/options | client | ['from', 'to'] | [] | ['src/mistralai/client/traces.py::fetch_options'] |
| GET | /v1/observability/traces/{}/spans | client | ['cursor', 'from', 'page_size', 'to'] | [] | ['src/mistralai/client/traces.py::get_trace_spans'] |
| GET | /v1/observability/traces/{}/spans/{} | client | ['from', 'to'] | [] | ['src/mistralai/client/traces.py::get_span_by_id'] |
| GET | /v1/service-accounts | client | ['kind', 'q', 'workspace_id'] | [] | ['src/mistralai/client/service_accounts.py::list'] |
| GET | /v1/triggers | client | ['event_source_id', 'handler', 'primitive_id'] | [] | ['src/mistralai/client/triggers.py::list'] |
| GET | /v1/users/me/workspaces | client | ['organization_id'] | [] | ['src/mistralai/client/users.py::list_workspaces'] |
| GET | /v1/workflows | client | ['active_only', 'archived', 'available_in_chat_assistant', 'cursor', 'deployment_name', 'deployment_status', 'exclude_tags', 'include_shared', 'limit', 'order', 'search', 'status', 'tags'] | [] | ['src/mistralai/client/workflows.py::get_workflows'] |
| GET | /v1/workflows/deployments | client | ['active_only', 'created_by', 'cursor', 'dockerfile_path', 'is_hardened', 'limit', 'location_types', 'order', 'order_by', 'owner', 'repository_url', 'search', 'workflow_name', 'workspace_id'] | [] | ['src/mistralai/client/deployments.py::list_deployments'] |
| GET | /v1/workflows/deployments/{} | client | ['workflow_name'] | [] | ['src/mistralai/client/deployments.py::get_deployment'] |
| GET | /v1/workflows/deployments/{}/logs | client | ['after', 'before', 'cursor', 'limit', 'log_type', 'order', 'worker_name', 'workflow_name'] | [] | ['src/mistralai/client/deployments.py::get_deployment_logs'] |
| GET | /v1/workflows/deployments/{}/logs/stream | client | ['after', 'last_event_id', 'worker_name', 'workflow_name'] | [] | ['src/mistralai/client/deployments.py::stream_deployment_logs'] |
| GET | /v1/workflows/deployments/{}/workers | client | ['cursor', 'worker_status'] | [] | ['src/mistralai/client/deployments.py::list_deployment_workers'] |
| GET | /v1/workflows/events/list | client | ['cursor', 'limit', 'root_workflow_exec_id', 'workflow_exec_id', 'workflow_run_id'] | [] | ['src/mistralai/client/events.py::get_workflow_events', 'src/mistralai/client/workflows_events.py::get_workflow_events'] |
| GET | /v1/workflows/events/stream | client | ['activity_id', 'activity_name', 'last_event_id', 'metadata_filters', 'parent_workflow_exec_id', 'root_workflow_exec_id', 'scope', 'start_seq', 'stream', 'workflow_event_types', 'workflow_exec_id', 'workflow_name'] | [] | ['src/mistralai/client/events.py::get_stream_events', 'src/mistralai/client/workflows_events.py::get_stream_events'] |
| GET | /v1/workflows/executions/{}/logs | client | ['activity_id', 'after', 'before', 'cursor', 'limit', 'order', 'run_id'] | [] | ['src/mistralai/client/executions.py::get_workflow_execution_logs'] |
| GET | /v1/workflows/executions/{}/logs/stream | client | ['activity_id', 'after', 'last_event_id', 'run_id'] | [] | ['src/mistralai/client/executions.py::stream_workflow_execution_logs'] |
| GET | /v1/workflows/executions/{}/stream | client | ['event_source', 'last_event_id'] | [] | ['src/mistralai/client/executions.py::stream'] |
| GET | /v1/workflows/registrations | client | ['active_only', 'archived', 'available_in_chat_assistant', 'cursor', 'exclude_tags', 'include_shared', 'limit', 'task_queue', 'with_workflow', 'workflow_id', 'workflow_name', 'workflow_search'] | [] | ['src/mistralai/client/workflows.py::get_workflow_registrations'] |
| GET | /v1/workflows/registrations/{} | client | ['include_shared', 'with_workflow'] | [] | ['src/mistralai/client/workflows.py::get_workflow_registration'] |
| GET | /v1/workflows/runs | client | ['deployment_name', 'end_time_after', 'end_time_before', 'exclude_workflow_tags', 'include_internal', 'next_page_token', 'order', 'page_size', 'root_execution_id', 'search', 'search_key', 'sort_by', 'start_time_after', 'start_time_before', 'status', 'user_id', 'workflow_identifier', 'workflow_tags'] | [] | ['src/mistralai/client/workflows_runs.py::list_runs'] |
| GET | /v1/workflows/runs/{}/history/stream | client | ['last_event_id_query_parameter'] | [] | ['src/mistralai/client/workflows_runs.py::stream_run_history'] |
| GET | /v1/workflows/schedules | client | ['next_page_token', 'page_size', 'search', 'status', 'user_id', 'workflow_name'] | [] | ['src/mistralai/client/schedules.py::get_schedules'] |
| GET | /v1/workflows/{}/metrics | client | ['end_time', 'start_time'] | [] | ['src/mistralai/client/metrics.py::get_workflow_metrics'] |
| GET | /v2/audio/voices | client | ['page_token', 'query'] | [] | ['src/mistralai/client/voices.py::search'] |
| GET | /v2/prompts | client | ['fields', 'page_size', 'page_token', 'sort_direction_query_parameter', 'sort_direction_query_parameter1', 'sort_field'] | ['pageSize', 'sort.direction', 'sort.field', 'sort_direction'] | ['src/mistralai/client/beta_prompts.py::list'] |
| GET | /v2/prompts/{} | client | ['fields'] | [] | ['src/mistralai/client/beta_prompts.py::get'] |
| GET | /v2/prompts/{}/versions/{} | client | ['fields'] | [] | ['src/mistralai/client/beta_prompts.py::get_version'] |
| GET | /v2/skills | client | ['fields', 'page_size', 'page_token', 'sort_direction_query_parameter', 'sort_direction_query_parameter1', 'sort_field'] | ['pageSize', 'sort.direction', 'sort.field', 'sort_direction'] | ['src/mistralai/client/skills.py::list'] |
| GET | /v2/skills/{} | client | ['fields'] | [] | ['src/mistralai/client/skills.py::get'] |
| GET | /v2/skills/{}/versions/{} | client | ['fields'] | [] | ['src/mistralai/client/skills.py::get_version'] |
| PATCH | /v1/agents/{} | client | ['completion_args', 'deployment_chat', 'description', 'guardrails', 'handoffs', 'instructions', 'metadata', 'model', 'name', 'tools', 'version_message'] | [] | ['src/mistralai/client/beta_agents.py::update'] |
| PATCH | /v1/audio/sessions/{} | client | ['instructions', 'stt', 'tools', 'turn'] | [] | ['src/mistralai/client/audio_sessions.py::update'] |
| PATCH | /v1/audio/voices/{} | client | ['age', 'description', 'gender', 'languages', 'name', 'retention_notice', 'tags'] | [] | ['src/mistralai/client/voices.py::update'] |
| PATCH | /v1/connectors/{} | client | ['request_body'] | [] | ['src/mistralai/client/connectors.py::update'] |
| PATCH | /v1/connectors/{}/{}/credentials | client | ['credentials', 'is_default', 'name', 'title'] | [] | ['src/mistralai/client/connectors.py::update_credentials'] |
| PATCH | /v1/context/search-indexes/{}/documents/{} | client | ['request_body'] | [] | ['src/mistralai/client/search_indexes.py::update_document'] |
| PATCH | /v1/fine_tuning/models/{} | client | ['description', 'name'] | [] | ['src/mistralai/client/models_.py::update'] |
| PATCH | /v1/libraries/{} | client | ['description', 'name'] | [] | ['src/mistralai/client/libraries.py::update'] |
| PATCH | /v1/libraries/{}/documents/{} | client | ['attributes', 'expires_at', 'name'] | [] | ['src/mistralai/client/documents.py::update'] |
| PATCH | /v1/observability/datasets/{} | client | ['description', 'metadata', 'name'] | [] | ['src/mistralai/client/datasets.py::update'] |
| PATCH | /v1/observability/scorers/{} | client | ['config', 'description', 'name'] | [] | ['src/mistralai/client/scorers.py::update'] |
| PATCH | /v1/service-accounts/{} | client | ['description', 'role_ids'] | [] | ['src/mistralai/client/service_accounts.py::update'] |
| PATCH | /v1/workflows/deployments/{} | client | ['resources', 'spec'] | [] | ['src/mistralai/client/deployments.py::update_deployment'] |
| PATCH | /v1/workflows/schedules/{} | client | ['schedule'] | [] | ['src/mistralai/client/schedules.py::update_schedule'] |
| PATCH | /v2/prompts/{} | client | ['description', 'sharing_scope', 'title', 'workspace_relation'] | [] | ['src/mistralai/client/beta_prompts.py::update_metadata'] |
| PATCH | /v2/prompts/{}/versions/{} | client | ['aliases', 'notes'] | [] | ['src/mistralai/client/beta_prompts.py::update_version_metadata'] |
| PATCH | /v2/skills/{} | client | ['sharing_scope', 'workspace_relation'] | [] | ['src/mistralai/client/skills.py::update_metadata'] |
| PATCH | /v2/skills/{}/versions/{} | client | ['aliases', 'notes'] | [] | ['src/mistralai/client/skills.py::update_version_metadata'] |
| POST | /v1/agents | client | ['completion_args', 'description', 'guardrails', 'handoffs', 'instructions', 'metadata', 'model', 'name', 'tools', 'version_message'] | [] | ['src/mistralai/client/beta_agents.py::create'] |
| POST | /v1/agents/completions | client | ['agent_id', 'frequency_penalty', 'guardrails', 'logprobs', 'max_tokens', 'messages', 'metadata', 'min_tokens', 'n', 'parallel_tool_calls', 'prediction', 'presence_penalty', 'prompt_cache_key', 'prompt_logprobs', 'prompt_mode', 'random_seed', 'reasoning_effort', 'repetition_penalty', 'response_format', 'service_tier', 'stop', 'stream', 'tool_choice', 'tools', 'top_k', 'top_logprobs', 'top_prompt_logprobs'] | [] | ['src/mistralai/client/agents.py::complete', 'src/mistralai/client/agents.py::stream'] |
| POST | /v1/audio/agents | client | ['configuration', 'description', 'name'] | [] | ['src/mistralai/client/audio_agents.py::create'] |
| POST | /v1/audio/sessions | client | ['agent_id', 'agent_version', 'instructions', 'llm', 'stt', 'tools', 'tts', 'turn', 'welcome_message', 'worker_name'] | [] | ['src/mistralai/client/audio_sessions.py::create'] |
| POST | /v1/audio/speech | client | ['additional_properties', 'conversation_history', 'expressiveness', 'input', 'language', 'metadata', 'model', 'phoneme_hints', 'prompt_cache_key', 'ref_audio', 'response_format', 'stream', 'voice_id', 'voice_locale', 'watermarking'] | [] | ['src/mistralai/client/speech.py::complete'] |
| POST | /v1/audio/transcriptions | client | ['context_bias', 'diarize', 'file', 'file_id', 'file_url', 'language', 'languages', 'model', 'speaker_references', 'temperature', 'timestamp_granularities'] | [] | ['src/mistralai/client/transcriptions.py::complete', 'src/mistralai/client/transcriptions.py::stream'] |
| POST | /v1/audio/voices | client | ['age', 'color', 'description', 'gender', 'languages', 'name', 'retention_notice', 'sample_audio', 'sample_filename', 'tags'] | [] | ['src/mistralai/client/voices.py::create'] |
| POST | /v1/batch/jobs | client | ['agent_id', 'endpoint', 'input_files', 'metadata', 'model', 'requests', 'timeout_hours'] | [] | ['src/mistralai/client/jobs.py::create'] |
| POST | /v1/chat/classifications | client | ['input', 'model'] | [] | ['src/mistralai/client/classifiers.py::classify_chat'] |
| POST | /v1/chat/completions | client | ['frequency_penalty', 'guardrails', 'logprobs', 'max_tokens', 'messages', 'metadata', 'min_tokens', 'model', 'n', 'parallel_tool_calls', 'prediction', 'presence_penalty', 'prompt_cache_key', 'prompt_logprobs', 'prompt_mode', 'random_seed', 'reasoning_effort', 'repetition_penalty', 'response_format', 'safe_prompt', 'service_tier', 'stop', 'stream', 'temperature', 'tool_choice', 'tools', 'top_k', 'top_logprobs', 'top_p', 'top_prompt_logprobs', 'watermarking'] | [] | ['src/mistralai/client/chat.py::complete', 'src/mistralai/client/chat.py::stream'] |
| POST | /v1/chat/moderations | client | ['inputs', 'model'] | [] | ['src/mistralai/client/classifiers.py::moderate_chat'] |
| POST | /v1/classifications | client | ['inputs', 'metadata', 'model'] | [] | ['src/mistralai/client/classifiers.py::classify'] |
| POST | /v1/connectors/{}/tools/{}/call | client | ['arguments', 'credentials_name'] | [] | ['src/mistralai/client/connectors.py::call_tool'] |
| POST | /v1/connectors/{}/{}/credentials | client | ['credentials', 'is_default', 'name', 'title'] | [] | ['src/mistralai/client/connectors.py::create_credentials'] |
| POST | /v1/context/search-indexes | client | ['config', 'name', 'schema'] | [] | ['src/mistralai/client/search_indexes.py::create'] |
| POST | /v1/context/search-indexes/{}/documents | client | ['documents'] | [] | ['src/mistralai/client/search_indexes.py::ingest_documents'] |
| POST | /v1/context/search-indexes/{}/documents/delete | client | ['filter'] | [] | ['src/mistralai/client/search_indexes.py::delete_documents_by_filter'] |
| POST | /v1/context/search-indexes/{}/grep | client | ['content_type', 'mode', 'pattern', 'source_id', 'top_k'] | [] | ['src/mistralai/client/search_indexes.py::grep'] |
| POST | /v1/context/search-indexes/{}/navigate | client | ['content_type', 'direction', 'end_offset', 'source_id', 'start_offset', 'top_k'] | [] | ['src/mistralai/client/search_indexes.py::navigate'] |
| POST | /v1/context/search-indexes/{}/read | client | ['content_type', 'end_offset', 'source_id', 'start_offset', 'top_k'] | [] | ['src/mistralai/client/search_indexes.py::read'] |
| POST | /v1/context/search-indexes/{}/search | client | ['retriever'] | [] | ['src/mistralai/client/search_indexes.py::search'] |
| POST | /v1/conversations | client | ['agent_id', 'agent_version', 'completion_args', 'description', 'guardrails', 'handoff_execution', 'inputs', 'instructions', 'metadata', 'model', 'name', 'store', 'tools'] | [] | ['src/mistralai/client/conversations.py::start', 'src/mistralai/client/conversations.py::start_stream'] |
| POST | /v1/conversations/{} | client | ['completion_args', 'handoff_execution', 'inputs', 'store', 'tool_confirmations'] | [] | ['src/mistralai/client/conversations.py::append', 'src/mistralai/client/conversations.py::append_stream'] |
| POST | /v1/conversations/{}/restart | client | ['agent_version', 'completion_args', 'from_entry_id', 'guardrails', 'handoff_execution', 'inputs', 'metadata', 'store'] | [] | ['src/mistralai/client/conversations.py::restart', 'src/mistralai/client/conversations.py::restart_stream'] |
| POST | /v1/embeddings | client | ['encoding_format', 'inputs', 'metadata', 'model', 'output_dimension', 'output_dtype'] | [] | ['src/mistralai/client/embeddings.py::create'] |
| POST | /v1/files | client | ['expiry', 'file', 'purpose', 'visibility'] | [] | ['src/mistralai/client/files.py::upload'] |
| POST | /v1/fim/completions | client | ['max_tokens', 'metadata', 'min_tokens', 'model', 'prompt', 'prompt_cache_key', 'random_seed', 'stop', 'stream', 'suffix', 'temperature', 'top_p'] | [] | ['src/mistralai/client/fim.py::complete', 'src/mistralai/client/fim.py::stream'] |
| POST | /v1/libraries | client | ['chunk_size', 'description', 'name', 'owner_type'] | [] | ['src/mistralai/client/libraries.py::create'] |
| POST | /v1/libraries/{}/documents | client | ['file'] | [] | ['src/mistralai/client/documents.py::upload'] |
| POST | /v1/moderations | client | ['inputs', 'metadata', 'model', 'queries'] | [] | ['src/mistralai/client/classifiers.py::moderate'] |
| POST | /v1/observability/dataset-records/bulk-delete | client | ['dataset_record_ids'] | [] | ['src/mistralai/client/datasets_records.py::bulk_delete'] |
| POST | /v1/observability/datasets | client | ['description', 'metadata', 'name'] | [] | ['src/mistralai/client/datasets.py::create'] |
| POST | /v1/observability/datasets/{}/imports/from-dataset | client | ['dataset_record_ids'] | [] | ['src/mistralai/client/datasets.py::import_from_dataset_records'] |
| POST | /v1/observability/datasets/{}/imports/from-file | client | ['file_id'] | [] | ['src/mistralai/client/datasets.py::import_from_file'] |
| POST | /v1/observability/datasets/{}/imports/from-spans | client | ['mapping_contract', 'span_references'] | [] | ['src/mistralai/client/datasets.py::import_from_spans'] |
| POST | /v1/observability/datasets/{}/records | client | ['payload', 'properties', 'source'] | [] | ['src/mistralai/client/datasets.py::create_record'] |
| POST | /v1/observability/datasets/{}/records/bulk | client | ['records'] | [] | ['src/mistralai/client/datasets.py::create_records'] |
| POST | /v1/observability/destinations | client | ['enabled', 'endpoint', 'headers', 'insecure', 'name', 'protocol', 'sampling', 'selectors', 'slug', 'workspace_id'] | [] | ['src/mistralai/client/destinations.py::create'] |
| POST | /v1/observability/evaluation-runs_v2/search | client | ['evaluation_run_filter_input', 'page', 'page_size'] | [] | ['src/mistralai/client/evaluations_runs.py::search_all'] |
| POST | /v1/observability/evaluation-runs_v2/{}/records/search | client | ['goal_filters', 'input_filters', 'output_filters', 'page', 'page_size', 'score_filters', 'sort', 'statuses'] | [] | ['src/mistralai/client/evaluations_records.py::search'] |
| POST | /v1/observability/evaluation-runs_v2/{}/statistics/compute | client | ['goal_filters', 'input_filters', 'output_filters', 'score_filters', 'sort', 'statuses'] | [] | ['src/mistralai/client/evaluations_runs.py::compute_statistics'] |
| POST | /v1/observability/evaluations_v2/{}/runs/search | client | ['creator_ids', 'evaluation_ids', 'goal_filters', 'metadata', 'ownership', 'page', 'page_size', 'project_ids', 'run_ids', 'score_filters', 'statuses', 'system', 'tags', 'updated_since'] | [] | ['src/mistralai/client/evaluations_runs.py::search'] |
| POST | /v1/observability/logs/search | client | ['cursor', 'from', 'order', 'page_size', 'search_expression', 'to'] | [] | ['src/mistralai/client/logs.py::search'] |
| POST | /v1/observability/pipeline-results/search | client | ['cursor', 'from', 'page_size', 'pipeline_config_slugs', 'search_expression', 'to'] | [] | ['src/mistralai/client/spans.py::search_pipeline_results'] |
| POST | /v1/observability/pipelines | client | ['definitions', 'description', 'enabled', 'name', 'selectors'] | [] | ['src/mistralai/client/evaluations.py::create_pipeline'] |
| POST | /v1/observability/scorers | client | ['config', 'description', 'kind', 'name'] | [] | ['src/mistralai/client/scorers.py::create'] |
| POST | /v1/observability/spans/aggregate | client | ['dimensions', 'from', 'limit', 'metric', 'order_by', 'search_expression', 'time_dimension', 'to'] | [] | ['src/mistralai/client/spans.py::aggregate'] |
| POST | /v1/observability/spans/evaluations/aggregate | client | ['dimensions', 'from', 'limit', 'metric', 'order_by', 'search_expression', 'time_dimension', 'to'] | [] | ['src/mistralai/client/spans.py::aggregate_span_evaluations'] |
| POST | /v1/observability/spans/evaluations/search | client | ['cursor', 'from', 'page_size', 'search_expression', 'to'] | [] | ['src/mistralai/client/spans.py::search_span_evaluations'] |
| POST | /v1/observability/spans/evaluations/search/latest | client | ['cursor', 'from', 'page_size', 'search_expression', 'to'] | [] | ['src/mistralai/client/spans.py::search_latest_span_evaluations'] |
| POST | /v1/observability/spans/search | client | ['cursor', 'from', 'page_size', 'search_expression', 'to'] | [] | ['src/mistralai/client/spans.py::search_spans'] |
| POST | /v1/observability/traces/aggregate | client | ['dimensions', 'from', 'limit', 'metric', 'order_by', 'search_expression', 'time_dimension', 'to'] | [] | ['src/mistralai/client/traces.py::aggregate'] |
| POST | /v1/observability/traces/search | client | ['cursor', 'from', 'page_size', 'search_expression', 'to'] | [] | ['src/mistralai/client/traces.py::search'] |
| POST | /v1/ocr | client | ['bbox_annotation_format', 'confidence_scores_granularity', 'document', 'document_annotation_format', 'document_annotation_prompt', 'extract_footer', 'extract_header', 'image_limit', 'image_min_size', 'include_blocks', 'include_image_base64', 'model', 'pages', 'table_format'] | [] | ['src/mistralai/client/ocr.py::process'] |
| POST | /v1/responses | client | ['additional_properties', 'conversation', 'input', 'instructions', 'max_output_tokens', 'max_tool_calls', 'metadata', 'model', 'moderation', 'parallel_tool_calls', 'previous_response_id', 'prompt', 'prompt_cache_key', 'reasoning', 'stream', 'temperature', 'text', 'tool_choice', 'tools', 'top_p'] | [] | ['src/mistralai/client/responses.py::create'] |
| POST | /v1/responses/input_tokens | client | ['additional_properties', 'conversation', 'input', 'instructions', 'model', 'parallel_tool_calls', 'previous_response_id', 'prompt', 'reasoning', 'text', 'tool_choice', 'tools'] | [] | ['src/mistralai/client/responses.py::count_input_tokens'] |
| POST | /v1/service-accounts | client | ['description', 'name', 'role_ids', 'workspace_id'] | [] | ['src/mistralai/client/service_accounts.py::create'] |
| POST | /v1/triggers | client | ['action', 'description', 'event_source_id', 'filters', 'handler', 'metadata', 'owner_type', 'title'] | [] | ['src/mistralai/client/triggers.py::create'] |
| POST | /v1/watermarking/detect | client | ['text'] | [] | ['src/mistralai/client/watermarking.py::detect', 'src/mistralai/client/watermarking.py::detect_multipart'] |
| POST | /v1/webhooks | client | ['description', 'encryption_key', 'event_id_pattern', 'event_type_pattern', 'expires_at', 'name', 'owner_type', 'provider', 'secret', 'signature_encoding', 'signature_extractor_regex', 'signature_hash_algorithm', 'signature_header_name', 'signature_payload_pattern', 'success_status_code', 'timestamp_extractor_regex', 'timestamp_pattern', 'url_verification_token', 'validity_period_second'] | [] | ['src/mistralai/client/webhooks.py::create'] |
| POST | /v1/workflows/deployments | client | ['hardened', 'name', 'resources', 'spec'] | [] | ['src/mistralai/client/deployments.py::create_deployment'] |
| POST | /v1/workflows/deployments/archives | client | ['size'] | [] | ['src/mistralai/client/deployments.py::create_deployment_archive'] |
| POST | /v1/workflows/deployments/{}/unharden | client | ['workspace_id'] | [] | ['src/mistralai/client/deployments.py::unharden_deployment'] |
| POST | /v1/workflows/executions/cancel | client | ['execution_ids'] | [] | ['src/mistralai/client/executions.py::batch_cancel_workflow_executions'] |
| POST | /v1/workflows/executions/terminate | client | ['execution_ids'] | [] | ['src/mistralai/client/executions.py::batch_terminate_workflow_executions'] |
| POST | /v1/workflows/executions/{}/queries | client | ['input', 'name'] | [] | ['src/mistralai/client/executions.py::query_workflow_execution'] |
| POST | /v1/workflows/executions/{}/reset | client | ['event_id', 'exclude_signals', 'exclude_updates', 'reason'] | [] | ['src/mistralai/client/executions.py::reset_workflow'] |
| POST | /v1/workflows/executions/{}/signals | client | ['call_context', 'input', 'name'] | [] | ['src/mistralai/client/executions.py::signal_workflow_execution'] |
| POST | /v1/workflows/executions/{}/updates | client | ['call_context', 'input', 'name'] | [] | ['src/mistralai/client/executions.py::update_workflow_execution'] |
| POST | /v1/workflows/registrations/{}/execute | client | ['call_context', 'custom_tracing_attributes', 'deployment_name', 'execution_id', 'extensions', 'force_new_trace', 'input', 'task_queue', 'timeout_seconds', 'traceparent', 'wait_for_result'] | [] | ['src/mistralai/client/workflows.py::execute_workflow_registration'] |
| POST | /v1/workflows/schedules | client | ['deployment_name', 'schedule', 'schedule_id', 'workflow_identifier', 'workflow_registration_id', 'workflow_task_queue', 'workflow_version_id'] | [] | ['src/mistralai/client/schedules.py::schedule_workflow'] |
| POST | /v1/workflows/schedules/{}/pause | client | ['note'] | [] | ['src/mistralai/client/schedules.py::pause_schedule'] |
| POST | /v1/workflows/schedules/{}/resume | client | ['note'] | [] | ['src/mistralai/client/schedules.py::resume_schedule'] |
| POST | /v1/workflows/schedules/{}/trigger | client | ['overlap'] | [] | ['src/mistralai/client/schedules.py::trigger_schedule'] |
| POST | /v1/workflows/{}/execute | client | ['call_context', 'custom_tracing_attributes', 'deployment_name', 'execution_id', 'extensions', 'force_new_trace', 'input', 'task_queue', 'timeout_seconds', 'traceparent', 'wait_for_result'] | [] | ['src/mistralai/client/workflows.py::execute_workflow'] |
| POST | /v1/workflows/{}/tags | client | ['tags'] | [] | ['src/mistralai/client/workflows.py::add_workflow_tags'] |
| POST | /v2/prompts | client | ['aliases', 'definition', 'description', 'name', 'notes', 'sharing_scope', 'title', 'workspace_relation'] | [] | ['src/mistralai/client/beta_prompts.py::create'] |
| POST | /v2/prompts/{}/versions | client | ['aliases', 'definition', 'notes'] | [] | ['src/mistralai/client/beta_prompts.py::create_version'] |
| POST | /v2/skills | client | ['aliases', 'definition', 'name', 'notes', 'sharing_scope', 'workspace_relation'] | [] | ['src/mistralai/client/skills.py::create'] |
| POST | /v2/skills/{}/versions | client | ['aliases', 'definition', 'notes'] | [] | ['src/mistralai/client/skills.py::create_version'] |
| PUT | /v1/audio/agents/{} | client | ['configuration', 'description', 'name'] | [] | ['src/mistralai/client/audio_agents.py::update'] |
| PUT | /v1/context/search-indexes/{} | client | ['schema'] | [] | ['src/mistralai/client/search_indexes.py::update'] |
| PUT | /v1/context/search-indexes/{}/summary_field/{} | client | ['content', 'status', 'translated'] | [] | ['src/mistralai/client/search_indexes.py::set_index_summary'] |
| PUT | /v1/libraries/{} | client | ['description', 'name'] | [] | ['src/mistralai/client/libraries.py::libraries_update_v1'] |
| PUT | /v1/libraries/{}/documents/{} | client | ['attributes', 'expires_at', 'name'] | [] | ['src/mistralai/client/documents.py::libraries_documents_update_v1'] |
| PUT | /v1/libraries/{}/share | client | ['level', 'org_id', 'share_with_type', 'share_with_uuid'] | [] | ['src/mistralai/client/accesses.py::update_or_create'] |
| PUT | /v1/observability/dataset-records/{}/payload | client | ['payload'] | [] | ['src/mistralai/client/datasets_records.py::update_payload'] |
| PUT | /v1/observability/dataset-records/{}/properties | client | ['properties'] | [] | ['src/mistralai/client/datasets_records.py::update_properties'] |
| PUT | /v1/observability/destinations/{} | client | ['enabled', 'endpoint', 'headers', 'insecure', 'name', 'protocol', 'sampling', 'selectors', 'slug'] | [] | ['src/mistralai/client/destinations.py::update'] |
| PUT | /v1/observability/pipelines/{} | client | ['definitions', 'description', 'enabled', 'name', 'selectors'] | [] | ['src/mistralai/client/evaluations.py::update_pipeline'] |
| PUT | /v1/rag/ingestion_pipeline_configurations | client | ['name', 'pipeline_composition'] | [] | ['src/mistralai/client/ingestion_pipeline_configurations.py::register'] |
| PUT | /v1/rag/ingestion_pipeline_configurations/{}/run_info | client | ['chunks_count', 'execution_time'] | [] | ['src/mistralai/client/ingestion_pipeline_configurations.py::update_run_info'] |
| PUT | /v1/service-accounts/{}/roles | client | ['role_ids'] | [] | ['src/mistralai/client/service_accounts.py::set_roles'] |
| PUT | /v1/workflows/archive | client | ['workflow_ids'] | [] | ['src/mistralai/client/workflows.py::bulk_archive_workflows'] |
| PUT | /v1/workflows/unarchive | client | ['workflow_ids'] | [] | ['src/mistralai/client/workflows.py::bulk_unarchive_workflows'] |
| PUT | /v1/workflows/{} | client | ['available_in_chat_assistant', 'description', 'display_name', 'tags'] | [] | ['src/mistralai/client/workflows.py::update_workflow'] |

