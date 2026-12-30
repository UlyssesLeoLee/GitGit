<#
.SYNOPSIS
    Install, upgrade or remove a GitGit server on Windows.
.DESCRIPTION
    irm https://github.com/UlyssesLeoLee/GitGit/releases/latest/download/install.ps1 | iex

    With options:
    & ([scriptblock]::Create((irm https://github.com/UlyssesLeoLee/GitGit/releases/latest/download/install.ps1))) -Bind 0.0.0.0:8080

    It installs for the current user. From an elevated PowerShell the server
    starts with the computer, otherwise when the user signs in. Running it
    again upgrades; data and settings stay.
.PARAMETER Bind
    Where to listen. Default 127.0.0.1:8080, this computer only.
.PARAMETER Version
    A release other than the newest, as in v0.4.0.
.PARAMETER Dir
    Where everything goes. Default %LOCALAPPDATA%\GitGitServer.
.PARAMETER NoService
    Install the files only, start nothing.
.PARAMETER Uninstall
    Remove the program; repositories and settings stay.
#>
param(
    [string]$Bind,
    [string]$Version,
    [string]$Dir,
    [switch]$NoService,
    [switch]$Uninstall
)

# A function, so that `iex` leaves nothing behind in the caller's session.
function Install-GitGitServer {
    param([string]$Bind, [string]$Version, [string]$Dir, [switch]$NoService, [switch]$Uninstall)

    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    # Windows PowerShell 5.1 does not offer it by itself.
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072

    if ($Bind -and $Bind -notmatch '\A(\[[0-9A-Fa-f:.]+\]|[A-Za-z0-9._-]+):[0-9]+\z') {
        throw '-Bind needs an address and a port, as in 0.0.0.0:8080'
    }
    if ($Version -and $Version -notmatch '\A[A-Za-z0-9.-]+\z') { throw "not a version: $Version" }

    if (-not $Dir) { $Dir = Join-Path $env:LOCALAPPDATA 'GitGitServer' }
    $Dir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Dir)
    $app = Join-Path $Dir 'app'
    $exe = Join-Path $app 'bin\gitgit.exe'
    $data = Join-Path $Dir 'data'
    $conf = Join-Path $Dir 'gitgit.env'
    $cmd = Join-Path $Dir 'gitgit.cmd'
    $service = Join-Path $Dir 'service.cmd'
    $name = 'GitGitServer'
    $runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'

    $stop = {
        $task = Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue
        if ($task) { $task | Stop-ScheduledTask }
        # By its path: another gitgit.exe is none of our business.
        Get-Process gitgit -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe } | ForEach-Object {
            $_ | Stop-Process -Force
            [void]$_.WaitForExit(10000)
        }
    }

    if ($Uninstall) {
        & $stop
        if (Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue) {
            Unregister-ScheduledTask -TaskName $name -Confirm:$false
        }
        Remove-ItemProperty -Path $runKey -Name $name -ErrorAction SilentlyContinue
        foreach ($p in $app, "$app.new", "$app.old", $cmd, $service) {
            if (Test-Path -LiteralPath $p) { Remove-Item -LiteralPath $p -Recurse -Force }
        }
        Write-Host 'GitGit is removed. Still there, to keep or to delete yourself:'
        Write-Host "  repositories and accounts  $data"
        Write-Host "  settings                   $conf"
        return
    }

    if (-not [Environment]::Is64BitOperatingSystem) { throw 'there is no build for 32-bit Windows' }
    if (-not (Get-Command git -ErrorAction SilentlyContinue)) {
        throw 'GitGit needs git. Install it first: winget install Git.Git'
    }

    # -- Download
    $file = 'gitgit-server-x86_64-pc-windows-msvc.zip'
    $from = 'https://github.com/UlyssesLeoLee/GitGit/releases/latest/download'
    if ($Version) { $from = "https://github.com/UlyssesLeoLee/GitGit/releases/download/$Version" }
    if ($env:GITGIT_DOWNLOAD_URL) { $from = $env:GITGIT_DOWNLOAD_URL.TrimEnd('/') }
    $tmp = Join-Path ([IO.Path]::GetTempPath()) ('gitgit-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $tmp, $Dir -Force | Out-Null
    try {
        Write-Host "Downloading $from/$file"
        try {
            Invoke-WebRequest -UseBasicParsing "$from/$file" -OutFile "$tmp\$file"
            Invoke-WebRequest -UseBasicParsing "$from/gitgit-server-SHA256SUMS" -OutFile "$tmp\sums"
        }
        catch {
            throw "the download failed ($($_.Exception.Message)); a release before 0.4.0 has no server package"
        }
        $want = Get-Content "$tmp\sums" | ForEach-Object {
            $sum, $of = $_ -split '\s+\*?', 2
            if ($of -eq $file) { $sum }
        }
        if (-not $want -or (Get-FileHash "$tmp\$file" -Algorithm SHA256).Hash -ne $want) {
            throw 'the download is damaged or was changed: its checksum is wrong'
        }
        Expand-Archive "$tmp\$file" -DestinationPath "$tmp\out"
        & "$tmp\out\gitgit-server\bin\gitgit.exe" --version | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'the program does not run on this computer' }
        foreach ($p in "$app.new", "$app.old") {
            if (Test-Path -LiteralPath $p) { Remove-Item -LiteralPath $p -Recurse -Force }
        }
        Copy-Item "$tmp\out\gitgit-server" "$app.new" -Recurse
    }
    finally {
        Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
    }

    # -- Settings
    New-Item -ItemType Directory -Path "$data\repos", "$data\vault" -Force | Out-Null
    $password = $null
    if (-not (Test-Path -LiteralPath $conf)) {
        $bytes = New-Object byte[] 16
        $random = [Security.Cryptography.RandomNumberGenerator]::Create()
        $random.GetBytes($bytes)
        $random.Dispose()
        $password = -join ($bytes | ForEach-Object { $_.ToString('x2') })
        $listen = if ($Bind) { $Bind } else { '127.0.0.1:8080' }
        [IO.File]::WriteAllLines($conf, @(
                '# Settings of the GitGit server. Restart it after a change.'
                "GITGIT_BIND=$listen"
                'GITGIT_ADMIN_USER=admin'
                "GITGIT_ADMIN_PASS=$password"
            ))
    }
    elseif ($Bind) {
        $lines = [IO.File]::ReadAllLines($conf) | ForEach-Object {
            if ($_ -like 'GITGIT_BIND=*') { "GITGIT_BIND=$Bind" } else { $_ }
        }
        [IO.File]::WriteAllLines($conf, [string[]]$lines)
    }
    # The password is for this user, wherever -Dir points.
    $me = [Security.Principal.WindowsIdentity]::GetCurrent()
    & icacls $conf /inheritance:r /grant:r "*$($me.User.Value):F" '*S-1-5-18:F' '*S-1-5-32-544:F' | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "could not restrict who may read $conf" }
    $listen = (Get-Content -LiteralPath $conf | Where-Object { $_ -like 'GITGIT_BIND=*' } | Select-Object -Last 1) -replace '^GITGIT_BIND=', ''

    # Paths are relative to the file itself: a user name in another script
    # than the console's code page would not survive being written here.
    [IO.File]::WriteAllLines($cmd, @(
            '@echo off'
            'rem Written by the GitGit installer: the program with the server''s settings.'
            'setlocal'
            'for /f "usebackq eol=# tokens=1,* delims==" %%A in ("%~dp0gitgit.env") do set "%%A=%%B"'
            'if not defined GITGIT_REPOS_DIR set "GITGIT_REPOS_DIR=%~dp0data\repos"'
            'if not defined GITGIT_VAULT_FILE_ROOT set "GITGIT_VAULT_FILE_ROOT=%~dp0data\vault"'
            'if not defined GITGIT_CONSOLE_DIR set "GITGIT_CONSOLE_DIR=%~dp0app\console"'
            '"%~dp0app\bin\gitgit.exe" %*'
        ))
    [IO.File]::WriteAllLines($service, @(
            '@echo off'
            'rem Written by the GitGit installer: what runs in the background.'
            'cd /d "%~dp0data"'
            'if exist server.log move /y server.log server.previous.log >nul'
            'call "%~dp0gitgit.cmd" serve > server.log 2>&1'
        ))

    # -- Change over
    & $stop
    if (Test-Path -LiteralPath $app) { Move-Item -LiteralPath $app "$app.old" }
    Move-Item -LiteralPath "$app.new" $app

    $local = $listen -replace '^0\.0\.0\.0:', '127.0.0.1:' -replace '^\[::\]:', '[::1]:'
    $url = "http://$local"
    if ($NoService) {
        if (Test-Path -LiteralPath "$app.old") { Remove-Item -LiteralPath "$app.old" -Recurse -Force }
        Write-Host "GitGit is installed. Nothing starts it for you; run: $cmd serve"
    }
    else {
        # Without --headless the server would have a window of its own.
        $conhost = Join-Path $env:SystemRoot 'System32\conhost.exe'
        # It takes no more quotes than these.
        $arguments = "--headless `"$service`""
        $admin = (New-Object Security.Principal.WindowsPrincipal $me).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
        if ($admin) {
            $settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -AllowStartIfOnBatteries `
                -DontStopIfGoingOnBatteries -RestartCount 999 -RestartInterval (New-TimeSpan -Minutes 1)
            Register-ScheduledTask -TaskName $name -Force -Settings $settings `
                -Action (New-ScheduledTaskAction -Execute $conhost -Argument $arguments -WorkingDirectory $data) `
                -Trigger (New-ScheduledTaskTrigger -AtStartup) `
                -Principal (New-ScheduledTaskPrincipal -UserId $me.Name -LogonType S4U -RunLevel Limited) | Out-Null
            Remove-ItemProperty -Path $runKey -Name $name -ErrorAction SilentlyContinue
        }
        elseif (-not (Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue)) {
            Set-ItemProperty -Path $runKey -Name $name -Value "`"$conhost`" $arguments"
        }
        $start = {
            if (Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue) { Start-ScheduledTask -TaskName $name }
            else { Start-Process $conhost -ArgumentList $arguments -WorkingDirectory $data -WindowStyle Hidden }
        }
        $healthy = {
            foreach ($i in 1..30) {
                try {
                    Invoke-RestMethod "$url/api/health" -TimeoutSec 5 | Out-Null
                    return $true
                }
                catch { Start-Sleep -Seconds 1 }
            }
            $false
        }
        & $start
        if (-not (& $healthy)) {
            if (-not (Test-Path -LiteralPath "$app.old")) { throw "GitGit did not start on $listen; see $data\server.log" }
            & $stop
            Remove-Item -LiteralPath $app -Recurse -Force
            Move-Item -LiteralPath "$app.old" $app
            & $start
            if (-not (& $healthy)) { throw "neither the new version nor the old one starts; see $data\server.log" }
            throw "the new version did not start, so the old one is back; see $data\server.log"
        }
        if (Test-Path -LiteralPath "$app.old") { Remove-Item -LiteralPath "$app.old" -Recurse -Force }
        Write-Host "$(& $exe --version) is running."
    }

    Write-Host ''
    Write-Host "  Console    $url"
    if ($password) {
        Write-Host '  User       admin'
        Write-Host "  Password   $password"
    }
    Write-Host "  Settings   $conf"
    Write-Host "  Data       $data   (back this up)"
    Write-Host "  Commands   $cmd --help"
    if ($listen -match '^(127\.|localhost:|\[::1\])') {
        Write-Host ''
        Write-Host 'Only this computer can reach it. For others, run this again with'
        Write-Host '-Bind 0.0.0.0:8080, let it through the Windows firewall, and put HTTPS'
        Write-Host 'in front of it on an untrusted network.'
    }
}

Install-GitGitServer @PSBoundParameters
