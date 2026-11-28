"""Versão única do 0spof em todos os pacotes.

    python scripts/version.py                # mostra a versão de cada arquivo
    python scripts/version.py 0.2.0          # grava 0.2.0 em todos (avisa se faltar a entrada
                                             # em crates/spof-core/src/patch_notes.json)
    python scripts/version.py --check v0.2.0 # CI: falha se algum arquivo não tiver essa versão
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CARGO = ROOT / "Cargo.toml"
TAURI = ROOT / "crates/spof-desktop/tauri.conf.json"
PUBSPEC = ROOT / "mobile/pubspec.yaml"
PATCH_NOTES = ROOT / "crates/spof-core/src/patch_notes.json"

SEMVER = re.compile(r"^\d+\.\d+\.\d+$")


def read_all() -> dict[str, str]:
    cargo = re.search(
        r'\[workspace\.package\]\s*\nversion = "([^"]+)"',
        CARGO.read_text(encoding="utf-8"),
    )
    tauri = json.loads(TAURI.read_text(encoding="utf-8")).get("version", "?")
    pubspec = re.search(r"^version:\s*([^+\s]+)", PUBSPEC.read_text(encoding="utf-8"), re.M)
    return {
        "Cargo.toml": cargo.group(1) if cargo else "?",
        "tauri.conf.json": tauri,
        "pubspec.yaml": pubspec.group(1) if pubspec else "?",
    }


def version_code(version: str) -> int:
    """versionCode do Android: precisa crescer a cada release (0.2.0 -> 200)."""
    major, minor, patch = (int(p) for p in version.split("."))
    return major * 10000 + minor * 100 + patch


def write_json_version(path: Path, version: str) -> None:
    data = json.loads(path.read_text(encoding="utf-8"))
    data["version"] = version
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def has_patch_notes(version: str) -> bool:
    try:
        entries = json.loads(PATCH_NOTES.read_text(encoding="utf-8"))
        return any(e.get("version") == version for e in entries)
    except (OSError, ValueError, AttributeError):
        return False


def warn_missing_patch_notes(version: str) -> None:
    """Aviso (não bloqueia): o teste de release do spof-core falha sem a entrada."""
    if not has_patch_notes(version):
        print(
            f"AVISO: falta a entrada {version} em {PATCH_NOTES.relative_to(ROOT)}; "
            "escreva as notas antes de lançar (o teste patch_notes do spof-core vai falhar).",
            file=sys.stderr,
        )


def write_all(version: str) -> None:
    text = CARGO.read_text(encoding="utf-8")
    text = re.sub(
        r'(\[workspace\.package\]\s*\nversion = ")[^"]+(")',
        rf"\g<1>{version}\g<2>",
        text,
    )
    CARGO.write_text(text, encoding="utf-8")
    write_json_version(TAURI, version)
    text = PUBSPEC.read_text(encoding="utf-8")
    text = re.sub(
        r"^version:.*$",
        f"version: {version}+{version_code(version)}",
        text,
        count=1,
        flags=re.M,
    )
    PUBSPEC.write_text(text, encoding="utf-8")


def main(args: list[str]) -> int:
    if not args:
        for name, version in read_all().items():
            print(f"{name:16} {version}")
        return 0

    if args[0] == "--check":
        if len(args) < 2:
            print("Uso: version.py --check vX.Y.Z", file=sys.stderr)
            return 1
        expected = args[1].removeprefix("v")
        wrong = {k: v for k, v in read_all().items() if v != expected}
        for name, version in wrong.items():
            print(f"{name}: {version} (esperado {expected})", file=sys.stderr)
        warn_missing_patch_notes(expected)
        return 1 if wrong else 0

    version = args[0].removeprefix("v")
    if not SEMVER.match(version):
        print(f"Versão inválida: {version} (use MAJOR.MINOR.PATCH)", file=sys.stderr)
        return 1

    warn_missing_patch_notes(version)
    write_all(version)
    for name, value in read_all().items():
        print(f"{name:16} {value}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
