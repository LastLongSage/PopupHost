[CmdletBinding()]
param(
    [Parameter(Mandatory,Position=0)][ValidateNotNullOrEmpty()][string]$Message,
    [Parameter(Position=1)][string]$Title = ''
)
$ErrorActionPreference = 'Stop'
$port = if ($env:POPUPHOST_PORT) { [uint16]$env:POPUPHOST_PORT } else { 17680 }
$base = "http://127.0.0.1:$port/v1"
$homeDir = if ($env:POPUPHOST_HOME) { $env:POPUPHOST_HOME } else { Join-Path $env:LOCALAPPDATA 'PopupHost' }
$tokenFile = Join-Path $homeDir 'token'
$exe = Join-Path $PSScriptRoot 'popuphost.exe'
$body = [Text.Encoding]::UTF8.GetBytes((@{message=$Message;title=$Title} | ConvertTo-Json -Compress))
$started = $false
$deadline = [DateTime]::UtcNow.AddSeconds(5)
do {
    try {
        $token = Get-Content -LiteralPath $tokenFile -Raw -ErrorAction Stop
        $headers = @{Authorization="Bearer $token"}
        $health = Invoke-RestMethod "$base/health" -Headers $headers -MaximumRedirection 0 -TimeoutSec 2
        if ($health -ne 'PopupHost') { throw 'Unexpected service on PopupHost port' }
        break
    } catch {
        if (!$started -and (Test-Path -LiteralPath $exe)) {
            Start-Process -FilePath $exe -ArgumentList '--background' -WindowStyle Hidden
            $started = $true
        }
        if ([DateTime]::UtcNow -ge $deadline) { throw }
        Start-Sleep -Milliseconds 100
    }
} while ($true)
Invoke-RestMethod "$base/alert" -Method Post -ContentType 'application/json; charset=utf-8' -Headers $headers -Body $body -MaximumRedirection 0 -TimeoutSec 5
