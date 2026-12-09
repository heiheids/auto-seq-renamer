# 防重名自添序号器 构建脚本（仅用 rustc + SDK 的 rc.exe，无第三方依赖）
$ErrorActionPreference = "Stop"
$root = $PSScriptRoot

# 1. 查找 SDK 资源编译器 rc.exe
$rc = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin" -Recurse -Filter "rc.exe" -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match "\\x64\\" } |
    Select-Object -First 1 -ExpandProperty FullName
if (-not $rc) { throw "未找到 rc.exe (Windows SDK)" }
Write-Host "rc.exe: $rc"

# 2. 生成图标
$gen = Join-Path $env:TEMP "gen_icon.exe"
rustc --edition 2021 -C opt-level=1 (Join-Path $root "tools\gen_icon.rs") -o $gen
if ($LASTEXITCODE -ne 0) { throw "gen_icon 编译失败" }
& $gen (Join-Path $root "icon.ico")
if ($LASTEXITCODE -ne 0) { throw "图标生成失败" }

# 3. 编译资源
Push-Location $root
try {
    & $rc /nologo /fo app.res app.rc
    if ($LASTEXITCODE -ne 0) { throw "rc 编译失败" }

    # 4. 编译主程序（单文件，零依赖，MSVC 链接器）
    rustc --edition 2021 -C opt-level=2 -C lto -C strip=symbols `
        "-C" "link-arg=$(Join-Path $root 'app.res')" `
        (Join-Path $root "main.rs") `
        -o (Join-Path $root "防重名自添序号器.exe")
    if ($LASTEXITCODE -ne 0) { throw "rustc 编译失败" }
} finally {
    Pop-Location
}

$exe = Join-Path $root "防重名自添序号器.exe"
Remove-Item (Join-Path $root "防重名自添序号器.pdb") -Force -ErrorAction SilentlyContinue
$size = [math]::Round((Get-Item $exe).Length / 1KB, 1)
Write-Host "构建完成: $exe ($size KB)"
