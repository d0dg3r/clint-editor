# Builds the Windows installer for this computer's architecture into dist\.
#   packaging\windows\package.ps1 [-SkipBuild]
# Needs CMake and the MSVC build tools for the Whisper program, Inno Setup 6, and Git for
# Windows for the shell scripts. The environment variable CLINT_VERSION overrides the version
# of Cargo.toml.
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Set-Location "$PSScriptRoot\..\.."

$app = @{}
Get-Content packaging\app.env | Where-Object { $_ -match '^(\w+)="(.*)"$' } | ForEach-Object { $app[$Matches[1]] = $Matches[2] }

# Git's bash, not the one of WSL.
$bash = Join-Path (Split-Path (Split-Path (Get-Command git).Source)) 'bin\bash.exe'
$version = & $bash packaging/version.sh
$arm = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64'
$suffix, $innoArchitecture = if ($arm) { 'arm64', 'arm64' } else { 'x64', 'x64compatible' }

if (-not $SkipBuild) {
    # The C runtime goes into the program, so nobody has to install it.
    # The bigger stack is for the build script of ffmpeg-sys-next, which overflows the default
    # 1 MB on ARM. Without --target, cargo uses these flags for build scripts too.
    $env:RUSTFLAGS = '-C target-feature=+crt-static -C link-arg=/STACK:8388608'
    cargo xtask fetch-ffmpeg
    cargo xtask fetch-whisper
    cargo build --locked --release --package clint
}

$whisper = 'third_party\whisper\whisper-cli.exe'
if (-not (Test-Path $whisper)) { throw "$whisper is missing: cargo xtask fetch-whisper" }

$stage = "$PWD\target\package-windows"
Remove-Item $stage -Recurse -Force -ErrorAction Ignore
New-Item $stage -ItemType Directory | Out-Null
Copy-Item target\release\clint.exe $stage
Copy-Item third_party\ffmpeg\bin\*.dll $stage
Copy-Item third_party\ffmpeg\bin\ffmpeg.exe $stage
Copy-Item $whisper $stage
Copy-Item assets\icons\clint.ico $stage
& $bash packaging/notices.sh target/package-windows/licenses

$iscc = @(
    (Get-Command iscc -ErrorAction Ignore).Source
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) { throw 'Inno Setup 6 is missing: https://jrsoftware.org/isdl.php' }

& $iscc /Qp `
    "/DAppName=$($app.APP_NAME)" "/DAppVersion=$version" "/DPublisher=$($app.PUBLISHER)" `
    "/DHomepage=$($app.HOMEPAGE)" "/DWindowsId=$($app.WINDOWS_ID)" "/DArchitecture=$innoArchitecture" `
    "/DStage=$stage" "/DOutputDir=$PWD\dist" "/DOutputName=$($app.PACKAGE)-$version-windows-$suffix-setup" `
    packaging\windows\installer.iss
Get-ChildItem dist
