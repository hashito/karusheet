# かるシート 技術資料

版: 0.4.0（2026-12-10 時点）

## 1. 概要

| 項目 | 内容 |
|---|---|
| 種類 | Windows 用のデスクトップ表計算アプリ（.xlsx 対応） |
| 言語 | Rust（edition 2021） |
| ツールチェーン | rustc / cargo 1.93.1、MSVC ターゲット（x86_64-pc-windows-msvc） |
| 画面 | Win32 API と GDI / GDI+ を直接呼ぶ（UI フレームワークは使わない） |
| 配布物 | `karusheet.exe` 1 ファイル（約 4.2 MB）。インストール不要、VC++ ランタイムも不要 |
| 対応 OS | Windows 10 / 11（64 ビット） |
| ソースの量 | Rust 約 33,000 行（計算エンジン 約 18,700 行・画面 約 14,400 行）、テスト 約 2,100 行 |
| ライセンス表記 | MIT（Cargo.toml） |

## 2. 使っているパッケージ（crate）

外部の依存は 2 つだけです。表計算の中身（数式・関数・xlsx・XML・zip・グラフ描画）は、すべて自前で実装しています。

| パッケージ | 版 | 用途 | 種類 |
|---|---|---|---|
| [miniz_oxide](https://crates.io/crates/miniz_oxide) | 0.9.1 | deflate の圧縮・展開（xlsx は zip なので、その中身の読み書き）。build.rs でアイコンの PNG を作るのにも使う | 通常 + ビルド時 |
| [windows-sys](https://crates.io/crates/windows-sys) | 0.101.0 | Windows API の宣言（ウィンドウ、GDI、GDI+、クリップボード、印刷、ファイル ダイアログなど）。Windows のときだけ使う | 通常 |

依存の依存として、次の 2 つが自動で入ります（Cargo.lock）。

| パッケージ | 版 | 入る理由 |
|---|---|---|
| adler2 | 2.0.1 | miniz_oxide が使うチェックサム |
| windows-link | 0.101.0 | windows-sys が使う、DLL との結び付け |

windows-sys で有効にしている機能（features）: Win32_Foundation、Graphics_Gdi、Graphics_GdiPlus、Graphics_Dwm、System_LibraryLoader、System_DataExchange、System_Memory、System_Ole、System_SystemInformation、System_Time、System_Com、Storage_Xps、Storage_FileSystem、UI_Controls、UI_Controls_Dialogs、UI_HiDpi、UI_Input_KeyboardAndMouse、UI_Shell、UI_WindowsAndMessaging、Globalization、System_Threading

### 実行時に使う Windows の DLL

すべて Windows に最初から入っているものです。ネットワーク用の DLL は使っていません。

kernel32 / user32 / gdi32 / gdiplus / comctl32 / comdlg32 / shell32 / shlwapi / msimg32 / ntdll / dbghelp / bcryptprimitives

### 安全性の確認（2026-12-09）

- `cargo audit`（RustSec の脆弱性データベース）: 既知の脆弱性 0 件
- Windows Defender でソースと exe を検査: 脅威なし
- 細工したファイルを開くテスト（zip 爆弾、巨大な範囲、深い入れ子、長すぎる数式）: `tests/io.rs` の `malicious_files`

## 3. ビルドの設定

| 設定 | 値 | 理由 |
|---|---|---|
| `opt-level` | `"s"` | 速さはほぼ同じまま、exe が 2 割小さくなる |
| `lto` / `codegen-units` | `"fat"` / `1` | exe を小さく、速くする |
| `strip` | `true` | デバッグ情報を exe から外す |
| `panic` | `"unwind"` | 不具合で異常が起きても、自動回復の控えを残せるようにする |
| `.cargo/config.toml` | `+crt-static` | C ランタイムを exe に含め、VC++ ランタイムが無い PC でも動かす |
| `build.rs` | マニフェストとアイコンの埋め込み | 高 DPI 対応（Per-Monitor V2）、長いパス、コモン コントロール 6 |
| `rustfmt.toml` | 1 行 200 文字 | 整形の規則 |

## 4. しくみ（構成）

```
┌──────────── karusheet.exe（bin: src/main.rs → src/ui） ────────────┐
│ 画面: ウィンドウ 1 つに全部を自分で描く（GDI / GDI+）              │
│   アクション バー・やりたいこと検索・表・グラフ・ダイアログ        │
│   文字の入力だけ Windows 標準の EDIT を使う                        │
└──────────────────────────────┬─────────────────────────────────────┘
                               │ 呼び出す
┌──────────── 計算エンジン（lib: src/lib.rs） ───────────────────────┐
│ book   … 編集 → 差分検出 → 依存セルだけ再計算、元に戻す/やり直し  │
│ formula/eval/funcs … 数式の解析と評価、約 500 の Excel 関数        │
│ ops/data/cond … 編集操作、並べ替え・ピボットなど、条件付き書式    │
│ io     … xlsx / csv の読み書き（zip・XML も自前）                  │
└────────────────────────────────────────────────────────────────────┘
```

- 計算エンジンは画面に依存しないライブラリなので、テストは画面なしで動きます。
- ブックの中身は `Rc`（参照カウント）で共有し、元に戻すときは変更前の状態を丸ごと持ちます（書き換えた部分だけ複製されるので軽い）。
- 再計算は、変わったセルから依存をたどって必要なセルだけ行います。

## 5. フォルダ構成



```
karusheet/
├─ Cargo.toml / Cargo.lock   パッケージと依存の定義
├─ .cargo/config.toml        C ランタイムを exe に含める設定
├─ build.rs                  マニフェストとアイコンを exe に埋め込む
├─ app.manifest              高 DPI・長いパス・コモン コントロールの指定
├─ rustfmt.toml              整形の規則
├─ README.md                 使い方・できること
├─ CHANGELOG.md              変更履歴
├─ MANUAL_TEST.md            手で確かめる手順
├─ docs/
│   ├─ technical.md          この資料
│   └─ excel_functions.txt   Excel の関数一覧（対応状況のテストに使う）
├─ src/                      ソース
│   ├─ main.rs               起動（画面を開くだけ）
│   ├─ lib.rs                計算エンジンの入口
│   ├─ book.rs               ブック全体、再計算、元に戻す/やり直し
│   ├─ sheet.rs              シートのデータ構造
│   ├─ value.rs              値・範囲・エラーの基本型
│   ├─ style.rs              セルの書式
│   ├─ numfmt.rs             表示形式、入力文字の解釈
│   ├─ formula.rs            数式の構文解析・参照の付け替え
│   ├─ eval.rs               数式の評価
│   ├─ ops.rs                挿入・削除・コピー・貼り付け・フィル
│   ├─ data.rs               並べ替え・フィルター・テーブル・ピボット・What-If
│   ├─ cond.rs               条件付き書式・入力規則
│   ├─ xml.rs                XML の読み取り
│   ├─ platform.rs           時刻・文字コード（シフト JIS など）
│   ├─ funcs/                ワークシート関数（約 500）
│   │   ├─ mod.rs            関数の一覧表
│   │   ├─ math.rs / stat.rs / text.rs / date.rs / lookup.rs
│   │   ├─ fin.rs / eng.rs / info.rs
│   │   └─ regex.rs          REGEX 関数用の小さな正規表現エンジン
│   ├─ io/                   ファイルの読み書き
│   │   ├─ read.rs / write.rs  xlsx の読み込み・書き出し
│   │   ├─ zip.rs            zip（miniz_oxide で展開・圧縮）
│   │   ├─ chart.rs          グラフの XML
│   │   ├─ csv.rs            CSV・TSV
│   │   └─ crypt.rs          シート保護のパスワード（SHA-512）
│   └─ ui/                   画面（Windows 専用）
│       ├─ mod.rs            ウィンドウ、配置
│       ├─ view.rs / grid.rs 画面全体とセルの描画
│       ├─ action.rs         アクション バー
│       ├─ palette.rs        やりたいこと検索
│       ├─ ribbon.rs         コマンドの表（タブ・ボタン）
│       ├─ input.rs          マウスとキーボード
│       ├─ edit.rs           セルの編集・数式バー・関数の候補
│       ├─ cmd.rs / cmd2.rs  コマンドの処理
│       ├─ obj.rs / chart.rs グラフ・図形・画像
│       ├─ dlg.rs / pop.rs   ダイアログ、小さな一覧の窓
│       ├─ print.rs          印刷・プレビュー・PDF
│       ├─ file.rs           ファイル操作・クリップボード・自動回復・画面確認の台本
│       └─ gfx.rs            GDI / GDI+ の包み
├─ tests/                    自動テスト
│   ├─ io.rs                 保存→読み込み、壊れたファイル、細工されたファイル
│   ├─ ops.rs                編集操作・データ テーブル・ピボット
│   ├─ excel_compat.rs       約 700 の数式を Excel の結果と比べる（formulas.txt / expected.tsv / data.tsv）
│   └─ coverage.rs           Excel の関数一覧との突き合わせ
├─ examples/bench.rs         大きなデータでの速さの目安
├─ tools/                    補助スクリプト
│   ├─ package.ps1           リリース版を作り dist に exe と zip を置く
│   ├─ check_xlsx.ps1        保存した xlsx を Excel 本体で開いて確かめる
│   ├─ try_open.ps1 / expected.ps1 / variants.py  Excel との比較用
├─ dist/                     配布物（Git 管理外）: karusheet.exe、zip、はじめに.txt
└─ target/                   ビルドの出力（Git 管理外）
```

## 6. ビルド・テスト・配布のコマンド

```powershell
cargo build --release            # target\release\karusheet.exe
cargo test --release             # 自動テスト
cargo clippy --all-targets       # 静的解析
cargo fmt                        # 整形
cargo audit                      # 依存の脆弱性の確認（cargo-audit が必要）
.\tools\package.ps1 -Shortcut    # dist に exe と zip、デスクトップにショートカット
.\karusheet.exe --shot 台本.txt   # 操作を台本どおりに行い、画面を画像に残す
```

## 7. データの置き場所

| 内容 | 場所 |
|---|---|
| 自動回復の控え・最近使ったファイル | `%LOCALAPPDATA%\karusheet` |
| 保存中の一時ファイル | 保存先と同じフォルダの `*.karutmp`（書き終えてから置き換える） |

ネットワークへの接続、マクロの実行、外部のプログラムの起動は行いません。例外はセルのリンクを開くときで、http / https / mailto 以外は確かめてから開きます。
