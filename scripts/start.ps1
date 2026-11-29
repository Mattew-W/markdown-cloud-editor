param(
    [ValidateRange(1, 65535)][int]$ApiPort = 8080,
    [ValidateRange(1, 65535)][int]$WebPort = 8081
)

$ErrorActionPreference = 'Stop'
if ($ApiPort -eq $WebPort) { throw 'Choose separate API and web ports.' }
$previousBind = $env:BIND_ADDR
$web = $null
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    $env:BIND_ADDR = "127.0.0.1:$ApiPort"
    $metadata = & cargo metadata --locked --no-deps --format-version 1
    if ($LASTEXITCODE) { throw 'Could not read Cargo metadata.' }
    $target = ($metadata | ConvertFrom-Json).target_directory
    & cargo build --locked
    if ($LASTEXITCODE) { throw 'Rust build failed.' }

    $node = Get-Command node -CommandType Application | Select-Object -First 1
    $web = Start-Process -FilePath $node.Source -PassThru -WindowStyle Hidden -ArgumentList @(
        'scripts/serve.mjs', 'frontend', "http://127.0.0.1:$ApiPort", "$WebPort"
    )
    Start-Sleep -Milliseconds 500
    if ($web.HasExited) { throw "Could not start the web server on port $WebPort." }
    Write-Host "Open http://127.0.0.1:$WebPort/  (Ctrl+C to stop)"
    & (Join-Path $target 'debug/markdown-cloud-editor.exe')
    if ($LASTEXITCODE) { throw "API exited with code $LASTEXITCODE." }
} finally {
    if ($web -and !$web.HasExited) { $web.Kill(); $web.WaitForExit() }
    $env:BIND_ADDR = $previousBind
    Pop-Location
}
