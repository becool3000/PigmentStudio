const {chromium}=require("playwright");
const assert=require("node:assert/strict");
(async()=>{
 const browser=await chromium.launch({channel:process.argv[2]||"chrome"});
 try {
  const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true});
  page.on("pageerror",console.error);
  await page.goto("http://127.0.0.1:8932/");
  await page.waitForFunction(()=>document.querySelector("footer").inert===false && navigator.serviceWorker.controller);
  const tap=s=>page.locator(s).tap();
  console.log(await page.locator("#colors button").evaluateAll(bs=>bs.map(b=>[b.title,b.style.backgroundColor])));
  assert.equal(await page.locator("#colors button").count(),6);
  await page.screenshot({path:"target/pocket.png"});
  await tap("#colors button:first-child");
  await tap("#colors button:nth-child(2)");
  await tap("canvas");
  await page.waitForSelector("#undo:enabled");
  const save=async()=>{
    await tap("#more");
    const [dl]=await Promise.all([page.waitForEvent("download"),tap("#save")]);
    return require("fs").readFileSync(await dl.path());
  };
  const painted=await save();
  assert.equal(painted.readUInt32BE(16),384);
  assert.equal(painted.readUInt32BE(20),576);
  for(const [width,height] of [[320,568],[844,390],[768,1024],[390,844]]){
    await page.setViewportSize({width,height});
    assert.ok(await page.evaluate(()=>document.body.scrollWidth<=innerWidth && document.body.scrollHeight<=innerHeight));
  }
  await page.context().setOffline(true);
  await page.reload();
  await page.waitForSelector("#undo:enabled");
  assert.ok((await save()).equals(painted));
  await tap("#undo");
  assert.ok(!(await save()).equals(painted));
  await tap("#clean");
  console.log("Pocket touch, PNG, rotation, offline restoration and undo passed");
 }finally{await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
