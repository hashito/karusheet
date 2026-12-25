"""xlsx の要素を1つずつ抜いた版を作る（Excel が開けない原因の切り分け用）"""
import re, sys, zipfile
src, out = sys.argv[1], sys.argv[2]
z = zipfile.ZipFile(src); parts = {n: z.read(n) for n in z.namelist()}
def put(name, f):
    with zipfile.ZipFile(f'{out}/{name}.xlsx', 'w', zipfile.ZIP_DEFLATED) as o:
        for n, d in parts.items():
            o.writestr(n, f(n, d))
def cut(tag):
    r = re.compile(rf'<{tag}[ >/].*</{tag}>|<{tag}[^>]*/>'.encode(), re.S)
    return lambda n, d: r.sub(b'', d) if n.startswith('xl/worksheets/sheet') or n == 'xl/workbook.xml' else d
tags = 'conditionalFormatting dataValidations hyperlinks drawing legacyDrawing tableParts extLst scenarios sheetProtection autoFilter headerFooter rowBreaks definedNames'.split()
for t in tags: put('no_' + t, cut(t))
def many(n, d):
    for t in tags: d = cut(t)(n, d)
    return d
put('none', many)
def keep(t):
    def f(n, d):
        for x in tags:
            if x != t: d = cut(x)(n, d)
        return d
    return f
for t in tags: put('only_' + t, keep(t))
