<#
  Microsoft Store に出す MSIX を作る（かるシート）
  使い方: .\scripts\build-msix.ps1              （Store 提出用。store/msix.json の Partner Center の値を使う）
          .\scripts\build-msix.ps1 -LocalTest   （この PC で試す用。ID をテスト用の値にする）
          .\scripts\build-msix.ps1 -Build       （先に cargo build --release も打つ）
  - 入れるもの: target\release\karusheet.exe、LICENSE、THIRD-PARTY-NOTICES.txt、アイコン、言語別の文字（ja-JP / en-US）
  - 出力: target\msix\ に .msix と、展開したままのフォルダ（layout / layout-localtest）
  - Store 提出用の .msix は署名しない（Store が Microsoft の証明書で署名し直す）
  - アイコンは build.rs と同じ「藍の角丸に白いシ」を、ここで大きさごとに描き直す
#>
param(
  [switch] $LocalTest,
  [switch] $Build,
  [string] $Version = ''
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2
[Console]::OutputEncoding = [Text.Encoding]::UTF8

$Root = Split-Path -Parent $PSScriptRoot
$Exe = Join-Path $Root 'target\release\karusheet.exe'
$Template = Join-Path $Root 'store\msix\AppxManifest.template.xml'
$Out = Join-Path $Root 'target\msix'
$Layout = Join-Path $Out $(if ($LocalTest) { 'layout-localtest' } else { 'layout' })

if ($Build) {
  if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '2' }
  Push-Location $Root
  try {
    cmd /c 'cargo build --release 2>&1' | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'cargo build --release が失敗しました' }
  } finally { Pop-Location }
}
if (-not (Test-Path $Exe)) { throw "見つかりません: $Exe （先に cargo build --release、または -Build）" }
$MakeAppx = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\*\x64\makeappx.exe' -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $MakeAppx) { throw 'makeappx.exe がありません。Windows SDK を入れてください' }

$cfg = Get-Content (Join-Path $Root 'store\msix.json') -Raw -Encoding UTF8 | ConvertFrom-Json
if (-not $Version) {
  $Version = (Select-String -Path (Join-Path $Root 'Cargo.toml') -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
}
# MSIX の版は 4 つの数字。Store では 4 つ目は 0 にする決まり
$parts = @($Version.Split('.') | ForEach-Object { [int]$_ })
while ($parts.Count -lt 4) { $parts += 0 }
if ($parts[3] -ne 0) { throw "4 つ目の数字は 0 にしてください（$Version）" }
$MsixVersion = ($parts[0..3] -join '.')

if ($LocalTest) {
  $id = @{ IdentityName = 'HashitoSystem.KaruSheet.LocalTest'; Publisher = 'CN=KaruSheetLocalTest'; PublisherDisplayName = 'ローカルテスト' }
} else {
  $id = @{ IdentityName = $cfg.identityName; Publisher = $cfg.publisher; PublisherDisplayName = $cfg.publisherDisplayName }
}

# ---------- 並べる ----------
if (Test-Path $Layout) { Remove-Item -Recurse -Force $Layout }
New-Item -ItemType Directory -Force (Join-Path $Layout 'Assets') | Out-Null
Copy-Item $Exe (Join-Path $Layout 'karusheet.exe')
Copy-Item (Join-Path $Root 'LICENSE') (Join-Path $Layout 'LICENSE.txt')
Copy-Item (Join-Path $Root 'THIRD-PARTY-NOTICES.txt') (Join-Path $Layout 'THIRD-PARTY-NOTICES.txt')

# アイコン: build.rs と同じ形（座標は 0〜1）。藍 #4F5BD5 の角丸（幅 0.94・角 0.2）に白い「シ」の 3 画
Add-Type -AssemblyName System.Drawing
function New-Badge([int] $n) {
  $bmp = New-Object Drawing.Bitmap $n, $n
  $g = [Drawing.Graphics]::FromImage($bmp)
  $g.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
  $g.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::HighQuality
  $g.Clear([Drawing.Color]::Transparent)
  $f = [single]$n
  $w = 0.94 * $f; $o = (1 - 0.94) / 2 * $f; $d = 2 * 0.2 * $f
  $path = New-Object Drawing.Drawing2D.GraphicsPath
  $path.AddArc($o, $o, $d, $d, 180, 90)
  $path.AddArc($o + $w - $d, $o, $d, $d, 270, 90)
  $path.AddArc($o + $w - $d, $o + $w - $d, $d, $d, 0, 90)
  $path.AddArc($o, $o + $w - $d, $d, $d, 90, 90)
  $path.CloseFigure()
  $brush = New-Object Drawing.SolidBrush ([Drawing.Color]::FromArgb(255, 0x4F, 0x5B, 0xD5))
  $g.FillPath($brush, $path)
  $pen = New-Object Drawing.Pen ([Drawing.Color]::White), ([single](0.104 * $f))
  $pen.StartCap = [Drawing.Drawing2D.LineCap]::Round
  $pen.EndCap = [Drawing.Drawing2D.LineCap]::Round
  $P = { param($x, $y) New-Object Drawing.PointF ([single]($x * $f)), ([single]($y * $f)) }
  $g.DrawLine($pen, (& $P 0.29 0.29), (& $P 0.40 0.355))
  $g.DrawLine($pen, (& $P 0.235 0.455), (& $P 0.35 0.52))
  # 払いの画: 2 次ベジエ (a, c, b) を 3 次に直して描く
  $a = @(0.30, 0.775); $c = @(0.60, 0.70); $b = @(0.775, 0.275)
  $c1 = @(($a[0] + 2 / 3 * ($c[0] - $a[0])), ($a[1] + 2 / 3 * ($c[1] - $a[1])))
  $c2 = @(($b[0] + 2 / 3 * ($c[0] - $b[0])), ($b[1] + 2 / 3 * ($c[1] - $b[1])))
  $g.DrawBezier($pen, (& $P $a[0] $a[1]), (& $P $c1[0] $c1[1]), (& $P $c2[0] $c2[1]), (& $P $b[0] $b[1]))
  $pen.Dispose(); $brush.Dispose(); $path.Dispose(); $g.Dispose()
  return $bmp
}
function Save-Asset([string] $name, [int] $w, [int] $h, [double] $scale = 1.0) {
  $s = [int][Math]::Round([Math]::Min($w, $h) * $scale)
  $badge = New-Badge $s
  $bmp = New-Object Drawing.Bitmap $w, $h
  $g = [Drawing.Graphics]::FromImage($bmp)
  $g.Clear([Drawing.Color]::Transparent)
  $g.DrawImageUnscaled($badge, [int](($w - $s) / 2), [int](($h - $s) / 2))
  $g.Dispose(); $badge.Dispose()
  $bmp.Save((Join-Path $Layout "Assets\$name"), [Drawing.Imaging.ImageFormat]::Png)
  $bmp.Dispose()
}
Save-Asset 'StoreLogo.png' 50 50
Save-Asset 'FileLogo.png' 44 44
Save-Asset 'Square44x44Logo.png' 44 44
Save-Asset 'Square71x71Logo.png' 71 71 0.8
Save-Asset 'Square150x150Logo.png' 150 150 0.66
Save-Asset 'Wide310x150Logo.png' 310 150 0.66
Save-Asset 'Square310x310Logo.png' 310 310 0.66
foreach ($k in 100, 200, 400) {
  Save-Asset "StoreLogo.scale-$k.png" (50 * $k / 100) (50 * $k / 100)
  Save-Asset "Square150x150Logo.scale-$k.png" (150 * $k / 100) (150 * $k / 100) 0.66
  Save-Asset "Wide310x150Logo.scale-$k.png" (310 * $k / 100) (150 * $k / 100) 0.66
}
# タスクバー・スタート・Alt+Tab 用。targetsize が無いと Windows は 44px をアクセントカラーの
# 「プレート」に載せて描き、角丸の透けた四隅にその色が出る。unplated と lightunplated も置く
foreach ($t in 16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256) {
  Save-Asset "Square44x44Logo.targetsize-$t.png" $t $t
  Save-Asset "Square44x44Logo.targetsize-${t}_altform-unplated.png" $t $t
  Save-Asset "Square44x44Logo.targetsize-${t}_altform-lightunplated.png" $t $t
  Save-Asset "FileLogo.targetsize-$t.png" $t $t
}

# 言語別の文字（ms-resource:…）: Strings\<言語>\Resources.resw
$esc = { param($s) [Security.SecurityElement]::Escape([string]$s) }
foreach ($lang in $cfg.strings.PSObject.Properties) {
  $dir = Join-Path $Layout "Strings\$($lang.Name)"
  New-Item -ItemType Directory -Force $dir | Out-Null
  $sb = New-Object Text.StringBuilder
  [void]$sb.AppendLine('<?xml version="1.0" encoding="utf-8"?>')
  [void]$sb.AppendLine('<root>')
  foreach ($h in @(@('resmimetype', 'text/microsoft-resx'), @('version', '2.0'), @('reader', 'System.Resources.ResXResourceReader, System.Windows.Forms, Version=4.0.0.0, Culture=neutral, PublicKeyToken=b77a5c561934e089'), @('writer', 'System.Resources.ResXResourceWriter, System.Windows.Forms, Version=4.0.0.0, Culture=neutral, PublicKeyToken=b77a5c561934e089'))) {
    [void]$sb.AppendLine("  <resheader name=`"$($h[0])`"><value>$($h[1])</value></resheader>")
  }
  foreach ($kv in $lang.Value.PSObject.Properties) {
    [void]$sb.AppendLine("  <data name=`"$($kv.Name)`" xml:space=`"preserve`"><value>$(& $esc $kv.Value)</value></data>")
  }
  [void]$sb.AppendLine('</root>')
  [IO.File]::WriteAllText((Join-Path $dir 'Resources.resw'), $sb.ToString(), (New-Object Text.UTF8Encoding $false))
}

$xml = [IO.File]::ReadAllText($Template, [Text.Encoding]::UTF8)
$xml = $xml.Replace('{{IdentityName}}', (& $esc $id.IdentityName)).Replace('{{Publisher}}', (& $esc $id.Publisher)).Replace('{{PublisherDisplayName}}', (& $esc $id.PublisherDisplayName))
$xml = $xml.Replace('{{Version}}', $MsixVersion)
if ($xml -match '\{\{[A-Za-z]+\}\}') { throw 'マニフェストに埋めていない {{…}} が残っています' }
[IO.File]::WriteAllText((Join-Path $Layout 'AppxManifest.xml'), $xml, (New-Object Text.UTF8Encoding $false))

# resources.pri: 言語別の文字と、修飾子付きのアセット（scale-NN / targetsize-NN）を引くために要る
$MakePri = Join-Path $MakeAppx.DirectoryName 'makepri.exe'
if (-not (Test-Path $MakePri)) { throw 'makepri.exe がありません。Windows SDK を入れてください' }
$PriConfig = Join-Path $Out 'priconfig.xml'
& $MakePri createconfig /cf $PriConfig /dq ja-JP /pv 10.0.0 /o | Out-Null
if ($LASTEXITCODE -ne 0) { throw "makepri createconfig が失敗しました（$LASTEXITCODE）" }
# 既定の設定は言語・倍率ごとに resources.language-en.pri などへ分ける（バンドルのリソース パッケージ用）。
# 1 つの .msix で出すので、分けずに resources.pri 1 つにまとめる
[xml]$pc = Get-Content $PriConfig -Raw -Encoding UTF8
foreach ($node in @($pc.SelectNodes('//packaging'))) { [void]$node.ParentNode.RemoveChild($node) }
$pc.Save($PriConfig)
$log = & $MakePri new /pr $Layout /cf $PriConfig /mn (Join-Path $Layout 'AppxManifest.xml') /of (Join-Path $Layout 'resources.pri') /o 2>&1
if ($LASTEXITCODE -ne 0) { throw "makepri new が失敗しました（$LASTEXITCODE）`n$($log -join "`n")" }

# ---------- 包む ----------
$name = '{0}_{1}_x64{2}.msix' -f 'KaruSheet', $MsixVersion, $(if ($LocalTest) { '_localtest' } else { '' })
$msix = Join-Path $Out $name
if (Test-Path $msix) { Remove-Item -Force $msix }
$log = & $MakeAppx.FullName pack /d $Layout /p $msix /o 2>&1
if ($LASTEXITCODE -ne 0) { throw "makeappx が失敗しました`n$($log -join "`n")" }
Write-Host "MSIX を作りました: $msix（版 $MsixVersion、$([Math]::Round((Get-Item $msix).Length / 1MB, 2)) MB）" -ForegroundColor Green
Write-Host "展開したフォルダ: $Layout"
