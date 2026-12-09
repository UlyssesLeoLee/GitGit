# GitGit Regression Test Report — UT tier (count contract re-agreement)

**Scope**: UT (unit-test) tier only — `scripts/regression-ut.ps1`.
**Status**: **Contract re-agreed.** The tier went red on a count drift of exactly one test; the drift is legitimate (one test added), and `scripts/regression-baseline.json` has been re-agreed 605/605 → 606/606.
**Branch**: `fix/index-empty-git-index-file` (PR #154)
**Date**: 2026-12-09

---

## 1. What went red

`[FACT]` PR #154's `ST + IT regression (real git over HTTP)` job failed at its first
tier, `UT — unit-test regression tier (test-count contract)`. Run `48426841138`,
job `148742623389`. The tier's own output:

```
[fail] ut.total.passed.matches_baseline        :: expected=<605> actual=<606>
[pass] ut.total.failed.zero
[pass] ut.total.ignored.matches_baseline
[fail] ut.total_count.matches_sum_of_modules   :: expected=<605> actual=<606>
[fail] ut.module.git::index.count_matches_baseline :: expected=<21> actual=<22>
[pass] ut.cargo_exit_code.is_zero
  cargo exit          : 0
  regression cases    : pass=54 fail=3 skip=0
```

`[FACT]` Every other per-module assertion passed (54 passes), `failed` was 0,
`ignored` was 0 and cargo exited 0. So no test failed; the tier exited 1 purely
because the committed count contract no longer described the tree.

`[FACT]` The IT, ST, gitai, gitremote, cloud and S3-vault tiers were **skipped**:
the UT tier runs first and the job has no `continue-on-error`, so nothing after it
ran in that job. This report therefore says nothing about those tiers — they have
not been exercised on this branch yet.

## 2. Why the drift is legitimate

`[FACT]` The change on this branch adds exactly one test,
`git::index::tests::an_explicitly_empty_name_is_no_index`, which is the
regression test for the review finding on #150: an explicitly empty
`GIT_INDEX_FILE` was read as the repository's own index.

`[FACT]` That behaviour was reproduced against real git 2.41.0.windows.1 with one
staged file: unset → `git ls-files` prints `a.txt` and `git status` shows
`A  a.txt`; `GIT_INDEX_FILE=` (set, empty) → `git ls-files` prints nothing,
`git status` shows `?? a.txt`, and `git rev-parse --git-path index` prints `./`.

`[FACT]` The test uses real git as its oracle and was mutation-checked: reverting
`read_from` to the old fallback (an empty name reading `$git_dir/index`) makes the
test fail at its `empty.is_none()` assertion.

## 3. The re-agreement

| key | before | after |
| --- | --- | --- |
| `ut.expectedTotal` | 605 | 606 |
| `ut.expectedPassed` | 605 | 606 |
| `ut.perModule["git::index"]` | 21 | 22 |

`[FACT]` The numbers were taken from the tier's own run on CI cited above — not
from grepping the source and not from a local run. The tier reported 606 passed,
606 as the sum of modules, and 22 for `git::index`.

`[INFERENCE]` A local run of the tier would not have produced these numbers on
this machine: the tier runs plain `cargo test` with no `--skip`, and
`repo::status::tests::the_diff_cap_is_enforced_while_the_output_is_read` cannot
finish here (the same limitation recorded in the 2026-12-05 re-agreement). Local
verification of this branch therefore used
`cargo test -- --skip the_diff_cap_is_enforced_while_the_output_is_read`, which
reports one test fewer than the tier does.

## 4. What is not verified yet

- The re-agreed baseline has **not** yet been through the tier: the numbers come
  from the failing run's own `actual=` values, and the next CI run on this branch
  is what proves the tier now exits 0.
- The IT / ST / gitai / gitremote / cloud / S3-vault tiers have not run on this
  branch (see §1).
