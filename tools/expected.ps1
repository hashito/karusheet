# Excel 本体に tests/formulas.txt を計算させて tests/expected.tsv を作る（Excel が必要）
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$xl = New-Object -ComObject Excel.Application
try {
  $xl.DisplayAlerts = $false
  $wb = $xl.Workbooks.Add(); $ws = $wb.Worksheets.Item(1)
  while ($wb.Worksheets.Count -gt 1) { $wb.Worksheets.Item(2).Delete() }
  $r = 1
  foreach ($l in [IO.File]::ReadAllLines("$root\tests\data.tsv")) {
    $c = 1
    foreach ($v in $l.Split("`t")) { if ($v -ne '') { $ws.Cells.Item($r, $c).Formula = [string]$v }; $c++ }
    $r++
  }
  $out = New-Object Collections.Generic.List[string]
  $cell = $ws.Range('Z40')
  foreach ($f in [IO.File]::ReadAllLines("$root\tests\formulas.txt")) {
    if ($f -eq '' -or $f.StartsWith('#')) { continue }
    $cell.Clear() | Out-Null
    try {
      $cell.Formula2 = "=$f"
      $v = $cell.Value2
      $t = if ($null -eq $v) { 'e:' } elseif ($v -is [string]) { 's:' + $v } elseif ($v -is [bool]) { 'b:' + $v.ToString().ToUpper() } elseif ($v -is [int]) { 'x:' + $cell.Text } else { 'n:' + $v.ToString('R', [Globalization.CultureInfo]::InvariantCulture) }
    } catch { $t = '!:' }
    $out.Add("$f`t$t")
  }
  [IO.File]::WriteAllLines("$root\tests\expected.tsv", $out)
  "version $($xl.Version) build $($xl.Build), $($out.Count) formulas, rejected: $(($out | Where-Object { $_.EndsWith('!:') }).Count)"
  $wb.Close($false)
} finally { $xl.Quit(); [Runtime.InteropServices.Marshal]::ReleaseComObject($xl) | Out-Null }
