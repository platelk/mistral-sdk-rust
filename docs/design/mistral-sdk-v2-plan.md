# mistral-sdk-v2 plan

Plan `mistral-sdk-v2` (Hivemind V2, id 28301f48-542f-5a23-813b-4fe8a5b6980c)
finishes the work of the V1 plan `mistral-sdk` (b18e716e). The V1 plan stays
on V1 as history and is not written to.

## Where V1 left off (measured 2026-11-20)

- `agents-crud-callbacks` landed: commit 5084baf is an ancestor of
  `origin/main` (`git merge-base --is-ancestor`).
- SDK PR #3 is merged. Tags `mistral-{api,agents,workflows}-v0.2.0` all point
  at 5e1c3cd, and commit status `mistral-sdk-rust/gates` reports `success` on
  that commit. Both the CRUD commit and the transport clock fix (155656d) are
  ancestors of the tag.
- The bar: `cargo clippy -p <crate> --all-targets -- -D warnings` passes for
  mistral-workflows and mistral-agents (workspace lints include
  `missing_docs`), and so does `RUSTDOCFLAGS=-D warnings cargo doc -p <crate>
  --no-deps`. One gap is left. mistral-workflows' `src/lib.rs` has no
  crate-level example, while mistral-api and mistral-agents each have one, so
  `cargo test -p mistral-workflows --doc` runs 0 tests.
- hivemind-v2 branches `mistral-sdk/hm-llm-swap` (3a23008d) and
  `mistral-sdk/hm-workflows-swap` (stacked on it) exist on origin with no PR
  yet. hm-llm-swap is based on the current `origin/main` (19c2a5f9, 0 commits
  behind). It pins `mistral-api` at rev 5e1c3cd (= v0.2.0).

## Decisions

- **No new tag.** The only SDK change left is documentation. hm-llm pins
  `mistral-api-v0.2.0` (rev 5e1c3cd), which already exists and is green on
  CI. Acceptance item 2 ("a git tag that hm-llm pins") is met by v0.2.0. A
  new tag would only move the hivemind-v2 pin for no change in behaviour.
- **Opening the hivemind-v2 PRs is lead work, not a unit.** The code is
  already on the branches. The work left is `gh pr create` and `gh pr merge
  --merge --auto`, plus watching CI. A CI failure becomes a worker unit.
- **Rule 207** (LLM provider SDKs only in hm-llm): the manager answered A
  with conditions. hm-workflows makes no model calls. A `check-layers` rule
  limits direct deps (present on hm-workflows-swap). Each PR body quotes Rule
  207 and the answer. The hm-llm PR goes first.

## Units

| unit | size | depends_on | wave | repo |
|---|---|---|---|---|
| workflows-doc-example | S (budget_tokens <= 300,000) | none | 1 | mistral-sdk-rust |

`workflows-doc-example` adds a crate-level `no_run` example to
`crates/mistral-workflows/src/lib.rs`: the whoami handshake and a
`BootConfig` built with the builder. Its check is
`checks/mistral-sdk/workflows-doc-example.sh`.

Lead steps after the land, in order:

1. SDK PR from `team/mistral-sdk` to `main` (auto-merge, green
   `mistral-sdk-rust/gates`). `checks/` stays off main, as in PR #3.
2. hivemind-v2 PR from `mistral-sdk/hm-llm-swap`, auto-merge, green
   `hivemind-v2/gates`. This starts only after need-hm-llm-swap-v2 has been
   posted, and it has been.
3. hivemind-v2 PR from `mistral-sdk/hm-workflows-swap`, after step 2 merges
   (rebase onto main first).

## Risks

- hivemind-v2 CI must fetch the private SDK repo. The branch sets
  `CARGO_NET_GIT_FETCH_WITH_CLI` and expects the secret `sdk_read_key`. If
  that fetch fails, CI goes red, and the fix is a credential: a question to
  Kevin.
- v2-api or v2-memory-core may hold conflicting hm-llm changes. The
  need-hm-llm-swap-v2 note asks them, and auto-merge waits for a green, clean
  merge.
