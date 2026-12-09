const { chromium } = require("playwright");
const fs = require("fs");
const shim = fs.readFileSync(__dirname + "/shim.js", "utf8");
(async () => {
  const b = await chromium.launch();
  const ctx = await b.newContext({ viewport: { width: 380, height: 560 } });
  await ctx.addInitScript(shim);
  const p = await ctx.newPage();
  const errs = []; p.on("pageerror", (e) => errs.push(String(e)));
  await p.goto("file://" + __dirname + "/../dist/index.html?view=user&login=alice&channel=alpha"); await p.waitForTimeout(2500);
  await p.fill(".uc-note-input", "любит котов"); await p.keyboard.press("Enter"); await p.waitForTimeout(800);
  await p.click('[title="Ещё действия"]'); await p.waitForTimeout(300);
  await p.screenshot({ path: "/tmp/card.png" });
  const notes = await p.evaluate(async () => (await window.__TAURI_INTERNALS__.invoke("core_call", { name: "settings.get", args: {} })).user_notes);
  console.log("notes", JSON.stringify(notes), errs);
  await b.close();
})();
