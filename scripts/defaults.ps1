param([Parameter(Mandatory)][string]$Destination, [switch]$HostSettings)
$ErrorActionPreference = 'Stop'
function Install-DefaultFile($Source, $Name, $Legacy) {
    $path = Join-Path $Destination $Name
    if (!(Test-Path -LiteralPath $path) -and !(Test-Path -LiteralPath (Join-Path $Destination $Legacy))) {
        Copy-Item -LiteralPath (Join-Path $PSScriptRoot "../$Source") -Destination $path
    }
}
Install-DefaultFile translation.toml translation.toml translation.json
if (!(Test-Path -LiteralPath (Join-Path $Destination 'translation.toml'))) {
    # Keep an existing JSON layout selected without generating a legacy CLI config.
    $path = Join-Path $Destination 'cli.toml'
    if (!(Test-Path -LiteralPath $path) -and !(Test-Path -LiteralPath (Join-Path $Destination 'cli.conf'))) {
        (Get-Content -LiteralPath "$PSScriptRoot/../cli.toml.example" -Raw -Encoding utf8).Replace('template = "translation.toml"', 'template = "translation.json"') |
            Set-Content -LiteralPath $path -Encoding utf8 -NoNewline
    }
} else {
    Install-DefaultFile cli.toml.example cli.toml cli.conf
}
if ($HostSettings) {
    Install-DefaultFile popuphost.toml.example popuphost.toml settings.json
}
