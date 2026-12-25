use karusheet::book::Book;
use karusheet::data::*;
use karusheet::ops::*;
use karusheet::sheet::*;
use karusheet::value::*;

fn book(t: &str) -> Book {
    let mut b = Book::new();
    b.edit("", |b| {
        for (r, l) in t.lines().enumerate() {
            for (c, x) in l.split('|').enumerate() {
                b.set_input(0, r as u32, c as u16, x.trim()).unwrap();
            }
        }
    });
    b
}
fn g(b: &Book, s: &str) -> Range {
    Range::parse(b.sheets[0].id, s).unwrap()
}
fn v(b: &Book, s: &str) -> String {
    let (r, c) = parse_cell(s).unwrap();
    b.shown(&b.sheets[0], r, c)
}
fn f(b: &Book, s: &str) -> String {
    let (r, c) = parse_cell(s).unwrap();
    b.input_text(b.sheets[0].id, r, c)
}
fn col(b: &Book, c: &str, n: u32) -> Vec<String> {
    (1..=n).map(|r| v(b, &format!("{c}{r}"))).collect()
}

#[test]
fn insert_delete_rows() {
    let mut b = book("1|=A1*2\n2|=SUM(A1:A3)\n3|=$A$3\n|=SUM(A:A)");
    b.try_edit("", |b| b.shift(0, Range::new(1, 1, 0, 1, MAX_COL), true, true)).unwrap();
    assert_eq!(f(&b, "B3"), "=SUM(A1:A4)");
    assert_eq!(f(&b, "B4"), "=$A$4");
    assert_eq!(f(&b, "B5"), "=SUM(A:A)");
    assert_eq!(v(&b, "B3"), "6");
    b.try_edit("", |b| b.shift(0, Range::new(1, 0, 0, 0, MAX_COL), true, false)).unwrap();
    assert_eq!(f(&b, "B2"), "=SUM(A1:A3)");
    assert_eq!(v(&b, "B2"), "5");
    b.try_edit("", |b| b.shift(0, Range::new(1, 0, 0, MAX_ROW, 0), false, false)).unwrap();
    assert_eq!(f(&b, "A2"), "=SUM(#REF!)");
    while b.do_undo() {}
    assert_eq!(v(&b, "B2"), "");
}
#[test]
fn insert_cells_partial() {
    let mut b = book("1|a\n2|b\n3|=A3+A1");
    let r = g(&b, "A2:A2");
    b.try_edit("", |b| b.shift(0, r, true, true)).unwrap();
    assert_eq!((f(&b, "B3"), v(&b, "A3"), v(&b, "B2")), ("=A4+A1".into(), "2".into(), "b".into()));
}
#[test]
fn cut_paste_follows() {
    let mut b = book("5|=A1\n|=SUM(A1:A2)");
    let c = b.copy(0, g(&b, "A1"), true);
    let d = g(&b, "D4");
    b.try_edit("", |b| b.paste(0, d, &c, Default::default())).unwrap();
    assert_eq!(f(&b, "B1"), "=D4");
    assert_eq!(v(&b, "B1"), "5");
    assert_eq!(f(&b, "B2"), "=SUM(A1:A2)");
}
#[test]
fn copy_paste_modes() {
    let mut b = book("1|2|=A1+B1\n3|4|=A2+B2");
    let c = b.copy(0, g(&b, "A1:C2"), false);
    let d = g(&b, "A5");
    b.try_edit("", |b| b.paste(0, d, &c, Default::default())).unwrap();
    assert_eq!(f(&b, "C6"), "=A6+B6");
    let d = g(&b, "E1");
    b.try_edit("", |b| b.paste(0, d, &c, PasteOpt { transpose: true, ..Default::default() })).unwrap();
    assert_eq!((f(&b, "E3"), v(&b, "F3")), ("=E1+E2".into(), "7".into()));
    let d = g(&b, "A1");
    b.try_edit("", |b| b.paste(0, d, &c, PasteOpt { what: What::Values, op: 3, ..Default::default() })).unwrap();
    assert_eq!((v(&b, "A2"), v(&b, "B2")), ("9".into(), "16".into()));
    let c = b.copy(0, g(&b, "A1"), false);
    let d = g(&b, "H1:I3");
    b.try_edit("", |b| b.paste(0, d, &c, Default::default())).unwrap();
    assert_eq!(v(&b, "I3"), "1");
}
#[test]
fn fills() {
    let mut b = book("1|月|2024/1/31|A-09|5|=A1|1月\n3||||||");
    for (a, z) in [("A1:A2", "A1:A5"), ("B1", "B1:B5"), ("C1", "C1:C3"), ("D1", "D1:D3"), ("E1", "E1:E3"), ("F1", "F1:F3"), ("G1", "G1:G14")] {
        let (a, z) = (g(&b, a), g(&b, z));
        b.try_edit("", |b| b.fill(0, a, z, Fill::Auto)).unwrap();
    }
    assert_eq!(col(&b, "A", 5), ["1", "3", "5", "7", "9"]);
    assert_eq!(col(&b, "B", 5), ["月", "火", "水", "木", "金"]);
    assert_eq!(v(&b, "C3"), "2024/2/2");
    assert_eq!(v(&b, "D3"), "A-11");
    assert_eq!(v(&b, "E3"), "5");
    assert_eq!(f(&b, "F3"), "=A3");
    assert_eq!(v(&b, "G14"), "2月");
    let (a, z) = (g(&b, "C1"), g(&b, "C1:C3"));
    b.try_edit("", |b| b.fill(0, a, z, Fill::Months)).unwrap();
    assert_eq!(v(&b, "C2"), "2024/2/29");
}
#[test]
fn sort_filter_dedupe() {
    let mut b = book("名前|点\nb|2\na|3\nc|\nA|1\nb|2");
    let r = g(&b, "A2:B6");
    b.try_edit("", |b| b.sort(0, r, &[SortKey::new(0, false), SortKey::new(1, false)], false, false)).unwrap();
    assert_eq!(col(&b, "B", 6)[1..], ["1", "3", "2", "2", ""]);
    b.try_edit("", |b| b.sort(0, r, &[SortKey::new(1, true)], false, false)).unwrap();
    assert_eq!(col(&b, "B", 6)[1..], ["3", "2", "2", "1", ""]);
    assert_eq!(b.try_edit("", |b| b.dedupe(0, r, &[0, 1])).unwrap(), (1, 4));
    let r = g(&b, "A1:B5");
    b.edit("", |b| {
        b.toggle_filter(0, r).unwrap();
        b.sheet_mut(0).filter.as_mut().unwrap().cols.insert(1, FilterCol::Custom(vec![(4, "1".into())], true));
        b.apply_filter(0, None);
        b.set_input(0, 9, 1, "=SUBTOTAL(9,B2:B5)").unwrap();
    });
    assert_eq!(v(&b, "B10"), "5");
    assert!(b.sheets[0].row_hidden(3) && !b.sheets[0].row_hidden(1));
}
#[test]
fn subtotals_and_outline() {
    let mut b = book("区|値\nx|1\nx|2\ny|5");
    let r = g(&b, "A1:B4");
    b.try_edit("", |b| b.subtotal(0, r, 0, 0, &[1], true, false)).unwrap();
    assert_eq!(col(&b, "B", 7), ["値", "1", "2", "3", "5", "5", "8"]);
    assert_eq!(v(&b, "A7"), "総合計");
    b.edit("", |b| b.show_level(0, 2, true));
    assert!(b.sheets[0].row_hidden(1) && !b.sheets[0].row_hidden(3));
}
#[test]
fn tables() {
    let mut b = book("品|数|額\nx|1|\ny|2|\n|||=SUM(テーブル1[数])");
    let r = g(&b, "A1:C3");
    b.try_edit("", |b| b.make_table(0, r, true, "TableStyleMedium2")).unwrap();
    assert_eq!(v(&b, "D4"), "#NAME?".replace("#NAME?", "3"));
    b.edit("", |b| {
        b.set_input(0, 1, 2, "=[@数]*10").unwrap();
        b.after_input(0, 1, 2);
    });
    assert_eq!(v(&b, "C3"), "20");
    b.edit("", |b| {
        b.set_input(0, 3, 1, "7").unwrap();
        b.after_input(0, 3, 1);
    });
    assert_eq!((v(&b, "D4"), v(&b, "C4")), ("10".into(), "70".into()));
    b.edit("", |b| {
        b.set_input(0, 0, 1, "個数").unwrap();
        b.after_input(0, 0, 1);
    });
    assert_eq!(f(&b, "D4"), "=SUM(テーブル1[個数])");
    b.try_edit("", |b| b.toggle_totals(0, 0)).unwrap();
    assert_eq!(v(&b, "C5"), "100");
    b.try_edit("", |b| b.unmake_table(0, 0)).unwrap();
    assert_eq!(f(&b, "D4"), "=SUM($B$2:$B$4)");
}
#[test]
fn pivot() {
    let mut b = book("店|月|額\nA|1月|10\nA|2月|20\nB|1月|5\nB|2月|7\nA|1月|1");
    let src = g(&b, "A1:C6");
    b.try_edit("", |b| {
        let p = Pivot { name: "p".into(), src, at: (0, 5), rows: vec![0], cols: vec![1], vals: vec![(2, 0, 0)], filters: vec![], out: None, group: Default::default(), calc: vec![] };
        b.sheet_mut(0).pivots.push(p.into());
        b.refresh_pivot(0, 0)?;
        b.set_input(0, 19, 0, "=GETPIVOTDATA(\"額\",F1,\"店\",\"A\",\"月\",\"1月\")")
    })
    .unwrap();
    assert_eq!((v(&b, "F3"), v(&b, "G3"), v(&b, "I5")), ("A".into(), "11".into(), "43".into()));
    assert_eq!(v(&b, "A20"), "11");
    b.try_edit("", |b| b.pivot_detail(0, 0, 2, 6)).unwrap();
    assert_eq!(b.sheets[0].tables[0].range.rows(), 3);
}
#[test]
fn what_if() {
    let mut b = book("3|=A1^2+1");
    assert!(b.edit("", |b| b.goal_seek((1, 0, 1), 26.0, (1, 0, 0))).unwrap().0);
    assert_eq!(v(&b, "A1"), "5");
    let mut b = book("3|=A1*2\n1|\n4|");
    b.edit("", |b| {
        b.set_input(0, 0, 3, "=A1*2").unwrap();
        for (i, x) in ["1", "4"].iter().enumerate() {
            b.set_input(0, i as u32 + 1, 2, x).unwrap();
        }
    });
    b.edit("", |b| b.data_table(0, Range::new(1, 0, 2, 2, 3), None, Some((1, 0, 0)))).unwrap();
    assert_eq!((v(&b, "D2"), v(&b, "D3"), v(&b, "A1")), ("2".into(), "8".into(), "3".into()));
}
#[test]
fn flash() {
    let mut b = book("山田 太郎|taro@ex.com|山田\n鈴木 花子|hana@ex.org|\n佐藤 一|one@a.jp|");
    assert_eq!(b.edit("", |b| b.flash_fill(0, 0, 2)).unwrap(), 2);
    assert_eq!(col(&b, "C", 3), ["山田", "鈴木", "佐藤"]);
    let mut b = book("john|smith|J. Smith\nmary|jones|\nbob|brown|");
    b.edit("", |b| b.flash_fill(0, 0, 2)).unwrap();
    assert_eq!(col(&b, "C", 3), ["J. Smith", "M. Jones", "B. Brown"]);
}
#[test]
fn find_replace() {
    let mut b = book("abc|=A1&\"x\"\nABd|5");
    let o = FindOpt { what: "ab".into(), ..Default::default() };
    assert_eq!(b.find_all(&o, None).len(), 2);
    b.edit("", |b| b.replace_at((1, 0, 0), &o, "Z")).unwrap();
    assert_eq!((v(&b, "A1"), v(&b, "B1")), ("Zc".into(), "Zcx".into()));
}
#[test]
fn spill_survives_insert() {
    let mut b = book("=SEQUENCE(3)|=SUM(A1#)");
    b.try_edit("", |b| b.shift(0, Range::new(1, 0, 0, 0, MAX_COL), true, true)).unwrap();
    assert_eq!(col(&b, "A", 4), ["", "1", "2", "3"]);
    assert_eq!(v(&b, "B2"), "6");
}
#[test]
fn conditional_and_validation() {
    let mut b = book("1\n5\n9");
    let r = g(&b, "A1:A3");
    b.edit("", |b| {
        let f = b.parse("=A1>4", 0, 0).unwrap();
        let l = b.parse("=\"a,b\"", 0, 0).unwrap();
        let s = b.sheet_mut(0);
        s.cf = vec![
            CondFmt { ranges: vec![r], rule: Rule::Expr(f), dxf: Dxf { fill: Some(1), ..Default::default() }, stop: false },
            CondFmt { ranges: vec![r], rule: Rule::Scale(vec![(Cfvo::Min, 0), (Cfvo::Max, 0xFFFFFF)]), dxf: Default::default(), stop: false },
        ]
        .into();
        s.dv = vec![Validation { ranges: vec![r], kind: 3, f1: Some(l), ..Default::default() }].into();
    });
    let s = &b.sheets[0];
    let st = b.cf_stats(s);
    assert_eq!(b.cf_at(s, &st, 0, 0).unwrap().dxf.fill, Some(0));
    assert_eq!(b.cf_at(s, &st, 1, 0).unwrap().dxf.fill, Some(1));
    assert!(!b.dv_ok(s, &s.dv[0], 0, 0));
}
#[test]
fn data_table_follows_inputs() {
    // D2:D4 に入力値、E1 に H1 を使う式。H1 に順に入れた結果が E2:E4 に入る
    let mut b = book("||||||||2\n|||1\n|||2\n|||3");
    b.edit("", |b| b.set_input(0, 1, 7, "100")).unwrap();
    b.edit("", |b| b.set_input(0, 0, 4, "=H1*10+H2")).unwrap();
    let id = b.sheets[0].id;
    b.edit("", |b| b.data_table(0, g(b, "D1:E4"), None, Some((id, 0, 7)))).unwrap();
    assert_eq!(col(&b, "E", 4)[1..], ["110", "120", "130"]);
    // 式が使う別のセルを変えると、表も計算し直される
    b.edit("", |b| b.set_input(0, 1, 7, "5")).unwrap();
    assert_eq!(col(&b, "E", 4)[1..], ["15", "25", "35"]);
    // 元に戻すと表も戻る
    b.do_undo();
    assert_eq!(v(&b, "E2"), "110");
    // 保存して開き直しても、表として残る
    let x = karusheet::io::read::load(&karusheet::io::write::save(&b).unwrap()).unwrap();
    assert_eq!(x.sheets[0].dtables.len(), 1);
    let mut x = x;
    x.edit("", |b| b.set_input(0, 1, 7, "0")).unwrap();
    assert_eq!(col(&x, "E", 4)[1..], ["10", "20", "30"]);
}
#[test]
fn pivot_calculated_field() {
    let mut b = book("商品|数量|売上\nりんご|2|200\nみかん|4|200\nりんご|3|400");
    b.edit("", |b| {
        let src = g(b, "A1:C4");
        let p = Pivot {
            name: "p".into(),
            src,
            at: (0, 5),
            rows: vec![0],
            cols: vec![],
            vals: vec![(2, 0, 0), (3, 0, 0)],
            filters: vec![],
            out: None,
            group: Default::default(),
            calc: vec![("単価".into(), "=売上/数量".into())],
        };
        b.sheet_mut(0).pivots.push(std::rc::Rc::new(p));
        b.refresh_pivot(0, 0)
    })
    .unwrap();
    // 行: みかん, りんご, 総計 / 列: 合計/売上, 合計/単価
    assert_eq!(v(&b, "H1"), "合計 / 単価");
    assert_eq!(col(&b, "H", 4)[1..], ["50", "120", "88.8888888888889"]);
    assert!(matches!(b.pivot_calc(&["数量".into(), "売上".into()], "='売上'*2-数量", &|f| [3.0, 10.0][f]), Value::Num(n) if n == 17.0));
    // 保存して開き直しても残る
    let x = karusheet::io::read::load(&karusheet::io::write::save(&b).unwrap()).unwrap();
    assert_eq!(x.sheets[0].pivots[0].calc.len(), 1);
}
