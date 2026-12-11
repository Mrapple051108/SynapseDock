$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $MyInvocation.MyCommand.Path
$DistDir = Join-Path $Root "dist"
$UiDir = Join-Path $Root "ui"
$UiBuildDir = Join-Path $UiDir "build"
$RustReleaseDir = Join-Path $Root "target\release"

$Vcvars = "C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\VC\Auxiliary\Build\vcvars64.bat"
$Cmake = "D:\CODE\QT\Tools\CMake_64\bin\cmake.exe"
$Ninja = "D:\CODE\QT\Tools\Ninja\ninja.exe"
$QtPrefix = "D:/CODE/QT/6.10.2/msvc2022_64"
$Windeployqt = "D:\CODE\QT\6.10.2\msvc2022_64\bin\windeployqt.exe"

Write-Host "==> [1/4] Building Rust core DLL and CLI (release)..." -ForegroundColor Cyan
Push-Location $Root
try {
    & cargo build --release --workspace
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
} finally {
    Pop-Location
}

Write-Host "==> [2/4] Configuring & building C++ / Qt6 QML GUI..." -ForegroundColor Cyan
$RustDirCmake = $RustReleaseDir -replace '\\', '/'
$NinjaCmake = $Ninja -replace '\\', '/'
$UiSrcCmake = $UiDir -replace '\\', '/'
$UiBuildCmake = $UiBuildDir -replace '\\', '/'

$BuildCmd = "call `"$Vcvars`" && `"$Cmake`" -S `"$UiSrcCmake`" -B `"$UiBuildCmake`" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_MAKE_PROGRAM=`"$NinjaCmake`" -DCMAKE_PREFIX_PATH=`"$QtPrefix`" -DRUST_TARGET_DIR=`"$RustDirCmake`" && `"$Cmake`" --build `"$UiBuildCmake`" --config Release"
& cmd /c $BuildCmd
if ($LASTEXITCODE -ne 0) { throw "CMake/Ninja build failed" }

Write-Host "==> [3/4] Staging binaries into dist/..." -ForegroundColor Cyan
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null
Copy-Item -Force (Join-Path $RustReleaseDir "agent-manage.exe") (Join-Path $DistDir "agent-manage.exe")
Copy-Item -Force (Join-Path $RustReleaseDir "agent_manage_core.dll") (Join-Path $DistDir "agent_manage_core.dll")
Copy-Item -Force (Join-Path $UiBuildDir "agent-manage-gui.exe") (Join-Path $DistDir "agent-manage-gui.exe")

Write-Host "==> [4/4] Running windeployqt..." -ForegroundColor Cyan
$QtBin = "D:\CODE\QT\6.10.2\msvc2022_64\bin"
$env:PATH = "$QtBin;$env:PATH"
& $Windeployqt --release --no-translations --qmldir (Join-Path $UiDir "qml") (Join-Path $DistDir "agent-manage-gui.exe")
if ($LASTEXITCODE -ne 0) { throw "windeployqt failed" }

Write-Host "Build completed successfully! Output staged in: $DistDir" -ForegroundColor Green
