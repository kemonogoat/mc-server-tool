#!/usr/bin/env python3
"""Genera assets/rtf/schema.json a partir del editor de presets de ReTerraForged.

Lee las páginas del editor (decompiladas con Vineflower) y saca, en el mismo orden que el juego,
cada opción: tipo (int/float/bool/enum/seed/label), ruta en el JSON del preset, límites y clave de
traducción. Copia también los textos de esas claves en los idiomas de la app.

Uso:
  java -jar vineflower.jar reterraforged.jar /tmp/rtf-src
  python3 tools/rtf_schema.py /tmp/rtf-src reterraforged.jar assets/rtf/schema.json
"""
import json
import re
import sys
import zipfile
from pathlib import Path

PAGES = [
    ("WorldSettingsPage", "reterraforged.gui.tab.world"),
    ("SurfaceSettingsPage", "reterraforged.gui.tab.surface"),
    ("CaveSettingsPage", "reterraforged.gui.tab.caves"),
    ("ClimateSettingsPage", "reterraforged.gui.tab.climate"),
    ("TerrainSettingsPage", "reterraforged.gui.tab.terrain"),
    ("FakeWaterBiomeSettingsPage", "reterraforged.gui.tab.waterBiomes"),
    ("IslandSettingsPage", "reterraforged.gui.tab.islands"),
    ("RiverSettingsPage", "reterraforged.gui.tab.rivers"),
    ("FilterSettingsPage", "reterraforged.gui.tab.filters"),
    ("StructureSettingsPage", "reterraforged.gui.tab.structures"),
    ("MiscellaneousPage", "reterraforged.gui.tab.misc"),
]
# idioma de la app → archivo de idioma del mod
LANGS = {"es": "es_es", "en": "en_us", "pt": "pt_br", "de": "de_de", "ru": "ru_ru", "zh": "zh_cn", "ja": "ja_jp"}
# deslizadores que el juego redondea a múltiplos de 16
STEP16 = {"world.properties.worldHeight", "world.properties.worldDepth"}


def balanced(text, start):
    """Devuelve el índice justo después del paréntesis que cierra el que abre en text[start]."""
    depth = 0
    i = start
    in_str = False
    while i < len(text):
        c = text[i]
        if in_str:
            if c == "\\":
                i += 1
            elif c == '"':
                in_str = False
        elif c == '"':
            in_str = True
        elif c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
            if depth == 0:
                return i + 1
        i += 1
    raise ValueError("paréntesis sin cerrar")


def split_args(s):
    out, depth, cur, in_str = [], 0, "", False
    i = 0
    while i < len(s):
        c = s[i]
        if in_str:
            cur += c
            if c == "\\":
                cur += s[i + 1]
                i += 1
            elif c == '"':
                in_str = False
        elif c == '"':
            in_str = True
            cur += c
        elif c in "([{":
            depth += 1
            cur += c
        elif c in ")]}":
            depth -= 1
            cur += c
        elif c == "," and depth == 0:
            out.append(cur.strip())
            cur = ""
        else:
            cur += c
        i += 1
    if cur.strip():
        out.append(cur.strip())
    return out


def keys_table(src):
    t = {}
    for m in re.finditer(r'public static final String (\w+) = resolve\("([^"]*)"\);', src):
        t[m.group(1)] = "reterraforged." + m.group(2)
    return t


def main():
    src, jar, out = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
    base = src / "reterraforged" if (src / "reterraforged").is_dir() else src
    keys = keys_table((base / "client/data/RTFTranslationKeys.java").read_text())
    pages_dir = base / "client/gui/screen/presetconfig"

    def key_of(expr):
        expr = expr.strip()
        if expr.startswith("Optional.of("):
            expr = expr[len("Optional.of("):-1]
        if expr.startswith("Optional.empty"):
            return ""
        if expr.startswith("RTFTranslationKeys."):
            return keys[expr.split(".", 1)[1]]
        if expr.startswith('"'):
            return expr.strip('"')
        raise ValueError("clave desconocida: " + expr)

    def imports_of(text):
        imp = {}
        for m in re.finditer(r"^import ([\w.]+)\.(\w+);", text, re.M):
            imp[m.group(2)] = m.group(1) + "." + m.group(2)
        return imp

    enums = {}
    pages = []
    used_keys = set()
    for cls, tab in PAGES:
        if cls == "StructureSettingsPage":
            # sale del registro de estructuras (también las de mods): la app la pide al puente
            for k in ("GUI_SLIDER_SPACING", "GUI_SLIDER_SEPARATION", "GUI_BUTTON_SALT", "GUI_BUTTON_GENERATES"):
                used_keys.update({keys[k], keys[k] + ".tooltip"})
            used_keys.add(tab)
            pages.append({"key": tab, "items": [{"t": "structures"}]})
            continue
        text = (pages_dir / f"{cls}.java").read_text()
        imp = imports_of(text)
        init = text[text.index("public void init()"):]
        init = init[: balanced(init, init.index("{")) ]
        local = {"preset": ""}

        def resolve(expr):
            expr = re.sub(r"^\((?:int|float|double|long)\)", "", expr.strip())
            parts = expr.replace("()", "").split(".")
            head = parts[0]
            if head == "this" and len(parts) > 2 and parts[1] == "preset":
                parts = parts[2:]
                head = parts[0]
                if head == "getPreset":
                    parts = parts[1:]
                    return ".".join(parts)
            if head not in local:
                raise ValueError(f"{cls}: variable desconocida {head} en {expr}")
            rest = parts[1:]
            p = local[head]
            return ".".join([x for x in [p] + rest if x])

        widgets = {}
        order = []
        pos = 0
        # recorre sentencias en orden: variables locales, widgets y addWidget
        stmt_re = re.compile(
            r"(?P<local>^\s*(?:[\w.<>]+) (?P<lname>\w+) = (?P<lexpr>(?:preset|this\.preset|\w+)[\w.()]*);)"
            r"|(?P<w>(?:this\.(?P<wname>\w+)|(?:[\w.<>]+) (?P<wlocal>\w+)) = PresetWidgets\.(?P<fn>create\w+)\()"
            r"|(?P<add>this\.left\.addWidget\()",
            re.M,
        )
        while True:
            m = stmt_re.search(init, pos)
            if not m:
                break
            if m.group("local"):
                lexpr = m.group("lexpr")
                if lexpr.startswith("this.preset.getPreset"):
                    local[m.group("lname")] = ""
                else:
                    try:
                        local[m.group("lname")] = resolve(lexpr)
                    except ValueError:
                        pass
                pos = m.end()
                continue
            if m.group("w"):
                op = m.end() - 1
                end = balanced(init, op)
                args = split_args(init[op + 1 : end - 1])
                name = m.group("wname") or m.group("wlocal")
                fn = m.group("fn")
                item = None
                if fn in ("createIntSlider", "createFloatSlider"):
                    path = resolve(args[0])
                    item = {"t": "int" if fn == "createIntSlider" else "float", "path": path,
                            "min": float(args[1].rstrip("F")), "max": float(args[2].rstrip("F")), "key": key_of(args[3])}
                    if path in STEP16:
                        item["step"] = 16
                elif fn == "createToggle":
                    item = {"t": "bool", "path": resolve(args[0]), "key": key_of(args[1])}
                elif fn == "createRandomButton":
                    item = {"t": "seed", "path": resolve(args[1]), "key": key_of(args[0])}
                elif fn in ("createCycle", "createNamedCycle"):
                    vals = args[0]
                    m2 = re.search(r"([\w.]+)\.values\(\)", vals)
                    if m2:
                        ecls = m2.group(1)
                        consts = None
                    else:
                        consts = re.findall(r"([\w.]+)\.([A-Z][A-Z0-9_]+)", vals)
                        ecls = consts[0][0]
                        consts = [c[1] for c in consts]
                    outer = ecls.split(".")[0]
                    fq = imp.get(outer, outer)
                    if "." in ecls:  # clase interna: Outer.Inner
                        fq = fq + "$" + ecls.split(".", 1)[1].replace(".", "$")
                    enums.setdefault(fq, None)
                    item = {"t": "enum", "path": resolve(args[1]), "enum": fq, "key": key_of(args[2])}
                    if consts:
                        item["values"] = consts
                if item:
                    widgets[name] = item
                    used_keys.add(item["key"])
                    used_keys.add(item["key"] + ".tooltip")
                pos = end
                continue
            if m.group("add"):
                op = m.end() - 1
                end = balanced(init, op)
                arg = init[op + 1 : end - 1].strip()
                if arg.startswith("PresetWidgets.createLabel("):
                    k = key_of(arg[len("PresetWidgets.createLabel("):-1])
                    order.append({"t": "label", "key": k})
                    used_keys.add(k)
                else:
                    n = arg.replace("this.", "")
                    if n in widgets:
                        order.append(widgets[n])
                    else:
                        print(f"aviso: {cls}: {arg} no es una opción conocida", file=sys.stderr)
                pos = end
                continue
        added = {id(w) for w in order}
        for n, w in widgets.items():
            if id(w) not in added:
                print(f"aviso: {cls}: {n} se crea pero no se añade", file=sys.stderr)
        used_keys.add(tab)
        pages.append({"key": tab, "items": order})

    # nombres de los valores de los enums: reterraforged.gui.enum.<clase>.<valor>
    with zipfile.ZipFile(jar) as z:
        lang = {}
        all_lang = {code: json.loads(z.read(f"assets/reterraforged/lang/{f}.json")) for code, f in LANGS.items()}
    enum_prefix = "reterraforged.gui.enum."
    for code, d in all_lang.items():
        lang[code] = {k: v for k, v in d.items() if k in used_keys or k.startswith(enum_prefix)
                      or k.startswith("reterraforged.gui.preset.") or k in ("reterraforged.gui.button.true", "reterraforged.gui.button.false")}
    n = sum(len(p["items"]) for p in pages)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps({"pages": pages, "enums": sorted(enums), "lang": lang}, ensure_ascii=False, separators=(",", ":")))
    print(f"{len(pages)} páginas, {n} filas, {len(enums)} enums → {out}")


if __name__ == "__main__":
    main()
