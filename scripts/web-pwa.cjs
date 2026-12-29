const {chromium}=require("playwright");
const assert=require("node:assert/strict");
(async()=>{
  const browser=await chromium.launch({channel:process.argv[2]||"chrome"});
  try {
    const context=await browser.newContext({isMobile:true,hasTouch:true,viewport:{width:390,height:844}});
    const page=await context.newPage();
    page.setDefaultTimeout(10000);
    page.on("pageerror",console.error);
    await page.goto("http://127.0.0.1:8931/");
    await page.waitForFunction(()=>window.pigment && navigator.serviceWorker.controller,null,{timeout:45000});
    const tap=s=>page.locator(s).first().tap();
    await tap("#menu-toggle");
    await page.getByText("Help",{exact:true}).tap();
    await tap("#install");
    await page.waitForSelector("#install-info[open]");
    await tap("#install-info button");
    await tap("#canvas");
    const depth=()=>page.evaluate(()=>window.pigment.painter.undo_depth());
    assert.equal(await depth(),1);
    for(const [width,height] of [[390,844],[844,390],[768,1024],[1024,768],[320,568],[1366,1024]]){
      await page.setViewportSize({width,height});
      const box=await page.locator("#canvas").boundingBox();
      console.log(width,height,box);
      assert.ok(box.width>=Math.min(width,height)*.65 && box.y+box.height<=height);
      assert.ok(await page.evaluate(()=>document.body.scrollWidth<=innerWidth));
      if(await page.locator("#tabs").isVisible()){
        await tap("#tabs [data-tab=pigments]");
        await tap("#pigments button");
        await tap("#tabs [data-tab=paint]");
      }
      await tap("#palette");
      await tap("#light-toggle");
      await tap("#light");
      await tap("#light-toggle");
    }
    const before=await depth();
    const fingerprint=()=>page.evaluate(async()=>{
      const painter=window.pigment.painter;
      const rgba=await painter.pixels(false);
      return rgba.reduce((sum,v)=>Math.imul(sum^v,16777619),1);
    });
    const painted=await fingerprint();
    await context.setOffline(true);
    await page.reload();
    await page.waitForFunction(()=>window.pigment,null,{timeout:45000});
    assert.ok(await depth()>0 && before>0);
    assert.equal(await fingerprint(),painted);
    await page.locator("#canvas").tap({position:{x:100,y:100}});
    assert.notEqual(await fingerprint(),painted);
    console.log("Offline reload and touch passed");
  } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1});
