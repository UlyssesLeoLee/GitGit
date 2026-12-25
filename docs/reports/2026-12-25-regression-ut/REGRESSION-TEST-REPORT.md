# GitGit Regression Test Report — UT tier (count contract re-agreement for the index writer)

**Scope**: UT (unit-test) tier only — `scripts/regression-ut.ps1`.
**Status**: **Contract re-agreed.** Merging the index writer into `dev` adds eighteen
tests to `git::index`; `scripts/regression-baseline.json` has been re-agreed
606/606 → 624/624 and `git::index` 22 → 40.
**Branch**: `dev` (merge of `feat/git-index-write`)
**Date**: 2026-12-25

---

## 1. What changed

`[FACT]` `feat/git-index-write` (tip `da6c9d4`) adds the index **writer** to
ADR-0026 G5's second slice: it serializes an index, takes the `.lock` file with
`create_new`, writes and syncs, then renames the lock over the index. Its own
commit subject names the three refusals it upholds. The branch was based on
`05bbe89` (#148, the reader) and adds eighteen tests of its own.

`[FACT]` The branch was **not** merged as a squash. It was merged with
`--no-ff`, and two files needed conflict resolution:

- `src/git/index.rs` — the branch refactored the path resolution into a helper
  `index_path(git_dir, named, cwd) -> PathBuf`; `dev` had since gained #154's
  rule that a name which is **set but empty** is **no index**. The branch was
  forked before #154, so the refactor had silently lost that rule.
- `scripts/regression-baseline.json` — the count contract (see §3).

## 2. How the conflict was resolved

`[FACT]` The resolution keeps **both** sides: the branch's helper, and #154's
rule. `index_path` now returns `Option<PathBuf>`, where `None` means "there is
no index":

- `read_from` returns `Ok(None)` for an empty name — exactly #154's behaviour,
  and its test `an_explicitly_empty_name_is_no_index` is still in the tree and
  still asserts it.
- `write_to` **refuses** an empty name instead of writing the repository's own
  index. Writing the repository's index when the caller named none would be a
  different index than the one that was asked for, so it is an error, not a
  fallback.

`[INFERENCE]` The write-side refusal is new behaviour that no test in either
side asserted, so it is the one place where the merge made a decision rather
than preserving one. It is consistent with the reader's rule: the same name
that means "no index" on the read side must not name a writable index either.

## 3. The re-agreement

| key | before | after |
| --- | --- | --- |
| `ut.expectedTotal` | 606 | 624 |
| `ut.expectedPassed` | 606 | 624 |
| `ut.perModule["git::index"]` | 22 | 40 |

`[FACT]` The arithmetic is two independent counts that agree with each other:
`dev` stood at 606/606 with `git::index` 22, and the writer adds eighteen tests
of its own (21 → 39 on the branch's own base of #148), so 606 + 18 = 624 and
22 + 18 = 40. The `git::index` value and the total moved by the same eighteen,
which is what a merge of one module's tests into the tree should look like.

`[FACT]` The numbers were checked against a real run rather than left as
arithmetic. The local run is
`cargo test -- --skip the_diff_cap_is_enforced_while_the_output_is_read`,
because the tier runs plain `cargo test` and
`repo::status::tests::the_diff_cap_is_enforced_while_the_output_is_read`
cannot finish on this box — the same limitation the 2026-12-05 and 2026-12-09
re-agreements recorded. A local run therefore reports one test fewer than the
tier does.

`[FACT]` The run on the merged tree reported:

```
running 612 tests
test result: ok. 612 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out
running 7 tests
test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
running 4 tests
test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
```

`[FACT]` That is 623 passed and 0 failed across the three binaries, and the one
filtered-out test is the one this box cannot finish, so the contract reads
**624** — exactly the re-agreed total. The module's own count was checked
separately with `cargo test git::index`: `40 passed; 0 failed; 573 filtered
out`, which is the re-agreed `git::index` value of 40.

`[FACT]` The writer's tests are oracles, not restatements: they write an index
and then ask **real git** what it says (`git ls-files --stage`, `git ls-files
-v`, `git ls-files --debug`, `git status`, `git write-tree`).

## 4. What is not verified yet

- The re-agreed baseline has **not** been through the tier itself: the numbers
  come from a local `cargo test` run, not from a CI run of
  `scripts/regression-ut.ps1`. The next CI run on `dev` is what proves the tier
  exits 0 against 624/624.
- The IT / ST / gitai / gitremote / cloud / S3-vault tiers have not been run
  against this merge.
- The branch's own claim that each of its refusals is mutation-checked is the
  branch's claim; this report does not re-run that mutation matrix.