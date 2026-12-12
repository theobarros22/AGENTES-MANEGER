$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$built = Join-Path $repo 'src-tauri\target\release\antigravity-tools.exe'
$installDir = Join-Path $env:LOCALAPPDATA 'Antigravity Tools'
$target = Join-Path $installDir 'antigravity-tools.exe'
$rollbackDir = Join-Path $env:LOCALAPPDATA 'AGENTES-MANEGER\rollback'
function Get-Hash([string]$path) {
    $stream = [IO.File]::OpenRead($path)
    try { [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($stream)).Replace('-', '') }
    finally { $stream.Dispose() }
}
if (-not (Test-Path -LiteralPath $built -PathType Leaf)) { throw 'Executavel compilado ausente.' }
if (-not (Test-Path -LiteralPath $target -PathType Leaf)) { throw 'Instalacao original nao encontrada.' }
New-Item -ItemType Directory -Path $rollbackDir -Force | Out-Null
$backup = Join-Path $rollbackDir 'antigravity-tools-5.0.6-original.exe'
if (-not (Test-Path -LiteralPath $backup)) { Copy-Item -LiteralPath $target -Destination $backup }
if ((Get-Hash $backup) -ne (Get-Hash $target)) { throw 'A copia de reversao nao corresponde ao executavel instalado; interrompendo.' }
$staged = Join-Path $installDir 'antigravity-tools.exe.next'
Copy-Item -LiteralPath $built -Destination $staged -Force
if ((Get-Hash $built) -ne (Get-Hash $staged)) { throw 'Copia da nova compilacao nao validada.' }
Get-Process -Name 'antigravity-tools' -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $target } | ForEach-Object {
    Stop-Process -Id $_.Id -ErrorAction Stop
    $_.WaitForExit(5000) | Out-Null
}
try {
    Copy-Item -LiteralPath $staged -Destination $target -Force
    if ((Get-Hash $built) -ne (Get-Hash $target)) { throw 'Verificacao do executavel instalado falhou.' }
} catch {
    Copy-Item -LiteralPath $backup -Destination $target -Force
    Start-Process -FilePath $target
    throw
}
$shell = New-Object -ComObject WScript.Shell
foreach ($folder in @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs'))) {
    $shortcut = $shell.CreateShortcut((Join-Path $folder 'AGENTES MANEGER.lnk'))
    $shortcut.TargetPath = $target
    $shortcut.WorkingDirectory = $installDir
    $shortcut.Description = 'Gerenciador pessoal de contas Antigravity, Claude Code e Codex'
    $shortcut.Save()
    $old = Join-Path $folder 'Antigravity Tools.lnk'
    if (Test-Path -LiteralPath $old -PathType Leaf) {
        $oldShortcut = $shell.CreateShortcut($old)
        if ($oldShortcut.TargetPath -eq $target) { Remove-Item -LiteralPath $old -Force }
    }
}
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
Set-ItemProperty -LiteralPath $run -Name 'AGENTES MANEGER' -Value ('"' + $target + '" --minimized')
$oldRun = (Get-ItemProperty -LiteralPath $run -Name 'Antigravity Tools' -ErrorAction SilentlyContinue).'Antigravity Tools'
if ($oldRun -and $oldRun.Contains($target)) { Remove-ItemProperty -LiteralPath $run -Name 'Antigravity Tools' }
$uninstall = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Antigravity Tools'
if (Test-Path -LiteralPath $uninstall) { Set-ItemProperty -LiteralPath $uninstall -Name 'DisplayName' -Value 'AGENTES MANEGER' }
Start-Process -FilePath $target
Write-Output ('Instalado: ' + $target)
Write-Output ('Rollback: ' + $backup)
Write-Output ('SHA256: ' + (Get-Hash $target))
