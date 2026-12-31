# Installs the installer silently, exports a short film, uninstalls again. Meant for CI:
# it installs into the account it runs in.
#   packaging\windows\test-installer.ps1 dist\clint-…-setup.exe
param([Parameter(Mandatory)][string]$Installer)
$ErrorActionPreference = 'Stop'
function Run($program, $arguments) {
    $process = Start-Process $program $arguments -PassThru
    if (-not $process.WaitForExit(300000)) { $process.Kill(); throw "$program did not finish" }
    if ($process.ExitCode -ne 0) { throw "$program failed: $($process.ExitCode)" }
}

$folder = "$env:LOCALAPPDATA\Programs\Clint"
$shortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Clint.lnk"
$work = Join-Path $env:TEMP "clint-test"
New-Item $work -ItemType Directory -Force | Out-Null
$project = "$work\project.clint"
Set-Content $project '{}'

Run (Resolve-Path $Installer) '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER'
if (-not (Test-Path $shortcut)) { throw 'no entry in the start menu' }
# Code signing asks for the same product name and version everywhere.
if ((Split-Path $Installer -Leaf) -notmatch '^clint-(.+)-windows-') { throw "no version in the name of $Installer" }
$version = $Matches[1]
foreach ($file in (Resolve-Path $Installer).Path, "$folder\clint.exe") {
    $info = (Get-Item $file).VersionInfo
    # Inno Setup pads its texts with spaces.
    if ("$($info.ProductName)".Trim() -ne 'Clint') { throw "${file}: product name '$($info.ProductName)'" }
    if ("$($info.ProductVersion)".Trim() -ne $version) { throw "${file}: product version '$($info.ProductVersion)', not $version" }
}
$command = 'HKCU:\Software\Classes\Clint.Project\shell\open\command'
if ((Get-ItemProperty $command).'(default)' -ne "`"$folder\clint.exe`" `"%1`"") { throw 'projects do not open by double-click' }
foreach ($file in 'LICENSE', 'FFMPEG', 'FFMPEG-LICENSE', 'WHISPER', 'WHISPER-LICENSE', 'THIRD_PARTY_LICENSES') {
    if (-not (Test-Path "$folder\licenses\$file.txt")) { throw "$file.txt is missing" }
}
if (-not (Test-Path "$folder\whisper-cli.exe")) { throw 'the Whisper program is missing' }
if (Get-ChildItem $folder -Recurse -Filter 'ggml*.bin') { throw 'the speech model must not be in the package' }
& "$folder\whisper-cli.exe" -h | Out-Null
if ($LASTEXITCODE -ne 0) { throw 'the Whisper program does not run' }

# Only the installed files may be used, not a Rust or FFmpeg of the build computer.
$env:PATH = "$env:SystemRoot\System32;$env:SystemRoot"
& "$folder\ffmpeg.exe" -v error -y -f lavfi -i testsrc2=size=1280x720:rate=30 -f lavfi -i sine -t 2 `
    -c:v mpeg4 -q:v 4 -pix_fmt yuv420p -c:a aac "$work\clip.mp4"
if ($LASTEXITCODE -ne 0) { throw 'the ffmpeg program does not run' }
Run "$folder\clint.exe" "--export `"$work\film.mp4`" `"$work\clip.mp4`""
$report = & "$folder\ffmpeg.exe" -hide_banner -i "$work\film.mp4" -f null - 2>&1 | Out-String
$report
if ($report -notmatch 'Video: h264.*1920x1080' -or $report -notmatch 'Audio: aac') { throw 'the film is not as expected' }

$env:CLINT_SOUND = 'off'
Run "$folder\clint.exe" "--measure `"$work\clip.mp4`""

Run "$folder\unins000.exe" '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART'
# The uninstaller finishes from a copy of itself.
for ($i = 0; $i -lt 30 -and (Test-Path $folder); $i++) { Start-Sleep 1 }
if (Test-Path $folder) { throw "$folder is still there" }
if (Test-Path $shortcut) { throw 'the start menu entry is still there' }
if (Test-Path $command) { throw 'projects are still assigned to the app' }
if (-not (Test-Path $project)) { throw 'a project was deleted' }
"PACKAGE OK: $Installer"
