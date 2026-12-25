param([string]$Dir)
$x = New-Object -ComObject Excel.Application; $x.DisplayAlerts = $false; $x.AutomationSecurity = 3
try { foreach ($f in Get-ChildItem "$Dir\*.xlsx") { try { $b = $x.Workbooks.Open($f.FullName, 0, $true); $t = ''; foreach ($h in $b.Worksheets.Item(1).Shapes) { if ($h.Type -ne 4) { $t += " $($h.Type)" }; if ($h.HasChart) { $t += ":$($h.Chart.ChartType)" } }; "OK   $($f.BaseName)$t"; $b.Close($false) } catch { "FAIL $($f.BaseName)" } } }
finally { $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
