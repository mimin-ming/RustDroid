# Stops the Agent Bridge server started by start.ps1. State is already saved on
# every message and role change, so a force stop does not lose the conversation.
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$dir = Split-Path -Parent $MyInvocation.MyCommand.Path
$config = Get-Content -LiteralPath (Join-Path $dir 'bridge.config.json') -Raw | ConvertFrom-Json
$port = 8765
if ($config.port) { $port = [int]$config.port }
$pidFile = Join-Path $dir 'data\server.pid'
$stopped = $false

if (Test-Path -LiteralPath $pidFile) {
    $rawId = (Get-Content -LiteralPath $pidFile -Raw).Trim()
    if ($rawId -match '^\d+$') {
        $serverPid = [int]$rawId
        $proc = Get-Process -Id $serverPid -ErrorAction SilentlyContinue
        if ($proc -and $proc.ProcessName -like 'node*') {
            Stop-Process -Id $serverPid -Force
            Write-Output "Stopped Agent Bridge (PID $serverPid)."
            $stopped = $true
        }
    }
    Remove-Item -LiteralPath $pidFile -ErrorAction SilentlyContinue
}

if (-not $stopped) {
    try {
        $connection = Get-NetTCPConnection -State Listen -LocalPort $port -ErrorAction Stop |
            Where-Object { $_.LocalAddress -eq '127.0.0.1' } |
            Select-Object -First 1
        if ($connection) {
            $ownerProcess = Get-Process -Id $connection.OwningProcess -ErrorAction SilentlyContinue
            if ($ownerProcess -and $ownerProcess.ProcessName -like 'node*') {
                Stop-Process -Id $connection.OwningProcess -Force
                Write-Output "Stopped Agent Bridge listening on 127.0.0.1:$port (PID $($connection.OwningProcess))."
                $stopped = $true
            } else {
                Write-Output "Port $port is held by a process that is not node.exe; not touching it."
            }
        }
    } catch {
        # No listener on the port.
    }
}

if (-not $stopped) {
    Write-Output 'Agent Bridge is not running.'
}
exit 0
