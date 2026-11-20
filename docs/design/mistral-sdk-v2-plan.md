# mistral-sdk-v2 plan

Plan `mistral-sdk-v2` (Hivemind V2, id 28301f48-542f-5a23-813b-4fe8a5b6980c)
finishes the V1 plan `mistral-sdk` (b18e716e). That plan stays on V1 as
history and is not written to. The base design is
`docs/design/mistral-sdk-plan.md`, and its §16 answers still bind.

## 1. Objective

hivemind-v2's `hm-llm` and `hm-workflows` each held a private copy of
generic Mistral client code. This repository extracts that code into
reusable crates with no Hivemind types (`mistral-api`, `mistral-agents`,
`mistral-workflows`). The run is done when four things hold:

1. Both SDK crates meet the mistral-api bar. Every public item is
   documented, tests are green against fakes and the stub server, and clippy
   passes with `-D warnings`.
2. A tag exists that contains (1).
3. hivemind-v2's hm-llm depends on mistral-api at that tag, with behaviour
   unchanged, through a PR merged by auto-merge on green `hivemind-v2/gates`.
4. Each repository's `main` moves only through PR + green CI + auto-merge.

The hm-workflows swap is the second consumer PR. It removes the second copy
(base design §2 item 5).

## 2. Where V1 left off (measured 2026-11-20)

- `agents-crud-callbacks` landed: commit 5084baf is an ancestor of
  `origin/main` (`git merge-base --is-ancestor`).
- PR #3 is merged. Tags `mistral-{api,agents,workflows}-v0.2.0` point at
  5e1c3cd, and `mistral-sdk-rust/gates` reports `success` on that commit.
  The CRUD commit and the transport clock fix (155656d) are both in the tag.
- Clippy (`-p <crate> --all-targets -D warnings`, with `missing_docs` among
  the workspace lints) and `RUSTDOCFLAGS=-D warnings cargo doc` are clean for
  mistral-workflows and mistral-agents. One gap remains: mistral-workflows'
  lib.rs has no crate-level example (mistral-api and mistral-agents each
  have one), and its doctest run counts 0.
- hivemind-v2 branches `mistral-sdk/hm-llm-swap` (3a23008d, 0 commits behind
  `origin/main` 19c2a5f9) and `mistral-sdk/hm-workflows-swap` (stacked on it)
  are on origin, with no PR yet. They pin **by rev** 5e1c3cd.

## 3. Decisions

- **Release v0.2.1.** The workflows example is the last documentation item
  for acceptance (1), and v0.2.0 cannot contain it. Once the SDK PR merges on
  main, cut v0.2.1 on that merge commit. The consumer PRs pin v0.2.1. The
  change is documentation only, so consumer behaviour is the same as at
  v0.2.0.
- **Pin form: open question `q-sdk-pin-form` to Kevin.** Base design §16
  "versioning A" says to pin by tag. Per-crate tag names are separate Cargo
  git sources, so pinning `mistral-api-vX` and `mistral-workflows-vX` would
  build mistral-api twice, and its types would not unify. That is why V1 used
  rev. My recommendation is option A: a repo-wide tag `sdk-v0.2.1` next to
  the per-crate tags, with both deps on `tag = "sdk-v0.2.1"`. Only the
  hivemind-v2 PRs wait on this answer.
- **Alternatives for the consumer migration** (weighed on V1, recorded here):
  (a) keep hm-llm's copy, which leaves two copies to maintain and rejects the
  objective; (b) vendor the SDK into hivemind-v2 as a path dependency, which
  creates a copy again; (c) publish to crates.io, ruled out by
  crate-names-publish A (private, `publish = false`); (d) a git dependency on
  the private repo pinned to a tag. Option (d) is the one taken.
- **Rule 207** ("LLM provider SDKs are imported only in hm-llm"). The
  manager answered A, recorded on V1 as decision `rule-207-hm-workflows`,
  17:00 UTC: a transitive dependency is not an import. The answer carries
  these conditions:
  1. hm-workflows makes no model calls.
  2. A `check-layers` rule allows only hm-llm to list mistral-api and only
     hm-workflows to list mistral-workflows, and bans `mistral_api` from
     `crates/hm-workflows/src`. This is present on hm-workflows-swap.
  3. Each PR body quotes Rule 207 and the answer exactly as written in this
     paragraph and in the hm-workflows-swap commit message.
  4. The hm-llm PR goes first.

## 4. Units

| unit | size | depends_on | wave | repo |
|---|---|---|---|---|
| workflows-doc-example | S (budget_tokens <= 300,000) | none | 1 | mistral-sdk-rust |

`workflows-doc-example` adds the crate-level `no_run` example to
`crates/mistral-workflows/src/lib.rs`. The brief gives the exact text: it
builds `mistral_api::Client::from_env()`, calls
`fetch_worker_info(&client)`, prints the `WorkerInfo` with `{:#?}`, and
builds `BootConfig::builder("my-api-key", "my-deployment",
"my-worker").build()` with its `Vec<String>` reasons joined by `"; "`. The
check is `checks/mistral-sdk/workflows-doc-example.sh`. It runs where
`team_land` runs it, on the worker's committed branch merged onto the
`team/mistral-sdk` tip, comparing against the fork point. It is a pre-land
gate and is not run after the land.

## 5. Lead steps after the land (no worker; any CI failure becomes a unit)

1. **SDK PR.** Create a clean branch `release/v0.2.1` from `origin/main`.
   Merge `team/mistral-sdk` into it, delete `checks/` (as PR #3 did), and
   bump the workspace version to 0.2.1. Before pushing, verify that
   `git diff origin/main --stat` lists no `checks/` path. Then run
   `gh pr create` and `gh pr merge --merge --auto`. Tag after the merge, on
   the merge commit.
2. **hm-llm PR.** Rebase `mistral-sdk/hm-llm-swap` onto hivemind-v2
   `origin/main`, re-pin according to `q-sdk-pin-form`, and run
   `cargo test -p hm-llm -j 2`. Push the branch (a non-main branch, with
   `--force-with-lease`), then `gh pr create` with the Rule 207 quote and
   `gh pr merge --merge --auto`. Auto-merge gates on green CI for the final
   head.
3. **hm-workflows PR.** After step 2 merges, rebase hm-workflows-swap onto
   the new main, push with `--force-with-lease`, open the PR and enable
   `--merge --auto`. Same CI gate.

## 6. Behaviour preservation

hm-llm-swap leaves hm-llm's tests unchanged. It deleted `src/retry.rs` along
with retry's own unit tests, and the SDK's transport tests now cover retry.
The hm-llm suite passes 377 tests (V1 measurement, on the branch). Prompt
fingerprints are unchanged because chat keeps a byte-identical `json!` body.
The one known difference: when an embedding response has several defects at
once, a different defect may be reported first. This is stated in the commit
message and will be quoted in the PR body. hm-workflows-swap changes no test
file.

## 7. Risks

- **Private fetch in CI and images.** Gates use `CARGO_NET_GIT_FETCH_WITH_CLI`
  with the Woodpecker secret `sdk_read_key`. This is a read-only deploy key
  scoped to platelk/mistral-sdk-rust, and it was provisioned on V1. The
  Dockerfile sets the same env, but an image build also needs that
  credential. If the deploy step cannot fetch, it is a credential problem:
  it goes to Kevin as a question and nothing is worked around. A leaked key
  exposes only read access to this repository. Rotate it in the Woodpecker
  secret and the GitHub deploy keys.
- **Concurrent hm-llm work** by v2-api or v2-memory-core. The
  `need-hm-llm-swap-v2` note asks them, and the rebase in step 2 surfaces
  textual conflicts. A semantic conflict surfaces as red hm-llm tests on the
  merged head, which auto-merge refuses. A semantic conflict that slips past
  the tests is accepted as a risk, mitigated by the behaviour-unchanged
  scope.
