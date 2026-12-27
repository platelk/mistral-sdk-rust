#!/usr/bin/env python3
"""Regression tests for scripts/parity_audit.py (w10-7, plan seq 94510).

Run from the repo root:

    python3 scripts/test_parity_audit.py

(the gates pipeline is Rust-only and `.woodpecker/gates.yaml` is frozen per
plan seq 93094, so these stdlib tests run as a lead-side gate; the command
above is the documented invocation.)

Coverage:
- the return-annotation blind spot: defs WITHOUT a `->` annotation must enter
  the route set, so the missing-route gate can never return a false-green
  `missing=0` for them. The pre-fix extraction is reproduced inline
  (`_extract_pre_fix`) and proven to miss them — in the real upstream tree the
  blind spot hid 17 route keys, including POST /v1/api-keys/self-revoke;
- signature capture with call defaults containing parens (balanced scan);
- the HELD_ROUTES owner-ruling allow-list: held routes are reported in their
  own section with status/ref/reason, excluded from the gate count only
  because the hold is explicit, and surface as stale holds once implemented;
- the real upstream tree (when the sibling checkout exists): every route the
  pre-fix audit hid is now visible, and no previously visible route is lost.
"""

from __future__ import annotations

import re
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import parity_audit as pa

REPO_ROOT = Path(__file__).resolve().parent.parent
REAL_PY_ROOT = REPO_ROOT.parent / "client-python"

# Pre-fix def regex: required a `->` return annotation, so unannotated defs
# never got their own block (their bodies were either invisible or mis-spliced
# into a preceding annotated def's block).
OLD_DEF_RE = re.compile(r"\n(?:    |)(?:async )?def (\w+)\((.*?)\)\s*->", re.S)

PY_ANNOTATED = '''\
class Widgets(BaseSDK):
    def annotated_list(
        self,
        *,
        name: Optional[str] = None,
        retries: OptionalNullable[utils.RetryConfig] = UNSET,
    ) -> Optional[models.ListResponse]:
        request = self._build_request(
            method="GET",
            path="/v1/widgets",
        )
        return request
'''

# No annotated def in this file: under the pre-fix regex none of these defs
# ever entered the route set (the api_keys.py/self_revoke blind-spot shape).
PY_UNANNOTATED = '''\
class Widgets(BaseSDK):
    def unannotated_create(
        self,
        *,
        name: Optional[str] = None,
        retries: OptionalNullable[utils.RetryConfig] = UNSET,
    ):
        request = self._build_request(
            method="POST",
            path="/v1/widgets",
        )
        return request

    async def unannotated_delete_async(
        self,
        *,
        widget_id: str,
        retries: OptionalNullable[utils.RetryConfig] = UNSET,
    ):
        request = self._build_request(
            method="DELETE",
            path="/v1/widgets/{widget_id}",
        )
        return request

    def unannotated_call_default(
        self,
        *,
        timeout_ms: Optional[int] = _default_timeout(),
    ):
        request = self._build_request(
            method="POST",
            path="/v1/widgets/{widget_id}/poke",
        )
        return request
'''

PY_SELF_REVOKE = '''\
class APIKeys(BaseSDK):
    def self_revoke(
        self,
        *,
        retries: OptionalNullable[utils.RetryConfig] = UNSET,
    ):
        request = self._build_request(
            method="POST",
            path="/v1/api-keys/self-revoke",
        )
        return request
'''

RUST_WIDGETS = '''\
const PATH: &str = "/v1/widgets";

pub async fn list(client: &Client) {
    let request = RawRequest::get(PATH);
}

pub async fn create(client: &Client) {
    let request = RawRequest::post(PATH);
}
'''

RUST_SELF_REVOKE = '''\
pub async fn self_revoke(client: &Client) {
    let request = RawRequest::post("/v1/api-keys/self-revoke");
}
'''

# Route keys the pre-fix audit hid on the real upstream tree @ b53a00c8
# (verified run 98 against src/mistralai/client + src/mistralai/extra).
PREVIOUSLY_HIDDEN_ROUTES = [
    ("DELETE", "/v1/agents/{}"),
    ("DELETE", "/v1/audio/agents/{}"),
    ("DELETE", "/v1/conversations/{}"),
    ("DELETE", "/v1/libraries/{}/documents/{}"),
    ("DELETE", "/v1/observability/datasets/{}"),
    ("DELETE", "/v1/observability/pipelines/{}"),
    ("DELETE", "/v1/observability/scorers/{}"),
    ("DELETE", "/v1/service-accounts/{}"),
    ("DELETE", "/v1/triggers/{}"),
    ("DELETE", "/v1/webhooks/{}"),
    ("DELETE", "/v1/workflows/schedules/{}"),
    ("POST", "/v1/api-keys/self-revoke"),
    ("POST", "/v1/workflows/deployments/{}/unharden"),
    ("POST", "/v1/workflows/executions/{}/cancel"),
    ("POST", "/v1/workflows/executions/{}/reset"),
    ("POST", "/v1/workflows/executions/{}/terminate"),
    ("POST", "/v1/workflows/{}/tags"),
]


def _write_py_root(root: Path, files: dict[str, str]) -> None:
    for rel, text in files.items():
        path = root / "src/mistralai/client" / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")


def _write_rust_root(root: Path, files: dict[str, str]) -> None:
    for rel, text in files.items():
        path = root / "crates/mistral-api/src" / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")


def _extract_pre_fix(py_root: Path) -> dict:
    """Faithful reproduction of the pre-fix extract_python (old DEF_RE)."""
    routes: dict[tuple[str, str], dict] = {}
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
        matches = list(OLD_DEF_RE.finditer(text))
        for i, m in enumerate(matches):
            end = matches[i + 1].start() if i + 1 < len(matches) else len(text)
            name, sig, body = m.group(1), m.group(2), text[m.end():end]
            kwargs = (set(pa.KWARG_RE.findall(sig)) - pa.PY_NON_QUERY_KWARGS) - pa.PY_KEYWORDS
            for bm in pa.BUILD_RE.finditer(body):
                block = body[bm.start(): bm.start() + 800]
                mm, pp = pa.METHOD_RE.search(block), pa.PATH_RE.search(block)
                if not (mm and pp):
                    continue
                path, stream = pa.norm_path(pp.group(1))
                params = pa.path_params(pp.group(1).split("#", 1)[0])
                key = (mm.group(1), path)
                routes.setdefault(key, {
                    "method": mm.group(1), "path": path, "stream": stream,
                    "query": sorted(k.rstrip("_") for k in kwargs if k not in params),
                    "path_params": params, "scope": scope,
                    "operations": [], "files": [],
                })
                if f"{rel}::{name}" not in routes[key]["files"]:
                    routes[key]["files"].append(f"{rel}::{name}")
            for vm in pa.VERB_CALL_RE.finditer(body):
                verb = {"get": "GET", "post": "POST", "delete": "DELETE",
                        "patch": "PATCH", "put": "PUT"}[vm.group(1)]
                path, stream = pa.norm_path(vm.group(2))
                key = (verb, path)
                routes.setdefault(key, {
                    "method": verb, "path": path, "stream": stream,
                    "query": [], "path_params": [], "scope": scope,
                    "operations": [], "files": [],
                })
                if f"{rel}::{name}" not in routes[key]["files"]:
                    routes[key]["files"].append(f"{rel}::{name}")
    return routes


class DefCaptureTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.py_root = Path(self._tmp.name) / "py"
        _write_py_root(self.py_root, {
            "annotated.py": PY_ANNOTATED,
            "unannotated.py": PY_UNANNOTATED,
        })

    def test_annotated_def_still_extracted(self) -> None:
        routes = pa.extract_python(self.py_root)
        self.assertIn(("GET", "/v1/widgets"), routes)

    def test_unannotated_def_extracted(self) -> None:
        routes = pa.extract_python(self.py_root)
        self.assertIn(("POST", "/v1/widgets"), routes)

    def test_async_unannotated_def_extracted(self) -> None:
        routes = pa.extract_python(self.py_root)
        self.assertIn(("DELETE", "/v1/widgets/{}"), routes)

    def test_call_default_signature_not_truncated(self) -> None:
        # `_default_timeout()` inside the signature must not end the capture.
        routes = pa.extract_python(self.py_root)
        self.assertIn(("POST", "/v1/widgets/{}/poke"), routes)

    def test_pre_fix_extraction_missed_unannotated_defs(self) -> None:
        # Documents the blind spot this suite guards against.
        old = _extract_pre_fix(self.py_root)
        self.assertIn(("GET", "/v1/widgets"), old)
        self.assertNotIn(("POST", "/v1/widgets"), old)
        self.assertNotIn(("DELETE", "/v1/widgets/{}"), old)
        self.assertNotIn(("POST", "/v1/widgets/{}/poke"), old)


class FalseGreenGuardTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.py_root = Path(self._tmp.name) / "py"
        self.rs_root = Path(self._tmp.name) / "rs"
        _write_py_root(self.py_root, {
            "annotated.py": PY_ANNOTATED,
            "unannotated.py": PY_UNANNOTATED,
        })
        # Rust serves GET/POST /v1/widgets but NOT the unannotated DELETE.
        _write_rust_root(self.rs_root, {"widgets.rs": RUST_WIDGETS})

    def test_unannotated_missing_route_fails_gate(self) -> None:
        py_routes = pa.extract_python(self.py_root)
        rs_routes, _ = pa.extract_rust(self.rs_root)
        rep = pa.diff(py_routes, rs_routes)
        missing = {(e["method"], e["path"]) for e in rep["missing_in_rust_client"]}
        self.assertIn(("DELETE", "/v1/widgets/{}"), missing)
        gate = len(rep["missing_in_rust_client"]) + len(rep["method_mismatch"])
        self.assertGreaterEqual(gate, 1, "gate must not return a false-green 0")

    def test_pre_fix_extraction_would_have_passed_green(self) -> None:
        # The regression this suite prevents: with the pre-fix extraction the
        # same trees diff clean (false green) — the DELETE def was invisible.
        old_routes = _extract_pre_fix(self.py_root)
        rs_routes, _ = pa.extract_rust(self.rs_root)
        rep = pa.diff(old_routes, rs_routes)
        self.assertEqual(rep["missing_in_rust_client"], [])
        self.assertEqual(rep["method_mismatch"], [])


class HeldRouteTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.py_root = Path(self._tmp.name) / "py"
        self.rs_root = Path(self._tmp.name) / "rs"
        _write_py_root(self.py_root, {"api_keys.py": PY_SELF_REVOKE})

    def test_held_route_reported_not_gated(self) -> None:
        _write_rust_root(self.rs_root, {"widgets.rs": RUST_WIDGETS})
        py_routes = pa.extract_python(self.py_root)
        rs_routes, _ = pa.extract_rust(self.rs_root)
        rep = pa.diff(py_routes, rs_routes)
        self.assertEqual(rep["missing_in_rust_client"], [])
        self.assertEqual(len(rep["held_owner_ruling"]), 1)
        held = rep["held_owner_ruling"][0]
        self.assertEqual((held["method"], held["path"]),
                         ("POST", "/v1/api-keys/self-revoke"))
        self.assertEqual(held["status"], "held_owner_t2")
        self.assertIn("90079", held["ref"])
        gate = len(rep["missing_in_rust_client"]) + len(rep["method_mismatch"])
        self.assertEqual(gate, 0)
        md = pa.render_md(rep, [], "pyfix", "rsfix")
        self.assertIn("Held — owner-ruling one-way doors", md)
        self.assertIn("held_owner_t2", md)
        self.assertIn("90079", md)

    def test_unlisted_missing_route_still_fails_gate(self) -> None:
        # Same tree, but the hold entry removed: the route must fail the gate.
        _write_rust_root(self.rs_root, {"widgets.rs": RUST_WIDGETS})
        key = ("POST", "/v1/api-keys/self-revoke")
        held = pa.HELD_ROUTES.pop(key)
        self.addCleanup(pa.HELD_ROUTES.__setitem__, key, held)
        py_routes = pa.extract_python(self.py_root)
        rs_routes, _ = pa.extract_rust(self.rs_root)
        rep = pa.diff(py_routes, rs_routes)
        missing = {(e["method"], e["path"]) for e in rep["missing_in_rust_client"]}
        self.assertIn(key, missing)
        self.assertEqual(rep["held_owner_ruling"], [])

    def test_stale_hold_detected_once_implemented(self) -> None:
        _write_rust_root(self.rs_root, {"api_keys.rs": RUST_SELF_REVOKE})
        py_routes = pa.extract_python(self.py_root)
        rs_routes, _ = pa.extract_rust(self.rs_root)
        rep = pa.diff(py_routes, rs_routes)
        self.assertEqual(rep["held_owner_ruling"], [])
        self.assertEqual(len(rep["stale_holds"]), 1)
        self.assertEqual(rep["stale_holds"][0]["path"], "/v1/api-keys/self-revoke")
        md = pa.render_md(rep, [], "pyfix", "rsfix")
        self.assertIn("Stale hold entries", md)


@unittest.skipUnless(REAL_PY_ROOT.is_dir(), "sibling client-python checkout not present")
class RealUpstreamTests(unittest.TestCase):
    def test_previously_hidden_routes_now_visible(self) -> None:
        routes = pa.extract_python(REAL_PY_ROOT)
        for key in PREVIOUSLY_HIDDEN_ROUTES:
            self.assertIn(key, routes, f"previously hidden route still invisible: {key}")

    def test_no_route_lost_vs_pre_fix_extraction(self) -> None:
        old = _extract_pre_fix(REAL_PY_ROOT)
        new = pa.extract_python(REAL_PY_ROOT)
        lost = set(old) - set(new)
        self.assertEqual(lost, set(), f"routes lost by the new scanner: {sorted(lost)}")



# --- w10-10 drift-precision fixtures (plan seq 94889) ---

PY_MODELS = '''\
"""Code generated by Speakeasy. DO NOT EDIT."""
from mistralai.client.types import BaseModel
from mistralai.client.utils import FieldMetadata, QueryParamMetadata, RequestMetadata
import pydantic
from typing import Optional
from typing_extensions import Annotated


class ListWidgetsRequest(BaseModel):
    page_size: Annotated[
        Optional[int],
        pydantic.Field(alias="pageSize"),
        FieldMetadata(query=QueryParamMetadata(style="form", explode=True)),
    ] = None

    widget_id: Annotated[
        str,
        FieldMetadata(path=PathParamMetadata(style="simple")),
    ]

    filter_input: Annotated[
        Optional[str],
        FieldMetadata(request=RequestMetadata(media_type="application/json")),
    ] = None


class CreateWidget(BaseModel):
    name: str
    description: Optional[str] = None
'''

PY_MODEL_DEF = '''\
class Widgets(BaseSDK):
    def list(
        self,
        *,
        page_size: Optional[int] = None,
        filter_input: Optional[str] = None,
        request_body: Optional[str] = None,
        additional_properties: Optional[dict] = None,
        retries: OptionalNullable[utils.RetryConfig] = UNSET,
    ):
        request = models.ListWidgetsRequest(
            page_size=page_size,
            filter_input=filter_input,
        )
        request = self._build_request(
            method="GET",
            path="/v1/widgets",
        )
        return request

    def create(
        self,
        *,
        name: str,
        description: Optional[str] = None,
        retries: OptionalNullable[utils.RetryConfig] = UNSET,
    ):
        request = models.CreateWidget(name=name, description=description)
        request = self._build_request(
            method="POST",
            path="/v1/widgets",
        )
        return request
'''

RUST_HELPER_QUERIES = '''\
const PATH: &str = "/v1/widgets";

fn nullable_query<T: ToString>(request: RawRequest, key: &str, value: &Nullable<T>) -> RawRequest {
    match value {
        Nullable::Value(v) => request.query(key, v.to_string()),
        _ => request,
    }
}

fn encode_segment(segment: &str, field: &'static str) -> Result<String, Error> {
    Ok(segment.to_owned())
}

fn list_query(mut request: RawRequest, filter: &Filter) -> RawRequest {
    request = request.query("page_size", "5".to_string());
    request = request.query("search", "x".to_string());
    request
}

pub async fn list(client: &Client) {
    let request = list_query(RawRequest::get(PATH), &filter);
    let request = nullable_query(request, "cursor", &query.cursor);
    let id = encode_segment("w1", "widget_id")?;
    let one = RawRequest::get(format!("{PATH}/{}", id));
}
'''


class ModelWireNameTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.py_root = Path(self._tmp.name) / "py"
        _write_py_root(self.py_root, {"widgets.py": PY_MODEL_DEF})
        models_dir = self.py_root / "src/mistralai/client/models"
        models_dir.mkdir(parents=True, exist_ok=True)
        (models_dir / "widgets.py").write_text(PY_MODELS, encoding="utf-8")

    def test_model_query_wire_names_used_not_kwargs(self) -> None:
        routes = pa.extract_python(self.py_root)
        info = routes[("GET", "/v1/widgets")]
        # alias wire name wins; path/request-kind fields and plumbing
        # kwargs (request_body/additional_properties) are excluded
        self.assertEqual(info["query"], ["pageSize"])

    def test_plain_body_model_yields_no_query_params(self) -> None:
        routes = pa.extract_python(self.py_root)
        info = routes[("POST", "/v1/widgets")]
        self.assertEqual(info["query"], [])


class RustHelperAttributionTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.rs_root = Path(self._tmp.name) / "rs"
        _write_rust_root(self.rs_root, {"widgets.rs": RUST_HELPER_QUERIES})

    def test_wrapping_helper_call_attributed(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets")]
        self.assertIn("page_size", info["query"])
        self.assertIn("search", info["query"])

    def test_literal_key_helper_call_attributed(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets")]
        self.assertIn("cursor", info["query"])

    def test_error_field_literal_not_attributed(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets/{}")]
        self.assertNotIn("widget_id", info["query"])


# --- w10-11 tooling-precision fixtures (plan seq 94941) ---

# Pre-fix regexes, reproduced inline to document the blind spots.
OLD_MODEL_CLASS_RE = re.compile(r"^class (\w+)\(BaseModel\):", re.M)
OLD_REQUEST_MODEL_RE = re.compile(r"request = models\.(\w+)\s*\(")

PY_MULTILINE_MODEL = '''\
"""Code generated by Speakeasy. DO NOT EDIT."""
from mistralai.client.types import BaseModel
from mistralai.client.utils import FieldMetadata, QueryParamMetadata
import pydantic
from typing import Optional
from typing_extensions import Annotated


class ListWidgetsRequest(
    BaseModel
):
    page_size: Annotated[
        Optional[int],
        pydantic.Field(alias="pageSize"),
        FieldMetadata(query=QueryParamMetadata(style="form", explode=True)),
    ] = None
'''

PY_PLAIN_MODEL_DEF = '''\
class Widgets(BaseSDK):
    def list(
        self,
        *,
        page_size: Optional[int] = None,
        retries: OptionalNullable[utils.RetryConfig] = UNSET,
    ):
        request = models.ListWidgetsRequest(page_size=page_size)
        request = self._build_request(
            method="GET",
            path="/v1/widgets",
        )
        return request
'''

PY_PAREN_MODEL_DEF = '''\
class Widgets(BaseSDK):
    def list(
        self,
        *,
        page_size: Optional[int] = None,
        retries: OptionalNullable[utils.RetryConfig] = UNSET,
    ):
        request = (
            models.ListWidgetsRequest(
                page_size=page_size,
            )
        )
        request = self._build_request(
            method="GET",
            path="/v1/widgets",
        )
        return request
'''

PY_SINGLELINE_MODEL = PY_MULTILINE_MODEL.replace(
    "class ListWidgetsRequest(\n    BaseModel\n):", "class ListWidgetsRequest(BaseModel):")

RUST_SEQ_HELPER = '''\
const PATH: &str = "/v1/widgets";

fn add_page_query(request: RawRequest, page_size: Option<u32>, page: Option<u32>) -> RawRequest {
    let mut request = request;
    if let Some(page_size) = page_size {
        request = request.query("page_size", page_size.to_string());
    }
    if let Some(page) = page {
        request = request.query("page", page.to_string());
    }
    request
}

pub async fn list(client: &Client) {
    let mut request = RawRequest::get(PATH);
    request = add_page_query(request, query.page_size, query.page);
    let response = client.send(request, opts).await?;
}

pub async fn get_one(client: &Client) {
    let request = RawRequest::get(format!("{PATH}/{}", id));
    let response = client.send(request, opts).await?;
}
'''

RUST_DOC_COMMENT = '''\
//! Module docs with a doc example that must not scan as a call site.
//!
//! ```no_run
//! let response = client.send(RawRequest::get("/v1/doc-only"), &opts).await?;
//! ```

const URL: &str = "https://api.mistral.ai"; // trailing comment RawRequest::get("/v1/fake")
const RE: &str = r#"{"content":"a@b.com"}"#;
const PATH: &str = "/v1/widgets";

pub async fn list(client: &Client) {
    let mut request = RawRequest::get(PATH);
    request = request.query("page", "1".to_string());
    let response = client.send(request, opts).await?;
}
'''

RUST_TWO_SITES = '''\
const PATH: &str = "/v1/widgets";

pub async fn list(client: &Client) {
    let request = RawRequest::get(PATH);
    let response = client.send(request, opts).await?;
}

pub async fn list_with(client: &Client) {
    let mut request = RawRequest::get(PATH);
    request = request.query("provider", p);
    request = request.query("model", m);
    let response = client.send(request, opts).await?;
}
'''


class MultilineModelTests(unittest.TestCase):
    """P1: multi-line `class X(\n    BaseModel\n):` op models (41 in v3.9.0)."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.py_root = Path(self._tmp.name) / "py"
        _write_py_root(self.py_root, {"widgets.py": PY_PLAIN_MODEL_DEF})
        models_dir = self.py_root / "src/mistralai/client/models"
        models_dir.mkdir(parents=True, exist_ok=True)
        (models_dir / "widgets.py").write_text(PY_MULTILINE_MODEL, encoding="utf-8")

    def test_pre_fix_regex_missed_multiline_class(self) -> None:
        self.assertEqual(OLD_MODEL_CLASS_RE.findall(PY_MULTILINE_MODEL), [])
        self.assertEqual(pa.MODEL_CLASS_RE.findall(PY_MULTILINE_MODEL),
                         ["ListWidgetsRequest"])

    def test_multiline_model_query_wire_names_used(self) -> None:
        routes = pa.extract_python(self.py_root)
        info = routes[("GET", "/v1/widgets")]
        self.assertEqual(info["query"], ["pageSize"])


class ParenRequestTests(unittest.TestCase):
    """P2: parenthesized `request = (models.X(...))` builds (40 in v3.9.0)."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.py_root = Path(self._tmp.name) / "py"
        _write_py_root(self.py_root, {"widgets.py": PY_PAREN_MODEL_DEF})
        models_dir = self.py_root / "src/mistralai/client/models"
        models_dir.mkdir(parents=True, exist_ok=True)
        (models_dir / "widgets.py").write_text(PY_SINGLELINE_MODEL, encoding="utf-8")

    def test_pre_fix_regex_missed_parenthesized_request(self) -> None:
        self.assertEqual(OLD_REQUEST_MODEL_RE.findall(PY_PAREN_MODEL_DEF), [])
        self.assertEqual(pa.REQUEST_MODEL_RE.findall(PY_PAREN_MODEL_DEF),
                         ["ListWidgetsRequest"])

    def test_parenthesized_request_model_matched(self) -> None:
        routes = pa.extract_python(self.py_root)
        info = routes[("GET", "/v1/widgets")]
        # wire name proves the model matched; the kwarg fallback would
        # have produced the Python kwarg name "page_size".
        self.assertEqual(info["query"], ["pageSize"])


class RustSeqHelperTests(unittest.TestCase):
    """R1: sequential helper reassignment `request = add_page_query(request, ..)`."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.rs_root = Path(self._tmp.name) / "rs"
        _write_rust_root(self.rs_root, {"widgets.rs": RUST_SEQ_HELPER})

    def test_sequential_helper_query_keys_attributed(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets")]
        self.assertIn("page_size", info["query"])
        self.assertIn("page", info["query"])

    def test_unrelated_route_not_over_attributed(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets/{}")]
        self.assertNotIn("page_size", info["query"])
        self.assertNotIn("page", info["query"])


class RustDocCommentTests(unittest.TestCase):
    """R2a: doc comments and comment trailing code must not scan as sites."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.rs_root = Path(self._tmp.name) / "rs"
        _write_rust_root(self.rs_root, {"widgets.rs": RUST_DOC_COMMENT})

    def test_doc_example_route_not_registered(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        self.assertNotIn(("GET", "/v1/doc-only"), routes)
        self.assertNotIn(("GET", "/v1/fake"), routes)

    def test_real_site_still_scanned_after_url_and_raw_string(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets")]
        self.assertEqual(info["query"], ["page"])
        self.assertEqual(len(info["files"]), 1)


class RustUnionSitesTests(unittest.TestCase):
    """R2b: query keys union across all call sites of a route (not first-wins)."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.rs_root = Path(self._tmp.name) / "rs"
        _write_rust_root(self.rs_root, {"widgets.rs": RUST_TWO_SITES})

    def test_query_keys_unioned_across_sites(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets")]
        self.assertEqual(info["query"], ["model", "provider"])
        self.assertEqual(len(info["files"]), 2)


# --- w10-12 tooling-precision fixtures (plan seq 95385) ---

# Nested-model query field, request model declared BEFORE the nested model
# (the real ConnectorListV1Request/ConnectorsQueryFilters pair lives in
# separate files that scan in the same order) — the resolution pass must
# still flatten it. body_ref references a model with NO query fields and
# must keep its outer name; page_size is a scalar with an alias.
PY_NESTED_MODELS = '''\
"""Code generated by Speakeasy. DO NOT EDIT."""
from mistralai.client.types import BaseModel
from mistralai.client.utils import FieldMetadata, QueryParamMetadata, RequestMetadata
import pydantic
from typing import Optional
from typing_extensions import Annotated


class ListWidgetsRequest(BaseModel):
    query_filters: Annotated[
        Optional[InnerFilters],
        FieldMetadata(query=QueryParamMetadata(style="form", explode=True)),
    ] = None

    body_ref: Annotated[
        Optional[BodyOnly],
        FieldMetadata(query=QueryParamMetadata(style="form", explode=True)),
    ] = None

    page_size: Annotated[
        Optional[int],
        pydantic.Field(alias="pageSize"),
        FieldMetadata(query=QueryParamMetadata(style="form", explode=True)),
    ] = None


class InnerFilters(BaseModel):
    supports_mcp: Annotated[
        Optional[bool],
        FieldMetadata(query=QueryParamMetadata(style="form", explode=True)),
    ] = None


class BodyOnly(BaseModel):
    name: Annotated[
        Optional[str],
        FieldMetadata(request=RequestMetadata(media_type="application/json")),
    ] = None
'''

PY_NESTED_DEF = '''\
class Widgets(BaseSDK):
    def list(
        self,
        *,
        query_filters: Optional[models.InnerFilters] = None,
        page_size: Optional[int] = None,
        retries: OptionalNullable[utils.RetryConfig] = UNSET,
    ):
        request = models.ListWidgetsRequest(
            query_filters=query_filters,
            page_size=page_size,
        )
        request = self._build_request(
            method="GET",
            path="/v1/widgets",
        )
        return request
'''

# Bracket-family query param: the key is built with format!, invisible to
# the literal-only QUERY_RE (the real batch `metadata[{key}]` /
# stream `metadata_filters[{key}]` sites).
RUST_BRACKET_QUERY = '''\
const PATH: &str = "/v1/widgets";

pub async fn list(client: &Client, query: &ListQuery) {
    let mut request = RawRequest::get(PATH);
    if let Some(metadata) = &query.metadata {
        for (key, value) in metadata {
            request = request.query(format!("metadata[{key}]"), value);
        }
    }
    request = request.query("page_size", "5".to_string());
    let response = client.send(request, opts).await?;
}

pub async fn get_one(client: &Client, id: &str) {
    let request = RawRequest::get(format!("{PATH}/{}", id));
    let response = client.send(request, opts).await?;
}
'''


class NestedQueryModelTests(unittest.TestCase):
    """P3: nested-model query fields flatten to inner wire names (w10-12)."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.py_root = Path(self._tmp.name) / "py"
        _write_py_root(self.py_root, {"widgets.py": PY_NESTED_DEF})
        models_dir = self.py_root / "src/mistralai/client/models"
        models_dir.mkdir(parents=True, exist_ok=True)
        (models_dir / "widgets.py").write_text(PY_NESTED_MODELS, encoding="utf-8")

    def test_nested_model_query_field_flattens(self) -> None:
        routes = pa.extract_python(self.py_root)
        info = routes[("GET", "/v1/widgets")]
        # inner wire name attributed, outer field name gone (the serializer
        # sends supports_mcp=true top-level, never query_filters=...)
        self.assertEqual(info["query"], ["body_ref", "pageSize", "supports_mcp"])

    def test_model_map_flattened(self) -> None:
        models = pa._py_request_models(self.py_root)
        self.assertEqual(models["ListWidgetsRequest"]["query"],
                         {"body_ref", "pageSize", "supports_mcp"})
        self.assertEqual(models["InnerFilters"]["query"], {"supports_mcp"})

    def test_body_only_nested_model_keeps_outer_name(self) -> None:
        models = pa._py_request_models(self.py_root)
        self.assertIn("body_ref", models["ListWidgetsRequest"]["query"])

    def test_scalar_and_alias_fields_untouched(self) -> None:
        models = pa._py_request_models(self.py_root)
        self.assertIn("pageSize", models["ListWidgetsRequest"]["query"])


class RustBracketQueryTests(unittest.TestCase):
    """R3: format!-built bracket keys attribute their base name (w10-12)."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.rs_root = Path(self._tmp.name) / "rs"
        _write_rust_root(self.rs_root, {"widgets.rs": RUST_BRACKET_QUERY})

    def test_pre_fix_literal_regex_cannot_see_bracket_keys(self) -> None:
        site = '.query(format!("metadata[{key}]"), value)'
        self.assertEqual(pa.QUERY_RE.findall(site), [])
        self.assertEqual(pa.BRACKET_QUERY_RE.findall(site), ["metadata"])

    def test_bracket_base_attributed(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets")]
        self.assertEqual(info["query"], ["metadata", "page_size"])

    def test_no_bracket_literal_leaks(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets")]
        for key in info["query"]:
            self.assertNotIn("[", key)

    def test_route_without_bracket_sites_unaffected(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets/{}")]
        self.assertEqual(info["query"], [])


# Explode-family query param (Owner T2 ruling Q2=A, plan seq 96162): the dict
# key becomes the top-level param name, so the key is a loop variable
# invisible to QUERY_RE/BRACKET_QUERY_RE; the wire family is attributed from
# the `for (key, value) in <family> {` loop head (the real batch `metadata`
# / stream `metadata_filters` sites bind the map to a local named after the
# family).
RUST_EXPLODE_QUERY = '''\
const PATH: &str = "/v1/widgets";

pub async fn list(client: &Client, query: &ListQuery) {
    let mut request = RawRequest::get(PATH);
    if let Some(metadata) = &query.metadata {
        for (key, value) in metadata {
            request = request.query(key, value);
        }
    }
    if let Some(tags) = &query.tags {
        for tag in tags {
            request = request.query("tags", tag);
        }
    }
    request = request.query("page_size", "5".to_string());
    let response = client.send(request, opts).await?;
}

pub async fn get_one(client: &Client, id: &str) {
    let request = RawRequest::get(format!("{PATH}/{}", id));
    let response = client.send(request, opts).await?;
}
'''


class RustExplodeQueryTests(unittest.TestCase):
    """R4: explode-form map keys attribute their wire family (w10-12 Q2=A)."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.rs_root = Path(self._tmp.name) / "rs"
        _write_rust_root(self.rs_root, {"widgets.rs": RUST_EXPLODE_QUERY})

    def test_loop_key_invisible_to_literal_regexes(self) -> None:
        site = "for (key, value) in metadata { request = request.query(key, value); }"
        self.assertEqual(pa.QUERY_RE.findall(site), [])
        self.assertEqual(pa.BRACKET_QUERY_RE.findall(site), [])

    def test_explode_family_attributed(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets")]
        self.assertEqual(info["query"], ["metadata", "page_size", "tags"])

    def test_single_binding_loop_not_misread_as_explode(self) -> None:
        # `for tag in tags` with a literal key is a repeated param attributed
        # by QUERY_RE alone; the single-binding loop head must not add a
        # phantom family and the loop variable name must not leak.
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets")]
        self.assertIn("tags", info["query"])
        self.assertNotIn("tag", info["query"])

    def test_route_without_explode_sites_unaffected(self) -> None:
        routes, _ = pa.extract_rust(self.rs_root)
        info = routes[("GET", "/v1/widgets/{}")]
        self.assertEqual(info["query"], [])


if __name__ == "__main__":
    unittest.main(verbosity=2)
