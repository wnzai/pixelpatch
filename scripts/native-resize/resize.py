"""Usage: python3 resize.py /absolute/path/pixelpatch NEW_DIRECTORY [existing-inputs]
Use a fresh directory for every run. Optional existing-inputs contains the four fixtures.
"""
import hashlib, json, random, shutil, struct, subprocess, sys, zlib
from collections import Counter
from pathlib import Path
from pixels import png

def sha(p):
    return hashlib.sha256(p.read_bytes()).hexdigest()

def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind+data))

def encode(rows, alpha, level=6):
    w,h = len(rows[0]),len(rows)
    header = struct.pack(">IIBBBBB", w,h,8,6 if alpha else 2,0,0,0)
    data = b"".join(b"\0"+b"".join(bytes(v[:4 if alpha else 3]) for v in row) for row in rows)
    return b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",header)+chunk(b"IDAT",zlib.compress(data,level))+chunk(b"IEND",b"")

def snapshot(folder):
    return {str(p.relative_to(folder)):[sha(p),p.stat().st_size,p.stat().st_ino,p.stat().st_mtime_ns]
            for p in sorted(folder.rglob("*")) if p.is_file()}

def dump(path, value):
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False)+"\n")

def compare(a,b):
    x,y=png(a),png(b)
    assert (len(x),len(x[0]))==(len(y),len(y[0]))
    hist=[Counter() for _ in range(4)]
    changed=[]
    for j,(l,r) in enumerate(zip(x,y)):
        for i,(u,v) in enumerate(zip(l,r)):
            diff=[t-s for s,t in zip(u,v)]
            if any(diff): changed.append([i,j,diff])
            for c,d in enumerate(diff): hist[c][d]+=1
    return dict(size=[len(x[0]),len(x)],original=sha(a),compared=sha(b),bytes=[a.stat().st_size,b.stat().st_size],
                pixels=len(changed),max_abs=[max(map(abs,h)) for h in hist],hist=hist,examples=changed[:8])

def run(name,folder,expected,strict=True,occupied=False,human=False):
    prefix=logs/name
    sheet=folder.parent/("initial.png" if occupied else name+".png")
    report=folder.parent/("initial.json" if occupied else name+".json")
    args=["batch","-i","input","-o",str(folder.relative_to(root)),"--resize","61x47","--fit","exact",
          "--format","png","--contact-sheet",str(sheet.relative_to(root)),"--audit-report",str(report.relative_to(root))]
    if strict: args.append("--verify-existing")
    if not human: args.append("--json")
    before=snapshot(root)
    proc=subprocess.run([str(binary),*args],cwd=root,capture_output=True)
    after=snapshot(root)
    dump(prefix.with_suffix(".args.json"),args)
    for ext,data in [("stdout",proc.stdout),("stderr",proc.stderr)]:
        prefix.with_suffix("."+ext).write_bytes(data)
    dump(prefix.with_suffix(".snap.json"),dict(before=before,after=after,exit=proc.returncode))
    assert all(after.get(k)==v for k,v in before.items()),name
    assert snapshot(src)==inputs
    assert proc.returncode==(1 if expected is None or expected[-1] else 0),name
    if proc.returncode:
        assert after==before,name
    else:
        assert sheet.is_file() and report.is_file()
    if expected is not None and not human:
        summary=json.loads(proc.stdout)
        counts=[summary.get(key) for key in ["succeeded","verified_existing","skipped","failed"]]
        assert counts==expected,(name,counts)
        if expected[-1]:
            errors=[item for item in summary["items"] if item.get("error")]
            assert len(errors)==expected[-1]
            assert sum("output bytes differ" in item["error"] for item in errors)==(2 if name=="both" else expected[-1]-1 if name=="rollback" else expected[-1])
            if name=="both":
                assert Path(errors[0]["input"]).as_posix()=="input/down-rgb.png" and "Not published" in errors[0]["error"]
    if occupied:
        assert all(k in proc.stderr for k in [b"--contact-sheet",b"--audit-report",b"--verify-existing"])
    print(name,proc.returncode,expected,proc.stderr.decode().strip().replace("\n"," | "),flush=True)

if __name__=="__main__":
    binary,root=map(lambda x:Path(x).resolve(),sys.argv[1:3])
    root.mkdir()
    logs=root/"logs"
    logs.mkdir()
    src=root/"input"
    src.mkdir()
    rng=random.Random(51733)
    for label,w,h in [("up",17,13),("down",131,109)]:
        for mode in ["rgb","rgba"]:
            path=src/f"{label}-{mode}.png"
            if len(sys.argv)>3:
                shutil.copyfile(Path(sys.argv[3])/path.name,path)
            else:
                rows=[[(rng.randrange(256),rng.randrange(256),rng.randrange(256),(x*37+y*19)%256)
                       for x in range(w)] for y in range(h)]
                path.write_bytes(encode(rows,mode=="rgba"))
    inputs=snapshot(src)
    dump(logs/"inputs.json",inputs)
    old=root/"original"/"out"
    old.parent.mkdir()
    run("initial",old,[4,None,0,0],False)
    baseline=snapshot(old.parent)
    run("occupied",old,None,occupied=True)
    run("identical",old,[0,4,4,0])
    for f in old.glob("*.png"):
        rows=png(f)
        assert (len(rows[0]),len(rows))==(61,47)
        assert any(v[3]<255 for r in rows for v in r)==("rgba" in f.name)
    for case in ["pixel","encoding","both"]:
        folder=root/case/"out"
        shutil.copytree(old,folder)
        for f in sorted(folder.glob("*.png")):
            rows=png(f)
            if case=="both":
                if f.name=="down-rgb.png":
                    f.unlink()
                    continue
                if f.name=="down-rgba.png":continue
            if case=="pixel" or (case=="both" and "rgba" in f.name):
                v=rows[23][30]
                rows[23][30]=(v[0]+(1 if v[0]<255 else -1),*v[1:])
            simulated = encode(rows,True,0 if case=="pixel" else 9)
            if simulated == (old/f.name).read_bytes():
                simulated = encode(rows,True,0)
            f.write_bytes(simulated)
        differences={f.name:compare(old/f.name,f) for f in sorted(folder.glob("*.png"))}
        dump(logs/(case+"-diff.json"),differences)
        if case!="both":
            assert all(d["pixels"]==(1 if case=="pixel" else 0) and d["original"]!=d["compared"] for d in differences.values())
        else:
            assert [v["pixels"] for v in differences.values()]==[0,0,1]
        run(case,folder,[0,1,1,3] if case=="both" else [0,0,0,4])
        run(case+"-human",folder,[0,1,1,3] if case=="both" else [0,0,0,4],human=True)
        if case!="both":run(case+"-skip",folder,[0,None,4,0],False)
        clean=root/case/"clean"
        run(case+"-recover",clean,[4,0,0,0])
        assert {k:v[0] for k,v in snapshot(clean).items()}=={k:v[0] for k,v in snapshot(old).items()}
    isolated=root/"one"/"out"
    shutil.copytree(old,isolated)
    f=isolated/"down-rgba.png"
    assert encode(png(f),True,0)==f.read_bytes()
    shutil.copyfile(root/"pixel"/"out"/f.name,f)
    assert f.stat().st_size==(old/f.name).stat().st_size
    run("one",isolated,[0,3,3,1])
    assert all(snapshot(old.parent)[k]==v for k,v in baseline.items())
    assert snapshot(src)==inputs
    print("PASS",sha(binary),snapshot(old))
