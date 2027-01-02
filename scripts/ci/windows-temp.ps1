# Puts the temporary folder of the tests on D:, the disk where the runner has
# the repository. The one of the system (C:) is very slow to write, and our
# tests flush to disk all the time.
#
# TEMP stays a short name with a `~` (C:\Users\RUNNER~1\... is one): a path
# that is not the one Windows gives back is a case worth testing. And it must be
# NTFS, as the disks of our users: for some weeks of 2026 D: was ReFS, and GitHub
# may do it again (actions/runner-images#15315). If not, C: stays. No protection
# of the system is changed.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not $env:CI) { throw 'windows-temp: only for CI (CI is not set)' }
Get-Volume | Where-Object DriveLetter | Sort-Object DriveLetter |
  ForEach-Object { Write-Output "$($_.DriveLetter): $($_.FileSystem)" }
$disk = Get-Volume -DriveLetter D -ErrorAction SilentlyContinue
if (-not $disk -or $disk.FileSystem -ne 'NTFS') {
  Write-Output '::warning::D: is not an NTFS disk here: the tests use the temporary folder of C:, which is slow'
  exit 0
}

fsutil 8dot3name set D: 0
if ($LASTEXITCODE -ne 0) { throw 'windows-temp: fsutil could not turn short names on for D:' }
$folder = New-Item -ItemType Directory -Force 'D:\runneradmin-temp'
$short = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($folder.FullName).ShortPath
if ($short -notmatch '~') { throw "windows-temp: $short is not a short name" }
"TEMP=$short", "TMP=$short" | Out-File -FilePath $env:GITHUB_ENV -Encoding utf8 -Append
Write-Output "TEMP was $env:TEMP and is $short"
