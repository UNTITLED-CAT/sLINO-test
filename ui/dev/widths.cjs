// Скриншоты окна на разных ширинах и масштабах: /tmp/w-<ширина>-<масштаб>-<что>.png
const { chromium } = require("playwright");
const fs = require("fs");
const shim = fs.readFileSync(__dirname + "/shim.js", "utf8");
const base = "file://" + __dirname + "/../dist/index.html";
(async () => {
  const b = await chromium.launch();
  for (const [w, h, s] of [[320, 420, 1], [420, 760, 1.5], [800, 700, 1], [1200, 800, 1.25]]) {
    const ctx = await b.newContext({ viewport: { width: w, height: h }, deviceScaleFactor: s });
    await ctx.addInitScript(shim);
    const p = await ctx.newPage();
    await p.goto(base); await p.waitForTimeout(2500);
    const tag = `/tmp/w-${w}-${s}`;
    await p.screenshot({ path: `${tag}-main.png` });
    await p.click(".channel-select"); await p.waitForTimeout(500); await p.screenshot({ path: `${tag}-chans.png` });
    await p.keyboard.press("Escape"); await p.click(".channel-select"); await p.waitForTimeout(300);
    await p.click(".send"); await p.waitForTimeout(500); await p.screenshot({ path: `${tag}-emotes.png` });
    await ctx.close();
  }
  for (const [w, h] of [[560, 420], [860, 640]]) {
    const ctx = await b.newContext({ viewport: { width: w, height: h } });
    await ctx.addInitScript(shim);
    const p = await ctx.newPage();
    await p.goto(base + "?view=settings&section=watch_rules"); await p.waitForTimeout(2000);
    await p.screenshot({ path: `/tmp/w-settings-${w}.png` });
    await ctx.close();
  }
  await b.close();
})();
