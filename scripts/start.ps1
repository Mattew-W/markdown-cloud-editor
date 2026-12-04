param(
    [ValidateRange(1, 65535)][int]$ApiPort = 8080,
    [ValidateRange(1, 65535)][int]$WebPort = 8081,
    [switch]$SinglePort
)

$ErrorActionPreference = 'Stop'
if (-not $SinglePort -and $ApiPort -eq $WebPort) {
    throw 'Choose separate API and web ports, or use -SinglePort.'
}
if ($SinglePort -and $PSBoundParameters.ContainsKey('ApiPort')) {
    throw 'Use -WebPort to select the port in single-port mode.'
}

$previousBind = [Environment]::GetEnvironmentVariable('BIND_ADDR', 'Process')
$previousWebBind = [Environment]::GetEnvironmentVariable('MCE_WEB_BIND_ADDR', 'Process')
$previousFrontendDir = [Environment]::GetEnvironmentVariable('MCE_FRONTEND_DIR', 'Process')
$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location -LiteralPath $repoRoot
try {
    if ($SinglePort) {
        $env:BIND_ADDR = "127.0.0.1:$WebPort"
        $env:MCE_WEB_BIND_ADDR = 'off'
    } else {
        $env:BIND_ADDR = "127.0.0.1:$ApiPort"
        $env:MCE_WEB_BIND_ADDR = "127.0.0.1:$WebPort"
    }
    $env:MCE_FRONTEND_DIR = Join-Path $repoRoot 'frontend'
    $metadata = & cargo metadata --locked --no-deps --format-version 1
    if ($LASTEXITCODE) { throw 'Could not read Cargo metadata.' }
    $target = ($metadata | ConvertFrom-Json).target_directory
    & cargo build --locked
    if ($LASTEXITCODE) { throw 'Rust build failed.' }

    Write-Host "Open http://127.0.0.1:$WebPort/  (Ctrl+C to stop)"
    if (-not $SinglePort) { Write-Host "API also available at http://127.0.0.1:$ApiPort/" }
    & (Join-Path $target 'debug/markdown-cloud-editor.exe')
    if ($LASTEXITCODE) { throw "Application exited with code $LASTEXITCODE." }
} finally {
    [Environment]::SetEnvironmentVariable('BIND_ADDR', $previousBind, 'Process')
    [Environment]::SetEnvironmentVariable('MCE_WEB_BIND_ADDR', $previousWebBind, 'Process')
    [Environment]::SetEnvironmentVariable('MCE_FRONTEND_DIR', $previousFrontendDir, 'Process')
    Pop-Location
}
