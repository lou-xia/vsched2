#!/usr/bin/env python3
"""Export changed .drawio files under doc/ to same-named .png files.

For each .drawio, the PNG is skipped when it already exists, is non-empty, and
is at least as new as the source (mtime comparison). Missing, zero-byte, or
older PNGs are exported. Use --force to ignore mtimes and export everything;
this makes the script fast for the common "only a few diagrams changed" case.

The mtime check is a local convenience only: git does not preserve mtimes, so
it is not a commit-time staleness check. Use check-drawio-png.py for that.

This is a thin wrapper around the official draw.io Desktop CLI. It does not
modify the .drawio sources; scale and border are passed as CLI options.

Requirements:
    - draw.io Desktop installed (provides the `drawio` command).
    - On a headless Linux host, `xvfb-run` is also required.

Examples:
    python3 scripts/export-drawio.py --dry-run
    python3 scripts/export-drawio.py
    xvfb-run -a python3 scripts/export-drawio.py
    python3 scripts/export-drawio.py --force
    python3 scripts/export-drawio.py --scale 2 --border 10
    python3 scripts/export-drawio.py --timeout 60
"""

from __future__ import annotations

import argparse
import os
import shutil
import signal
import subprocess
import sys
import tempfile
from pathlib import Path

SKIP_DIRS = {".git", "target", "node_modules", ".venv", "__pycache__"}
DRAWIO_COMMANDS = ("drawio", "draw.io", "drawio-desktop")


def find_drawio() -> str | None:
    for command in DRAWIO_COMMANDS:
        path = shutil.which(command)
        if path:
            return path
    return None


def find_xvfb() -> str | None:
    return shutil.which("xvfb-run")


def has_display() -> bool:
    return bool(os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY"))


def drawio_files(root: Path):
    for path in sorted(root.rglob("*.drawio")):
        if any(part in SKIP_DIRS for part in path.parts):
            continue
        yield path


def is_up_to_date(source: Path, output: Path) -> bool:
    """Return True when the PNG exists, is non-empty, and is not older.

    This is intentionally a local mtime check, not a content/hash check; it
    prevents re-exporting every diagram when only a few sources changed.
    """
    if not output.exists() or output.stat().st_size == 0:
        return False
    return output.stat().st_mtime_ns >= source.stat().st_mtime_ns


def export_one(
    drawio: str,
    source: Path,
    *,
    scale: str,
    border: str,
    dry_run: bool,
    force: bool,
    xvfb: str | None,
    timeout: float,
) -> str:
    output = source.with_suffix(".png")
    if not force and is_up_to_date(source, output):
        print(f"skip (up to date): {output}")
        return "skipped"
    if dry_run:
        print(f"would export: {source} -> {output}")
        return "exported"

    # Write to a temporary file first so a failed export does not replace an
    # existing PNG with a partial file.
    output.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(
        prefix=f".{source.stem}.", suffix=".png", dir=output.parent
    )
    os.close(fd)
    tmp = Path(tmp_name)
    # draw.io CLI expects to create the output itself; remove the empty file
    # created by mkstemp so a failed export cannot leave a stale PNG behind.
    tmp.unlink()
    try:
        command = [
            drawio,
            "-x",
            "-f",
            "png",
            "-s",
            scale,
            "-b",
            border,
            "-o",
            str(tmp),
            str(source),
        ]
        if xvfb and not has_display():
            command = [xvfb, "-a", *command]

        print(f"export: {source} -> {output}")
        # Use a separate process group so a hung xvfb-run/drawio can be killed
        # together instead of leaving Xvfb or Electron children behind.
        process = subprocess.Popen(
            command,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=(os.name == "posix"),
        )
        try:
            stdout, stderr = process.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            if os.name == "posix":
                try:
                    os.killpg(process.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            else:
                process.kill()
            stdout, stderr = process.communicate()
            print(
                f"  failed: timed out after {timeout:g}s; killed process group",
                file=sys.stderr,
            )
            if stdout.strip():
                print(stdout.strip(), file=sys.stderr)
            if stderr.strip():
                print(stderr.strip(), file=sys.stderr)
            return "failed"
        if process.returncode != 0:
            print(f"  failed (exit {process.returncode})", file=sys.stderr)
            if stdout.strip():
                print(stdout.strip(), file=sys.stderr)
            if stderr.strip():
                print(stderr.strip(), file=sys.stderr)
            return "failed"
        if not tmp.exists() or tmp.stat().st_size == 0:
            print("  failed: no PNG produced", file=sys.stderr)
            return "failed"
        os.replace(tmp, output)
        return "exported"
    finally:
        if tmp.exists():
            tmp.unlink()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--root",
        type=Path,
        default=Path(__file__).resolve().parent.parent / "doc",
        help="directory to scan (default: doc/)",
    )
    parser.add_argument("--scale", default="2", help="export scale (default: 2)")
    parser.add_argument("--border", default="10", help="border width (default: 10)")
    parser.add_argument(
        "--timeout",
        type=float,
        default=120.0,
        help="seconds allowed per diagram before killing it (default: 120)",
    )
    parser.add_argument("--dry-run", action="store_true", help="list files only")
    parser.add_argument(
        "--force",
        action="store_true",
        help="export even when the PNG is newer than the .drawio file",
    )
    args = parser.parse_args()

    if args.timeout <= 0:
        parser.error("--timeout must be positive")
    root = args.root.resolve()
    if not root.is_dir():
        parser.error(f"not a directory: {root}")

    files = list(drawio_files(root))
    if not files:
        print(f"no .drawio files under {root}")
        return 0

    drawio = find_drawio()
    if not drawio and not args.dry_run:
        print(
            "drawio CLI not found. Install draw.io Desktop first; "
            "it provides the GUI and the CLI.",
            file=sys.stderr,
        )
        print(
            "Ubuntu: sudo snap install drawio  "
            "(or install the official .deb).",
            file=sys.stderr,
        )
        return 2

    xvfb = find_xvfb()
    if not args.dry_run and not has_display() and not xvfb:
        print(
            "no DISPLAY/WAYLAND_DISPLAY and no xvfb-run; "
            "draw.io Desktop needs a display for CLI export.",
            file=sys.stderr,
        )
        return 2

    counts = {"exported": 0, "skipped": 0, "failed": 0}
    failures: list[Path] = []
    for source in files:
        status = export_one(
            drawio or "drawio",
            source,
            scale=args.scale,
            border=args.border,
            dry_run=args.dry_run,
            force=args.force,
            xvfb=xvfb,
            timeout=args.timeout,
        )
        counts[status] += 1
        if status == "failed":
            failures.append(source)

    verb = "would export" if args.dry_run else "exported"
    print(
        f"{verb} {counts['exported']}, "
        f"up-to-date {counts['skipped']}, "
        f"failed {counts['failed']} "
        f"({len(files)} files)"
    )
    if failures:
        print("failed:", file=sys.stderr)
        for path in failures:
            print(f"  {path}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
