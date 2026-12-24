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
    Copy-Item -LiteralPath target/release/popuphost.exe,target/release/cli.exe -Destination $Destination
    $conf = Join-Path $Destination 'cli.conf'
    if (-not (Test-Path -LiteralPath $conf)) {
        Copy-Item -LiteralPath cli.conf.example -Destination $conf
    }
} finally {
    Pop-Location
}
