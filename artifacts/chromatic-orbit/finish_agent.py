import json,subprocess,hashlib
import paint_agent as art

root=art.ROOT
p=subprocess.Popen([str(art.EXE),'--serve'],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=open(root/'stderr-final.txt','w'),text=True,encoding='utf-8')
def send(q,allow_error=False):
    p.stdin.write(json.dumps(q)+'\n');p.stdin.flush()
    raw=p.stdout.readline()
    if not raw:raise RuntimeError('Studio ended unexpectedly')
    r=json.loads(raw)
    with (root/'agent-transcript-final.jsonl').open('a',encoding='utf-8') as f:f.write(json.dumps({'request':q,'response':r})+'\n')
    if not r['ok'] and not allow_error:raise RuntimeError(r)
    return r.get('data',{}) if r['ok'] else r

try:
    send({'op':'load_recording','path':str(root/'phase-2.json')})
    send({'op':'capture','out':str(root/'before-undo-check.png')})
    art.events.clear();art.load([7]*4);art.line(70,1020,120,1020,12,'temporary-undo-check')
    revision=send({'op':'ping'})['revision']
    trial={'op':'apply_batch','id':'temporary-undo-check','name':'Temporary tool check','expected_revision':revision,'events':art.events.copy()}
    send(trial)
    send({'op':'undo_batch','expected_revision':revision+1,'id':'temporary-undo-check'})
    send({'op':'capture','out':str(root/'after-undo-check.png')})
    before=(root/'before-undo-check.png').read_bytes();after=(root/'after-undo-check.png').read_bytes()
    assert before==after,'Undo must restore exactly the original image'
    art.events.clear()
    art.load([11]*4,'palette_knife')
    for shift in [0,18,36]:art.line(216+shift,447,247+shift,477,24,'umber-knife-hatching','palette_knife',.62)
    art.load([15]*4)
    art.events.append({'type':'auto_flow','brush':'round','enabled':True})
    for y,length in [(239,76),(259,55),(279,33)]:art.line(687,y,687+length,y,7,'gold-ladder')
    art.events.append({'type':'auto_flow','brush':'round','enabled':False})
    art.events.append({'type':'save_swatch','slot':0,'surface':'canvas','x':650,'y':780})
    art.load([])
    art.events.append({'type':'service','brush':'round','action':{'kind':'dip_custom','slot':0}})
    art.line(497,960,552,960,8,'harvested-mix-accent')
    revision=send({'op':'ping'})['revision']
    final={'op':'apply_batch','id':'final-accents','name':'Knife texture, Auto Flow gold, harvested mix','expected_revision':revision,'events':art.events}
    first=send(final);retry=send(final)
    assert send({'op':'ping'})['revision']==revision+1,'Retry must not paint twice'
    send({'op':'brush_state'})
    for x,y in [(240,520),(565,455),(160,570),(695,239),(650,780),(525,960)]:send({'op':'inspect_pixel','x':x,'y':y})
    send({'op':'save_recording','path':str(root/'Chromatic Orbit.json')})
    send({'op':'render','out':str(root/'Chromatic Orbit.pigment')})
    send({'op':'capture','out':str(root/'Chromatic Orbit.png')})
    send({'op':'capture','out':str(root/'preview.png'),'max_edge':850})
    send({'op':'capture','out':str(root/'detail.png'),'region':{'x':130,'y':200,'width':640,'height':700}})
    send({'op':'capture','out':str(root/'palette.png'),'surface':'palette'})
    # Probes are isolated after saving the artwork. They do not edit the files.
    probes=[]
    probes.append(send({'op':'set_view','canvas_tilt_deg':[-30,25],'reflection_only':True},True))
    probes.append(send({'op':'apply','events':[{'type':'set_mix','brush':'round','recipe':[0,0,0,0,0,0,0,1],'clean':True,'sheen':'matte'}]},True))
    send({'op':'render','out':str(root/'probe-material.pigment')})
    (root/'tool-checks.json').write_text(json.dumps({'undo_image_byte_identical':True,'batch_retry_single_revision':True,'probes':probes},indent=2),encoding='utf-8')
    print(json.dumps({'saved':str(root/'Chromatic Orbit.pigment'),'undo_exact':True,'retry_idempotent':True}),flush=True)
finally:
    p.stdin.close();p.wait(timeout=120)
