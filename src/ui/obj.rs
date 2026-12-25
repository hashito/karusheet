//! グラフ・図形・画像・スパークライン・リンク・メモのコマンド。
use super::cmd::{new_shape, Res};
use super::*;
use karusheet::i18n;
use karusheet::io::chart::{full_ref, src_text};
use karusheet::numfmt;

const STACK: [&str; 3] = ["なし（集合）", "積み上げ", "100% 積み上げ"];
const LEGEND: [&str; 5] = ["なし", "右", "下", "上", "左"];
const TREND: [&str; 7] = ["なし", "線形近似", "指数近似", "対数近似", "多項式近似", "累乗近似", "移動平均"];
const SYMBOLS: &str = "○●◎△▲▽▼□■◇◆☆★※〒→←↑↓⇒⇔∞∴♂♀℃￥＄￠￡％＃＆＊＠§±×÷≠≦≧≒≡√∫∑∂∇∈∋⊆⊇∪∩①②③④⑤⑥⑦⑧⑨⑩ⅠⅡⅢⅣⅤ㎜㎝㎞㎎㎏㏄㎡№㏍℡㈱㈲㈹αβγδεθλμπσφωΔΩΣ✓✔✕✖©®™€°²³½¼¾…—•";

impl App {
    fn chart_now(&self) -> Option<(usize, Chart)> {
        let i = self.obj?;
        match &self.sh().objs.get(i)?.kind {
            ObjKind::Chart(c) => Some((i, c.clone())),
            _ => None,
        }
    }
    fn put_chart(&mut self, label: &str, i: usize, c: Chart) {
        let si = self.si();
        self.edit(label, |b| {
            Rc::make_mut(&mut b.sheet_mut(si).objs[i]).kind = ObjKind::Chart(c);
            Ok(())
        });
        self.obj = Some(i);
        self.moved();
    }
    fn src(&self, t: &str) -> Res<Src> {
        let t = t.trim().trim_start_matches('=');
        if t.is_empty() {
            return Ok(Src::None);
        }
        Ok(self.refs(t).map_or_else(|| Src::Text(t.trim_matches('"').into()), |g| Src::Ref(g[0])))
    }
    fn src_show(&self, s: &Src) -> String {
        match s {
            Src::Ref(g) => format!("={}", full_ref(&self.b, g)),
            Src::Text(t) => t.clone(),
            Src::None => String::new(),
        }
    }
    /// 範囲から系列を作る。by_row: 行を系列にする（None は形から決める）
    pub fn series_of(&self, kind: CK, g: Range, by_row: Option<bool>) -> Vec<Series> {
        let Some(s) = self.b.sheet(g.sheet) else { return vec![] };
        let text = |r: u32, c: u16| matches!(s.val(r, c), Value::Str(_)) || (s.val(r, c).is_empty());
        let date = |r: u32, c: u16| numfmt::is_date(&self.b.styles.get(s.style_at(r, c)).fmt);
        let xy = matches!(kind, CK::Scatter | CK::Bubble);
        let many = (g.rows() > 1, g.cols() > 1);
        // 見出しの行と列があるか
        let head = many.0 && (g.c1 + many.1 as u16..=g.c2).all(|c| text(g.r1, c));
        let corner = many.0 && many.1 && s.val(g.r1, g.c1).is_empty();
        let left = many.1 && ((g.r1 + head as u32..=g.r2.min(g.r1 + 20)).all(|r| text(r, g.c1) || date(r, g.c1)) || corner || (xy && g.cols() > 1));
        let head = head || corner;
        let body = Range { r1: g.r1 + head as u32, c1: g.c1 + left as u16, ..g };
        if body.r1 > body.r2 || body.c1 > body.c2 {
            return vec![];
        }
        let by_row = by_row.unwrap_or(!xy && body.cols() > body.rows());
        let mut v = vec![];
        if by_row {
            let cats = if head { Src::Ref(Range { r1: g.r1, r2: g.r1, ..body }) } else { Src::None };
            for r in (body.r1..=body.r2).filter(|r| !s.row_hidden(*r)).take(255) {
                let name = if left { Src::Ref(Range::cell(g.sheet, r, g.c1)) } else { Src::None };
                v.push(Series { name, cats: cats.clone(), vals: Src::Ref(Range { r1: r, r2: r, ..body }), ..Default::default() });
            }
        } else {
            let cats = if left { Src::Ref(Range { c1: g.c1, c2: g.c1, ..body }) } else { Src::None };
            let mut c = body.c1;
            while c <= body.c2 && v.len() < 255 {
                let name = if head { Src::Ref(Range::cell(g.sheet, g.r1, c)) } else { Src::None };
                let mut x = Series { name, cats: cats.clone(), vals: Src::Ref(Range { c1: c, c2: c, ..body }), ..Default::default() };
                if kind == CK::Bubble && c < body.c2 {
                    c += 1;
                    x.sizes = Src::Ref(Range { c1: c, c2: c, ..body });
                }
                v.push(x);
                c += 1;
            }
        }
        if matches!(kind, CK::Pie | CK::Histogram | CK::Pareto | CK::Waterfall | CK::Funnel | CK::Treemap | CK::Sunburst) {
            v.truncate(1);
        }
        v
    }
    pub fn add_chart(&mut self, kind: CK, stack: u8, g: Range) {
        let series = self.series_of(kind, g, None);
        if series.is_empty() {
            return warn(self.w, i18n::t("グラフにするデータの範囲を選んでください。"));
        }
        let title = if series.len() == 1 { src_text(&self.b, &series[0].name) } else { i18n::t("グラフ タイトル").into() };
        let one = series.len() == 1 && !matches!(kind, CK::Pie | CK::Doughnut);
        let c = Chart { kind, stack, title, legend: if one { 0 } else { 2 }, lines: kind != CK::Scatter, markers: matches!(kind, CK::Scatter), series, ..Default::default() };
        // 元の表に重ならないよう、右側に置く
        let l = self.lay.cells;
        let q = self.rect_of(&g);
        let (w, h) = ((480.0 * self.geo().0.z) as i32, (288.0 * self.geo().0.z) as i32);
        let x = q.right() + self.px(20);
        let at = (g.sheet == self.sh().id && x >= l.x && x + w <= l.right()).then(|| (x, q.y.clamp(l.y, (l.bottom() - h).max(l.y))));
        self.add_obj(ObjKind::Chart(c), at, 480.0, 288.0);
        self.tab = ribbon::CHART_TAB;
        self.rib = None;
    }
    /// 図形を足す。at は画面上の位置。None なら見えている範囲の中ほど
    pub fn add_obj(&mut self, kind: ObjKind, at: Option<(i32, i32)>, w: f32, h: f32) {
        let (geo, _) = self.geo();
        let l = self.lay.cells;
        let z = geo.z;
        let (x, y) = at.unwrap_or_else(|| {
            let g = self.sel();
            let q = self.rect_of(&g);
            let right = q.right() + self.px(20);
            // 選んだ範囲の右に置き、はみ出すなら中央へ
            let x = if right + (w * z) as i32 <= l.right() { right } else { l.x + ((l.w - (w * z) as i32) / 2).max(0) };
            (x, q.y.clamp(l.y, (l.bottom() - (h * z) as i32).max(l.y)))
        });
        let (rw, c) = self.cell_at(x, y);
        let q = self.rect_of(&Range::cell(0, rw, c));
        let mut o = Obj { r: rw, c, dx: ((x - q.x) as f32 / z).max(0.0), dy: ((y - q.y) as f32 / z).max(0.0), w, h, kind, alt: String::new(), rot: 0.0 };
        // 同じ場所に重なるときは、少しずつずらす
        while self.sh().objs.iter().any(|x| (x.r, x.c, x.dx, x.dy) == (o.r, o.c, o.dx, o.dy)) {
            (o.dx, o.dy) = (o.dx + 16.0, o.dy + 16.0);
        }
        let si = self.si();
        if self
            .edit(i18n::t("図形の挿入"), |b| {
                b.sheet_mut(si).objs.push(Rc::new(o));
                Ok(())
            })
            .is_some()
        {
            self.obj = Some(self.sh().objs.len() - 1);
            self.moved();
        }
    }
    pub fn add_image(&mut self, d: Vec<u8>) {
        let ext = match &d {
            d if d.starts_with(&[0x89, b'P', b'N', b'G']) => "png",
            d if d.starts_with(&[0xFF, 0xD8]) => "jpeg",
            d if d.starts_with(b"GIF8") => "gif",
            d if d.starts_with(b"BM") => "bmp",
            _ => return warn(self.w, i18n::t("この形式の画像は使えません。PNG・JPEG・GIF・BMP を選んでください。")),
        };
        let d = Rc::new(d);
        let Some((w, h)) = image_size(&d).filter(|x| x.0 > 0 && x.1 > 0) else { return warn(self.w, i18n::t("画像を読み込めませんでした。")) };
        let k = (640.0 / w as f32).min(480.0 / h as f32).min(1.0);
        self.add_obj(ObjKind::Image(d, ext), None, w as f32 * k, h as f32 * k);
    }
    pub fn exec3(&mut self, id: &str, at: (i32, i32)) {
        let si = self.si();
        let a = self.act();
        let g = self.sel();
        let data = if g.is_cell() { self.data_range(a) } else { self.b.clip_used(si, g) };
        match id {
            "image" => {
                if let Some(p) = self.file_dlg(false, i18n::t("画像"), &[(i18n::t("画像 (*.png;*.jpg;*.jpeg;*.gif;*.bmp)"), "*.png;*.jpg;*.jpeg;*.gif;*.bmp")], "", "").map(|p| p.0) {
                    match std::fs::read(&p) {
                        Ok(d) => self.add_image(d),
                        Err(e) => warn(self.w, &karusheet::tf!("画像を開けません。\n{0}", e)),
                    }
                }
            }
            "shape" => {
                let v: Vec<(String, &str)> = SHAPES.iter().enumerate().take(11).map(|(i, s)| (i.to_string(), i18n::t(s.1))).collect();
                if let Some(k) = self.menu(&v, at) {
                    self.draw_shape = k.parse().ok();
                    self.redraw();
                }
            }
            "textbox" => {
                self.draw_shape = Some(11);
                self.redraw();
            }
            "charts" => {
                let mut v: Vec<(String, CK, u8)> = vec![];
                for (k, n) in CK::ALL {
                    let n = i18n::t(n);
                    if matches!(k, CK::Column | CK::Bar | CK::Area) {
                        v.extend([(karusheet::tf!("集合{0}", n), k, 0), (karusheet::tf!("積み上げ{0}", n), k, 1), (karusheet::tf!("100% 積み上げ{0}", n), k, 2)]);
                    } else {
                        v.push((n.into(), k, 0));
                    }
                }
                let n: Vec<&String> = v.iter().map(|x| &x.0).collect();
                let Some(f) = Form::new(i18n::t("グラフの挿入")).list("", &n, 0, 18).width(300, 0).show(self.w) else { return };
                let (_, k, s) = v[f.i(0)].clone();
                self.add_chart(k, s, data);
            }
            _ if id.starts_with("chart:") => {
                let k = CK::ALL[id[6..].parse::<usize>().unwrap_or(0).min(16)].0;
                self.add_chart(k, 0, data);
            }
            "chartsheet" => {
                // グラフだけのシートの代わりに、新しいシートいっぱいに置く
                let series = self.series_of(CK::Column, data, None);
                if series.is_empty() {
                    return warn(self.w, i18n::t("グラフにするデータの範囲を選んでください。"));
                }
                let c = Chart { series, title: i18n::t("グラフ タイトル").into(), ..Default::default() };
                self.edit(i18n::t("グラフの挿入"), |b| {
                    b.insert_sheet(si)?;
                    let n = b.fresh_name("Graph", false);
                    b.rename_sheet(si, &n)?;
                    let d = b.sheet_mut(si);
                    d.grid = false;
                    d.objs.push(Rc::new(Obj { r: 1, c: 1, dx: 0.0, dy: 0.0, w: 960.0, h: 540.0, kind: ObjKind::Chart(c), alt: String::new(), rot: 0.0 }));
                    Ok(())
                });
                self.show_sheet(si);
            }
            _ if id.starts_with("spark:") => {
                let k: u8 = id[6..].parse().unwrap_or(0);
                let Some(f) = Form::new(i18n::t("スパークラインの作成"))
                    .range(i18n::t("データ範囲"), &if g.is_cell() { String::new() } else { self.ref_text(&g) })
                    .range(i18n::t("配置する場所"), &if g.is_cell() { cell_name(a.0, a.1) } else { String::new() })
                    .color(i18n::t("色"), Some(0x376092))
                    .check(i18n::t("マーカーを付ける"), false)
                    .show(self.w)
                else {
                    return;
                };
                let Some((d, p)) = self.ok((|| Ok((self.rng(f.s(0))?, self.rng(f.s(1))?)))()) else { return };
                let (n, vert) = (p.rows().max(p.cols()), p.cols() == 1);
                // 場所の数に合わせて、行か列ごとに分ける
                let by_row = if d.rows() == n && d.cols() == n { vert } else { d.rows() == n };
                if n > 1 && d.rows() != n && d.cols() != n || p.rows() > 1 && p.cols() > 1 || n > 10_000 {
                    return warn(self.w, i18n::t("データの行数か列数を、配置する場所の数と同じにしてください。"));
                }
                let color = f.c(2).unwrap_or(0x376092);
                self.edit(i18n::t("スパークライン"), |b| {
                    let i = b.pos(p.sheet).ok_or(i18n::t("配置する場所が正しくありません。"))?;
                    let v = Rc::make_mut(&mut b.sheet_mut(i).sparks);
                    v.retain(|x| !p.has(x.r, x.c));
                    for k2 in 0..n {
                        let src = if n == 1 {
                            d
                        } else if by_row {
                            Range { r1: d.r1 + k2 as u32, r2: d.r1 + k2 as u32, ..d }
                        } else {
                            Range { c1: d.c1 + k2 as u16, c2: d.c1 + k2 as u16, ..d }
                        };
                        let (r, c) = if vert { (p.r1 + k2 as u32, p.c1) } else { (p.r1, p.c1 + k2 as u16) };
                        v.push(Spark { r, c, src, kind: k, color, markers: f.b(3) });
                    }
                    Ok(())
                });
            }
            "link" => {
                let cur = self.sh().links.get(&a).cloned().unwrap_or_default();
                let s = self.sh().clone();
                let t = self.b.shown(&s, a.0, a.1);
                let mut v = vec![i18n::t("(Web・ファイル・メール)").to_string()];
                v.extend(self.b.sheets.iter().map(|s| s.name.clone()));
                let Some(f) = Form::new(i18n::t("ハイパーリンク"))
                    .text(i18n::t("表示文字列"), &t)
                    .text(i18n::t("アドレス"), &cur)
                    .combo(i18n::t("このブック内"), &v, 0)
                    .text(i18n::t("セル番地"), "A1")
                    .width(440, 120)
                    .button(i18n::t("リンクの解除"))
                    .show(self.w)
                else {
                    return;
                };
                let to = if f.i(2) > 0 {
                    format!("#{}!{}", karusheet::formula::quote_sheet(&v[f.i(2)]), f.s(3).trim())
                } else {
                    let t = f.s(1).trim();
                    if t.contains('@') && !t.contains(':') && !t.starts_with('#') {
                        format!("mailto:{t}")
                    } else if t.starts_with("www.") {
                        format!("https://{t}")
                    } else {
                        t.into()
                    }
                };
                let off = f.btn == 1 || to.is_empty();
                self.edit(i18n::t("ハイパーリンク"), |b| {
                    let c = Range::cell(s.id, a.0, a.1);
                    if f.s(0) != t && !off {
                        b.set_input(si, a.0, a.1, f.s(0))?;
                    } else if t.is_empty() && !off {
                        b.set_input(si, a.0, a.1, &format!("'{}", to.trim_start_matches(['#'])))?;
                    }
                    let l = Rc::make_mut(&mut b.sheet_mut(si).links);
                    if off {
                        l.remove(&a);
                    } else {
                        l.insert(a, to);
                    }
                    b.restyle(si, c, &mut |s, _, _| (s.color, s.under) = if off { (AUTO, 0) } else { (0x0563C1, 1) })
                });
            }
            "note" => {
                let o = self.sh().notes.get(&a).cloned().unwrap_or_default();
                let Some(f) = Form::new(&karusheet::tf!("メモ: {0}", cell_name(a.0, a.1))).multi("", &o.text, 7).check(i18n::t("常に表示する"), o.show).width(360, 0).show(self.w) else {
                    return;
                };
                let t = f.s(0).trim_end().to_string();
                self.edit(i18n::t("メモ"), |b| {
                    let n = Rc::make_mut(&mut b.sheet_mut(si).notes);
                    if t.is_empty() {
                        n.remove(&a);
                    } else {
                        n.insert(a, Note { text: t, show: f.b(1), ..o });
                    }
                    Ok(())
                });
            }
            "delnote" => {
                self.each(i18n::t("メモの削除"), |b, si, g| b.clear(si, g, false, false, true, false));
            }
            "prevnote" | "nextnote" => {
                let v: Vec<(u32, u16)> = self.sh().notes.keys().copied().collect();
                let n = if id == "nextnote" { v.iter().find(|k| **k > a).or(v.first()) } else { v.iter().rev().find(|k| **k < a).or(v.last()) };
                match n.copied() {
                    Some(k) => {
                        self.go(k.0, k.1);
                        self.note = Some(k);
                    }
                    None => say(self.w, i18n::t("このシートにメモはありません。")),
                }
            }
            "shownotes" => {
                let on = !self.sh().notes.values().all(|n| n.show);
                self.edit(i18n::t("メモの表示"), |b| {
                    Rc::make_mut(&mut b.sheet_mut(si).notes).values_mut().for_each(|n| n.show = on);
                    Ok(())
                });
            }
            "symbol" => {
                let v: Vec<String> = SYMBOLS.chars().map(|c| c.to_string()).collect();
                if let Some(f) = Form::new(i18n::t("記号と特殊文字")).pick(i18n::t("文字"), &v, "○").text(i18n::t("または文字コード (U+)"), "").show(self.w) {
                    let t = u32::from_str_radix(f.s(1).trim().trim_start_matches("U+"), 16).ok().and_then(char::from_u32).map_or(f.s(0).to_string(), |c| c.to_string());
                    let s = self.sh().id;
                    let cur = self.b.input_text(s, a.0, a.1);
                    if self.begin(Some(&format!("{cur}{t}")), true) {
                        self.focus();
                    }
                }
            }
            // ───── グラフ ─────
            "ctype" => {
                let Some((i, mut c)) = self.chart_now() else { return };
                let n: Vec<&str> = CK::ALL.iter().map(|x| i18n::t(x.1)).collect();
                let cur = CK::ALL.iter().position(|x| x.0 == c.kind).unwrap_or(0);
                let Some(f) = Form::new(i18n::t("グラフの種類の変更"))
                    .list(i18n::t("種類"), &n, cur, 12)
                    .combo(i18n::t("積み上げ（棒・面・折れ線）"), &i18n::tv(&STACK), c.stack as usize)
                    .check(i18n::t("線でつなぐ（散布図）"), c.lines)
                    .check(i18n::t("マーカーを付ける"), c.markers)
                    .check(i18n::t("なめらかな線にする"), c.smooth)
                    .check(i18n::t("塗りつぶす（レーダー）"), c.filled)
                    .width(420, 180)
                    .show(self.w)
                else {
                    return;
                };
                c.kind = CK::ALL[f.i(0)].0;
                (c.stack, c.lines, c.markers, c.smooth, c.filled) = (f.i(1) as u8, f.b(2), f.b(3), f.b(4), f.b(5));
                if f.i(0) != cur {
                    c.series.iter_mut().for_each(|s| s.kind = None);
                }
                self.put_chart(i18n::t("グラフの種類"), i, c);
            }
            "cswap" => {
                let Some((i, mut c)) = self.chart_now() else { return };
                let Some(g) = chart_range(&c) else { return warn(self.w, i18n::t("系列の範囲が離れているため、切り替えられません。")) };
                let row = matches!(c.series.first().map(|s| &s.vals), Some(Src::Ref(g)) if g.rows() == 1 && g.cols() > 1);
                let v = self.series_of(c.kind, g, Some(!row));
                if !v.is_empty() {
                    c.series = v;
                    if c.series.len() > 1 && c.legend == 0 {
                        c.legend = 2;
                    }
                    self.put_chart(i18n::t("行/列の切り替え"), i, c);
                }
            }
            "cdata" => self.chart_data(),
            "cedit" => {
                let Some((i, mut c)) = self.chart_now() else { return };
                let o = |v: Option<f64>| v.map_or(String::new(), numfmt::general);
                let Some(f) = Form::new(i18n::t("グラフの書式設定"))
                    .text(i18n::t("タイトル"), &c.title)
                    .text(i18n::t("横軸のラベル"), &c.xtitle)
                    .text(i18n::t("縦軸のラベル"), &c.ytitle)
                    .combo(i18n::t("凡例"), &i18n::tv(&LEGEND), c.legend as usize)
                    .check(i18n::t("データ ラベルを表示する"), c.labels)
                    .check(i18n::t("目盛線を表示する"), c.grid)
                    .check(i18n::t("対数目盛にする"), c.log)
                    .text(i18n::t("縦軸の最小値（空欄は自動）"), &o(c.min))
                    .text(i18n::t("縦軸の最大値（空欄は自動）"), &o(c.max))
                    .width(440, 190)
                    .show(self.w)
                else {
                    return;
                };
                (c.title, c.xtitle, c.ytitle) = (f.s(0).into(), f.s(1).into(), f.s(2).into());
                (c.legend, c.labels, c.grid, c.log) = (f.i(3) as u8, f.b(4), f.b(5), f.b(6));
                (c.min, c.max) = (f.n(7), f.n(8));
                self.put_chart(i18n::t("グラフの書式"), i, c);
            }
            "cseries" => {
                let Some((i, mut c)) = self.chart_now() else { return };
                let names: Vec<String> = c.series.iter().enumerate().map(|(k, s)| Some(src_text(&self.b, &s.name)).filter(|t| !t.is_empty()).unwrap_or(karusheet::tf!("系列{0}", k + 1))).collect();
                let k = if names.len() > 1 {
                    let v: Vec<(String, &String)> = names.iter().enumerate().map(|(i, n)| (i.to_string(), n)).collect();
                    match self.menu(&v, at).and_then(|k| k.parse::<usize>().ok()) {
                        Some(k) => k,
                        None => return,
                    }
                } else {
                    0
                };
                let Some(s) = c.series.get_mut(k) else { return };
                let kinds = [None, Some(CK::Column), Some(CK::Line), Some(CK::Area)];
                let Some(f) = Form::new(&karusheet::tf!("系列の書式設定 - {0}", names[k]))
                    .color(i18n::t("色"), s.color)
                    .combo(i18n::t("この系列だけの種類"), &[i18n::t("グラフと同じ"), i18n::t("縦棒"), i18n::t("折れ線"), i18n::t("面")], kinds.iter().position(|x| *x == s.kind).unwrap_or(0))
                    .check(i18n::t("第 2 軸を使う"), s.secondary)
                    .combo(i18n::t("近似曲線"), &i18n::tv(&TREND), s.trend as usize)
                    .width(400, 150)
                    .show(self.w)
                else {
                    return;
                };
                (s.color, s.kind, s.secondary, s.trend) = (f.c(0), kinds[f.i(1)], f.b(2), f.i(3) as u8);
                self.put_chart(i18n::t("系列の書式"), i, c);
            }
            "clabels" | "clegend" | "cgrid" => {
                let Some((i, mut c)) = self.chart_now() else { return };
                match id {
                    "clabels" => c.labels = !c.labels,
                    "cgrid" => c.grid = !c.grid,
                    _ => c.legend = if c.legend > 0 { 0 } else { 2 },
                }
                self.put_chart(i18n::t("グラフの書式"), i, c);
            }
            "cimage" => {
                let Some(i) = self.obj else { return };
                if let Some((p, _)) = self.file_dlg(true, i18n::t("画像として保存"), &[(i18n::t("PNG 画像 (*.png)"), "*.png")], i18n::t("グラフ.png"), "png") {
                    let b = self.obj_image(i);
                    if !b.png(&p) {
                        warn(self.w, i18n::t("画像を保存できませんでした。"));
                    }
                }
            }
            "cmove" => {
                let Some(i) = self.obj else { return };
                let v: Vec<&String> = self.b.sheets.iter().map(|s| &s.name).collect();
                let Some(f) = Form::new(i18n::t("グラフの移動")).list("", &v, si, 8).width(260, 0).show(self.w) else { return };
                let to = f.i(0);
                if to != si {
                    self.edit(i18n::t("グラフの移動"), |b| {
                        let o = b.sheet_mut(si).objs.remove(i);
                        b.sheet_mut(to).objs.push(o);
                        Ok(())
                    });
                    self.show_sheet(to);
                }
            }
            "delobj" => {
                if let Some(i) = self.obj.take() {
                    self.edit(i18n::t("図形の削除"), |b| {
                        b.sheet_mut(si).objs.remove(i);
                        Ok(())
                    });
                }
            }
            "rotate" | "rotate▼" | "rot:r" | "rot:l" | "rot:0" | "rot:n" => {
                let Some(i) = self.obj else { return warn(self.w, i18n::t("図形か画像を選んでください。")) };
                if matches!(self.sh().objs[i].kind, ObjKind::Chart(_)) {
                    return warn(self.w, i18n::t("グラフは回転できません。図形か画像を選んでください。"));
                }
                let cur = self.sh().objs[i].rot;
                let k = if id == "rotate▼" || id == "rotate" {
                    let Some(k) = self
                        .menu(&[("rot:r", i18n::t("右へ 90 度回転")), ("rot:l", i18n::t("左へ 90 度回転")), ("rot:n", i18n::t("角度を指定...")), ("-", ""), ("rot:0", i18n::t("回転をなくす"))], at)
                    else {
                        return;
                    };
                    k
                } else {
                    id.to_string()
                };
                let deg = match k.as_str() {
                    "rot:r" => cur + 90.0,
                    "rot:l" => cur - 90.0,
                    "rot:0" => 0.0,
                    _ => {
                        let Some(f) = Form::new(i18n::t("回転")).text(i18n::t("角度（度、時計回り）"), &format!("{cur}")).width(280, 130).show(self.w) else { return };
                        match f.n(0) {
                            Some(n) => n as f32,
                            None => return warn(self.w, i18n::t("角度を数値で入れてください。")),
                        }
                    }
                }
                .rem_euclid(360.0);
                self.edit(i18n::t("図形の回転"), |b| {
                    Rc::make_mut(&mut b.sheet_mut(si).objs[i]).rot = deg;
                    Ok(())
                });
                self.redraw();
            }
            "front" | "back" => {
                let Some(i) = self.obj else { return warn(self.w, i18n::t("図形を選んでください。")) };
                self.edit(i18n::t("重なりの順序"), |b| {
                    let v = &mut b.sheet_mut(si).objs;
                    let o = v.remove(i);
                    v.insert(if id == "front" { v.len() } else { 0 }, o);
                    Ok(())
                });
                self.obj = Some(if id == "front" { self.sh().objs.len() - 1 } else { 0 });
                self.moved();
            }
            // ───── 図形 ─────
            "stext" | "sfill" | "sline" | "sedit" => {
                let Some(i) = self.obj else { return };
                let mut o = (*self.sh().objs[i]).clone();
                let sh = if let ObjKind::Shape(s) = &mut o.kind { Some(s) } else { None };
                match (id, sh) {
                    ("stext", Some(s)) => {
                        let Some(f) = Form::new(i18n::t("図形の文字"))
                            .multi("", &s.text, 6)
                            .text(i18n::t("文字のサイズ"), &numfmt::general(s.size as f64 / 100.0))
                            .color(i18n::t("文字の色"), Some(s.color))
                            .width(380, 110)
                            .show(self.w)
                        else {
                            return;
                        };
                        s.text = f.s(0).into();
                        s.size = (f.n(1).unwrap_or(11.0).clamp(1.0, 400.0) * 100.0) as u32;
                        s.color = f.c(2).unwrap_or(0);
                    }
                    ("sfill", Some(s)) => {
                        let Some(c) = pop::palette(self.w, at, i18n::t("塗りつぶしなし"), s.fill) else { return };
                        s.fill = c;
                    }
                    ("sline", Some(s)) => {
                        let Some(c) = pop::palette(self.w, at, i18n::t("枠線なし"), s.line) else { return };
                        s.line = c;
                    }
                    (_, s) => {
                        let lw = s.as_ref().map_or(0.0, |s| s.width);
                        let Some(f) = Form::new(i18n::t("サイズと書式"))
                            .text(i18n::t("幅 (ピクセル)"), &format!("{:.0}", o.w))
                            .text(i18n::t("高さ (ピクセル)"), &format!("{:.0}", o.h))
                            .text(i18n::t("線の太さ (ポイント)"), &lw.to_string())
                            .text(i18n::t("代替テキスト"), &o.alt)
                            .width(400, 150)
                            .show(self.w)
                        else {
                            return;
                        };
                        if let Some(s) = s {
                            s.width = f.n(2).unwrap_or(1.0).clamp(0.25, 50.0) as f32;
                        }
                        (o.w, o.h) = (f.n(0).unwrap_or(o.w as f64).clamp(4.0, 10_000.0) as f32, f.n(1).unwrap_or(o.h as f64).clamp(4.0, 10_000.0) as f32);
                        o.alt = f.s(3).into();
                    }
                }
                self.edit(i18n::t("図形の書式"), |b| {
                    b.sheet_mut(si).objs[i] = Rc::new(o);
                    Ok(())
                });
                self.obj = Some(i);
                self.moved();
            }
            _ => self.exec4(id, at),
        }
    }
    /// 図形1つを画像にする（2倍の細かさ）
    pub fn obj_image(&self, i: usize) -> Back {
        let o = self.sh().objs[i].clone();
        let (w, h) = ((o.w * 2.0) as i32, (o.h * 2.0) as i32);
        let b = unsafe {
            let dc = GetDC(self.w);
            let b = Back::new(dc, w, h);
            ReleaseDC(self.w, dc);
            b
        };
        b.g.fill(r(0, 0, w, h), 0xFFFFFF);
        chart::object(&self.b, &o, &b.g, r(0, 0, w, h), 2.0);
        b
    }
    fn chart_data(&mut self) {
        loop {
            let Some((i, mut c)) = self.chart_now() else { return };
            let whole = chart_range(&c).map_or(String::new(), |g| format!("={}", full_ref(&self.b, &g)));
            let v: Vec<String> = c
                .series
                .iter()
                .enumerate()
                .map(|(k, s)| format!("{}: {}", Some(src_text(&self.b, &s.name)).filter(|t| !t.is_empty()).unwrap_or(karusheet::tf!("系列{0}", k + 1)), self.src_show(&s.vals)))
                .collect();
            let Some(f) = Form::new(i18n::t("データの選択"))
                .range(i18n::t("グラフ データの範囲"), &whole)
                .list(i18n::t("系列"), &v, 0, 7)
                .width(480, 140)
                .button(i18n::t("追加"))
                .button(i18n::t("編集"))
                .button(i18n::t("削除"))
                .button(i18n::t("上へ"))
                .show(self.w)
            else {
                return;
            };
            let k = f.i(1);
            match f.btn {
                0 => {
                    if f.s(0) != whole {
                        let Some(g) = self.ok(self.rng(f.s(0))) else { continue };
                        c.series = self.series_of(c.kind, g, None);
                        self.put_chart(i18n::t("データの選択"), i, c);
                    }
                    return;
                }
                1 | 2 => {
                    let mut s = if f.btn == 2 { c.series.get(k).cloned() } else { c.series.last().map(|s| Series { cats: s.cats.clone(), ..Default::default() }) }.unwrap_or_default();
                    let Some(f2) = Form::new(i18n::t("系列の編集"))
                        .range(i18n::t("系列名"), &self.src_show(&s.name))
                        .range(i18n::t("系列値（Y）"), &self.src_show(&s.vals))
                        .range(i18n::t("項目ラベル（X）"), &self.src_show(&s.cats))
                        .range(i18n::t("バブルの大きさ"), &self.src_show(&s.sizes))
                        .width(440, 130)
                        .show(self.w)
                    else {
                        continue;
                    };
                    let Some((n, v, x, z)) = self.ok((|| Ok((self.src(f2.s(0))?, self.src(f2.s(1))?, self.src(f2.s(2))?, self.src(f2.s(3))?)))()) else { continue };
                    (s.name, s.vals, s.cats, s.sizes) = (n, v, x, z);
                    if f.btn == 2 && k < c.series.len() {
                        c.series[k] = s;
                    } else {
                        c.series.push(s);
                    }
                }
                3 if c.series.len() > 1 => {
                    c.series.remove(k);
                }
                4 if k > 0 => c.series.swap(k, k - 1),
                _ => continue,
            }
            self.put_chart(i18n::t("データの選択"), i, c);
        }
    }
    /// リンク先を開く
    pub fn follow(&mut self, t: &str) {
        if let Some(l) = t.strip_prefix('#') {
            return self.goto_text(l, false);
        }
        if super::ai::unsupported(i18n::t("リンク先（ブラウザーやほかのファイル）を開く操作は AI からは実行できません")) {
            return;
        }
        let low = t.to_lowercase();
        let web = ["http://", "https://", "mailto:"].iter().any(|p| low.starts_with(p));
        if !web {
            // 実行できるファイルなどは、確かめてから開く
            let p = std::path::Path::new(t);
            let full = if p.is_absolute() || low.contains("://") { t.to_string() } else { std::path::Path::new(&self.b.dir()).join(p).to_string_lossy().into() };
            // 改行などで確認文を偽装されないよう、制御文字は見える形にする
            let shown: String = full.chars().map(|c| if c.is_control() { '?' } else { c }).collect();
            let net = full.starts_with("\\\\") || low.starts_with("file:");
            let warn = if net {
                i18n::t("\n\n※ ほかのコンピューターの場所です。開くとそのコンピューターに Windows のサインイン情報が送られることがあります。")
            } else {
                ""
            };
            let exe = std::path::Path::new(&full).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let kind = if ["exe", "com", "bat", "cmd", "ps1", "vbs", "js", "msi", "scr", "lnk", "hta"].contains(&exe.as_str()) {
                i18n::t("\n\n※ プログラム（実行ファイル）です。")
            } else {
                ""
            };
            if ask(self.w, &karusheet::tf!("次の場所を開きます。信頼できる相手のファイルですか?\n\n{0}{1}{2}", shown, kind, warn), false) != Some(true) {
                return;
            }
            if [".xlsx", ".xlsm", ".csv", ".tsv"].iter().any(|e| low.ends_with(e)) {
                return self.open_path(&full);
            }
            unsafe { ShellExecuteW(self.w, wide("open").as_ptr(), wide(&full).as_ptr(), null(), null(), SW_SHOWNORMAL) };
            return;
        }
        if t.chars().any(|c| c.is_control()) {
            return;
        }
        unsafe { ShellExecuteW(self.w, wide("open").as_ptr(), wide(t).as_ptr(), null(), null(), SW_SHOWNORMAL) };
    }
    pub fn demo_shape(&mut self, k: u8) {
        self.add_obj(ObjKind::Shape(new_shape(k)), None, 140.0, 80.0);
    }
}
/// 系列がひとつの表からできていれば、その範囲
fn chart_range(c: &Chart) -> Option<Range> {
    let mut g: Option<Range> = None;
    let mut area = 0;
    for s in &c.series {
        for x in [&s.name, &s.cats, &s.vals, &s.sizes] {
            if let Src::Ref(q) = x {
                if g.is_some_and(|g| g.sheet != q.sheet) {
                    return None;
                }
                g = Some(g.map_or(*q, |g| g.union(q)));
            }
        }
        if let Src::Ref(q) = &s.vals {
            area += q.rows() * q.cols();
        }
    }
    g.filter(|g| area * 4 >= g.rows() * g.cols())
}
