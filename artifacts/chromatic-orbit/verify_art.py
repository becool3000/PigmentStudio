"""Check exported material data independently of the agent response fields."""
import json,mmap,struct,pathlib,subprocess,zipfile,hashlib
import paint_agent as art
root=art.ROOT

def decode(path):
    with open(path,'rb') as f, mmap.mmap(f.fileno(),0,access=mmap.ACCESS_READ) as data:
        assert data[:8]==b'PIGMENT3'
        n=struct.unpack_from('<I',data,8)[0]
        meta=json.loads(data[12:12+n]);pos=12+n;raw=bytearray()
        while pos<len(data):
            count=struct.unpack_from('<i',data,pos)[0];pos+=4
            if count>0:raw.extend(data[pos:pos+4]*count);pos+=4
            elif count<0: size=-count*4;raw.extend(data[pos:pos+size]);pos+=size
            else:raise ValueError('Zero run')
    return meta,raw

def sheen(p):
    mass=sum(p[:8])
    return None if mass<1e-6 else [p[8]/mass,p[9]/mass]

meta,raw=decode(root/'Chromatic Orbit.pigment')
w,h=meta['canvas_width'],meta['canvas_height'];stride=max(w,1024)
dry_start=stride*(h+256)*48
points=[]
for name,x,y in [('matte ochre',240,520),('satin red',565,455),('blue orbit',160,570),('high-gloss gold',695,239),('wet cyan/green mix',650,780),('harvested custom-jar accent',525,960),('eggshell earth crossbar',200,713)]:
    wet=struct.unpack_from('<12f',raw,(y*stride+x)*48)
    dry=struct.unpack_from('<12f',raw,dry_start+(y*w+x)*48)
    points.append({'label':name,'pixel':[x,y],'wet_mass':sum(wet[:8]),'dry_mass':sum(dry[:8]),'wet_sheen':sheen(wet),'dry_sheen':sheen(dry),'rendered_mass_weighted_sheen':sheen([a+b for a,b in zip(wet,dry)])})
del raw
_,probe=decode(root/'probe-material.pigment')
brush=struct.unpack_from('<12f',probe,len(probe)-1248)
probe_sheen=sheen(brush)
assert abs(probe_sheen[0]-.82)<.001 and abs(probe_sheen[1]-.26)<.001
del probe
result={'artwork_samples':points,'unsupported_set_mix_sheen_matte_actual_brush_sheen':probe_sheen,'finding':'The unrecognized sheen field was silently ignored; set_mix used slot 19 catalog gloss.'}
(root/'material-verification.json').write_text(json.dumps(result,indent=2),encoding='utf-8')
print(json.dumps(result,indent=2),flush=True)
r=subprocess.run([str(art.EXE),'--render',str(root/'Chromatic Orbit.json'),'--out',str(root/'replay.png')],capture_output=True,text=True)
assert r.returncode==0,(r.stdout,r.stderr)
from PIL import Image
original=Image.open(root/'Chromatic Orbit.png').convert('RGBA');replay=Image.open(root/'replay.png').convert('RGBA')
assert original.size==replay.size
same=original.tobytes()==replay.tobytes()
result['fresh_process_replay_pixel_identical']=same
assert same,'Replay changed image pixels'
(root/'material-verification.json').write_text(json.dumps(result,indent=2),encoding='utf-8')
with zipfile.ZipFile(root/'Chromatic Orbit.zip','w',compression=zipfile.ZIP_DEFLATED,compresslevel=6) as z:
    for name in ['Chromatic Orbit.pigment','Chromatic Orbit.json','Chromatic Orbit.png','material-verification.json','tool-checks.json','tool-audit.json']:z.write(root/name,arcname=name)
print(json.dumps({'replay_pixel_identical':same,'bundle_bytes':(root/'Chromatic Orbit.zip').stat().st_size}),flush=True)
