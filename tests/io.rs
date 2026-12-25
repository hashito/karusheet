use karusheet::book::Book;
use karusheet::io;
use karusheet::sheet::*;
use karusheet::style::*;
use karusheet::value::*;
use std::rc::Rc;

/// いろいろな機能を一通り使ったブック
fn sample() -> Book {
    let mut b = Book::new();
    b.edit("", |b| {
        let rows = ["月,売上,原価,利益", "1月,100,60,=B2-C2", "2月,150,80,=B3-C3", "3月,90,70,=B4-C4", "4月,200,90,=B5-C5"];
        for (r, l) in rows.iter().enumerate() {
            for (c, x) in l.split(',').enumerate() {
                b.set_input(0, r as u32, c as u16, x).unwrap();
            }
        }
        for (a, t) in [
            ("F1", "=SORT(B2:B5)"),
            ("G1", "=SUM(B2:B5*C2:C5)"),
            ("H1", "=XLOOKUP(\"2月\",A2:A5,B2:B5)"),
            ("I1", "=LET(x,B2,x*2)"),
            ("F7", "2024/5/6"),
            ("G7", "12.5%"),
            ("H7", "'001"),
            ("I7", "改行\nあり & <タグ>"),
            ("F8", "=YEN(1234)"),
            ("G8", "=NA()"),
            ("H8", "=A1&\"_x0041_\""),
            ("I8", "TRUE"),
            ("F9", "=SUM(表1[売上])"),
        ] {
            let (r, c) = parse_cell(a).unwrap();
            b.set_input(0, r, c, t).unwrap();
        }
        let id = b.sheets[0].id;
        let g = |s: &str| Range::parse(id, s).unwrap();
        b.restyle(0, g("A1:D1"), &mut |s, _, _| {
            s.bold = true;
            (s.pattern, s.fill, s.color) = (1, 0xFFF2CC, 0xC00000);
            s.ha = HA::Center;
            s.border[3] = Line { kind: 2, color: 0x4472C4 };
        })
        .unwrap();
        b.restyle(0, g("B2:D5"), &mut |s, _, _| s.fmt = "#,##0\"円\"".into()).unwrap();
        b.merge(0, g("A10:C11"), false, true).unwrap();
        let f = |b: &Book, t: &str| b.parse(t, 1, 1).unwrap();
        let (f1, f2, l, e) = (f(b, "=100"), f(b, "=180"), f(b, "=\"a,b,c\""), f(b, "=$B2>120"));
        let dx = |c| Dxf { fill: Some(c), bold: Some(true), ..Default::default() };
        let cf = |r: &str, rule, dxf| CondFmt { ranges: vec![g(r)], rule, dxf, stop: false };
        let s = b.sheet_mut(0);
        s.cf = Rc::new(vec![
            cf("B2:B5", Rule::CellIs(0, f1.clone(), Some(f2)), dx(0xFFC7CE)),
            cf("B2:B5", Rule::Expr(e), dx(0xC6EFCE)),
            cf("C2:C5", Rule::Scale(vec![(Cfvo::Min, 0xF8696B), (Cfvo::Percentile(50.0), 0xFFEB84), (Cfvo::Max, 0x63BE7B)]), Dxf::default()),
            cf("D2:D5", Rule::Bar { min: Cfvo::Min, max: Cfvo::Max, color: 0x638EC6, solid: true, only: false }, Dxf::default()),
            cf("B2:B5", Rule::Icons { set: 0, th: vec![Cfvo::Percent(0.0), Cfvo::Percent(33.0), Cfvo::Percent(67.0)], reverse: false, only: false }, Dxf::default()),
            cf("A2:A5", Rule::Text(0, "1".into()), dx(0xDDEBF7)),
            cf("A2:A5", Rule::Dup(true), dx(0xDDEBF7)),
            cf("F7", Rule::Time(8), dx(0xDDEBF7)),
            cf("B2:B5", Rule::Top { n: 1, pct: false, bottom: false }, dx(0xDDEBF7)),
        ]);
        s.dv = Rc::new(vec![
            Validation {
                ranges: vec![g("K2:K5")], kind: 3, f1: Some(l), dropdown: true, blank: true, show_error: true, prompt: ("題".into(), "選択".into()), show_prompt: true, ..Default::default()
            },
            Validation { ranges: vec![g("L2:L5")], kind: 1, op: 4, f1: Some(f1), show_error: true, dropdown: true, ..Default::default() },
        ]);
        Rc::make_mut(&mut s.links).insert((6, 8), "https://example.com/?a=1&b=2".into());
        Rc::make_mut(&mut s.links).insert((7, 8), "#Sheet1!A1".into());
        Rc::make_mut(&mut s.notes).insert((0, 0), Note { author: "u".into(), text: "メモです\n2行目".into(), show: false });
        s.sparks = Rc::new(vec![Spark { r: 1, c: 12, src: g("B2:D2"), kind: 0, color: 0x4472C4, markers: true }, Spark { r: 2, c: 12, src: g("B3:D3"), kind: 1, color: 0x4472C4, markers: false }]);
        s.freeze = (1, 1);
        s.tab = Some(0x70AD47);
        s.col_mut(0).width = Some(14.0);
        *s.row_mut(0) = RowInfo { height: Some(30.0), custom: true, ..Default::default() };
        s.row_mut(8).level = 1;
        let pg = Rc::make_mut(&mut s.page);
        pg.landscape = true;
        pg.header = "&C&A".into();
        pg.footer = "&P / &N".into();
        pg.area = Some(g("A1:M40"));
        pg.title_rows = Some((0, 0));
        pg.row_breaks = vec![20];
        s.scenarios = Rc::new(vec![Scenario { name: "案1".into(), cells: vec![(1, 1, "120".into())] }]);
        s.protect = io::crypt::lock("abc");
        s.protect.on = false;
        let png: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31,
            0, 5, 0, 1, 255, 137, 153, 61, 29, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
        ];
        let mut n = 0;
        let mut add = |s: &mut Sheet, kind| {
            s.objs.push(Rc::new(Obj { r: 14 + n / 4 * 14, c: (n % 4 * 5) as u16, dx: 4.0, dy: 4.0, w: 340.0, h: 240.0, kind, alt: String::new(), rot: 0.0 }));
            n += 1;
        };
        for (k, t) in CK::ALL {
            let vals = match k {
                CK::Stock => "BCD",
                _ if k.is_ex() || matches!(k, CK::Pie | CK::Doughnut) => "B",
                _ => "BC",
            };
            let series = vals
                .chars()
                .map(|c| Series {
                    name: Src::Ref(g(&format!("{c}1"))),
                    cats: Src::Ref(g(if matches!(k, CK::Scatter | CK::Bubble) { "C2:C5" } else { "A2:A5" })),
                    vals: Src::Ref(g(&format!("{c}2:{c}5"))),
                    ..Default::default()
                })
                .collect();
            add(s, ObjKind::Chart(Chart { kind: k, title: t.into(), series, labels: k == CK::Pie, ..Default::default() }));
        }
        add(s, ObjKind::Image(Rc::new(png.to_vec()), "png"));
        add(s, ObjKind::Shape(Shape { geom: 1, fill: Some(0xDDEBF7), line: Some(0x4472C4), width: 1.0, text: "図形".into(), size: 1100, color: 0 }));
    });
    b.edit("", |b| {
        b.insert_sheet(1).unwrap();
        b.rename_sheet(1, "データ's 2").unwrap();
        for (r, l) in ["品,売上", "x,1", "y,2", "x,5"].iter().enumerate() {
            for (c, x) in l.split(',').enumerate() {
                b.set_input(1, r as u32, c as u16, x).unwrap();
            }
        }
        let id = b.sheets[1].id;
        b.make_table(1, Range::new(id, 0, 0, 3, 1), true, "TableStyleMedium2").unwrap();
        b.rename_table(1, 0, "表1").unwrap();
        b.toggle_totals(1, 0).unwrap();
        b.sheet_mut(1).pivots.push(Rc::new(Pivot {
            name: "p".into(),
            src: Range::new(id, 0, 0, 3, 1),
            at: (0, 4),
            rows: vec![0],
            cols: vec![],
            vals: vec![(1, 0, 0)],
            filters: vec![],
            out: None,
            group: Default::default(),
            calc: vec![("単価".into(), "=売上/数量".into())],
        }));
        b.refresh_pivot(1, 0).unwrap();
        b.set_input(0, 8, 6, "='データ''s 2'!B2+税率").unwrap();
        b.active = 0;
        b.define(None, "税率", None, "=0.1", "").unwrap();
        b.insert_sheet(2).unwrap();
        for (r, t) in ["名", "あ", "い", "う"].iter().enumerate() {
            b.set_input(2, r as u32, 0, t).unwrap();
        }
        let id = b.sheets[2].id;
        b.toggle_filter(2, Range::new(id, 0, 0, 3, 0)).unwrap();
        b.sheet_mut(2).filter.as_mut().unwrap().cols.insert(0, FilterCol::Values(vec!["い".into()], false));
        b.apply_filter(2, None);
        b.sheet_mut(2).protect = io::crypt::lock("abc");
        b.active = 0;
    });
    b
}
#[test]
fn roundtrip() {
    let mut a = sample();
    let p = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("sample.xlsx");
    io::save(&mut a, &p, false).unwrap();
    let b = io::open(&p).unwrap();
    assert_eq!(b.lossy, Vec::<String>::new());
    assert_eq!(a.sheets.len(), b.sheets.len());
    for (x, y) in a.sheets.iter().zip(&b.sheets) {
        for (r, c, cell) in x.iter(x.all()) {
            let n = cell_name(r, c);
            assert_eq!(a.shown(x, r, c), b.shown(y, r, c), "{n}");
            assert_eq!(a.input_text(x.id, r, c), b.input_text(y.id, r, c), "{n}");
            assert_eq!(a.styles.get(cell.s), b.styles.get(y.style_at(r, c)), "{n}");
        }
        assert_eq!(x.merges.len(), y.merges.len());
        assert_eq!(format!("{:?}", x.rows), format!("{:?}", y.rows));
        assert_eq!(format!("{:?}", x.colinfo).replace(": ", ""), format!("{:?}", y.colinfo).replace(": ", ""));
        assert_eq!(x.links, y.links);
        assert_eq!(format!("{:?}", x.notes), format!("{:?}", y.notes));
        assert_eq!(format!("{:?}", x.cf), format!("{:?}", y.cf));
        assert_eq!(format!("{:?}", x.dv), format!("{:?}", y.dv));
        assert_eq!(format!("{:?}", x.sparks), format!("{:?}", y.sparks));
        assert_eq!(format!("{:?}", x.page), format!("{:?}", y.page));
        assert_eq!(format!("{:?}", x.scenarios), format!("{:?}", y.scenarios));
        assert_eq!(format!("{:?}", x.filter), format!("{:?}", y.filter));
        assert_eq!(format!("{:?}", x.pivots), format!("{:?}", y.pivots));
        assert_eq!(x.tables.len(), y.tables.len());
        assert_eq!(x.freeze, y.freeze);
        assert_eq!(x.objs.len(), y.objs.len());
        for (p, q) in x.objs.iter().zip(&y.objs) {
            if let (ObjKind::Chart(p), ObjKind::Chart(q)) = (&p.kind, &q.kind) {
                assert_eq!((p.kind, &p.title, p.series.len()), (q.kind, &q.title, q.series.len()));
                assert_eq!(p.series[0].vals, q.series[0].vals);
            }
        }
    }
    assert_eq!(b.sheets[2].protect.check("abc"), Some(true));
}
#[test]
fn csv() {
    let b = io::csv::load("a,\"b,\"\"c\"\n1,2\n".as_bytes(), "t", false);
    assert_eq!(b.shown(b.cur(), 0, 1), "b,\"c");
    let out = io::csv::save(&b, ',', false);
    assert_eq!(&out[3..], b"a,\"b,\"\"c\"\r\n1,2\r\n");
    let sj = io::csv::load(&karusheet::platform::encode("名前,値\n", 932), "t", false);
    assert_eq!(sj.shown(sj.cur(), 0, 0), "名前");
}
#[test]
fn broken_files() {
    assert!(io::read::load(b"PK\x03\x04broken").is_err());
    let mut a = sample();
    let d = io::write::save(&a).unwrap();
    // 途中で切れたファイルやビット化けで異常終了しない
    for i in (0..d.len()).step_by(d.len() / 60 + 1) {
        let mut x = d.clone();
        x[i] ^= 0x55;
        let _ = io::read::load(&x);
        let _ = io::read::load(&d[..i]);
    }
    a.modified = false;
}

/// 保存した見本の sheet1.xml を書き換えて、細工されたファイルを作る
fn crafted(f: impl Fn(&str) -> String) -> Vec<u8> {
    let d = io::write::save(&sample()).unwrap();
    let z = io::zip::Zip::open(&d).unwrap();
    let mut w = io::zip::Writer::default();
    for n in z.names() {
        let b = z.get(n).unwrap();
        if n == "xl/worksheets/sheet1.xml" {
            w.add(n, f(&String::from_utf8(b).unwrap()).as_bytes());
        } else {
            w.add(n, &b);
        }
    }
    w.finish()
}
#[test]
fn malicious_files() {
    let t = std::time::Instant::now();
    // シート全体を覆う配列数式（そのままだと 170 億個の値を作ろうとする）
    let x = crafted(|s| s.replacen("<sheetData>", "<sheetData><row r=\"20000\"><c r=\"A20000\"><f t=\"array\" ref=\"A20000:XFD1048576\">1</f></c></row>", 1));
    assert!(io::read::load(&x).is_ok());
    // とても長い式の連なり（再帰があふれる）
    let long = format!("1{}", "+1".repeat(500_000));
    let x = crafted(|s| s.replacen("<sheetData>", &format!("<sheetData><row r=\"20000\"><c r=\"A20000\"><f>{long}</f></c></row>"), 1));
    assert!(io::read::load(&x).is_ok());
    let c = io::csv::load(format!("={long}").as_bytes(), "t", false);
    let _ = c.shown(c.cur(), 0, 0);
    // 閉じない要素が深く入れ子になったもの
    let x = crafted(|s| s.replacen("<sheetData>", &format!("<foo>{}", "<a>".repeat(1_000_000)), 1));
    let _ = io::read::load(&x);
    // 同じ列の情報を何度も書くもの
    let x = crafted(|s| s.replacen("<sheetData>", &format!("<cols>{}</cols><sheetData>", "<col min=\"1\" max=\"16384\" width=\"9\"/>".repeat(200_000)), 1));
    assert!(io::read::load(&x).is_ok());
    assert!(t.elapsed().as_secs() < 60, "{:?}", t.elapsed());
}
#[test]
fn rotation_roundtrip() {
    let mut b = sample();
    let s = Rc::make_mut(&mut b.sheets[0]);
    let i = s.objs.iter().position(|o| matches!(o.kind, ObjKind::Shape(_))).expect("図形がある見本");
    Rc::make_mut(&mut s.objs[i]).rot = 120.0;
    let x = io::read::load(&io::write::save(&b).unwrap()).unwrap();
    let r: Vec<f32> = x.sheets[0].objs.iter().filter(|o| matches!(o.kind, ObjKind::Shape(_))).map(|o| o.rot).collect();
    assert!(r.contains(&120.0), "{r:?}");
}
/// KARU_OUT に保存先を指定すると、新しい機能を入れたブックを書き出す（Excel で開いて確かめる用）
#[test]
fn write_feature_book() {
    let Ok(p) = std::env::var("KARU_OUT") else { return };
    let mut b = sample();
    let id = b.sheets[0].id;
    b.edit("", |b| {
        b.set_input(0, 30, 7, "2")?;
        b.set_input(0, 30, 4, "=H31*10")?;
        for (i, v) in ["1", "2", "3"].iter().enumerate() {
            b.set_input(0, 31 + i as u32, 3, v)?;
        }
        b.data_table(0, Range::new(id, 30, 3, 33, 4), None, Some((id, 30, 7)))
    })
    .unwrap();
    let s = Rc::make_mut(&mut b.sheets[0]);
    if let Some(i) = s.objs.iter().position(|o| matches!(o.kind, ObjKind::Shape(_))) {
        Rc::make_mut(&mut s.objs[i]).rot = 30.0;
    }
    std::fs::write(p, io::write::save(&b).unwrap()).unwrap();
}
