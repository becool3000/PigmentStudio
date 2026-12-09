"""Paint Chromatic Orbit through Studio's public JSON-line agent interface."""
import json, math, pathlib, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent
EXE = ROOT.parents[1] / 'target/release/pigment-studio-ink.exe'
W,H = 900,1100
events=[]
counter=0

def load(slots, brush='round'):
    events.append({'type':'service','brush':brush,'action':{'kind':'wipe','fraction':0}})
    for slot in slots:
        events.append({'type':'service','brush':brush,'action':{'kind':'dip_rack','slot':slot}})

def stroke(points, diameter, group, brush='round', pressure=.9):
    global counter
    counter+=1
    e={'type':'stroke','id':f'{group}-{counter:03}','group':group,'surface':'canvas',
       'brush':brush,'diameter':diameter,'auto_follow':True,
       'samples':[{'x':min(W-.1,max(.1,x)),'y':min(H-.1,max(.1,y)),'pressure':pressure,'timestamp_ms':i*18} for i,(x,y) in enumerate(points)]}
    e[{'round':'round_pressure','flat':'bristle_sweep','filbert':'filbert_sweep','palette_knife':'knife_sweep','soft_mop':'mop_sweep'}[brush]]=True
    events.append(e)

def line(x1,y1,x2,y2,d,group,brush='round',pressure=.9):
    steps=max(2,int(math.hypot(x2-x1,y2-y1)/24))
    stroke([(x1+(x2-x1)*i/steps,y1+(y2-y1)*i/steps) for i in range(steps+1)],d,group,brush,pressure)

def arc(cx,cy,rx,ry,start,end,d,group,brush='round'):
    n=max(12,int(abs(end-start)/3))
    stroke([(cx+rx*math.cos(math.radians(start+(end-start)*i/n)),cy+ry*math.sin(math.radians(start+(end-start)*i/n))) for i in range(n+1)],d,group,brush)

def dry(): events.append({'type':'dry_canvas'})

def phase1():
    # Eggshell white and matte ochre combine in the reservoir, not RGB.
    for y in range(0,H+1,110):
        load([33,33,33,20]); line(0,y,W,y,270,'warm-ground')
    dry()
    # Large matte earth blocks anchor the open composition.
    load([20]*4)
    for y in range(260,700,70): line(105,y,390,y,135,'ochre-plane')
    load([13,13,13,0])
    for y in range(680,900,65): line(500,y,780,y,130,'sage-plane')
    dry()
    # Cadmium red satin disc, built from actual transferred dabs.
    for y in range(310,600,38):
        t=(y-455)/155
        span=math.sqrt(max(0,1-t*t))*150
        load([2]*4); line(565-span,y,565+span,y,72,'cadmium-sun')
    dry()
    # Blue gloss orbit, interrupted rather than a perfect closed ring.
    load([4,4,5,5]); arc(440,550,280,330,155,282,82,'blue-orbit')
    load([4,4,5,5]); arc(440,550,280,330,-42,80,75,'blue-orbit')
    dry()

def phase2():
    # A cool pink mixed in the brush; narrow, high-chroma diagonal ribbons.
    load([3,3,3,0]); stroke([(220,850),(310,743),(412,658),(503,579),(620,470),(756,311)],42,'magenta-vector')
    load([42]*4); arc(431,543,209,249,197,288,22,'violet-echo')
    load([43,43,1,0]); stroke([(210,324),(287,389),(344,475),(386,557),(412,646),(469,722)],38,'green-counterpoint')
    # Lay adjacent wet cyan/green and soften their contact with the actual Mop.
    load([4,4,0,0]); line(584,720,720,794,55,'cyan-mix')
    load([43,43,0,0]); line(583,760,709,827,49,'green-mix')
    load([], 'soft_mop'); line(600,758,699,807,42,'wet-blend','soft_mop',.35)
    dry()
    # Eggshell red-earth marks and high-gloss shell-gold accents.
    load([21]*4); line(150,713,320,713,19,'earth-crossbar')
    load([15]*4); arc(440,550,319,373,212,269,14,'gold-orbit')
    load([15]*4); line(624,612,763,532,12,'gold-ray')
    for x,y,r in [(185,230,17),(752,613,13),(633,920,22),(345,895,12),(452,202,9)]:
        load([15]*4); stroke([(x,y),(x+.8,y+.8)],r*2,'gold-points')
    # Earth-matte accents avoid making every finish reflective.
    load([24]*4); stroke([(155,925),(220,948),(296,944)],13,'umber-sign')
    load([30]*4); line(699,195,787,195,21,'sienna-tick')
    load([0]*4); line(557,405,602,394,13,'white-glint')

def run(phase):
    log=ROOT/f'agent-transcript-{phase}.jsonl'
    process=subprocess.Popen([str(EXE),'--serve'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(ROOT/f'stderr-{phase}.txt','w'),text=True,encoding='utf-8')
    def send(request):
        process.stdin.write(json.dumps(request)+'\n');process.stdin.flush()
        raw=process.stdout.readline()
        if not raw: raise RuntimeError(f'Studio stopped: {process.poll()}')
        response=json.loads(raw)
        with log.open('a',encoding='utf-8') as f:f.write(json.dumps({'request':request,'response':response})+'\n')
        if not response.get('ok'):raise RuntimeError(response)
        return response.get('data',{})
    try:
        if phase==1:
            rec={'format':'pigment-studio-recording-v3','canvas_width':W,'canvas_height':H,
                 'lighting':{'enabled':True,'impasto_depth':.32,'canvas_weave':.12,'specular_sheen':1.,'light_angle_deg':315.,'light_elevation_deg':45.},'events':[]}
            send({'op':'load_recording','recording':rec});phase1()
        else:
            send({'op':'load_recording','path':str(ROOT/'phase-1.json')});phase2()
        for i in range(0,len(events),28):
            state=send({'op':'ping'})
            send({'op':'apply_batch','id':f'phase-{phase}-{i}','name':f'Chromatic Orbit / pass {phase} / {i//28+1}','expected_revision':state['revision'],'events':events[i:i+28]})
        send({'op':'capture','out':str(ROOT/f'phase-{phase}.png'),'max_edge':1100})
        for x,y in [(180,470),(565,455),(173,435),(185,230),(655,792)]:
            send({'op':'inspect_pixel','x':x,'y':y})
        send({'op':'brush_state'})
        send({'op':'save_recording','path':str(ROOT/f'phase-{phase}.json')})
        if phase==2:
            send({'op':'render','out':str(ROOT/'Chromatic Orbit.pigment')})
            send({'op':'capture','out':str(ROOT/'Chromatic Orbit.png')})
            send({'op':'capture','out':str(ROOT/'detail.png'),'region':{'x':130,'y':200,'width':640,'height':700},'max_edge':700})
        print(json.dumps({'phase':phase,'events':len(events),'capture':str(ROOT/f'phase-{phase}.png')}),flush=True)
    finally:
        process.stdin.close();process.wait(timeout=120)

if __name__=='__main__':run(int(sys.argv[1]))
