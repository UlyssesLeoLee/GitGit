#requires -Version 7
<#
.SYNOPSIS
    ST (System Test) regression tier — wraps scripts/smoke.ps1.

.DESCRIPTION
    System tests exercise the full stack end-to-end with a real `git`
    client: HTTP smart protocol negotiate/refs/upload-pack/receive-pack,
    credential handling, branch + tag propagation, merge semantics.

    This script doesn't reimplement smoke.ps1; it delegates to it,
    captures its output, and asserts the expected top-level milestones
    by greppable markers. Adding a new milestone means updating
    smoke.ps1 and adding the marker here — not duplicating logic.

    Baseline assertions are derived from scripts/regression-baseline.json
    (`st.minAssertions`). The script asserts every expected marker
    individually, and asserts the milestone COUNT exactly against that
    baseline -- not as a floor, because a floor can never be the sole
    cause of red when each marker is already asserted on its own.

.PARAMETER SkipBuild
    If set, do not run `cargo build` first -- smoke.ps1 is told to use the
    binary that is already in the per-worktree target dir. Useful when CI
    has already produced the binary, and the only way out of smoke.ps1's
    hard-coded 600 s build timeout.
#>

[CmdletBinding()]
param(
    [switch]$SkipBuild,
    [string]$Bind = '127.0.0.1:18098',
    [string]$RepoName = 'regression',
    [int]$TimeoutSec = 240
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'lib/regression-common.ps1')

# Per-worktree target dir so smoke.ps1's `git clone http://...` works
# against a binary built against the current source (not the stale
# 8/31 binary on the shared cache). smoke.ps1 reads `CARGO_TARGET_DIR`
# directly, and it refuses a stale binary when it was told not to build
# -- the same rule `Resolve-Binary` applies for the IT tier.
$script:RegressionTargetDir = Join-Path (Get-RepoRoot) 'target-regression'
$env:CARGO_TARGET_DIR = $script:RegressionTargetDir
if (-not (Test-Path $script:RegressionTargetDir)) {
    New-Item -ItemType Directory -Path $script:RegressionTargetDir -Force | Out-Null
}

$baselinePath = Join-Path (Get-RepoRoot) 'scripts/regression-baseline.json'
if (-not (Test-Path $baselinePath)) {
    Write-Fail "baseline not found at $baselinePath"
    exit 2
}
$baseline = Get-Content -Raw $baselinePath | ConvertFrom-Json
# The EXACT number of milestones a full run is expected to produce. The
# tier asserts the observed count against this number -- not a floor: a
# milestone that went missing is already reported by its own case, so a
# floor could never be the sole cause of red. See the count contract at
# the bottom of this script. The baseline key keeps its historical name
# (`minAssertions`), but the value is an exact expectation now.
$baselineMilestones = [int]$baseline.st.minAssertions
$expectedMilestones = $baselineMilestones

$run = New-RegressionRun -Tier 'st'

# ── Locator for smoke.ps1 ──────────────────────────────────────────────────
$smokePath = Join-Path (Get-RepoRoot) 'scripts/smoke.ps1'
if (-not (Test-Path $smokePath)) {
    Write-Fail "smoke.ps1 not found at $smokePath"
    $run.SetupError = $true
    exit 2
}

# ── Run smoke.ps1 — once per upload-pack ───────────────────────────────────
#
# `[FACT]` There are **two** upload-packs ✓ — git's **binary** ✓ and
# this repository's **own** ✓ ⇒ and **both** have to be in the gate ✓
# ⇒ the smoke run is done **twice** ✓ ⇒ once with each ✓ ⇒ a difference
# between them shows up as a red milestone ✓ ⇒ and the old path stays
# covered until it is removed ✓.
#
# `[FACT]` The second run uses **another port** ✓ ⇒ the first server has
# not released the first one yet ✓ ⇒ a bind would fail ✓ ⇒ the run would
# be red for the wrong reason ✓.
Write-Step "running pwsh $smokePath -Bind $Bind -RepoName $RepoName (upload-pack: git) and the same on the own path"
$selfExe = (Get-Process -Id $PID).Path

function Invoke-SmokeRun([string]$Mode, [string]$BindAddress) {
    Write-Step "running pwsh $smokePath -Bind $BindAddress -RepoName $RepoName (upload-pack: $Mode)"
    $log = Join-Path (Get-LogRoot) ('smoke-{0}-{1}.log' -f $Mode, (Get-Date).ToString('yyyyMMdd-HHmmss'))
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    # `-SkipBuild` has to reach smoke.ps1, because smoke.ps1 is where the build
    # actually happens. The orchestrator forwards the flag to every tier
    # (scripts/regression.ps1) and smoke.ps1 honours it -- but this tier used to
    # declare the switch and then drop it on the floor, so `-SkipBuild` still ran
    # a full `cargo build --locked` with smoke.ps1's hard-coded 600 s timeout.
    # That timeout is short enough to bite on a cold debug build when several
    # lanes build at once, and there was no way to opt out of it.
    $smokeArgs = @('-NoProfile','-File',$smokePath,'-Bind',$BindAddress,'-RepoName',$RepoName)
    if ($SkipBuild) { $smokeArgs += '-SkipBuild' }
    # `[FACT]` The **server** reads the mode from the environment ✓ ⇒ the
    # smoke process inherits it ✓ ⇒ the server it starts inherits it too ✓
    # ⇒ the switch is the same one the product reads ✓ ⇒ the gate is not
    # testing a path the product cannot be put on ✓.
    $previous = $env:GITGIT_UPLOAD_PACK
    $previousReceive = $env:GITGIT_RECEIVE_PACK
    if ($Mode -eq 'ours') {
        $env:GITGIT_UPLOAD_PACK = 'ours'
        $env:GITGIT_RECEIVE_PACK = 'ours'
    } else {
        Remove-Item Env:GITGIT_UPLOAD_PACK -ErrorAction SilentlyContinue
        Remove-Item Env:GITGIT_RECEIVE_PACK -ErrorAction SilentlyContinue
    }
    try {
        $proc = Start-Process -FilePath $selfExe `
            -ArgumentList $smokeArgs `
            -NoNewWindow -PassThru -Wait `
            -RedirectStandardOutput $log `
            -RedirectStandardError  "$log.err"
    } finally {
        if ($null -eq $previous) { Remove-Item Env:GITGIT_UPLOAD_PACK -ErrorAction SilentlyContinue }
        else { $env:GITGIT_UPLOAD_PACK = $previous }
        if ($null -eq $previousReceive) { Remove-Item Env:GITGIT_RECEIVE_PACK -ErrorAction SilentlyContinue }
        else { $env:GITGIT_RECEIVE_PACK = $previousReceive }
    }
    $watch.Stop()
    return @{
        Exit = $proc.ExitCode
        LogText = if (Test-Path $log) { Get-Content -Raw $log } else { '' }
        LogFile = $log
        Elapsed = $watch.Elapsed
    }
}

# The second port ✓ — one above the first ✓ ⇒ it is a different port ✓.
$ownBind = $Bind
if ($Bind -match ':(\d+)$') {
    $ownBind = ($Bind -replace ':(\d+)$', '') + ':' + ([int]$Matches[1] + 1)
}

$sw = [System.Diagnostics.Stopwatch]::StartNew()
$gitRun = Invoke-SmokeRun 'git' $Bind
$oursRun = Invoke-SmokeRun 'ours' $ownBind
$sw.Stop()

$logFile = $gitRun.LogFile
$logText = $gitRun.LogText
$oursLogFile = $oursRun.LogFile
$oursLogText = $oursRun.LogText
$exit = $gitRun.Exit
$oursExit = $oursRun.Exit

# ── Milestone assertions ──────────────────────────────────────────────────
# Each milestone is a phrase smoke.ps1 prints on success of that step.
$milestones = @(
    # smoke.ps1 prints `cargo build --locked --quiet (debug)`. The pattern
    # must match the command as actually emitted: `--locked` was added
    # (correctly, for CI reproducibility) without this pattern being
    # updated, and the milestone went red for a message that had not
    # changed meaning. Match the full literal so the check stays specific
    # -- loosening it to just `cargo build` would pass on a log that never
    # completed the step.
    @{ Name='build';                         Pattern='cargo build --locked --quiet' },
    @{ Name='init_repo';                     Pattern='init-repo' },
    @{ Name='server_ready';                  Pattern='server ready' },
    @{ Name='first_clone';                   Pattern='git clone \(first\)' },
    @{ Name='default_branch';                Pattern='default branch =' },
    @{ Name='initial_commit';                Pattern='initial commit on' },
    # The push to the repo's DEFAULT branch. The old pattern was
    # `push -u origin`, which is a SUBSTRING of the feature line
    # `git push -u origin feature` -- so this milestone went green off
    # the FEATURE push and could not tell the two pushes apart. The
    # pattern has to name the branch the push actually went to.
    #
    # That branch is not a constant of this repository: it is whatever
    # `git init --bare` chose (src/server/subprocess.rs), i.e. git's
    # `init.defaultBranch`. smoke.ps1 reads it back with
    # `git symbolic-ref --short HEAD` and pushes to that name, so the log
    # line reads `git push -u origin master` where git's default is
    # master and `git push -u origin main` where it is main. Naming both
    # keeps the check specific -- it cannot match `git push -u origin
    # feature`, which is what the substring bug was about -- without
    # pinning the tier to one machine's git configuration.
    @{ Name='push_main';                     Pattern='git push -u origin (main|master)\b' },
    @{ Name='feature_branch';                Pattern='checkout -b feature' },
    @{ Name='feature_push';                  Pattern='git push.*origin feature|push -u origin feature' },
    # The server-side object check. smoke.ps1 resolves refs/heads/feature
    # in the SERVER's bare repo and then asks `git cat-file -t <sha>`; the
    # milestone phrase is printed only when the answer is exactly
    # `commit`. A ref alone is not proof: `git rev-parse --verify <ref>`
    # answers with the sha a ref points at WHETHER OR NOT the repository
    # holds that object -- the failure mode scripts/verify-gitremote-e2e.ps1
    # exists for. The object check itself lives in scripts/smoke.ps1, right
    # after the feature push succeeds, and runs against the server's bare
    # repository ($reposDir/$RepoName.git).
    @{ Name='server_holds_pushed_commit';    Pattern='server repo holds the pushed commit object' },
    @{ Name='second_clone';                  Pattern='git clone \(second\) for merge' },
    @{ Name='merge_commit';                  Pattern='merge commit verified in log' },
    # The anonymous push must have FAILED, and the evidence is the push's
    # own exit code -- not the server's log. The old pattern
    # (`unauthenticated push|received expected auth challenge|push
    # correctly rejected`) matched a phrase that only ever reached stdout
    # through a fallback branch that accepted a SUCCESSFUL push as
    # "rejected" whenever the server's log happened to contain 401 /
    # Unauthorized / authentication required; and its first alternative
    # matched only a Fail() message, which goes to stderr -- a stream
    # this tier never reads. The new phrase states the push's exit code.
    @{ Name='negative_auth_push_rejected';   Pattern='unauthenticated push failed \(exit=\d+' },
    # ADR-0031: a repository is private until its owner says otherwise,
    # and a token stops working on a RUNNING server when it is revoked.
    @{ Name='private_clone_rejected';        Pattern='anonymous clone of the private repository failed' },
    @{ Name='public_clone_allowed';          Pattern='anonymous clone of the public repository succeeded' },
    @{ Name='token_push_allowed';            Pattern='push with the token succeeded' },
    @{ Name='revoked_token_push_rejected';   Pattern='push with the revoked token failed' },
    # ADR-0032: a new repository's default branch is protected, and a merge
    # request is the way into it.
    @{ Name='protected_push_rejected';       Pattern='(?<!force )push to the protected branch was refused' },
    @{ Name='protected_force_push_rejected'; Pattern='force push to the protected branch was refused' },
    @{ Name='merge_request_merged';          Pattern='merge request !\d+ was merged into the protected branch' }
)

# The `build` milestone is conditional on the tier actually building. With
# -SkipBuild there is no build step in the smoke log to match: asserting it
# would fail a run that was told not to build, and calling it a pass would
# claim a build that never happened. It is a skip -- the same shape the IT
# tier already uses for "the operator said do not build, and here is what
# that means".
if ($SkipBuild) {
    $milestones = @($milestones | Where-Object { $_.Name -ne 'build' })
    # The build milestone did not RUN -- it is recorded as a skip, not as
    # a milestone that ran -- so the expected count drops by exactly one
    # with it. The table and the baseline stay in step this way.
    $expectedMilestones = $baselineMilestones - 1
    Skip-Case -Run $run -Name 'st.milestone.build' `
        -Reason '-SkipBuild was set: the tier did not build, so there is no build step to assert'
}

foreach ($m in $milestones) {
    Assert-Match -Run $run -Name "st.milestone.$($m.Name)" `
        -Pattern $m.Pattern -Actual $logText `
        -Detail "expected smoke.ps1 output to contain '$($m.Pattern)'"
    # `[FACT]` The **same** milestone must hold on the **own** path ✓ ⇒
    # the two paths are held to the same standard ✓ ⇒ a milestone that
    # only the old path reaches is a difference the gate must see ✓.
    Assert-Match -Run $run -Name "st.milestone.ours.$($m.Name)" `
        -Pattern $m.Pattern -Actual $oursLogText `
        -Detail "expected smoke.ps1 output to contain '$($m.Pattern)' on the own upload-pack path"
}

# `[FACT]` The **server** says which upload-pack it uses ✓ ⇒ smoke.ps1
# reads that out of the server's own log ✓ ⇒ and prints it ✓ ⇒ this
# assertion is on what the server said ✓ ⇒ not on the tier's assumption
# ✓ ⇒ a run that was supposed to be on one path and was on the other is
# red here ✓ ⇒ and not silently green ✓.
Assert-Match -Run $run -Name 'st.upload_pack.the_git_path' `
    -Pattern 'upload-pack mode: git' -Actual $logText `
    -Detail 'the server must say it is using git''s binary on the default path'
Assert-Match -Run $run -Name 'st.upload_pack.the_own_path' `
    -Pattern 'upload-pack mode: ours' -Actual $oursLogText `
    -Detail 'the server must say it is using this repository''s own upload-pack'
Assert-Match -Run $run -Name 'st.receive_pack.the_git_path' `
    -Pattern 'receive-pack mode: git' -Actual $logText `
    -Detail 'the server must say it is using git''s binary for pushes on the default path'
Assert-Match -Run $run -Name 'st.receive_pack.the_own_path' `
    -Pattern 'receive-pack mode: ours' -Actual $oursLogText `
    -Detail 'the server must say it is using this repository''s own receive-pack'

# Final verdict line.
Assert-Match -Run $run -Name 'st.verdict.pass_marker' `
    -Pattern 'gitgit MVP smoke test: PASS' -Actual $logText
Assert-Match -Run $run -Name 'st.verdict.ours.pass_marker' `
    -Pattern 'gitgit MVP smoke test: PASS' -Actual $oursLogText

# Exit-code parity.
Assert-Equal -Run $run -Name 'st.smoke_exit_code.is_zero' `
    -Expected 0 -Actual $exit `
    -Detail "smoke.ps1 exit=$exit"
Assert-Equal -Run $run -Name 'st.smoke_exit_code.ours.is_zero' `
    -Expected 0 -Actual $oursExit `
    -Detail "smoke.ps1 (own upload-pack) exit=$oursExit"

# Milestone count contract. The tier asserts every milestone
# individually above, so a FLOOR could never be the sole cause of red: a
# milestone that went missing was already reported by its own case, and
# the floor was always implied by it. The count is therefore asserted
# EXACTLY, the way the ut tier asserts its `expectedTotal`:
#   * every milestone in the table must be present in the smoke log, and
#   * the table must not have grown (or shrunk) without the baseline
#     being re-agreed -- a drift in either direction is red.
# `-SkipBuild` is accounted for above: the build milestone is dropped
# from the table and recorded as a skip, so the expected count is one
# lower and the skipped step is not counted as a milestone that ran.
# `@(...)` is load-bearing: when exactly ONE milestone matches, Where-Object
# returns that single hashtable, and `.Count` on a hashtable is its KEY count
# (Name + Pattern = 2), not the number of matches. Without the array
# wrapper the count would report 2 for a run that produced one milestone.
$presentMilestones = @($milestones | Where-Object { $logText -match $_.Pattern }).Count
Assert-Equal -Run $run -Name 'st.milestone_count.meets_baseline' `
    -Expected $expectedMilestones -Actual $presentMilestones `
    -Detail "expected=$expectedMilestones present=$presentMilestones (baseline=$baselineMilestones -SkipBuild=$SkipBuild table=$($milestones.Count))"
$presentOurs = @($milestones | Where-Object { $oursLogText -match $_.Pattern }).Count
Assert-Equal -Run $run -Name 'st.milestone_count.ours.meets_baseline' `
    -Expected $expectedMilestones -Actual $presentOurs `
    -Detail "expected=$expectedMilestones present=$presentOurs (the own upload-pack path)"

# ── Report ─────────────────────────────────────────────────────────────────
$outJson = Join-Path (Get-LogRoot) ('st-{0}.json' -f (Get-Date).ToString('yyyyMMdd-HHmmss'))
$report = Write-RegressionReport -Run $run -OutFile $outJson
Write-Host ''
Write-Host '── ST summary ──'
Write-Host ('  smoke.ps1 exit      : {0} (git path) / {1} (own path)' -f $exit, $oursExit)
Write-Host ('  duration            : {0}' -f (Format-Duration $sw.Elapsed.TotalSeconds))
Write-Host ('  milestones present  : {0} / {1} (expected={2}, baseline={3})' -f $presentMilestones, $milestones.Count, $expectedMilestones, $baselineMilestones)
Write-Host ('  milestones (own)    : {0} / {1} (expected={2})' -f $presentOurs, $milestones.Count, $expectedMilestones)
Write-Host ('  regression cases    : pass={0} fail={1} skip={2}' -f $run.Pass, $run.Fail, $run.Skip)
Write-Host ('  smoke log           : {0}' -f $logFile)
Write-Host ('  smoke log (own)     : {0}' -f $oursLogFile)
Write-Host ('  json report         : {0}' -f $outJson)
if ($run.SetupError) { exit 2 }
if ($run.Fail -gt 0) { exit 1 }
exit 0
