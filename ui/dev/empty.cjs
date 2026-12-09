// Пустые состояния: профиль без каналов и тихий канал.
const { chromium } = require("playwright");
const fs = require("fs");
const shim = fs.readFileSync(__dirname + "/shim.js", "utf8");
(async () => {
  const b = await chromium.launch();
  const ctx = await b.newContext({ viewport: { width: 420, height: 600 } });
  await ctx.addInitScript(shim);
  const p = await ctx.newPage();
  await p.goto("file://" + __dirname + "/../dist/index.html"); await p.waitForTimeout(2000);
  await p.click(".channel-select"); await p.waitForTimeout(400);
  await p.locator("button", { hasText: "второй" }).first().click(); await p.waitForTimeout(1500);
  await p.screenshot({ path: "/tmp/e-noprofile.png" });
  await p.click(".channel-select"); await p.waitForTimeout(400);
  await p.screenshot({ path: "/tmp/e-noprofile-chans.png" });
  await b.close();
})();
