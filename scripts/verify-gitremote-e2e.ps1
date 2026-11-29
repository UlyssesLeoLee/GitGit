# End-to-end check of `gitremote add` / `ls` / `sync` against real git repos.
#
# V0 task T8. The store is a local JSON file (ADR-0022 §2.1 forbids taking a
# sqlx / PG dependency into this crate), so nothing here is mocked: this
# builds three real git repositories and drives the actual binary.
#
# What it proves:
#   * `add` writes a registry entry that survives a fresh process
#   * `ls` renders it
#   * `rm` removes it
#   * `sync` really moves commits between two bare repos: the
#     remote-tracking ref is created, the commit OBJECT arrives with it,
#     the managed repository SERVES it (the branch exists, HEAD resolves
#     to it, and a clone of it carries it), and the repository is still
#     self-consistent afterwards (`git fsck`)
#   * a URL containing shell metacharacters is stored but never executed
#
# Run: pwsh -NoProfile -File scripts/verify-gitremote-e2e.ps1

$ErrorActionPreference = 'Stop'

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
. (Join-Path $PSScriptRoot 'lib/regression-common.ps1')

$exeName = if (Test-IsWindows) { 'gitgit.exe' } else { 'gitgit' }
$candidates = @(
    $(if ($env:CARGO_TARGET_DIR) { Join-Path $env:CARGO_TARGET_DIR "debug/$exeName" })
    (Join-Path $repoRoot "target-regression/debug/$exeName")
    (Join-Path $repoRoot "target/debug/$exeName")
) | Where-Object { $_ }
$bin = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $bin) {
    throw "gitgit binary not found. Looked in:`n  " + ($candidates -join "`n  ") + "`nRun 'cargo build --bins' first."
}
# Resolve it to an absolute path. The script changes directory later (the
# injection case pins the child's working directory), and a relative $bin -
# which is what a relative CARGO_TARGET_DIR yields - would then be resolved
# against the wrong directory, and the script would fail for a reason that
# has nothing to do with what it is checking.
$bin = (Resolve-Path -LiteralPath $bin).Path

$failures = @()
function Add-Failure($m) { $script:failures += $m }
function Check($cond, $what) { if (-not $cond) { Add-Failure $what } }

$work = Join-Path (Get-ScratchTempRoot) ('gitgit-gitremote-e2e-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $work -Force | Out-Null

# Isolate git from the developer's global config.
$env:GIT_CONFIG_GLOBAL = Join-Path $work 'gitconfig'
$env:GIT_CONFIG_NOSYSTEM = '1'
$env:GIT_AUTHOR_NAME = 'e2e'; $env:GIT_AUTHOR_EMAIL = 'e2e@example.invalid'
$env:GIT_COMMITTER_NAME = 'e2e'; $env:GIT_COMMITTER_EMAIL = 'e2e@example.invalid'

function Invoke-Git([string]$dir, [string[]]$gitArgs) {
    Push-Location $dir
    try {
        $out = & git @gitArgs 2>&1
        if ($LASTEXITCODE -ne 0) {
            throw ("git {0} failed in {1}:" + "`n" + ($out -join "`n")) -f ($gitArgs -join ' '), $dir
        }
        return ($out -join "`n")
    } finally { Pop-Location }
}

function Try-Git([string]$dir, [string[]]$gitArgs) {
    # For probes where a non-zero exit is a legitimate answer, e.g.
    # `rev-parse --verify --quiet` on a ref that may not exist. Throwing
    # there would turn "the ref is absent" into a harness crash.
    Push-Location $dir
    try {
        $out = & git @gitArgs 2>&1
        if ($LASTEXITCODE -ne 0) { return $null }
        return ($out -join "`n")
    } finally { Pop-Location }
}

# ── Fixtures: a bare "server" repo, a bare "upstream", and a work clone ────
$serverDir  = Join-Path $work 'server.git'
$upstream   = Join-Path $work 'upstream.git'
$reposDir   = Join-Path $work 'repos'
$stateDir   = Join-Path $work 'state'

Invoke-Git $work @('init', '--bare', '-q', $serverDir) | Out-Null
Invoke-Git $work @('init', '--bare', '-q', $upstream)  | Out-Null
Invoke-Git $work @('init', '-q', (Join-Path $work 'clone')) | Out-Null
$clone = Join-Path $work 'clone'

Set-Content -Path (Join-Path $clone 'a.txt') -Value 'one' -NoNewline
Invoke-Git $clone @('add', '.') | Out-Null
Invoke-Git $clone @('commit', '-q', '-m', 'first') | Out-Null
Invoke-Git $clone @('branch', '-M', 'main') | Out-Null
Invoke-Git $clone @('push', '-q', $upstream, 'refs/heads/main:refs/heads/main') | Out-Null

# The remote name must match the repo name so the default --repo
# resolution (repos_dir/<name>.git) is what gets exercised.
New-Item -ItemType Directory -Path $reposDir -Force | Out-Null
Copy-Item -Recurse -Path $serverDir -Destination (Join-Path $reposDir 'demo.git')
# `git init --bare` leaves HEAD on whatever the local default is (master on
# this box, main elsewhere). Point it at main so the default-branch
# resolution in `sync` lines up with the fixture instead of failing on a
# branch the upstream does not have.
Invoke-Git (Join-Path $reposDir 'demo.git') @('symbolic-ref', 'HEAD', 'refs/heads/main') | Out-Null

$env:GITGIT_VAULT_FILE_ROOT = Join-Path $stateDir 'vault'
# Pass the flag as well as the env var: the flag is what the binary is
# documented to honour, and asserting the registry lands in a temp dir
# must not depend on env-var plumbing.
$commonArgs = @('--repos-dir', $reposDir, '--vault-file-root', $env:GITGIT_VAULT_FILE_ROOT)

Write-Host '── gitremote add / ls / rm / sync against real git repos ──'

# ── add ────────────────────────────────────────────────────────────────────
$addOut = (& $bin gitremote @commonArgs add demo $upstream 2>&1) -join ' '
Check ($LASTEXITCODE -eq 0) "gitremote add exited non-zero: $addOut"
Check ($addOut -match 'added') "add did not report 'added': $addOut"

# ── ls, in a fresh process, proving the registry is on disk ───────────────
$lsOut = (& $bin gitremote @commonArgs ls 2>&1) -join ' '
Check ($LASTEXITCODE -eq 0) "gitremote ls exited non-zero: $lsOut"
Check ($lsOut -match 'demo') "ls does not show the remote: $lsOut"
Check ($lsOut -match [regex]::Escape($upstream)) "ls does not show the URL: $lsOut"

# The registry must sit where the docs say, and be valid JSON.
$registry = Join-Path $stateDir 'remotes.json'
Check (Test-Path $registry) "registry not written to $registry"
if (Test-Path $registry) {
    try {
        $doc = Get-Content -Raw $registry | ConvertFrom-Json
        Check ($doc.remotes.Count -eq 1) "expected 1 remote, got $($doc.remotes.Count)"
        Check ($doc.remotes[0].url -eq $upstream) "registry URL mismatch"
    } catch {
        Add-Failure "registry is not valid JSON: $($_.Exception.Message)"
    }
}

# ── sync: must actually move the commit into the server repo ──────────────
$serverRepo = Join-Path $reposDir 'demo.git'
$syncOut = (& $bin gitremote @commonArgs sync demo 2>&1) -join ' '
Check ($LASTEXITCODE -eq 0) "gitremote sync exited non-zero: $syncOut"
$tracked = Try-Git $serverRepo @('rev-parse', '--verify', '--quiet', 'refs/remotes/demo/main')
Check ($null -ne $tracked) "sync did not create the remote-tracking ref (output: $syncOut)"

$localSha = (Invoke-Git $clone @('rev-parse', 'refs/heads/main')).Trim()
Check ($tracked -ne $null -and $tracked.Trim() -eq $localSha) "tracked ref does not match local $localSha"

# The **commit** must have moved, not just the ref that names it.
#
# `rev-parse --verify` answers with the sha a ref points at whether or not
# the repository holds that object - so a ref naming a commit the
# repository does not have satisfies every assertion above, and the
# repository is then broken for anything that reads it.
$objectType = Try-Git $serverRepo @('cat-file', '-t', $localSha)
Check ($objectType -eq 'commit') "the synced commit object is not in the server repo (git cat-file -t says '$objectType')"

# And the repository must still be self-consistent: `git fsck` fails when a
# ref names an object the repository does not have. `--connectivity-only`
# keeps it to that one question - the fixture's own unborn HEAD is a
# notice, not an error, and must not turn this check red.
$fsckOut = & git -C $serverRepo fsck --connectivity-only --no-progress 2>&1
$fsckCode = $LASTEXITCODE
Check ($fsckCode -eq 0) "the server repo is not self-consistent after the sync (git fsck exit $fsckCode): $($fsckOut -join ' ')"

# The managed repository must **serve** what it synced. A repository that
# holds the objects but names no branch serves nothing: its HEAD dangles
# and `git clone` of it comes back EMPTY.
$branchSha = Try-Git $serverRepo @('rev-parse', '--verify', '--quiet', 'refs/heads/main')
Check ($null -ne $branchSha) "the sync did not create the branch the managed repository works on"
$headSha = Try-Git $serverRepo @('rev-parse', '--verify', '--quiet', 'HEAD')
Check ($null -ne $headSha -and $headSha.Trim() -eq $localSha) "the managed repository's HEAD does not resolve to the synced commit"
$probe = Join-Path $work 'clone-of-managed'
$cloneOut = & git clone -q $serverRepo $probe 2>&1
$cloneCode = $LASTEXITCODE
Check ($cloneCode -eq 0) "a clone of the managed repository failed: $($cloneOut -join ' ')"
if ($cloneCode -eq 0) {
    $probeHead = Try-Git $probe @('rev-parse', '--verify', '--quiet', 'HEAD')
    Check ($null -ne $probeHead -and $probeHead.Trim() -eq $localSha) "a clone of the managed repository does not carry the synced commit"
}

# A second sync has nothing to do and must say so rather than re-push.
$sync2 = (& $bin gitremote @commonArgs sync demo 2>&1) -join ' '
Check ($LASTEXITCODE -eq 0) "second sync exited non-zero: $sync2"
Check ($sync2 -match 'up-to-date') "the second sync did not report that there was nothing to do: $sync2"

# ── a URL that looks like a shell injection must never be executed ───────
# Two distinct cases, because they exercise different code paths.
#
#  1. Whitespace in a URL: rejected up front by validate_url. A space
#     would be split by argv handling and could silently target the wrong
#     repository, so refusing beats storing it.
#
# The child process inherits the caller's working directory, and a shell
# that WAS handed the URL would drop its marker file right there. So the
# directory the child runs in is pinned to $work: the place the checks
# look at is then the place the marker would land, instead of a guess.
$originCwd = (Get-Location).Path
Push-Location -LiteralPath $work
try {
    $spaced = 'https://example.invalid/r.git; touch spaced-pwned.txt'
    $spacedOut = (& $bin gitremote @commonArgs add spaced $spaced 2>&1) -join ' '
    Check ($LASTEXITCODE -ne 0) "a URL containing a space should be rejected, got: $spacedOut"

    #  2. Shell metacharacters with no whitespace: accepted and stored
    #     verbatim, because it is otherwise a legal git URL, but never handed
    #     to a shell. Single-quoted so PowerShell does not expand $( ) itself.
    #     $(id>.pwned2) contains no whitespace, which is what lets it past
    #     validate_url.
    $hostile = 'https://example.invalid/$(id>.pwned2).git'
    $badAdd = (& $bin gitremote @commonArgs add hostile $hostile 2>&1) -join ' '
    Check ($LASTEXITCODE -eq 0) "a metacharacter URL should be stored verbatim, got: $badAdd"
    $badSync = (& $bin gitremote @commonArgs sync hostile 2>&1) -join ' '
} finally {
    Pop-Location
}
# The markers must be nowhere the child could have dropped them: the
# directory it ran in, the vault root it was pointed at, and the directory
# this script was started from.
#
# `[FACT]` The metacharacter marker's name is `.pwned2` ✓, with the leading
# dot ✓: the URL's redirect target is `id>.pwned2` ✓, and a shell parses
# that as the command `id` redirected into the file `.pwned2` ✓. Checking
# `pwned2` without the dot would pass **after** the injection had
# happened ✓, which is the whole point of the assertion ✓.
foreach ($markerDir in @($work, $stateDir, $originCwd)) {
    Check (-not (Test-Path (Join-Path $markerDir 'spaced-pwned.txt'))) "a spaced URL was executed as a shell command (marker in $markerDir)"
    Check (-not (Test-Path (Join-Path $markerDir '.pwned2'))) "a URL was executed as a shell command (marker in $markerDir)"
    Check (-not (Test-Path (Join-Path $markerDir 'pwned2'))) "a URL was executed as a shell command (marker in $markerDir)"
}

# ── rm ────────────────────────────────────────────────────────────────────
$rmOut = (& $bin gitremote @commonArgs rm hostile 2>&1) -join ' '
Check ($LASTEXITCODE -eq 0) "gitremote rm exited non-zero: $rmOut"
$rmOut2 = (& $bin gitremote @commonArgs rm spaced 2>&1) -join ' '
$lsAfter = (& $bin gitremote @commonArgs ls 2>&1) -join ' '
Check ($lsAfter -notmatch 'hostile') "rm did not remove the entry: $lsAfter"
# The other remotes must survive: an `rm` that emptied the registry would
# satisfy the line above and every other assertion in this script.
Check ($lsAfter -match 'demo') "rm took the other remotes with it: $lsAfter"
Check ($lsAfter -match [regex]::Escape($upstream)) "rm took the other remote's URL with it: $lsAfter"

# ── error paths ───────────────────────────────────────────────────────────
$missing = (& $bin gitremote @commonArgs sync nosuch 2>&1) -join ' '
Check ($LASTEXITCODE -ne 0) 'syncing an unknown remote should fail'
Check ($missing -match 'nosuch') "unknown-remote error is not actionable: $missing"

Write-Host ("  sync output  : {0}" -f $syncOut.Trim())
Write-Host ("  ls output    : {0}" -f $lsOut.Trim())
Write-Host ("  registry     : {0}" -f $registry)

if ($failures.Count -gt 0) {
    Write-Host ''
    foreach ($f in $failures) { Write-Host ("  FAIL: {0}" -f $f) -ForegroundColor Red }
    exit 1
}
Write-Host '  PASS: add/ls/rm persisted, sync moved real commits, hostile URL was not executed' -ForegroundColor Green
exit 0
