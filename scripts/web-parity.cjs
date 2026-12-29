const {chromium} = require("playwright");
const fs = require("node:fs");
const path = require("node:path");
const root = path.resolve("target/parity");
const fixture = JSON.parse(fs.readFileSync(path.join(root, "case.json")));

(async () => {
  const browser = await chromium.launch({channel: process.argv[2] || "chrome"});
  try {
    const page = await browser.newPage();
    await page.route("**/reference/*", route => route.fulfill({
      path: path.join(root, path.basename(route.request().url()))
    }));
    await page.goto("http://127.0.0.1:8931/");
    await page.waitForFunction(() => window.pigment);
    console.log(await page.evaluate(async ({events,depth,loads}) => {
      const p = window.pigment.painter;
      for (const [op,i,arg] of events) {
        if (op === "stroke") {
          p.begin(true, !!i, 200, 200, .8, 1);
          if (!arg) p.extend(285,200,.8,45);
          p.end();
        } else if (op === "sample") {
          await p.has_paint(!!i,200,200);
          if ((p.fill_jar(!!i,200,200) ?? null) !== arg) throw Error("Jar mismatch");
        } else p[op](i);
        await p.pixels(!!i);
      }
      if (p.undo_depth() !== depth) throw Error("Undo depth " + p.undo_depth() + " expected " + depth);
      let maxChannel = 0, maxMass = 0;
      for (let i=0;i<6;i++) {
        const a = new Uint8Array(await (await fetch("/reference/"+i)).arrayBuffer());
        const b = i<4 ? await p.probe(i) : await p.pixels(i===5);
        if (a.length !== b.length) throw Error("Length mismatch " + i);
        if (i>=4) {
          for (let j=0;j<a.length;j++) maxChannel=Math.max(maxChannel,Math.abs(a[j]-b[j]));
        } else {
          const x=new Float32Array(a.buffer), y=new Float32Array(b.slice().buffer);
          for(let j=0;j<(i===0?loads:a.length)/4;j++) {
            if(j%16>=8) continue;
            const d=Math.abs(x[j]-y[j]);
            if (!(d<=1e-5*Math.max(1,Math.abs(x[j])))) throw Error([i,j,x[j],y[j]].join(" "));
            maxMass=Math.max(maxMass,d);
          }
        }
      }
      if(maxChannel>1 || p.take_errors().length) throw Error("Channel delta or GPU failure " + maxChannel);
      return {depth,maxChannel,maxMass};
    }, fixture));
  } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
