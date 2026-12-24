# Installs "Yepbar Test" for this user and checks the installed copy against the imitation of Azure DevOps.
# It has its own name, settings and registry keys, contacts only 127.0.0.1, and is removed at the end.
#
# Build first (set CARGO_TARGET_DIR if you use one):
#   pnpm --dir ui build
#   pnpm --dir app tauri build --features test-server --config src-tauri/tauri.test.conf.json
#   cargo build -p yepbar-azure-devops --example fake-server
#
# Clicks are sent through COM, the way Windows sends them. Pressing a real button is a manual check.
param([switch]$Keep)
$ErrorActionPreference = 'Stop'
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot '..\target' }
$id = 'io.github.ianlee74.yepbar.test'
$clsid = '{0C5D2C0B-8E0D-4C2C-9B0A-6D5B8C1F7E43}'
$dir = Join-Path $env:LOCALAPPDATA 'Yepbar Test'
$exe = Join-Path $dir 'yepbar.exe'
$data = (Join-Path $env:APPDATA $id), (Join-Path $env:LOCALAPPDATA $id)
$log = Join-Path $data[1] 'logs\yepbar.log'
$temp = [IO.Path]::GetTempPath()
$writes = Join-Path $temp 'yepbar-test-writes.txt'
$mine = 'azure-devops/a1/approval/11111111-1111-4111-8111-111111111111'
$group = 'azure-devops/a1/approval/33333333-3333-4333-8333-333333333333'
$script:failed = 0; $script:mark = 0

Add-Type @"
using System; using System.Runtime.InteropServices;
[ComImport, Guid("53E31837-6600-4A81-9395-75CFFE746F94"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IActivate { void Activate([MarshalAs(UnmanagedType.LPWStr)] string app, [MarshalAs(UnmanagedType.LPWStr)] string args, IntPtr data, uint count); }
public static class Click { public static void Send(string args) {
  var o = Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("$clsid")));
  ((IActivate)o).Activate("$id", args, IntPtr.Zero, 0); Marshal.ReleaseComObject(o); } }
"@

function Test-That($name, $ok) { if ($ok) { "PASS  $name" } else { "FAIL  $name"; $script:failed++ } }
function Get-App { @(Get-Process yepbar -ErrorAction Ignore | Where-Object Path -eq $exe) }
function Get-Log { if (Test-Path $log) { @(Get-Content $log | Select-Object -Skip $script:mark) -join "`n" } else { '' } }
function Set-Mark { $script:mark = if (Test-Path $log) { @(Get-Content $log).Count } else { 0 } }
# Waits for a line instead of sleeping for a guessed time.
function Wait-Log($pattern, $seconds = 15) {
  $until = (Get-Date).AddSeconds($seconds)
  while ((Get-Date) -lt $until) { if ((Get-Log) -match $pattern) { return $true }; Start-Sleep -Milliseconds 200 }
  $false
}
function Send-App([string[]]$a) { Start-Process $exe -ArgumentList (@('--test') + $a) -Wait }
function Get-State { Set-Mark; Send-App 'state'; [void](Wait-Log 'test state'); Get-Log }
function Get-Writes { Start-Sleep -Milliseconds 600; if (Test-Path $writes) { @(Get-Content $writes) } else { @() } }
function Get-MB {
  $all = Get-CimInstance Win32_Process; $ids = @((Get-App).Id); $n = 0
  while ($ids.Count -ne $n) { $n = $ids.Count; $ids = @($ids + @($all | Where-Object { $ids -contains $_.ParentProcessId } | ForEach-Object ProcessId) | Sort-Object -Unique) }
  $kb = (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess } | Measure-Object WorkingSetPrivate -Sum).Sum
  '{0:N0} MB in {1} processes' -f ($kb / 1MB), $ids.Count
}

if (Get-App) { Send-App 'quit'; Start-Sleep 2 }
$data | Where-Object { Test-Path $_ } | ForEach-Object { Remove-Item $_ -Recurse -Force }
Remove-Item (Join-Path $temp 'yepbar-test-stop.txt') -ErrorAction Ignore
$server = Start-Process (Join-Path $target 'debug\examples\fake-server.exe') -PassThru -WindowStyle Hidden
New-Item -ItemType Directory -Force $data[0] | Out-Null
@'
{ "schemaVersion": 1,
  "accounts": [{ "id": "a1", "provider": "azure-devops", "name": "Contoso", "organization": "contoso", "signIn": "azure-cli" }],
  "sources": [{ "id": "s1", "account": "a1", "project": "My Project" }],
  "app": { "pollSeconds": 15, "checkForUpdates": false } }
'@ | Set-Content (Join-Path $data[0] 'settings.json')

$setup = @(Get-ChildItem (Join-Path $target 'release\bundle\nsis') -Filter 'Yepbar Test_*-setup.exe' | Sort-Object LastWriteTime -Descending)[0].FullName
Start-Process $setup -ArgumentList '/S' -Wait
Test-That 'installs without administrator rights' (Test-Path $exe)

Start-Process $exe -ArgumentList '--at-sign-in'
Test-That 'registers and listens for notification clicks' (Wait-Log 'notifications registered=Ok\(\(\)\) listening=Ok\(\(\)\)')
Test-That 'the count is one PR and two approvals' (Wait-Log 'tray face=3 warn=false .*ok=true')
Test-That 'the first look gives one summary' (Wait-Log 'notify summary')
Test-That 'starting at sign-in opens nothing' ((Get-Log) -notmatch 'panel open')
"      memory, never opened: $(Get-MB)"

Set-Mark; Send-App 'open'
Test-That 'the panel opens' (Wait-Log 'panel open reused=false')
Start-Sleep 2; "      memory, panel open: $(Get-MB)"
Test-That 'an open panel reads details' (Wait-Log '/policy/evaluations 200')

Set-Mark; [Click]::Send("approve|$mine")
Test-That 'a click finds its item' (Wait-Log 'click: approve found=true')
Start-Sleep 1
Test-That 'it opens the question, checked' ((Get-State) -match 'ApproveGate checking=false error=None')
Test-That 'and sends nothing' (@(Get-Writes).Count -eq 0)
Set-Mark; Send-App 'confirm'
Test-That 'confirming sends the approval' (Wait-Log 'action ApproveGate .*-> done')
Test-That 'the count goes down' (Wait-Log 'tray face=2 ')
Send-App 'confirm'
$w = @(Get-Writes)
Test-That 'one write, to the right place' ($w.Count -eq 1 -and $w[0] -match '^PATCH .*/pipelines/approvals .*11111111.*"approved"')

Set-Mark; [Click]::Send('approve|azure-devops/a1/approval/not-real')
Test-That 'a click on an unknown item is refused' (Wait-Log 'found=false')
[Click]::Send('delete|<x>'); Start-Sleep 1
Test-That 'a click with an unknown action only opens the panel' ((Get-State) -match 'dialog=None')

Set-Mark; Send-App 'quit'; Start-Sleep 1
Test-That 'quits' (-not (Get-App))
Set-Mark; [Click]::Send("reject|$group")
Test-That 'a click starts the app again and finds the item' (Wait-Log 'click: reject found=true' 30)
Start-Sleep 1
Test-That 'nothing is notified twice after a restart' ((Get-Log) -notmatch 'notify (items|summary)')
Test-That 'it asks before rejecting' ((Get-State) -match 'RejectGate checking=false')
Set-Mark; Send-App 'confirm'
Test-That 'no reason, no rejection' ((Wait-Log 'A reason is required') -and @(Get-Writes).Count -eq 1)
Set-Mark; Send-App 'confirm', 'NotToday'
Test-That 'with a reason it is sent once' ((Wait-Log 'action RejectGate .*-> done') -and @(Get-Writes).Count -eq 2)

Set-Mark; Send-App 'autostart'
Test-That 'starting at sign-in can be turned on' (Wait-Log 'test autostart true on=Some\(true\)')
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$starts = { @((Get-ItemProperty $run).PSObject.Properties | Where-Object Value -like "*$exe*") }
Test-That 'Windows will start it quietly' ((& $starts).Count -eq 1 -and (& $starts)[0].Value -match '--at-sign-in')

$all = Get-Content $log -Raw
Test-That 'the log holds no token, title or reason' ($all -notmatch 'test-only|Basic |Title 1|NotToday')

if ($Keep) { 'Left running. The fake server stops by itself after five minutes.' }
else {
  Send-App 'quit'; Start-Sleep 1
  Set-Content (Join-Path $temp 'yepbar-test-stop.txt') 'stop'
  Start-Process (Join-Path $dir 'uninstall.exe') -ArgumentList '/S', "_?=$dir" -Wait
  Test-That 'uninstalling removes what it registered' (-not (Test-Path "HKCU:\Software\Classes\CLSID\$clsid") -and -not (Test-Path "HKCU:\Software\Classes\AppUserModelId\$id") -and -not (Test-Path $exe) -and (& $starts).Count -eq 0)
  Remove-Item $dir -Recurse -Force -ErrorAction Ignore
  $data | Where-Object { Test-Path $_ } | ForEach-Object { Remove-Item $_ -Recurse -Force }
}
if ($script:failed) { '----- log'; $all }
"----- $($script:failed) failed"
exit $script:failed
