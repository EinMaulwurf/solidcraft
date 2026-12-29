"""Summarize measured trials as Markdown. Report medians and observed ranges in ms."""
from pathlib import Path
import json
from statistics import median
import sys


def times(values, scale=1):
    values = [v / scale for v in values]
    return f"{median(values):.1f} ({min(values):.1f}–{max(values):.1f})"


def rows(path):
    return [json.loads(line) for line in Path(path).read_text().splitlines()]


def depth(storage):
    samples = rows(storage)
    print("| Policy | Edits | Separate saves (MB) | History (MB) | List ms |")
    print("|---|---:|---:|---:|---:|")
    for policy in ("full", "tenth"):
        trials = [r for r in samples if r["policy"] == policy]
        if sorted(t["pass"] for t in trials) != [1, 2, 3, 4]:
            raise ValueError("expected four trials")
        for group in zip(*(t["growth"] for t in trials), strict=True):
            metrics = {(g["edits"], g["copies"], g["bytes"]) for g in group}
            if len(metrics) != 1:
                raise ValueError("history changed across trials")
            edits, base, size = metrics.pop()
            listing = times([g["list_us"] for g in group], 1000)
            print(f"| {policy} | {edits} | {base / 1e6:.2f} | {size / 1e6:.2f} | {listing} |")
    print()
    print("| Policy | Edits | Store ms | Restore file ms |")
    print("|---|---|---:|---:|")
    for policy in ("full", "tenth"):
        trials = [r for r in samples if r["policy"] == policy]
        for lo, hi in [(1, 40), (161, 200), (1, 200)]:
            if any(len(r[k]) != 201 for r in trials for k in ("save_us", "restore_us")):
                raise ValueError("expected 201 versions per trial")
            save, restore = [times([v for t in trials for v in t[k][lo:hi + 1]], 1000)
                             for k in ("save_us", "restore_us")]
            print(f"| {policy} | {lo}–{hi} | {save} | {restore} |")


def main(storage, evaluation):
    archives = rows(storage)
    checks = rows(evaluation)
    cases = sorted({row["case"] for row in archives})
    if set(cases) != {row["case"] for row in checks}:
        raise ValueError("case sets differ")
    print("| Case | Policy | Bytes | Allocated KiB | Store ms | Restore file ms |")
    print("|---|---|---:|---:|---:|---:|")
    for case in cases:
        for policy in ("copies", "full", "mixed", "rebuild"):
            samples = [r for r in archives if r["case"] == case and r["policy"] == policy]
            if sorted(r["pass"] for r in samples) != list(range(1, 13)):
                raise ValueError("expected 12 trials")
            sizes = {r["bytes"] for r in samples}
            if len(sizes) != 1:
                raise ValueError("variable size across trials")
            allocated = median(r["allocated"] for r in samples) / 1024
            save, restore = [times([v for r in samples for v in r[key]], 1000) for key in ("save_us", "restore_us")]
            print(f'| {case} | {policy} | {sizes.pop():,} | {allocated:g} | {save} | {restore} |')
    print()
    print("| Case | Full eval ms | Rebuild eval ms | Matching reports |")
    print("|---|---:|---:|---:|")
    for case in cases:
        samples = [r for r in checks if r["case"] == case]
        full, rebuild = [times([r["ms"][mode] for r in samples]) for mode in ("full", "rebuild")]
        same = sum(r["bodies_match"] and r["total_match"] for r in samples)
        print(f"| {case} | {full} | {rebuild} | {same}/{len(samples)} |")


if __name__ == "__main__":
    if len(sys.argv) == 2:
        depth(sys.argv[1])
    else:
        main(*sys.argv[1:])
