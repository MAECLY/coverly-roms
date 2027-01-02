# Copies to a device on real disks of the formats of Windows: VHD files, that
# are detached while they are in use, as a card that is pulled out
# (crates/coverly-core/tests/devices_images.rs).
#
#   $env:CI = 'true'; $env:COVERLY_IMAGES_KINDS = 'ntfs,fat32,exfat'
#   pwsh scripts/dev/device-copy-vhd.ps1 TEST_PROGRAM [TEST_NAME]
#
# TEST_PROGRAM is built before. Only for the runner of CI, as administrator:
# it stops if CI is not set. It touches only the disks it made, and detaches
# them also when it fails.
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not $env:CI) { throw 'device-copy-vhd: only for CI (CI is not set)' }

# Does it again for a while: the system may be busy with a disk for a moment.
function Wait-For([scriptblock]$What, [string]$Name) {
  for ($n = 0; $n -lt 60; $n++) {
    try { $got = & $What } catch { $got = $null }
    if ($got) { return $got }
    Start-Sleep -Milliseconds 250
  }
  throw "device-copy-vhd: $Name did not happen"
}

function Invoke-Diskpart([string[]]$Lines) {
  $script = New-TemporaryFile
  try {
    Set-Content -Path $script -Value $Lines -Encoding ascii
    $said = diskpart /s $script.FullName
    if ($LASTEXITCODE -ne 0) { throw "diskpart: $($said -join "`n")" }
  } finally { Remove-Item $script }
}

# What the tests ask for, on one of our disks.
function Invoke-Disk([string]$Do, [string]$Name, [string[]]$More) {
  $img = Join-Path $env:COVERLY_IMAGES_DIR "$Name.vhd"
  switch ($Do) {
    'new' {
      $kind, $mb = $More
      if ($kind -notin 'ntfs', 'fat32', 'exfat') {
        throw "device-copy-vhd: Windows cannot make a disk of the format $kind"
      }
      if (Test-Path $img) { Remove-Item $img }
      # As many clusters as FAT32 needs, on a card so small.
      $unit = if ($kind -eq 'fat32' -and [int]$mb -lt 1000) { 'unit=512' } else { '' }
      Invoke-Diskpart @(
        "create vdisk file=`"$img`" maximum=$mb type=expandable"
        'attach vdisk'
        'create partition primary'
        "format fs=$kind $unit label=CARD quick"
        'detach vdisk'
      )
    }
    'put' {
      $at = $More[0]
      $access = if ($More.Count -gt 1 -and $More[1] -eq 'ro') { 'ReadOnly' } else { 'ReadWrite' }
      Mount-DiskImage -ImagePath $img -Access $access -NoDriveLetter | Out-Null
      $volume = Wait-For -Name "the volume of $Name" -What {
        $number = (Get-DiskImage -ImagePath $img).Number
        $parts = Get-Partition -DiskNumber $number
        $parts.AccessPaths | Where-Object { $_ -like '\\?\Volume{*' } | Select-Object -First 1
      }
      $said = mountvol $at $volume
      if ($LASTEXITCODE -ne 0) { throw "mountvol: $said" }
      Wait-For -Name "the folder of $Name" -What { [IO.Directory]::GetFileSystemEntries($at) | Out-Null; $true } | Out-Null
      Set-Content -Path "$img.at" -Value $at
    }
    'pull' {
      # Its folder is an empty one again, as a letter that is free. Else
      # Windows would know the disk by every folder where it ever was.
      $at = Get-Content "$img.at"
      $said = mountvol $at /D
      if ($LASTEXITCODE -ne 0) { throw "mountvol: $said" }
      # Its files may be open: they fail from now on.
      Dismount-DiskImage -ImagePath $img | Out-Null
      Wait-For -Name "the pull of $Name" -What { -not (Get-DiskImage -ImagePath $img).Attached } | Out-Null
    }
    default { throw "device-copy-vhd: what is $Do?" }
  }
}

if ($env:COVERLY_IMAGES_DIR) {
  Invoke-Disk -Do $args[0] -Name $args[1] -More @($args | Select-Object -Skip 2)
  exit 0
}

$program = (Resolve-Path $args[0]).Path
$rest = @($args | Select-Object -Skip 1)
$admin = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
if (-not $admin.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
  throw 'device-copy-vhd: needs an administrator'
}
foreach ($tool in 'diskpart', 'mountvol', 'Mount-DiskImage', 'Get-Partition') {
  if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
    throw "device-copy-vhd: this runner lacks $tool"
  }
}

$base = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { $env:TEMP }
$work = Join-Path $base "coverly-cards-$PID"
New-Item -ItemType Directory -Path "$work\images", "$work\tmp" | Out-Null
$code = 1
try {
  $env:COVERLY_IMAGES_DIR = "$work\images"
  $env:COVERLY_IMAGES_TOOL = $PSCommandPath
  $env:TEMP = "$work\tmp"
  $env:TMP = "$work\tmp"
  $env:RUST_BACKTRACE = '1'
  & $program --ignored --nocapture --test-threads=1 @rest
  $code = $LASTEXITCODE
} finally {
  foreach ($img in Get-ChildItem "$work\images" -Filter *.vhd) {
    if ((Get-DiskImage -ImagePath $img.FullName).Attached) {
      Dismount-DiskImage -ImagePath $img.FullName | Out-Null
    }
  }
  # Never through a folder that would still lead to a disk.
  Remove-Item "$work\images" -Recurse -Force -ErrorAction SilentlyContinue
}
exit $code
