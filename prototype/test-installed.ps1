# Installs the prototype for this user, then tests the installed copy. Takes about a minute.
# Clicks are sent through COM, the way Windows sends them. A real click on a button is still a manual check.
$ErrorActionPreference = 'Stop'
$setup = 'C:\tmp\prtray-target\release\bundle\nsis\Yepbar Prototype_0.0.1_x64-setup.exe'
$dir = Join-Path $env:LOCALAPPDATA 'Yepbar Prototype'
$log = Join-Path $env:LOCALAPPDATA 'yepbar.prototype\logs\prototype.log'
$failed = 0

Add-Type @'
using System; using System.Runtime.InteropServices;
[ComImport, Guid("53E31837-6600-4A81-9395-75CFFE746F94"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IActivate { void Activate([MarshalAs(UnmanagedType.LPWStr)] string app, [MarshalAs(UnmanagedType.LPWStr)] string args, IntPtr data, uint count); }
public static class Click {
  public static void Send(string args) {
    var t = Type.GetTypeFromCLSID(new Guid("6B1D7C52-3F0E-4E4B-9C57-52B0A3D9E1F4"));
    var o = Activator.CreateInstance(t);
    ((IActivate)o).Activate("yepbar.prototype", args, IntPtr.Zero, 0);
    Marshal.ReleaseComObject(o);
  }
}
'@

function Test-That($name, $ok) { if ($ok) { "PASS  $name" } else { "FAIL  $name"; $script:failed++ } }
function Get-App { @(Get-Process yepbar-prototype -ErrorAction Ignore) }
function Send-App([string[]]$a) { Start-Process $exe -ArgumentList $a -Wait; Start-Sleep -Milliseconds 1200 }
function Get-NewLog { if (Test-Path $log) { (Get-Content $log | Select-Object -Skip $script:mark) -join "`n" } }
function Set-Mark { $script:mark = if (Test-Path $log) { @(Get-Content $log).Count } else { 0 } }
function Get-MB {
  $all = Get-CimInstance Win32_Process; $ids = @((Get-App).Id); $n = 0
  while ($ids.Count -ne $n) { $n = $ids.Count; $ids = @($ids + @($all | Where-Object { $ids -contains $_.ParentProcessId } | ForEach-Object ProcessId) | Sort-Object -Unique) }
  $kb = (Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess } | Measure-Object WorkingSetPrivate -Sum).Sum
  '{0:N0} MB in {1} processes' -f ($kb / 1MB), $ids.Count
}

$old = Join-Path $dir 'yepbar-prototype.exe'
if (Get-App) { Start-Process $old -ArgumentList '--quit' -Wait; Start-Sleep 2 }
if (Get-App) { 'A copy is still running. Quit it from the tray first.'; exit 1 }
Start-Process $setup -ArgumentList '/S' -Wait
$exe = (Get-ChildItem $dir -Filter 'yepbar-prototype.exe').FullName
Test-That "installed to $dir" ([bool]$exe)

Set-Mark; Start-Process $exe; Start-Sleep 3
Test-That 'starts, registers and listens' ((Get-NewLog) -match 'register Ok\(Ok\(\(\)\)\)' -and (Get-NewLog) -match 'listening Ok\(Ok\(\(\)\)\)')
"      memory, panel never opened: $(Get-MB)"
Send-App '--count', '3'
Test-That 'tray icon and tooltip change at run time' ((Get-NewLog) -match 'count=3 .*icon_ok=true tip_ok=true')

Set-Mark; Send-App '--open'; Start-Sleep 2
Test-That 'panel opens' ((Get-NewLog) -match 'panel open reused=false')
"      memory, panel open: $(Get-MB)"
Send-App '--hide'; "      memory, panel hidden: $(Get-MB)"
Send-App '--open'; Send-App '--destroy'; Start-Sleep 2
"      memory, panel destroyed: $(Get-MB)"
Test-That 'destroying the panel does not end the app' ((Get-App).Count -eq 1)

Set-Mark; Send-App '--toast'
Test-That 'Windows accepts two notifications' (([regex]::Matches((Get-NewLog), 'toast shown')).Count -eq 2)
[Click]::Send('approve|gate-1'); Start-Sleep 2
Test-That 'click while running reaches the same process' ((Get-NewLog) -match 'click action=approve item=gate-1' -and (Get-App).Count -eq 1)
[Click]::Send('approve|not-an-item'); Start-Sleep 1
Test-That 'click naming an unknown item is ignored' ((Get-NewLog) -match 'click ignored')

Set-Mark; Send-App '--withdraw'
Test-That 'notifications can be withdrawn' (([regex]::Matches((Get-NewLog), 'withdraw \S+ Ok')).Count -eq 2)
Send-App '--toast'
Send-App '--quit'; Start-Sleep 1
Test-That 'quits' (-not (Get-App))
Set-Mark; $t = [Diagnostics.Stopwatch]::StartNew(); [Click]::Send('reject|gate-2'); $ms = $t.ElapsedMilliseconds; Start-Sleep 3
$new = Get-NewLog
Test-That "click after quitting starts the app ($ms ms)" ($new -match 'start from_click=true' -and $new -match 'click action=reject item=gate-2')
Test-That 'and opens the panel' ($new -match 'panel open')
'----- log'; Get-Content $log -Tail 40
"----- $failed failed. The app is still running, showing a Reject question."
