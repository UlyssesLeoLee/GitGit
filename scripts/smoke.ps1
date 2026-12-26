#requires -Version 7
<#
.SYNOPSIS
    End-to-end smoke test for the `gitgit` MVP.

.DESCRIPTION
    1. Build the `gitgit` binary (debug profile, fast).
    2. Start it in the background listening on 127.0.0.1:8088 (override
       with -Bind). The port is deliberately different from the default
       8080 so the smoke test can run side-by-side with a long-lived
       dev server.
    3. `git clone http://<user>:<pass>@127.0.0.1:8088/repos/demo.git` to
       a temp directory.
    4. Create a file, commit, push to `main`.
    5. Create a `feature` branch, push.
    6. Clone a second time, fetch, merge origin/feature, verify the
       merge commit and the file content from the feature branch.
    7. Verify that without credentials a clone of the private repository
       is rejected, that making it public with the CLI opens the clone on
       the running server, and that a push is rejected all the same.
       Then push with a user's token, revoke it, and verify the next
       push is rejected.
       In between, with the same token: a push to the protected default
       branch is refused and says why, and a merge request takes the same
       commit there once a maintainer merges it.
    8. Kill the server, print PASS / FAIL.

    Portable: runs on Windows pwsh 7 and on ubuntu-latest CI runners.
    External tools (git, cargo, curl) are resolved by name through
    scripts/lib/regression-common.ps1, so no path here is specific to
    one operating system.

    Two details worth keeping:
      * The readiness probe must not go through `Invoke-WebRequest`,
        which negotiates auth before sending a request and can mangle
        the `?` in the git query string. `Wait-HttpReady` in the common
        lib drives curl with an exact argv vector instead.
      * `git` writes benign messages ("Cloning into ...", "warning: ...")
        to stderr; under $ErrorActionPreference=Stop these become
        terminating exceptions. We suppress that wrapping with a
        helper that resets ErrorActionPreference locally and returns
        the merged output, and we gate every step on $LASTEXITCODE.
#>

[CmdletBinding()]
param(
    [string]$Bind = '127.0.0.1:8088',
    [string]$RepoName = 'demo',
    [switch]$SkipBuild,
    # `[FACT]` The admin credential the server under test is started with.
    #
    # This existed as a literal `admin:admin` in the clone URLs until
    # 2026-10-05, when the compiled-in `config::ADMIN_USER` /
    # `ADMIN_PASS` pair was deleted. With no `GITGIT_ADMIN_PASS` in the
    # environment the server now generates a random 128-bit password, so
    # the literal in the URL no longer matched anything and `git push`
    # failed with 401 -- which is exactly what the `ST + IT regression`
    # CI job reported.
    #
    # The password is URL-safe (no `:`, `@`, `/` or `%`), so it is
    # embedded directly rather than percent-encoded. A value needing
    # encoding would have to be escaped here too, or the smoke test
    # would fail for a reason that has nothing to do with the server.
    [string]$AdminUser = 'admin',
    [string]$AdminPass = 'smoke-admin-pass'
)

$ErrorActionPreference = 'Stop'
$env:GIT_TERMINAL_PROMPT = '0'
# Fail fast on credential prompts instead of hanging the smoke test.
$env:GIT_ASKPASS = 'true'
# Isolate git's credential lookup from the user environment. The user's
# gitconfig may declare a `credential.<url>` block (e.g. for
# 127.0.0.1:8088) that auto-fulfills an otherwise-missing password,
# which would silently make step 8 (negative-auth) pass when it should
# fail. Pointing HOME at an empty scratch dir disables every helper.
. (Join-Path $PSScriptRoot 'lib/regression-common.ps1')

$ScratchTemp = Get-ScratchTempRoot

$env:HOME = Join-Path $ScratchTemp "gitgit-smoke-home-$([guid]::NewGuid().ToString('N'))"
New-Item -ItemType Directory -Path $env:HOME -Force | Out-Null
# Empty gitconfig so git has no helper at all.
$env:XDG_CONFIG_HOME = $env:HOME
# Drop any inherited credential helper selection.
$env:GIT_CONFIG_COUNT = '0'

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$LogFile  = Join-Path $ScratchTemp "gitgit-smoke-$([guid]::NewGuid().ToString('N')).log"
$TmpRoot  = Join-Path $ScratchTemp "gitgit-smoke-$([guid]::NewGuid().ToString('N'))"
$ServerProc = $null

$GitCmd = Get-ToolPath -Name 'git'
if (-not $GitCmd) {
    Write-Error '[smoke] FAIL: git not found on PATH'
    exit 1
}

function Write-Status($msg) {
    Write-Host "[smoke] $msg"
}

function Fail($msg) {
    Write-Error "[smoke] FAIL: $msg"
    if ($ServerProc -and -not $ServerProc.HasExited) {
        try { Stop-Process -Id $ServerProc.Id -Force -ErrorAction SilentlyContinue } catch {}
    }
    Remove-ScratchRoot $TmpRoot
    exit 1
}

# Wrapper around `git` that captures stdout+stderr without PowerShell
# promoting stderr lines to terminating exceptions under Strict-Mode.
function Invoke-Git {
    param([Parameter(ValueFromRemainingArguments=$true)][string[]]$GitArgs)
    $local:ErrorActionPreference = 'Continue'
    $output = & $GitCmd @GitArgs 2>&1
    return $output
}

# 1. Build ---------------------------------------------------------------
if (-not $SkipBuild) {
    Write-Status "cargo build --locked --quiet (debug)"
    $cargo = Get-ToolPath -Name 'cargo'
    if (-not $cargo) {
        Fail 'cargo not found on PATH'
    }
    # --locked so a build in CI cannot quietly rewrite Cargo.lock.
    $build = Invoke-External -FilePath $cargo -TimeoutSec 600 `
        -WorkingDirectory $RepoRoot `
        -ArgumentList @('build', '--locked', '--quiet')
    if ($build.ExitCode -ne 0) {
        Write-Host ($build.StdOut + $build.StdErr)
        Fail "cargo build failed (exit=$($build.ExitCode))"
    }
}

# Locate the built binary. CARGO_TARGET_DIR may be set by the caller.
$exeSuffix = if (Test-IsWindows) { '.exe' } else { '' }
$targetDir = $env:CARGO_TARGET_DIR
if (-not $targetDir) { $targetDir = Join-Path $RepoRoot 'target' }
$bin = Join-Path $targetDir "debug/gitgit$exeSuffix"
if (-not (Test-Path $bin)) {
    Fail "binary not found at $bin"
}

# `[FACT]` When the caller says **do not build** ✓ ⇒ this script is
# about to test a binary it did **not** make ✓ ⇒ ⇒ so it has to know
# **which** binary that is ✓ ⇒ ⇒ and whether it is **this** source ✓.
#
# `[INFERENCE]` Without this check ✓ ⇒ a stale binary is tested ✓ ⇒ ⇒
# the gate goes **red for the wrong reason** ✓ ⇒ ⇒ or, worse, **green
# for the wrong reason** ✓ ⇒ ⇒ ⇒ and both look exactly like a real
# result ✓ ⇒ ⇒ ⇒ so it is refused **loudly** here ✓.
#
# `[FACT]` Measured 2026-12-03 ✓ ⇒ the ST tier sets `CARGO_TARGET_DIR`
# to the per-worktree `target-regression/` ✓ ⇒ ⇒ and that directory
# holds whatever the **last** build put there ✓ ⇒ ⇒ ⇒ so a run with
# `-SkipBuild` after a rebuild elsewhere tests the **older** build ✓ ⇒
# ⇒ and the symptom is a push that fails in a way the current source
# cannot produce ✓ ⇒ ⇒ ⇒ which is how this was found ✓.
#
# `[FACT]` The rule is the one `Resolve-Binary` already applies for the
# IT tier ✓ ⇒ newer than the newest file under `src/` ✓ ⇒ plus the two
# manifests ✓ ⇒ ⇒ and it is applied **only** under `-SkipBuild` ✓ ⇒
# because otherwise the build above has just made it ✓ ⇒ ⇒ and a
# no-op rebuild must not be mistaken for a stale binary ✓.
if ($SkipBuild) {
    $srcDir = Join-Path $RepoRoot 'src'
    $newest = @()
    if (Test-Path $srcDir) {
        $newest = @(Get-ChildItem -Path $srcDir -Recurse -File -Include '*.rs' -ErrorAction SilentlyContinue)
    }
    foreach ($manifest in @('Cargo.toml', 'Cargo.lock')) {
        $p = Join-Path $RepoRoot $manifest
        if (Test-Path $p) { $newest += (Get-Item $p) }
    }
    $newestSrcTime = ($newest | Measure-Object -Property LastWriteTime -Maximum).Maximum
    $binTime = (Get-Item $bin).LastWriteTime
    if ($newestSrcTime -and ($binTime -lt $newestSrcTime)) {
        Fail ("the binary at {0} is older than the newest source file ({1:o}) - it is a stale build - rebuild it, or drop -SkipBuild" -f $bin, $newestSrcTime)
    }
}

# 2. Reset repos dir under a dedicated scratch ----------------------------
$reposDir = Join-Path $TmpRoot 'repos'
New-Item -ItemType Directory -Path $reposDir -Force | Out-Null

# 3. Start server --------------------------------------------------------
Write-Status "starting server on $Bind (log: $LogFile)"
# `[FACT]` The credential reaches the server through the environment,
# which `Start-Process` snapshots at spawn time. It is set immediately
# before the spawn and the previous value restored immediately after, so
# it does not leak into the `git` invocations later in this script -- a
# stray GITGIT_ADMIN_PASS in the caller's shell is exactly the kind of
# thing that makes a test pass for the wrong reason. The *previous* value
# is saved rather than just its presence: restoring "was set" by writing
# back the new value would silently re-point the caller's shell at a
# password only this test knew.
$prevAdminPass = $env:GITGIT_ADMIN_PASS
$prevAdminUser = $env:GITGIT_ADMIN_USER
$env:GITGIT_ADMIN_PASS = $AdminPass
$env:GITGIT_ADMIN_USER = $AdminUser
try {
    $ServerProc = Start-Process -FilePath $bin `
        -ArgumentList @('serve', '--bind', $Bind, '--repos-dir', $reposDir) `
        -PassThru `
        -NoNewWindow `
        -RedirectStandardOutput $LogFile `
        -RedirectStandardError "$LogFile.err"
}
finally {
    if ($null -eq $prevAdminPass) { Remove-Item Env:GITGIT_ADMIN_PASS -ErrorAction SilentlyContinue }
    else { $env:GITGIT_ADMIN_PASS = $prevAdminPass }
    if ($null -eq $prevAdminUser) { Remove-Item Env:GITGIT_ADMIN_USER -ErrorAction SilentlyContinue }
    else { $env:GITGIT_ADMIN_USER = $prevAdminUser }
}

# The credential as git sees it in a URL. A new repository is private
# (ADR-0031), so the clones and the pushes below both authenticate with it.
$Credential = '{0}:{1}' -f $AdminUser, $AdminPass

# 4. init-repo via the CLI, on the repos directory the server is using.
Write-Status "gitgit init-repo $RepoName"
$initOut = & $bin init-repo $RepoName --repos-dir $reposDir 2>&1
if ($LASTEXITCODE -ne 0) { Fail "init-repo failed: $($initOut -join "`n")" }
if (-not (Test-Path (Join-Path $reposDir "$RepoName.git/HEAD"))) {
    Fail "bare repo HEAD not found at $reposDir/$RepoName.git/HEAD"
}

# 5. Wait until the liveness probe responds 200. It is the one route that
#    needs no credential; /info/refs answers 401 for a private repository.
$probeUrl = "http://$Bind/api/health"
Write-Status "waiting for $probeUrl"
$ready = Wait-HttpReady -Url $probeUrl -MaxAttempts 50 -DelayMs 200
if (-not $ready) {
    if (Test-Path $LogFile) { Get-Content $LogFile | Select-Object -Last 20 }
    Fail "server did not become ready in time"
}
Write-Status "server ready"

# `[FACT]` The **server** says which upload-pack it uses ✓ ⇒ read it
# from the server's **own log** ✓ ⇒ not from this script's assumption ✓
# ⇒ and print it ✓ ⇒ so the tier can assert on what the server said ✓
# ⇒ a run that was on the wrong path is **red** ✓ ⇒ and not silently
# green ✓.
#
# `[FACT]` The server's log carries **ANSI colour codes** ✓ ⇒ the text
# `mode=` is split by them ✓ ⇒ they have to come off before the line can
# be matched ✓.
$serverLog = if (Test-Path $LogFile) { Get-Content -Raw $LogFile } else { '' }
$plain = [regex]::Replace($serverLog, "$([char]27)\[[0-9;]*[A-Za-z]", '')
$uploadPackMode = if ($plain -match 'the fetch path mode="?ours"?') {
    'ours'
} elseif ($plain -match 'the fetch path mode="?git"?') {
    'git'
} else {
    'unknown'
}
Write-Status "upload-pack mode: $uploadPackMode"

# The **push** path ✓ ⇒ the same way ✓ ⇒ the server's own statement ✓.
$receivePackMode = if ($plain -match 'the push path mode="?ours"?') {
    'ours'
} elseif ($plain -match 'the push path mode="?git"?') {
    'git'
} else {
    'unknown'
}
Write-Status "receive-pack mode: $receivePackMode"

# 6. First clone --------------------------------------------------------
$cloneDir = Join-Path $TmpRoot 'clone1'
Write-Status "git clone (first)"
# Embed Basic auth in the URL so `git push` later can authenticate.
Invoke-Git clone "http://$Credential@$Bind/repos/$RepoName.git" $cloneDir | ForEach-Object { Write-Status "  $_" }
if ($LASTEXITCODE -ne 0) { Fail "first clone failed" }

Push-Location $cloneDir
try {
    $defaultBranch = (Invoke-Git symbolic-ref --short HEAD 2>$null) ; if (-not $defaultBranch) { $defaultBranch = 'main' }
    Write-Status "default branch = $defaultBranch"

    Write-Status "create + commit hello.txt on $defaultBranch"
    'hello from gitgit MVP' | Set-Content -NoNewline -Encoding ascii hello.txt
    Invoke-Git config user.email "smoke@gitgit.local" | Out-Null
    Invoke-Git config user.name  "gitgit smoke"        | Out-Null
    Invoke-Git add hello.txt | ForEach-Object { Write-Status "  $_" }
    Invoke-Git commit -m "initial commit on $defaultBranch" | ForEach-Object { Write-Status "  $_" }
    if ($LASTEXITCODE -ne 0) { Fail "commit failed" }

    Write-Status "git push -u origin $defaultBranch"
    Invoke-Git push -u origin $defaultBranch | ForEach-Object { Write-Status "  $_" }
    if ($LASTEXITCODE -ne 0) { Fail "push to $defaultBranch failed" }

    # Feature branch -----------------------------------------------------
    Write-Status "git checkout -b feature"
    Invoke-Git checkout -b feature | ForEach-Object { Write-Status "  $_" }
    if ($LASTEXITCODE -ne 0) { Fail "checkout -b feature failed" }

    'feature branch content' | Set-Content -NoNewline -Encoding ascii feature.txt
    Invoke-Git add feature.txt | ForEach-Object { Write-Status "  $_" }
    Invoke-Git commit -m "feature branch commit" | ForEach-Object { Write-Status "  $_" }
    if ($LASTEXITCODE -ne 0) { Fail "feature commit failed" }

    Write-Status "git push -u origin feature"
    Invoke-Git push -u origin feature | ForEach-Object { Write-Status "  $_" }
    if ($LASTEXITCODE -ne 0) { Fail "push feature failed" }

    # ── Server-side object check ──────────────────────────────────────────
    # The ref on the server is NOT evidence that the server holds the
    # commit. `git rev-parse --verify <ref>` answers with the sha a ref
    # points at WHETHER OR NOT the repository has that object, so a push
    # that reported success but left the object behind would satisfy a
    # ref-only check -- exactly the failure mode
    # scripts/verify-gitremote-e2e.ps1 exists for.
    #
    # `git cat-file -t <sha>` answers `commit` only when the object is
    # really in the server's object store. The milestone phrase below is
    # printed ONLY then: printing it unconditionally would be the very
    # defect this check removes.
    $bareRepo = Join-Path $reposDir "$RepoName.git"
    Write-Status "checking the server repo for the pushed commit object"
    $featureSha = ''
    $refOut = @(Invoke-Git -C $bareRepo rev-parse --verify refs/heads/feature)
    $refExit = $LASTEXITCODE
    if ($refExit -eq 0) {
        foreach ($line in $refOut) {
            $trimmed = ([string]$line).Trim()
            # 40 hex = SHA-1, 64 hex = SHA-256.
            if ($trimmed -match '^[0-9a-f]{40}$' -or $trimmed -match '^[0-9a-f]{64}$') {
                $featureSha = $trimmed
                break
            }
        }
    }
    $objectType = ''
    if ($featureSha) {
        $typeOut = @(Invoke-Git -C $bareRepo cat-file -t $featureSha)
        if ($LASTEXITCODE -eq 0) {
            foreach ($line in $typeOut) {
                $trimmed = ([string]$line).Trim()
                if ($trimmed) { $objectType = $trimmed; break }
            }
        }
    }
    if ($objectType -eq 'commit') {
        Write-Status "server repo holds the pushed commit object ($featureSha)"
    }
    else {
        Write-Status "server repo does NOT hold the pushed commit object (refExit=$refExit sha='$featureSha' type='$objectType')"
    }
}
finally {
    Pop-Location
}

# 7. Second clone + merge -----------------------------------------------
$cloneDir2 = Join-Path $TmpRoot 'clone2'
Write-Status "git clone (second) for merge verification"
Invoke-Git clone "http://$Credential@$Bind/repos/$RepoName.git" $cloneDir2 | ForEach-Object { Write-Status "  $_" }
if ($LASTEXITCODE -ne 0) { Fail "second clone failed" }

Push-Location $cloneDir2
try {
    $defaultBranch = (Invoke-Git symbolic-ref --short HEAD 2>$null) ; if (-not $defaultBranch) { $defaultBranch = 'main' }
    Write-Status "fetch + merge origin/feature into $defaultBranch"
    Invoke-Git config user.email "smoke@gitgit.local" | Out-Null
    Invoke-Git config user.name  "gitgit smoke"        | Out-Null
    Invoke-Git fetch origin | ForEach-Object { Write-Status "  $_" }
    Invoke-Git merge --no-ff origin/feature -m "merge feature into $defaultBranch" | ForEach-Object { Write-Status "  $_" }
    if ($LASTEXITCODE -ne 0) { Fail "merge failed" }

    # Verify file content.
    if (-not (Test-Path 'feature.txt')) {
        Fail "feature.txt missing after merge"
    }
    $content = Get-Content -Raw feature.txt
    if ($content -ne 'feature branch content') {
        Fail "feature.txt content mismatch: '$content'"
    }

    # Verify the merge commit exists in the log.
    $log = (Invoke-Git log --oneline -n 5) -join "`n"
    if (-not ($log -match 'merge feature')) {
        Write-Host $log
        Fail "merge commit not found in log"
    }
    Write-Status "merge commit verified in log"
}
finally {
    Pop-Location
}

# 8. Auth enforcement ----------------------------------------------------
$port = $Bind.Split(':')[1]
$anonUrl = "http://127.0.0.1:$port/repos/$RepoName.git"
$tmpdir = Join-Path $TmpRoot 'clone-anon'
# git must fail rather than wait for someone to type a password.
$env:GIT_TERMINAL_PROMPT = '0'

Write-Status "negative auth: clone of a private repository without creds must fail"
Invoke-Git -c credential.helper= clone $anonUrl $tmpdir 2>&1 | ForEach-Object { Write-Status "  clone-output: $_" }
if ($LASTEXITCODE -eq 0) { Fail "an anonymous clone of a private repository succeeded" }
Write-Status "  anonymous clone of the private repository failed"

$visOut = & $bin access visibility $RepoName public --repos-dir $reposDir 2>&1
if ($LASTEXITCODE -ne 0) { Fail "access visibility failed: $($visOut -join "`n")" }
Invoke-Git -c credential.helper= clone $anonUrl $tmpdir 2>&1 | Out-Null
if ($LASTEXITCODE -ne 0) { Fail "an anonymous clone of a public repository failed" }
Write-Status "  anonymous clone of the public repository succeeded"

Write-Status "negative auth: push without creds must fail"
Push-Location $tmpdir
try {
    Invoke-Git config user.email "anon@gitgit.local" | Out-Null
    Invoke-Git config user.name  "anon"               | Out-Null
    'unauth' | Set-Content -NoNewline -Encoding ascii unauth.txt
    Invoke-Git add unauth.txt | Out-Null
    Invoke-Git commit -m "unauth attempt" 2>&1 | Out-Null
    # `-c credential.helper=` explicitly disables every helper (including
    # the system one at `C:\Program Files\Git\etc\gitconfig`). Without
    # this, Git for Windows' `manager` helper would silently fulfill a
    # password and make this test spuriously pass.
    $pushOut = Invoke-Git -c credential.helper= push -u origin $defaultBranch 2>&1
    $pushExit = $LASTEXITCODE
    $pushOut | ForEach-Object { Write-Status "  push-output: $_" }
    if ($pushExit -eq 0) {
        # The push SUCCEEDED. Nothing here shows the server rejected
        # anything, so this must not turn into a green milestone. The old
        # code did exactly that: a *successful* anonymous push was
        # accepted as "rejected" whenever the SERVER's log happened to
        # contain 401 / Unauthorized / authentication required -- and the
        # server's log is shared by every request in the run (the
        # authenticated pushes, the clones, the fetch), so an unrelated
        # line could mint a green. The word "unauthenticated" also only
        # ever reached the ST tier through Fail(), which writes to
        # stderr, and the tier reads stdout only.
        Fail "unauthenticated push unexpectedly succeeded (exit=0): the server accepted an anonymous push"
    }
    # The evidence is the push's own exit code: it is non-zero, so the
    # push really was rejected. Whether the rejection was an auth
    # CHALLENGE or the push failed for some other reason is reported as
    # observed and never claimed -- the printed phrase states the exit
    # code and says plainly whether the push's own output mentions a
    # challenge.
    $pushText = (($pushOut | ForEach-Object { [string]$_ }) -join "`n")
    if ($pushText -match 'HTTP 401|401 Unauthorized|Authentication failed|could not read Username|terminal prompts disabled|Access denied') {
        Write-Status "  unauthenticated push failed (exit=$pushExit, push output mentions an auth challenge)"
    }
    else {
        Write-Status "  unauthenticated push failed (exit=$pushExit, push output shows no auth challenge: failure reason not identified)"
    }
}
finally {
    Pop-Location
}

# 8b. A user's token: works, then stops working when it is revoked --------
Write-Status "token auth: a developer pushes, and a revoked token does not"
foreach ($cliArgs in @(
        @('user', 'add', 'smoke-dev'),
        @('access', 'grant', $RepoName, 'smoke-dev', 'developer'))) {
    $cliOut = & $bin @cliArgs --repos-dir $reposDir 2>&1
    if ($LASTEXITCODE -ne 0) { Fail "gitgit $($cliArgs -join ' ') failed: $($cliOut -join "`n")" }
}
$userToken = (& $bin token create smoke-dev smoke --scopes write_repository,api --repos-dir $reposDir | Select-Object -Last 1).Trim()
if ($LASTEXITCODE -ne 0 -or -not $userToken) { Fail "token create failed" }
$tokenUrl = "http://smoke-dev:$userToken@127.0.0.1:$port/repos/$RepoName.git"
Push-Location $tmpdir
try {
    Invoke-Git -c credential.helper= push $tokenUrl "HEAD:refs/heads/by-token" 2>&1 | Out-Null
    if ($LASTEXITCODE -ne 0) { Fail "a push with a developer's token failed" }
    Write-Status "  push with the token succeeded"

    # The default branch of a new repository is protected (ADR-0032).
    $refusal = (Invoke-Git -c credential.helper= push $tokenUrl "HEAD:refs/heads/$defaultBranch" 2>&1) -join "`n"
    if ($LASTEXITCODE -eq 0) { Fail "a developer pushed to the protected branch" }
    if ($refusal -notmatch 'protected branch') { Fail "the refusal does not say why: $refusal" }
    Write-Status "  push to the protected branch was refused"
    # An administrator may push there, but nobody rewrites it.
    $adminUrl = "http://$Credential@127.0.0.1:$port/repos/$RepoName.git"
    $old = (Invoke-Git -C $bareRepo rev-parse "refs/heads/$defaultBranch").Trim()
    Invoke-Git checkout -q --orphan rewritten | Out-Null
    Invoke-Git commit -q -m 'another history' | Out-Null
    $refusal = (Invoke-Git -c credential.helper= push --force $adminUrl "HEAD:refs/heads/$defaultBranch" 2>&1) -join "`n"
    if ($LASTEXITCODE -eq 0) { Fail "the protected branch was force-pushed" }
    if ($refusal -notmatch 'force-pushed') { Fail "the refusal does not say why: $refusal" }
    if ((Invoke-Git -C $bareRepo rev-parse "refs/heads/$defaultBranch").Trim() -ne $old) { Fail "a refused push moved the branch" }
    Write-Status "  force push to the protected branch was refused"

    function Invoke-Api([string]$Login, [string]$Method, [string]$Path, $Body) {
        $basic = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($Login))
        Invoke-RestMethod -Method $Method -Uri "http://127.0.0.1:$port/api/repos/$RepoName$Path" `
            -Headers @{ authorization = "Basic $basic" } -ContentType 'application/json' `
            -Body ($Body | ConvertTo-Json -Depth 9)
    }
    $mr = Invoke-Api "smoke-dev:$userToken" Post '/merge_requests' @{
        title = 'smoke'; source_branch = 'by-token'; target_branch = $defaultBranch }
    if (-not $mr.mergeable) { Fail "the merge request cannot be merged: $($mr.checks | ConvertTo-Json -Compress)" }
    if ($mr.can.merge) { Fail "a developer may merge into the protected branch" }
    $mr = Invoke-Api $Credential Post "/merge_requests/$($mr.iid)/merge" @{ head_sha = $mr.head_sha }
    $tip = (Invoke-Git -C $bareRepo rev-parse "refs/heads/$defaultBranch").Trim()
    if ($mr.state -ne 'merged' -or $mr.merged.sha -ne $tip) { Fail "the merge request did not move the branch" }
    Invoke-Git -C $bareRepo merge-base --is-ancestor $mr.head_sha $tip | Out-Null
    if ($LASTEXITCODE -ne 0) { Fail "the merged branch lacks the source commit" }
    Write-Status "  merge request !$($mr.iid) was merged into the protected branch"

    & $bin token revoke smoke-dev smoke --repos-dir $reposDir | Out-Null
    if ($LASTEXITCODE -ne 0) { Fail "token revoke failed" }
    Invoke-Git -c credential.helper= push $tokenUrl "HEAD:refs/heads/after-revoke" 2>&1 | Out-Null
    if ($LASTEXITCODE -eq 0) { Fail "a push with a revoked token succeeded" }
    Write-Status "  push with the revoked token failed"
}
finally {
    Pop-Location
}

# 9. Tear down -----------------------------------------------------------
if ($ServerProc -and -not $ServerProc.HasExited) {
    Write-Status "stopping server (pid=$($ServerProc.Id))"
    Stop-Process -Id $ServerProc.Id -Force -ErrorAction SilentlyContinue
    $ServerProc.WaitForExit(5000) | Out-Null
}

Remove-ScratchRoot $TmpRoot
if (Test-Path "$LogFile.err") {
    if ((Get-Item "$LogFile.err").Length -gt 0) {
        Write-Status "server stderr (informational):"
        Get-Content "$LogFile.err" | Select-Object -Last 20 | ForEach-Object { Write-Status "  $_" }
    }
    Remove-Item -Force "$LogFile.err" -ErrorAction SilentlyContinue
}

Write-Host ""
Write-Host "========================================" -ForegroundColor Green
Write-Host "  gitgit MVP smoke test: PASS" -ForegroundColor Green
Write-Host "========================================" -ForegroundColor Green
exit 0
