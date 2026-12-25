# 保存した xlsx を Excel 本体で開き、修復が要らないこと・数式の結果が同じことを確かめる
param([string]$Path)
$ErrorActionPreference = 'Stop'
$x = New-Object -ComObject Excel.Application
$x.DisplayAlerts = $false
$x.AutomationSecurity = 3
try {
  # CorruptLoad = 0（通常読み込み）。壊れていれば例外になる
  $b = $x.Workbooks.Open($Path, 0, $true, 5, '', '', $true, 2, '', $false, $false, 0, $false, $false, 0)
  "opened: $($b.Name) / sheets: $($b.Worksheets.Count)"
  foreach ($s in $b.Worksheets) {
    "[$($s.Name)] shapes=$($s.Shapes.Count) charts=$($s.ChartObjects().Count) tables=$($s.ListObjects.Count) cf=$($s.Cells.FormatConditions.Count) notes=$($s.Comments.Count) links=$($s.Hyperlinks.Count) protect=$($s.ProtectContents)"
    foreach ($c in $s.UsedRange.Cells) {
      if ($c.HasFormula) {
        $before = $c.Text; $f = $c.Formula2Local; $c.Address($false, $false) + " $f -> $before"
      }
    }
  }
  $old = @{}; foreach ($s in $b.Worksheets) { foreach ($c in $s.UsedRange.Cells) { if ($c.HasFormula) { $old["$($s.Index)!$($c.Address())"] = $c.Text } } }
  $x.CalculateFull()
  $bad = 0; foreach ($s in $b.Worksheets) { foreach ($c in $s.UsedRange.Cells) { if ($c.HasFormula -and $old["$($s.Index)!$($c.Address())"] -ne $c.Text) { $bad++; "DIFF $($c.Address()): $($old["$($s.Index)!$($c.Address())"]) -> $($c.Text)" } } }
  "recalc differences: $bad"
  $b.Close($false)
} finally { $x.Quit(); [void][Runtime.InteropServices.Marshal]::ReleaseComObject($x) }
