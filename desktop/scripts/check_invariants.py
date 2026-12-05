#!/usr/bin/env python3
"""桌面端架构不变量检查（desktop/AGENTS.md 硬约束）。

断言三条可执行不变量：
1. 禁止直接依赖 crates.io 的 `gpui`（只能经由 `gpui-kit` / `gpui-pre` 引入，避免两份 GPUI）；
2. `desktop/Cargo.toml` `[workspace.dependencies]` 中的 `gpui-kit` 必须精确钉死版本（`=x.y.z`）；
3. 生产代码中每处会编译到 Windows 的 `Command::new(` 必须调用 `hide_console_window`
   （或直接设置 `CREATE_NO_WINDOW` / `0x0800_0000` + `creation_flags`）。

用法：
  python3 scripts/check_invariants.py              # 检查真实 desktop/ 工作区
  python3 scripts/check_invariants.py --self-test  # 用合成违规与干净夹具自测
"""

from __future__ import annotations

import pathlib
import re
import sys
import tempfile
import tomllib
from typing import NamedTuple


class Violation(NamedTuple):
    rule: str
    location: str
    message: str


EXACT_PIN_RE = re.compile(r"^=\d+\.\d+")
COMMAND_NEW_RE = re.compile(r"\bCommand::new\s*\(")
FN_DECL_RE = re.compile(
    r"(?<!\w)(?:pub(?:\s*\([^)]*\))?\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+\"[^\"]*\"\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)"
)
MUT_COMMAND_PARAM_RE = re.compile(r"&\s*mut\s+(?:[A-Za-z_][A-Za-z0-9_]*::)*Command\b")
EXEC_CALL_RE = re.compile(r"\.\s*(?:spawn|status|output)\s*\(")
HIDE_CALL_RE = re.compile(r"\bhide_console_window\s*\(")
CREATION_FLAGS_RE = re.compile(r"\.\s*creation_flags\s*\(")
CREATE_NO_WINDOW_RE = re.compile(r"\bCREATE_NO_WINDOW\b|0x0*800_?0000\b", re.IGNORECASE)


def iter_dep_tables(manifest: dict, include_workspace: bool = False):
    sections = ["dependencies", "dev-dependencies", "build-dependencies"]
    if include_workspace:
        ws_deps = manifest.get("workspace", {}).get("dependencies")
        if isinstance(ws_deps, dict):
            yield "workspace.dependencies", ws_deps
    for section in sections:
        table = manifest.get(section)
        if isinstance(table, dict):
            yield section, table
    targets = manifest.get("target")
    if isinstance(targets, dict):
        for cfg_key, cfg_table in targets.items():
            if not isinstance(cfg_table, dict):
                continue
            for section in sections:
                table = cfg_table.get(section)
                if isinstance(table, dict):
                    yield f"target.{cfg_key}.{section}", table


def check_cargo_manifests(desktop_root: pathlib.Path) -> list[Violation]:
    violations: list[Violation] = []
    root_manifest_path = desktop_root / "Cargo.toml"
    if not root_manifest_path.is_file():
        return [Violation("MANIFEST_MISSING", "Cargo.toml", "desktop/Cargo.toml not found")]

    with root_manifest_path.open("rb") as handle:
        root_manifest = tomllib.load(handle)

    ws_deps = root_manifest.get("workspace", {}).get("dependencies", {})
    if not isinstance(ws_deps, dict) or "gpui-kit" not in ws_deps:
        violations.append(
            Violation(
                "GPUI_KIT_EXACT_PIN",
                "Cargo.toml",
                "[workspace.dependencies] must declare gpui-kit with an exact '=x.y.z' version pin",
            )
        )
    else:
        entry = ws_deps["gpui-kit"]
        version = entry if isinstance(entry, str) else entry.get("version") if isinstance(entry, dict) else None
        if not isinstance(version, str) or not EXACT_PIN_RE.match(version.strip()):
            violations.append(
                Violation(
                    "GPUI_KIT_EXACT_PIN",
                    "Cargo.toml",
                    f"gpui-kit in [workspace.dependencies] must use exact '=' pin (e.g. '=0.9.1'), got {version!r}",
                )
            )

    manifest_paths = [root_manifest_path] + sorted((desktop_root / "crates").glob("*/Cargo.toml"))
    for manifest_path in manifest_paths:
        rel = manifest_path.relative_to(desktop_root).as_posix()
        data = root_manifest if manifest_path == root_manifest_path else tomllib.loads(
            manifest_path.read_text(encoding="utf-8")
        )
        for section, table in iter_dep_tables(data, include_workspace=(manifest_path == root_manifest_path)):
            for dep_key, spec in table.items():
                pkg_name = spec.get("package") if isinstance(spec, dict) else None
                if dep_key == "gpui" or pkg_name == "gpui":
                    violations.append(
                        Violation(
                            "NO_DIRECT_GPUI",
                            rel,
                            f"[{section}] declares direct dependency {dep_key!r} on crate 'gpui', "
                            "which pulls a second GPUI copy; depend on gpui-kit / gpui-pre instead",
                        )
                    )
                if manifest_path != root_manifest_path and dep_key == "gpui-kit":
                    if isinstance(spec, dict) and spec.get("workspace") is True:
                        continue
                    version = spec if isinstance(spec, str) else spec.get("version") if isinstance(spec, dict) else None
                    if not isinstance(version, str) or not EXACT_PIN_RE.match(version.strip()):
                        violations.append(
                            Violation(
                                "GPUI_KIT_EXACT_PIN",
                                rel,
                                f"[{section}] gpui-kit must inherit workspace = true or use an exact '=' pin, got {version!r}",
                            )
                        )
    return violations


def is_test_only_file(src_root: pathlib.Path, path: pathlib.Path) -> bool:
    rel_parts = path.relative_to(src_root).parts
    if "tests" in rel_parts:
        return True
    name = path.name
    return name == "tests.rs" or name.endswith("_tests.rs") or name.startswith("tests_")


def sanitize_rust(source: str) -> tuple[str, str]:
    """Return (no_comments, no_comments_or_strings) with identical length and newline positions."""
    n = len(source)
    no_comments = list(source)
    no_strings = list(source)
    i = 0

    def blank(buf: list[str], start: int, end: int) -> None:
        for idx in range(start, end):
            if buf[idx] != "\n":
                buf[idx] = " "

    def is_ident_char(ch: str) -> bool:
        return ch.isalnum() or ch == "_"

    while i < n:
        ch = source[i]
        nxt = source[i + 1] if i + 1 < n else ""

        if ch == "/" and nxt == "/":
            start = i
            i += 2
            while i < n and source[i] != "\n":
                i += 1
            blank(no_comments, start, i)
            blank(no_strings, start, i)
            continue

        if ch == "/" and nxt == "*":
            start = i
            depth = 1
            i += 2
            while i < n and depth > 0:
                if source[i] == "/" and i + 1 < n and source[i + 1] == "*":
                    depth += 1
                    i += 2
                elif source[i] == "*" and i + 1 < n and source[i + 1] == "/":
                    depth -= 1
                    i += 2
                else:
                    i += 1
            blank(no_comments, start, i)
            blank(no_strings, start, i)
            continue

        # Raw string literal: r"...", r#"..."#, br"...", cr"..."
        prev_is_ident = i > 0 and is_ident_char(source[i - 1])
        if not prev_is_ident and ch in ("r", "b", "c"):
            prefix_end = i
            if ch in ("b", "c") and nxt == "r":
                prefix_end = i + 2
            elif ch == "r":
                prefix_end = i + 1
            if prefix_end > i:
                j = prefix_end
                while j < n and source[j] == "#":
                    j += 1
                if j < n and source[j] == '"':
                    hashes = j - prefix_end
                    end_marker = '"' + ("#" * hashes)
                    end = source.find(end_marker, j + 1)
                    end = n if end == -1 else end + len(end_marker)
                    blank(no_strings, i, end)
                    i = end
                    continue
            if ch in ("b", "c") and nxt == '"':
                start = i
                i += 2
                while i < n:
                    if source[i] == "\\":
                        i += 2
                    elif source[i] == '"':
                        i += 1
                        break
                    else:
                        i += 1
                blank(no_strings, start, i)
                continue
            if ch == "b" and nxt == "'":
                j = i + 2
                if j < n and source[j] == "\\":
                    j += 2
                    while j < n and source[j] not in ("'", "\n"):
                        j += 1
                elif j < n and source[j] != "\n":
                    j += 1
                if j < n and source[j] == "'":
                    blank(no_strings, i, j + 1)
                    i = j + 1
                    continue

        if ch == '"':
            start = i
            i += 1
            while i < n:
                if source[i] == "\\":
                    i += 2
                elif source[i] == '"':
                    i += 1
                    break
                else:
                    i += 1
            blank(no_strings, start, i)
            continue

        # Char literal vs lifetime ('a / 'static)
        if ch == "'":
            j = i + 1
            if j < n and source[j] == "\\":
                j += 2
                while j < n and source[j] not in ("'", "\n"):
                    j += 1
                if j < n and source[j] == "'":
                    blank(no_strings, i, j + 1)
                    i = j + 1
                    continue
            elif j + 1 < n and source[j] not in ("'", "\n") and source[j + 1] == "'":
                blank(no_strings, i, j + 2)
                i = j + 2
                continue

        i += 1

    return "".join(no_comments), "".join(no_strings)


def _split_top_level_commas(expr: str) -> list[str]:
    parts: list[str] = []
    depth = 0
    in_str = False
    start = 0
    for idx, ch in enumerate(expr):
        if ch == '"' and (idx == 0 or expr[idx - 1] != "\\"):
            in_str = not in_str
        elif not in_str:
            if ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
            elif ch == "," and depth == 0:
                part = expr[start:idx].strip()
                if part:
                    parts.append(part)
                start = idx + 1
    tail = expr[start:].strip()
    if tail:
        parts.append(tail)
    return parts


def eval_cfg_for_windows_prod(expr: str) -> bool | None:
    """Evaluate cfg(...) for non-test Windows build. Returns True, False, or None (unknown)."""
    expr = expr.strip()
    if not expr:
        return None
    if expr == "test":
        return False
    if expr == "windows":
        return True
    if expr == "unix":
        return False

    kv = re.fullmatch(r'([A-Za-z_][A-Za-z0-9_]*)\s*=\s*"([^"]*)"', expr)
    if kv:
        key, value = kv.group(1), kv.group(2)
        if key == "target_os":
            return value == "windows"
        if key == "target_family":
            return value == "windows"
        return None

    call = re.fullmatch(r"([A-Za-z_][A-Za-z0-9_]*)\s*\((.*)\)", expr, re.DOTALL)
    if not call:
        return None
    op, inner = call.group(1), call.group(2)
    args = _split_top_level_commas(inner)
    if op == "not" and len(args) == 1:
        val = eval_cfg_for_windows_prod(args[0])
        return None if val is None else not val
    if op == "all":
        vals = [eval_cfg_for_windows_prod(arg) for arg in args]
        if any(val is False for val in vals):
            return False
        if all(val is True for val in vals):
            return True
        return None
    if op == "any":
        vals = [eval_cfg_for_windows_prod(arg) for arg in args]
        if any(val is True for val in vals):
            return True
        if all(val is False for val in vals):
            return False
        return None
    return None


def find_matching_delim(code: str, open_idx: int, open_ch: str, close_ch: str) -> int:
    depth = 0
    for idx in range(open_idx, len(code)):
        ch = code[idx]
        if ch == open_ch:
            depth += 1
        elif ch == close_ch:
            depth -= 1
            if depth == 0:
                return idx
    return len(code) - 1


def find_attached_item_end(code: str, start: int) -> int:
    """Given the index right after a #[cfg(...)] attribute, return exclusive end of attached item/block/stmt."""
    n = len(code)
    i = start
    while i < n:
        while i < n and code[i].isspace():
            i += 1
        if i + 1 < n and code[i] == "#" and code[i + 1] == "[":
            i = find_matching_delim(code, i + 1, "[", "]") + 1
            continue
        break

    if i >= n:
        return n

    if code[i] == "{":
        return find_matching_delim(code, i, "{", "}") + 1

    is_let = bool(re.match(r"let\b", code[i:]))
    paren = bracket = brace = 0
    while i < n:
        ch = code[i]
        if ch == "(":
            paren += 1
        elif ch == ")":
            paren = max(0, paren - 1)
        elif ch == "[":
            bracket += 1
        elif ch == "]":
            bracket = max(0, bracket - 1)
        elif ch == "{":
            brace += 1
        elif ch == "}":
            brace -= 1
            if brace == 0 and paren == 0 and bracket == 0 and not is_let:
                end = i + 1
                # Keep `else { ... }` / `else if ... { ... }` attached to skipped `if`.
                j = end
                while j < n and code[j].isspace():
                    j += 1
                if re.match(r"else\b", code[j:]):
                    i = j + 4
                    continue
                return end
            if brace < 0:
                return i
        elif ch == ";" and paren == 0 and bracket == 0 and brace == 0:
            return i + 1
        i += 1
    return n


def find_skipped_ranges(no_comments: str, no_strings: str) -> list[tuple[int, int]]:
    ranges: list[tuple[int, int]] = []
    n = len(no_strings)
    i = 0
    while i < n:
        if no_strings[i] == "#" and i + 1 < n and no_strings[i + 1] in ("[", "!"):
            inner_attr = no_strings[i + 1] == "!"
            bracket_idx = i + 2 if inner_attr else i + 1
            if bracket_idx < n and no_strings[bracket_idx] == "[":
                close_idx = find_matching_delim(no_strings, bracket_idx, "[", "]")
                attr_text = no_comments[bracket_idx + 1 : close_idx].strip()
                cfg_match = re.fullmatch(r"cfg\s*\((.*)\)", attr_text, re.DOTALL)
                if cfg_match and eval_cfg_for_windows_prod(cfg_match.group(1)) is False:
                    if inner_attr:
                        return [(0, n)]
                    end = find_attached_item_end(no_strings, close_idx + 1)
                    ranges.append((i, end))
                    i = end
                    continue
                i = close_idx + 1
                continue
        i += 1
    return ranges


def mask_ranges(code: str, ranges: list[tuple[int, int]]) -> str:
    if not ranges:
        return code
    buf = list(code)
    for start, end in ranges:
        for idx in range(start, min(end, len(buf))):
            if buf[idx] != "\n":
                buf[idx] = " "
    return "".join(buf)


def extract_functions(active_code: str) -> list[tuple[str, str, int, int]]:
    """Return list of (name, params_text, body_open_brace, body_close_brace) in active code."""
    functions: list[tuple[str, str, int, int]] = []
    n = len(active_code)
    for match in FN_DECL_RE.finditer(active_code):
        name = match.group(1)
        i = match.end()
        while i < n and active_code[i].isspace():
            i += 1
        # Optional generic parameters <...>
        if i < n and active_code[i] == "<":
            depth = 0
            while i < n:
                if active_code[i] == "<":
                    depth += 1
                elif active_code[i] == ">":
                    depth -= 1
                    if depth == 0:
                        i += 1
                        break
                i += 1
            while i < n and active_code[i].isspace():
                i += 1
        if i >= n or active_code[i] != "(":
            continue
        params_close = find_matching_delim(active_code, i, "(", ")")
        params_text = active_code[i + 1 : params_close]
        j = params_close + 1
        paren = bracket = 0
        body_open = -1
        while j < n:
            ch = active_code[j]
            if ch == "(":
                paren += 1
            elif ch == ")":
                paren = max(0, paren - 1)
            elif ch == "[":
                bracket += 1
            elif ch == "]":
                bracket = max(0, bracket - 1)
            elif ch == ";" and paren == 0 and bracket == 0:
                break
            elif ch == "{" and paren == 0 and bracket == 0:
                body_open = j
                break
            j += 1
        if body_open != -1:
            body_close = find_matching_delim(active_code, body_open, "{", "}")
            functions.append((name, params_text, body_open, body_close))
    return functions


def extract_brace_blocks(active_code: str) -> list[tuple[int, int]]:
    stack: list[int] = []
    blocks: list[tuple[int, int]] = []
    for idx, ch in enumerate(active_code):
        if ch == "{":
            stack.append(idx)
        elif ch == "}" and stack:
            blocks.append((stack.pop(), idx))
    return blocks


def scope_hides_console(scope_text: str, crate_helpers: set[str]) -> bool:
    if HIDE_CALL_RE.search(scope_text):
        return True
    if CREATION_FLAGS_RE.search(scope_text) and CREATE_NO_WINDOW_RE.search(scope_text):
        return True
    for helper in crate_helpers:
        if re.search(rf"\b{re.escape(helper)}\s*\(", scope_text):
            return True
    return False


def check_windows_console_hiding(desktop_root: pathlib.Path) -> tuple[list[Violation], int]:
    violations: list[Violation] = []
    scanned_files = 0
    crates_dir = desktop_root / "crates"
    if not crates_dir.is_dir():
        return violations, 0

    for crate_dir in sorted(p for p in crates_dir.iterdir() if p.is_dir()):
        src_root = crate_dir / "src"
        if not src_root.is_dir():
            continue
        parsed_files: list[tuple[pathlib.Path, str, list[tuple[str, str, int, int]], list[tuple[int, int]]]] = []
        crate_helpers: set[str] = set()

        for rs_path in sorted(src_root.rglob("*.rs")):
            if is_test_only_file(src_root, rs_path):
                continue
            scanned_files += 1
            source = rs_path.read_text(encoding="utf-8")
            no_comments, no_strings = sanitize_rust(source)
            skipped = find_skipped_ranges(no_comments, no_strings)
            active_code = mask_ranges(no_strings, skipped)
            functions = extract_functions(active_code)
            blocks = extract_brace_blocks(active_code)
            parsed_files.append((rs_path, active_code, functions, blocks))

            for fn_name, params, body_open, body_close in functions:
                if MUT_COMMAND_PARAM_RE.search(params):
                    body_text = active_code[body_open : body_close + 1]
                    if scope_hides_console(body_text, set()):
                        crate_helpers.add(fn_name)

        for rs_path, active_code, functions, blocks in parsed_files:
            rel = rs_path.relative_to(desktop_root).as_posix()
            for match in COMMAND_NEW_RE.finditer(active_code):
                pos = match.start()
                enclosing_fns = [
                    (name, b_open, b_close)
                    for name, _, b_open, b_close in functions
                    if b_open <= pos <= b_close
                ]
                enclosing_fn = min(enclosing_fns, key=lambda item: item[2] - item[1]) if enclosing_fns else None
                enclosing_blocks = [
                    (b_open, b_close)
                    for b_open, b_close in blocks
                    if b_open <= pos <= b_close
                ]
                innermost_block = (
                    min(enclosing_blocks, key=lambda item: item[1] - item[0]) if enclosing_blocks else None
                )

                scope_text = active_code
                fn_label = "<module>"
                if enclosing_fn is not None:
                    fn_label, fn_open, fn_close = enclosing_fn
                    if innermost_block is not None and innermost_block != (fn_open, fn_close):
                        inner_text = active_code[innermost_block[0] : innermost_block[1] + 1]
                        if EXEC_CALL_RE.search(inner_text):
                            scope_text = inner_text
                        else:
                            scope_text = active_code[fn_open : fn_close + 1]
                    else:
                        scope_text = active_code[fn_open : fn_close + 1]
                elif innermost_block is not None:
                    scope_text = active_code[innermost_block[0] : innermost_block[1] + 1]

                if not scope_hides_console(scope_text, crate_helpers):
                    line_no = active_code.count("\n", 0, pos) + 1
                    violations.append(
                        Violation(
                            "MISSING_HIDE_CONSOLE_WINDOW",
                            f"{rel}:{line_no}",
                            f"Command::new(...) in fn `{fn_label}` does not call hide_console_window "
                            "or set CREATE_NO_WINDOW (0x0800_0000); Windows GUI builds will flash a console window",
                        )
                    )

    return violations, scanned_files


def run_all_checks(desktop_root: pathlib.Path) -> tuple[list[Violation], int]:
    manifest_violations = check_cargo_manifests(desktop_root)
    console_violations, scanned_files = check_windows_console_hiding(desktop_root)
    return manifest_violations + console_violations, scanned_files


def _write_fixture(root: pathlib.Path, files: dict[str, str]) -> None:
    for rel, content in files.items():
        target = root / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(content, encoding="utf-8")


def self_test() -> int:
    clean_files = {
        "Cargo.toml": (
            "[workspace]\n"
            'members = ["crates/app", "crates/platform"]\n'
            "[workspace.dependencies]\n"
            'gpui-kit = { version = "=0.9.1", features = ["syntect"] }\n'
        ),
        "crates/app/Cargo.toml": (
            '[package]\nname = "cgc-desktop-app"\nversion = "0.1.0"\n'
            "[dependencies]\ngpui-kit.workspace = true\n"
        ),
        "crates/platform/Cargo.toml": (
            '[package]\nname = "cgc-platform"\nversion = "0.1.0"\n'
        ),
        "crates/platform/src/process.rs": (
            "use std::process::Command;\n"
            "const CREATE_NO_WINDOW: u32 = 0x0800_0000;\n"
            "pub fn hide_console_window(command: &mut Command) {\n"
            "    #[cfg(windows)] { command.creation_flags(CREATE_NO_WINDOW); }\n"
            "}\n"
            "pub fn configure_process_group(command: &mut Command) {\n"
            "    hide_console_window(command);\n"
            "}\n"
        ),
        "crates/platform/src/runner.rs": (
            "use std::process::Command;\n"
            "pub fn good_hide() {\n"
            '    let mut cmd = Command::new("curl");\n'
            "    crate::process::hide_console_window(&mut cmd);\n"
            "    let _ = cmd.status();\n"
            "}\n"
            "pub fn good_helper() {\n"
            '    let mut cmd = Command::new("node");\n'
            "    crate::process::configure_process_group(&mut cmd);\n"
            "    let _ = cmd.spawn();\n"
            "}\n"
            "pub fn good_inline_flag() -> Command {\n"
            '    let mut cmd = Command::new("git");\n'
            "    #[cfg(windows)]\n"
            "    {\n"
            "        const CREATE_NO_WINDOW: u32 = 0x0800_0000;\n"
            "        cmd.creation_flags(CREATE_NO_WINDOW);\n"
            "    }\n"
            "    cmd\n"
            "}\n"
            "#[cfg(unix)]\n"
            "pub fn unix_only() { let _ = Command::new(\"kill\").status(); }\n"
            "#[cfg(target_os = \"linux\")]\n"
            "pub fn linux_only() { let _ = Command::new(\"secret-tool\").status(); }\n"
            "pub fn cfg_not_windows_stmt() {\n"
            "    #[cfg(not(windows))]\n"
            "    let _ = { Command::new(\"sh\").status() };\n"
            "}\n"
            "pub fn comment_and_string() {\n"
            '    // Command::new("fake")\n'
            '    let _ = "Command::new(\\"fake\\")";\n'
            '    let _ = r#"Command::new("fake")"#;\n'
            '    let _ = AvailableCommand::new("ok");\n'
            "}\n"
            "#[cfg(test)]\n"
            "mod tests {\n"
            "    fn helper() { let _ = std::process::Command::new(\"git\").status(); }\n"
            "}\n"
        ),
        "crates/platform/src/tests.rs": (
            'fn test_only_file() { let _ = std::process::Command::new("git").status(); }\n'
        ),
    }

    cases: list[tuple[str, dict[str, str], str | None]] = [
        ("clean workspace", {}, None),
        (
            "direct gpui dep in workspace",
            {
                "Cargo.toml": (
                    "[workspace]\n"
                    'members = ["crates/app", "crates/platform"]\n'
                    "[workspace.dependencies]\n"
                    'gpui-kit = { version = "=0.9.1", features = ["syntect"] }\n'
                    'gpui = "0.2"\n'
                )
            },
            "NO_DIRECT_GPUI",
        ),
        (
            "direct gpui dep in crate",
            {
                "crates/app/Cargo.toml": (
                    '[package]\nname = "cgc-desktop-app"\nversion = "0.1.0"\n'
                    '[dependencies]\ngpui = "0.2"\n'
                )
            },
            "NO_DIRECT_GPUI",
        ),
        (
            "renamed package gpui dep",
            {
                "crates/app/Cargo.toml": (
                    '[package]\nname = "cgc-desktop-app"\nversion = "0.1.0"\n'
                    '[dependencies]\nmy_gpui = { package = "gpui", version = "0.2" }\n'
                )
            },
            "NO_DIRECT_GPUI",
        ),
        (
            "unpinned gpui-kit version",
            {
                "Cargo.toml": (
                    "[workspace]\n"
                    'members = ["crates/app", "crates/platform"]\n'
                    "[workspace.dependencies]\n"
                    'gpui-kit = { version = "0.9.1", features = ["syntect"] }\n'
                )
            },
            "GPUI_KIT_EXACT_PIN",
        ),
        (
            "missing hide_console_window",
            {
                "crates/app/src/bad.rs": (
                    "use std::process::Command;\n"
                    'pub fn bad() { let _ = Command::new("git").status(); }\n'
                )
            },
            "MISSING_HIDE_CONSOLE_WINDOW",
        ),
        (
            "commented-out hide_console_window must still fail",
            {
                "crates/app/src/bad_comment.rs": (
                    "use std::process::Command;\n"
                    "pub fn bad() {\n"
                    '    let mut cmd = Command::new("git");\n'
                    "    // hide_console_window(&mut cmd);\n"
                    "    let _ = cmd.status();\n"
                    "}\n"
                )
            },
            "MISSING_HIDE_CONSOLE_WINDOW",
        ),
        (
            "missing hide_console_window in one if/else branch",
            {
                "crates/app/src/bad_branch.rs": (
                    "use std::process::Command;\n"
                    "pub fn branchy(flag: bool) {\n"
                    "    if flag {\n"
                    '        let mut cmd = Command::new("tar");\n'
                    "        hide_console_window(&mut cmd);\n"
                    "        let _ = cmd.status();\n"
                    "    } else {\n"
                    '        let mut cmd = Command::new("tar");\n'
                    "        let _ = cmd.status();\n"
                    "    }\n"
                    "}\n"
                )
            },
            "MISSING_HIDE_CONSOLE_WINDOW",
        ),
        (
            "helper without hide_console_window must fail",
            {
                "crates/app/src/bad_helper.rs": (
                    "use std::process::Command;\n"
                    "fn configure_process_group(_cmd: &mut Command) {}\n"
                    "pub fn bad() {\n"
                    '    let mut cmd = Command::new("node");\n'
                    "    configure_process_group(&mut cmd);\n"
                    "    let _ = cmd.spawn();\n"
                    "}\n"
                )
            },
            "MISSING_HIDE_CONSOLE_WINDOW",
        ),
    ]

    failures = 0
    for label, overrides, expected_rule in cases:
        with tempfile.TemporaryDirectory(prefix="cgc-invariants-selftest-") as tmp:
            root = pathlib.Path(tmp)
            merged = dict(clean_files)
            merged.update(overrides)
            _write_fixture(root, merged)
            found, _ = run_all_checks(root)
            if expected_rule is None:
                if found:
                    print(f"SELF-TEST FAIL: {label} reported unexpected violations: {found}")
                    failures += 1
                else:
                    print(f"SELF-TEST OK: {label} -> green")
            else:
                if not any(item.rule == expected_rule for item in found):
                    print(f"SELF-TEST FAIL: {label} expected {expected_rule}, got {found}")
                    failures += 1
                else:
                    hit = next(item for item in found if item.rule == expected_rule)
                    print(f"SELF-TEST OK: {label} -> {hit.rule} ({hit.location})")

    return 1 if failures else 0


def real_check(desktop_root: pathlib.Path) -> int:
    found, scanned_files = run_all_checks(desktop_root)
    if found:
        for violation in found:
            print(f"VIOLATION {violation.rule} [{violation.location}]: {violation.message}")
        print(f"✗ {len(found)} architecture invariant violation(s)")
        return 1
    print(f"✓ desktop architecture invariants OK ({scanned_files} production .rs files scanned)")
    return 0


def main() -> int:
    if "--self-test" in sys.argv[1:]:
        return self_test()
    desktop_root = pathlib.Path(__file__).resolve().parent.parent
    return real_check(desktop_root)


if __name__ == "__main__":
    sys.exit(main())
