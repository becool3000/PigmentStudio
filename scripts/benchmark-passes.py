"""Compare the same recorded passes on one persistent Studio device. Python 3.10+."""
import argparse
import gzip
import json
import subprocess
import tempfile
import time
from pathlib import Path

def run():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('studio', type=Path)
    parser.add_argument('recording', type=Path)
    parser.add_argument('--chunk', type=int, default=1024)
    parser.add_argument('--limit', type=int)
    parser.add_argument('--reference', type=Path)
    parser.add_argument('--runs',type=int,default=1,help='Pair count. The order alternates to reduce warm-up bias.')
    parser.add_argument('--output-dir',type=Path,help='New directory for visual comparisons and timings')
    args = parser.parse_args()
    if args.runs<1:
        parser.error('runs must be positive')
    if args.output_dir:
        args.output_dir.mkdir(parents=True)
    timings=[]
    if args.chunk<1:
        parser.error('chunk must be positive')
    with (gzip.open if args.recording.suffix=='.gz' else open)(args.recording,'rt',encoding='utf8') as file:
        rec = json.load(file)
    events = rec['events'][:args.limit]
    if rec.get('underlayer_path') or rec.get('lighting') or rec.get('tile'):
        parser.error('Use a standalone, default-lit, untiled recording without an underlayer.')
    with tempfile.TemporaryDirectory() as folder, subprocess.Popen(
        [str(args.studio.resolve()),'--serve'], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        encoding='utf8') as proc:
        def ask(op, **kwargs):
            print(json.dumps(dict(op=op,**kwargs),separators=(',',':')),file=proc.stdin,flush=True)
            response=json.loads(proc.stdout.readline())
            if not response['ok']:
                raise RuntimeError(response['error'])
            return response['data']
        try:
            ask('ping')
            expected=args.reference.read_bytes() if args.reference else None
            modes=('apply','bulk_apply')
            for index,mode in enumerate(mode for run in range(args.runs)
                                        for mode in (modes if run%2==0 else modes[::-1])):
                ask('load_recording',recording={**rec,'events':[]})
                out = (args.output_dir or Path(folder)).resolve()/f'{index+1:02}-{mode}.png'
                profiles=[]
                start=time.monotonic()
                chunk = args.chunk if mode=='apply' else max(1024,args.chunk)
                for i in range(0,len(events),chunk):
                    result=ask(mode,events=events[i:i+chunk],**({'profile':True} if mode=='bulk_apply' else {}))
                    if 'profile' in result:
                        profiles.append(result['profile'])
                ask('render',out=str(out))
                elapsed=time.monotonic()-start
                if expected is None:
                    expected=out.read_bytes()
                if out.read_bytes()!=expected:
                    raise RuntimeError('Different PNG for '+mode)
                totals={k:round(sum(p[k] for p in profiles),2) for k in profiles[0]
                        if k.endswith('_ms') and all(p[k] is not None for p in profiles)} if profiles else {}
                timings.append(dict(mode=mode,events=len(events),chunk=chunk,seconds=elapsed,profile=totals))
                if args.output_dir:
                    (args.output_dir/'timings.json').write_text(json.dumps(timings,indent=2),encoding='utf8')
                print(mode,len(events),'events',round(elapsed,3),'seconds with PNG',totals,flush=True)
        finally:
            proc.stdin.close()

if __name__=='__main__':
    run()
