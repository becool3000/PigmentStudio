const {chromium}=require("playwright");
const assert=require("node:assert/strict");
(async()=>{
 const browser=await chromium.launch({channel:process.argv[2]||"chrome"});
 try {
  for (const name of ["assets","watch"]) {
   const page=await browser.newPage({viewport:{width:1300,height:850}});
   page.on("pageerror",error=>console.error(error));
   await page.goto("http://127.0.0.1:8931/?"+name);
   await page.waitForSelector("#pause");
   await page.click("#pause");
   const progress=await page.textContent("#progress");
   await page.waitForTimeout(400);
   assert.equal(await page.textContent("#progress"),progress);
   await page.selectOption("#rate",{label:"4x"});
   await page.click("#pause");
   await page.waitForSelector("#playback",{state:"hidden",timeout:60000});
   console.log(name,await page.textContent("#progress"));
   assert.match(await page.textContent("#progress"),/^(\d+) \/ \1 /);
   await page.locator("#canvas").screenshot({path:"target/"+name+".png"});
   await page.close();
  }
  const page=await browser.newPage();
  await page.goto("http://127.0.0.1:8931/?watch");
  await page.waitForFunction(()=>document.querySelector("#progress")?.textContent);
  await page.click("#pause");
  await page.click("#take");
  await page.waitForSelector("#playback",{state:"hidden"});
  const depth=await page.evaluate(()=>window.pigment.painter.undo_depth());
  assert.ok(depth>0);
  await page.click("#undo");
  assert.equal(await page.evaluate(()=>window.pigment.painter.undo_depth()),depth-1);
  console.log("Takeover and undo passed");
 } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
