"""Build a long-day benchmark only in a private copy. Never change the checkout."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]


def replace_once(path, old, new):
    text = path.read_text()
    if text.count(old) != 1:
        raise ValueError(f"unexpected source in {path}: {old}")
    path.write_text(text.replace(old, new))


def build(root, dest):
    dest.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(dir=dest) as wd:
        copy = Path(wd)
        for name in ("Cargo.toml", "Cargo.lock"):
            shutil.copyfile(root / name, copy / name)
        for name in ("crates", "examples", "benchmarks"):
            shutil.copytree(root / name, copy / name, ignore=shutil.ignore_patterns(
                "target", "results", "__pycache__", "*.journal", "*.key", "*.der"))
        src = copy / "examples/shanraq-http/src"
        replace_once(src / "api.rs", "const MAX_POSTINGS: usize = 1024;",
                     "const MAX_POSTINGS: usize = 65_536;")
        replace_once(src / "main.rs", "LIFETIME: Duration = Duration::from_secs(4);",
                     "LIFETIME: Duration = Duration::from_secs(90);")
        target = dest.parent / "target"
        subprocess.run(["cargo", "build", "--locked", "--offline", "--release", "-j2",
                        "-p", "shanraq-http", "--target-dir", str(target)], cwd=copy, check=True)
        shutil.copy2(target / "release/shanraq-http", dest / "server")


if __name__ == "__main__":
    build(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve())
