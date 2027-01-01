"""Require the same kernel limits as the compiled proof and CI launchers."""
from pathlib import Path
import subprocess


def require_limits():
    if not __debug__:
        raise SystemExit("transfer checks require Python assertions")
    guard = Path(__file__).resolve().parents[2] / "tools" / "ci-memory.sh"
    if subprocess.run(["bash", guard, "--require", "true"]).returncode:
        raise SystemExit(f"Run under bash {guard} python3 SCRIPT ...")
