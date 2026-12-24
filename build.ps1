param([string]$Destination = (Join-Path $PSScriptRoot 'dist'))
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    cargo build --locked --release
    if ($LASTEXITCODE -ne 0) { throw 'Rust build failed' }
    New-Item -ItemType Directory -Path $Destination -Force | Out-Null
    $hostFile = Join-Path $Destination 'popuphost.exe'
    if (Get-Process popuphost -ErrorAction SilentlyContinue | Where-Object Path -eq $hostFile) {
        throw "Exit PopupHost from the tray before updating $hostFile"
    }
    Copy-Item -LiteralPath target/release/popuphost.exe,target/release/cli.exe,alert.ps1,render.ps1 -Destination $Destination
    $examples = Join-Path $Destination 'examples'
    New-Item -ItemType Directory -Path $examples -Force | Out-Null
    Copy-Item -LiteralPath examples/render.json,examples/alert.json,examples/translation.json -Destination $examples
    $conf = Join-Path $Destination 'cli.conf'
    if (-not (Test-Path -LiteralPath $conf)) {
        Copy-Item -LiteralPath cli.conf.example -Destination $conf
    }
    $layout = Join-Path $Destination 'translation.json'
    if (-not (Test-Path -LiteralPath $layout)) {
        Copy-Item -LiteralPath translation.json -Destination $layout
    }
} finally {
    Pop-Location
}
