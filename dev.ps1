param([ValidateSet('run','build','test','env')][string]$Action = 'run')
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    & .\scripts\msvc.ps1
    $env:POPUPHOST_PORT = '17681'
    $env:POPUPHOST_HOME = Join-Path $PSScriptRoot 'target\dev-state'
    if ($Action -eq 'env') { return }
    if ($Action -eq 'test') {
        cargo test --locked
        if ($LASTEXITCODE) { throw 'Rust tests failed' }
        return
    }
    $exe = Join-Path $PSScriptRoot 'target\debug\popuphost.exe'
    if (Get-Process popuphost -ErrorAction SilentlyContinue | Where-Object Path -eq $exe) {
        throw 'Exit Debug PopupHost from the tray before rebuilding.'
    }
    cargo build --locked --target-dir target
    if ($LASTEXITCODE) { throw 'Rust build failed' }
    & .\scripts\defaults.ps1 -Destination target/debug
    New-Item -ItemType Directory -Path $env:POPUPHOST_HOME -Force | Out-Null
    if (!(Test-Path "$env:POPUPHOST_HOME/popuphost.toml") -and !(Test-Path "$env:POPUPHOST_HOME/settings.json")) {
        Copy-Item popuphost.toml.example "$env:POPUPHOST_HOME/popuphost.toml"
    }
    if ($Action -eq 'run') {
        $process = Start-Process -FilePath $exe -WindowStyle Hidden -PassThru
        if ($process.WaitForExit(800)) { throw 'Debug host exited. Check port 17681 and target\dev-state.' }
        Write-Host "Debug PopupHost PID $($process.Id) on 127.0.0.1:17681"
    }
} finally {
    Pop-Location
}
