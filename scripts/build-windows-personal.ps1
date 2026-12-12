param(
    [string]$NasmPath,
    [string]$LlvmBin = (Join-Path $env:ProgramFiles 'LLVM\bin'),
    [switch]$RunBridgeTests,
    [string]$TestFilter = 'modules::native_agents::tests'
)
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not $NasmPath) { $NasmPath = (Get-Command nasm.exe -ErrorAction Stop).Source }
if (-not (Test-Path -LiteralPath $NasmPath -PathType Leaf)) { throw 'Informe -NasmPath com o caminho de nasm.exe.' }
if (-not (Test-Path -LiteralPath (Join-Path $LlvmBin 'libclang.dll') -PathType Leaf)) { throw 'LLVM/MSVC com libclang.dll e necessario; informe -LlvmBin.' }
$env:PATH = (Split-Path -Parent $NasmPath) + ';' + $LlvmBin + ';' + $env:PATH
$env:ASM_NASM = $NasmPath
$env:LIBCLANG_PATH = $LlvmBin
$env:CLANG_PATH = Join-Path $LlvmBin 'clang.exe'
$gitPerl = Join-Path $env:ProgramFiles 'Git\usr\bin'
if (Test-Path -LiteralPath (Join-Path $gitPerl 'perl.exe')) { $env:PATH = $gitPerl + ';' + $env:PATH }
$env:CARGO_PROFILE_RELEASE_DEBUG = '0'
$env:CARGO_PROFILE_RELEASE_LTO = 'false'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = '16'
$env:CARGO_INCREMENTAL = '0'
Push-Location -LiteralPath (Join-Path $repoRoot 'src-tauri')
try {
    if ($RunBridgeTests) {
        cargo test --release --lib $TestFilter --locked -j 2 -- --test-threads=1
    } else {
        cargo build --release --bin antigravity-tools --locked -j 2
    }
    if ($LASTEXITCODE -ne 0) { throw ('Cargo terminou com codigo ' + $LASTEXITCODE) }
} finally { Pop-Location }
