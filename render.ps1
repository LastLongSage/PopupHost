[CmdletBinding(DefaultParameterSetName='File')]
param(
    [Parameter(Position=0,ParameterSetName='File')]
    [string]$Path = (Join-Path $PSScriptRoot 'examples/render.json'),
    [Parameter(Mandatory,ParameterSetName='Inline')]
    [string]$Json
)
$ErrorActionPreference = 'Stop'
$port = if ($env:POPUPHOST_PORT) { [uint16]$env:POPUPHOST_PORT } else { 17680 }
$state = if ($env:POPUPHOST_HOME) { $env:POPUPHOST_HOME } else { Join-Path $env:LOCALAPPDATA 'PopupHost' }
$token = Get-Content -LiteralPath (Join-Path $state 'token') -Raw
if ($PSCmdlet.ParameterSetName -eq 'File') {
    $Json = Get-Content -LiteralPath $Path -Encoding utf8 -Raw
}
$headers = @{Authorization="Bearer $token"}
$bytes = [Text.Encoding]::UTF8.GetBytes($Json)
Invoke-RestMethod "http://127.0.0.1:$port/v1/render" -Method Post -Headers $headers -Body $bytes -ContentType 'application/json; charset=utf-8' -MaximumRedirection 0 -TimeoutSec 5
