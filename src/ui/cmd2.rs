//! 数式・データ・条件付き書式・テーブル・ピボット・検索のコマンド。
use super::cmd::Res;
use super::input::lit;
use super::pop::Row;
use super::*;
use karusheet::data::*;
use karusheet::formula::{Expr, Formula};
use karusheet::funcs;
use karusheet::i18n;
use karusheet::numfmt;
use karusheet::ops::LISTS;

/// 条件付き書式の見た目: 名前, 文字色, 塗り
const DXF: [(&str, Option<Rgb>, Option<Rgb>); 6] = [
    ("濃い赤の文字、明るい赤の背景", Some(0x9C0006), Some(0xFFC7CE)),
    ("濃い黄色の文字、黄色の背景", Some(0x9C5700), Some(0xFFEB9C)),
    ("濃い緑の文字、緑の背景", Some(0x006100), Some(0xC6EFCE)),
    ("明るい赤の背景", None, Some(0xFFC7CE)),
    ("赤の文字", Some(0xFF0000), None),
    ("下で指定した色", None, None),
];
const BAR_COLORS: [(&str, Rgb); 6] = [("青", 0x638EC6), ("緑", 0x63C384), ("赤", 0xFF555A), ("オレンジ", 0xFFB628), ("水色", 0x008AEF), ("紫", 0xD6007B)];
const SCALES: [(&str, &[Rgb]); 8] = [
    ("緑、黄、赤", &[0xF8696B, 0xFFEB84, 0x63BE7B]),
    ("赤、黄、緑", &[0x63BE7B, 0xFFEB84, 0xF8696B]),
    ("緑、白、赤", &[0xF8696B, 0xFCFCFF, 0x63BE7B]),
    ("赤、白、青", &[0x5A8AC6, 0xFCFCFF, 0xF8696B]),
    ("白、赤", &[0xF8696B, 0xFCFCFF]),
    ("赤、白", &[0xFCFCFF, 0xF8696B]),
    ("緑、白", &[0xFCFCFF, 0x63BE7B]),
    ("緑、黄", &[0xFFEB84, 0x63BE7B]),
];
const ICONS_JA: [&str; 17] = [
    "3つの矢印",
    "3つの矢印（灰色）",
    "3つのフラグ",
    "3つの信号",
    "3つの信号（枠あり）",
    "3つの図形",
    "3つの記号（丸囲み）",
    "3つの記号",
    "4つの矢印",
    "4つの矢印（灰色）",
    "赤から黒",
    "4つの評価",
    "4つの信号",
    "5つの矢印",
    "5つの矢印（灰色）",
    "5つの評価",
    "5つの白黒丸",
];

impl App {
    pub fn exec2(&mut self, id: &str, at: (i32, i32)) {
        let si = self.si();
        let a = self.act();
        match id {
            // ───── 検索 ─────
            "find" => self.find_dlg(false),
            "replace" => self.find_dlg(true),
            "findnext" => {
                if self.find.what.is_empty() {
                    self.find_dlg(false)
                } else {
                    self.find_next(false);
                }
            }
            "goto" => {
                let mut v: Vec<String> = self.b.names.iter().filter(|n| !n.hidden).map(|n| n.name.to_string()).collect();
                v.extend(self.b.sheets.iter().flat_map(|s| s.tables.iter()).map(|t| t.name.to_string()));
                if let Some(f) = Form::new(i18n::t("ジャンプ")).pick(i18n::t("参照先"), &v, "").button(i18n::t("セル選択...")).show(self.w) {
                    if f.btn == 1 {
                        self.run("special");
                    } else {
                        self.goto_text(f.s(0), false);
                    }
                }
            }
            "special" => {
                let v = [
                    i18n::t("メモ"),
                    i18n::t("定数"),
                    i18n::t("数式"),
                    i18n::t("エラー値"),
                    i18n::t("空白セル"),
                    i18n::t("アクティブ セル領域"),
                    i18n::t("オブジェクト"),
                    i18n::t("条件付き書式"),
                    i18n::t("データの入力規則"),
                    i18n::t("最後のセル"),
                    i18n::t("可視セル"),
                    i18n::t("参照元"),
                    i18n::t("参照先"),
                    i18n::t("結合したセル"),
                ];
                let k = ["note", "const", "formula", "err", "blank", "region", "obj", "cf", "dv", "last", "visible", "prec", "dep", "merge"];
                if let Some(f) = Form::new(i18n::t("選択オプション")).list("", &v, 1, 14).width(260, 0).show(self.w) {
                    self.special(k[f.i(0)]);
                }
            }
            "selprec" => self.special("prec"),
            "seldep" => self.special("dep"),
            _ if id.starts_with("sp:") => self.special(&id[3..]),
            // ───── 数式 ─────
            "sum" => self.auto_sum("SUM"),
            "sum▼" => {
                if let Some(k) = self.menu(
                    &[
                        ("SUM", i18n::t("合計")),
                        ("AVERAGE", i18n::t("平均")),
                        ("COUNT", i18n::t("数値の個数")),
                        ("MAX", i18n::t("最大値")),
                        ("MIN", i18n::t("最小値")),
                        ("-", ""),
                        ("fx", i18n::t("その他の関数...")),
                    ],
                    at,
                ) {
                    if k == "fx" {
                        self.fx("");
                    } else {
                        self.auto_sum(&k);
                    }
                }
            }
            "fx" => self.fx(""),
            _ if id.starts_with("fn:") => {
                let c = &id[3..];
                let more: &[&str] = if c == i18n::t("情報") { &[i18n::t("情報"), i18n::t("データベース"), "Web", i18n::t("互換性")] } else { std::slice::from_ref(&c) };
                let mut v: Vec<&str> = funcs::all().iter().filter(|f| more.contains(&f.cat)).map(|f| f.name).collect();
                v.sort();
                if let Some(i) = pop::list(self.w, r(at.0, at.1, self.px(220), 0), pop::rows(&v), None) {
                    self.args(v[i]);
                }
            }
            "names" => self.names(),
            "defname" => self.def_name(None),
            "namesfrom" => {
                let g = self.sel();
                let s = self.sh().clone();
                let txt = |r, c| matches!(s.val(r, c), Value::Str(_));
                let Some(f) = Form::new(i18n::t("選択範囲から名前を作成"))
                    .check(i18n::t("上端行"), g.rows() > 1 && txt(g.r1, g.c2))
                    .check(i18n::t("左端列"), g.cols() > 1 && txt(g.r2, g.c1))
                    .check(i18n::t("下端行"), false)
                    .check(i18n::t("右端列"), false)
                    .width(260, 0)
                    .show(self.w)
                else {
                    return;
                };
                let (t, l, bt, rt) = (f.b(0), f.b(1), f.b(2), f.b(3));
                self.edit(i18n::t("名前の作成"), |b| {
                    let body = Range { r1: g.r1 + t as u32, r2: g.r2 - bt as u32, c1: g.c1 + l as u16, c2: g.c2 - rt as u16, ..g };
                    if body.r1 > body.r2 || body.c1 > body.c2 {
                        return Err(i18n::t("見出しとデータを含む範囲を選んでください。").into());
                    }
                    let mut add = |r: u32, c: u16, x: Range| -> Res {
                        let n: String = b.shown(&s, r, c).trim().replace([' ', '　', '-', '/'], "_");
                        if n.is_empty() {
                            return Ok(());
                        }
                        let n = if Book::valid_name(&n) { n } else { format!("_{n}") };
                        let old = b.names.iter().position(|d| d.scope.is_none() && cmp_text(&d.name, &n).is_eq());
                        b.define(old, &n, None, &format!("={}", karusheet::io::chart::full_ref(b, &x)), "")
                    };
                    for c in body.c1..=body.c2 {
                        if t || bt {
                            add(if t { g.r1 } else { g.r2 }, c, Range { c1: c, c2: c, ..body })?;
                        }
                    }
                    for r in body.r1..=body.r2 {
                        if l || rt {
                            add(r, if l { g.c1 } else { g.c2 }, Range { r1: r, r2: r, ..body })?;
                        }
                    }
                    Ok(())
                });
            }
            "pastename" => {
                let v: Vec<String> = self.b.names.iter().filter(|n| !n.hidden).map(|n| n.name.to_string()).collect();
                if v.is_empty() {
                    return say(self.w, i18n::t("名前は定義されていません。"));
                }
                if let Some(f) = Form::new(i18n::t("名前の貼り付け")).list("", &v, 0, 8).width(260, 0).show(self.w) {
                    self.insert_text(f.s(0));
                }
            }
            "prec" | "dep" => {
                let k = self.key();
                // 押すたびに、1段ずつ先へたどる
                let ends: Vec<Key> = if self.arrows.is_empty() { vec![k] } else { self.arrows.iter().flat_map(|(t, g)| [*t, (g.sheet, g.r1, g.c1)]).chain([k]).collect() };
                let n = self.arrows.len();
                for e in ends {
                    if id == "prec" {
                        for g in self.b.precedents_of(e) {
                            if !self.arrows.contains(&(e, g)) {
                                self.arrows.push((e, g));
                            }
                        }
                    } else {
                        for d in self.b.dependents_of(e).into_iter().take(500) {
                            let x = (d, Range::cell(e.0, e.1, e.2));
                            if !self.arrows.contains(&x) {
                                self.arrows.push(x);
                            }
                        }
                    }
                }
                if self.arrows.len() == n {
                    self.msg = if id == "prec" { i18n::t("これ以上の参照元はありません") } else { i18n::t("これ以上の参照先はありません") }.into();
                } else if self.arrows.iter().any(|x| x.0 .0 != x.1.sheet) {
                    self.msg = i18n::t("ほかのシートへの参照は矢印に表示されません").into();
                }
                self.redraw();
            }
            "noarrow" => {
                self.arrows.clear();
                self.marks.clear();
                self.redraw();
            }
            "check" => {
                let s = self.sh().clone();
                let mut v: Vec<(u32, u16)> = s.iter(s.all()).filter(|(r, c, x)| matches!(x.v, Value::Err(_)) || self.b.warn_at(&s, *r, *c) > 0).map(|x| (x.0, x.1)).collect();
                v.sort();
                let Some(n) = v.iter().find(|x| **x > a).or(v.first()).copied() else {
                    return say(self.w, i18n::t("シートのエラー チェックが完了しました。エラーはありません。"));
                };
                self.go(n.0, n.1);
                self.msg = match &s.val(n.0, n.1) {
                    Value::Err(e) => input::err_help(*e).to_string(),
                    _ if self.b.warn_at(&s, n.0, n.1) == 1 => i18n::t("数値が文字列として保存されています（右クリックで変換できます）").into(),
                    _ => i18n::t("周りのセルと数式が違います").into(),
                } + &karusheet::tf!("　（{0} 件）", v.len());
                self.redraw();
            }
            "evalf" => self.eval_steps(),
            "watch" => {
                let k = self.key();
                if let Some(i) = self.watch.iter().position(|w| *w == k) {
                    self.watch.remove(i);
                } else {
                    self.watch.push(k);
                }
                self.redraw();
            }
            "calc" => {
                self.b.calculate(true);
                self.after(None);
            }
            "calcopt" => {
                let b = &self.b;
                let Some(f) = Form::new(i18n::t("計算方法の設定"))
                    .combo(i18n::t("計算"), &[i18n::t("自動"), i18n::t("手動（F9 で計算）")], b.manual as usize)
                    .check(i18n::t("反復計算を行う（循環参照を許す）"), b.iterate)
                    .text(i18n::t("最大反復回数"), &b.max_iter.to_string())
                    .text(i18n::t("変化の最大値"), &b.max_change.to_string())
                    .show(self.w)
                else {
                    return;
                };
                let b = &mut self.b;
                (b.manual, b.iterate) = (f.i(0) == 1, f.b(1));
                b.max_iter = f.n(2).unwrap_or(100.0).clamp(1.0, 32767.0) as u32;
                b.max_change = f.n(3).unwrap_or(0.001).max(0.0);
                b.modified = true;
                b.calculate(!b.manual);
                self.after(None);
            }
            // ───── 並べ替え・フィルター ─────
            "asc" | "desc" => {
                let g = self.sel();
                let g = if g.is_cell() { self.data_range(a) } else { self.b.clip_used(si, g) };
                let h = self.b.has_header(si, g) || self.sh().table_at(a.0, a.1).is_some_and(|t| t.header && t.range.r1 == g.r1);
                let g = Range { r1: g.r1 + h as u32, ..g };
                let k = SortKey::new((a.1.clamp(g.c1, g.c2) - g.c1) as usize, id == "desc");
                self.edit(i18n::t("並べ替え"), |b| b.sort(si, g, &[k], false, false));
            }
            "sort" => self.sort_dlg(),
            "filter" => {
                let g = self.sel();
                self.edit(i18n::t("フィルター"), |b| b.toggle_filter(si, g));
            }
            "unfilter" | "refilter" => {
                let t = self.filter_of();
                self.edit(i18n::t("フィルター"), |b| {
                    if id == "unfilter" {
                        b.clear_filter(si, t);
                    } else {
                        b.apply_filter(si, t);
                    }
                    Ok(())
                });
            }
            "fv" | "fc" => {
                let s = self.sh().clone();
                let t = self.b.shown(&s, a.0, a.1);
                let st = self.style();
                let c = if id == "fv" {
                    FilterCol::Values(if t.is_empty() { vec![] } else { vec![t.clone()] }, t.is_empty())
                } else if st.pattern > 0 {
                    FilterCol::Color(st.fill, true)
                } else {
                    FilterCol::Color(st.color, false)
                };
                let g = self.data_range(a);
                let tbl = self.filter_of();
                if tbl.is_none() && s.filter.is_none() && self.edit(i18n::t("フィルター"), |b| b.toggle_filter(si, g)).is_none() {
                    return;
                }
                self.set_filter(tbl, a.1, Some(c));
            }
            "advfilter" => {
                let g = self.data_range(a);
                let g = self.ref_text(&g);
                let Some(f) = Form::new(i18n::t("フィルター オプションの設定"))
                    .range(i18n::t("リスト範囲"), &g)
                    .range(i18n::t("検索条件範囲"), "")
                    .range(i18n::t("抽出先（空欄なら同じ場所）"), "")
                    .check(i18n::t("重複するレコードは無視する"), false)
                    .width(420, 190)
                    .show(self.w)
                else {
                    return;
                };
                let v = (|| Ok((self.rng(f.s(0))?, self.rng(f.s(1))?, if f.s(2).trim().is_empty() { None } else { Some(self.rng(f.s(2))?) })))();
                let Some((l, c, to)) = self.ok(v) else { return };
                if let Some(n) = self.edit(i18n::t("フィルター オプション"), |b| b.advanced_filter(si, l, c, to.map(|t| (t.r1, t.c1)), f.b(3))) {
                    self.msg = karusheet::tf!("{0} 件が見つかりました", n);
                    self.redraw();
                }
            }
            // ───── データの整理 ─────
            "split" => {
                let g = self.sel();
                if g.cols() > 1 {
                    return warn(self.w, i18n::t("分割する列を 1 列だけ選んでください。"));
                }
                let s = self.sh().clone();
                let g = self.b.clip_used(si, g);
                let sample: Vec<String> = (g.r1..=g.r2.min(g.r1 + 3)).map(|r| s.val(r, g.c1).show()).collect();
                let Some(f) = Form::new(i18n::t("区切り位置"))
                    .check(i18n::t("タブ"), true)
                    .check(i18n::t("セミコロン (;)"), false)
                    .check(i18n::t("カンマ (,)"), sample.iter().any(|t| t.contains(',')))
                    .check(i18n::t("スペース（全角も）"), !sample.iter().any(|t| t.contains(',')))
                    .text(i18n::t("その他の文字"), "")
                    .check(i18n::t("連続した区切り文字は 1 文字として扱う"), false)
                    .check(i18n::t("\" で囲んだ部分は分けない"), true)
                    .text(i18n::t("固定長で分ける位置（例 3,8）"), "")
                    .text(i18n::t("文字列にする列（例 1,3）"), "")
                    .width(420, 210)
                    .live(|v| {
                        let (d, w) = split_opt(v);
                        sample.iter().map(|t| if w.is_empty() { t.split(|c| d.contains(c)).collect::<Vec<_>>().join(i18n::t(" ｜ ")) } else { t.clone() }).collect::<Vec<_>>().join("\n")
                    })
                    .show(self.w)
                else {
                    return;
                };
                let (d, w) = split_opt(&f);
                let txt: Vec<usize> = f.s(8).split([',', '、']).filter_map(|x| x.trim().parse::<usize>().ok()?.checked_sub(1)).collect();
                let used = s.iter(Range { c1: (g.c1 + 1).min(MAX_COL), c2: (g.c1 + 1).min(MAX_COL), ..g }).any(|x| x.2.has_content());
                if used && ask(self.w, i18n::t("右のセルに既にデータがあります。置き換えますか?"), false) != Some(true) {
                    return;
                }
                self.edit(i18n::t("区切り位置"), |b| {
                    b.check_locked(si, g)?;
                    b.split_text(si, g, &d, f.b(5), f.b(6), &w, &txt)
                });
            }
            "flash" => {
                if let Some(n) = self.edit(i18n::t("フラッシュ フィル"), |b| b.flash_fill(si, a.0, a.1)) {
                    self.msg = karusheet::tf!("{0} 個のセルに入力しました", n);
                    self.redraw();
                }
            }
            "dedupe" => {
                let g = self.sel();
                let g = if g.is_cell() { self.data_range(a) } else { self.b.clip_used(si, g) };
                let h = self.b.has_header(si, g) || self.sh().table_at(a.0, a.1).is_some();
                let s = self.sh().clone();
                let v: Vec<(String, bool)> = (g.c1..=g.c2).map(|c| (if h { self.b.shown(&s, g.r1, c) } else { karusheet::tf!("列 {0}", col_name(c)) }, true)).collect();
                let Some(f) = Form::new(i18n::t("重複の削除")).check(i18n::t("先頭行を見出しとして使う"), h).checks(i18n::t("重複を調べる列"), v, 8, false).show(self.w) else {
                    return;
                };
                let cols: Vec<u16> = f.l(1).iter().enumerate().filter(|x| *x.1).map(|x| g.c1 + x.0 as u16).collect();
                if cols.is_empty() {
                    return;
                }
                let g = Range { r1: g.r1 + f.b(0) as u32, ..g };
                if let Some((n, m)) = self.edit(i18n::t("重複の削除"), |b| b.dedupe(si, g, &cols)) {
                    say(
                        self.w,
                        &if n == 0 {
                            i18n::t("重複する値は見つかりませんでした。").into()
                        } else {
                            karusheet::tf!("重複する {0} 個の値を削除しました。{1} 個の一意の値が残っています。", n, m)
                        },
                    );
                }
            }
            "dv" => self.dv_dlg(),
            "circle" => {
                let s = self.sh().clone();
                self.marks.clear();
                for d in s.dv.iter() {
                    for g in &d.ranges {
                        for (r, c, _) in s.iter(*g) {
                            if !self.b.dv_ok(&s, d, r, c) && self.marks.len() < 500 {
                                self.marks.push((s.id, r, c));
                            }
                        }
                    }
                }
                self.msg = karusheet::tf!("無効なデータ: {0} 個（消すには [数式] の [矢印の削除]）", self.marks.len());
                self.redraw();
            }
            "consolidate" => {
                let fun: Vec<&str> = i18n::tv(&AGG);
                let Some(f) = Form::new(i18n::t("統合の設定"))
                    .combo(i18n::t("集計の方法"), &fun, 0)
                    .range(i18n::t("範囲 1"), "")
                    .range(i18n::t("範囲 2"), "")
                    .range(i18n::t("範囲 3"), "")
                    .range(i18n::t("範囲 4"), "")
                    .check(i18n::t("上端行を見出しにする"), true)
                    .check(i18n::t("左端列を見出しにする"), true)
                    .note(i18n::t("結果は、今選んでいるセルから書き出します。"))
                    .show(self.w)
                else {
                    return;
                };
                let v: Res<Vec<Range>> = (1..5).filter(|i| !f.s(*i).trim().is_empty()).map(|i| self.rng(f.s(i))).collect();
                let Some(v) = self.ok(v) else { return };
                self.edit(i18n::t("統合"), |b| b.consolidate(si, a, &v, f.i(0), f.b(5), f.b(6)));
            }
            // ───── What-If ─────
            "goal" => {
                let cur = cell_name(a.0, a.1);
                let Some(f) = Form::new(i18n::t("ゴール シーク")).range(i18n::t("数式入力セル"), &cur).text(i18n::t("目標値"), "").range(i18n::t("変化させるセル"), "").show(self.w)
                else {
                    return;
                };
                let Some((y, x)) = self.ok((|| Ok((self.rng(f.s(0))?, self.rng(f.s(2))?)))()) else { return };
                let Some(goal) = f.n(1) else { return warn(self.w, i18n::t("目標値には数値を入力してください。")) };
                let r = self.edit(i18n::t("ゴール シーク"), |b| b.goal_seek((y.sheet, y.r1, y.c1), goal, (x.sheet, x.r1, x.c1)));
                if let Some((ok, v)) = r {
                    let t = karusheet::tf!(
                        "{0}\n変化させるセルの値: {1}\n\nこの結果を残しますか?",
                        if ok { "解が見つかりました。" } else { "解は見つかりませんでした。最も近い値です。" },
                        numfmt::general(v)
                    );
                    if ask(self.w, &t, false) != Some(true) {
                        self.undo(false);
                    }
                }
            }
            "datatable" => {
                let g = self.sel();
                let Some(f) = Form::new(i18n::t("データ テーブル"))
                    .note(i18n::t("左端と上端に値、左上に数式を置いた範囲を選んでから使います。"))
                    .range(i18n::t("行の代入セル"), "")
                    .range(i18n::t("列の代入セル"), "")
                    .show(self.w)
                else {
                    return;
                };
                let k = |t: &str| -> Res<Option<Key>> {
                    if t.trim().is_empty() {
                        Ok(None)
                    } else {
                        self.rng(t).map(|g| Some((g.sheet, g.r1, g.c1)))
                    }
                };
                let Some((r, c)) = self.ok((|| Ok((k(f.s(1))?, k(f.s(2))?)))()) else { return };
                self.edit(i18n::t("データ テーブル"), |b| b.data_table(si, g, r, c));
            }
            "scenario" => self.scenarios(),
            "forecast" => {
                let g = self.sel();
                let g = if g.is_cell() { self.data_range(a) } else { g };
                let Some(n) = Form::new(i18n::t("予測シート")).text(i18n::t("予測する期間の数"), &(g.rows() / 4).max(3).to_string()).show(self.w).and_then(|f| f.n(0)) else { return };
                if self.edit(i18n::t("予測シート"), |b| b.forecast_sheet(si, g, n.clamp(1.0, 10000.0) as u32)).is_some() {
                    self.show_sheet(self.b.active);
                }
            }
            // ───── アウトライン ─────
            "group" | "ungroup" => {
                let g = self.sel();
                let rows = if g.c1 == 0 && g.c2 == MAX_COL {
                    true
                } else if g.r1 == 0 && g.r2 == MAX_ROW {
                    false
                } else {
                    let v = [("r", i18n::t("行")), ("c", i18n::t("列")), ("-", ""), ("a", i18n::t("アウトラインの自動作成"))];
                    match self.menu(if id == "group" { &v } else { &v[..2] }, at).as_deref() {
                        Some("a") => {
                            self.edit(i18n::t("アウトラインの自動作成"), |b| b.auto_outline(si));
                            return;
                        }
                        Some(k) => k == "r",
                        None => return,
                    }
                };
                self.edit(if id == "group" { i18n::t("グループ化") } else { i18n::t("グループ解除") }, |b| b.group(si, g, rows, id == "group"));
            }
            "subtotal" => {
                let g = self.sel();
                let g = if g.is_cell() { self.data_range(a) } else { self.b.clip_used(si, g) };
                let s = self.sh().clone();
                let h: Vec<String> = (g.c1..=g.c2).map(|c| self.b.shown(&s, g.r1, c)).collect();
                let fun: Vec<&str> = SUBTOTAL_FN.iter().map(|f| i18n::t(f.0)).collect();
                let on: Vec<(String, bool)> = h.iter().enumerate().map(|(i, t)| (t.clone(), matches!(s.val(g.r1 + 1, g.c1 + i as u16), Value::Num(_)) && i + 1 == h.len())).collect();
                let Some(f) = Form::new(i18n::t("小計"))
                    .combo(i18n::t("グループの基準"), &h, (a.1.clamp(g.c1, g.c2) - g.c1) as usize)
                    .combo(i18n::t("集計の方法"), &fun, 0)
                    .checks(i18n::t("集計するフィールド"), on, 6, false)
                    .check(i18n::t("現在の小計をすべて置き換える"), true)
                    .check(i18n::t("グループごとに改ページを挿入する"), false)
                    .note(i18n::t("先に基準の列で並べ替えておきます。"))
                    .button(i18n::t("すべて削除"))
                    .show(self.w)
                else {
                    return;
                };
                let cols: Vec<u16> = f.l(2).iter().enumerate().filter(|x| *x.1).map(|x| x.0 as u16).collect();
                let n = self.edit(i18n::t("小計"), |b| if f.btn == 1 { b.remove_subtotals(si, g) } else { b.subtotal(si, g, f.i(0) as u16, f.i(1), &cols, f.b(3), f.b(4)) });
                if let Some(g) = n {
                    self.select(g);
                }
            }
            "picklist" => self.pick_from_column(),
            "tonum" => {
                self.each(i18n::t("数値に変換"), |b, si, g| {
                    let v: Vec<(u32, u16, f64)> =
                        b.sheets[si].iter(g).filter_map(|(r, c, x)| if let (Value::Str(t), None) = (&x.v, &x.f) { numfmt::parse_number(t.trim()).map(|n| (r, c, n.0)) } else { None }).collect();
                    for (r, c, n) in v {
                        b.check_locked(si, Range::cell(g.sheet, r, c))?;
                        b.sheet_mut(si).cell_mut(r, c).v = Value::Num(n);
                        b.restyle(si, Range::cell(g.sheet, r, c), &mut |s, _, _| {
                            s.quote = false;
                            if numfmt::is_text(&s.fmt) {
                                s.fmt = "General".into();
                            }
                        })?;
                    }
                    Ok(())
                });
            }
            "stats" => {
                let (mut c, mut f, mut o, mut n, mut t) = (0, 0, 0, 0, 0);
                for s in &self.b.sheets {
                    for x in s.iter(s.all()).filter(|x| x.2.has_content()) {
                        c += 1;
                        f += x.2.f.is_some() as usize;
                    }
                    o += s.objs.len();
                    n += s.notes.len();
                    t += s.tables.len();
                }
                let u = self.sh().used_content().map_or(i18n::t("なし").into(), |u| cell_name(u.0, u.1));
                say(
                    self.w,
                    &karusheet::tf!(
                        "シート: {0}\nデータのあるセル: {1}\n数式: {2}\nテーブル: {3}\n図形とグラフ: {4}\nメモ: {5}\n名前: {6}\n\nこのシートの最後のセル: {7}",
                        self.b.sheets.len(),
                        c,
                        f,
                        t,
                        o,
                        n,
                        self.b.names.len(),
                        u
                    ),
                );
            }
            "access" => say(
                self.w,
                &if self.b.lossy.is_empty() {
                    i18n::t("このブックの内容は、すべて .xlsx 形式で保存できます。").into()
                } else {
                    karusheet::tf!("次の内容は、保存すると失われます。\n\n・{0}", self.b.lossy.join("\n・"))
                },
            ),
            // ───── 条件付き書式 ─────
            "cf" => self.cf_menu(at),
            // ───── テーブル ─────
            "table" => {
                if self.sh().table_at(a.0, a.1).is_some() {
                    return self.run("tstyle");
                }
                let g = self.sel();
                let g = if g.is_cell() { self.sh().region(a.0, a.1) } else { self.b.clip_used(si, g) };
                let h = self.b.has_header(si, g);
                let Some(f) = Form::new(i18n::t("テーブルの作成")).range(i18n::t("データ範囲"), &self.ref_text(&g)).check(i18n::t("先頭行をテーブルの見出しとして使う"), h).show(self.w)
                else {
                    return;
                };
                let Some(g) = self.ok(self.rng(f.s(0))) else { return };
                if self.edit(i18n::t("テーブルの作成"), |b| b.make_table(si, g, f.b(1), "TableStyleMedium2")).is_some() {
                    self.select(g);
                }
            }
            "tname" | "tresize" | "tstyle" | "ttotal" | "tband" | "tfilter" | "tfirst" | "tlast" | "trange" => self.table_cmd(id, at),
            // ───── ピボット ─────
            "pivot" => {
                let g = self.sel();
                let g = if g.is_cell() { self.data_range(a) } else { self.b.clip_used(si, g) };
                let Some(f) = Form::new(i18n::t("ピボットテーブルの作成"))
                    .range(i18n::t("表または範囲"), &karusheet::io::chart::full_ref(&self.b, &g))
                    .combo(i18n::t("配置する場所"), &[i18n::t("新しいシート"), i18n::t("指定した場所")], 0)
                    .range(i18n::t("場所"), "")
                    .show(self.w)
                else {
                    return;
                };
                let Some(src) = self.ok(self.rng(f.s(0))) else { return };
                let names = self.b.pivot_fields(src);
                if src.rows() < 2 || names.iter().any(|n| n.is_empty()) {
                    return warn(self.w, i18n::t("見出しのある、2 行以上の表を指定してください。\n空白の見出しは使えません。"));
                }
                let at = if f.i(1) == 1 { self.ok(self.rng(f.s(2))).map(|g| (g.sheet, g.r1, g.c1)) } else { None };
                if f.i(1) == 1 && at.is_none() {
                    return;
                }
                let n = self.b.sheets.iter().map(|s| s.pivots.len()).sum::<usize>() + 1;
                let p = Pivot {
                    name: karusheet::tf!("ピボットテーブル{0}", n),
                    src,
                    at: (2, 0),
                    rows: vec![],
                    cols: vec![],
                    vals: vec![],
                    filters: vec![],
                    out: None,
                    group: Default::default(),
                    calc: vec![],
                };
                if let Some(p) = self.pivot_form(p) {
                    self.edit(i18n::t("ピボットテーブルの作成"), |b| {
                        let i = match at {
                            Some(k) => b.pos(k.0).ok_or(i18n::t("場所が正しくありません。"))?,
                            None => {
                                b.insert_sheet(si)?;
                                b.active = si;
                                si
                            }
                        };
                        b.sheet_mut(i).pivots.push(Rc::new(Pivot { at: at.map_or((0, 0), |k| (k.1, k.2)), ..p }));
                        let k = b.sheets[i].pivots.len() - 1;
                        b.active = i;
                        b.refresh_pivot(i, k)
                    });
                    let i = self.si();
                    self.show_sheet(i);
                    if let Some(p) = self.sh().pivots.last().cloned() {
                        self.go(p.at.0, p.at.1);
                        self.fit_pivot();
                    }
                }
            }
            "pfields" | "pfilter" | "pgroup" | "pcalc" | "pdetail" | "pdel" | "pchart" => self.pivot_cmd(id, at),
            "refresh" => {
                self.edit(i18n::t("すべて更新"), |b| {
                    for s in 0..b.sheets.len() {
                        for i in 0..b.sheets[s].pivots.len() {
                            b.refresh_pivot(s, i)?;
                        }
                    }
                    Ok(())
                });
            }
            _ => self.exec3(id, at),
        }
    }
    /// 表として扱う範囲（テーブル・フィルター・ひとかたまりの順に探す）
    pub fn data_range(&self, a: (u32, u16)) -> Range {
        let s = self.sh();
        if let Some(t) = s.table_at(a.0, a.1) {
            return Range { r2: t.data().r2, ..t.range };
        }
        s.filter.as_ref().map(|f| f.range).filter(|g| g.has(a.0, a.1)).unwrap_or_else(|| s.region(a.0, a.1))
    }
    fn filter_of(&mut self) -> Option<usize> {
        let a = self.act();
        self.sh().tables.iter().position(|t| t.filter.is_some() && t.range.has(a.0, a.1))
    }

    // ───── 検索と置換 ─────
    fn find_dlg(&mut self, rep: bool) {
        let mut pos = None;
        loop {
            let o = self.find.clone();
            let mut f = Form::new(if rep { i18n::t("検索と置換") } else { i18n::t("検索") }).text(i18n::t("検索する文字列"), &o.what);
            if rep {
                f = f.text(i18n::t("置換後の文字列"), &self.replace);
            }
            f = f
                .combo(i18n::t("検索場所"), &[i18n::t("シート"), i18n::t("ブック")], o.all_sheets as usize)
                .combo(i18n::t("検索方向"), &[i18n::t("行"), i18n::t("列")], o.by_col as usize)
                .combo(i18n::t("検索対象"), &[i18n::t("数式"), i18n::t("値")], o.values as usize)
                .check(i18n::t("大文字と小文字を区別する"), o.case)
                .check(i18n::t("セル内容が完全に同一であるものを検索する"), o.whole)
                .note(i18n::t("* は任意の文字列、? は任意の 1 文字です。"))
                .ok(i18n::t("次を検索"))
                .button(i18n::t("すべて検索"));
            if rep {
                f = f.button(i18n::t("置換")).button(i18n::t("すべて置換"));
            }
            // 表を隠さないよう、右上に出す
            let p = *pos.get_or_insert_with(|| {
                let mut p = POINT { x: self.lay.w - self.px(470), y: self.lay.grid.y + self.px(20) };
                unsafe { ClientToScreen(self.w, &mut p) };
                (p.x, p.y)
            });
            let Some(v) = f.at(p.0, p.1).show(self.w) else { return };
            let k = rep as usize;
            if rep {
                self.replace = v.s(1).into();
            }
            self.find = FindOpt { what: v.s(0).into(), all_sheets: v.i(k + 1) == 1, by_col: v.i(k + 2) == 1, values: v.i(k + 3) == 1 && !rep, case: v.b(k + 4), whole: v.b(k + 5) };
            if self.find.what.is_empty() {
                continue;
            }
            match v.btn {
                0 => {
                    self.find_next(false);
                }
                1 => {
                    let l = self.hits();
                    if l.is_empty() {
                        warn(self.w, i18n::t("検索条件に一致するデータが見つかりません。"));
                        continue;
                    }
                    let t: Vec<String> = l
                        .iter()
                        .take(5000)
                        .filter_map(|k| self.b.sheet(k.0).map(|s| karusheet::tf!("{0}!{1}　{2}", s.name, cell_name(k.1, k.2), self.b.shown(s, k.1, k.2).replace('\n', " "))))
                        .collect();
                    if let Some(f) = Form::new(&karusheet::tf!("{0} 個のセルが見つかりました", l.len())).list("", &t, 0, 16).width(460, 0).ok(i18n::t("移動")).show(self.w) {
                        self.jump_key(l[f.i(0)]);
                        return;
                    }
                }
                2 => {
                    let key = self.key();
                    let (o, to) = (self.find.clone(), self.replace.clone());
                    if self.hits().contains(&key) {
                        self.edit(i18n::t("置換"), |b| b.replace_at(key, &o, &to));
                    }
                    self.find_next(false);
                }
                _ => {
                    let (o, to, l) = (self.find.clone(), self.replace.clone(), self.hits());
                    let n = self.edit(i18n::t("すべて置換"), |b| {
                        let mut n = 0;
                        for k in l {
                            n += b.replace_at(k, &o, &to)? as usize;
                        }
                        Ok(n)
                    });
                    if let Some(n) = n {
                        say(self.w, &if n > 0 { karusheet::tf!("{0} 件を置換しました。", n) } else { i18n::t("置換する対象が見つかりません。").into() });
                    }
                }
            }
        }
    }
    fn hits(&mut self) -> Vec<Key> {
        let sel = self.sels();
        // 範囲を選んでいるときは、その中だけ
        let within = (!(sel.len() == 1 && (sel[0].is_cell() || self.sh().merges.contains(&sel[0]))) && !self.find.all_sheets).then_some(sel);
        self.b.find_all(&self.find, within.as_deref())
    }
    fn find_next(&mut self, back: bool) -> bool {
        let l = self.hits();
        if l.is_empty() {
            warn(self.w, &karusheet::tf!("「{0}」は見つかりません。", self.find.what));
            return false;
        }
        let k = self.key();
        let col = self.find.by_col;
        let ord = |k: &Key, b: &Book| (b.pos(k.0), if col { (k.2 as u32, k.1) } else { (k.1, k.2 as u32) });
        let cur = ord(&k, &self.b);
        let n = if back { l.iter().rev().find(|x| ord(x, &self.b) < cur).or(l.last()) } else { l.iter().find(|x| ord(x, &self.b) > cur).or(l.first()) };
        if let Some(n) = n.copied() {
            let sel = self.sels();
            if sel.iter().any(|g| !g.is_cell() && g.sheet == n.0 && g.has(n.1, n.2)) {
                self.v().act = (n.1, n.2);
                self.reveal(n.1, n.2);
                self.layout();
                self.moved();
            } else {
                self.jump_key(n);
            }
        }
        true
    }
    pub fn jump_key(&mut self, k: Key) {
        if let Some(i) = self.b.pos(k.0) {
            if i != self.si() {
                self.show_sheet(i);
            }
            self.go(k.1, k.2);
        }
    }
    /// 名前ボックスやジャンプの文字から移動する。def なら、無い名前は選択範囲の名前にする
    pub fn goto_text(&mut self, t: &str, def: bool) {
        let t = t.trim();
        if t.is_empty() {
            return self.sync_bar();
        }
        if let Some(v) = self.refs(t) {
            if let Some(i) = self.b.pos(v[0].sheet) {
                if self.b.sheets[i].state != 0 {
                    return warn(self.w, i18n::t("表示していないシートへは移動できません。"));
                }
                if i != self.si() {
                    self.show_sheet(i);
                }
                self.select(v[0]);
                let n = v.len();
                if n > 1 {
                    self.v().sel = v;
                }
                let a = self.act();
                self.reveal(a.0, a.1);
                self.layout();
                self.moved();
            }
        } else if def && Book::valid_name(t) {
            let g = self.sel();
            let src = format!("={}", karusheet::io::chart::full_ref(&self.b, &g));
            self.edit(i18n::t("名前の定義"), |b| b.define(None, t, None, &src, ""));
        } else {
            warn(self.w, i18n::t("参照が正しくありません。"));
            self.sync_bar();
        }
    }
    pub fn name_menu(&mut self) {
        if !self.leave() {
            return;
        }
        let mut v: Vec<String> = self.b.names.iter().filter(|n| !n.hidden).map(|n| n.name.to_string()).collect();
        v.extend(self.b.sheets.iter().flat_map(|s| s.tables.iter()).map(|t| t.name.to_string()));
        if v.is_empty() {
            self.msg = i18n::t("定義された名前はありません").into();
            return self.redraw();
        }
        let q = r(self.px(6), self.lay.fbar.y, self.px(220), self.lay.fbar.h - self.px(4));
        if let Some(i) = pop::list(self.w, q, pop::rows(&v), None) {
            self.goto_text(&v[i], false);
        }
    }
    /// 条件に合うセルを選ぶ
    fn special(&mut self, k: &str) {
        let s = self.sh().clone();
        let id = s.id;
        let a = self.act();
        let sel = self.sels();
        let one = sel.len() == 1 && sel[0].is_cell();
        let u = s.used().unwrap_or((0, 0));
        let area: Vec<Range> = if one { vec![Range::new(id, 0, 0, u.0, u.1)] } else { sel.iter().map(|g| self.b.clip_used(self.b.active, *g)).collect() };
        let mut v: Vec<(u32, u16)> = vec![];
        let within = |r: u32, c: u16| area.iter().any(|g| g.has(r, c));
        match k {
            "region" => {
                let g = s.region(a.0, a.1);
                return self.widen(g);
            }
            "last" => return self.go(u.0, u.1),
            "obj" => {
                if s.objs.is_empty() {
                    return say(self.w, i18n::t("図形やグラフはありません。"));
                }
                self.obj = Some(0);
                return self.moved();
            }
            "note" => v.extend(s.notes.keys()),
            "const" | "formula" | "err" => {
                for g in &area {
                    for (r, c, x) in s.iter(*g) {
                        let ok = match k {
                            "const" => x.f.is_none() && x.has_content(),
                            "formula" => x.f.is_some(),
                            _ => matches!(x.v, Value::Err(_)),
                        };
                        if ok {
                            v.push((r, c));
                        }
                    }
                }
            }
            "blank" => {
                for g in &area {
                    if g.rows() * g.cols() > 2_000_000 {
                        return warn(self.w, i18n::t("範囲が大きすぎます。範囲を選び直してください。"));
                    }
                    for c in g.c1..=g.c2 {
                        v.extend((g.r1..=g.r2).filter(|r| s.get(*r, c).is_none_or(|x| x.v.is_empty() && x.f.is_none())).map(|r| (r, c)));
                    }
                }
            }
            "prec" | "dep" => {
                let key = self.key();
                let g: Vec<Range> = if k == "prec" { self.b.precedents_of(key) } else { self.b.dependents_of(key).into_iter().map(|d| Range::cell(d.0, d.1, d.2)).collect() };
                let g: Vec<Range> = g.into_iter().filter(|g| g.sheet == id).collect();
                return self.select_many(g);
            }
            "cf" => return self.select_many(s.cf.iter().flat_map(|c| c.ranges.clone()).collect()),
            "dv" => return self.select_many(s.dv.iter().flat_map(|c| c.ranges.clone()).collect()),
            "merge" => return self.select_many(s.merges.to_vec()),
            "visible" => {
                let mut out = vec![];
                for g in &area {
                    let runs = |a: u32, b: u32, hid: &dyn Fn(u32) -> bool| {
                        let mut o: Vec<(u32, u32)> = vec![];
                        for i in (a..=b).filter(|i| !hid(*i)) {
                            match o.last_mut() {
                                Some(l) if l.1 + 1 == i => l.1 = i,
                                _ => o.push((i, i)),
                            }
                        }
                        o
                    };
                    for (r1, r2) in runs(g.r1, g.r2, &|r| s.row_hidden(r)) {
                        for (c1, c2) in runs(g.c1 as u32, g.c2 as u32, &|c| s.col_hidden(c as u16)) {
                            out.push(Range::new(id, r1, c1 as u16, r2, c2 as u16));
                        }
                    }
                }
                return self.select_many(out);
            }
            _ => {}
        }
        v.retain(|x| within(x.0, x.1));
        // 縦につながるセルをまとめる
        v.sort_by_key(|x| (x.1, x.0));
        let mut out: Vec<Range> = vec![];
        for (r, c) in v {
            match out.last_mut() {
                Some(g) if g.c1 == c && g.r2 + 1 == r => g.r2 = r,
                _ => out.push(Range::cell(id, r, c)),
            }
        }
        // 同じ行の幅なら横にもつなぐ
        let mut m: Vec<Range> = vec![];
        for g in out {
            match m.iter_mut().rev().take(64).find(|x| x.c2 + 1 == g.c1 && (x.r1, x.r2) == (g.r1, g.r2)) {
                Some(x) => x.c2 = g.c2,
                None => m.push(g),
            }
        }
        self.select_many(m);
    }
    fn select_many(&mut self, mut g: Vec<Range>) {
        if g.is_empty() {
            return warn(self.w, i18n::t("該当するセルが見つかりません。"));
        }
        g.truncate(20_000);
        let l = g[0];
        self.select(l);
        g.rotate_left(1);
        self.v().sel = g;
        self.reveal(l.r1, l.c1);
        self.layout();
        self.moved();
    }

    // ───── 数式 ─────
    /// 編集中ならその位置に、そうでなければ新しい数式として入れる
    pub fn insert_text(&mut self, t: &str) {
        if self.ed.is_none() && !self.begin(Some("="), false) {
            return;
        }
        let (a, b) = self.caret();
        let w: Vec<u16> = self.ed_text().encode_utf16().collect();
        let (a, b) = (a.min(w.len()), b.min(w.len()));
        let n = format!("{}{t}{}", String::from_utf16_lossy(&w[..a]), String::from_utf16_lossy(&w[b..]));
        unsafe { SetFocus(self.ed_box()) };
        self.set_ed(&n, a + t.encode_utf16().count());
    }
    fn auto_sum(&mut self, f: &str) {
        if self.ed.is_some() {
            return self.insert_text(&format!("{f}("));
        }
        let si = self.si();
        let g = self.sel();
        let a = self.act();
        let s = self.sh().clone();
        if g.is_cell() {
            let t = self.b.guess_sum(si, a.0, a.1).map_or(String::new(), |g| g.a1());
            let n = f.len() + 2;
            if self.begin(Some(&format!("={f}({t})")), true) {
                self.set_caret(n, n + t.len());
            }
            return;
        }
        // 範囲を選んでいるとき: 下端か右端の空きに入れる。空きがなければ下に足す
        let g = self.b.clip_used(si, g);
        let empty = |q: Range| !s.iter(q).any(|x| x.2.has_content());
        let mut put: Vec<(u32, u16, Range)> = vec![];
        let (br, rc) = (Range { r1: g.r2, ..g }, Range { c1: g.c2, ..g });
        let right = g.cols() > 1 && empty(rc);
        let down = g.rows() > 1 && empty(br);
        if !right && !down {
            let row = g.rows() == 1;
            if row {
                put.push((g.r1, g.c2 + 1, g));
            } else {
                put.extend((g.c1..=g.c2).map(|c| (g.r2 + 1, c, Range { c1: c, c2: c, ..g })));
            }
        }
        if down {
            put.extend((g.c1..=g.c2 - right as u16).map(|c| (g.r2, c, Range { c1: c, c2: c, r2: g.r2 - 1, ..g })));
        }
        if right {
            put.extend((g.r1..=g.r2).map(|r| (r, g.c2, Range { r1: r, r2: r, c2: g.c2 - 1, ..g })));
        }
        self.edit(i18n::t("オート SUM"), |b| {
            put.iter().try_for_each(|(r, c, x)| b.check_locked(si, Range::cell(g.sheet, *r, *c)).and_then(|_| b.set_input(si, *r, *c, &format!("={f}({})", x.a1()))))
        });
    }
    /// 関数の挿入: 関数を選ぶ
    fn fx(&mut self, find: &str) {
        let mut key = find.to_string();
        let cats = [
            i18n::t("すべて"),
            i18n::t("財務"),
            i18n::t("日付/時刻"),
            i18n::t("数学/三角"),
            i18n::t("統計"),
            i18n::t("検索/行列"),
            i18n::t("データベース"),
            i18n::t("文字列"),
            i18n::t("論理"),
            i18n::t("情報"),
            i18n::t("エンジニアリング"),
            i18n::t("互換性"),
            "Web",
        ];
        let mut cat = 0;
        loop {
            let k = key.to_uppercase();
            let mut v: Vec<&funcs::FnDef> = funcs::all().iter().filter(|f| (cat == 0 || i18n::t(f.cat) == cats[cat]) && (f.name.contains(&k) || f.sig().to_uppercase().contains(&k))).collect();
            v.sort_by_key(|f| (!f.name.starts_with(&k), f.name));
            let n: Vec<&str> = v.iter().map(|f| f.name).collect();
            let Some(f) = Form::new(i18n::t("関数の挿入"))
                .text(i18n::t("検索"), &key)
                .combo(i18n::t("分類"), &cats, cat)
                .list(i18n::t("関数名"), &n, 0, 12)
                .button(i18n::t("絞り込み"))
                .live(|f| v.get(f.i(2)).map_or(String::new(), |d| karusheet::tf!("{0}\n（{1}）", d.sig(), i18n::t(d.cat))))
                .show(self.w)
            else {
                return;
            };
            // 検索の文字や分類を変えたら、絞り込んで出し直す
            if f.btn == 1 || f.s(0) != key || f.i(1) != cat {
                (key, cat) = (f.s(0).into(), f.i(1));
                continue;
            }
            let Some(d) = v.get(f.i(2)) else { continue };
            return self.args(d.name);
        }
    }
    /// 関数の引数を欄に分けて入れる
    fn args(&mut self, name: &str) {
        let Some(i) = funcs::lookup(name) else { return };
        let d = &funcs::all()[i as usize];
        let sig = d.sig();
        let inner = sig[d.name.len() + 1..].trim_end_matches(')').to_string();
        let mut p: Vec<String> = inner.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
        let more = p.last().is_some_and(|x| x.contains("..."));
        if more {
            p.pop();
            while p.len() < 5 {
                p.push(karusheet::tf!("引数{0}（省略可）", p.len() + 1));
            }
        }
        if p.is_empty() {
            return self.insert_text(&format!("{name}()"));
        }
        let a = self.act();
        let id = self.sh().id;
        let guess = if self.ed.is_none() && matches!(name, "SUM" | "AVERAGE" | "COUNT" | "COUNTA" | "MAX" | "MIN" | "PRODUCT" | "MEDIAN") {
            self.b.guess_sum(self.b.active, a.0, a.1).map_or(String::new(), |g| g.a1())
        } else {
            String::new()
        };
        let build = |f: &Vals, n: usize| {
            let mut v: Vec<String> = (0..n).map(|i| f.s(i).trim().to_string()).collect();
            while v.len() > 1 && v.last().is_some_and(|x| x.is_empty()) {
                v.pop();
            }
            // 引用符を忘れた文字は補う
            let v: Vec<String> = v.into_iter().map(|x| if x.is_empty() || self.b.parse(&format!("={x}"), a.0, a.1).is_ok() { x } else { format!("\"{}\"", x.replace('"', "\"\"")) }).collect();
            format!("{name}({})", v.join(","))
        };
        let n = p.len().min(12);
        let mut f = Form::new(&karusheet::tf!("関数の引数 - {0}", name)).width(440, 160);
        for (k, t) in p.iter().take(n).enumerate() {
            f = f.range(t, if k == 0 { &guess } else { "" });
        }
        let own = format!("{}!", karusheet::formula::quote_sheet(&self.sh().name));
        let v = f
            .live(|f| {
                let t = build(f, n);
                let r = self.b.parse(&format!("={t}"), a.0, a.1).map_or("".into(), |x| lit(&self.b.eval_at(&x, id, a.0, a.1)));
                karusheet::tf!("{0}\n\n数式の結果 = {1}", d.sig(), r.chars().take(200).collect::<String>())
            })
            .show(self.w);
        if let Some(v) = v {
            // シートから選んだ参照は、今のシートなら番地だけにする
            let t = build(&v, n).replace(&own, "").replace('$', "");
            self.insert_text(&t);
        }
    }
    fn names(&mut self) {
        loop {
            let v: Vec<(usize, String)> = self
                .b
                .names
                .iter()
                .enumerate()
                .filter(|n| !n.1.hidden)
                .map(|(i, n)| {
                    let sc = n.scope.and_then(|s| self.b.sheet(s)).map_or(i18n::t("ブック").into(), |s| s.name.clone());
                    (i, karusheet::tf!("{0}　　{1}　　({2})", n.name, self.b.print(&n.f, 0, 0, false), sc))
                })
                .collect();
            let t: Vec<&String> = v.iter().map(|x| &x.1).collect();
            let Some(f) =
                Form::new(i18n::t("名前の管理")).list("", &t, 0, 10).width(480, 0).ok(i18n::t("閉じる")).button(i18n::t("新規作成")).button(i18n::t("編集")).button(i18n::t("削除")).show(self.w)
            else {
                return;
            };
            let cur = v.get(f.i(0)).map(|x| x.0);
            match (f.btn, cur) {
                (1, _) => self.def_name(None),
                (2, Some(i)) => self.def_name(Some(i)),
                (3, Some(i)) => {
                    self.edit(i18n::t("名前の削除"), |b| {
                        Rc::make_mut(&mut b.names).remove(i);
                        Ok(())
                    });
                    // 使っている数式を計算し直す
                    self.b.rebuild();
                    self.b.calculate(true);
                    self.after(None);
                }
                (0, _) => return,
                _ => {}
            }
        }
    }
    fn def_name(&mut self, old: Option<usize>) {
        let g = self.sel();
        let a = self.act();
        let s = self.sh().clone();
        let cur = old.map(|i| self.b.names[i].clone());
        // 左か上の文字を名前の候補にする
        let hint = [(a.0, a.1.checked_sub(1)), (a.0.wrapping_sub(1), Some(a.1))]
            .into_iter()
            .filter_map(|(r, c)| if let Value::Str(t) = s.val(r, c?) { Some(t.to_string()) } else { None })
            .find(|t| Book::valid_name(t))
            .unwrap_or_default();
        let src = cur.as_ref().map_or_else(|| karusheet::io::chart::full_ref(&self.b, &g), |n| self.b.print(&n.f, 0, 0, false));
        let mut sc = vec![i18n::t("ブック").to_string()];
        sc.extend(self.b.sheets.iter().map(|s| s.name.clone()));
        let k = cur.as_ref().and_then(|n| n.scope).and_then(|i| self.b.pos(i)).map_or(0, |i| i + 1);
        let Some(f) = Form::new(if old.is_some() { i18n::t("名前の編集") } else { i18n::t("新しい名前") })
            .text(i18n::t("名前"), cur.as_ref().map_or(&hint, |n| &n.name))
            .combo(i18n::t("範囲"), &sc, k)
            .range(i18n::t("参照範囲（数式も可）"), &format!("={src}"))
            .text(i18n::t("コメント"), cur.as_ref().map_or("", |n| &n.comment))
            .width(420, 150)
            .show(self.w)
        else {
            return;
        };
        let scope = f.i(1).checked_sub(1).map(|i| self.b.sheets[i].id);
        let t = format!("={}", f.s(2).trim().trim_start_matches('='));
        self.edit(i18n::t("名前の定義"), |b| b.define(old, f.s(0).trim(), scope, &t, f.s(3)));
    }
    /// 数式の検証: 内側から順に値へ置き換える
    fn eval_steps(&mut self) {
        let k = self.key();
        let Some(f) = self.sh().get(k.1, k.2).and_then(|x| x.f.clone()) else { return warn(self.w, i18n::t("数式の入ったセルを選んでください。")) };
        fn value(v: Value) -> Option<Expr> {
            Some(match v {
                Value::Num(n) => Expr::Num(n.to_bits()),
                Value::Str(s) => Expr::Str(s),
                Value::Bool(b) => Expr::Bool(b),
                Value::Err(e) => Expr::Err(e),
                Value::Empty => Expr::Num(0f64.to_bits()),
                _ => return None,
            })
        }
        fn done(e: &Expr) -> bool {
            matches!(e, Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Err(_) | Expr::Missing | Expr::Range(..) | Expr::Array(_) | Expr::Table { .. })
        }
        // いちばん内側の、まだ値になっていない部分を1つ計算する
        fn step(e: &Expr, b: &Book, k: Key, hit: &mut bool) -> Expr {
            if *hit || done(e) {
                return e.clone();
            }
            let n = match e {
                // 条件で計算する部分が変わる関数は、まとめて計算する
                Expr::Func(i, _) if matches!(funcs::all()[*i as usize].name, "LET" | "LAMBDA" | "MAP" | "REDUCE" | "SCAN" | "BYROW" | "BYCOL" | "MAKEARRAY") => e.clone(),
                _ => e.map(&mut |x| step(x, b, k, hit)),
            };
            if *hit {
                return n;
            }
            match value(b.eval_at(&Formula { ast: n.clone(), opaque: None, legacy: false, cse: None }, k.0, k.1, k.2)) {
                Some(v) => {
                    *hit = true;
                    v
                }
                None => n,
            }
        }
        let mut cur = (*f).clone();
        let mut log = vec![format!("={}", self.b.print(&cur, k.1, k.2, false))];
        for _ in 0..200 {
            let mut hit = false;
            let n = step(&cur.ast, &self.b, k, &mut hit);
            if !hit {
                break;
            }
            cur.ast = n;
            log.push(format!("={}", self.b.print(&cur, k.1, k.2, false)));
        }
        let mut n = 1;
        while let Some(f) = Form::new(i18n::t("数式の検証"))
            .multi("", &log[..n].join("\n"), 14)
            .width(520, 0)
            .ok(if n < log.len() { i18n::t("検証") } else { i18n::t("閉じる") })
            .button(i18n::t("最後まで"))
            .show(self.w)
        {
            if f.btn == 0 && n >= log.len() {
                break;
            }
            n = if f.btn == 1 { log.len() } else { n + 1 };
        }
    }

    // ───── 並べ替え ─────
    fn sort_dlg(&mut self) {
        let si = self.si();
        let a = self.act();
        let g = self.sel();
        let g = if g.is_cell() { self.data_range(a) } else { self.b.clip_used(si, g) };
        if g.is_cell() {
            return warn(self.w, i18n::t("並べ替えるデータを選んでください。"));
        }
        let s = self.sh().clone();
        let h = self.b.has_header(si, g) || s.table_at(a.0, a.1).is_some();
        let mut names = vec![i18n::t("(なし)").to_string()];
        names.extend((g.c1..=g.c2).map(|c| if h { format!("{} ({})", self.b.shown(&s, g.r1, c), col_name(c)) } else { karusheet::tf!("列 {0}", col_name(c)) }));
        let mut ord: Vec<String> = [i18n::t("昇順"), i18n::t("降順"), i18n::t("セルの色を上に"), i18n::t("フォントの色を上に")].iter().map(|s| s.to_string()).collect();
        ord.extend(LISTS.iter().map(|l| format!("{}, {}, {}...", l[0], l[1], l[2])));
        let col = (a.1.clamp(g.c1, g.c2) - g.c1) as usize + 1;
        let mut f = Form::new(i18n::t("並べ替え"))
            .width(420, 150)
            .check(i18n::t("先頭行をデータの見出しとして使用する"), h)
            .check(i18n::t("大文字と小文字を区別する"), false)
            .check(i18n::t("左右に並べ替える（キーは行番号）"), false);
        for k in 0..4 {
            f = f.combo(if k == 0 { i18n::t("最優先されるキー") } else { i18n::t("次に優先されるキー") }, &names, if k == 0 { col } else { 0 }).combo(i18n::t("順序"), &ord, 0);
        }
        f = f.color(i18n::t("上に置く色"), None);
        let Some(v) = f.show(self.w) else { return };
        let mut keys = vec![];
        for k in 0..4 {
            let (i, o) = (v.i(3 + k * 2), v.i(4 + k * 2));
            if i > 0 && i < names.len() {
                let mut x = SortKey::new(i - 1, o == 1);
                if o == 2 || o == 3 {
                    (x.by, x.color) = (o as u8 - 1, v.c(11).unwrap_or(AUTO));
                } else if o > 3 {
                    x.list = Some(o - 4);
                }
                keys.push(x);
            }
        }
        if keys.is_empty() {
            return;
        }
        let side = v.b(2);
        let g = if side { Range { c1: g.c1 + v.b(0) as u16, ..g } } else { Range { r1: g.r1 + v.b(0) as u32, ..g } };
        self.edit(i18n::t("並べ替え"), |b| b.sort(si, g, &keys, side, v.b(1)));
    }
    /// フィルターの条件を決めて反映する
    fn set_filter(&mut self, tbl: Option<usize>, c: u16, f: Option<FilterCol>) {
        let si = self.si();
        self.edit(i18n::t("フィルター"), |b| {
            let d = b.sheet_mut(si);
            let x = match tbl {
                Some(i) => Rc::make_mut(&mut d.tables[i]).filter.as_mut(),
                None => d.filter.as_mut(),
            }
            .ok_or(i18n::t("フィルターが設定されていません。"))?;
            let k = c.checked_sub(x.range.c1).ok_or(i18n::t("フィルターの範囲の外です。"))?;
            match f {
                Some(f) => {
                    x.cols.insert(k, f);
                }
                None => {
                    x.cols.remove(&k);
                }
            }
            b.apply_filter(si, tbl);
            Ok(())
        });
        let s = self.sh().clone();
        let g = match tbl {
            Some(i) => s.tables[i].data(),
            None => s.filter.as_ref().map_or(s.all(), |f| Range { r1: f.range.r1 + 1, ..f.range }),
        };
        if g.r1 <= g.r2 {
            let n = (g.r1..=g.r2).filter(|r| !s.row_hidden(*r)).count();
            self.msg = karusheet::tf!("{0} レコード中 {1} 個が見つかりました", g.rows(), n);
            self.redraw();
        }
    }
    /// 見出しの ▼ を押したとき
    pub fn filter_menu(&mut self, rw: u32, c: u16, tbl: Option<usize>, q: R) {
        let s = self.sh().clone();
        let si = self.si();
        if s.protect.on {
            return warn(self.w, i18n::t("シートが保護されているため、フィルターは変更できません。"));
        }
        let (f, end) = match tbl {
            Some(i) => (s.tables[i].filter.clone(), s.tables[i].data().r2),
            None => (s.filter.clone(), s.filter.as_ref().map_or(0, |f| f.range.r2)),
        };
        let Some(f) = f else { return };
        let g = self.b.clip_used(si, Range { r1: rw + 1, r2: end, ..f.range });
        let k = c - f.range.c1;
        // ほかの列の条件で隠れている行の値は出さない
        let others: Vec<_> = f.cols.iter().filter(|x| *x.0 != k).map(|(k, x)| (g.c1 + k, x, self.b.filter_stat(&s, g, g.c1 + k, x))).collect();
        let mut vals: Vec<(Value, String)> = vec![];
        let mut seen = std::collections::HashSet::new();
        for r in g.r1..=g.r2 {
            if others.iter().all(|(c, x, st)| self.b.filter_hit(&s, r, *c, x, st)) {
                let t = self.b.shown(&s, r, c);
                if seen.insert(t.clone()) {
                    vals.push((s.val(r, c), t));
                }
            }
        }
        vals.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        vals.truncate(10_000);
        let now = f.cols.get(&k);
        let on = |t: &str| match now {
            Some(FilterCol::Values(l, b)) => {
                if t.is_empty() {
                    *b
                } else {
                    l.iter().any(|x| x == t)
                }
            }
            Some(_) => false,
            None => true,
        };
        let items: Vec<(String, bool)> = vals.iter().map(|(_, t)| (if t.is_empty() { i18n::t("(空白セル)").into() } else { t.clone() }, on(t))).collect();
        let mut p = POINT { x: q.x - self.px(60), y: q.bottom() + 2 };
        unsafe { ClientToScreen(self.w, &mut p) };
        let head = self.b.shown(&s, rw, c);
        let Some(v) = Form::new(&karusheet::tf!("フィルター: {0}", head))
            .checks("", items, 10, true)
            .width(420, 0)
            .button(i18n::t("昇順"))
            .button(i18n::t("降順"))
            .button(i18n::t("条件..."))
            .button(i18n::t("解除"))
            .at(p.x, p.y)
            .show(self.w)
        else {
            return;
        };
        match v.btn {
            0 => {
                let l = v.l(0);
                if l.iter().all(|x| *x) {
                    return self.set_filter(tbl, c, None);
                }
                let pick: Vec<String> = vals.iter().zip(&l).filter(|x| *x.1 && !x.0 .1.is_empty()).map(|x| x.0 .1.clone()).collect();
                let blank = vals.iter().zip(&l).any(|x| *x.1 && x.0 .1.is_empty());
                if pick.is_empty() && !blank {
                    return warn(self.w, i18n::t("表示する項目を 1 つ以上選んでください。"));
                }
                self.set_filter(tbl, c, Some(FilterCol::Values(pick, blank)));
            }
            1 | 2 => {
                let d = v.btn == 2;
                self.edit(i18n::t("並べ替え"), |b| b.sort(si, g, &[SortKey::new((c - g.c1) as usize, d)], false, false));
            }
            3 => {
                let ops = [
                    i18n::t("(なし)"),
                    i18n::t("に等しい"),
                    i18n::t("に等しくない"),
                    i18n::t("より大きい"),
                    i18n::t("より小さい"),
                    i18n::t("以上"),
                    i18n::t("以下"),
                    i18n::t("を含む"),
                    i18n::t("を含まない"),
                    i18n::t("で始まる"),
                    i18n::t("で終わる"),
                ];
                let Some(v) = Form::new(i18n::t("フィルターの条件"))
                    .page(i18n::t("値の条件"))
                    .text(i18n::t("値 1"), "")
                    .combo(i18n::t("条件 1"), &ops, 1)
                    .combo(i18n::t("組み合わせ"), &[i18n::t("AND（両方）"), i18n::t("OR（どちらか）")], 0)
                    .text(i18n::t("値 2"), "")
                    .combo(i18n::t("条件 2"), &ops, 0)
                    .page(i18n::t("トップテン"))
                    .combo(i18n::t("種類"), &[i18n::t("使わない"), i18n::t("上位"), i18n::t("下位"), i18n::t("平均より上"), i18n::t("平均より下")], 0)
                    .text(i18n::t("数"), "10")
                    .combo(i18n::t("単位"), &[i18n::t("項目"), i18n::t("パーセント")], 0)
                    .page(i18n::t("色"))
                    .combo(i18n::t("種類"), &[i18n::t("使わない"), i18n::t("セルの色"), i18n::t("フォントの色")], 0)
                    .color(i18n::t("色"), None)
                    .show(self.w)
                else {
                    return;
                };
                let one = |t: &str, o: usize| -> Option<(u8, String)> {
                    Some(match o {
                        1 => (2, t.into()),
                        2 => (3, t.into()),
                        3..=6 => (o as u8 + 1, t.into()),
                        7 => (2, format!("*{t}*")),
                        8 => (3, format!("*{t}*")),
                        9 => (2, format!("{t}*")),
                        10 => (2, format!("*{t}")),
                        _ => return None,
                    })
                };
                let x = if v.i(5) == 1 || v.i(5) == 2 {
                    FilterCol::Top(v.n(6).unwrap_or(10.0).max(1.0), v.i(7) == 1, v.i(5) == 2)
                } else if v.i(5) > 2 {
                    FilterCol::Avg(v.i(5) == 3)
                } else if v.i(8) > 0 {
                    FilterCol::Color(v.c(9).unwrap_or(AUTO), v.i(8) == 1)
                } else {
                    let l: Vec<(u8, String)> = [one(v.s(0), v.i(1)), one(v.s(3), v.i(4))].into_iter().flatten().collect();
                    if l.is_empty() {
                        return;
                    }
                    FilterCol::Custom(l, v.i(2) == 0)
                };
                self.set_filter(tbl, c, Some(x));
            }
            _ => self.set_filter(tbl, c, None),
        }
    }

    // ───── 入力規則 ─────
    pub fn dv_open(&mut self, q: R) {
        let a = self.act();
        let s = self.sh().clone();
        let Some(d) = self.b.dv_at(&s, a.0, a.1) else { return };
        let v = self.b.dv_list(&s, d, a.0, a.1);
        let cur = self.b.shown(&s, a.0, a.1);
        let c = self.cell_rect(a.0, a.1);
        let w = (c.w + q.w).max(self.px(120));
        if let Some(i) = pop::list(self.w, r(c.x, c.y, w, c.h), pop::rows(&v), v.iter().position(|x| *x == cur)) {
            let t = v[i].clone();
            self.put_text(&t);
        }
    }
    /// 同じ列に入力済みの値から選ぶ
    pub fn pick_from_column(&mut self) {
        let a = self.act();
        let s = self.sh().clone();
        let g = s.region(a.0, a.1);
        let mut v: Vec<String> = s.col_iter(a.1, g.r1, g.r2).filter_map(|x| if let Value::Str(t) = &x.1.v { Some(t.to_string()) } else { None }).collect();
        v.sort();
        v.dedup();
        let c = self.cell_rect(a.0, a.1);
        if let Some(i) = pop::list(self.w, r(c.x, c.y, c.w.max(self.px(120)), c.h), pop::rows(&v), None) {
            let t = v[i].clone();
            self.put_text(&t);
        }
    }
    fn dv_dlg(&mut self) {
        let si = self.si();
        let a = self.act();
        let sel = self.sels();
        let s = self.sh().clone();
        let o = self.b.dv_at(&s, a.0, a.1).cloned().unwrap_or(Validation { blank: true, dropdown: true, show_prompt: true, show_error: true, ..Default::default() });
        let txt = |f: &Option<Rc<Formula>>| {
            f.as_ref().map_or(String::new(), |f| match &f.ast {
                Expr::Str(t) if o.kind == 3 => t.to_string(),
                Expr::Num(n) if o.kind == 4 => numfmt::format_num(f64::from_bits(*n), "yyyy/m/d").text,
                Expr::Num(n) if o.kind == 5 => numfmt::format_num(f64::from_bits(*n), "h:mm").text,
                Expr::Num(n) => numfmt::general(f64::from_bits(*n)),
                _ => format!("={}", self.b.print(f, a.0, a.1, false)),
            })
        };
        let Some(f) = Form::new(i18n::t("データの入力規則"))
            .page(i18n::t("設定"))
            .combo(
                i18n::t("入力値の種類"),
                &[i18n::t("すべての値"), i18n::t("整数"), i18n::t("小数点数"), i18n::t("リスト"), i18n::t("日付"), i18n::t("時刻"), i18n::t("文字列（長さ指定）"), i18n::t("ユーザー設定（数式）")],
                o.kind as usize,
            )
            .combo(i18n::t("データ"), &i18n::tv(&OPS_JA), o.op as usize)
            .range(i18n::t("値・元の値・数式"), &txt(&o.f1))
            .range(i18n::t("最大値（～の間のとき）"), &txt(&o.f2))
            .check(i18n::t("空白を無視する"), o.blank)
            .check(i18n::t("ドロップダウン リストから選択する"), o.dropdown)
            .note(i18n::t("リストは「りんご,みかん,ぶどう」のように書くか、範囲を選びます。"))
            .page(i18n::t("入力時メッセージ"))
            .check(i18n::t("セルを選択したときに表示する"), o.show_prompt)
            .text(i18n::t("タイトル"), &o.prompt.0)
            .multi(i18n::t("メッセージ"), &o.prompt.1, 4)
            .page(i18n::t("エラー メッセージ"))
            .check(i18n::t("無効なデータが入力されたらエラーを表示する"), o.show_error)
            .combo(i18n::t("スタイル"), &[i18n::t("停止"), i18n::t("注意"), i18n::t("情報")], o.err_style as usize)
            .text(i18n::t("タイトル"), &o.error.0)
            .multi(i18n::t("メッセージ"), &o.error.1, 4)
            .width(440, 160)
            .button(i18n::t("すべてクリア"))
            .show(self.w)
        else {
            return;
        };
        let kind = if f.btn == 1 { 0 } else { f.i(0) as u8 };
        let get = |t: &str| -> Res<Option<Rc<Formula>>> {
            let t = t.trim();
            if t.is_empty() {
                return Ok(None);
            }
            // リストの候補は文字のまま、範囲や数式はそのまま読む
            let src = if kind == 3 && !t.starts_with('=') && (t.contains(',') || self.refs(t).is_none()) {
                format!("=\"{}\"", t.replace('、', ",").replace('"', "\"\""))
            } else if t.starts_with('=') {
                t.into()
            } else if let Some((n, _)) = numfmt::parse_number(t) {
                format!("={n}")
            } else {
                format!("={t}")
            };
            self.b.parse(&src, a.0, a.1).map(Some)
        };
        let Some((f1, f2)) = self.ok((|| Ok((get(f.s(2))?, get(f.s(3))?)))()) else { return };
        if kind > 0 && (f1.is_none() || (f2.is_none() && f.i(1) < 2 && !matches!(kind, 3 | 7))) {
            return warn(self.w, i18n::t("値を入力してください。"));
        }
        let n = Validation {
            ranges: sel.clone(),
            kind,
            op: f.i(1) as u8,
            f1,
            f2,
            blank: f.b(4),
            dropdown: f.b(5),
            show_prompt: f.b(7),
            prompt: (f.s(8).into(), f.s(9).into()),
            show_error: f.b(10),
            err_style: f.i(11) as u8,
            error: (f.s(12).into(), f.s(13).into()),
        };
        self.edit(i18n::t("データの入力規則"), |b| {
            let d = b.sheet_mut(si);
            let mut v: Vec<Validation> = d.dv.to_vec();
            for g in &sel {
                v = v.into_iter().filter_map(|x| karusheet::ops::cut_ranges(&x.ranges, *g).map(|ranges| Validation { ranges, ..x })).collect();
            }
            if kind > 0 || !n.prompt.1.is_empty() {
                v.push(n);
            }
            d.dv = Rc::new(v);
            Ok(())
        });
    }

    // ───── シナリオ ─────
    fn scenarios(&mut self) {
        let si = self.si();
        loop {
            let s = self.sh().clone();
            let v: Vec<String> = s.scenarios.iter().map(|x| karusheet::tf!("{0}　({1})", x.name, x.cells.iter().map(|c| cell_name(c.0, c.1)).collect::<Vec<_>>().join(", "))).collect();
            let Some(f) =
                Form::new(i18n::t("シナリオの登録と管理")).list("", &v, 0, 8).width(460, 0).ok(i18n::t("表示")).button(i18n::t("追加")).button(i18n::t("削除")).button(i18n::t("情報")).show(self.w)
            else {
                return;
            };
            let i = f.i(0);
            match f.btn {
                0 if i < v.len() => {
                    self.edit(i18n::t("シナリオの表示"), |b| b.scenario_show(si, i));
                    return;
                }
                1 => {
                    let g = self.sel();
                    let Some(f) = Form::new(i18n::t("シナリオの追加")).text(i18n::t("シナリオ名"), "").range(i18n::t("変化させるセル"), &self.ref_text(&g)).show(self.w) else {
                        continue;
                    };
                    let Some(g) = self.refs(f.s(1)) else {
                        warn(self.w, i18n::t("変化させるセルが正しくありません。"));
                        continue;
                    };
                    let cells: Vec<(u32, u16)> = g.iter().flat_map(|g| (g.r1..=g.r2.min(g.r1 + 99)).flat_map(move |r| (g.c1..=g.c2.min(g.c1 + 99)).map(move |c| (r, c)))).take(32).collect();
                    let name = f.s(0).trim().to_string();
                    if name.is_empty() {
                        continue;
                    }
                    let mut q = Form::new(i18n::t("シナリオの値"));
                    for (r, c) in &cells {
                        q = q.text(&cell_name(*r, *c), &self.b.input_text(s.id, *r, *c));
                    }
                    let Some(q) = q.show(self.w) else { continue };
                    let x = Scenario { name, cells: cells.iter().enumerate().map(|(i, k)| (k.0, k.1, q.s(i).to_string())).collect() };
                    self.edit(i18n::t("シナリオの追加"), |b| {
                        let d = Rc::make_mut(&mut b.sheet_mut(si).scenarios);
                        d.retain(|y| y.name != x.name);
                        d.push(x);
                        Ok(())
                    });
                }
                2 if i < v.len() => {
                    self.edit(i18n::t("シナリオの削除"), |b| {
                        Rc::make_mut(&mut b.sheet_mut(si).scenarios).remove(i);
                        Ok(())
                    });
                }
                3 if !v.is_empty() => {
                    let Some(f) = Form::new(i18n::t("シナリオの情報")).range(i18n::t("結果を出力するセル"), "").show(self.w) else { continue };
                    let Some(g) = self.refs(f.s(0)) else { continue };
                    let cells: Vec<(u32, u16)> = g.iter().map(|g| (g.r1, g.c1)).collect();
                    self.edit(i18n::t("シナリオの情報"), |b| b.scenario_summary(si, &cells));
                    self.show_sheet(si);
                    return;
                }
                _ => {}
            }
        }
    }

    // ───── 条件付き書式 ─────
    fn cf_menu(&mut self, at: (i32, i32)) {
        let mut v: Vec<(String, String)> = vec![];
        let mut add = |a: &str, b: &str| v.push((a.into(), b.into()));
        add(">", i18n::t("セルの強調表示ルール"));
        for (k, t) in [
            ("4", i18n::t("指定の値より大きい...")),
            ("5", i18n::t("指定の値より小さい...")),
            ("0", i18n::t("指定の範囲内...")),
            ("2", i18n::t("指定の値に等しい...")),
            ("6", i18n::t("指定の値以上...")),
            ("7", i18n::t("指定の値以下...")),
        ] {
            add(&format!("op{k}"), t);
        }
        for (k, t) in [
            ("text", i18n::t("文字列...")),
            ("time", i18n::t("日付...")),
            ("dup", i18n::t("重複する値...")),
            ("uniq", i18n::t("一意の値...")),
            ("blank", i18n::t("空白...")),
            ("err", i18n::t("エラー...")),
        ] {
            add(k, t);
        }
        add("<", "");
        add(">", i18n::t("上位/下位ルール"));
        for (k, t) in [
            ("top", i18n::t("上位 10 項目...")),
            ("topp", i18n::t("上位 10%...")),
            ("bot", i18n::t("下位 10 項目...")),
            ("botp", i18n::t("下位 10%...")),
            ("above", i18n::t("平均より上...")),
            ("below", i18n::t("平均より下...")),
        ] {
            add(k, t);
        }
        add("<", "");
        add(">", i18n::t("データ バー"));
        for (i, c) in BAR_COLORS.iter().enumerate() {
            add(&format!("bar{i}"), &karusheet::tf!("グラデーション: {0}", i18n::t(c.0)));
        }
        add("-", "");
        for (i, c) in BAR_COLORS.iter().enumerate() {
            add(&format!("sol{i}"), &karusheet::tf!("単色: {0}", i18n::t(c.0)));
        }
        add("<", "");
        add(">", i18n::t("カラー スケール"));
        for (i, c) in SCALES.iter().enumerate() {
            add(&format!("scale{i}"), i18n::t(c.0));
        }
        add("<", "");
        add(">", i18n::t("アイコン セット"));
        for (i, c) in ICONS_JA.iter().enumerate() {
            add(&format!("icon{i}"), i18n::t(c));
        }
        add("<", "");
        add("-", "");
        add("expr", i18n::t("数式を使ったルール..."));
        add("clr", i18n::t("選択したセルからルールをクリア"));
        add("clrs", i18n::t("シート全体からルールをクリア"));
        add("mng", i18n::t("ルールの管理..."));
        let Some(k) = self.menu(&v, at) else { return };
        let si = self.si();
        let sel = self.sels();
        let n = |p: &str| k.strip_prefix(p).and_then(|x| x.parse::<usize>().ok());
        let rule = if let Some(i) = n("bar").or(n("sol")) {
            Some((Rule::Bar { min: Cfvo::Min, max: Cfvo::Max, color: BAR_COLORS[i].1, solid: k.starts_with("sol"), only: false }, Dxf::default()))
        } else if let Some(i) = n("scale") {
            let c = SCALES[i].1;
            let p: Vec<Cfvo> = if c.len() == 3 { vec![Cfvo::Min, Cfvo::Percentile(50.0), Cfvo::Max] } else { vec![Cfvo::Min, Cfvo::Max] };
            Some((Rule::Scale(p.into_iter().zip(c.iter().copied()).collect()), Dxf::default()))
        } else if let Some(i) = n("icon") {
            let m = ICONS[i].as_bytes()[0] - b'0';
            let th = (0..m).map(|j| Cfvo::Percent(if m == 3 { [0.0, 33.0, 67.0][j as usize] } else { (100 / m as u32 * j as u32) as f64 })).collect();
            Some((Rule::Icons { set: i as u8, th, reverse: false, only: false }, Dxf::default()))
        } else if k == "clr" || k == "clrs" {
            self.edit(i18n::t("ルールのクリア"), |b| {
                let d = b.sheet_mut(si);
                let mut v = if k == "clrs" { vec![] } else { d.cf.to_vec() };
                for g in &sel {
                    v = v.into_iter().filter_map(|x| karusheet::ops::cut_ranges(&x.ranges, *g).map(|ranges| CondFmt { ranges, ..x })).collect();
                }
                d.cf = Rc::new(v);
                Ok(())
            });
            None
        } else if k == "mng" {
            return self.cf_manage();
        } else {
            self.cf_form(&k)
        };
        if let Some((rule, dxf)) = rule {
            self.edit(i18n::t("条件付き書式"), |b| {
                Rc::make_mut(&mut b.sheet_mut(si).cf).insert(0, CondFmt { ranges: sel, rule, dxf, stop: false });
                Ok(())
            });
        }
    }
    fn cf_form(&mut self, k: &str) -> Option<(Rule, Dxf)> {
        let a = self.act();
        let names: Vec<&str> = DXF.iter().map(|d| i18n::t(d.0)).collect();
        let op: Option<u8> = k.strip_prefix("op").and_then(|x| x.parse().ok());
        let mut f = Form::new(i18n::t("条件付き書式")).width(420, 130);
        // 書式の項目が始まる番号
        let at = match k {
            _ if op.is_some() => {
                f = f.range(i18n::t("値または数式"), "").range(if op == Some(0) { i18n::t("最大値") } else { i18n::t("（使いません）") }, "");
                2
            }
            "text" => {
                f = f.combo(i18n::t("条件"), &[i18n::t("次の値を含む"), i18n::t("次の値を含まない"), i18n::t("次の値で始まる"), i18n::t("次の値で終わる")], 0).text(i18n::t("文字列"), "");
                2
            }
            "time" => {
                f = f.combo(i18n::t("期間"), &i18n::tv(&TIME_JA), 1);
                1
            }
            "blank" => {
                f = f.combo(i18n::t("対象"), &[i18n::t("空白のセル"), i18n::t("空白でないセル")], 0);
                1
            }
            "err" => {
                f = f.combo(i18n::t("対象"), &[i18n::t("エラーのセル"), i18n::t("エラーでないセル")], 0);
                1
            }
            "top" | "topp" | "bot" | "botp" => {
                f = f.text(if k.ends_with('p') { i18n::t("パーセント") } else { i18n::t("項目の数") }, "10");
                1
            }
            "expr" => {
                f = f.range(i18n::t("数式"), "=").note(i18n::t("数式が TRUE になるセルに書式を付けます。左上のセルを基準に書きます。例: =$B2>100"));
                2
            }
            _ => 0,
        };
        let v = f.combo(i18n::t("書式"), &names, 0).color(i18n::t("文字の色"), None).color(i18n::t("塗りつぶし"), None).check(i18n::t("太字"), false).show(self.w)?;
        let (_, c, b) = DXF[v.i(at)];
        let custom = v.i(at) == 5;
        let dxf = Dxf { color: if custom { v.c(at + 1) } else { c }, fill: if custom { v.c(at + 2) } else { b }, bold: v.b(at + 3).then_some(true), ..Default::default() };
        let parse = |t: &str| {
            self.ok(self.b.parse(&format!("={}", t.trim().trim_start_matches('=')), a.0, a.1).or_else(|e| {
                if t.trim().is_empty() {
                    Err(e)
                } else {
                    self.b.parse(&format!("=\"{}\"", t.trim().replace('"', "\"\"")), a.0, a.1)
                }
            }))
        };
        // 日付などはそのまま数値として読む
        let val = |t: &str| numfmt::parse_number(t.trim()).map_or_else(|| parse(t), |n| parse(&n.0.to_string()));
        let rule = match k {
            _ if op.is_some() => Rule::CellIs(op?, val(v.s(0))?, if op == Some(0) { Some(val(v.s(1))?) } else { None }),
            "text" => Rule::Text(v.i(0) as u8, v.s(1).into()),
            "time" => Rule::Time(v.i(0) as u8),
            "dup" | "uniq" => Rule::Dup(k == "dup"),
            "blank" => Rule::Blanks(v.i(0) == 0),
            "err" => Rule::Errors(v.i(0) == 0),
            "top" | "topp" | "bot" | "botp" => Rule::Top { n: v.n(0).unwrap_or(10.0).clamp(1.0, 1000.0) as u32, pct: k.ends_with('p'), bottom: k.starts_with("bot") },
            "above" | "below" => Rule::Avg { below: k == "below", equal: false },
            _ => Rule::Expr(self.ok(self.b.parse(&format!("={}", v.s(0).trim().trim_start_matches('=')), a.0, a.1))?),
        };
        Some((rule, dxf))
    }
    fn cf_text(&self, c: &CondFmt) -> String {
        let g = c.ranges[0];
        let p = |f: &Rc<Formula>| self.b.print(f, g.r1, g.c1, false);
        let t = match &c.rule {
            Rule::CellIs(o, a, b) => karusheet::tf!("セルの値が{0}: {1}{2}", i18n::t(OPS_JA[*o as usize & 7]), p(a), b.as_ref().map_or(String::new(), |b| format!(" ～ {}", p(b)))),
            Rule::Expr(f) => karusheet::tf!("数式: ={0}", p(f)),
            Rule::Text(k, t) => karusheet::tf!("「{0}」{1}", t, ["を含む", "を含まない", "で始まる", "で終わる"][*k as usize & 3]),
            Rule::Time(k) => karusheet::tf!("日付: {0}", i18n::t(TIME_JA[*k as usize % 10])),
            Rule::Top { n, pct, bottom } => format!("{} {n}{}", if *bottom { i18n::t("下位") } else { i18n::t("上位") }, if *pct { "%" } else { i18n::t(" 項目") }),
            Rule::Avg { below, .. } => if *below { i18n::t("平均より下") } else { i18n::t("平均より上") }.into(),
            Rule::Dup(d) => if *d { i18n::t("重複する値") } else { i18n::t("一意の値") }.into(),
            Rule::Blanks(b) => if *b { i18n::t("空白") } else { i18n::t("空白でない") }.into(),
            Rule::Errors(b) => if *b { i18n::t("エラー") } else { i18n::t("エラーでない") }.into(),
            Rule::Scale(_) => i18n::t("カラー スケール").into(),
            Rule::Bar { .. } => i18n::t("データ バー").into(),
            Rule::Icons { set, .. } => karusheet::tf!("アイコン: {0}", i18n::t(ICONS_JA[*set as usize % 17])),
        };
        karusheet::tf!("{0}　→ {1}", t, c.ranges.iter().map(|g| g.a1()).collect::<Vec<_>>().join(", "))
    }
    fn cf_manage(&mut self) {
        let si = self.si();
        let mut cur = 0;
        loop {
            let s = self.sh().clone();
            let v: Vec<String> = s.cf.iter().map(|c| self.cf_text(c)).collect();
            let Some(f) = Form::new(i18n::t("条件付き書式ルールの管理"))
                .list("", &v, cur, 10)
                .note(i18n::t("上にあるルールほど優先されます。"))
                .width(560, 0)
                .ok(i18n::t("閉じる"))
                .button(i18n::t("編集"))
                .button(i18n::t("削除"))
                .button(i18n::t("上へ"))
                .button(i18n::t("下へ"))
                .show(self.w)
            else {
                return;
            };
            cur = f.i(0);
            if f.btn == 0 {
                return;
            }
            if cur >= v.len() {
                continue;
            }
            let i = cur;
            if f.btn == 1 {
                let c = s.cf[i].clone();
                let g = c.ranges[0];
                let src = match &c.rule {
                    Rule::CellIs(_, f, _) | Rule::Expr(f) => format!("={}", self.b.print(f, g.r1, g.c1, false)),
                    Rule::Text(_, t) => t.clone(),
                    Rule::Top { n, .. } => n.to_string(),
                    _ => String::new(),
                };
                let only = matches!(c.rule, Rule::Bar { only: true, .. } | Rule::Icons { only: true, .. });
                let rev = matches!(c.rule, Rule::Icons { reverse: true, .. });
                let t = c.ranges.iter().map(|g| g.abs_a1()).collect::<Vec<_>>().join(",");
                let Some(f) = Form::new(i18n::t("ルールの編集"))
                    .range(i18n::t("適用先"), &t)
                    .range(i18n::t("値・数式"), &src)
                    .color(i18n::t("文字の色"), c.dxf.color)
                    .color(i18n::t("塗りつぶし"), c.dxf.fill)
                    .check(i18n::t("太字"), c.dxf.bold == Some(true))
                    .check(i18n::t("条件を満たす場合は停止"), c.stop)
                    .check(i18n::t("棒・アイコンのみ表示（値を隠す）"), only)
                    .check(i18n::t("アイコンの順序を逆にする"), rev)
                    .show(self.w)
                else {
                    continue;
                };
                let Some(ranges) = self.refs(f.s(0)) else {
                    warn(self.w, i18n::t("適用先が正しくありません。"));
                    continue;
                };
                let mut n = CondFmt { ranges, stop: f.b(5), ..c };
                (n.dxf.color, n.dxf.fill, n.dxf.bold) = (f.c(2), f.c(3), f.b(4).then_some(true));
                if f.s(1) != src {
                    match &mut n.rule {
                        Rule::CellIs(_, x, _) | Rule::Expr(x) => {
                            let Some(p) = self.ok(self.b.parse(&format!("={}", f.s(1).trim().trim_start_matches('=')), g.r1, g.c1)) else { continue };
                            *x = p;
                        }
                        Rule::Text(_, t) => *t = f.s(1).into(),
                        Rule::Top { n, .. } => *n = f.n(1).unwrap_or(10.0).max(1.0) as u32,
                        _ => {}
                    }
                }
                match &mut n.rule {
                    Rule::Bar { only, .. } => *only = f.b(6),
                    Rule::Icons { only, reverse, .. } => (*only, *reverse) = (f.b(6), f.b(7)),
                    _ => {}
                }
                self.edit(i18n::t("ルールの編集"), |b| {
                    Rc::make_mut(&mut b.sheet_mut(si).cf)[i] = n;
                    Ok(())
                });
                continue;
            }
            self.edit(i18n::t("条件付き書式"), |b| {
                let d = Rc::make_mut(&mut b.sheet_mut(si).cf);
                match f.btn {
                    2 => {
                        d.remove(i);
                    }
                    3 if i > 0 => {
                        d.swap(i, i - 1);
                        cur = i - 1;
                    }
                    4 if i + 1 < d.len() => {
                        d.swap(i, i + 1);
                        cur = i + 1;
                    }
                    _ => {}
                }
                Ok(())
            });
        }
    }

    // ───── テーブル ─────
    fn table_cmd(&mut self, id: &str, at: (i32, i32)) {
        let a = self.act();
        let si = self.si();
        let Some(i) = self.sh().tables.iter().position(|t| t.range.has(a.0, a.1)) else { return warn(self.w, i18n::t("テーブルの中のセルを選んでください。")) };
        let t = self.sh().tables[i].clone();
        let set = |me: &mut App, l: &str, f: &dyn Fn(&mut Table)| {
            me.edit(l, |b| {
                f(Rc::make_mut(&mut b.sheet_mut(si).tables[i]));
                Ok(())
            });
        };
        match id {
            "tname" => {
                if let Some(f) = Form::new(i18n::t("テーブル名")).text(i18n::t("名前"), &t.name).width(320, 80).show(self.w) {
                    self.edit(i18n::t("テーブル名"), |b| b.rename_table(si, i, f.s(0).trim()));
                }
            }
            "tresize" => {
                let Some(f) = Form::new(i18n::t("テーブルのサイズ変更")).range(i18n::t("新しい範囲"), &self.ref_text(&t.range)).note(i18n::t("見出しの行は同じ位置にしてください。")).show(self.w)
                else {
                    return;
                };
                let Some(g) = self.ok(self.rng(f.s(0))) else { return };
                if t.totals {
                    return warn(self.w, i18n::t("集計行を外してから変更してください。"));
                }
                if g.r1 != t.range.r1 || g.r2 <= g.r1 || g.intersect(&t.range).is_none() || self.sh().tables.iter().enumerate().any(|(k, x)| k != i && x.range.intersect(&g).is_some()) {
                    return warn(self.w, i18n::t("見出しの行を変えずに、ほかのテーブルと重ならない範囲を指定してください。"));
                }
                self.edit(i18n::t("テーブルのサイズ変更"), |b| {
                    b.clear_filter(si, Some(i));
                    let mut cols = vec![];
                    for c in g.c1..=g.c2 {
                        let old = (t.range.c1..=t.range.c2).contains(&c).then(|| t.cols[(c - t.range.c1) as usize].clone());
                        cols.push(old.unwrap_or_else(|| {
                            let n = b.shown(&b.sheets[si], g.r1, c);
                            TCol { name: if n.is_empty() { karusheet::tf!("列{0}", c - g.c1 + 1) } else { n }.into(), ..Default::default() }
                        }));
                    }
                    // 同じ名前の見出しは番号を付けて分ける
                    for k in 1..cols.len() {
                        let base = cols[k].name.clone();
                        let mut n = 2;
                        while cols[..k].iter().any(|x| cmp_text(&x.name, &cols[k].name).is_eq()) {
                            cols[k].name = format!("{base}{n}").into();
                            n += 1;
                        }
                    }
                    let d = b.sheet_mut(si);
                    for (k, c) in cols.iter().enumerate() {
                        d.cell_mut(g.r1, g.c1 + k as u16).v = Value::Str(c.name.clone());
                    }
                    let x = Rc::make_mut(&mut d.tables[i]);
                    (x.range, x.cols) = (g, cols);
                    if let Some(f) = &mut x.filter {
                        f.range = g;
                    }
                    Ok(())
                });
            }
            "tstyle" => {
                let mut v = vec![];
                let mut rows = vec![];
                for (p, ja, max) in [("Light", i18n::t("淡色"), 21), ("Medium", i18n::t("中間"), 28), ("Dark", i18n::t("濃色"), 11)] {
                    rows.push(Row { text: ja.into(), head: true, ..Default::default() });
                    v.push(String::new());
                    for n in 1..=max {
                        let s = format!("TableStyle{p}{n}");
                        let c = Table { style: s.clone(), ..(*t).clone() }.color();
                        rows.push(match p {
                            "Light" => Row { text: format!("{ja} {n}"), color: Some(c), ..Default::default() },
                            _ => Row { text: format!("{ja} {n}"), color: Some(0xFFFFFF), fill: Some(if p == "Dark" { tint(c, -0.25) } else { c }), ..Default::default() },
                        });
                        v.push(s);
                    }
                }
                let cur = v.iter().position(|s| *s == t.style);
                if let Some(k) = pop::list(self.w, r(at.0, at.1, self.px(180), 0), rows, cur) {
                    let s = v[k].clone();
                    set(self, i18n::t("テーブル スタイル"), &|t| t.style = s.clone());
                }
            }
            "ttotal" => {
                if t.totals && a.0 == t.range.r2 {
                    // 集計行の中では、集計方法を選ぶ
                    let k = (a.1 - t.range.c1) as usize;
                    let v = [
                        i18n::t("なし"),
                        i18n::t("平均"),
                        i18n::t("個数"),
                        i18n::t("数値の個数"),
                        i18n::t("最大"),
                        i18n::t("最小"),
                        i18n::t("標本標準偏差"),
                        i18n::t("合計"),
                        i18n::t("標本分散"),
                        i18n::t("集計行を消す"),
                    ];
                    let Some(n) = pop::list(self.w, r(at.0, at.1, self.px(160), 0), pop::rows(&v), Some(t.cols[k].total as usize)) else { return };
                    if n < 9 {
                        self.edit(i18n::t("集計行"), |b| {
                            Rc::make_mut(&mut b.sheet_mut(si).tables[i]).cols[k].total = n as u8;
                            b.write_totals(si, i);
                            Ok(())
                        });
                        return;
                    }
                }
                self.edit(i18n::t("集計行"), |b| b.toggle_totals(si, i));
            }
            "tband" => set(self, i18n::t("縞模様"), &|t| t.banded = !t.banded),
            "tfirst" => set(self, i18n::t("最初の列"), &|t| t.first_col = !t.first_col),
            "tlast" => set(self, i18n::t("最後の列"), &|t| t.last_col = !t.last_col),
            "tfilter" => self.run("filter"),
            _ => {
                if ask(self.w, i18n::t("テーブルを標準の範囲に変換しますか?"), false) == Some(true) {
                    self.edit(i18n::t("範囲に変換"), |b| b.unmake_table(si, i));
                }
            }
        }
    }

    // ───── ピボット ─────
    /// フィールドの配置を決める
    fn pivot_form(&mut self, p: Pivot) -> Option<Pivot> {
        let names = self.b.pivot_fields(p.src);
        let mut opt = vec![i18n::t("(なし)").to_string()];
        opt.extend(names.iter().cloned());
        let at = |v: &[usize], i: usize| v.get(i).map_or(0, |x| x + 1);
        let s = self.b.sheet(p.src.sheet)?;
        let num = |c: usize| (p.src.r1 + 1..=p.src.r2.min(p.src.r1 + 50)).any(|r| matches!(s.val(r, p.src.c1 + c as u16), Value::Num(_)));
        let (mut rows, mut vals) = (p.rows.clone(), p.vals.clone());
        if rows.is_empty() && vals.is_empty() {
            // はじめは、文字の列を行に、最後の数値の列を値に置く
            rows.extend((0..names.len()).find(|c| !num(*c)));
            vals.extend((0..names.len()).rev().find(|c| num(*c)).or(Some(0)).map(|c| (c, !num(c) as u8, 0)));
        }
        let fs: Vec<usize> = p.filters.iter().map(|f| f.0).collect();
        let calc = [i18n::t("計算なし"), i18n::t("総計に対する比率"), i18n::t("行集計に対する比率"), i18n::t("列集計に対する比率")];
        let mut f = Form::new(&karusheet::tf!("フィールドの設定 - {0}", p.name)).width(420, 110).page(i18n::t("行と列"));
        for i in 0..4 {
            f = f.combo(&karusheet::tf!("行 {0}", i + 1), &opt, at(&rows, i));
        }
        for i in 0..3 {
            f = f.combo(&karusheet::tf!("列 {0}", i + 1), &opt, at(&p.cols, i));
        }
        f = f.page(i18n::t("値"));
        let mut vopt = opt.clone();
        vopt.extend(p.calc.iter().map(|c| karusheet::tf!("{0}（集計フィールド）", c.0)));
        for i in 0..3 {
            let v = vals.get(i);
            f = f.combo(&karusheet::tf!("値 {0}", i + 1), &vopt, v.map_or(0, |v| v.0 + 1)).combo(i18n::t("　集計方法"), &i18n::tv(&AGG), v.map_or(0, |v| v.1 as usize)).combo(
                i18n::t("　計算の種類"),
                &calc,
                v.map_or(0, |v| v.2 as usize),
            );
        }
        f = f.page(i18n::t("フィルター"));
        for i in 0..3 {
            f = f.combo(&karusheet::tf!("フィルター {0}", i + 1), &opt, at(&fs, i));
        }
        let v = f.show(self.w)?;
        let take = |r: std::ops::Range<usize>| -> Vec<usize> {
            let mut o: Vec<usize> = vec![];
            for i in r {
                if let Some(x) = v.i(i).checked_sub(1).filter(|x| *x < names.len() && !o.contains(x)) {
                    o.push(x);
                }
            }
            o
        };
        let mut n = Pivot { rows: take(0..4), cols: take(4..7), ..p.clone() };
        n.cols.retain(|c| !n.rows.contains(c));
        n.vals = (0..3).filter_map(|i| v.i(7 + i * 3).checked_sub(1).filter(|x| *x < names.len() + p.calc.len()).map(|x| (x, v.i(8 + i * 3) as u8, v.i(9 + i * 3) as u8))).collect();
        n.filters = take(16..19).into_iter().map(|x| (x, p.filters.iter().find(|f| f.0 == x).and_then(|f| f.1.clone()))).collect();
        if n.vals.is_empty() {
            warn(self.w, i18n::t("値のフィールドを 1 つ以上選んでください。"));
            return None;
        }
        Some(n)
    }
    fn fit_pivot(&mut self) {
        if let Some(o) = self.sh().pivots.iter().filter_map(|p| p.out).next_back() {
            self.fit_col_list((o.c1..=o.c2.min(o.c1 + 60)).collect(), Some((o.r1, o.r2)));
        }
    }
    fn pivot_cmd(&mut self, id: &str, at: (i32, i32)) {
        let Some(i) = self.pivot_at() else { return warn(self.w, i18n::t("ピボットテーブルの中のセルを選んでください。")) };
        let si = self.si();
        let p = self.sh().pivots[i].clone();
        let names = self.b.pivot_fields(p.src);
        let new = match id {
            "pfields" => self.pivot_form((*p).clone()),
            "pfilter" => {
                let mut v: Vec<usize> = p.filters.iter().map(|f| f.0).chain(p.rows.iter().copied()).chain(p.cols.iter().copied()).collect();
                v.dedup();
                let l: Vec<(String, &str)> = v.iter().map(|f| (f.to_string(), names.get(*f).map_or("", |s| s.as_str()))).collect();
                let Some(k) = self.menu(&l, at).and_then(|k| k.parse::<usize>().ok()) else { return };
                let cur = p.filters.iter().find(|f| f.0 == k).and_then(|f| f.1.clone());
                let items = self.b.pivot_items(&p, k);
                let on = items.iter().map(|t| (t.clone(), cur.as_ref().is_none_or(|c| c.contains(t)))).collect();
                let Some(f) = Form::new(&karusheet::tf!("絞り込み: {0}", names[k])).checks("", on, 12, true).width(300, 0).show(self.w) else { return };
                let l = f.l(0);
                let keep: Option<Vec<String>> = (!l.iter().all(|x| *x)).then(|| items.into_iter().zip(&l).filter(|x| *x.1).map(|x| x.0).collect());
                if keep.as_ref().is_some_and(|k| k.is_empty()) {
                    return warn(self.w, i18n::t("表示する項目を 1 つ以上選んでください。"));
                }
                let mut n = (*p).clone();
                match n.filters.iter_mut().find(|f| f.0 == k) {
                    Some(f) => f.1 = keep,
                    None => n.filters.push((k, keep)),
                }
                Some(n)
            }
            "pgroup" => {
                let v: Vec<usize> = p.rows.iter().chain(&p.cols).copied().collect();
                let l: Vec<&String> = v.iter().filter_map(|f| names.get(*f)).collect();
                let Some(f) = Form::new(i18n::t("日付のグループ化"))
                    .combo(i18n::t("フィールド"), &l, 0)
                    .combo(i18n::t("単位"), &[i18n::t("まとめない"), i18n::t("年"), i18n::t("四半期"), i18n::t("月")], 3)
                    .show(self.w)
                else {
                    return;
                };
                let mut n = (*p).clone();
                let Some(k) = v.get(f.i(0)) else { return };
                if f.i(1) == 0 {
                    n.group.remove(k);
                } else {
                    n.group.insert(*k, f.i(1) as u8);
                }
                // まとめ方が変わると、絞り込みの項目名も変わる
                n.filters.iter_mut().filter(|x| x.0 == *k).for_each(|x| x.1 = None);
                Some(n)
            }
            "pcalc" => {
                let list = names.iter().map(|n| if n.chars().all(|c| c.is_alphanumeric() || c == '_') { n.clone() } else { format!("'{n}'") }).collect::<Vec<_>>().join("  ");
                let first = p.calc.first().cloned().unwrap_or_default();
                let Some(f) = Form::new(i18n::t("集計フィールド"))
                    .text(i18n::t("名前"), if first.0.is_empty() { i18n::t("フィールド1") } else { &first.0 })
                    .text(i18n::t("数式"), if first.1.is_empty() { "=" } else { &first.1 })
                    .note(&karusheet::tf!("使えるフィールド: {0}\n各フィールドの合計を使って計算します（例: =売上/数量）。数式を空にすると削除します。", list))
                    .width(460, 70)
                    .show(self.w)
                else {
                    return;
                };
                let (name, fx) = (f.s(0).trim().to_string(), f.s(1).trim().to_string());
                let mut n = (*p).clone();
                let k = names.len() + n.calc.iter().position(|c| c.0 == name).unwrap_or(n.calc.len());
                if fx.trim_start_matches('=').trim().is_empty() {
                    // 削除: 値からも外し、後ろの番号を詰める
                    if k < names.len() + n.calc.len() {
                        n.calc.remove(k - names.len());
                        n.vals.retain(|v| v.0 != k);
                        n.vals.iter_mut().filter(|v| v.0 > k).for_each(|v| v.0 -= 1);
                    }
                } else {
                    if name.is_empty() || names.contains(&name) {
                        return warn(self.w, i18n::t("元のデータの列と重ならない名前を付けてください。"));
                    }
                    let fx = if fx.starts_with('=') { fx } else { format!("={fx}") };
                    if let Value::Err(Er::Name) = self.b.pivot_calc(&names, &fx, &|_| 1.0) {
                        return warn(self.w, i18n::t("数式を読み取れません。フィールド名と演算子（+ - * / など）で書いてください。"));
                    }
                    match n.calc.iter_mut().find(|c| c.0 == name) {
                        Some(c) => c.1 = fx,
                        None => n.calc.push((name, fx)),
                    }
                    if !n.vals.iter().any(|v| v.0 == k) {
                        n.vals.push((k, 0, 0));
                    }
                }
                if n.vals.is_empty() {
                    return warn(self.w, i18n::t("値のフィールドが無くなります。先にほかの値を置いてください。"));
                }
                Some(n)
            }
            "pdetail" => {
                let a = self.act();
                if self.edit(i18n::t("明細の表示"), |b| b.pivot_detail(si, i, a.0, a.1)).is_some() {
                    self.show_sheet(self.b.active);
                }
                None
            }
            "pchart" => {
                if let Some(o) = p.out {
                    // 総計の行と列は、グラフに入れない
                    let skip = if p.filters.is_empty() { 0 } else { p.filters.len() as u32 + 1 };
                    let head = if p.cols.is_empty() { 0 } else { p.cols.len() as u32 + (p.vals.len() > 1) as u32 };
                    let g = Range { r1: o.r1 + skip + head, r2: o.r2.saturating_sub(1).max(o.r1), c2: o.c2 - (!p.cols.is_empty() && o.c2 > o.c1 + 1) as u16, ..o };
                    self.add_chart(CK::Column, 0, g);
                }
                None
            }
            _ => {
                self.edit(i18n::t("ピボットテーブルの削除"), |b| {
                    if let Some(o) = p.out {
                        b.clear(si, o, true, true, false, false)?;
                    }
                    b.sheet_mut(si).pivots.remove(i);
                    Ok(())
                });
                None
            }
        };
        if let Some(n) = new {
            let ok = self.edit(i18n::t("ピボットテーブル"), |b| {
                b.sheet_mut(si).pivots[i] = Rc::new(n);
                b.refresh_pivot(si, i)
            });
            if ok.is_some() {
                self.fit_pivot();
            }
        }
    }
}
fn split_opt(v: &Vals) -> (String, Vec<usize>) {
    let mut d = String::new();
    for (i, t) in ["\t", ";", ",", i18n::t(" \u{3000}")].iter().enumerate() {
        if v.b(i) {
            d += t;
        }
    }
    d += v.s(4);
    (d, v.s(7).split([',', '、']).filter_map(|x| x.trim().parse().ok()).collect())
}
