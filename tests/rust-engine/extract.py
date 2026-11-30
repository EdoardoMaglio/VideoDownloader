# -*- coding: utf-8 -*-
"""Estrae le funzioni "pure" dal codice reale dell'app (engine.rs, browser.rs,
settings.rs) e le scrive in src/extracted.rs, cosi' i test girano sul codice
vero senza dover compilare Tauri/WebView2.

Uso:  python extract.py   (poi: cargo test)
"""
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SRC = os.path.normpath(os.path.join(HERE, "..", "..", "app", "src-tauri", "src"))

# (file, tipo, nome) degli elementi da estrarre
ITEMS = [
    ("settings.rs", "fn", "default_true"),
    ("settings.rs", "struct", "Settings"),
    ("settings.rs", "struct", "TempAccount"),
    ("settings.rs", "impl", "impl Default for Settings"),
    ("engine.rs", "struct", "Task"),
    ("engine.rs", "fn", "is_gallery_site"),
    ("engine.rs", "fn", "validate_url"),
    ("engine.rs", "fn", "plausible_target"),
    ("engine.rs", "fn", "build_format"),
    ("engine.rs", "fn", "build_outtmpl"),
    ("engine.rs", "fn", "archive_path"),
    ("engine.rs", "fn", "build_args_in"),
    ("engine.rs", "fn", "build_args"),
    ("engine.rs", "fn", "zip_files"),
    ("engine.rs", "fn", "out_dir"),
    ("engine.rs", "fn", "parse_progress"),
    ("browser.rs", "fn", "percent_decode"),
    ("browser.rs", "fn", "uri_encode"),
]


def read(name):
    with open(os.path.join(SRC, name), encoding="utf-8") as f:
        return f.read().replace("\r\n", "\n")


def grab_block(text, start):
    """Dal punto `start` prende fino alla graffa che chiude il primo blocco,
    includendo gli attributi/commenti /// e #[...] immediatamente sopra."""
    # risali per includere attributi #[...] attaccati
    line_start = text.rfind("\n", 0, start) + 1
    while True:
        prev_end = line_start - 1
        if prev_end <= 0:
            break
        prev_start = text.rfind("\n", 0, prev_end) + 1
        prev = text[prev_start:prev_end].strip()
        if prev.startswith("#["):
            line_start = prev_start
        else:
            break
    i = text.index("{", start)
    depth = 0
    in_str = None
    j = i
    while j < len(text):
        c = text[j]
        if in_str:
            if c == "\\":
                j += 2
                continue
            if c == in_str:
                in_str = None
        else:
            if c == '"':
                in_str = '"'
            elif c == "{":
                depth += 1
            elif c == "}":
                depth -= 1
                if depth == 0:
                    return text[line_start:j + 1]
        j += 1
    raise ValueError("blocco non chiuso")


def find(text, kind, name):
    if kind == "fn":
        m = re.search(r"(pub\s+)?fn\s+" + re.escape(name) + r"\s*\(", text)
    elif kind == "struct":
        m = re.search(r"(pub\s+)?struct\s+" + re.escape(name) + r"\b", text)
    else:
        m = re.search(re.escape(name), text)
    if not m:
        raise SystemExit("ELEMENTO NON TROVATO: %s %s" % (kind, name))
    return grab_block(text, m.start())


def main():
    out = [
        "// GENERATO da extract.py: NON modificare a mano.",
        "// Codice copiato dai sorgenti reali di app/src-tauri/src.",
        "#![allow(dead_code, unused_imports, unused_variables)]",
        "use serde::{Deserialize, Serialize};",
        "use std::path::{Path, PathBuf};",
        "",
    ]
    cache = {}
    for fname, kind, name in ITEMS:
        if fname not in cache:
            cache[fname] = read(fname)
        block = find(cache[fname], kind, name)
        # rende tutto pubblico per i test
        if kind == "fn":
            block = re.sub(r"^fn ", "pub fn ", block, count=1, flags=re.M)
        out.append("// ---- %s :: %s ----" % (fname, name))
        out.append(block)
        out.append("")
    dst = os.path.join(HERE, "src", "extracted.rs")
    os.makedirs(os.path.dirname(dst), exist_ok=True)
    with open(dst, "w", encoding="utf-8") as f:
        f.write("\n".join(out))
    print("ok: %d elementi estratti in %s" % (len(ITEMS), dst))


if __name__ == "__main__":
    sys.exit(main())
