# かるシート

Windows 用の軽い表計算アプリです。かるシリーズ（かるシート・かるぶん・かるスライド）の表計算です。

- exe 1 つだけで動きます（インストール不要・ランタイム不要）。
- 白地に藍色を差した、平らで静かな画面です。上には検索欄だけを置き、操作は「アクション」から行います。
- 計算エンジンは自前の実装で、約 500 の関数、動的配列（スピル）、LET / LAMBDA に対応します。

## 使い方

`karusheet.exe` を起動します。ファイルを関連付けるか、exe にドラッグすると開きます。

```powershell
.\karusheet.exe 売上.xlsx
```

### アクション

セルや表、グラフ、図形を選ぶと、そのすぐ下に「アクション バー」が出ます。選んだものに合う操作だけが並びます。

| 選んだもの | 並ぶアクション |
|---|---|
| セル | 太字・斜体・塗りつぶし・文字の色・罫線・通貨・パーセント・合計・並べ替え・フィルター・グラフ・テーブル・セルの書式 |
| テーブルの中 | 太字・塗りつぶし・並べ替え・集計行・縞模様・スタイル・グラフ・ピボット・セルの書式 |
| ピボットテーブル | フィールド・絞り込み・日付のグループ化・更新・ピボット グラフ・明細 |
| グラフ | 種類・データ・行/列の切り替え・書式・系列・ラベル・凡例・画像として保存・削除 |
| 図形 | 文字・塗り・枠線・前面へ・背面へ・削除 |

バーの右端の「…」で、ほかのすべてのアクションを探せます。

### やりたいこと検索

上の検索欄（Alt+Q または F1、アクション バーの「…」）に、したいことを打つと、合うコマンドが並びます。上下キーで選んで Enter で実行します。
ひらがなでも探せます（例: 「ならべ」→ 並べ替え、「ぐらふ」→ グラフの挿入）。
何も打たなければ、選んだものに合うアクション（またはよく使うもの）と、分類（書式・編集、挿入、印刷・ページ、数式、データ、確認・保護、表示）が出ます。分類を選ぶとその中のコマンドが並び、Backspace で戻ります。

タブとアイコンのバーが欲しいときは、検索で「アイコン バーの表示」（Ctrl+F1）を選びます（標準では出しません）。

### 言語 / Language

画面は日本語と英語（Karu Sheet）に対応しています。既定は Windows の表示言語に合わせ（日本語以外は英語）、やりたいこと検索の「言語 (Language)」で 日本語 / English / Windows に合わせる を選べます。やりたいこと検索は、どちらの言語の名前でも探せます。

The UI is available in Japanese and English. It follows the Windows display language by default; change it from "Language" in the command search (Alt+Q). Strings live in `src/i18n/ja.txt` and `src/i18n/en.txt` (key = Japanese source text); add a language by adding a table and listing it in `src/i18n.rs`. `python tools/i18n_check.py` checks that the source and the tables match.

### AI からの操作

画面でできる操作は、AI（Claude Code など）からコマンドでも行えます。やりたいこと検索と同じコマンドの一覧を使い、ダイアログの値は引数で渡します（ダイアログは出ません）。

```powershell
karusheet.exe ai --launch hello
karusheet.exe ai write '{"target":"A1:B2","values":[["品名","数"],["りんご",3]]}'
karusheet.exe ai --headless --file 売上.xlsx read '{"target":"A1:D20"}'
```

起動中のウィンドウへは名前付きパイプ（この PC の自分だけが開ける）で送ります。やりたいこと検索の「AI からの操作を受け付ける」でオフにできます。詳しくは [docs/ai.md](docs/ai.md)（`karusheet.exe ai help` でも出ます）。

### キー操作

主なキー操作:

| キー | 内容 |
|---|---|
| Alt+Q / F1 | やりたいこと検索 |
| F2 / F4 | 編集 / 参照の切り替え・直前の操作の繰り返し |
| Ctrl+1 | セルの書式設定 |
| Ctrl+T / Ctrl+Shift+L | テーブル / フィルター |
| Ctrl+E | フラッシュ フィル |
| Ctrl+; / Ctrl+: | 今日の日付 / 今の時刻 |
| Alt+Enter | セル内で改行 |
| Ctrl+Enter / Ctrl+Shift+Enter | 選択範囲すべてに入力 / 配列数式 |
| Ctrl+矢印、Ctrl+Shift+矢印 | データの端へ移動・選択 |
| Ctrl+PageUp / PageDown | シートの切り替え |

## できること

- セルの書式（表示形式、フォント、配置、罫線、塗りつぶし、保護）、セルのスタイル、書式のコピー
- 条件付き書式（強調表示、上位/下位、データ バー、カラー スケール、アイコン セット、数式）
- テーブル、並べ替え、フィルター（値・条件・色・トップテン・詳細設定）、重複の削除、区切り位置、フラッシュ フィル
- 入力規則（リスト・数値・日付・長さ・数式、メッセージ）、無効データのマーク
- ピボットテーブル（行・列・値・フィルター、比率、日付のグループ化、集計フィールド、明細、ピボット グラフ）
- グラフ 17 種類（縦棒・横棒・折れ線・面・円・ドーナツ・散布図・バブル・レーダー・株価・ヒストグラム・パレート図・ウォーターフォール・じょうご・ツリーマップ・サンバースト・箱ひげ図）、スパークライン、図形、画像（回転できます）
- 名前の定義、参照元/参照先のトレース、数式の検証、エラー チェック、ウォッチ ウィンドウ、反復計算
- ゴール シーク、シナリオ、データ テーブル（入力が変わると計算し直す）、予測シート、統合、小計、グループ化（アウトライン）
- ウィンドウ枠の固定、ウィンドウの分割、ズーム、改ページ、ページ設定、印刷プレビュー、印刷、PDF 出力
- 自動回復（3 分ごとに控えを取り、異常終了の後に開き直せます）
- ファイル: .xlsx / .xlsm（マクロは保持しません）/ .csv（UTF-8・シフト JIS）/ .tsv / .txt

### 安全のために

- マクロ（VBA）・外部リンク・DDE・ActiveX は実行しません。ネットワークに自分から接続することもありません。
- セルのリンクは http / https / mailto だけをすぐ開き、それ以外（ファイルやプログラム、ほかのコンピューターの場所）は確かめてから開きます。
- 細工されたファイル（zip 爆弾、巨大な範囲、深い入れ子、長すぎる数式）でも異常終了しないよう上限を設けています（`tests/io.rs` の `malicious_files`）。

使っている言語・パッケージ・フォルダ構成は [docs/technical.md](docs/technical.md) にまとめています。

## ライセンス

かるシートは MIT ライセンスです（[LICENSE](LICENSE)）。含まれているライブラリのライセンスは [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt) にあり、アプリの中ではやりたいこと検索の「オープンソース ライセンス」で見られます。
依存を変えたら `python tools/third_party_notices.py` で作り直します。

## 互換性と商標

Microsoft Excel で作った .xlsx を開いて保存できます。

Microsoft、Excel は米国 Microsoft Corporation の米国およびその他の国における登録商標または商標です。かるシートは Microsoft Corporation とは関係がなく、承認や後援を受けたものではありません。

## ビルド

Rust（MSVC ツールチェーン）が必要です。

```powershell
cargo build --release
```

`target\release\karusheet.exe` ができます。

### Microsoft Store 用（MSIX）

Windows SDK（makeappx / makepri）が必要です。

```powershell
.\scripts\build-msix.ps1            # Store 提出用（未署名。Store が署名し直す）→ target\msix\KaruSheet_<版>_x64.msix
.\scripts\build-msix.ps1 -LocalTest # この PC で試す用（ID をテスト用の値にする）
.\scripts\store-screenshots.ps1     # ストアのスクリーンショット（日本語・英語 各 4 枚）
```

ID は `store/msix.json`、マニフェストのひな形は `store/msix/AppxManifest.template.xml`。

## テスト

```powershell
cargo test --release
```

画面の確認は、操作を書いたファイルを渡して画像に残せます（`src/ui/file.rs` の `script` を参照）。

```powershell
.\karusheet.exe --shot 操作.txt
```

## オープンソースとして

かるシートは [MIT ライセンス](LICENSE)のオープンソース ソフトウェアです。著作権は株式会社ハシトシステムにあります。

- 入手: [GitHub の Releases](https://github.com/hashito/karusheet/releases/latest) から ZIP をダウンロードして展開し、`karusheet.exe` を起動します。Microsoft Store では審査中です
- 不具合の報告・要望は GitHub の Issues へ。直してくれる場合は Pull Request を歓迎します（大きな変更は先に Issue で相談してください）
- セキュリティの問題は Issues に書かず、GitHub の「Security」→「Report a vulnerability」から知らせてください
- MIT ライセンスが許すのはコードの利用です。アプリの名前とアイコンは、改変版を配るときは別のものに変えてください
- 無保証です。文中の他社の製品名・会社名は各社の商標で、このアプリは各社とは関係がありません

English: This app is open source under the MIT License. Issues and pull requests are welcome in Japanese or English.
