#requires -Version 7
<#
.SYNOPSIS
    Prove that the end-to-end gates still BITE.

.DESCRIPTION
    `[FACT]` A gate that has never been shown a failing input is not known
    to work. Four of this repository's end-to-end gates had at least one
    assertion that was green **for the wrong reason** - an assertion that
    could not fail, or one that measured the wrong thing:

      * `gitai`   - "the body carries [REDACTED]" is satisfied by the
        system prompt's own boilerplate, so it was green even when not one
        secret had been redacted.
      * `gitremote` - "the ref points at the right sha" is answered by
        `git rev-parse --verify` whether or not the repository holds that
        object, so a ref without its commit was green.
      * `s3-vault` - "the listing has a line for openai" is satisfied by a
        listing that also carries the vault's own internal objects.
      * `cloud`   - "the blob is still there after the undo" was measured
        in a directory git no longer recognised as a repository, so it was
        green because the check itself could not run.

    `[FACT]` Those four were found by **mutating the thing the gate claims
    to check** and requiring the gate to go red **for that reason**. The
    proofs live in `.github/CI.md` as a table. `[FACT]` A table of results
    is a record of one afternoon; it does not tell anybody whether the
    gate still bites next month. This script is that table, executable.

    For every mutation it:

      1. runs the gate **before** the mutation and requires it to be
         GREEN - a gate that was already red proves nothing;
      2. edits one file (product source or gate fixture);
      3. runs the gate again and requires it to be RED **and** to name the
         specific assertions that are expected to go red - a gate that is
         red for a different reason is a failure, not a pass;
      4. restores the file **byte for byte** and verifies the SHA-256 of
         the restored bytes against the SHA-256 taken before the mutation.

    `[FACT]` The restore is byte-level on purpose. The files it edits are
    checked out with `core.autocrlf` semantics, so a text-mode restore
    would silently rewrite the line endings of the working tree - and a
    restored tree that is not byte-identical to the one that was mutated
    is not a restored tree.

    `[FACT]` The anchors are matched with `\r?\n` between the lines, so an
    anchor does not depend on whether the file was checked out with CRLF
    or LF. An anchor that only matches one of the two is an anchor that
    "works" on the machine that wrote it and fails on every other one.

    `[FACT]` The mutations run **one at a time**. Two rounds mutating the
    same file at the same time overwrite each other's restore, and the
    tree that is left behind is whichever finished last.

    `[FACT]` There is deliberately **no switch to skip the baseline**. The
    baseline is what makes "the mutation turned it red" mean anything: a
    gate that was already red proves nothing, and a flag that lets the
    load-bearing part of the check be switched off is a footgun wearing a
    convenience's clothes. The baseline costs a few seconds per gate.

    `[FACT]` The run uses **ONE** target directory for everything: the
    cloud gate builds into it (`-TargetDir`), the gates that use the
    binary instead of building it find it there (`CARGO_TARGET_DIR`),
    and the rebuild after a mutation lands there too. Three different
    rules for three different pieces would leave the binary that was
    compiled from the MUTATED source exactly where the next gate looks
    for it.

    `[FACT]` This script is **not** an automatic gate. It edits the
    working tree, so it is a script a person runs on purpose
    (`-List` to see the mutations, no arguments to run them all). The
    automatic gates are the four it drives.

.PARAMETER Only
    Run only the mutations with these ids. Without it, every mutation
    runs.

.PARAMETER List
    List the mutations and exit without running anything.

.PARAMETER ReportPath
    Where to write the JSON report. Defaults to
    `<repo>/target-regression/gate-mutations.json`.

.PARAMETER CheckAnchors
    Check that every mutation's anchor still resolves to exactly one
    place in its target file, and exit. `[PROPOSAL]` A mutation whose
    anchor has stopped resolving is not a mutation that has stopped
    working - it is a mutation that no longer applies, and the two have
    to be told apart before a long run is started.

.EXAMPLE
    pwsh -NoProfile -File scripts/verify-gate-mutations.ps1 -List

.EXAMPLE
    pwsh -NoProfile -File scripts/verify-gate-mutations.ps1 -CheckAnchors

.EXAMPLE
    pwsh -NoProfile -File scripts/verify-gate-mutations.ps1

.EXAMPLE
    pwsh -NoProfile -File scripts/verify-gate-mutations.ps1 -Only gitai-one-fewer-secret
#>

[CmdletBinding()]
param(
    [string[]]$Only = @(),
    [switch]$List,
    [string]$ReportPath,
    [switch]$CheckAnchors
)

$ErrorActionPreference = 'Stop'
# `[FACT]` A native command's stderr must not become a terminating error
# here: the gates write progress to stderr and the harness has to read
# what they said.
$PSNativeCommandUseErrorActionPreference = $false

$script:repoRoot = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path

# ── ONE target directory for the whole run ────────────────────────────────────
# `[FACT]` The cloud gate builds into `<repo>/target-regression` by default
# and takes a `-TargetDir`; the two gates that use the binary instead of
# building it look in `CARGO_TARGET_DIR` first, then `<repo>/target-regression`,
# then `<repo>/target`; and the rebuild after a mutation has to land in
# the directory the gate used.
# `[FACT]` Those are three different rules. If the rebuild goes somewhere
# else from the one the gate built into, the binary that was compiled
# from the MUTATED source stays exactly where the next gate looks for it
# - and the next gate then runs against the mutation instead of against
# the product. So the run picks ONE directory and hands it to everybody:
# the cloud gate through `-TargetDir`, the other gates through
# `CARGO_TARGET_DIR`, and the rebuild through the same environment.
# `[FACT]` The default is the cloud gate's own default,
# `<repo>/target-regression` - which is also where this repository's own
# regression tiers build (they set the same directory on purpose, so
# they do not fight the main `./target` for the cargo package-cache lock).
$script:targetDir = if ($env:CARGO_TARGET_DIR) {
    $env:CARGO_TARGET_DIR
} else {
    Join-Path $script:repoRoot 'target-regression'
}
$env:CARGO_TARGET_DIR = $script:targetDir

# ── the gates ──────────────────────────────────────────────────────────────────
# `[FACT]` The gate scripts are the ones CI runs, with the same shape:
# `pwsh -NoProfile -File scripts/verify-*.ps1`.
$script:gates = [ordered]@{
    'cloud'     = @{ script = 'scripts/verify-cloud-e2e.ps1';    extra = @() }
    's3vault'   = @{ script = 'scripts/verify-s3-vault.ps1';     extra = @('-SkipRustTests') }
    'gitremote' = @{ script = 'scripts/verify-gitremote-e2e.ps1'; extra = @() }
    'gitai'     = @{ script = 'scripts/verify-gitai-e2e.ps1';    extra = @() }
}

# `[FACT]` `-SkipRustTests` drops the two `#[ignore]`d vault round-trip
# tests from the s3-vault gate. `[INFERENCE]` They start their own object
# store and their own server, so they cost minutes and they are not what
# any of the mutations here targets. The gate still says, in its own
# closing line, that they were SKIPPED rather than passed.
#
# `[FACT]` The cloud gate is given `-TargetDir` explicitly when
# `CARGO_TARGET_DIR` is set, because it overrides `CARGO_TARGET_DIR` with
# its own default (`<repo>/target-regression`) and that default is a
# different directory from the one the other two gates build into.

# ── the mutations ──────────────────────────────────────────────────────────────
# `[FACT]` Each entry says: which file to edit, what to do to it, which
# gate must catch it, and WHICH assertions must be the ones that go red.
# The last part is the load-bearing one: "the gate went red" is not the
# claim - "the gate went red *on these assertions*" is.
$script:mutations = @(

    [ordered]@{
        id       = 'cloud-restore-empty-dirs'
        gate     = 'cloud'
        target   = 'src/cloud/backup.rs'
        kind     = 'replace'
        rebuild  = $true
        why      = "the restore must rebuild the directories that hold no file: a bare repository whose damage deleted refs/heads/<branch> has an empty refs/ tree, the archive cannot carry it, and without this loop the restored repository comes back without refs/ at all - a directory git does not recognise as a repository"
        anchor   = @'
    for dir in &meta.directories {
        std::fs::create_dir_all(staging.join(dir))?;
    }
'@
        replace  = ''
        expect   = @(
            'the undo left a repository git operates on',
            'the undo left the blob readable and unchanged'
        )
    }

    [ordered]@{
        id       = 'cloud-safety-snapshot-after-swap'
        gate     = 'cloud'
        target   = 'src/cloud/backup.rs'
        kind     = 'move'
        rebuild  = $true
        why      = "the safety snapshot must be taken BEFORE the repository is replaced: after the swap it photographs the repository that was just written, so the undo restores the good state instead of the damaged one, and a restore with nothing to replace now leaves a snapshot behind"
        from     = @'
    let safety_snapshot = if target.is_dir() {
        Some(take_safety_snapshot(disk, &target_repo, repos_dir, disk_name).await?)
    } else {
        None
    };
'@
        after    = @'
    swap_in(&staging, &target, &retired)?;
'@
        # `[FACT]` Six assertions, not seven. The seventh -
        # `the restore with nothing to replace left no new object on the
        # disk` - is **time-dependent** under this mutation, so it cannot
        # be part of the contract.
        # `[FACT]` The mechanism: the safety snapshot's key is
        # `created_unix` (SECONDS) plus the digest of the content
        # (`src/cloud/backup.rs::safety_snapshot_key`). With the mutation,
        # the undo and the restore-into-nothing snapshot the SAME
        # repository - the good one - so their keys differ only in that
        # second. When the two land in the same second they share a key,
        # the second upload replaces the first, the object count does not
        # grow, and the assertion stays GREEN. Two runs of the same
        # mutation measured 7 red and 6 red.
        # `[INFERENCE]` The assertion itself is fine: in the UNMUTATED
        # product the restore into nothing takes no safety snapshot at
        # all, so the count cannot grow and the assertion is
        # deterministically green. It is the MUTATION's red set that is
        # unstable, so the unstable one is the one left out.
        expect   = @(
            'the undo put the damaged HEAD back',
            'the undo left the branch ref deleted, as the damage had it',
            'the undo put the marker file back',
            'the undo brought the damaged content back',
            'the restore into a missing repository says there was nothing to replace',
            'the restore into a missing repository printed no safety snapshot key'
        )
    }

    [ordered]@{
        id       = 'gitai-one-fewer-secret'
        gate     = 'gitai'
        target   = 'scripts/verify-gitai-e2e.ps1'
        kind     = 'replace'
        rebuild  = $false
        why      = "the redaction check has to COUNT the markers, not merely look for one: the system prompt's own boilerplate contains the literal [REDACTED], so a presence check is green even when not one secret was redacted. Planting one secret fewer must therefore turn the COUNT red while the old presence check stays green"
        anchor   = @'
Add-Content -Path (Join-Path $work 'app.txt') -Value "line two $githubToken" -NoNewline
'@
        replace  = @'
Add-Content -Path (Join-Path $work 'app.txt') -Value "line two" -NoNewline
'@
        expect   = @(
            'the request body carries 2 redaction marker(s)'
        )
    }

    [ordered]@{
        id       = 'gitai-diff-line-renamed'
        gate     = 'gitai'
        target   = 'scripts/verify-gitai-e2e.ps1'
        kind     = 'replace'
        rebuild  = $false
        why      = "the diff's OWN text has to reach the provider: every other assertion in this gate would still pass if the diff were empty, clamped or the wrong text, because the mock's reply is fixed"
        anchor   = @'
Add-Content -Path (Join-Path $work 'app.txt') -Value "line two $githubToken" -NoNewline
'@
        replace  = @'
Add-Content -Path (Join-Path $work 'app.txt') -Value "second line $githubToken" -NoNewline
'@
        expect   = @(
            "the diff's own text did not reach the provider"
        )
    }

    [ordered]@{
        id       = 's3vault-unfiltered-listing'
        gate     = 's3vault'
        target   = 'src/server/vault.rs'
        kind     = 'replace'
        rebuild  = $true
        why      = "the listing must carry user keys and NOTHING else: the versioned vault writes its sidecar and its attachment slots under the same prefix, so an unfiltered listing shows phantom keys, and operating on a phantom key can damage the version history"
        anchor   = @'
                if is_internal_object(&stripped) {
                    continue;
                }
'@
        replace  = ''
        expect   = @(
            'the listing must contain user keys only'
        )
    }

    [ordered]@{
        id       = 's3vault-wrong-digest'
        gate     = 's3vault'
        target   = 'scripts/verify-s3-vault.ps1'
        kind     = 'replace'
        rebuild  = $false
        why      = "the version entry has to identify the bytes it points at: an entry carrying a wrong digest or a wrong length has to fail, not merely an entry whose first token is v1"
        anchor   = @'
        $secretBytes = [System.Text.Encoding]::UTF8.GetBytes($secretValue)
'@
        replace  = @'
        $secretBytes = [System.Text.Encoding]::UTF8.GetBytes($secretValue + 'x')
'@
        expect   = @(
            'the v1 entry does not carry the sha256 of the value that was stored',
            'the v1 entry does not carry the byte length of the value that was stored'
        )
    }

    [ordered]@{
        id       = 'gitremote-commit-object-missing'
        gate     = 'gitremote'
        target   = 'scripts/verify-gitremote-e2e.ps1'
        kind     = 'replace'
        rebuild  = $false
        why      = "the COMMIT has to move, not just the ref that names it: `git rev-parse --verify` answers with the sha a ref points at whether or not the repository holds that object, so a ref without its commit satisfies every assertion above and the repository is then broken for anything that reads it. `[INFERENCE]` git refuses to write a ref that names a missing object, so this state cannot be produced through git's own ref API - it is a FAULT INJECTION into the artifact, and what it tests is that the GATE notices, not that some product path can produce it"
        anchor   = @'
$objectType = Try-Git $serverRepo @('cat-file', '-t', $localSha)
'@
        replace  = @'
# MUTATION (verify-gate-mutations): the commit object never arrived with the ref.
Remove-Item -LiteralPath (Join-Path $serverRepo 'objects') -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force -Path (Join-Path $serverRepo 'objects') | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $serverRepo 'objects/info') | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $serverRepo 'objects/pack') | Out-Null
$objectType = Try-Git $serverRepo @('cat-file', '-t', $localSha)
'@
        expect   = @(
            'the synced commit object is not in the server repo',
            'the server repo is not self-consistent after the sync',
            'a clone of the managed repository failed'
        )
    }
)

# ── byte-level helpers ────────────────────────────────────────────────────────
# `[FACT]` `SHA256.Create()` + `ComputeHash`, NOT the static
# `SHA256.HashData`: this script declares `#requires -Version 7`, and
# PowerShell 7.0 runs on .NET Core 3.1, where the static method does not
# exist - it would throw and abort the run. CI runs a newer pwsh, so
# nothing there would have caught it.

function Get-Sha256Hex {
    param([Parameter(Mandatory)][byte[]]$Bytes)
    $sha = [System.Security.Cryptography.SHA256]::Create()
    try {
        return (-join ($sha.ComputeHash($Bytes) | ForEach-Object { $_.ToString('x2') }))
    } finally {
        $sha.Dispose()
    }
}

function ConvertFrom-Utf8Bytes {
    param([Parameter(Mandatory)][byte[]]$Bytes, [ref]$HadBom)
    $HadBom.Value = $false
    $body = $Bytes
    if ($Bytes.Length -ge 3 -and $Bytes[0] -eq 0xEF -and $Bytes[1] -eq 0xBB -and $Bytes[2] -eq 0xBF) {
        $HadBom.Value = $true
        $body = $Bytes[3..($Bytes.Length - 1)]
    }
    return [System.Text.Encoding]::UTF8.GetString($body)
}

function ConvertTo-Utf8Bytes {
    param([Parameter(Mandatory)][string]$Text, [Parameter(Mandatory)][bool]$HadBom)
    $enc = New-Object System.Text.UTF8Encoding($false)
    $body = $enc.GetBytes($Text)
    if (-not $HadBom) { return $body }
    $out = New-Object byte[] ($body.Length + 3)
    $out[0] = 0xEF; $out[1] = 0xBB; $out[2] = 0xBF
    [Array]::Copy($body, 0, $out, 3, $body.Length)
    return $out
}

# `[FACT]` The anchor is matched with `\r?\n` between its lines, so it
# does not depend on the line endings of the checkout.
function ConvertTo-AnchorPattern {
    param([Parameter(Mandatory)][string]$Anchor)
    $body = $Anchor.Trim("`r", "`n")
    $parts = $body -split "`r?`n"
    $escaped = $parts | ForEach-Object { [regex]::Escape($_) }
    return ($escaped -join '\r?\n')
}

# `[FACT]` The block that is written back uses the line endings the file
# already has, so a mutation does not convert the whole file.
function ConvertTo-FileEol {
    param(
        [Parameter(Mandatory)][string]$FileText,
        # `[FACT]` `AllowEmptyString`: one of the mutations REPLACES the
        # anchor with nothing - that is the whole point of the
        # "the restore does not rebuild the empty directories" mutation -
        # and a Mandatory string parameter refuses an empty string.
        [Parameter(Mandatory)][AllowEmptyString()][string]$Block
    )
    $eol = if ($FileText.Contains("`r`n")) { "`r`n" } else { "`n" }
    if ($eol -eq "`n") { return ($Block -replace "`r`n", "`n") }
    return ($Block -replace "`r`n|`n", "`r`n")
}

function Get-AnchorSpan {
    param([Parameter(Mandatory)][string]$Text, [Parameter(Mandatory)][string]$Anchor, [Parameter(Mandatory)][string]$What)
    $pattern = ConvertTo-AnchorPattern -Anchor $Anchor
    $rx = [regex]::new($pattern)
    $hits = $rx.Matches($Text)
    if ($hits.Count -eq 0) {
        throw "the $What anchor was not found in the file (the file may have moved on since this mutation was written)"
    }
    if ($hits.Count -gt 1) {
        throw "the $What anchor is ambiguous: it matches $($hits.Count) places, so the mutation would not know what it changed"
    }
    # `[FACT]` `Write-Output -NoEnumerate`, not `return`: a `Match` is
    # enumerable (it enumerates its captures), and PowerShell unrolls an
    # enumerable on the way out of a function - the caller would get the
    # captures instead of the match.
    Write-Output -NoEnumerate $hits[0]
}

function Invoke-MutationEdit {
    param([Parameter(Mandatory)][string]$Text, [Parameter(Mandatory)][System.Collections.IDictionary]$Mutation)
    $kind = $Mutation['kind']
    if ($kind -eq 'replace') {
        $span = Get-AnchorSpan -Text $Text -Anchor $Mutation['anchor'] -What 'edit'
        $replacement = ConvertTo-FileEol -FileText $Text -Block ([string]$Mutation['replace'])
        return $Text.Substring(0, $span.Index) + $replacement + $Text.Substring($span.Index + $span.Length)
    }
    if ($kind -eq 'move') {
        $fromSpan = Get-AnchorSpan -Text $Text -Anchor $Mutation['from'] -What 'move source'
        $moved = $Text.Substring($fromSpan.Index, $fromSpan.Length)
        $without = $Text.Remove($fromSpan.Index, $fromSpan.Length)
        $afterSpan = Get-AnchorSpan -Text $without -Anchor $Mutation['after'] -What 'move destination'
        $block = ConvertTo-FileEol -FileText $Text -Block $moved.TrimEnd("`r", "`n")
        $insertAt = $afterSpan.Index + $afterSpan.Length
        $eol = if ($Text.Contains("`r`n")) { "`r`n" } else { "`n" }
        return $without.Substring(0, $insertAt) + $eol + $eol + $block + $without.Substring($insertAt)
    }
    throw "unknown mutation kind '$kind'"
}

# ── running a gate ────────────────────────────────────────────────────────────
function Get-GateInvocation {
    param([Parameter(Mandatory)][string]$Name)
    $gate = $script:gates[$Name]
    $scriptPath = Join-Path $script:repoRoot $gate.script
    $gateArgs = @('-NoProfile', '-File', $scriptPath)
    $gateArgs += @($gate.extra)
    if ($Name -eq 'cloud') {
        # `[FACT]` Always, not only when `CARGO_TARGET_DIR` happens to be
        # set: the gate must build into the directory the rebuild after
        # the mutation will use.
        $gateArgs += @('-TargetDir', $script:targetDir)
    }
    return @{ Script = $scriptPath; Args = $gateArgs }
}

function Invoke-Gate {
    param(
        [Parameter(Mandatory)][string]$Name,
        [Parameter(Mandatory)][string]$ScratchDir,
        [Parameter(Mandatory)][string]$Tag
    )
    $invocation = Get-GateInvocation -Name $Name
    $outFile = Join-Path $ScratchDir "$Tag.out.txt"
    # `[FACT]` The previous run's output is removed first. The
    # redirection truncates the file when the child starts, but if the
    # child never starts, the stale file is still there - and a stale
    # file is a red list from a previous run, which is exactly the kind
    # of evidence that must not be mistaken for this run's.
    Remove-Item -LiteralPath $outFile -Force -ErrorAction SilentlyContinue
    $pwsh = (Get-Command pwsh -ErrorAction SilentlyContinue).Source
    if (-not $pwsh) { throw 'pwsh not found on PATH; this script drives the gates with pwsh' }
    $started = Get-Date
    & $pwsh @($invocation.Args) *> $outFile
    $code = $LASTEXITCODE
    $text = ''
    if (Test-Path $outFile) { $text = [System.IO.File]::ReadAllText($outFile) }
    return [pscustomobject]@{
        ExitCode = $code
        Text     = $text
        Seconds  = [math]::Round(((Get-Date) - $started).TotalSeconds, 1)
        OutFile  = $outFile
    }
}

function Invoke-ProductBuild {
    param([Parameter(Mandatory)][string]$ScratchDir)
    $cargo = (Get-Command cargo -ErrorAction SilentlyContinue).Source
    if (-not $cargo) { throw 'cargo not found on PATH; the gates build the product binary from this repository' }
    $outFile = Join-Path $ScratchDir 'rebuild.out.txt'
    # `[FACT]` `CARGO_TARGET_DIR` is set for the whole run (see
    # `$script:targetDir`), so this rebuild lands in the SAME directory
    # the gate built into. A rebuild into a different directory would
    # leave the binary that was compiled from the MUTATED source exactly
    # where the next gate looks for it - and the next gate would then
    # run against the mutation instead of against the product.
    & $cargo build --locked --bin gitgit --bin gitgit-objectstore *> $outFile
    $code = $LASTEXITCODE
    $text = ''
    if (Test-Path $outFile) { $text = [System.IO.File]::ReadAllText($outFile) }
    return [pscustomobject]@{ ExitCode = $code; Text = $text }
}

# `[FACT]` The tracked files' status. Untracked files are left out on
# purpose: the mutations edit tracked files, and an untracked file this
# script itself created is not a mutation that failed to be undone.
function Get-TrackedStatus {
    $text = (& git -C $script:repoRoot status --porcelain --untracked-files=no 2>&1) -join "`n"
    return ($text.Trim())
}

# `[FACT]` The assertions that went red, read out of the gate's own output.
# `[FACT]` The four gates report failures in two shapes: the ones that
# use `scripts/lib/regression-common.ps1` print `[fail] <name> :: <detail>`,
# and the ones with their own helpers print `  FAIL: <message>`. Both are
# read here, so the COUNT of red assertions can be compared with the
# numbers the documentation claims - a table that says "7 red" and a run
# that reports 8 is a table that has drifted.
function Get-RedAssertions {
    param([Parameter(Mandatory)][string]$Text)
    # `[FACT]` The ANSI escape sequences are stripped first: the gates
    # write their failures with `Write-Host -ForegroundColor`, and a
    # redirected stream can carry the colour codes along, so a line can
    # start with ESC rather than with the word it is supposed to start
    # with.
    $clean = [regex]::Replace($Text, "`e\[[0-9;]*[A-Za-z]", '')
    $names = @()
    foreach ($line in ($clean -split "`r?`n")) {
        if ($line -match '^\[fail\]\s+(.+?)\s*::\s') {
            $names += $Matches[1].Trim()
        } elseif ($line -match '^\s*FAIL:\s+(.+?)\s*$') {
            # `[FACT]` The closing summary of a gate that uses the shared
            # helpers reads "FAIL: 2 of 86 assertions failed". That is a
            # SUMMARY, not an assertion - counting it would report one
            # more red assertion than the gate really had. The pattern
            # allows a trailing full stop, because a summary that gains
            # one is still a summary.
            if ($Matches[1] -notmatch '^\d+ of \d+ assertions? failed\.?$') {
                $names += $Matches[1].Trim()
            }
        }
    }
    return $names
}

# ── the run ───────────────────────────────────────────────────────────────────
function Write-MutationTable {
    Write-Host ''
    Write-Host '  id                                 gate        target                                kind'
    Write-Host '  --------------------------------- ----------- ------------------------------------- ------'
    foreach ($m in $script:mutations) {
        Write-Host ('  {0,-33} {1,-11} {2,-37} {3}' -f $m.id, $m.gate, $m.target, $m.kind)
        Write-Host ('      expects: {0}' -f ($m.expect -join ' | '))
    }
    Write-Host ''
}

$selected = @($script:mutations)
if ($Only.Count -gt 0) {
    $selected = @($script:mutations | Where-Object { $Only -contains $_.id })
    $unknown = @($Only | Where-Object { $_ -notin @($script:mutations | ForEach-Object { $_.id }) })
    if ($unknown.Count -gt 0) {
        Write-Host ("  unknown mutation id(s): {0}" -f ($unknown -join ', ')) -ForegroundColor Red
        Write-MutationTable
        exit 2
    }
}

if ($List) {
    Write-MutationTable
    exit 0
}

if ($CheckAnchors) {
    # `[FACT]` An anchor that no longer resolves is a mutation that no
    # longer applies. It is reported as such - and NOT as a mutation that
    # failed - because the two mean opposite things and only one of them
    # is a defect in the product.
    Write-Host ''
    Write-Host '  checking that every anchor still resolves to exactly one place' -ForegroundColor Cyan
    $anchorOk = $true
    foreach ($mutation in $selected) {
        $targetPath = Join-Path $script:repoRoot $mutation.target
        if (-not (Test-Path -LiteralPath $targetPath)) {
            Write-Host ("  {0,-33} NO   the target file does not exist: {1}" -f $mutation.id, $mutation.target) -ForegroundColor Red
            $anchorOk = $false
            continue
        }
        $bytes = [System.IO.File]::ReadAllBytes($targetPath)
        $bom = $false
        $text = ConvertFrom-Utf8Bytes -Bytes $bytes -HadBom ([ref]$bom)
        # `[FACT]` The `@()` around the whole `if` is load-bearing: the
        # output of an `if` used as an expression goes through the
        # pipeline, and a ONE-element array is unrolled to a scalar on the
        # way - so `@('edit')` would arrive as the string 'edit', and
        # `$labels[0]` would then be the character 'e' rather than the
        # label.
        $anchors = @(if ($mutation.kind -eq 'move') { @($mutation['from'], $mutation['after']) } else { @($mutation['anchor']) })
        $labels  = @(if ($mutation.kind -eq 'move') { @('move source', 'move destination') } else { @('edit') })
        $bad = $false
        for ($i = 0; $i -lt $anchors.Count; $i++) {
            try {
                $span = Get-AnchorSpan -Text $text -Anchor $anchors[$i] -What $labels[$i]
                Write-Host ("  {0,-33} ok   {1} resolves once" -f $mutation.id, $labels[$i])
            } catch {
                Write-Host ("  {0,-33} NO   {1}: {2}" -f $mutation.id, $labels[$i], $_.Exception.Message) -ForegroundColor Red
                $bad = $true
            }
        }
        if ($bad) { $anchorOk = $false }
    }
    Write-Host ''
    if (-not $anchorOk) {
        Write-Host '  FAIL: at least one anchor does not resolve' -ForegroundColor Red
        exit 1
    }
    Write-Host '  PASS: every anchor resolves to exactly one place' -ForegroundColor Green
    exit 0
}

Write-Host ''
Write-Host '  gate mutations: proving that the gates still bite' -ForegroundColor Cyan
Write-Host ("  repo    : {0}" -f $script:repoRoot)
Write-Host ("  cargo   : {0}" -f $(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { '(unset)' }))
Write-Host ("  targets : {0}   (one directory for the gates AND the rebuild)" -f $script:targetDir)

$scratch = Join-Path $script:repoRoot 'target-regression/gate-mutations'
New-Item -ItemType Directory -Force -Path $scratch | Out-Null

# `[FACT]` The tree as it stands BEFORE any mutation: this is what the
# tree has to look like again at the end.
$statusBefore = Get-TrackedStatus

$baseline = @{}
$results = @()
$allOk = $true
$startedAt = (Get-Date).ToString('o')

foreach ($mutation in $selected) {
    $gateName = $mutation.gate
    Write-Host ''
    Write-Host ("  ── {0} " -f $mutation.id) -ForegroundColor Cyan
    Write-Host ("     {0}" -f $mutation.why)

    $record = [ordered]@{
        id        = $mutation.id
        gate      = $gateName
        target    = $mutation.target
        kind      = $mutation.kind
        applied   = $false
        red       = $false
        named     = $false
        restored  = $false
        rebuildOk = $true
        baselineOk = $true
        ok        = $false
        detail    = ''
        missing   = @()
        redCount  = 0
        redNames  = @()
        exitCode  = $null
        shaBefore = ''
        shaAfter  = ''
    }

    # ── 1. the baseline: the gate has to be GREEN before it is mutated ──
    if (-not $baseline.ContainsKey($gateName)) {
        Write-Host '     baseline: running the gate as it stands ...'
        $base = Invoke-Gate -Name $gateName -ScratchDir $scratch -Tag "baseline-$gateName"
        $baseline[$gateName] = $base
        if ($base.ExitCode -ne 0) {
            $record.detail = "the gate was already RED before the mutation (exit $($base.ExitCode)); a mutation cannot prove anything about a gate that does not pass"
            Write-Host ("     {0}" -f $record.detail) -ForegroundColor Red
            Write-Host ("     the gate's own output is in {0}" -f $base.OutFile) -ForegroundColor Red
            $results += [pscustomobject]$record
            $allOk = $false
            continue
        }
        Write-Host ("     baseline: GREEN ({0}s)" -f $base.Seconds)
    }
    # `[FACT]` A gate whose baseline was RED fails EVERY mutation that
    # uses it, not just the first one. The baseline is cached so it is
    # not re-run, but a cached RED baseline must not be mistaken for a
    # GREEN one: the check below reads the verdict, not the cache.
    if ($baseline[$gateName].ExitCode -ne 0) {
        $record.baselineOk = $false
        $record.detail = "the gate's baseline was RED (exit $($baseline[$gateName].ExitCode)); this mutation cannot prove anything about a gate that does not pass"
        Write-Host ("     {0}" -f $record.detail) -ForegroundColor Red
        $results += [pscustomobject]$record
        $allOk = $false
        continue
    }

    # ── 2. apply the mutation ──
    $targetPath = Join-Path $script:repoRoot $mutation.target
    if (-not (Test-Path -LiteralPath $targetPath)) {
        $record.detail = "the target file '$($mutation.target)' does not exist"
        Write-Host ("     {0}" -f $record.detail) -ForegroundColor Red
        $results += [pscustomobject]$record
        $allOk = $false
        continue
    }
    $originalBytes = [System.IO.File]::ReadAllBytes($targetPath)
    $originalSha = Get-Sha256Hex -Bytes $originalBytes
    $record.shaBefore = $originalSha
    $hadBom = $false
    $originalText = ConvertFrom-Utf8Bytes -Bytes $originalBytes -HadBom ([ref]$hadBom)

    $run = $null
    $missing = @()
    try {
        $mutatedText = Invoke-MutationEdit -Text $originalText -Mutation $mutation
        if ($mutatedText -eq $originalText) {
            throw 'the mutation did not change the file'
        }
        [System.IO.File]::WriteAllBytes($targetPath, (ConvertTo-Utf8Bytes -Text $mutatedText -HadBom $hadBom))
        $record.applied = $true
        Write-Host ("     mutated {0}" -f $mutation.target)

        # ── 3. run the gate and require it to be RED for the RIGHT reason ──
        $run = Invoke-Gate -Name $gateName -ScratchDir $scratch -Tag "mutated-$($mutation.id)"
        $record.exitCode = $run.ExitCode
        $record.red = ($run.ExitCode -ne 0)
        $redNames = @(Get-RedAssertions -Text $run.Text)
        $record.redCount = $redNames.Count
        $record.redNames = $redNames
        # `[FACT]` The markers are matched against the RED assertions, not
        # against the gate's whole output. A gate prints the name of every
        # assertion it makes - the ones that passed as well as the ones
        # that failed - so "the text contains this name" is satisfied by a
        # `[pass]` line.
        # `[FACT]` That is not a hypothetical: the first version of this
        # check searched the whole output, and the mutation
        # `cloud-safety-snapshot-after-swap` came back green on the marker
        # `the undo's safety snapshot is not the one it just restored` -
        # an assertion that was PASSING. The check was green for the
        # wrong reason, which is the exact failure mode this script
        # exists to catch.
        $missing = @()
        foreach ($marker in $mutation.expect) {
            $found = $false
            foreach ($n in $redNames) {
                if ($n.Contains($marker)) { $found = $true; break }
            }
            if (-not $found) { $missing += $marker }
        }
        $record.missing = $missing
        $record.named = ($missing.Count -eq 0)
    }
    catch {
        $record.detail = $_.Exception.Message
        Write-Host ("     {0}" -f $record.detail) -ForegroundColor Red
    }
    finally {
        # ── 4. restore, byte for byte ──
        # `[FACT]` In a `finally`, so the file comes back even when the
        # run is interrupted - a Ctrl-C in the middle of a gate leaves a
        # mutated working tree behind, and the next person who runs a
        # gate in that tree is measuring the mutation, not the product.
        if ($record.applied) {
            [System.IO.File]::WriteAllBytes($targetPath, $originalBytes)
            $restoredBytes = [System.IO.File]::ReadAllBytes($targetPath)
            $restoredSha = Get-Sha256Hex -Bytes $restoredBytes
            $record.shaAfter = $restoredSha
            $record.restored = ($restoredSha -eq $originalSha)
            if ($record.restored -and $mutation.rebuild) {
                # `[FACT]` The gate's binary was built from the MUTATED
                # source. The source is back, but the binary in the target
                # directory is still the mutated one - and two of the
                # gates do not build, they use whatever binary is there.
                # So the binary is rebuilt here.
                Write-Host '     restored the file; rebuilding the binary so the next gate sees the restored source ...'
                $build = Invoke-ProductBuild -ScratchDir $scratch
                if ($build.ExitCode -ne 0) {
                    # `[FACT]` This has to FAIL the mutation, not merely
                    # be written down: the target directory is still
                    # holding the binary that was built from the MUTATED
                    # source, and a report that says PASS while the
                    # binary is the wrong one is a report that lies.
                    $record.rebuildOk = $false
                    $record.detail = "the rebuild after the restore failed (exit $($build.ExitCode)); see $scratch\rebuild.out.txt"
                    Write-Host ("     {0}" -f $record.detail) -ForegroundColor Red
                }
            }
        }
    }

    # ── 5. judge ──
    if (-not $record.applied) {
        # The mutation never got as far as changing the file; the reason
        # was already reported above and there is nothing to restore.
        Write-Host '     the mutation never reached the file' -ForegroundColor Red
    } elseif (-not $record.restored) {
        $record.detail = "the restore was not byte-exact: sha256 before=$originalSha after=$restoredSha"
        Write-Host ("     {0}" -f $record.detail) -ForegroundColor Red
    } elseif (-not $record.rebuildOk) {
        # The rebuild after the restore failed. The detail was written
        # when it happened; it must not be overwritten by the success
        # message below.
        Write-Host '     the rebuild after the restore failed' -ForegroundColor Red
    } elseif ($record.exitCode -ne 1) {
        # `[FACT]` A gate that ran to completion and found failures exits
        # **1**. Any other exit code is something else: a setup error (2),
        # a gate that could not be started (64), or a process that was
        # killed (130 and friends). A killed gate can have printed the
        # expected failures and then died, and that is not the same
        # thing as a gate that finished and said "these assertions are
        # red".
        $record.detail = "the gate exited $($record.exitCode), not 1; the expected failures may have been printed by a gate that did not finish"
        Write-Host ("     {0}" -f $record.detail) -ForegroundColor Red
    } elseif (-not $record.red) {
        $record.detail = "the gate was still GREEN after the mutation (exit $($record.exitCode)); the mutation did not reach it"
        Write-Host ("     {0}" -f $record.detail) -ForegroundColor Red
    } elseif (-not $record.named) {
        $record.detail = "the gate went red, but not on the assertions that were expected: missing -> $($missing -join ' | ')"
        Write-Host ("     {0}" -f $record.detail) -ForegroundColor Red
        if ($run) {
            foreach ($line in ($run.Text -split "`n" | Where-Object { $_ -match 'FAIL' } | Select-Object -First 12)) {
                Write-Host ("       {0}" -f $line.TrimEnd()) -ForegroundColor DarkYellow
            }
        }
    } else {
        $record.ok = $true
        $record.detail = "the gate went red on $($mutation.expect.Count) named assertion(s) ($($record.redCount) in total) and the file came back byte for byte"
        Write-Host ("     OK: {0}" -f $record.detail) -ForegroundColor Green
        $unnamed = @()
        foreach ($n in $redNames) {
            $matched = $false
            foreach ($marker in $mutation.expect) { if ($n.Contains($marker)) { $matched = $true; break } }
            if (-not $matched) { $unnamed += $n }
        }
        if ($unnamed.Count -gt 0) {
            Write-Host ("     note: {0} assertion(s) went red that this mutation did not name:" -f $unnamed.Count) -ForegroundColor DarkYellow
            foreach ($n in $unnamed) { Write-Host ("       {0}" -f $n) -ForegroundColor DarkYellow }
        }
    }
    if (-not $record.ok) { $allOk = $false }
    $results += [pscustomobject]$record
}

# ── the tree has to be the tree it was ─────────────────────────────────────────
# `[FACT]` The check is "the tree is the SAME as when the run started", not
# "the tree is clean". A developer with work in progress - or a second
# agent in the same checkout - would otherwise make every run report a
# failure that has nothing to do with the mutations. What has to be true is
# that no file this run edited is left changed.
# `[FACT]` Only the TRACKED files are compared: the mutations edit tracked
# files, and an untracked file this script itself created is not a
# mutation that failed to be undone.
$statusAfter = Get-TrackedStatus
$treeUnchanged = ($statusBefore -eq $statusAfter)
if (-not $treeUnchanged) {
    Write-Host ''
    Write-Host '  the working tree is not the tree the run started with:' -ForegroundColor Red
    Write-Host '  --- before ---' -ForegroundColor Red
    Write-Host $statusBefore -ForegroundColor Red
    Write-Host '  --- after ----' -ForegroundColor Red
    Write-Host $statusAfter -ForegroundColor Red
    $allOk = $false
}

# ── the report ────────────────────────────────────────────────────────────────
$report = [ordered]@{
    started   = $startedAt
    ended     = (Get-Date).ToString('o')
    repo      = $script:repoRoot
    targetDir = $env:CARGO_TARGET_DIR
    baseline  = @($baseline.Keys | ForEach-Object {
        [ordered]@{ gate = $_; exitCode = $baseline[$_].ExitCode; seconds = $baseline[$_].Seconds }
    })
    mutations = @($results)
    treeUnchanged = $treeUnchanged
    statusBefore  = $statusBefore
    statusAfter   = $statusAfter
    ok        = $allOk
}
if (-not $ReportPath) {
    $ReportPath = Join-Path $script:repoRoot 'target-regression/gate-mutations.json'
}
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $ReportPath) | Out-Null
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $ReportPath -Encoding utf8

Write-Host ''
Write-Host '  id                                 gate        red    red#  named  restored  ok'
Write-Host '  --------------------------------- ----------- ------ ---- ------ --------  ---'
foreach ($r in $results) {
    Write-Host ('  {0,-33} {1,-11} {2,-6} {3,-4} {4,-6} {5,-8}  {6}' -f `
        $r.id, $r.gate, $r.red, $r.redCount, $r.named, $r.restored, $(if ($r.ok) { 'yes' } else { 'NO' }))
}
Write-Host ''
Write-Host ("  report: {0}" -f $ReportPath)

if (-not $allOk) {
    Write-Host ''
    Write-Host '  FAIL: at least one mutation did not prove what it claims' -ForegroundColor Red
    exit 1
}
Write-Host ''
Write-Host ("  PASS: {0} mutation(s) each turned its gate red on the assertions that were expected, and every file came back byte for byte" -f $results.Count) -ForegroundColor Green
exit 0
