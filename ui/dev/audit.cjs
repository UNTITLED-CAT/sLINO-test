// Полная проверка окна на стенде: node dev/audit.cjs [шаг…]. Скриншоты в /tmp/audit-*.png.
const { chromium } = require("playwright");
const fs = require("fs");
const shim = fs.readFileSync(__dirname + "/shim.js", "utf8");
const page_url = "file://" + __dirname + "/../dist/index.html";
(async () => {
  const b = await chromium.launch();
  const ctx = await b.newContext({ viewport: { width: 420, height: 760 } });
  await ctx.addInitScript(shim);
  const p = await ctx.newPage();
  const log = [];
  p.on("pageerror", (e) => log.push("PAGEERROR " + e));
  p.on("console", (m) => (m.type() === "error" || m.type() === "warning") && log.push(m.type() + " " + m.text()));
  await p.goto(page_url);
  const shot = (n) => p.screenshot({ path: `/tmp/audit-${n}.png` });
  const steps = process.argv.slice(2);
  await p.waitForTimeout(4000);
  await shot("1-main");
  const info = await p.evaluate(() => ({
    msgs: document.querySelectorAll(".msg, .line, [data-id]").length,
    badgeImgs: document.querySelectorAll("img.badge-img").length,
    emoteImgs: document.querySelectorAll("img.emote, .emote img, img[class*=emote]").length,
    notify: document.querySelector(".notify-btn")?.getAttribute("title") ?? document.querySelector(".notify-btn")?.className,
    header: document.querySelector(".channel-select")?.innerText,
  }));
  console.log(JSON.stringify(info));
  for (const s of steps) {
    try { await eval(`(async () => { ${s} })()`); } catch (e) { console.log("STEP FAIL", s, String(e).slice(0, 200)); }
  }
  console.log("calls:", (await p.evaluate(() => window.__slinoDev.calls)).filter((c) => !c.startsWith("core_on")).join(" ").slice(0, 1500));
  console.log("windows:", JSON.stringify(await p.evaluate(() => window.__slinoDev.windows)));
  console.log("log:\n" + log.join("\n"));
  await b.close();
})();
