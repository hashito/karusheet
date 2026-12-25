"""かるシートの文言の表（src/i18n/*.txt）とソースを突き合わせる。

  python tools/i18n_check.py          抜けと余りを表示（あれば終了コード 1）
  python tools/i18n_check.py --write  ja.txt をソースから作り直し、en.txt の抜けを en.missing.txt に書く

ソースで集める文言:
  - i18n::t("…") と tf!("…") の文字列
  - const / static の表の中の日本語（使う所で i18n::t を通す）。データの表（DATA_CONSTS）は除く
"""
import re, sys, os, glob
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
JA = re.compile(r'[\u3040-\u30ff\u3400-\u9fff\uff01-\uff5e\u3000-\u303f]')
SKIP_FILES = {'numfmt.rs', 'main.rs'}
SKIP_PATHS = {os.path.join('src', 'io', 'write.rs'), os.path.join('src', 'i18n.rs')}
# consts whose strings are data, never translated
DATA_CONSTS = {'LISTS', 'KH', 'KF', 'DK', 'HK', 'D', 'U', 'SYMBOLS', 'YOMI', 'COLORS', 'HELP', 'LICENSE', 'NOTICES', 'UI_FONT'}
# (file suffix, line range) of data literals outside consts
DATA_LINES = [
    ('read.rs', 120, 185), ('formula.rs', 585, 600), ('style.rs', 115, 119), ('json.rs', 300, 400),
]
def tokenize(t):
    """yield (kind, start, end). kinds: str, rawstr, char, lifetime, ident, num, punct, ws, comment"""
    i, n = 0, len(t)
    out = []
    while i < n:
        c = t[i]
        if c in ' \t\r\n':
            j = i
            while j < n and t[j] in ' \t\r\n':
                j += 1
            out.append(('ws', i, j)); i = j; continue
        if t.startswith('//', i):
            j = t.find('\n', i)
            j = n if j < 0 else j
            out.append(('comment', i, j)); i = j; continue
        if t.startswith('/*', i):
            d, j = 1, i + 2
            while j < n and d:
                if t.startswith('/*', j): d += 1; j += 2
                elif t.startswith('*/', j): d -= 1; j += 2
                else: j += 1
            out.append(('comment', i, j)); i = j; continue
        m = re.match(r'b?r(#*)"', t[i:])
        if m and (i == 0 or not (t[i-1].isalnum() or t[i-1] == '_')):
            hashes = m.group(1)
            end = t.find('"' + hashes, i + m.end())
            j = end + 1 + len(hashes)
            out.append(('rawstr', i, j)); i = j; continue
        if c == '"' or (c == 'b' and i + 1 < n and t[i+1] == '"' and not (i and (t[i-1].isalnum() or t[i-1]=='_'))):
            j = i + (2 if c == 'b' else 1)
            while t[j] != '"':
                j += 2 if t[j] == '\\' else 1
            out.append(('str', i, j + 1)); i = j + 1; continue
        if c == "'":
            if t[i+1] == '\\':
                j = t.find("'", i + 3)
                out.append(('char', i, j + 1)); i = j + 1; continue
            # one (possibly multibyte) char followed by '
            if i + 2 < n and t[i+2] == "'":
                out.append(('char', i, i + 3)); i += 3; continue
            m = re.match(r"'[A-Za-z_][A-Za-z0-9_]*", t[i:])
            if m is None: raise Exception(repr(t[i-40:i+20]))
            out.append(('lifetime', i, i + m.end())); i += m.end(); continue
        if c.isalpha() or c == '_' or ord(c) > 127:
            m = re.match(r'[\w]+', t[i:])
            out.append(('ident', i, i + m.end())); i += m.end(); continue
        if c.isdigit():
            m = re.match(r'[0-9][0-9a-zA-Z_.]*', t[i:])
            # don't eat range '..'
            s = m.group(0)
            if '..' in s: s = s[:s.index('..')]
            out.append(('num', i, i + len(s))); i += len(s); continue
        for p in ('=>', '::', '->', '||', '&&', '==', '!=', '<=', '>=', '..=', '...', '..'):
            if t.startswith(p, i):
                out.append(('punct', i, i + len(p))); i += len(p); break
        else:
            out.append(('punct', i, i + 1)); i += 1
    return out


def str_value(src):
    """runtime value of a rust string literal source"""
    if src.startswith('r') or src.startswith('br'):
        m = re.match(r'b?r(#*)"', src)
        h = m.group(1)
        return src[m.end():len(src) - 1 - len(h)]
    body = src[1:-1]
    o, i = [], 0
    while i < len(body):
        c = body[i]
        if c == '\\':
            d = body[i+1]
            if d == 'n': o.append('\n'); i += 2
            elif d == 't': o.append('\t'); i += 2
            elif d == 'r': o.append('\r'); i += 2
            elif d == '0': o.append('\0'); i += 2
            elif d == 'u':
                j = body.index('}', i)
                o.append(chr(int(body[i+3:j], 16))); i = j + 1
            elif d == '\n':
                i += 2
                while i < len(body) and body[i] in ' \t\r\n': i += 1
            else: o.append(d); i += 2
        else:
            o.append(c); i += 1
    return ''.join(o)



# 表に入れない文字列（書式コード・フォント名・文字幅を測る字など）
def is_data(v):
    return bool(re.search(r'"(年|月|日|時|分|秒)"', v)) or v in ('あ', 'シ', '游ゴシック', '、。，．）」』】,.)')


def esc(s):
    return s.replace('\\', '\\\\').replace('\n', '\\n').replace('\t', '\\t').replace('\r', '\\r')


def unesc(s):
    o, i = [], 0
    while i < len(s):
        if s[i] == '\\' and i + 1 < len(s):
            o.append({'n': '\n', 't': '\t', 'r': '\r'}.get(s[i + 1], s[i + 1])); i += 2
        else:
            o.append(s[i]); i += 1
    return ''.join(o)


def table(path):
    d = {}
    if os.path.exists(path):
        for l in open(path, encoding='utf8').read().split('\n'):
            if l and not l.startswith('##') and '\t' in l:
                k, v = l.split('\t', 1)
                d[unesc(k)] = unesc(v)
    return d


def collect():
    keys = {}
    for path in sorted(glob.glob(os.path.join(ROOT, 'src', '**', '*.rs'), recursive=True)):
        rel = os.path.relpath(path, ROOT)
        if os.path.basename(path) in SKIP_FILES or rel in SKIP_PATHS:
            continue
        t = open(path, encoding='utf8').read()
        toks = [x for x in tokenize(t) if x[0] not in ('ws', 'comment')]
        txt = lambda k: t[toks[k][1]:toks[k][2]] if 0 <= k < len(toks) else ''
        const, depth, test = None, 0, False
        for k, (kind, a, b) in enumerate(toks):
            s = txt(k)
            if kind == 'ident' and s == 'mod' and txt(k + 1) == 'tests':
                break
            if const is None and kind == 'ident' and s in ('const', 'static') and toks[k + 1][0] == 'ident' and txt(k + 1) != 'fn':
                const, depth = txt(k + 1), 0
            elif const is not None:
                if s in '([{': depth += 1
                elif s in ')]}': depth -= 1
                elif s == ';' and depth == 0: const = None
            if kind not in ('str', 'rawstr'):
                continue
            v = str_value(t[a:b])
            line = t.count('\n', 0, a) + 1
            wrapped = (txt(k - 1) == '(' and ((txt(k - 2) == 't' and txt(k - 3) == '::' and txt(k - 4) == 'i18n') or (txt(k - 2) == '!' and txt(k - 3) == 'tf')))
            if is_data(v):
                continue
            if wrapped:
                keys.setdefault(v, rel)
            elif JA.search(v) and const is not None and const not in DATA_CONSTS and not any(rel.endswith(f) and lo <= line <= hi for f, lo, hi in DATA_LINES):
                keys.setdefault(v, rel)
    return keys


def main():
    keys = collect()
    ja_p = os.path.join(ROOT, 'src', 'i18n', 'ja.txt')
    en_p = os.path.join(ROOT, 'src', 'i18n', 'en.txt')
    ja, en = table(ja_p), table(en_p)
    if '--write' in sys.argv:
        out = ['## かるシートの文言（日本語）。キー<TAB>文言。キーは日本語の原文で、ほかの言語の表も同じキーを持つ。',
               '## tools/i18n_check.py --write でソースから作り直す（文言を変えたいときは右の列だけ直す）。']
        cur = None
        for k, f in keys.items():
            if f != cur:
                out.append('## --- ' + f.replace(os.sep, '/')); cur = f
            out.append(esc(k) + '\t' + esc(ja.get(k, k)))
        open(ja_p, 'w', encoding='utf8', newline='\n').write('\n'.join(out) + '\n')
        miss = [k for k in keys if k not in en]
        open(os.path.join(ROOT, 'src', 'i18n', 'en.missing.txt'), 'w', encoding='utf8', newline='\n').write(''.join(esc(k) + '\n' for k in miss))
        print(f'ja.txt: {len(keys)} keys / en.txt missing {len(miss)} / en.txt unused {len([k for k in en if k not in keys])}')
        return 0
    bad = 0
    for name, d in (('ja.txt', ja), ('en.txt', en)):
        miss = [k for k in keys if k not in d]
        extra = [k for k in d if k not in keys]
        for k in miss[:20]: print(f'{name} に無い: {esc(k)}')
        for k in extra[:20]: print(f'{name} の余り: {esc(k)}')
        bad += len(miss) + len(extra)
        print(f'{name}: 抜け {len(miss)} / 余り {len(extra)}')
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main())
