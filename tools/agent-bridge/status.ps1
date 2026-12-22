# Reports whether Agent Bridge is running, with agents, roles, and the last message.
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
$pidFile = Join-Path $dir 'data\server.pid'

$running = $false
try {
    $health = Invoke-RestMethod -Uri "$baseUrl/api/health" -TimeoutSec 2 -ErrorAction Stop
    $running = ($health.ok -eq $true)
} catch {
    $running = $false
}

if (-not $running) {
    Write-Output "Agent Bridge is not running at $baseUrl."
    Write-Output 'Start it with: powershell -ExecutionPolicy Bypass -File tools\agent-bridge\start.ps1'
    exit 1
}

$node = $null
$nodeCommand = Get-Command node -ErrorAction SilentlyContinue | Select-Object -First 1
if ($nodeCommand) { $node = $nodeCommand.Source }
if (-not $node) {
    $candidate = Join-Path $env:LOCALAPPDATA 'pi-node\current\node.exe'
    if (Test-Path -LiteralPath $candidate) { $node = $candidate }
}

if (Test-Path -LiteralPath $pidFile) {
    Write-Output "PID: $((Get-Content -LiteralPath $pidFile -Raw).Trim())"
}
if ($node) {
    & $node (Join-Path $dir 'bridge.mjs') status
    exit $LASTEXITCODE
}
$health | ConvertTo-Json -Depth 4
exit 0
