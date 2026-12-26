# Dot-source before installing dependencies or building. No system settings are changed.
$DropLingoRoot = Split-Path -Parent $PSScriptRoot
if ([IO.Path]::GetPathRoot($DropLingoRoot) -eq 'C:\') {
    throw 'Use a non-system drive for the checkout and downloads.'
}
$DropLingoTools = Join-Path $DropLingoRoot '.tools'
$env:TEMP = Join-Path $DropLingoTools 'tmp'
$env:TMP = $env:TEMP
$env:TMPDIR = $env:TEMP
$env:CARGO_HOME = Join-Path $DropLingoTools 'cargo'
$env:npm_config_cache = Join-Path $DropLingoTools 'npm-cache'
$env:PLAYWRIGHT_BROWSERS_PATH = Join-Path $DropLingoTools 'browsers'
$env:XDG_CACHE_HOME = Join-Path $DropLingoTools 'cache'
New-Item -ItemType Directory -Path $env:TEMP,$env:XDG_CACHE_HOME,$env:npm_config_cache -Force | Out-Null
$DropLingoBin = Join-Path $DropLingoTools 'rust\bin'
if ((Test-Path "$DropLingoBin\cargo.exe") -and ($env:PATH.Split(';') -notcontains $DropLingoBin)) {
    $env:PATH = "$DropLingoBin;$env:PATH"
}
