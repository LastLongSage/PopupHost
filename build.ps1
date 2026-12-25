param([string]$Destination = (Join-Path $PSScriptRoot 'dist'))
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    & .\scripts\msvc.ps1
    cargo build --locked --release --target-dir target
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
    & .\scripts\defaults.ps1 -Destination $Destination -HostSettings
} finally {
    Pop-Location
}
