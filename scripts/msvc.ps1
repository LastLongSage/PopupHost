$ErrorActionPreference = 'Stop'
$finder = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
if (!(Test-Path $finder)) { throw 'Install Visual Studio Build Tools with Desktop development with C++ and Windows SDK.' }

# A newer installation can have cl.exe but no CRT headers or libraries.
$roots = & $finder -products '*' -prerelease -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
foreach ($root in $roots) {
    $versionFile = Join-Path $root 'VC\Auxiliary\Build\Microsoft.VCToolsVersion.default.txt'
    if (!(Test-Path $versionFile)) { continue }
    $tools = Join-Path $root "VC\Tools\MSVC\$((Get-Content $versionFile -Raw).Trim())"
    $required = 'include\excpt.h','include\stdarg.h','lib\x64\msvcrt.lib','bin\Hostx64\x64\cl.exe','bin\Hostx64\x64\link.exe'
    if ($required | Where-Object { !(Test-Path (Join-Path $tools $_)) }) { continue }
    $cmd = Join-Path $root 'Common7\Tools\VsDevCmd.bat'
    $lines = & $env:ComSpec /d /c ('call "{0}" -no_logo -arch=x64 -host_arch=x64 >nul && set' -f $cmd)
    if ($LASTEXITCODE -ne 0) { continue }
    foreach ($line in $lines) {
        if ($line -match '^(Path|INCLUDE|LIB|LIBPATH|VSINSTALLDIR|VCINSTALLDIR|VCTools\w+|WindowsSDK\w+|UCRTVersion|UniversalCRTSdkDir|VisualStudioVersion|VSCMD_\w+)=(.*)$') {
            [Environment]::SetEnvironmentVariable($Matches[1], $Matches[2], 'Process')
        }
    }
    if ((Get-Command cl.exe).Source -ne "$tools\bin\Hostx64\x64\cl.exe" -or
        (Get-Command link.exe).Source -ne "$tools\bin\Hostx64\x64\link.exe") {
        throw 'MSVC path conflict. Retry from a new ordinary PowerShell window.'
    }
    if (!(Get-Command rc.exe -ErrorAction SilentlyContinue)) { throw 'Install the Windows SDK in Visual Studio Installer.' }
    Write-Host "MSVC x64: $tools"
    return
}
throw 'No complete MSVC x64 installation found. Install or repair Desktop development with C++ and Windows SDK.'
