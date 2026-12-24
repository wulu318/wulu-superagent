"""Check the release pipe. No helper, file edits, or real application launches."""
import json, subprocess, sys, time, statistics
from pathlib import Path

exe = str(Path(sys.argv[1]).resolve(strict=True))
def run(*events, fail=False):
    payload = ''.join(json.dumps(event)+'\n' for event in events)
    p = subprocess.run([exe],input=payload.encode(), capture_output=True, timeout=5)
    assert p.returncode == (2 if fail else 0)
    return [json.loads(line) for line in p.stdout.splitlines()]
start = dict(event='start', app='notepad.exe')
absent = dict(event='seen', seq=1, present=False)
allow = dict(event='allow', seq=2)
assert run(start, absent, dict(event='takeover'), allow, fail=True)[-1]['phase']=='manual'
assert run(start, absent, dict(event='seen',seq=2,present=True))[-1]['attempted'] is False
assert run(dict(event='start',app='x'*1025),fail=True)==[]
assert run(dict(event='start',app='x.exe',extra='secret'),fail=True)==[]
assert run(start,dict(event='stop'),dict(event='resume'),fail=True)[-1]['phase']=='stopped'
samples=[]
for i in range(32):
    t=time.perf_counter()
    frames=run(start,absent,allow,dict(event='launched',seq=3),dict(event='seen',seq=4,present=True))
    elapsed=(time.perf_counter()-t)*1000
    assert [f['phase'] for f in frames]==['observe','confirm','launch','verify','done']
    if i>=2: samples.append(elapsed)
print(json.dumps(dict(samples=30,median_ms=round(statistics.median(samples),3),p95_ms=round(sorted(samples)[28],3),bytes=Path(exe).stat().st_size)))
