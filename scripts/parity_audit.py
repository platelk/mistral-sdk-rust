#!/usr/bin/env python3
"""Deterministic route/method/param parity audit.

Extracts every (HTTP method, path, path params, query params) from
``mistralai/client-python`` (``src/mistralai/client`` + ``src/mistralai/extra``)
and diffs it against the Rust crates of ``mistral-sdk-rust``
(``crates/*/src``: ``RawRequest::*`` call sites resolved through ``const``
path values, ``let path = format!(...)`` locals and ``fn xxx_path(...)``
helpers, with ``.query("name", ...)`` params scoped to the enclosing fn).

Pure stdlib, no network, deterministic output. Exit code 1 when the Rust
side is missing a ``client/`` route or serves it with the wrong HTTP method
(``--strict`` also fails on query-param drift); exit 0 otherwise.
``extra/`` Python routes are reported separately as the W3-2..W3-5 backlog.

Every def is captured, including defs WITHOUT a ``->`` return annotation
(balanced-paren signature scan; the previous regex required ``->`` and hid
unannotated defs' routes from the gate). Routes deliberately not implemented
are recorded in ``HELD_ROUTES`` with their owner-ruling reference: they are
reported in a dedicated "Held" section and excluded from the gate count only
because the hold is explicit (a held route that gets implemented surfaces as
a stale hold entry).

Usage:
    python3 scripts/parity_audit.py [--rust-root .] [--py-root ../client-python]
        [--json out.json] [--md out.md] [--strict]
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

RUST_VERB_MAP = {
    "get": "GET",
    "post": "POST",
    "post_json": "POST",
    "post_multipart": "POST",
    "put": "PUT",
    "put_json": "PUT",
    "patch": "PATCH",
    "patch_json": "PATCH",
    "delete": "DELETE",
}

# Python endpoint kwargs that are transport plumbing, not query params.
PY_NON_QUERY_KWARGS = {
    "self", "request", "retries", "server_url", "timeout_ms", "http_headers",
    "base_url", "url_variables", "server", "options", "security", "response_data",
    # v3.9+ defs take the JSON body as an explicit kwarg; not a query param.
    "request_body", "additional_properties",
}

# Routes deliberately NOT implemented in Rust, each held by an explicit
# owner-level ruling (one-way doors). A held route is never silently dropped:
# it is reported in its own "Held" section of the report with its status,
# ruling reference and reason, and it is excluded from the missing-route gate
# count only because the hold is recorded here. If a held route ever gets
# implemented, the entry shows up as a stale hold and must be removed.
HELD_ROUTES: dict[tuple[str, str], dict] = {
    ("POST", "/v1/api-keys/self-revoke"): {
        "status": "held_owner_t2",
        "ref": "plan seq 90079",
        "reason": "Owner T2 one-way door: irreversible server-side caller API-key revocation with zero internal consumer demand; requires Kevin's explicit Owner sign-off. CoS hold: answer:w10-7-self-revoke-ruling (plan seq 94511); queued in Kevin's Owner T2 decision batch. Do not implement without that ruling.",
    },
}


def norm_path(raw: str) -> tuple[str, bool]:
    """Normalize a route template: drop any `#fragment` (``#stream`` marks SSE),
    fold ``{x}`` placeholders to ``{}``."""
    stream = "#stream" in raw
    raw = raw.split("#", 1)[0]
    return re.sub(r"\{[^}]*\}", "{}", raw), stream


def path_params(path: str) -> list[str]:
    return re.findall(r"\{([^}]*)\}", path)


# --------------------------------------------------------------------------
# client-python extraction
# --------------------------------------------------------------------------

# Def heads are located by regex, then the signature is captured with a
# balanced-paren scan (defaults may contain calls, lambdas or strings with
# parens). Defs WITHOUT a `->` return annotation are captured too: the old
# DEF_RE required `\)\s*->` and silently skipped every unannotated def, which
# hid their routes from the missing-route gate (false-green `missing=0`;
# w10-7 blind-spot fix, plan seq 94510).
DEF_HEAD_RE = re.compile(r"\n(?:    |)(?:async )?def (\w+)\(")
BUILD_RE = re.compile(r"_build_request\(")
METHOD_RE = re.compile(r'method="([A-Z]+)"')
PATH_RE = re.compile(r'path="([^"]+)"')
OP_RE = re.compile(r'operation_id="([^"]+)"')
VERB_CALL_RE = re.compile(r'\b(?:self|client)\._(get|post|delete|patch|put)\(\s*"(/v[^"]*)"')
KWARG_RE = re.compile(r"^\s+(\w+):", re.M)
PY_KEYWORDS = set(__import__("keyword").kwlist)


def _py_def_blocks(text: str):
    """Yield (name, signature, body) for every def in a Python file.

    The signature ends at the balanced closing paren of the parameter list;
    the body starts right after it (an optional `-> ...` annotation and the
    def colon are part of the body text, which is only scanned for request
    builders, so this is harmless and matches the historical behavior).
    """
    matches = list(DEF_HEAD_RE.finditer(text))
    for i, m in enumerate(matches):
        depth = 1
        j = m.end()
        quote = ""
        while j < len(text) and depth > 0:
            ch = text[j]
            if quote:
                if ch == "\\":
                    j += 2
                    continue
                if ch == quote:
                    quote = ""
            elif ch in "\"'":
                quote = ch
            elif ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
            j += 1
        sig = text[m.end():j - 1]
        end = matches[i + 1].start() if i + 1 < len(matches) else len(text)
        yield m.group(1), sig, text[j:end]


# v3.9+ request models: `class XxxRequest(BaseModel):` fields may carry
# `FieldMetadata(query=/path=/request=)` and `pydantic.Field(alias="...")`;
# the alias (else the field name) is the true wire name. Defs build them via
# `request = models.XxxRequest(...)`, so the model — not the def kwargs — is
# the source of truth for query params (w10-10 drift-precision, plan seq
# 94889: the kwarg heuristic counted body/plumbing kwargs as query params and
# used Python kwarg names instead of wire names). Models whose fields carry
# no FieldMetadata at all (plain body models like CreateTrigger) are still
# recorded with empty sets so their defs do NOT fall back to the noisy
# kwarg heuristic.
#
# w10-11 tooling precision (plan seq 94941): the class regex tolerates
# multi-line base lists (`class X(\n    BaseModel\n):` — 41 op models in
# v3.9.0 hid from the model map, so their defs fell back to the kwarg
# heuristic) and the request regex tolerates parenthesized builds
# (`request = (models.X(...))` — 40 call sites).
MODEL_CLASS_RE = re.compile(r"^class (\w+)\(\s*BaseModel\b[^)]*\):", re.M)
MODEL_FIELD_RE = re.compile(r"^    (\w+): Annotated\[", re.M)
MODEL_ALIAS_RE = re.compile(r"pydantic\.Field\(\s*alias=[\"']([^\"']+)[\"']")
MODEL_KIND_RE = re.compile(r"FieldMetadata\(\s*(query|path|request)\s*=")
REQUEST_MODEL_RE = re.compile(r"\brequest\s*=\s*\(?\s*models\.(\w+)\s*\(")


def _py_request_models(py_root: Path) -> dict[str, dict[str, set[str]]]:
    """Map request-model class name -> {"query"/"path"/"request": wire names}."""
    models: dict[str, dict[str, set[str]]] = {}
    query_field_types: dict[str, list[tuple[str, str]]] = {}
    files: list[Path] = []
    for root in (py_root / "src/mistralai/client/models",
                 py_root / "src/mistralai/extra/models"):
        if root.is_dir():
            files.extend(sorted(root.rglob("*.py")))
    for f in files:
        if f.name == "__init__.py":
            continue
        text = f.read_text(encoding="utf-8")
        classes = list(MODEL_CLASS_RE.finditer(text))
        for i, cm in enumerate(classes):
            end = classes[i + 1].start() if i + 1 < len(classes) else len(text)
            block = text[cm.end():end]
            fields: dict[str, set[str]] = {"query": set(), "path": set(), "request": set()}
            for fm in MODEL_FIELD_RE.finditer(block):
                # balanced-bracket scan over the Annotated[...] field metadata
                depth = 1
                j = fm.end()
                quote = ""
                while j < len(block) and depth > 0:
                    ch = block[j]
                    if quote:
                        if ch == "\\":
                            j += 2
                            continue
                        if ch == quote:
                            quote = ""
                    elif ch in "\"'":
                        quote = ch
                    elif ch == "[":
                        depth += 1
                    elif ch == "]":
                        depth -= 1
                    j += 1
                ftext = block[fm.end():j - 1]
                am = MODEL_ALIAS_RE.search(ftext)
                wire = am.group(1) if am else fm.group(1)
                km = MODEL_KIND_RE.search(ftext)
                if km:
                    fields[km.group(1)].add(wire)
                    if km.group(1) == "query":
                        # w10-12 (plan seq 95385): remember the type text so
                        # nested-model query fields can be flattened to their
                        # inner wire names in a second pass (files scan in
                        # sorted order, so the nested model may be defined
                        # after the request model that references it).
                        query_field_types.setdefault(cm.group(1), []).append((wire, ftext))
            models[cm.group(1)] = fields
    _flatten_nested_query_models(models, query_field_types)
    return models


def _flatten_nested_query_models(
    models: dict[str, dict[str, set[str]]],
    query_field_types: dict[str, list[tuple[str, str]]],
) -> None:
    """Flatten nested-model query fields to their inner wire names (w10-12,
    plan seq 95385).

    The Python serializer flattens a nested model given as a query param:
    ``utils/forms.py::_populate_form``'s BaseModel branch (explode=True) sends
    each set inner field as a TOP-LEVEL param named by the inner field's wire
    name — verified against client-python @ b53a00c8:
    ``ConnectorListV1Request(query_filters=ConnectorsQueryFilters(
    supports_mcp=True))`` serializes to ``supports_mcp=true``, never
    ``query_filters=...``. The outer field name is therefore not a wire name
    and attributing it created a phantom python_only drift row
    (GET /v1/connectors). Replace the outer wire name with the referenced
    model's query wire names, resolved as a fixpoint (nested models may
    themselves nest; the iteration cap and the already-flattened check bound
    cycles). Fields whose type references no model with query params —
    scalars, enums, aliases, body-only models — keep their outer name.
    """
    for _ in range(8):
        changed = False
        for name, field_types in query_field_types.items():
            minfo = models.get(name)
            if minfo is None:
                continue
            for wire, ftext in field_types:
                if wire not in minfo["query"]:
                    continue  # already flattened in an earlier pass
                head = ftext.split("FieldMetadata", 1)[0]
                for ref in MODEL_REF_RE.findall(head):
                    inner = models.get(ref)
                    if inner is None or ref == name or not inner["query"]:
                        continue
                    new = (minfo["query"] - {wire}) | set(inner["query"])
                    if new != minfo["query"]:
                        minfo["query"] = new
                        changed = True
        if not changed:
            break


def extract_python(py_root: Path) -> dict:
    """Return {(method, path): route-info} for the Python SDK."""
    routes: dict[tuple[str, str], dict] = {}
    request_models = _py_request_models(py_root)
    roots = [py_root / "src/mistralai/client", py_root / "src/mistralai/extra"]
    files: list[Path] = []
    for root in roots:
        if root.is_dir():
            files.extend(sorted(root.rglob("*.py")))
    for f in files:
        if f.name == "__init__.py":
            continue
        text = f.read_text(encoding="utf-8")
        rel = str(f.relative_to(py_root))
        scope = "extra" if "/extra/" in rel else "client"
        for name, sig, body in _py_def_blocks(text):
            kwargs = (set(KWARG_RE.findall(sig)) - PY_NON_QUERY_KWARGS) - PY_KEYWORDS
            # When the def builds a known request model, the model's
            # FieldMetadata(query=...) wire names are the query params; the
            # def-kwarg heuristic is only the fallback for defs that build no
            # known model (older hand-written endpoints).
            model_query: set[str] = set()
            model_matched = False
            for rm in REQUEST_MODEL_RE.finditer(body):
                minfo = request_models.get(rm.group(1))
                if minfo is not None:
                    model_matched = True
                    model_query |= minfo["query"]

            def qparams_for(params: list[str]) -> list[str]:
                if model_matched:
                    return sorted(model_query)
                return sorted(k.rstrip("_") for k in kwargs if k not in params)
            for bm in BUILD_RE.finditer(body):
                block = body[bm.start(): bm.start() + 800]
                mm, pp = METHOD_RE.search(block), PATH_RE.search(block)
                if not (mm and pp):
                    continue
                op = OP_RE.search(block)
                path, stream = norm_path(pp.group(1))
                params = path_params(pp.group(1).split("#", 1)[0])
                qparams = qparams_for(params)
                key = (mm.group(1), path)
                routes.setdefault(key, {
                    "method": mm.group(1), "path": path, "stream": stream,
                    "query": qparams, "path_params": params, "scope": scope,
                    "operations": [], "files": [],
                })
                info = routes[key]
                if op and op.group(1) not in info["operations"]:
                    info["operations"].append(op.group(1))
                if f"{rel}::{name}" not in info["files"]:
                    info["files"].append(f"{rel}::{name}")
            for vm in VERB_CALL_RE.finditer(body):
                verb = {"get": "GET", "post": "POST", "delete": "DELETE",
                        "patch": "PATCH", "put": "PUT"}[vm.group(1)]
                path, stream = norm_path(vm.group(2))
                params = path_params(vm.group(2).split("#", 1)[0])
                qparams = qparams_for(params)
                key = (verb, path)
                routes.setdefault(key, {
                    "method": verb, "path": path, "stream": stream,
                    "query": qparams, "path_params": params, "scope": scope,
                    "operations": [], "files": [],
                })
                if f"{rel}::{name}" not in routes[key]["files"]:
                    routes[key]["files"].append(f"{rel}::{name}")
    return routes


# --------------------------------------------------------------------------
# Rust extraction
# --------------------------------------------------------------------------

CONST_RE = re.compile(r'const (\w+): &str = "(/v[^"]*)";')
RAW_RE = re.compile(r"RawRequest::(\w+)\(")
RAW_STRUCT_HEAD_RE = re.compile(r"RawRequest\s*\{")
STRUCT_METHOD_RE = re.compile(r"method:\s*(?:reqwest::)?Method::(\w+)")
STRUCT_PATH_RE = re.compile(r"path:\s*(format!\(\s*\"((?:[^\"\\]|\\.)*)\"[^)]*\)|\"(/v[^\"]*)\"|(\w+))")
STRUCT_PATH_SHORTHAND_RE = re.compile(r"^\s*path\s*,", re.M)
STRUCT_QUERY_RE = re.compile(r'query:\s*vec!\[(.*?)\]', re.S)


def _scan_struct_block(text: str, open_pos: int) -> str:
    """Return the struct-literal body after `RawRequest {`, balancing braces and
    skipping string literals (format! templates contain `{}`)."""
    depth = 1
    i = open_pos
    in_str = False
    while i < len(text) and depth > 0:
        ch = text[i]
        if in_str:
            if ch == "\\":
                i += 2
                continue
            if ch == '"':
                in_str = False
        elif ch == '"':
            in_str = True
        elif ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                return text[open_pos:i]
        i += 1
    return text[open_pos:i]
QUERY_RE = re.compile(r'\.query\(\s*"([^"]+)"')
# w10-12 tooling precision (plan seq 95385, ruling answer:w10-12-query-param-
# drift-residue): map-typed query params were sent as bracket pairs via
# `request.query(format!("base[{key}]"), ..)` — the key is built with
# `format!`, so QUERY_RE (string literal only) cannot see them and the route
# looked like it sent no such param at all. Attribute the bracket family's
# BASE name, which is the static wire family the Python side attributes for
# the same dict-typed request-model field. The two sites that used this form
# (batch list `metadata[{key}]`, workflow event stream
# `metadata_filters[{key}]`) moved to the explode form below in w10-12
# (Owner T2 ruling Q2=A, plan seq 96162); the regex is kept so a reintroduced
# bracket site still attributes its base name instead of vanishing.
BRACKET_QUERY_RE = re.compile(r'\.query\(\s*format!\(\s*"([^"\[]+)\[')
# w10-12 Owner T2 ruling Q2=A (plan seq 96162, answer:w10-12-owner-t2-wire-
# batch): map-typed query params move to Python's top-level explode form
# (style="form", explode=True on the request-model field) — one `?key=value`
# pair per entry, the dict key becoming the param name. The key is a loop
# variable, so neither QUERY_RE nor BRACKET_QUERY_RE can see it; attribute
# the wire family from the loop head `for (key, value) in <family> {` when
# the same fn window passes that key variable to `.query(key, ..)`. Explode
# sites bind the map to a local named after the wire family (batch list
# `metadata`, workflow event stream `metadata_filters`); single-binding
# loops (`for tag in tags`) never match, so repeated-param loops cannot
# misfire.
EXPLODE_LOOP_RE = re.compile(r"for \(\s*(\w+)\s*,\s*\w+\s*\)\s*in\s+(\w+)\s*\{")


def _explode_q(window: str) -> set[str]:
    """Wire families of explode-form map params inside one fn window."""
    out: set[str] = set()
    for m in EXPLODE_LOOP_RE.finditer(window):
        key_var, family = m.group(1), m.group(2)
        if re.search(r"\.query\(\s*" + re.escape(key_var) + r"\s*,", window):
            out.add(family)
    return out
# Capitalized type references inside a field's Annotated type expression
# (w10-12 nested-query-model flattening, see _flatten_nested_query_models).
MODEL_REF_RE = re.compile(r"\b([A-Z][A-Za-z0-9_]*)\b")
LET_RE = re.compile(r'let (?:mut )?(\w+) = (format!\(\s*"((?:[^"\\]|\\.)*)"[^;]*|"(/v[^"]*)"|((?:Self::)?\w+(?:\.\w+)*\([^;]*\)|\w+))\??\s*[;,)]', re.S)
METHOD_OVERRIDE_RE = re.compile(r"(\w+)\.method\s*=\s*(?:reqwest::)?Method::(\w+)")
FN_RE = re.compile(r"\n\s*(?:pub(?:\([^)]*\))? )?(?:async )?fn (\w+)[^((]*\(([^)]*)\)")
FMT_RE = re.compile(r'format!\(\s*"((?:[^"\\]|\\.)*)"')


def _fold(lit: str, consts: dict[str, str], locals_: dict[str, str]) -> str:
    """Substitute {CONST}/{local} placeholders; remaining {..} become {}."""
    def sub(m: re.Match) -> str:
        name = m.group(1)
        if name in consts:
            return consts[name]
        if name in locals_:
            return locals_[name]
        return "{}"
    return re.sub(r"\{(\w+)\}", sub, lit)


def _resolve_rust_path(arg: str, consts: dict, locals_: dict, helpers: dict) -> str | None:
    arg = arg.strip().lstrip("&").strip().rstrip("?").strip()
    fm = re.match(r'format!\(\s*"((?:[^"\\]|\\.)*)"\s*(?:,(.*))?\)?\s*$', arg, re.S)
    if fm:
        lit = fm.group(1)
        # positional `{}` placeholders consume the format args in order
        args = _split_args(fm.group(2)) if fm.group(2) else []
        ai = 0
        def sub_pos(m: re.Match) -> str:
            nonlocal ai
            if ai < len(args):
                a = args[ai]
                ai += 1
                r = _resolve_rust_path(a, consts, locals_, helpers)
                if r is not None:
                    return r
            return "{}"
        lit = re.sub(r"\{\}", sub_pos, lit)
        return _fold(lit, consts, locals_)
    if arg.startswith('"'):
        m = re.match(r'"(/v[^"]*)"', arg)
        return m.group(1) if m else None
    cm = re.fullmatch(r"(?:Self::)?(\w+)\((.*)\)", arg, re.S)
    if cm and cm.group(1) in helpers:
        params, lit, hconsts = helpers[cm.group(1)]
        call_args = [a.strip() for a in _split_args(cm.group(2))]
        binding = {}
        for i, p in enumerate(params):
            if i < len(call_args):
                ca = call_args[i].rstrip("?").strip().lstrip("&").strip()
                sm = re.fullmatch(r'"([^"]*)"', ca)
                if sm:
                    binding[p] = sm.group(1)
                else:
                    fm2 = re.match(r'format!\(\s*"((?:[^"\\]|\\.)*)"', ca)
                    if fm2:
                        binding[p] = _fold(fm2.group(1), hconsts, {})
                    else:
                        binding[p] = "{}"
        def sub(m: re.Match) -> str:
            name = m.group(1)
            if name in binding:
                return binding[name]
            if name in hconsts:
                return hconsts[name]
            if name in consts:
                return consts[name]
            if name in locals_:
                return locals_[name]
            return "{}"
        return re.sub(r"\{(\w+)\}", sub, lit)
    tm = re.fullmatch(r"(\w+)\.(?:to_owned|to_string|as_str|clone)\(\)", arg)
    if tm:
        arg = tm.group(1)
    if re.fullmatch(r"\w+", arg):
        return locals_.get(arg) or consts.get(arg)
    return None


def _split_args(s: str) -> list[str]:
    out, depth, cur = [], 0, []
    for ch in s:
        if ch in "([":
            depth += 1
        elif ch in ")]":
            depth -= 1
        if ch == "," and depth == 0:
            out.append("".join(cur))
            cur = []
        else:
            cur.append(ch)
    if cur:
        out.append("".join(cur))
    return out


def _sanitize_rust_comments(text: str) -> str:
    """Blank out Rust comments char-for-char (newlines and length preserved).

    Doc comments (``///``, ``//!``) previously scanned as call sites: a doc
    example's ``RawRequest::get("/v1/models")`` won first-wins route
    registration and hid the real call sites' query params (w10-11 tooling
    precision, plan seq 94941). Comment characters are replaced by spaces so
    every position in the result maps 1:1 to the original text; string,
    char and raw-string literals are copied through untouched so path
    literals and ``//``-containing URLs still parse. Handles nested block
    comments and raw strings with inner quotes (``r#"{"a":1}"#``).
    """
    out = list(text)
    i, n = 0, len(text)
    state = "normal"  # normal | line | block | str | char | raw
    block_depth = 0
    raw_hashes = 0
    while i < n:
        ch = text[i]
        if state == "line":
            if ch == "\n":
                state = "normal"
            else:
                out[i] = " "
            i += 1
        elif state == "block":
            if ch == "/" and i + 1 < n and text[i + 1] == "*":
                out[i] = out[i + 1] = " "
                block_depth += 1
                i += 2
            elif ch == "*" and i + 1 < n and text[i + 1] == "/":
                out[i] = out[i + 1] = " "
                block_depth -= 1
                i += 2
                if block_depth == 0:
                    state = "normal"
            else:
                if ch != "\n":
                    out[i] = " "
                i += 1
        elif state == "str":
            if ch == "\\":
                i += 2
            elif ch == '"':
                state = "normal"
                i += 1
            else:
                i += 1
        elif state == "char":
            if ch == "\\":
                i += 2
            elif ch == "'":
                state = "normal"
                i += 1
            else:
                i += 1
        elif state == "raw":
            if ch == '"':
                j, k = i + 1, 0
                while k < raw_hashes and j < n and text[j] == "#":
                    j += 1
                    k += 1
                if k == raw_hashes:
                    state = "normal"
                    i = j
                else:
                    i += 1
            else:
                i += 1
        else:  # normal
            nxt = text[i + 1] if i + 1 < n else ""
            if ch == "/" and nxt == "/":
                out[i] = out[i + 1] = " "
                state = "line"
                i += 2
            elif ch == "/" and nxt == "*":
                out[i] = out[i + 1] = " "
                state = "block"
                block_depth = 1
                i += 2
            elif ch == '"':
                state = "str"
                i += 1
            elif ch == "'":
                # char literal ('x', '\\n') vs lifetime/label ('a): only the
                # former enters char state, so lifetimes never swallow code.
                if nxt == "\\" or (i + 2 < n and text[i + 2] == "'"):
                    state = "char"
                i += 1
            elif ch == "r" or (ch == "b" and nxt == "r"):
                m = re.match(r"b?r(#*)\"", text[i:])
                prev = text[i - 1] if i > 0 else ""
                if m and not (prev.isalnum() or prev == "_"):
                    raw_hashes = len(m.group(1))
                    state = "raw"
                    i += m.end()
                else:
                    i += 1
            else:
                i += 1
    return "".join(out)


def _crate_helpers(rust_root: Path) -> dict:
    """Map helper fn name -> (params, format literal, consts of its file), per crate."""
    helpers: dict[str, tuple[list[str], str, dict]] = {}
    files = sorted(rust_root.glob("crates/*/src/**/*.rs"))
    for f in files:
        text = _sanitize_rust_comments(f.read_text(encoding="utf-8"))
        consts = dict(CONST_RE.findall(text))
        for m in FN_RE.finditer(text):
            name, params = m.group(1), m.group(2)
            if name in helpers:
                continue
            nxt = FN_RE.search(text, m.end())
            body = text[m.end(): nxt.start() if nxt else len(text)]
            fmt = FMT_RE.search(body)
            if fmt:
                helpers[name] = (
                    [p.strip().split(":")[0].strip() for p in params.split(",") if p.strip()],
                    fmt.group(1), consts,
                )
    return helpers


def extract_rust(rust_root: Path) -> tuple[dict, list[str]]:
    """Return ({(method, path): route-info}, unresolved call sites)."""
    routes: dict[tuple[str, str], dict] = {}
    unresolved: list[str] = []
    helpers = _crate_helpers(rust_root)
    for f in sorted(rust_root.glob("crates/*/src/**/*.rs")):
        text = _sanitize_rust_comments(f.read_text(encoding="utf-8"))
        consts = dict(CONST_RE.findall(text))
        # position-aware locals: let x = format!("...") / "..." / helper(...) / CONST
        lets: list[tuple[int, str, str]] = []
        for m in LET_RE.finditer(text):
            if m.group(3) is not None:
                resolved = _resolve_rust_path(m.group(2), consts, {}, helpers)
                lets.append((m.start(), m.group(1), resolved if resolved is not None else _fold(m.group(3), consts, {})))
            elif m.group(4) is not None:
                lets.append((m.start(), m.group(1), m.group(4)))
            else:
                rhs = m.group(5)
                resolved = _resolve_rust_path(rhs, consts, {}, helpers)
                if resolved is not None:
                    lets.append((m.start(), m.group(1), resolved))
                elif rhs in consts:
                    lets.append((m.start(), m.group(1), consts[rhs]))
        # fn boundaries for query-param scoping + method overrides
        fn_starts = [m.start() for m in FN_RE.finditer(text)] + [len(text)]
        rel = str(f.relative_to(rust_root))

        def fn_window(pos: int) -> tuple[int, int]:
            before = [s for s in fn_starts if s <= pos]
            after = [s for s in fn_starts if s > pos]
            return (max(before) if before else 0), (min(after) if after else len(text))

        # Query-param attribution beyond the enclosing fn window (w10-10
        # drift-precision, plan seq 94889). Two verified shapes hide query
        # params from plain fn-window scoping:
        #   (a) wrapping helper calls: `list_query(RawRequest::get(PATH), ..)`
        #       — the RawRequest site sits INSIDE the helper call's parens
        #       while the helper's own `.query("name", ..)` calls live in the
        #       helper's window;
        #   (b) literal-key helper calls: `nullable_query(request, "page_start", ..)`
        #       — the key is a string-literal argument, not a `.query("..")` call.
        # Attribution is deliberately ONE level (no transitive closure) and
        # call matches are guarded against `.method(` calls and `fn name(`
        # signatures, which previously leaked unrelated names into routes.
        fn_matches = list(FN_RE.finditer(text))
        fn_spans: list[tuple[str, int, int]] = []
        for i, fm in enumerate(fn_matches):
            fend = fn_matches[i + 1].start() if i + 1 < len(fn_matches) else len(text)
            fn_spans.append((fm.group(1), fm.start(), fend))
        direct_q = [set(QUERY_RE.findall(text[fs:fe]))
                    | set(BRACKET_QUERY_RE.findall(text[fs:fe]))
                    | _explode_q(text[fs:fe])
                    for _, fs, fe in fn_spans]
        query_helper_idx = {i for i, (_, fs, fe) in enumerate(fn_spans)
                            if ".query(" in text[fs:fe]}
        # A literal 2nd argument only means "query key" when the callee's 2nd
        # parameter is actually named `key` (nullable_query(request, key, ..));
        # helpers like encode_segment(value, "field_name") pass error-message
        # field names, not query keys.
        key_param_names: set[str] = set()
        for j, (_n, _fs, _fe) in enumerate(fn_spans):
            if j not in query_helper_idx:
                continue
            params = fn_matches[j].group(2)
            parts = [x.strip() for x in params.split(",")]
            if len(parts) >= 2:
                pname = parts[1].split(":")[0].strip()
                if pname == "key":
                    key_param_names.add(fn_spans[j][0])
        CALL_HEAD_RE = re.compile(r"(?<![.\w])(?<!fn )(\w+)\s*\(")
        fn_idx_by_name: dict[str, int] = {}
        for i, (name, _fs, _fe) in enumerate(fn_spans):
            fn_idx_by_name.setdefault(name, i)
        query_helper_names = {fn_spans[i][0] for i in query_helper_idx}

        def _paren_end(start: int) -> int:
            """Absolute index just past the `)` closing the `(` at start."""
            depth = 0
            i = start
            in_str = False
            while i < len(text):
                ch = text[i]
                if in_str:
                    if ch == "\\":
                        i += 2
                        continue
                    if ch == '"':
                        in_str = False
                elif ch == '"':
                    in_str = True
                elif ch == "(":
                    depth += 1
                elif ch == ")":
                    depth -= 1
                    if depth == 0:
                        return i + 1
                i += 1
            return len(text)

        # per span: literal keys passed to query-helper fns + wrapping calls
        # + sequential helper calls (w10-11, plan seq 94941)
        literal_q: list[set[str]] = []
        wrap_calls: list[list[tuple[int, int, str]]] = []
        seq_calls: list[list[tuple[int, int, int, str]]] = []
        for i, (_fname, fs, fe) in enumerate(fn_spans):
            window = text[fs:fe]
            lits: set[str] = set()
            wraps: list[tuple[int, int, str]] = []
            seqs: list[tuple[int, int, int, str]] = []
            for cm in CALL_HEAD_RE.finditer(window):
                callee = cm.group(1)
                abs_open = fs + cm.end() - 1
                abs_end = _paren_end(abs_open)
                wraps.append((fs + cm.start(), abs_end, callee))
                if callee in query_helper_names and callee != fn_spans[i][0]:
                    seqs.append((fs + cm.start(), abs_open, abs_end, callee))
                if callee in key_param_names and callee != fn_spans[i][0]:
                    argm = re.match(r'\s*[^,()]+?,\s*"([^"]+)"', window[cm.end():])
                    if argm:
                        lits.add(argm.group(1))
            literal_q.append(lits)
            wrap_calls.append(wraps)
            seq_calls.append(seqs)

        def qparams_at(pos: int) -> list[str]:
            for i, (_fname, fs, fe) in enumerate(fn_spans):
                if fs <= pos < fe:
                    names = set(direct_q[i]) | set(literal_q[i])
                    for cs, ce, callee in wrap_calls[i]:
                        if cs < pos < ce:
                            for j, (oname, _, _) in enumerate(fn_spans):
                                if oname == callee:
                                    names |= direct_q[j] | literal_q[j]
                    # (c) sequential helper reassignment (w10-11, plan seq
                    # 94941): `let mut request = RawRequest::get(..)` followed
                    # by `request = add_page_query(request, ..)` — the
                    # RawRequest site sits BEFORE the helper call, so the
                    # wrapping-call rule cannot see it. One level only: when
                    # the site's result is bound to a local V and a later call
                    # in the same fn passes V as first argument to a
                    # query-helper fn, union that helper's query keys.
                    vm = re.search(r"([A-Za-z_]\w*)\s*=\s*$",
                                   text[max(0, pos - 120):pos])
                    if vm:
                        var = vm.group(1)
                        for cs, abs_open, abs_end, callee in seq_calls[i]:
                            if cs <= pos:
                                continue
                            first = text[abs_open + 1:abs_end]
                            if re.match(r"\s*" + re.escape(var) + r"\s*[,)]", first):
                                j = fn_idx_by_name.get(callee)
                                if j is not None:
                                    names |= direct_q[j] | literal_q[j]
                    return sorted(names)
            start, end = fn_window(pos)
            return sorted(set(QUERY_RE.findall(text[start:end]))
                          | set(BRACKET_QUERY_RE.findall(text[start:end]))
                          | _explode_q(text[start:end]))

        def locals_at(pos: int) -> dict[str, str]:
            out: dict[str, str] = {}
            for lpos, name, val in lets:
                if lpos < pos:
                    out[name] = val
            return out

        def add_route(method: str, raw_path: str | None, pos: int, qparams: list[str], label: str) -> None:
            line = text.count("\n", 0, pos) + 1
            if raw_path is None:
                unresolved.append(f"{rel}:{line}: {label}")
                return
            path, _stream = norm_path(raw_path)
            # method override: `request.method = reqwest::Method::PATCH`
            start, end = fn_window(pos)
            for om in METHOD_OVERRIDE_RE.finditer(text[start:end]):
                if om.start() + start > pos:
                    method = om.group(2).upper()
            key = (method, path)
            routes.setdefault(key, {
                "method": method, "path": path, "stream": False,
                "query": qparams, "path_params": path_params(raw_path),
                "scope": "rust", "operations": [], "files": [],
            })
            # w10-11 (plan seq 94941): union query keys across ALL call sites
            # of the route instead of first-wins — a plain `list` site (or a
            # doc example, pre-sanitizer) must not hide a `list_with` site's
            # params.
            routes[key]["query"] = sorted(set(routes[key]["query"]) | set(qparams))
            if f"{rel}:{line}" not in routes[key]["files"]:
                routes[key]["files"].append(f"{rel}:{line}")

        for m in RAW_RE.finditer(text):
            verb = m.group(1)
            if verb not in RUST_VERB_MAP:
                continue
            rest = text[m.end(): m.end() + 500]
            depth = 0
            arg_chars = []
            for ch in rest:
                if ch in "([":
                    depth += 1
                elif ch in ")]":
                    if depth == 0:
                        break
                    depth -= 1
                elif ch == "," and depth == 0:
                    break
                arg_chars.append(ch)
            raw_path = _resolve_rust_path("".join(arg_chars), consts, locals_at(m.start()), helpers)
            qparams = qparams_at(m.start())
            add_route(RUST_VERB_MAP[verb], raw_path, m.start(), qparams, f"RawRequest::{verb}")
        for m in RAW_STRUCT_HEAD_RE.finditer(text):
            block = _scan_struct_block(text, m.end())
            mm = STRUCT_METHOD_RE.search(block)
            pp = STRUCT_PATH_RE.search(block)
            if not mm:
                continue
            method = mm.group(1).upper()
            if pp and pp.group(2) is not None:
                raw_path = _fold(pp.group(2), consts, locals_at(m.start()))
            elif pp and pp.group(3) is not None:
                raw_path = pp.group(3)
            elif pp:
                raw_path = _resolve_rust_path(pp.group(4), consts, locals_at(m.start()), helpers)
            elif STRUCT_PATH_SHORTHAND_RE.search(block):
                raw_path = locals_at(m.start()).get("path")
            else:
                raw_path = None
            qparams = []
            qm = STRUCT_QUERY_RE.search(block)
            if qm:
                qparams = sorted(set(re.findall(r'\(\s*"([^"]+)"', qm.group(1))))
            qparams = sorted(set(qparams) | set(qparams_at(m.start())))
            add_route(method, raw_path, m.start(), qparams, "RawRequest{...}")
    return routes, unresolved


# --------------------------------------------------------------------------
# diff + report
# --------------------------------------------------------------------------

def _path_regex(path: str) -> re.Pattern:
    """A normalized path template matches another when `{}` segments align as
    single path segments (Rust dynamic scope vars also normalize to `{}`)."""
    parts = path.split("{}")
    return re.compile("^" + "[^/]+".join(re.escape(p) for p in parts) + "$")


def _path_match(rust_path: str, py_path: str) -> bool:
    """Wildcard match: each `{}` (Rust dynamic segment or Python path param)
    matches one path segment. Exact normalized-path equality is the strict
    case; the wildcard covers Rust dynamic scope segments (`{scope}` vs
    `user`/`organization`/`workspace`)."""
    return bool(_path_regex(rust_path).fullmatch(py_path))


def diff(py_routes: dict, rs_routes: dict) -> dict:
    missing_client, missing_extra = [], []
    extra = []
    method_mismatch = []
    query_drift = []
    rs_list = [(m, p, info) for (m, p), info in rs_routes.items()]
    py_list = [(m, p, info) for (m, p), info in py_routes.items()]
    for key, info in sorted(py_routes.items()):
        # exact normalized-path match wins; wildcard (dynamic scope segments)
        # is only a fallback when no rust route has the exact same path
        exact_path = [(m, p, ri) for (m, p, ri) in rs_list if p == key[1]]
        same_method = ([t for t in exact_path if t[0] == key[0]]
                       or [(m, p, ri) for (m, p, ri) in rs_list
                           if m == key[0] and _path_match(p, key[1])])
        any_method = [(m, p, ri) for (m, p, ri) in rs_list
                      if _path_match(p, key[1])]
        entry = {"method": key[0], "path": key[1], "stream": info["stream"],
                 "query": info["query"], "operations": info["operations"],
                 "files": info["files"]}
        if not same_method:
            if any_method:
                method_mismatch.append({
                    "path": key[1], "python": key[0], "rust": sorted({m for m, _, _ in any_method}),
                    "operations": info["operations"], "files": info["files"],
                })
            elif info["scope"] == "extra":
                missing_extra.append(entry)
            else:
                missing_client.append(entry)
        else:
            rq, pq = set(same_method[0][2]["query"]), set(info["query"])
            if rq != pq:
                query_drift.append({
                    "method": key[0], "path": key[1], "scope": info["scope"],
                    "python_only": sorted(pq - rq), "rust_only": sorted(rq - pq),
                    "files": info["files"],
                })
    for (m, p, info) in rs_list:
        if not any(_path_match(p, pk[1]) for pk in py_routes):
            extra.append({"method": m, "path": p, "files": info["files"]})
    # Partition deliberately-held routes out of the missing list: they stay
    # fully visible in the report (own section, with status/ref/reason) and
    # out of the gate count only because the hold is recorded in HELD_ROUTES.
    held, missing_client_final = [], []
    for entry in missing_client:
        hold = HELD_ROUTES.get((entry["method"], entry["path"]))
        if hold is not None:
            held.append({**entry, "status": hold["status"],
                         "ref": hold["ref"], "reason": hold["reason"]})
        else:
            missing_client_final.append(entry)
    stale_holds = [
        {"method": m, "path": p, "status": hold["status"], "ref": hold["ref"]}
        for (m, p), hold in sorted(HELD_ROUTES.items())
        if any(rm == m and _path_match(rp, p) for (rm, rp, _ri) in rs_list)
    ]
    return {
        "python_routes": len(py_routes), "rust_routes": len(rs_routes),
        "missing_in_rust_client": missing_client_final,
        "held_owner_ruling": held,
        "stale_holds": stale_holds,
        "missing_in_rust_extra_backlog": missing_extra,
        "extra_in_rust": extra,
        "method_mismatch": method_mismatch,
        "query_drift": query_drift,
    }


def render_md(rep: dict, unresolved: list[str], py_commit: str, rs_commit: str) -> str:
    lines = [
        "# Automated parity audit — client-python vs mistral-sdk-rust",
        "",
        f"- Python SDK: `mistralai/client-python` @ `{py_commit}` (`src/mistralai/client` + `src/mistralai/extra`)",
        f"- Rust SDK: `mistral-sdk-rust` @ `{rs_commit}` (`crates/*/src`)",
        f"- Python routes: **{rep['python_routes']}** (client + extra), Rust routes: **{rep['rust_routes']}**",
        f"- Missing in Rust (`client/`): **{len(rep['missing_in_rust_client'])}**, "
        f"method mismatches: **{len(rep['method_mismatch'])}**, "
        f"extra in Rust: {len(rep['extra_in_rust'])}, "
        f"query-param drift: {len(rep['query_drift'])}, "
        f"unresolved Rust call sites: {len(unresolved)}",
        f"- Held by owner ruling (recorded in `HELD_ROUTES`, reported below, not gated): "
        f"**{len(rep['held_owner_ruling'])}**"
        + (f", stale hold entries (route now implemented — remove from `HELD_ROUTES`): **{len(rep['stale_holds'])}**"
           if rep["stale_holds"] else ""),
        f"- `extra/` backlog (W3-2..W3-5 scope, not gated): {len(rep['missing_in_rust_extra_backlog'])} routes",
        "",
        "Generated deterministically by `scripts/parity_audit.py` (stdlib only, no network).",
        "",
    ]

    def section(title: str, rows: list[dict], cols: list[str]) -> None:
        lines.append(f"## {title} ({len(rows)})")
        lines.append("")
        if not rows:
            lines.append("None.")
            lines.append("")
            return
        lines.append("| " + " | ".join(cols) + " |")
        lines.append("|" + "|".join(["---"] * len(cols)) + "|")
        for r in rows:
            lines.append("| " + " | ".join(str(r.get(c, "")).replace("|", "\\|") for c in cols) + " |")
        lines.append("")

    section("Missing in Rust — client/ routes (gate: must be 0)", rep["missing_in_rust_client"],
            ["method", "path", "stream", "query", "operations", "files"])
    section("Held — owner-ruling one-way doors (recorded in HELD_ROUTES, not gated)",
            rep["held_owner_ruling"],
            ["method", "path", "status", "ref", "reason", "files"])
    if rep["stale_holds"]:
        section("Stale hold entries — route now implemented in Rust (remove from HELD_ROUTES)",
                rep["stale_holds"], ["method", "path", "status", "ref"])
    section("Method mismatch (same path, different HTTP method)", rep["method_mismatch"],
            ["path", "python", "rust", "operations", "files"])
    section("extra/ backlog — Python extra routes not yet in Rust (W3-2..W3-5)",
            rep["missing_in_rust_extra_backlog"],
            ["method", "path", "query", "files"])
    section("Extra in Rust (no Python route at that path)", rep["extra_in_rust"],
            ["method", "path", "files"])
    section("Query-param drift (same route, different query params)", rep["query_drift"],
            ["method", "path", "scope", "python_only", "rust_only", "files"])
    if unresolved:
        lines.append(f"## Unresolved Rust `RawRequest` call sites ({len(unresolved)})")
        lines.append("")
        for u in unresolved:
            lines.append(f"- `{u}`")
        lines.append("")
    return "\n".join(lines)


def git_commit(root: Path) -> str:
    try:
        return subprocess.run(
            ["git", "-C", str(root), "rev-parse", "--short", "HEAD"],
            capture_output=True, text=True, check=True,
        ).stdout.strip()
    except Exception:
        return "unknown"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--rust-root", default=".")
    ap.add_argument("--py-root", default="../client-python")
    ap.add_argument("--json")
    ap.add_argument("--md")
    ap.add_argument("--strict", action="store_true",
                    help="also fail on query-param drift")
    args = ap.parse_args()

    rust_root = Path(args.rust_root).resolve()
    py_root = Path(args.py_root).resolve()
    if not py_root.is_dir():
        print(f"error: python SDK root not found: {py_root}", file=sys.stderr)
        return 2

    py_routes = extract_python(py_root)
    rs_routes, unresolved = extract_rust(rust_root)
    rep = diff(py_routes, rs_routes)
    rep["unresolved_rust_call_sites"] = unresolved
    rep["python_commit"] = git_commit(py_root)
    rep["rust_commit"] = git_commit(rust_root)

    if args.json:
        Path(args.json).write_text(json.dumps(rep, indent=2, sort_keys=True) + "\n")
    md = render_md(rep, unresolved, rep["python_commit"], rep["rust_commit"])
    if args.md:
        Path(args.md).write_text(md + "\n")
    print(md)

    bad = len(rep["missing_in_rust_client"]) + len(rep["method_mismatch"])
    if args.strict:
        bad += len(rep["query_drift"])
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
