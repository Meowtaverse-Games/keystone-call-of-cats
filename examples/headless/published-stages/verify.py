#!/usr/bin/env python3
"""Replay the twelve published stages and print a Markdown table of goal frames."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
STAGES = [
    "move-01", "move-02", "move-03", "move-04", "move-05", "move-06",
    "sense-01", "sense-02", "dig-01", "dig-02", "dig-03", "dig-04",
]
SEEDS = [1, 2, 3, 4, 5]
# Documented in docs/published-stage-solutions.md. Still counts as a failure.
UNRESOLVED = {("dig-01", 1, "max_frames")}


def verify(binary, stage, env):
    scenario = HERE / f"{stage}.json"
    source = json.loads(scenario.read_text(encoding="utf-8"))
    if source["stage"] != stage or "ron_path" in source:
        raise ValueError("expected product stage selector")
    if source["seed_start"] != SEEDS[0] or source["seed_count"] != len(SEEDS):
        raise ValueError("expected seeds 1–5")

    report = ROOT / "target" / f"published-{stage}.json"
    report.unlink(missing_ok=True)
    subprocess.run(
        [binary, "--headless-verify", scenario, "--report", report],
        cwd=ROOT, env=env, stdout=subprocess.DEVNULL, check=True,
    )
    results = json.loads(report.read_text(encoding="utf-8"))["seeds"]
    if [row["seed"] for row in results] != SEEDS:
        raise ValueError("unexpected seeds in report")
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=ROOT / "target/release/keystone-cc")
    args = parser.parse_args()
    env = os.environ.copy()
    env.pop("DISPLAY", None)
    env.pop("WAYLAND_DISPLAY", None)
    (ROOT / "target").mkdir(exist_ok=True)

    print("| stage | cleared | seed 1 | seed 2 | seed 3 | seed 4 | seed 5 |")
    print("| --- | ---: | ---: | ---: | ---: | ---: | ---: |")
    success = True
    for stage in STAGES:
        try:
            results = verify(args.binary.resolve(), stage, env)
            frames = []
            cleared = 0
            for row in results:
                if row["cleared"] is True and row["goal_frame"] is not None:
                    frames.append(str(row["goal_frame"]))
                    cleared += 1
                else:
                    reason = row["termination"]
                    if (stage, row["seed"], reason) in UNRESOLVED:
                        reason += "（未解決として記録済み）"
                    frames.append(reason)
                    success = False
            count = f"{cleared}/{len(SEEDS)}"
        except (OSError, subprocess.CalledProcessError, ValueError, KeyError, TypeError) as exc:
            print(f"{stage}: {exc}", file=sys.stderr)
            success = False
            frames = ["–"] * len(SEEDS)
            count = "error"
        print(f"| {stage} | {count} | {' | '.join(frames)} |", flush=True)
    return 0 if success else 1


if __name__ == "__main__":
    sys.exit(main())
