$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$source = Join-Path $PSScriptRoot 'PopupHostTranslate.mioclipext'
$output = "${source}z"
$stream = [IO.File]::Create($output)
$archive = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($file in 'Config.json', 'translate.js') {
        [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $source $file), $file) | Out-Null
    }
} finally {
    $archive.Dispose()
}
Write-Output $output
