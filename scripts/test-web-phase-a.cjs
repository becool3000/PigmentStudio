// Run with Playwright against a locally served wasm-pack build.
const { chromium } = require("playwright");
const assert = require("node:assert/strict");

(async () => {
  const browser = await chromium.launch({ channel: process.argv[2] || "chrome" });
  try {
    const page = await browser.newPage({ viewport: { width: 1400, height: 900 } });
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    await page.goto("http://127.0.0.1:8931/");
    await page.waitForFunction(() => window.pigment);
    const result = await page.evaluate(async () => {
      const { painter: p } = window.pigment;
      const c = document.querySelector("#canvas");
      const b = c.getBoundingClientRect();
      const frame = () => new Promise(requestAnimationFrame);
      const idle = async () => {
        for (let i = 0; i < 240 && !p.is_idle(); i++) await frame();
        if (!p.is_idle()) throw Error("GPU queue stalled");
        await frame();
      };
      const pixel = async () => (await p.pixels(false))[(512 * 1024 + 512) * 4];
      const blank = await pixel();
      await p.has_paint(false, 512, 512);
      if (p.fill_jar(false,512,512) != null) throw Error("Bare jar");
      if (await window.pigment.benchmark(.1) !== null) throw Error("Live speed test");
      p.begin(true, false, 512, 512, .7, performance.now());
      p.end();
      if (blank === await pixel()) throw Error("Stale capture");
      await idle();
      const move = "onpointerrawupdate" in window ? "pointerrawupdate" : "pointermove";
      // Synthetic events have no OS pointer to capture.
      c.setPointerCapture = () => {};
      function fire(kind, pressure, type = "pen", batch = []) {
        const opts = { pointerId: 91, pointerType: type, pressure, button: 0,
          clientX: b.x + b.width/2, clientY: b.y + b.height/2 };
        const ev = new PointerEvent(kind, opts);
        if (batch.length) Object.defineProperty(ev, "getCoalescedEvents", {
          value: () => batch.map(v => new PointerEvent(kind, {...opts, pressure:v}))
        });
        c.dispatchEvent(ev);
      }
      const sample = () => document.querySelector("#mixing [data-do=sample]").click();
      sample();
      fire("pointerdown", .001);
      fire(move, .3, "pen", [.1,.2,.3]);
      fire("pointerup", 0);
      for (let i=0; i<90 && !p.jars().length; i++) await frame();
      await idle();
      if (p.jars().length !== 4 || p.undo_depth() !== 2) throw Error("Duplicate or missing jar");
      sample();
      fire("pointerdown", .5);
      document.querySelector("#undo").click();
      document.querySelector("[data-do=clear]").click();
      c.dispatchEvent(new KeyboardEvent("keydown", {bubbles:true, key:"Escape"}));
      await p.has_paint(false,512,512);
      await idle();
      if (p.jars().length !== 4 || p.undo_depth() !== 2) throw Error("Pending jar race");
      fire("pointerdown", .7, "touch");
      fire("pointerup", 0, "touch");
      if (p.undo_depth() !== 3) throw Error("Touch disabled");
      p.undo();
      p.clear();
      await idle();
      p.clear();
      await idle();
      if (p.undo_depth() !== 1) throw Error("Undo retention exceeded budget");
      p.undo();
      await idle();
      if (p.undo_depth() || p.jars().length !== 4 || await pixel() !== blank)
        throw Error("Mismatched undo");
      p.begin(false,false,512,512,.65,performance.now());
      p.end();
      return [await pixel(),p.undo_depth()];
    });
    const opened = page.context().waitForEvent("page");
    await page.locator("[data-do=benchmark]").evaluate(el => el.click());
    const test = await opened;
    await test.waitForFunction(() => document.querySelector("#hud")?.textContent.includes("95 of 100"));
    console.log(await test.locator("#hud").textContent());
    await test.close();
    assert.deepEqual(await page.evaluate(async () => {
      const p = window.pigment.painter;
      return [(await p.pixels(false))[(512*1024+512)*4],p.undo_depth()];
    }), result);
    assert.deepEqual(errors, []);
    console.log("Capture, sampling, touch, undo budget and benchmark isolation passed.");
  } finally {
    await browser.close();
  }
})().catch(error => {console.error(error); process.exitCode = 1;});
