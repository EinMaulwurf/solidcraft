"""Review restored saves with an independent ZIP reader and fresh SolidCraft CLI processes."""
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import zipfile


def evaluate(cli, path):
    with tempfile.TemporaryDirectory() as home:
        env = dict(os.environ, HOME=home, XDG_CACHE_HOME=home, XDG_DATA_HOME=home, XDG_CONFIG_HOME=home)
        start = time.perf_counter_ns()
        run = subprocess.run([cli, "eval", path], capture_output=True, env=env, check=True, timeout=90)
        ms = (time.perf_counter_ns() - start) / 1e6
        return ms, json.loads(run.stdout)


def matches(a, b):
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(matches(v, b[k]) for k, v in a.items())
    if isinstance(a, list):
        return len(a) == len(b) and all(matches(u, v) for u, v in zip(a, b))
    if isinstance(a, float):
        return math.isclose(a, b, rel_tol=1e-8, abs_tol=1e-8)
    return a == b


def check(bench, cli, source, index, repeats):
    with tempfile.TemporaryDirectory() as temp:
        store = Path(temp, "history")
        paths = {}
        for mode, command in [("full", ["save", store, "-", "Original"]), ("rebuild", ["checkpoint", store, "-"])]:
            key = subprocess.check_output([bench, *command, source], text=True).strip()
            path = Path(temp, mode + ".sc")
            subprocess.run([bench, "restore", store, key, path], check=True)
            paths[mode] = path
            if mode == "full":
                if source.read_bytes() != path.read_bytes():
                    raise ValueError(f"{source} changed")
            else:
                with zipfile.ZipFile(source) as a, zipfile.ZipFile(path) as b:
                    names = {n for n in a.namelist() if not n.startswith("cache/")}
                    if set(b.namelist()) != names or any(a.read(n) != b.read(n) for n in names):
                        raise ValueError(f"{source} lost a part")
        for r in range(repeats):
            order = list(paths) if (index + r) % 2 == 0 else list(reversed(paths))
            times, reports = {}, {}
            for mode in order:
                times[mode], reports[mode] = evaluate(cli, paths[mode])
            full, rebuilt = reports["full"], reports["rebuild"]
            print(json.dumps(dict(case=source.parent.name, file=source.name, trial=r,
                                  bodies=full["body_count"], ms=times,
                                  bodies_match=matches(full["bodies"], rebuilt["bodies"]),
                                  total_match=matches(full["total"], rebuilt["total"]),
                                  volume=[x["total"].get("volume_mm3") for x in (full, rebuilt)])), flush=True)


if __name__ == "__main__":
    bench, cli, inputs, repeats = sys.argv[1:]
    for directory in sorted(Path(inputs).iterdir()):
        for i, file in enumerate(sorted(directory.glob("*.sc"))):
            check(bench, cli, file, i, int(repeats))
