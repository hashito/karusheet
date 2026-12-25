# リリース版を作り、dist に exe と zip を置く
#   .\tools\package.ps1            … dist\karusheet.exe と dist\karusheet-<版>-win64.zip
#   .\tools\package.ps1 -Shortcut  … デスクトップに「かるシート」のショートカットも作る
param([switch]$Shortcut)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
  # cargo は進み具合を標準エラーに書くので、cmd でまとめて標準出力にする
  cmd /c 'cargo build --release 2>&1' | Out-Host
  if ($LASTEXITCODE -ne 0) { throw 'ビルドに失敗しました' }
  $ver = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
  $dist = Join-Path $root 'dist'
  New-Item -ItemType Directory -Force $dist | Out-Null
  Copy-Item target\release\karusheet.exe $dist -Force
  $readme = @"
かるシート $ver

karusheet.exe をダブルクリックすると起動します（インストール不要）。
.xlsx / .csv ファイルを karusheet.exe の上にドラッグしても開けます。

操作の基本
- セルや表・グラフを選ぶと、すぐ下にアクション バーが出ます
- Alt+Q（または F1）で「やりたいこと検索」。ひらがなでも探せます
- よく使うキー: Ctrl+C / Ctrl+V / F2 / Ctrl+Z など（一覧はやりたいこと検索の「キー操作の一覧」）
- AI からの操作: karusheet.exe ai help で使い方が出ます（この PC の自分だけが使えます）

自動回復の控えと最近使ったファイルの一覧は %LOCALAPPDATA%\karusheet に置かれます。

ライセンス: LICENSE（このアプリ）と THIRD-PARTY-NOTICES.txt（含まれるソフトウェア）。
アプリの中では、やりたいこと検索の「オープンソース ライセンス」で見られます。

Microsoft Excel で作った .xlsx を開いて保存できます。
Microsoft、Excel は米国 Microsoft Corporation の米国およびその他の国における登録商標または商標です。
かるシートは Microsoft Corporation とは関係がありません。
"@
  Set-Content -Path (Join-Path $dist 'はじめに.txt') -Value $readme -Encoding utf8
  $zip = Join-Path $dist "karusheet-$ver-win64.zip"
  Copy-Item LICENSE, THIRD-PARTY-NOTICES.txt $dist -Force
  $files = 'karusheet.exe', 'はじめに.txt', 'LICENSE', 'THIRD-PARTY-NOTICES.txt' | ForEach-Object { Join-Path $dist $_ }
  Compress-Archive -Path $files -DestinationPath $zip -Force
  if ($Shortcut) {
    $desk = [Environment]::GetFolderPath('Desktop')
    $s = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path $desk 'かるシート.lnk'))
    $s.TargetPath = Join-Path $dist 'karusheet.exe'
    $s.WorkingDirectory = $dist
    $s.Description = 'かるシート（表計算）'
    $s.Save()
    "ショートカット: $desk\かるシート.lnk"
  }
  Get-ChildItem $dist | Select-Object Name, Length
} finally { Pop-Location }
