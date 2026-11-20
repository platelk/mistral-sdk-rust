# mistral-sdk-v2 consumers: the hivemind-v2 PRs

Plan `mistral-sdk-v2` (28301f48-542f-5a23-813b-4fe8a5b6980c). This doc covers
the two hivemind-v2 pull requests that move `hm-llm` and `hm-workflows` onto
the Mistral SDK. The SDK side (the `workflows-doc-example` unit and the
v0.2.1 release) is in `docs/design/mistral-sdk-v2-plan.md`.

## Decided (answers recorded on the plan)

| Key | Answer | Consequence here |
|---|---|---|
| q-sdk-pin-form | A: one repo-wide tag `sdk-v0.2.1` next to the per-crate tags | every SDK dep in hivemind-v2 is `{ git = "https://github.com/platelk/mistral-sdk-rust", tag = "sdk-v0.2.1" }` |
| q-sdk-ci-credential | A: read-only credential for platelk/mistral-sdk-rust only, a Woodpecker secret on hivemind-v2 (homelab provisions `sdk_read_token`, a fine-grained token; `sdk_read_key` deploy key if that is what homelab issues) | a git credential helper in the `rust` and `rust-static` steps of `.woodpecker/gates.yaml`, and a BuildKit `--secret` in `.woodpecker/images.yaml` used only by the cargo fetch in `deploy/docker/hm-server.Dockerfile`. The repo stays private |
| q-design-consumer-split | A: consumers get this doc, reviewed before they spawn | this doc |
| Rule 207 (V1) | A with conditions | hm-workflows makes no model calls; `just check-layers` limits its direct deps; both PR bodies quote Rule 207 and the answer; the hm-llm PR merges first |

## Preconditions (the lead checks before spawning a consumer unit)

1. Tag `sdk-v0.2.1` exists on origin of platelk/mistral-sdk-rust:
   `git ls-remote origin refs/tags/sdk-v0.2.1` prints one line. The lead
   creates it on the v0.2.1 release merge commit, after the SDK PR is green
   and merged (plan doc, lead steps).
2. The secret `sdk_read_token` is visible to hivemind-v2's Woodpecker repo
   (asked of homelab in plan note `need-sdk-read-credential`). Without it
   the PR's gates fail at the fetch, never silently.

## Unit hm-llm-swap-pr (M, budget 1,000,000; depends_on workflows-doc-example)

Work happens in `~/dev/github.com/platelk/hivemind-v2`, on the existing
branch `mistral-sdk/hm-llm-swap` (3a23008d, one commit over the old main
19c2a5f9).

Steps:

1. `git fetch origin && git rebase origin/main` on that branch. Conflicts
   in `Cargo.lock` are resolved by taking main's and re-running
   `cargo update -p mistral-api`; any other conflict is escalated.
2. Root `Cargo.toml`: replace `rev = "5e1c3cd..."` with
   `tag = "sdk-v0.2.1"` and update the comment above it to name the tag.
   `cargo update -p mistral-api -j 2`; `Cargo.lock` then names
   `?tag=sdk-v0.2.1#<sha of the tag>`.
3. `.woodpecker/gates.yaml`, steps `rust-static` and `rust` only: add
   `SDK_READ_TOKEN: {from_secret: sdk_read_token}` and, as the first
   command, `git config --global credential.https://github.com/platelk/mistral-sdk-rust.helper '!f() { echo username=x-access-token; echo "password=$${SDK_READ_TOKEN}"; }; f'`.
   This is the same helper form as the `changes` step (gates.yaml line
   ~105); the token never appears in a URL or argument. Keep
   `CARGO_NET_GIT_FETCH_WITH_CLI: "true"`.
4. `.woodpecker/images.yaml`: pass `--secret id=sdk_read_token,env=SDK_READ_TOKEN`
   to the `hm-server.Dockerfile` build only, with `SDK_READ_TOKEN` from the
   same secret. `deploy/docker/hm-server.Dockerfile`: the cargo build `RUN`
   mounts `--mount=type=secret,id=sdk_read_token,env=SDK_READ_TOKEN` and
   sets the same scoped credential helper inside that `RUN` only, so the
   token is in no image layer.
5. Laptop verification, one crate per command, `-j 2`:
   `cargo clippy -p hm-llm --all-targets -j 2 -- -D warnings`,
   `cargo test -p hm-llm -j 2`, `cargo fmt -p hm-llm -- --check`.
   Never `just gates`, `--workspace` or `--release`.
6. Commit, push the branch, open the PR with `gh pr create`; the body
   quotes Rule 207 and its answer, lists the three known behaviour
   differences (any 2xx accepted, 64 MiB body cap, embedding multi-defect
   first-error order; base design `docs/design/mistral-sdk-plan.md` §5
   items 3 and 8), and says the image path is verified only after merge
   (below). Then `gh pr merge --merge --auto`.
7. Watch `hivemind-v2/gates` with `gh pr checks`; fix red runs on the
   branch. Done when `gh pr view --json state` says `MERGED`.

Check (review unit; the validator runs it):
`gh pr view <n> -R platelk/hivemind-v2 --json state,mergeCommit` is
`MERGED`, and `git show <mergeCommit>:Cargo.toml` pins `mistral-api` with
`tag = "sdk-v0.2.1"` and no `rev =`.

## Unit hm-workflows-swap-pr (M, budget 1,000,000; depends_on hm-llm-swap-pr)

Branch `mistral-sdk/hm-workflows-swap` (75f3558a, stacked on 3a23008d).

Steps: after hm-llm-swap-pr merged, `git rebase --onto origin/main
3a23008d mistral-sdk/hm-workflows-swap` (the `--onto` drops the old hm-llm
commit, which main now holds in its rebased form); switch
`mistral-workflows` to `tag = "sdk-v0.2.1"`; `cargo update -p
mistral-workflows -j 2`; verify with `cargo clippy -p hm-workflows`,
`cargo test -p hm-workflows`, `cargo fmt -p hm-workflows -- --check` and
`just check-layers` (cheap, no compile); PR body quotes Rule 207 and the
answer; `gh pr merge --merge --auto`; done at `MERGED`. CI credential is
already in place from the hm-llm PR.

Check: as above, for `mistral-workflows` in the merge commit's
`Cargo.toml` (and `crates/hm-workflows/Cargo.toml` uses
`workspace = true`).

## Risks

| Risk | Mitigation |
|---|---|
| `images.yaml` runs only on main pushes, so the BuildKit secret path is not PR-gated | A failed image build does not move the `deploy` branch (images.yaml header), so nothing ships broken. The lead watches the first main `images` run after the merge; on failure the worker opens a follow-up PR the same way. Accepted, recorded as a note |
| Secret not provisioned when CI runs | gates fail at the git fetch with an auth error; the worker escalates instead of retrying; the PR waits |
| The rebase onto a main that moved (eee2e7f9 now) conflicts beyond `Cargo.lock` | escalate; the lead posts `need-hm-llm-swap-v2` updates to v2-api / v2-memory-core |
| Main moves again between rebase and merge | auto-merge merges with a merge commit, and the required `gates` check runs on the PR head; a conflict blocks the merge and the worker rebases again |
| Behaviour drift in hm-llm | hm-llm tests (377 passed on V1) on the PR; the three known differences are in the PR body |

## Waves

Wave 0: workflows-doc-example (SDK repo). Then lead steps: v0.2.1 release
PR, tags. Wave 1: hm-llm-swap-pr. Wave 2: hm-workflows-swap-pr.
