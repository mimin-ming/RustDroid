# Starts Agent Bridge as a detached, hidden Node process, logs to data\server.log,
# and waits until /api/health answers. Safe to run when it is already running.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$dir = Split-Path -Parent $MyInvocation.MyCommand.Path
$config = Get-Content -LiteralPath (Join-Path $dir 'bridge.config.json') -Raw | ConvertFrom-Json
$hostName = '127.0.0.1'
if ($config.host) { $hostName = [string]$config.host }
$port = 8765
if ($config.port) { $port = [int]$config.port }
$baseUrl = "http://${hostName}:${port}"
$dataDir = Join-Path $dir 'data'
$pidFile = Join-Path $dataDir 'server.pid'
$outLog = Join-Path $dataDir 'server.log'
$errLog = Join-Path $dataDir 'server.error.log'
$tokenFile = Join-Path $dataDir 'token'

if (-not (Test-Path -LiteralPath $dataDir)) {
    New-Item -ItemType Directory -Path $dataDir | Out-Null
}

function Test-Bridge {
    try {
        $health = Invoke-RestMethod -Uri "$baseUrl/api/health" -TimeoutSec 2 -ErrorAction Stop
        return ($health.ok -eq $true)
    } catch {
        return $false
    }
}

function Show-Running {
    param([string]$Prefix)
    $token = ''
    if (Test-Path -LiteralPath $tokenFile) {
        $token = (Get-Content -LiteralPath $tokenFile -Raw).Trim()
    }
    Write-Output "$Prefix$baseUrl"
    Write-Output "  Token   : $tokenFile"
    if ($token) {
        Write-Output "  UI link : $baseUrl/?token=$token"
    }
    Write-Output "  UI      : $baseUrl/  (paste the token if asked)"
    Write-Output "  Logs    : $outLog"
    Write-Output "  Status  : powershell -ExecutionPolicy Bypass -File tools\agent-bridge\status.ps1"
    Write-Output "  Stop    : powershell -ExecutionPolicy Bypass -File tools\agent-bridge\stop.ps1"
}

if (Test-Bridge) {
    Show-Running -Prefix 'Agent Bridge is already running at '
    exit 0
}

$node = $null
$nodeCommand = Get-Command node -ErrorAction SilentlyContinue | Select-Object -First 1
if ($nodeCommand) { $node = $nodeCommand.Source }
if (-not $node) {
    $candidate = Join-Path $env:LOCALAPPDATA 'pi-node\current\node.exe'
    if (Test-Path -LiteralPath $candidate) { $node = $candidate }
}
if (-not $node) {
    [Console]::Error.WriteLine('node.exe was not found on PATH or in %LOCALAPPDATA%\pi-node\current. Install Node.js 18 or later and try again.')
    exit 1
}

$server = Join-Path $dir 'server.mjs'
$process = Start-Process -FilePath $node -ArgumentList "`"$server`"" -WorkingDirectory $dir -WindowStyle Hidden -RedirectStandardOutput $outLog -RedirectStandardError $errLog -PassThru
Set-Content -LiteralPath $pidFile -Value $process.Id -Encoding ASCII

$started = $false
for ($attempt = 0; $attempt -lt 40; $attempt++) {
    Start-Sleep -Milliseconds 250
    if (Test-Bridge) { $started = $true; break }
    if ($process.HasExited) { break }
}

if (-not $started) {
    [Console]::Error.WriteLine('Agent Bridge did not start.')
    if (Test-Path -LiteralPath $errLog) {
        $lines = Get-Content -LiteralPath $errLog -Tail 15 -ErrorAction SilentlyContinue
        foreach ($line in $lines) { [Console]::Error.WriteLine("  $line") }
    }
    if (-not $process.HasExited) {
        try { Stop-Process -Id $process.Id -Force -ErrorAction SilentlyContinue } catch {}
    }
    Remove-Item -LiteralPath $pidFile -ErrorAction SilentlyContinue
    exit 1
}

Show-Running -Prefix 'Agent Bridge started at '
Write-Output "  PID     : $($process.Id)"
exit 0
