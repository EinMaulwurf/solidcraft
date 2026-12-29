"""Exercise the headless branch workflow with real engine saves. Run with Python 3.11+."""
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from evaluate import review


def workflow(bench, cli, work, geometry=False):
    history = work / "history"
    env = dict(os.environ, HOME=str(work), SOLIDCRAFT_CLI=cli)

    def run(*args, commands=None, refuse=False):
        result = subprocess.run(args, env=env, text=True, capture_output=True,
                                input=json.dumps({"commands": commands}) if commands else None)
        if bool(result.returncode) != refuse:
            raise RuntimeError(f"{args}: {result.stderr} {result.stdout}")
        return result.stdout.strip()

    def call(command, *args, refuse=False):
        return run(bench, command, history, *args, refuse=refuse)

    def refs():
        return json.loads(call("refs"))

    def reject(*args):
        before = refs()
        call(*args, refuse=True)
        assert refs() == before, args

    original = work / "Block.sc"
    run(cli, "run", "-", "--save", original, "--quiet", commands=[
        {"command": "parameters.add", "params": {"name": "span", "expression": "10 mm"}},
        {"command": "parameters.add", "params": {"name": "rise", "expression": "5 mm"}},
        {"command": "solid.box", "params": {"length": "span", "width": 20, "height": "rise"}},
    ])
    root = call("save", "-", "Before agents", original)
    call("init", root)
    call("pin", "Original", root)

    def edit(branch, expr):
        call("branch", branch, root)
        directory = work / branch
        directory.mkdir()
        checkout = directory / original.name
        assert call("checkout", branch, checkout) == root
        assert checkout.read_bytes() == original.read_bytes()
        destination = directory / "edited"
        destination.mkdir()
        output = destination / original.name
        run(cli, "run", "--in", checkout, "--param", expr, "--save", output, "--quiet")
        return call("commit", branch, root, expr, output)

    wide = edit("width", "span=12 mm")
    tall = edit("height", "rise=8 mm")
    conflict = edit("other", "span=14 mm")
    diff = review(bench, cli, history, wide, tall)
    for side, volume in (("base", 10 * 20 * 5), ("left", 12 * 20 * 5), ("right", 10 * 20 * 8)):
        assert math.isclose(diff["measurements"][side]["total"]["volume_mm3"], volume)
    assert diff["base"] == root and not diff["features"]
    assert {row["key"] for row in diff["params"]} == {"rise", "span"}
    assert json.loads(call("compare", wide, conflict))["params"][0]["conflict"]
    reject("merge", "width", wide, "other", conflict)
    reject("merge", "width", root, "height", tall)
    reject("merge", "width", wide, "height", root)
    reject("merge", "Main", root, "width", wide)

    # Disjoint expressions can form a cycle even though both branches rebuild.
    x = edit("first", "span=rise")
    y = edit("second", "rise=span")
    assert json.loads(call("compare", x, y))["merge_error"] is None
    reject("merge", "first", x, "second", y)

    merged = call("merge", "width", wide, "height", tall)
    log = {row["id"]: row["commit"] for row in map(json.loads, call("log", merged).splitlines())}
    assert log[merged]["parents"] == [wide, tall]
    assert set(log) == {root, wide, tall, merged}
    assert refs()["heads"]["Main"] == root
    call("branch", "partial", root)
    picked = call("pick", "partial", root, "width", merged, "rise")
    entry = next(row["commit"] for row in map(json.loads, call("log", picked).splitlines()) if row["id"] == picked)
    assert entry["parents"] == [root] and entry["picked_from"] == merged
    assert call("base", picked, merged) == root
    diff = json.loads(call("compare", root, picked))
    assert [row["key"] for row in diff["params"]] == ["rise"]
    complete = call("merge", "partial", picked, "width", merged)
    assert not json.loads(call("compare", complete, merged))["params"]
    call("accept", "Main", root, "width", merged)
    result = work / "merged.sc"
    assert call("checkout", "Main", result) == merged
    body, = json.loads(run(cli, "eval", result))["bodies"]
    assert body["closed"] and math.isclose(body["volume_mm3"], 12 * 20 * 8)
    if geometry:
        report = json.loads(call("geometry", root, merged))
        assert (report["left"], report["right"]) == (root, merged), report
        assert not report["limited"] and not report["warnings"], report
        assert len(report["bodies"]) == 1, report
        change, = report["bodies"]
        assert change["change"] == "changed", report
        assert math.isclose(change["volume_a"], 10 * 20 * 5), report
        assert math.isclose(change["volume_b"], 12 * 20 * 8), report
        print(f"Geometry verified one changed body from {change['volume_a']:g} to "
              f"{change['volume_b']:g} mm³ at {report['tolerance']:g} mm tolerance.")
    reject("accept", "Main", merged, "height", tall)
    restored = call("revert", "width", merged, root)
    call("accept", "Main", merged, "width", restored)
    copy = work / "restored.sc"
    assert call("checkout", "Main", copy) == restored
    assert copy.read_bytes() == original.read_bytes()
    assert refs()["pins"]["Original"] == root
    report = json.loads(call("verify"))
    assert not report["errors"] and report["refs"] == refs()
    print("Verified protected Main, independent edits, refusals, 1,920 mm³ merge and exact restore.")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        workflow(*sys.argv[1:3], Path(directory), geometry=sys.argv[3:] == ["--geometry"])
