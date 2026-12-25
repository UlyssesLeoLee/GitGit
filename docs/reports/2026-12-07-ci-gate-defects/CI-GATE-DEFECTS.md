# CI gate defects — three gates that report more than they checked

**Scope**: `.github/workflows/gm-desktop.yml`, `.github/workflows/rust-backend.yml`, `.github/workflows/release.yml`.
**Status**: **Open.** None of the three is fixed. This report records the evidence and the 2026-12-11 re-check against `main`.
**Date**: defects 1 and 2 observed 2026-12-07 (PR #149); defect 3 observed 2026-12-09 (PR #153); re-checked 2026-12-11.

---

## Defect 1 — the Tauri-side audit job skips every step and still reports success

`[FACT]` In `.github/workflows/gm-desktop.yml`, the job named `cargo audit (tauri crate)` gates
**every** step on `if: steps.detect.outputs.gm_desktop == 'true'`:
`Install Rust toolchain`, `Install cargo-audit`, `Audit the Tauri crate's dependencies`,
`Advisory ratchet (baseline)`.

`[FACT]` On PR #149's `gm-desktop` run (`47983531519`), `Detect changed areas` reported
`gm_desktop=false` (that lane only touched `src/git/index.rs` and `src/git/mod.rs`), so the
audit and the ratchet **never ran** — and the job's conclusion was `completed / success`.

`[FACT]` Measured consequence at the time: `apps/gm-desktop/src-tauri/Cargo.lock` was pinned to
`serde_json 1.0.151`, carrying the same RUSTSEC-2026-0649 / 0650 as the root lock. The root-side
`dependency audit (RUSTSEC)` went red; the Tauri-side copy of the same advisory **was not examined
at all**.

`[INFERENCE]` "the PR does not touch desktop sources, so the desktop lock's advisories are not
scanned" is a hole: a newly disclosed advisory is only noticed the next time somebody edits
desktop code, which may be long after it landed on `dev`.

**Re-check 2026-12-11 (`main` = `1d904af`)**: `[FACT]` still present — the four steps in that job
still carry `if: steps.detect.outputs.gm_desktop == 'true'`.

**Fix candidates**: take the audit out of the changed-areas gate (an advisory scan does not depend
on which files this PR touched), or have a skipped job report an explicit skipped / neutral
conclusion instead of `success`.

---

## Defect 2 — the audit failure branch is defeated by ANSI colour codes, and prints the wrong reason

`[FACT]` Both plain-audit steps distinguish "advisories are present" from "the database was
unreachable" like this (`rust-backend.yml:228`, `gm-desktop.yml:170`):

```bash
cargo audit 2>&1 | tee /tmp/cargo-audit.txt
status=${PIPESTATUS[0]}
if [ "$status" -ne 0 ]; then
  if grep -qE '^(Crate|ID):' /tmp/cargo-audit.txt; then
    echo "::error::RUSTSEC advisories are present in Cargo.lock (cargo audit exit $status)"
  else
    echo "::error::cargo audit could not complete (exit $status) — the advisory database was likely unreachable, so this gate checked nothing"
  fi
  exit "$status"
fi
```

`[FACT]` The step's environment carries `CARGO_TERM_COLOR: always`, so every `cargo audit` line is
prefixed with ANSI escapes and the `Crate:` line actually looks like
`^[[0m^[[0m^[[1m^[[31mCrate:    ^[[0m serde_json`. `grep -qE '^(Crate|ID):'` can therefore **never
match**.

`[FACT]` Measured consequence (PR #149's `rust-backend` run `47983531506`, job `147198302422`,
log line ~1005 onward): the run found **2 vulnerabilities** (`RUSTSEC-2026-0649`, `RUSTSEC-2026-0650`,
both `serde_json 1.0.151`), yet the printed error was
`cargo audit could not complete (exit 1) — the advisory database was likely unreachable, so this
gate checked nothing` — the exact opposite of what happened.

`[FACT]` Where that variable comes from: it is **not set by this repository**. `git grep -i
CARGO_TERM_COLOR` finds nothing at the run's own commit (`da6c9d49b482de37bb0175d6b5b907e11bff1339`)
and nothing on `main` (`1d904af`); it arrives with the hosted runner environment, which the step's
`env:` echo in that log shows alongside `CARGO_HOME` and `CARGO_INCREMENTAL`.

`[INFERENCE]` The build still goes red (`exit "$status"` is unchanged), so this is **not** a green
false gate. It misreports "advisories found" as "this gate checked nothing", which sends whoever
reads the run in the wrong direction.

**Re-check 2026-12-11**: `[FACT]` the anchor is unchanged in both files.

**Fix candidates**: set `CARGO_TERM_COLOR=never` explicitly on the step (do **not** rely on the
runner's default, since the default is what defeats it), or `cargo audit --color never`, or drop
the line-start anchor in favour of `Crate:[[:space:]]`.

---

## Defect 3 — required checks can report success while having checked nothing

`[FACT]` In `.github/workflows/rust-backend.yml`, the `dependency audit (RUSTSEC)` job gates every
step on `if: steps.detect.outputs.rust_backend == 'true'` — `Install Rust toolchain` (:199),
`cargo install cargo-audit --locked --version 0.22.2` (:208), the audit itself (:221),
`pwsh -NoProfile -File scripts/check-advisories.ps1 -Scope root` (:270). The `fmt + clippy + test`
and `ST + IT regression` jobs are built the same way.

`[FACT]` On PR #153 (which only changed `apps/gm-desktop/package.json`,
`apps/gm-desktop/pnpm-lock.yaml`, `apps/gm-console/package.json`, `apps/gm-console/pnpm-lock.yaml`),
`rust-backend` run `48409909643` reported `rust_backend=false`; the three jobs' logs contain **no**
`cargo fmt` / `cargo clippy` / `cargo test` / `cargo audit` / `regression-*.ps1` /
`Install Rust toolchain` step at all — only checkout, `Detect changed areas` and post-cleanup — and
all three concluded `SUCCESS` (jobs `148682342533` / `148682343066` / `148682343107`).

`[FACT]` Branch protection lists `dependency audit (RUSTSEC)` as a required check on both `dev` and
`main`, so on #153 "all required checks are green" did **not** mean the Rust side had been verified
in any way.

`[FACT]` How this differs from defect 1: defect 1 covers the desktop lock; defect 3 covers the root
lock and every Rust job. And advisory disclosure **needs no code change at all** — an advisory
published today is invisible to every gate until the next PR that happens to touch a Rust file.
Measured contrast: the same `serde_json` / `serde` advisories were caught on #150 (Rust files
changed, the gate really ran) and were not examined at all on #153.

**Re-check 2026-12-11**: `[FACT]` still present — 23 step-level `if: steps.detect.outputs.rust_backend == 'true'`
guards in `rust-backend.yml` on `main`.

**Fix candidates**: move the audit job out of the changed-areas gate (an advisory scan is
independent of what this PR touched), or make a skipped job report an explicit skipped / neutral
conclusion rather than `success`.

---

## Observation 4 — the release path never re-proves that the MSIs install

`[FACT]` `.github/workflows/release.yml` defines exactly seven jobs: `verify-tag`, `dmg`, `deb`,
`deb-install`, `appimage`, `msi`, `draft-release`. The `msi` job runs
`Smoke check the MSIs (no install, no elevation)` and uploads.

`[FACT]` The install-launch-remove proof for Windows exists only in CI
(`.github/workflows/gm-desktop.yml`): `msi installs and removes itself on a stock Windows machine`
and `the packaged application starts and presents a window`. Both passed on PR #156.

`[INFERENCE]` So the artifacts attached to a draft release are **not** re-verified on the release
run — only the `.deb` gets a release-side install proof (`deb-install`). This is a coverage gap,
not a gate that reports something it did not check: nothing in `release.yml` claims the MSIs were
installed.

---

## Observation 5 — a queued `dmg` job can be cancelled with zero steps, and that reddens the run

`[FACT]` On PR #156, run `48821501672` attempt 1, the `dmg (unsigned, ad-hoc app)` job
(`150111279770`, label `macos-latest`) sat queued and was **cancelled** at exactly 15 minutes
(16:08:17Z → 16:23:17Z) with `steps: []` and no retrievable log (`BlobNotFound`); the run's
conclusion was `failure` although no job had failed.

`[FACT]` A later re-run of the same job queued from 16:31:50Z with zero steps, and held the
`gm-desktop-bundle-${{ github.ref }}` concurrency slot (`cancel-in-progress: false`), which left the
next push's run `pending` with no jobs created at all. Cancelling that stale run made the new run's
`dmg` start immediately.

`[INFERENCE]` A required check can therefore be blocked by runner availability and by a stale
concurrency holder rather than by the change under review. Nothing in this repository currently
surfaces "this job never started" as distinct from "this job failed".

---

## Evidence ledger

`[FACT]` Defect 2's log is retrievable and was read:

```powershell
gh api 'repos/UlyssesLeoLee/GitGit/actions/jobs/147198302422/logs' --allow-escape-sequences
```

`[FACT]` The re-check commands, run against `origin/main` on 2026-12-11:

```powershell
git grep -n -i -E "CARGO_TERM_COLOR" origin/main                    # 0 hits
git grep -n -E "\^\(Crate\|ID\):" origin/main -- .github/workflows  # gm-desktop.yml:170, rust-backend.yml:228
git show origin/main:.github/workflows/gm-desktop.yml               # audit job steps all gated
git show origin/main:.github/workflows/rust-backend.yml             # 23 gated steps
```

`[FACT]` No fix in this report has been implemented. No code was changed to produce it.
