const { chromium } = require("playwright");
const assert = require("node:assert/strict");
const fs = require("node:fs");

(async () => {
  const browser = await chromium.launch({channel:process.argv[2] || "chrome"});
  try {
    const page = await browser.newPage({viewport:{width:1360,height:800}, reducedMotion:"reduce"});
    const errors = [], movies = [];
    page.on("pageerror",e=>errors.push(e.message));
    page.on("request",r=>{ if (r.url().endsWith(".mp4")) movies.push(r.url()); });
    await page.goto("http://127.0.0.1:8931/portfolio.html#assets");
    await page.waitForSelector("#sprites div");
    assert.deepEqual(movies,[]);
    assert.deepEqual(await page.locator("#choices a").evaluateAll(links=>links.map(a=>a.hash)),["#match","#train","#assets"]);
    assert.equal(await page.locator("#sprites div").count(),2);
    assert.equal(await page.textContent("#toggle"),"Play loops");
    await page.click("#prev");
    assert.equal(await page.textContent("#frame"),"32 / 32");
    await page.click("#next");
    assert.equal(await page.textContent("#frame"),"1 / 32");
    await page.click("#toggle");
    await page.waitForFunction(()=>document.querySelector("#frame").textContent!=="1 / 32");
    await page.click("#toggle");
    await page.screenshot({path:"target/portfolio.png"});
    await page.click("#background");
    await page.click("summary");
    await page.waitForFunction(()=>[...document.images].every(img=>img.naturalWidth===2048 && img.naturalHeight===1024));
    for (const name of ["lantern","reeds"]) {
      const [dl]=await Promise.all([page.waitForEvent("download"),page.click('#downloads a[href="portfolio/'+name+'.png"]')]);
      assert.ok(fs.readFileSync(await dl.path()).equals(fs.readFileSync("crates/pigment-web/www/portfolio/"+name+".png")));
    }
    await page.setViewportSize({width:375,height:800});
    assert.ok(await page.evaluate(()=>document.body.scrollWidth<=innerWidth));
    await page.setViewportSize({width:1360,height:800});
    for (const work of ["match","train"]) {
      await page.click('a[href="#'+work+'"]');
      await page.waitForFunction(id=>document.querySelector("video").poster.endsWith(id+".webp"),work);
      await page.click("#play");
      await page.waitForFunction(()=>document.querySelector("video").currentTime>.1);
      await page.selectOption("#speed select","2");
      await page.click("#play");
      assert.ok(await page.evaluate(()=>document.querySelector("video").paused && document.querySelector("video").playbackRate===2));
      console.log(work, await page.evaluate(()=>document.querySelector("video").duration));
    }
    assert.deepEqual(errors,[]);
    console.log("Sprite controls, download, mobile width and playback passed.");
  } finally {await browser.close();}
})().catch(e=>{console.error(e);process.exitCode=1;});
