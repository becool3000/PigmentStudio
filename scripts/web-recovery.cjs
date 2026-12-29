const {chromium} = require("playwright");
const assert = require("node:assert/strict");
(async()=>{
  const browser = await chromium.launch({channel:process.argv[2] || "chrome"});
  try {
    const page=await browser.newPage();
    page.on("pageerror",e=>console.error(e));
    await page.addInitScript(() => {
      const request = GPUAdapter.prototype.requestDevice;
      GPUAdapter.prototype.requestDevice = async function(...args) {
        const device = await request.apply(this,args);
        window.loseDevice = () => device.destroy();
        return device;
      };
    });
    await page.goto("http://127.0.0.1:8931/?compact");
    await page.waitForFunction(()=>window.pigment);
    const capture=()=>page.evaluate(async()=>{
      const p=window.pigment.painter;
      return [(await p.pixels(false)).reduce((s,v)=>Math.imul(s^v,16777619),1),p.undo_depth(),...(await p.probe(1))];
    });
    const blank=await capture();
    await page.evaluate(async()=>{
      const p=window.pigment.painter;
      if(document.querySelector("#canvas").width!==512) throw Error("Expected compact canvas");
      p.begin(true,true,200,120,.8,10);
      p.end();
      await p.has_paint(true,200,120);
      if(p.fill_jar(true,200,120)!==0)throw Error("Jar");
      p.pick_brush(1);
      p.dip_jar(0);
      p.set_size(52);
      p.begin(true,false,200,200,.8,20);
      p.extend(300,200,.6,56);
      p.end();
      p.clear();
      p.undo();
    });
    const painted=await capture();
    assert.notEqual(blank[0],painted[0]);
    await page.evaluate(()=>window.loseDevice());
    await page.waitForSelector("#notice button",{timeout:10000});
    page.once("dialog",dialog=>dialog.accept());
    await Promise.all([page.waitForEvent("load"),page.click("#notice button")]);
    await page.waitForFunction(()=>window.pigment);
    assert.deepEqual(await capture(),painted);
    const download=page.waitForEvent("download");
    await page.evaluate(()=>document.querySelector('[data-do="recording"]').click());
    await (await download).saveAs("target/web-handoff.json");
    await page.evaluate(async()=>{
      const p=window.pigment.painter;
      const png=await p.png(false);
      return Array.from(png);
    }).then(bytes=>require("node:fs").writeFileSync("target/web-handoff.png",Buffer.from(bytes)));
    console.log("Compact canvas, jar, undo and reload passed");
  } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
