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

5. hm-workflows depends on mistral-workflows at the same tag, merged the same
   way, so no second copy of the client remains. This is base design §2
   item 5, and the run is not done without it.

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

The SDK release (step 1) does not wait on the open questions. Steps 2 and 3
wait for `q-sdk-pin-form` and `q-sdk-ci-credential`, both open to Kevin.

1. **SDK PR and tag.**
   1. Create branch `release/v0.2.1` from `origin/main` and merge
      `team/mistral-sdk` into it.
   2. Delete `checks/`, as PR #3 did.
   3. Set `version = "0.2.1"` in the root `Cargo.toml`.
   4. Run `cargo update -w`, which rewrites only the workspace members'
      versions in `Cargo.lock`. Then run `cargo check -p mistral-api
      --locked -j 2`.
   5. Check the file boundary: `git diff origin/main --name-only` must list
      only `Cargo.toml`, `Cargo.lock` and `crates/mistral-workflows/src/lib.rs`.
   6. Push, run `gh pr create`, then `gh pr merge --merge --auto`.
   7. After the merge, confirm that `mistral-sdk-rust/gates` is `success` on
      the merge commit. Tag that commit as the per-crate tags
      `mistral-{api,agents,workflows}-v0.2.1`, plus the pin tag named by
      `q-sdk-pin-form` if the answer adds one.
   8. Push the tags, and confirm them with `git ls-remote --tags origin`.
2. **hm-llm PR.**
   1. Rebase `mistral-sdk/hm-llm-swap` onto hivemind-v2 `origin/main`.
   2. In the root `Cargo.toml`, replace the `rev = "5e1c3cd…"` pin with the
      form the answer to `q-sdk-pin-form` names, at v0.2.1.
   3. Run `cargo update -p mistral-api` and `cargo test -p hm-llm -j 2`.
   4. Add the credential injection the answer to `q-sdk-ci-credential`
      names, both to the gates rust steps and to the image build.
   5. Push with `--force-with-lease` (not main).
   6. Open the PR. Its body quotes Rule 207, the answer, and §6's
      differences. Enable `--merge --auto`, which gates on green CI for the
      final head, image build included.
3. **hm-workflows PR.** This step starts after step 2 merges.
   1. Rebase only hm-workflows-swap's own commit
      (`git rebase --onto origin/main <hm-llm-swap tip> hm-workflows-swap`).
   2. Pin `mistral-workflows` in the same form and at the same reference as
      mistral-api, then run `cargo update -p mistral-workflows`.
   3. Verify a single source. `cargo tree -i mistral-api -e normal` must
      show one `mistral-api v0.2.1 (https://github.com/platelk/mistral-sdk-rust?…)`
      entry, and `grep -c 'name = "mistral-api"' Cargo.lock` must equal 1.
   4. Run `cargo test -p hm-workflows -j 2`, push, open the PR and enable
      `--merge --auto`.

## 6. Behaviour preservation

hm-llm-swap leaves hm-llm's tests unchanged. It deleted `src/retry.rs` along
with retry's own unit tests, and the SDK's transport tests now cover retry.
The hm-llm suite passes 377 tests (V1 measurement, on the branch). Prompt
fingerprints are unchanged because chat keeps a byte-identical `json!` body.
Known differences are listed in the base design (§5 items 3 and 8, §8) and
were approved there. The PR body lists them:

- the SDK accepts any 2xx, where hm-llm accepted only 200; Mistral returns
  200 for chat and embeddings;
- a 2xx body has a 64 MiB cap, where hm-llm had none; hm-llm's largest
  response is under 2 MiB;
- when an embedding response has several defects, the first one reported
  may differ (commit message).

hm-workflows-swap changes no test file. On whoami, hm-workflows keeps its own
`fetch_worker_info(reqwest::Client)`, single-shot, so its failure
classification and retry behaviour are unchanged. It does not route whoami
through the SDK's retrying client: by the hm-workflows-swap commit message,
Rule 207 bars mistral_api from hm-workflows. Its tests are unchanged and
must pass.

## 7. Risks

- **Private fetch in CI and images.** platelk/mistral-sdk-rust is private.
  The swap branches enable `CARGO_NET_GIT_FETCH_WITH_CLI`, but no step
  injects a credential for it, and images.yaml passes no BuildKit secret.
  That makes this a credential decision, open as `q-sdk-ci-credential` with
  recommendation A: a read-only token scoped to that one repo, a Woodpecker
  secret, a credential helper in the rust steps, and a BuildKit `--secret`
  mounted only for the cargo fetch, so it never lands in an image layer.
  Rotation means replacing the token and the secret. The hm-llm PR is not
  opened until the answer exists. Its auto-merge needs both the gates and
  the image build green on a cold cache.
- **Concurrent hm-llm work** by v2-api or v2-memory-core. The
  `need-hm-llm-swap-v2` note asks them, and the rebase in step 2 surfaces
  textual conflicts. A semantic conflict surfaces as red hm-llm tests on the
  merged head, which auto-merge refuses. A semantic conflict that slips past
  the tests is accepted as a risk, mitigated by the behaviour-unchanged
  scope.
