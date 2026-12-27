"""python3 transfer.py /path/pixelpatch local-run foreign-run NEW-DIR
foreign-run needs input/ and original/out/ from resize.py on another OS.
Only copies data to NEW-DIR. No files in the two source runs are written.
"""
import json,sys,shutil,subprocess
from pathlib import Path
from resize import sha,compare,snapshot,dump
exe,local,foreign,work=map(lambda x:Path(x).resolve(),sys.argv[1:])
work.mkdir()
a=local/'original/out'
b=foreign/'original/out'
names=sorted(p.name for p in a.glob('*.png'))
assert len(names)==4 and sorted(p.name for p in b.glob('*.png'))==names
assert {p.name:sha(p) for p in (local/'input').glob('*.png')}=={p.name:sha(p) for p in (foreign/'input').glob('*.png')}
shutil.copytree(foreign/'input',work/'input')
shutil.copytree(b,work/'old')
results={n:compare(a/n,b/n) for n in names}
dump(work/'diff.json',results)
mismatch={n for n in names if results[n]['original']!=results[n]['compared']}
def execute(folder):
    args=['batch','-i','input','-o',folder,'--resize','61x47','--fit','exact','--format','png','--verify-existing','--json',
        '--contact-sheet',folder+'.png','--audit-report',folder+'.json']
    before=snapshot(work)
    proc=subprocess.run([str(exe),*args],cwd=work,capture_output=True)
    after=snapshot(work)
    assert all(after.get(k)==v for k,v in before.items())
    dump(work/(folder+'.snap.json'),dict(args=args,before=before,after=after,code=proc.returncode))
    (work/(folder+'.stdout')).write_bytes(proc.stdout)
    (work/(folder+'.stderr')).write_bytes(proc.stderr)
    data=json.loads(proc.stdout)
    print(folder,proc.returncode,data['verified_existing'],data['succeeded'],data['failed'])
    if folder=='old':
        assert proc.returncode==int(bool(mismatch)) and data['verified_existing']==4-len(mismatch)
        assert {Path(i['input']).name for i in data['items'] if i.get('error')}==mismatch
        if mismatch:assert after==before
    else:
        assert proc.returncode==0 and data['succeeded']==4
        assert all(sha(a/n)==sha(work/folder/n) for n in names)
execute('old')
execute('fresh')
print('PASS',sorted(mismatch))
