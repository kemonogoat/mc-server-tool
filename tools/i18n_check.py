#!/usr/bin/env python3
"""Comprueba i18n/strings.tsv contra el código.

Uso: python3 tools/i18n_check.py [--prune]

- FALTA: textos marcados en el código (@tr, tr, trf!) que no tienen fila en la tabla.
- SOBRA: filas de la tabla que ya no usa el código (con --prune se borran).
- MAL: filas con columnas de menos o con huecos {} / saltos \\n distintos del original.

Sale con código 1 si falta algo o hay filas mal, para usarlo en CI.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TSV = ROOT / "i18n" / "strings.tsv"

# literal de cadena de Rust/Slint con escapes
LIT = r'"((?:[^"\\]|\\.)*)"'
PATTERNS = [
    re.compile(r"@tr\(\s*" + LIT),
    re.compile(r"(?<![\w.])tr\(\s*" + LIT),
    re.compile(r"trf!\(\s*" + LIT),
]
# textos que se traducen a través de tablas en el código y luego tr(variable):
# categorías (`"slug" => "Nombre"`), órdenes y tipos de mundo (`("Nombre", valor, …)`)
TABLE_FNS = {
    "src/browse.rs": [re.compile(r"=>\s*" + LIT), re.compile(r"\(\s*" + LIT + r'\s*,\s*(?:"[a-z]+"|\d+)\s*[,)]')],
    "src/mods.rs": [re.compile(r"\(\s*" + LIT + r'\s*,\s*"[\w:]+"\s*,\s*""\s*\)')],
}


def used() -> set[str]:
    ids: set[str] = set()
    files = list((ROOT / "src").glob("*.rs")) + list((ROOT / "ui").glob("*.slint"))
    for f in files:
        text = f.read_text(encoding="utf-8")
        for p in PATTERNS:
            ids.update(m.group(1) for m in p.finditer(text))
        for p in TABLE_FNS.get(str(f.relative_to(ROOT)), []):
            # los identificadores en minúscula (fabric, optional…) son valores de la API, no texto
            ids.update(m.group(1) for m in p.finditer(text) if not re.fullmatch(r"[a-z0-9_-]+", m.group(1)))
    # en el código las comillas van escapadas; en la tabla, tal cual
    return {i.replace('\\"', '"') for i in ids if i.strip()}


def holes(s: str) -> int:
    # «{}» y «{0}» valen lo mismo: solo importa cuántos huecos hay
    return len(re.findall(r"\{\d*\}", s))


def main() -> int:
    lines = TSV.read_text(encoding="utf-8").splitlines()
    header, rows = lines[0], [l for l in lines[1:] if l.strip()]
    ncol = len(header.split("\t"))
    table: dict[str, list[str]] = {}
    bad = 0
    for n, row in enumerate(rows, 2):
        cols = row.split("\t")
        if len(cols) != ncol:
            print(f"MAL  línea {n}: {len(cols)} columnas en vez de {ncol}: {cols[0][:60]}")
            bad += 1
            continue
        es = cols[0]
        for lang, c in zip(header.split("\t")[1:], cols[1:]):
            if holes(c) != holes(es) or c.count("\\n") != es.count("\\n"):
                print(f"MAL  línea {n} [{lang}]: {es[:50]!r} → {c[:50]!r}")
                bad += 1
        table[es] = cols

    ids = used()
    missing = sorted(ids - table.keys())
    extra = [k for k in table if k not in ids]
    for m in missing:
        print(f"FALTA {m!r}")
    for e in extra:
        print(f"SOBRA {e!r}")
    if "--prune" in sys.argv and extra:
        keep = [header] + ["\t".join(table[k]) for k in table if k in ids]
        TSV.write_text("\n".join(keep) + "\n", encoding="utf-8")
        print(f"borradas {len(extra)} filas")
    print(f"{len(table)} filas · faltan {len(missing)} · sobran {len(extra)} · mal {bad}")
    return 1 if missing or bad else 0


if __name__ == "__main__":
    sys.exit(main())
