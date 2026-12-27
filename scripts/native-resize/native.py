"""Additional replay with a missing image and the opposite platform's exports."""
import json, shutil, sys
from pathlib import Path
import resize

binary, local, foreign, work = [Path(v).resolve() for v in sys.argv[1:]]
work.mkdir()
resize.binary = binary
resize.root = work
resize.logs = work / "logs"
resize.logs.mkdir()
resize.src = work / "input"
shutil.copytree(foreign / "input", resize.src)
reference = local / "original/out"
old = work / "old"
shutil.copytree(foreign / "original/out", old)
mismatch = [p.name for p in sorted(old.glob("*.png")) if resize.sha(p) != resize.sha(reference / p.name)]
# The first staged image precedes all the foreign images in scan order.
shutil.copyfile(resize.src / "up-rgb.png", resize.src / "00-missing.png")
resize.inputs = resize.snapshot(resize.src)
if mismatch:
    resize.run("rollback", old, [0, 4 - len(mismatch), 4 - len(mismatch), 1 + len(mismatch)])
    result = json.loads((resize.logs / "rollback.stdout").read_bytes())
    assert "Not published" in result["items"][0]["error"]
    assert not (old / "00-missing.png").exists()
    assert not (work / "rollback.png").exists() and not (work / "rollback.json").exists()
    for item in result["items"][1:]:
        if item.get("error"):
            assert all(t in item["error"] for t in ("encoded bytes", "--output-dir", "--audit-report", "--contact-sheet"))
    resize.run("rollback-human", old, [0, 4 - len(mismatch), 4 - len(mismatch), 1 + len(mismatch)], human=True)
else:
    resize.run("partial", old, [1, 4, 4, 0])
resize.run("new", work / "new", [5, 0, 0, 0])
for p in sorted(reference.glob("*.png")):
    assert resize.sha(p) == resize.sha(work / "new" / p.name)
assert resize.sha(reference / "up-rgb.png") == resize.sha(work / "new/00-missing.png")
print("Missing image and new directory PASS", mismatch)
