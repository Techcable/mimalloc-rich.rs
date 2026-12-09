import os
import shlex
import sys

from invoke import Collection, Exit, task

from scripts.update_mimalloc import main as update_mimalloc_main

HAS_COLORS: bool = (
    sys.stderr.isatty() or os.getenv("CLICOLOR_FORCE")
) and not os.getenv("NO_COLOR")


def apply_colors(msg: object, /, *, code: str) -> str:
    if HAS_COLORS:
        return f"\x1b[{code}m{msg}\x1b[0m"
    else:
        return str(msg)


def log_info(msg: object):
    print(
        apply_colors("INFO:", code="1;32"),
        apply_colors(msg, code="1"),
    )


@task
def test(ctx):
    check(ctx, format=False)
    ctx.run("cargo nextest run --workspace", pty=True)
    # needed because nextest doesn't support doctests
    ctx.run("cargo test --doc --workspace", pty=True)
    run_format(ctx, check=True)


DEFAULT_DOC_FEATURES = [
    "mimalloc-rich/nightly-doc",
    "mimalloc-rich/discouraged-declare-global-allocator",
]


@task
def check(ctx, format=True):
    clippy(ctx)
    ctx.run(
        "cargo +nightly doc --document-private-items --no-deps --workspace --features "
        + ",".join(DEFAULT_DOC_FEATURES)
    )
    ctx.run("cargo shear")
    ctx.run("cargo deny check")
    cargo_reedme(ctx, check=True)
    # by default, check formatting as well
    if format:
        run_format(ctx, check=True)


REEDME_SYNC_PKGS = ["mimalloc-rich"]


@task
def cargo_reedme(ctx, check=False):
    args = ["cargo", "reedme"]
    if check:
        args.append("--check")
    for pkg in REEDME_SYNC_PKGS:
        args.extend(("-p", pkg))
    ctx.run(shlex.join(args))


@task
def clippy(ctx):
    for features in [
        "",
        *(f"mimalloc-rich/force-mimalloc-v{x}" for x in [1, 2, 3]),
    ]:
        ctx.run(
            f"cargo clippy --workspace --all-targets --features={features}", pty=True
        )


@task(name="format")
def run_format(ctx, check=False):
    verb = "Checking" if check else "Fixing"
    log_info(f"{verb} formatting")
    maybe_check = " --check" if check else ""
    maybe_fix = " --fix" if not check else ""
    ctx.run("cargo +nightly fmt --all" + maybe_check)
    ctx.run("tombi format" + maybe_check)

    # need python format for invoke.py
    ctx.run("ruff format" + maybe_check)
    ctx.run("ruff check --select=I" + maybe_fix)  # works like isort
    check_spelling(ctx, fix=False)


# pinned to avoid update breakage
# keep in sync with CI
TYPOS_VER = "1.52.0"


@task(name="typos")
def check_spelling(ctx, fix=False):
    maybe_write = " --write-changes" if fix else ""
    ctx.run(f"uvx typos@{TYPOS_VER}" + maybe_write)


@task
def update_mimalloc(ctx, v2="", v3="", dry_run=False):
    """Update both mimalloc majors, or only the explicitly specified releases."""
    args = []
    for option, version in (("--v2", v2), ("--v3", v3)):
        if version:
            args.extend((option, version))
    if dry_run:
        args.append("--dry-run")
    if update_mimalloc_main(args):
        raise Exit(code=1)


ns = Collection(
    test, check, clippy, cargo_reedme, run_format, check_spelling, update_mimalloc
)
ns.configure(
    {
        "run": {
            "echo": True,
            "env": {"CLICOLOR_FORCE": "1" if HAS_COLORS else "0"},
        }
    }
)
