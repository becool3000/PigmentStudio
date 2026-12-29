"""Exercise real persistent Windows workers with a temporary queue and known outputs."""
import json
import subprocess
import sys
import tempfile
import time
from pathlib import Path

def check(exe, folder):
    manifest = folder / 'assets.json'
    def call(option, ok=True):
        proc = subprocess.run([exe, '--production'+option, manifest], capture_output=True,
                              encoding='utf8', timeout=180)
        assert (proc.returncode==0)==ok, (proc.stdout,proc.stderr)
        return json.loads(proc.stdout) if proc.stdout.strip() else {}
    line = dict(type='stroke',brush='round',surface='canvas',diameter=18,
                samples=[dict(x=x,y=x,pressure=0.8) for x in range(10,151,10)])
    mix = dict(type='set_mix',brush='round',recipe=[0,0,0,1,0,0,0,0])
    rec = dict(format='pigment-studio-recording-v3',canvas_width=160,canvas_height=160,
               events=[mix,line]*120)
    (folder/'paint.json').write_text(json.dumps(rec))
    jobs = [dict(out=f'ink{i}.png',mode=mode,bit_depth=depth)
            for i,(mode,depth) in enumerate([('color',8),('height',16),
                                              ('transparent',8),('color',8),('color',8)])]
    manifest.write_text(json.dumps(dict(shared_recording='paint.json',jobs=jobs,workers='auto')))
    call('-pause')
    with subprocess.Popen([exe,'--production',manifest],stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE,encoding='utf8') as p:
        try:
            for _ in range(200):
                if Path(str(manifest)+'.state.json').exists() or p.poll() is not None:
                    break
                time.sleep(.1)
            if p.poll() is not None:
                raise RuntimeError(p.communicate())
            assert call('-status')['status']=='paused'
            call('',ok=False)
            call('-resume')
            output, progress=p.communicate(timeout=240)
            print(progress,flush=True)
            assert p.returncode==0 and json.loads(output)['completed']==5,output
        finally:
            if p.poll() is None:
                p.kill()
    state=call('-status')
    print('worker samples', [r['stats'] for r in state['receipts'].values()])
    assert state['status']=='complete'
    first=folder/'ink0.png'
    last=folder/'ink4.png'
    assert first.read_bytes()==last.read_bytes()
    original=first.stat().st_mtime_ns
    last.unlink()
    assert call('')['completed']==5
    assert first.stat().st_mtime_ns==original and first.read_bytes()==last.read_bytes()
    last.write_bytes(b'broken')
    call('',ok=False)
    assert last.read_bytes()==b'broken' and call('-status')['status']=='blocked'
    print('Queue checks passed')

if __name__=='__main__':
    with tempfile.TemporaryDirectory() as temp:
        check(str(Path(sys.argv[1]).resolve()),Path(temp))
