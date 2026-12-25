かるシート AI 操作ガイド（かる AI 操作・プロトコル 1）
======================================================

AI（Claude Code など）から、画面でできる操作をコマンドで行うための説明です。
`karusheet.exe ai help` でも同じ内容が出ます。人の操作と同じコマンドの一覧（やりたいこと検索の台帳）を使います。

## 1. 入口

| 入口 | 書き方 | 用途 |
|---|---|---|
| 起動中のウィンドウへ | `karusheet.exe ai <method> [JSON]` | 開いているかるシートに送り、結果を JSON 1 行で標準出力へ。`--launch` を付けると、起動していなければ起動してから送る |
| 画面なし | `karusheet.exe ai --headless [--file 売上.xlsx] <method> [JSON]` | ウィンドウを出さずに開いて操作する（一括作業用） |
| 画面なし・複数手順 | `karusheet.exe ai --headless [--file X] --script steps.json` | 手順を順に実行し、1 行ずつ結果を出す。失敗したところで止まる |
| 名前付きパイプ | `\\.\pipe\karu.karusheet.<pid>` | 1 行 1 リクエストの JSON。CLI はこれを使う |

- `--pid <番号>`: かるシートが複数起動しているときに選ぶ。
- `--lang ja|en`（`ai` の前に書く。例 `karusheet.exe --lang en ai --headless ...`）: 画面なしで使う言語。省略時は設定（既定は Windows の表示言語）。
- 終了コード: 0 = 成功、1 = 失敗の返事、2 = 要求の誤り。
- パイプは今のユーザーだけが開ける（DACL で本人だけを許可）。ネットワーク越しの接続は断る。通信はこの PC の中だけ。
- 設定: やりたいこと検索の「AI からの操作を受け付ける」で切り替える（既定はオン）。オフのときはパイプを作らない。`--headless` は自分でブックを開くので、この設定に関係しない。
- 画面なしでも、内部では表示しないウィンドウを 1 つ作る（文字の幅・行の高さ・画像の計算に使う）。画面には何も出ない。

### JSON の渡し方
- `[JSON]` は `{...}` のオブジェクト。`@ファイル名` でファイルから、`-` で標準入力から読む。
- PowerShell 5.1 は引数の `"` を落とすことがある。そのため引用符の無い形 `{target:A1,values:[[1,2]]}` も受け付ける（値の中に `,` `]` `}` を含むときは `@ファイル` か `-` を使う）。
- `ai run bold` のように、run だけは JSON の代わりにコマンドの id をそのまま書ける。

## 2. 形

リクエスト: `{"id": 1, "method": "run", "params": {...}}`
返事: `{"id": 1, "ok": true, "result": {...}}`
失敗: `{"id": 1, "ok": false, "error": {"code": "missing_args", "message": "...", "need": [...]}}`

どの要求にも `params.lang`（`"ja"` / `"en"`）を付けられ、その要求の間だけ name・tip・message・ダイアログの見出しがその言語になる。`error.code`・コマンドの `id`・`args` の名前は言語によらず同じ。

result には、操作中に出たお知らせ（`messages`）・注意（`warnings`）・使われなかった args（`ignored`）が付くことがある。

| error.code | 意味 |
|---|---|
| `bad_request` | 要求の形が違う |
| `unknown_method` / `unknown_command` | メソッド・コマンドが無い |
| `missing_args` | 値が足りない。`need` に足りない項目（name・type・choices・message など） |
| `invalid_args` | 値が選択肢に無い・読めない |
| `unsupported` | AI からはできない操作（理由つき） |
| `unsaved_changes` | 保存していない変更がある（`discard: true` で捨てる） |
| `not_found` / `too_large` / `failed` | 対象が無い・大きすぎる・失敗（理由つき） |
| `busy` | 画面でダイアログを開いている・ほかの要求を実行中 |
| `modal_blocked` | 内部の誤りで画面を出そうとした（出さずに止めた） |
| `not_running` / `ambiguous` | 起動中のかるシートが無い・複数ある |

## 3. メソッド

| method | params | result |
|---|---|---|
| `hello` | — | `{app, name, version, protocol: 1, lang, pid, headless}` |
| `help` | — | `{text}`（この文書） |
| `commands` | `{query?, args?: true, lang?}` | `[{id, name, group, tip, enabled, args: [...], requires?, on?, note?}]`。やりたいこと検索に出る全コマンドとリボンの ▼。name・tip は今の言語（`lang` で指定も）。`query` は日本語・英語・読みのどれでも当たる。`args: false` で引数の調べを省いて速くする |
| `run` | `{id, args?}` | コマンドを実行。`{id, changed, state}` |
| `state` | — | `{file, title, dirty, sheet, sheets, selection, active, object, used, view, zoom, canUndo, canRedo, undoLabel}` |
| `select` | `{target}` / `{object: 番号}` / `{sheet}` | 選択を変える |
| `read` | `{target?, format?: true}` | 値・数式・表示文字・書式 |
| `write` | `{target, values?, format?}` | 値と書式を書く。1 回の write は 1 回の「元に戻す」で戻る |
| `open` | `{path, discard?}` | ファイルを開く（このウィンドウで） |
| `save` | `{path?, overwrite?, format?, confirm?}` | 上書き保存。path を渡すと名前を付けて保存 |
| `saveAs` | `{path, overwrite?, format?}` | 名前を付けて保存。format: `xlsx` / `csv` / `csv-sjis` / `txt` |
| `export` | `{path, format?, overwrite?, all?}` | 開いているブックの名前を変えずに書き出す。format: `pdf` / `xlsx` / `csv` / `csv-sjis` / `tsv` / `txt` |
| `undo` / `redo` | — | |
| `screenshot` | `{path?}` | ウィンドウを PNG に保存してパスを返す（省略時は一時フォルダ） |
| `close` | `{discard?}` | 閉じる。未保存なら `discard: true` が要る |

既にあるファイルへの保存・書き出しは、確認を出さずに `missing_args`（`overwrite`）を返す。`overwrite: true` で上書きする。

### かるシートの select / read / write
- 対象は A1 形式: `"Sheet1!A1:C10"`、`"B2"`（今のシート）、`"'売上 2026'!A:A"`、名前やテーブル名も使える。カンマで複数。
- `read` を target なしで呼ぶと、今のシートの使っている範囲。シート全体などは使っている所までに縮める。一度に 10 万セルまで。
  - `values`: 数・文字・true/false・null（空）・`{"error": "#DIV/0!"}`
  - `formulas`: 数式のセルは `"=A1*2"`、それ以外は null
  - `text`: 表示どおりの文字（表示形式を当てたもの）
  - `formats`: 既定と違う書式だけ `{numfmt, font, size, bold, italic, strike, underline, wrap, color, fill, align, valign, border}`（無ければ null）
- `write` の `values`
  - 2 次元配列（行の配列）。1 次元なら 1 行。配列でない 1 つの値なら target の範囲すべてに入れる（数式は Ctrl+Enter と同じく相対参照をずらす）
  - 文字は手で打ったのと同じ扱い: `"=..."` は数式、`"123"` は数、`"2026/1/5"` は日付。文字のまま入れるときは先頭に `'`
  - null は空にする
- `write` の `format`: `numfmt`（例 `"#,##0"`）、`font`、`size`（ポイント）、`bold`・`italic`・`strike`・`wrap`（true/false）、`underline`（true または 0〜4）、`color`・`fill`（`"#RRGGBB"`、null でなし）、`align`（general/left/center/right/fill/justify/centerContinuous/distributed）、`valign`（top/center/bottom/justify/distributed）、`border`（all / outline / thick-outline / none / bottom / top / left / right / double-bottom、または「格子」などの名前）
- シート・表・グラフ・図形・ピボットなどは `run` のコマンドで行う。

## 4. run とダイアログ

ダイアログを出すコマンドも、AI からの実行ではダイアログを出さない。値は `args` で渡す。

- **ダイアログの項目**: args の名前は項目ごとの英語の識別子（camelCase。例 `sheetName`、`findWhat`、`font`、`size`）。画面の見出しは言語で変わるが、識別子は変わらない。`commands` / `missing_args` の `need` に `name`（識別子）と `label`（今の言語の見出し）が並ぶので、name を使う。見出しの無い一覧は `value`。同じ名前が 2 つ目以降は `name2`、`name3`。
  - 文字の欄: 文字。範囲の欄: `"A1:B5"`。チェック: true/false。選択肢: 番号（0 から）か見出しの文字（日本語・英語のどちらでもよい）。複数のチェック一覧: 文字の配列・true/false の配列・`"all"`・`"none"`。色: `"#RRGGBB"`・null・「赤」などの名前。
  - 渡さなかった項目は画面の初期値のまま（OK を押したのと同じ）。最初の空の入力欄だけは必ず要る。
  - 追加のボタン（「追加」「削除」など）は `button`（文字か番号。0 が OK）。一覧と操作を繰り返す管理画面は、1 回の run で 1 つの操作をして閉じる。
- **メニュー・一覧**（貼り付けの種類・罫線の種類・挿入/削除など）: `choice` に id か見出し。2 つ続くときは配列 `["a", "b"]`。
- **色の一覧**（塗りつぶし・文字の色の ▼ など）: `color`。
- **はい/いいえの確認**: `confirm`（true / false / `"cancel"`）。続くときは配列。
- **ファイルの選択**: `path`。保存先が既にあれば `overwrite: true`。種類は `format`。
- **図形・テキスト ボックス**: ドラッグの代わりに選んでいる範囲の右に置く。大きさは `width`・`height`（ポイント）。
- **書式のコピー（painter）**: 貼る範囲を `target`。
- お知らせのメッセージは `messages` に入れて先へ進む（OK を押したのと同じ）。
- 足りない値があると `missing_args` を返し、`need` に項目の説明（name・type・choices・default・dialog・message）が入る。それを args に足してもう一度送る。
- `commands` の `args` は、そのコマンドを試しに実行して調べた最初の問い（ダイアログの項目・choice・path など）。実行した結果は元に戻す。選んでいるもの（`requires`: chart / shape / table / pivot）によって変わるので、必要なら先に select する。

### AI からはできないもの（`enabled: false` / `unsupported`）
- `preview`（印刷プレビュー）と印刷: 画面とプリンターの操作のため。PDF は `export`（format: pdf）か `run pdf`。
- `palette`（やりたいこと検索の欄を開く）: 画面の操作のため。一覧は `commands`。
- リンク先を開く（ブラウザーやほかのファイルを起動する）・新しいウィンドウを開く: AI からは外のプログラムを起動しない。ファイルは `open` で同じウィンドウに開く。
- `aipipe`（受け付けの切り替え）は画面のかるシートでだけ（`--headless` では使えない）。

## 5. 例（PowerShell）

```powershell
karusheet.exe ai --launch hello
karusheet.exe ai write '{"target":"Sheet1!A1:B3","values":[["品名","数"],["りんご",3],["みかん",5]]}'
karusheet.exe ai write '{"target":"B4","values":[["=SUM(B2:B3)"]],"format":{"bold":true}}'
karusheet.exe ai read '{"target":"A1:B4"}'
karusheet.exe ai select '{"target":"A1:B3"}'
karusheet.exe ai run '{"id":"chart:0"}'
karusheet.exe ai run '{"id":"renamesheet","args":{"sheetName":"売上"}}'
karusheet.exe ai run '{"id":"insert","args":{"choice":"insrow"}}'
karusheet.exe ai save '{"path":"C:\\work\\売上.xlsx","overwrite":true}'
karusheet.exe ai --headless --file C:\work\売上.xlsx read '{"target":"A1:D20"}'
karusheet.exe ai --headless --script steps.json
karusheet.exe ai commands '{"query":"sort","args":false,"lang":"en"}'
```

steps.json の例:

```json
[
  {"method": "open", "params": {"path": "C:\\work\\売上.xlsx"}},
  {"method": "write", "params": {"target": "E1", "values": [["合計"]]}},
  {"method": "write", "params": {"target": "E2:E10", "values": "=SUM(B2:D2)"}},
  {"method": "saveAs", "params": {"path": "C:\\work\\売上_集計.xlsx", "overwrite": true}}
]
```

`["write", {...}]` のような 2 要素の配列でも書ける。
