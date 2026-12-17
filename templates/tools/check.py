#!/usr/bin/env python3
"""Checks the sample templates: each validates against the schema, its sample
inputs and asset files exist, and every data path a template reads starts at a
key that one of its sample inputs has. Run: python3 -I tools/check.py"""
import json, re, sys, pathlib
from jsonschema import Draft202012Validator

root = pathlib.Path(__file__).resolve().parent.parent
schema = json.loads((root / "schema/template.schema.json").read_text())
Draft202012Validator.check_schema(schema)
validator = Draft202012Validator(schema)

KEYWORDS = {"true", "false", "null", "and", "or", "not"}
EXPR_KEYS = {"each", "when", "test", "value", "where", "sort_by", "key"}
STR = re.compile(r"'(?:[^'\\]|\\.)*'|\"(?:[^\"\\]|\\.)*\"")
IDENT = re.compile(r"(?<![\w.@$])([A-Za-z_]\w*)\b(?!\s*\()")
NAMED_ARG = re.compile(r"\b\w+\s*:")

def exprs(node, key=None, out=None):
    """Every expression in a template, with the loop names in scope."""
    if out is None:
        out = []
    if isinstance(node, dict):
        for k, v in node.items():
            if k in ("data", "$schema", "description", "label", "styles", "fonts", "format", "name", "locale", "timezone", "currency"):
                continue
            if isinstance(v, str):
                if (k in EXPR_KEYS and "{{" not in v) or key == "vars" or (key or "").endswith("[]"):
                    out.append(v)
                else:
                    out += re.findall(r"\{\{(.*?)\}\}", v, re.S)
            else:
                exprs(v, k, out)
    elif isinstance(node, list):
        for v in node:
            if isinstance(v, str):
                out += re.findall(r"\{\{(.*?)\}\}", v, re.S)
            else:
                exprs(v, key, out)
    return out

def loop_names(node, names):
    if isinstance(node, dict):
        if "as" in node:
            names.add(node["as"])
        for v in node.values():
            loop_names(v, names)
    elif isinstance(node, list):
        for v in node:
            loop_names(v, names)
    return names

failed = False
for tdir in sorted((root / "samples").iterdir()):
    tfile = tdir / "template.json"
    if not tfile.exists():
        continue
    t = json.loads(tfile.read_text())
    problems = [f"schema: {'/'.join(map(str, e.absolute_path))}: {e.message[:160]}" for e in validator.iter_errors(t)]
    samples = t.get("data", {}).get("samples", {})
    data_keys = set()
    for name, f in samples.items():
        p = tdir / f
        if not p.exists():
            problems.append(f"sample {name}: {f} missing")
        else:
            data_keys |= set(json.loads(p.read_text()).keys())
    # assets named in the template or the samples
    text = tfile.read_text() + "".join((tdir / f).read_text() for f in samples.values() if (tdir / f).exists())
    for a in set(re.findall(r"assets/[\w.-]+", text)):
        if not (tdir / a).exists():
            problems.append(f"asset {a} missing")
    names = loop_names(t, {"item"})
    derive_fields = {f for d in t.get("derive", {}).values() for f in d}
    for e in exprs(t):
        e = STR.sub("''", e)
        e = NAMED_ARG.sub("", e)
        for m in IDENT.finditer(e):
            word = m.group(1)
            if word in KEYWORDS or word in names or word in derive_fields:
                continue
            # filter names after a pipe
            before = e[:m.start()].rstrip()
            if before.endswith("|"):
                continue
            if word not in data_keys:
                problems.append(f"path '{word}' is not in any sample input (in: {e.strip()[:70]})")
    status = "ok" if not problems else "FAIL"
    failed |= bool(problems)
    print(f"{tdir.name}: {status}")
    for p in sorted(set(problems)):
        print("   ", p)
sys.exit(1 if failed else 0)
