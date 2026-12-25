<#
  Microsoft Store 用のスクリーンショットを撮る（日本語・英語 各 4 枚）
  使い方: .\scripts\store-screenshots.ps1            （先に cargo build --release）
          .\scripts\store-screenshots.ps1 -Lang en
  - 中身は「かる AI 操作」の画面なし実行（ai --headless --script）で作って .xlsx に保存する
  - それを本物のウィンドウで開き、ai screenshot でウィンドウを PNG にする
  - やりたいこと検索の場面だけは、AI からは開けない（画面の操作）ので、アプリの --shot 実行で
    Alt+Q と文字を本物のキー入力と同じ経路に通して開き、同じ描画で PNG にする（ウィンドウは表示しない）
  - 設定・最近使ったファイルを汚さないよう、LOCALAPPDATA を作業フォルダに向けて起動する
  - 閉じるのは自分で起動したプロセスだけ
  - データはすべて架空。アイコン バー（タブの帯）は出さない（既定のまま）
  - 出力: store/screenshots/<ja|en>/01-table.png 02-chart.png 03-search.png 04-format.png
#>
param(
  [string[]] $Lang = @('ja', 'en'),
  [int] $Width = 1440,
  [int] $Height = 900
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2
[Console]::OutputEncoding = [Text.Encoding]::UTF8

$Root = Split-Path -Parent $PSScriptRoot
$Exe = Join-Path $Root 'target\release\karusheet.exe'
if (-not (Test-Path $Exe)) { throw "見つかりません: $Exe （先に cargo build --release）" }
$Work = Join-Path ([IO.Path]::GetTempPath()) 'karusheet-store-shots'
New-Item -ItemType Directory -Force (Join-Path $Work 'appdata') | Out-Null
$savedLocal = $env:LOCALAPPDATA
$env:LOCALAPPDATA = Join-Path $Work 'appdata'

Add-Type -Namespace KaruShot -Name W -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int cx, int cy, uint f);
'@

# 場面ごとの文言（データは架空）
$T = @{
  ja = @{
    head = @('品目', '4月', '5月', '6月', '合計'); total = '合計'; sheet = '売上'
    items = @('ノート', 'ボールペン', '付せん', 'クリアファイル', 'マーカー', '消しゴム')
    search = 'グラフ'; chart = '月別の売上'
    files = @{ table = '売上表'; chart = '売上グラフ'; format = '売上の分析' }
  }
  en = @{
    head = @('Item', 'Apr', 'May', 'Jun', 'Total'); total = 'Total'; sheet = 'Sales'
    items = @('Notebooks', 'Ballpoint pens', 'Sticky notes', 'Clear folders', 'Markers', 'Erasers')
    search = 'chart'; chart = 'Monthly sales'
    files = @{ table = 'Sales'; chart = 'Sales chart'; format = 'Sales review' }
  }
}
$Nums = @(@(1280, 1420, 1515), @(960, 1105, 1190), @(640, 720, 805), @(530, 495, 610), @(410, 465, 520), @(300, 285, 340))

function Get-Steps([string] $l, [string] $scene, [string] $path) {
  $t = $T[$l]
  $rows = @(, [object[]]$t.head)
  for ($i = 0; $i -lt 6; $i++) { $rows += , [object[]]@($t.items[$i], $Nums[$i][0], $Nums[$i][1], $Nums[$i][2], $null) }
  $steps = @(
    @{ method = 'run'; params = @{ id = 'renamesheet'; args = @{ sheetName = $t.sheet } } },
    @{ method = 'write'; params = @{ target = 'A1:E7'; values = $rows } },
    @{ method = 'write'; params = @{ target = 'E2:E7'; values = '=SUM(B2:D2)' } },
    @{ method = 'write'; params = @{ target = 'B2:E8'; format = @{ numfmt = '#,##0' } } },
    @{ method = 'select'; params = @{ target = 'A:A' } },
    @{ method = 'run'; params = @{ id = 'colw'; args = @{ width0255 = '16' } } },
    @{ method = 'select'; params = @{ target = 'B:E' } },
    @{ method = 'run'; params = @{ id = 'colw'; args = @{ width0255 = '10' } } },
    @{ method = 'run'; params = @{ id = 'zoom'; args = @{ magnification10400 = '125' } } }
  )
  if ($scene -ne 'format') {
    $steps += @(
      @{ method = 'write'; params = @{ target = 'A8:E8'; values = @(, [object[]]@($t.total, '=SUM(B2:B7)', '=SUM(C2:C7)', '=SUM(D2:D7)', '=SUM(E2:E7)')); format = @{ bold = $true; border = 'top' } } },
      @{ method = 'write'; params = @{ target = 'A1:E1'; format = @{ bold = $true; fill = '#ECEEFB'; border = 'bottom' } } }
    )
  }
  switch ($scene) {
    'table' { $steps += @{ method = 'select'; params = @{ target = 'B8' } } }
    'chart' {
      # グラフを置く右側を空ける（合計の列は使わない）
      $steps += @{ method = 'write'; params = @{ target = 'E1:E8'; values = $null; format = @{ bold = $false; fill = $null; border = 'none' } } }
      $steps += @{ method = 'select'; params = @{ target = 'A1:D7' } }
      $steps += @{ method = 'run'; params = @{ id = 'chart:0' } }
      $steps += @{ method = 'run'; params = @{ id = 'cedit'; args = @{ title = $t.chart; legend = 2 } } }
      $steps += @{ method = 'select'; params = @{ target = 'A10' } }
    }
    'format' {
      $steps += @{ method = 'select'; params = @{ target = 'A1:E7' } }
      $steps += @{ method = 'run'; params = @{ id = 'table'; args = @{ myTableHasHeaders = $true } } }
      $steps += @{ method = 'select'; params = @{ target = 'E2:E7' } }
      $steps += @{ method = 'run'; params = @{ id = 'cf'; args = @{ choice = 'bar0' } } }
      $steps += @{ method = 'select'; params = @{ target = 'B2:D7' } }
      $steps += @{ method = 'run'; params = @{ id = 'cf'; args = @{ choice = 'scale2' } } }
      $steps += @{ method = 'select'; params = @{ target = 'A10' } }
    }
  }
  $steps += @{ method = 'saveAs'; params = @{ path = $path; overwrite = $true } }
  return , $steps
}

# karusheet.exe はウィンドウ アプリなので、& で呼ぶと終了コードが取れない。プロセスとして待つ
function Invoke-Karu([string[]] $argv) {
  $psi = New-Object Diagnostics.ProcessStartInfo $Exe
  $psi.Arguments = ($argv | ForEach-Object { if ($_ -match '[\s"]') { '"' + ($_ -replace '"', '\"') + '"' } else { $_ } }) -join ' '
  $psi.UseShellExecute = $false
  $psi.RedirectStandardOutput = $true
  $psi.RedirectStandardError = $true
  $psi.StandardOutputEncoding = [Text.Encoding]::UTF8
  $pr = [Diagnostics.Process]::Start($psi)
  $o = $pr.StandardOutput.ReadToEnd()
  $pr.WaitForExit()
  return [pscustomobject]@{ code = $pr.ExitCode; out = $o }
}

function Wait-Pipe([int] $procId) {
  for ($i = 0; $i -lt 50; $i++) {
    Start-Sleep -Milliseconds 200
    if ((Invoke-Karu @('ai', '--pid', $procId, 'hello')).code -eq 0) { return }
  }
  throw "かるシート（PID $procId）に AI 操作でつながりません"
}

$scenes = @(
  @{ name = '01-table'; build = 'table' },
  @{ name = '02-chart'; build = 'chart' },
  @{ name = '03-search'; build = 'table'; search = $true },
  @{ name = '04-format'; build = 'format' }
)
try {
  foreach ($l in $Lang) {
    $out = Join-Path $Root "store\screenshots\$l"
    New-Item -ItemType Directory -Force $out, (Join-Path $Work $l) | Out-Null
    foreach ($b in 'table', 'chart', 'format') {
      $file = Join-Path $Work "$l\$($T[$l].files[$b]).xlsx"
      $json = Join-Path $Work "$l-$b.json"
      $steps = Get-Steps $l $b $file
      [IO.File]::WriteAllText($json, (ConvertTo-Json $steps -Depth 12 -Compress), (New-Object Text.UTF8Encoding $false))
      $r = Invoke-Karu @('--lang', $l, 'ai', '--headless', '--script', $json)
      if ($r.code -ne 0) { throw "画面なし実行が失敗しました（$l / $b）`n$($r.out)" }
    }
    foreach ($s in $scenes) {
      $file = Join-Path $Work "$l\$($T[$l].files[$s.build]).xlsx"
      $png = Join-Path $out "$($s.name).png"
      if ($s.ContainsKey('search')) {
        # やりたいこと検索は AI からは開けない（画面の操作）。アプリの --shot 実行で、
        # 本物のキー入力と同じ経路（Alt+Q → 文字）を通して開き、同じ描画で PNG にする
        $sc = Join-Path $Work 'search.txt'
        $lines = @("size $Width $Height", 'key alt+q', "chars $($T[$l].search)", "shot $png")
        [IO.File]::WriteAllText($sc, ($lines -join "`n"), (New-Object Text.UTF8Encoding $false))
        $r = Invoke-Karu @('--lang', $l, $file, '--shot', $sc)
        if (-not (Test-Path $png)) { throw "検索の場面を撮れませんでした: $($r.out)" }
        Write-Host "撮りました: $png"
        continue
      }
      $p = Start-Process -FilePath $Exe -ArgumentList @('--lang', $l, "`"$file`"") -PassThru
      try {
        Wait-Pipe $p.Id
        $p.Refresh()
        [void][KaruShot.W]::SetWindowPos($p.MainWindowHandle, [IntPtr]::Zero, 40, 40, $Width, $Height, 0x0044)
        Start-Sleep -Milliseconds 400
        # PowerShell 5.1 は引数の " を落とすので、JSON はファイルで渡す
        $pj = Join-Path $Work 'shot.json'
        [IO.File]::WriteAllText($pj, (ConvertTo-Json @{ path = $png } -Compress), (New-Object Text.UTF8Encoding $false))
        $r = Invoke-Karu @('ai', '--pid', $p.Id, 'screenshot', "@$pj")
        if ($r.code -ne 0) { throw "screenshot が失敗しました: $($r.out)" }
        Write-Host "撮りました: $png"
        [void](Invoke-Karu @('ai', '--pid', $p.Id, 'close', '{discard:true}'))
        if (-not $p.WaitForExit(5000)) { Stop-Process -Id $p.Id -Force }
      } catch {
        if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }
        throw
      }
    }
  }
} finally {
  $env:LOCALAPPDATA = $savedLocal
}
