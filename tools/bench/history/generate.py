"""Generate local benchmark inputs using the released SolidCraft CLI and repository recipes."""
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[3]


def series(cli, directory, source, edits):
    directory.mkdir()
    recipe = {"commands": []}
    args = [cli, "run", "-", "--quiet", "--timings"]
    if source is not None and source.suffix == ".json":
        recipe = json.loads(source.read_text())
    elif source is not None:
        args += ["--in", str(source)]
    digits = len(str(len(edits) - 1))
    for index, commands in enumerate(edits):
        recipe["commands"].extend(commands)
        recipe["commands"].append({"command": "file.save_as", "params": {"path": str(directory / f"{index:0{digits}d}.sc")}})
    run = subprocess.run(args, input=json.dumps(recipe), text=True, capture_output=True)
    (directory / "run.log").write_text(run.stdout + run.stderr)
    if run.returncode:
        raise RuntimeError(run.stderr or run.stdout)
    print(directory.name, len(edits), "versions", flush=True)


def edit(feature, field, value):
    return {"command": "timeline.edit", "params": {"feature": feature, "set": {field: value}}}


def holes(cli, output):
    series(cli, output / "holes", ROOT / "examples/perf/large-assembly.json",
           [[]] + [[edit("Hole 0 0", "diameter", f"3.{n} mm")] for n in range(1, 8)])


def long_series(cli, output):
    # Alternate edits to the repeated part and to its placement. Keep the instance count fixed.
    changes = [[]]
    for i in range(100):
        column, row = divmod(i % 8, 4)
        diameter = 3.1 + (i // 8) * 0.1
        changes.append([edit(f"Hole {column * 5} {row}", "diameter", f"{diameter:.1f} mm")])
        changes.append([edit("Layers", "pattern.spacing1", f"{30 + (i + 1) / 10:.1f} mm")])
    series(cli, output / "long", ROOT / "examples/perf/large-assembly.json", changes)


def growing_series(cli, output):
    # One initial box and 200 additions. Leave gaps so each feature creates a separate body.
    changes = []
    for i in range(201):
        x, y = i % 15, i // 15
        changes.append([{"command": "solid.box", "params": {
            "corner": [12 * x, 12 * y, 0], "length": 10, "width": 10, "height": 10,
            "name": f"Block {i}"}}])
    series(cli, output / "growing", None, changes)


def main(cli, output, mode="short"):
    output = Path(output).resolve()
    output.mkdir()
    if mode == "long":
        return long_series(cli, output)
    if mode == "growing":
        return growing_series(cli, output)
    if mode != "short":
        raise ValueError("use short, long or growing")
    scenario = ROOT / "crates/ui-egui/tests/scenarios/acceptance_sensor_enclosure.json"
    changes = []
    for step in json.loads(scenario.read_text()):
        if step.get("call") == "engine.execute":
            if step["params"]["command"] == "file.save_as":
                break
            changes.append([step["params"]])
    assert len(changes) == 7
    series(cli, output / "enclosure", ROOT / "examples/acceptance/sensor_enclosure.json", [[], *changes])
    series(cli, output / "assembly", ROOT / "examples/perf/large-assembly.json",
           [[]] + [[edit("Layers", "pattern.spacing1", f"{n} mm")] for n in range(31, 38)])
    holes(cli, output)
    mesh = ROOT / "crates/engine/src/tests/fixtures/reconstruct-two-balls-0.70.0.sc"
    gauge = {"command": "solid.box", "params": {"corner": [500, 0, 0], "width": 10, "height": 10,
                                              "length": 10, "name": "Gauge"}}
    series(cli, output / "mesh", mesh, [[gauge]] + [[edit("Gauge", "height", f"{n} mm")] for n in range(11, 18)])


if __name__ == "__main__":
    main(*sys.argv[1:])
