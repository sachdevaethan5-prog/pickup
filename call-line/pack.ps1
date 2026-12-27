# Makes pickup-calls.msix from a release build (cargo build --release). Needs makeappx.exe, which comes with the Windows SDK
# and with Microsoft's NuGet package Microsoft.Windows.SDK.BuildTools.
param([string]$MakeAppx)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
if (-not $MakeAppx) {
  $MakeAppx = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\makeappx.exe" -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1 -ExpandProperty FullName
}
if (-not $MakeAppx) { throw 'makeappx.exe is missing. Install the Windows SDK, or pass its path with -MakeAppx.' }
Copy-Item target\release\pickup-line.exe package\ -Force
& $MakeAppx pack /o /d package /p pickup-calls.msix | Select-Object -Last 2
if ($LASTEXITCODE) { throw "makeappx failed ($LASTEXITCODE)" }
