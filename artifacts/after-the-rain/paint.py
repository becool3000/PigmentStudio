"""Paint and test After the Rain using only Studio's public agent API."""
import json
import math
import pathlib
import random
import subprocess

from PIL import Image, ImageDraw

OUT = pathlib.Path(__file__).resolve().parent
EXE = OUT.parents[1] / 'target/release/pigment-studio-ink.exe'
W, H = 768, 640
rng = random.Random(502)
events = []
serial = 0
navy = [0,0,0,.10,.36,.04,0,.50]
blue = [.15,0,0,0,.64,.21,0,0]
violet = [.15,0,0,.39,.17,.29,0,0]
rose = [.30,0,.12,.58,0,0,0,0]
amber = [.28,0,.08,.03,0,0,.61,0]
mint = [.44,0,0,0,.44,0,.12,0]
cream = [.74,0,0,.02,0,0,.24,0]
ink = [0,0,0,.05,.12,.14,0,.69]

def event(kind, **fields):
    events.append(dict(type=kind, **fields))

def mix(recipe, material, brush='round', clean=True):
    event('set_mix', brush=brush, recipe=recipe, material=material, clean=clean)

def flow(enabled, brush='round'):
    event('auto_flow', brush=brush, enabled=enabled)

def stroke(points, diameter, group, brush='round', pressure=.94):
    global serial
    serial += 1
    path = [points[0]]
    for (a,b),(c,d) in zip(points,points[1:]):
        n = max(1, math.ceil(math.hypot(c-a,d-b)/24))
        path.extend((a+(c-a)*i/n,b+(d-b)*i/n) for i in range(1,n+1))
    mode = {'round':'round_pressure','flat':'bristle_sweep','palette_knife':'knife_sweep'}[brush]
    event('stroke', id=f'{group}-{serial}', group=group, surface='canvas', brush=brush,
          diameter=diameter, auto_follow=True, **{mode:True},
          samples=[dict(x=min(W-.01,max(.01,x)), y=min(H-.01,max(.01,y)), pressure=pressure,
                        timestamp_ms=i*18) for i,(x,y) in enumerate(path)])

def line(x1,y1,x2,y2,d,group,brush='round',pressure=.94):
    stroke([(x1,y1),(x2,y2)],d,group,brush,pressure)

def dry():
    event('dry_canvas')

def background():
    mix(navy,'matte')
    flow(True)
    for y in range(20,H+1,58):
        line(0,y,W,y,116,'midnight-ground')
    flow(False)
    dry()
    mix([.16,0,0,.27,.26,.31,0,0],'satin')
    flow(True)
    for y, width in [(214,121),(248,182),(277,214),(305,234)]:
        line(417-width,y,417+width,y,56,'violet-horizon',pressure=.72)
    flow(False)
    dry()

def city():
    # Distinct roofline, largely cool shadows, then thin lit edges and signs.
    buildings = [(34,126,66),(111,178,66),(181,95,63),(247,146,57),(304,198,56),
                 (369,239,49),(429,214,47),(480,178,53),(543,102,63),
                 (612,159,54),(669,85,49),(730,141,72)]
    mix(ink,'matte')
    flow(True)
    for x,roof,width in buildings:
        line(x,roof+width*.37,x,346,width,'building-silhouettes')
        line(x-width*.32,roof+8,x+width*.32,roof+8,19,'parapets')
    flow(False)
    dry()
    for color, material, subset in [(blue,'matte',buildings[:5]),(violet,'eggshell',buildings[6:])]:
        mix(color,material)
        flow(True)
        for x,roof,w in subset:
            line(x-w*.23,roof+13,x-w*.23,327,8,'facade-edges',pressure=.73)
            for y in range(roof+28,331,21):
                if rng.random()<.74:
                    a=x+rng.uniform(-w*.19,w*.03)
                    line(a,y,a+rng.uniform(6,20),y,4,'window-groups',pressure=.8)
        flow(False)
    mix(blue,'matte')
    flow(True)
    line(181,167,181,266,27,'matte-blue-wall')
    flow(False)
    dry()
    for color,finish,signs in [
        (rose,'gloss',[(95,248,122,248),(95,248,95,277),(95,277,121,277),(535,140,535,235),
                      (545,160,562,160),(545,181,567,181),(545,202,560,202)]),
        (mint,'satin',[(212,315,274,315),(254,232,276,232),(254,248,276,248),
                      (653,254,702,254),(678,254,678,301)]),
        (amber,'semi_gloss',[(328,309,376,309),(438,305,479,305),(589,276,633,276),
                             (595,294,628,294)])]:
        mix(color,finish)
        flow(True)
        for a,b,c,d in signs:
            line(a,b,c,d,7,'neon-signs')
        flow(False)
    mix(cream,'satin')
    flow(True)
    for x,y in [(105,258),(181,122),(257,319),(345,298),(398,328),(425,330),(459,296),(533,139),(623,268),(689,248)]:
        line(x,y,x+5,y,4,'sign-hotspots')
    line(371,348,475,348,5,'vanishing-line')
    flow(False)
    dry()

def rain_base():
    mix([.02,0,0,.09,.33,.12,0,.44],'matte')
    flow(True)
    for i in range(19):
        y=357+i*15
        x=rng.randint(12,555)
        line(x,y,min(767,x+rng.randint(85,340)),y+rng.uniform(-3,3),rng.randint(13,33),'pavement')
    flow(False)
    dry()

def reflections():
    mix(blue,'high_gloss')
    flow(True)
    for a,b,c,d,w in [(142,387,208,387,15),(142,411,225,411,19),(126,441,254,442,23),
                      (138,471,268,468,26),(107,501,283,496,22),(84,530,299,525,17),
                      (132,553,266,550,9),(197,571,303,570,6)]:
        line(a,b,c,d,w,'gloss-blue-puddle')
    flow(False)
    # Intimate brush mix of two materials, with the original color and sheen records preserved.
    for y,x,w in [(371,537,18),(395,502,24),(422,525,34),(449,489,48),(481,523,49),(513,479,64),(548,508,69),(589,468,78)]:
        mix(rose,'gloss')
        mix(violet,'matte',clean=False)
        line(x,y,x+w,y-1,12,'wet-magenta-blend')
    for slot,lane,mat in [(4,'left','high_gloss'),(0,'middle','satin'),(3,'right','matte')]:
        event('service',brush='flat',action={'kind':'dip_rack','slot':slot,'lane':lane},material=mat)
    for x,y in [(573,402),(596,445),(599,492),(625,547),(666,602)]:
        line(x-12,y,x+40,y+4,22,'split-lane-reflections','flat',.82)
    mix(amber,'gloss')
    flow(True)
    for i in range(17):
        y=356+i*13
        x=411 + rng.uniform(-20,22) - i*.9
        span=7+i*2.9+rng.uniform(0,17)
        line(x-span,y,x+span,y+rng.uniform(-2,2),3+i*.24,'amber-ladder')
    flow(False)
    event('save_swatch',slot=0,surface='canvas',x=530,y=449)
    event('service',brush='palette_knife',action={'kind':'dip_custom','slot':0})
    for x,y in [(340,540),(354,562),(364,582)]:
        line(x,y,x+34,y-2,7,'harvested-knife-flecks','palette_knife')
    mix(mint,'satin')
    flow(True)
    for i in range(30):
        y=rng.uniform(359,626)
        x=rng.choice([rng.uniform(10,100),rng.uniform(280,398),rng.uniform(651,755)])
        line(x,y,x+rng.uniform(4,24),y-.7,rng.choice([2,3,4]),'rain-glints',pressure=.75)
    flow(False)
    mix(cream,'semi_gloss')
    flow(True)
    for x,y,w in [(174,406,28),(201,467,32),(157,498,23),(389,460,19),(472,514,24),
                  (537,421,22),(588,477,15),(625,546,36),(688,606,25),(309,586,14)]:
        line(x,y,x+w,y-1,3,'white-water-glints')
    flow(False)

def run():
    with (OUT/'studio-stderr.txt').open('w') as err, (OUT/'agent-transcript.jsonl').open('w',encoding='utf8') as log:
        proc=subprocess.Popen([str(EXE),'--serve'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=err,text=True,encoding='utf8')
        def send(op, **fields):
            q=dict(op=op,**fields)
            proc.stdin.write(json.dumps(q)+'\n')
            proc.stdin.flush()
            raw=proc.stdout.readline()
            if not raw:
                raise RuntimeError(f'Studio stopped during {op}: {proc.poll()}')
            reply=json.loads(raw)
            log.write(json.dumps({'request':q,'response':reply})+'\n')
            log.flush()
            if not reply['ok']:
                raise RuntimeError(f'{op}: {reply}')
            return reply['data']
        try:
            send('load_recording',recording=dict(format='pigment-studio-recording-v3',canvas_width=W,canvas_height=H,
                lighting=dict(enabled=True,impasto_depth=.24,canvas_weave=.12,specular_sheen=1.,
                              light_angle_deg=315.,light_elevation_deg=45.,neural_gloss=True,canvas_tilt_deg=[0.,0.]),
                events=[]))
            for phase in [background,city,rain_base,reflections]:
                events.clear()
                phase()
                for i in range(0,len(events),24):
                    rev=send('ping')['revision']
                    send('apply_batch',id=f'{phase.__name__}-{i}',name=f'After the Rain / {phase.__name__}',
                         expected_revision=rev,events=events[i:i+24])
                print(f'{phase.__name__}: {len(events)} events',flush=True)
            angles=[[-45,-45],[0,-45],[45,-45],[-45,0],[0,0],[45,0],[-45,45],[0,45],[45,45]]
            points={'blue wall':(181,202),'blue puddle':(177,442),'wet blend':(518,449),'amber':(408,434)}
            def inspect():
                return {name:send('inspect_pixel',x=x,y=y) for name,(x,y) in points.items()}
            def sweep(phase):
                return send('tilt_sweep',out_dir=str(OUT/phase),angles_deg=angles,max_edge=576)
            wet=inspect()
            assert .44 < wet['wet blend']['wet_material']['reflection_strength'] < .50
            assert wet['blue puddle']['surface_material']['reflection_strength'] > .95
            assert wet['blue wall']['surface_material']['reflection_strength'] < .13
            brush=send('brush_state')
            jars=send('inspect_custom_jars')
            assert jars['jars'][0]['mass']>0
            before=send('ping')
            wet_sweep=sweep('before-dry')
            assert send('ping')==before
            send('apply_batch',id='final-dry',name='Lock dried surface',expected_revision=before['revision'],events=[dict(type='dry_canvas')])
            dried=inspect()
            dry_sweep=sweep('after-dry')
            for name in points:
                assert dried[name]['wet_total']==0
                assert abs(dried[name]['dry_total']-wet[name]['dry_total']-wet[name]['wet_total'])<.001
            send('capture',out=str(OUT/'After the Rain.png'))
            send('save_recording',path=str(OUT/'After the Rain.json'))
            send('render',out=str(OUT/'After the Rain.pigment'))
            (OUT/'inspection.json').write_text(json.dumps(dict(wet=wet,dried=dried,brushes=brush,jars=jars,
                wet_sweep=wet_sweep,dry_sweep=dry_sweep),indent=2))
        finally:
            proc.stdin.close()
            proc.wait(timeout=120)

    sheet=Image.new('RGB',(960,2*(3*138+28)), '#101722')
    label=ImageDraw.Draw(sheet)
    comparisons=[]
    for phase_index,phase in enumerate(('before-dry','after-dry')):
        offset=phase_index*(3*138+28)
        label.text((14,offset+7),phase.replace('-',' ').upper()+' / REFLECTION ONLY',fill='#c7d9ed')
        for i,(yaw,pitch) in enumerate(angles):
            img=Image.open(OUT/phase/f'view-{i:02}-reflection.png').convert('RGB')
            img.thumbnail((300,113))
            x,y=(i%3)*320+10, offset+(i//3)*138+28
            sheet.paste(img,(x+(300-img.width)//2,y))
            label.text((x+75,y+115),f'Yaw {yaw:+} / pitch {pitch:+}',fill='#c7d9ed')
            if phase_index:
                delta=[]
                for kind in ('lit','reflection'):
                    a=Image.open(OUT/'before-dry'/f'view-{i:02}-{kind}.png').tobytes()
                    b=Image.open(OUT/'after-dry'/f'view-{i:02}-{kind}.png').tobytes()
                    delta.append(max(abs(x-y) for x,y in zip(a,b)))
                assert max(delta) <= 1, (yaw,pitch,delta)
                comparisons.append(dict(angle=[yaw,pitch],lit_max_delta=delta[0],reflection_max_delta=delta[1]))
    sheet.save(OUT/'Reflection contact sheet.png')
    (OUT/'dry-comparison.json').write_text(json.dumps(comparisons,indent=2))
    print('Drying deltas:', comparisons,flush=True)
    replay = OUT/'replay.png'
    subprocess.run([str(EXE),'--render',str(OUT/'After the Rain.json'),'--out',str(replay)],check=True)
    assert Image.open(replay).tobytes() == Image.open(OUT/'After the Rain.png').tobytes()
    print('Fresh replay matches the final canvas pixel for pixel',flush=True)

if __name__=='__main__':
    run()
