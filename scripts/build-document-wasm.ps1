$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

if ((wasm-bindgen --version) -ne 'wasm-bindgen 0.2.129') {
    throw '需要 wasm-bindgen-cli 0.2.129，请运行 cargo install wasm-bindgen-cli --version 0.2.129 --locked。'
}

Push-Location $root
try {
    cargo build --locked --release --target wasm32-unknown-unknown -p document-wasm
    if ($LASTEXITCODE -ne 0) { throw 'WASM 编译失败。' }
    wasm-bindgen --target web --no-typescript --out-dir frontend/vendor/document-wasm `
        --out-name document_wasm target/wasm32-unknown-unknown/release/document_wasm.wasm
    if ($LASTEXITCODE -ne 0) { throw '生成 WASM 浏览器绑定失败。' }
} finally {
    Pop-Location
}
