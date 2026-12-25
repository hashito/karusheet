# exe に入るライブラリのライセンス全文を THIRD-PARTY-NOTICES.txt にまとめる
#   python tools/third_party_notices.py
# Cargo.lock のうち exe に入るもの（ビルド専用でないもの）と、Rust の標準ライブラリが対象。
# 依存を変えたら CRATES を Cargo.lock に合わせて直し、作り直す。
import glob
import os
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CRATES = [
    ("adler2", "2.0.1", "0BSD OR MIT OR Apache-2.0"),
    ("miniz_oxide", "0.9.1", "MIT OR Zlib OR Apache-2.0"),
    ("windows-link", "0.101.0", "MIT OR Apache-2.0"),
    ("windows-sys", "0.101.0", "MIT OR Apache-2.0"),
]
NAMES = ("license", "copying", "notice")


def lock_names():
    t = open(os.path.join(ROOT, "Cargo.lock"), encoding="utf8").read()
    return {l.split('"')[1] for l in t.splitlines() if l.startswith("name = ")} - {"karusheet"}


def main():
    have = {c[0] for c in CRATES}
    if lock_names() != have:
        sys.exit(f"Cargo.lock と CRATES が合いません: {sorted(lock_names() ^ have)}")
    reg = glob.glob(os.path.expanduser("~/.cargo/registry/src/*/"))
    out = [
        "かるシート — 第三者のソフトウェアのライセンス",
        "",
        "かるシート（karusheet.exe）には、次のオープンソース ソフトウェアが含まれています。",
        "それぞれのライセンスの全文を以下に載せます。",
        "",
    ]
    for name, ver, lic in CRATES:
        d = next((os.path.join(r, f"{name}-{ver}") for r in reg if os.path.isdir(os.path.join(r, f"{name}-{ver}"))), None)
        if not d:
            sys.exit(f"{name}-{ver} が cargo の置き場にありません（cargo fetch を先に）")
        out += ["=" * 72, f"{name} {ver}", f"ライセンス: {lic}", f"https://crates.io/crates/{name}", "=" * 72, ""]
        for f in sorted(os.listdir(d)):
            if f.lower().startswith(NAMES):
                out += [f"--- {f} ---", "", open(os.path.join(d, f), encoding="utf8").read().strip("\ufeff\n"), ""]
    sysroot = subprocess.run(["rustc", "--print", "sysroot"], capture_output=True, text=True).stdout.strip()
    lic = os.path.join(sysroot, "share", "doc", "rust", "licenses")
    out += ["=" * 72, "Rust 標準ライブラリ（std / core / alloc）", "ライセンス: MIT OR Apache-2.0（Unicode のデータは Unicode-3.0）", "Copyright (c) The Rust Project Developers", "https://www.rust-lang.org/", "=" * 72, ""]
    for f in ["MIT.txt", "Apache-2.0.txt", "Unicode-3.0.txt"]:
        out += [f"--- {f} ---", "", open(os.path.join(lic, f), encoding="utf8").read().strip("\ufeff\n"), ""]
    open(os.path.join(ROOT, "THIRD-PARTY-NOTICES.txt"), "w", encoding="utf8", newline="\r\n").write("\n".join(out))
    print("THIRD-PARTY-NOTICES.txt を書きました")


main()
