// Ежедневные задачи на заполненном стенде (slino-dev 8790)
const { chromium } = require("playwright");
const fs = require("fs");
const shim = fs.readFileSync(__dirname + "/shim.js", "utf8");
const base = "file://" + __dirname + "/../dist/index.html";
(async () => {
  const b = await chromium.launch();
  const ctx = await b.newContext({ viewport: { width: 420, height: 700 } });
  await ctx.addInitScript(shim);
  const p = await ctx.newPage();
  let n = 20; const shot = async (name, pg = p) => pg.screenshot({ path: `/tmp/ux-${++n}-${name}.png` });
  const t = async (sel) => (await p.innerText(sel).catch(() => "—")).replace(/\s+/g, " ").slice(0, 200);
  await p.goto(base); await p.mouse.move(200, 20); await p.waitForTimeout(6000);
  await shot("daily-main");
  // индикатор уведомлений: наведение и клик
  await p.hover(".notify-btn, [title*='уведом'], .sk-notify").catch(() => {});
  await p.waitForTimeout(500); await shot("notify-hover");
  console.log("title индикатора:", await p.evaluate(() => document.querySelector(".channel-select")?.previousElementSibling?.getAttribute("title")));
  // эмоут-пикер: клик по эмоуту
  await p.click(".send"); await p.waitForTimeout(500);
  await p.click(".emote-cell").catch(() => {}); await p.waitForTimeout(300);
  console.log("поле после клика по эмоуту:", await p.inputValue(".input textarea"));
  await shot("emote-picked");
  await p.click(".send").catch(() => {}); await p.waitForTimeout(300);
  console.log("после повторного клика по кнопке:", await p.inputValue(".input textarea"), "| тосты:", await t(".toasts, .toast"));
  await shot("after-send-button");
  // жёлтая полоса развёрнута
  await p.keyboard.press("Escape");
  await p.click(".pin").catch(() => {}); await p.waitForTimeout(600); await shot("pin-expanded");
  await p.mouse.click(200, 400); await p.waitForTimeout(400);
  // ПКМ по нику
  const nick = p.locator(".nick").last();
  await nick.click({ button: "right" }).catch(() => {}); await p.waitForTimeout(400);
  console.log("после ПКМ по нику:", await p.inputValue(".input textarea"));
  // ЛКМ по нику
  await p.locator(".nick").last().click().catch(() => {}); await p.waitForTimeout(600);
  console.log("окна:", await p.evaluate(() => window.__slinoDev.windows.map((w) => w.label)));
  // ПКМ по сообщению
  await p.locator(".line .body, .line .text, .line").nth(-2).click({ button: "right" }).catch(() => {}); await p.waitForTimeout(400);
  await shot("ctx-menu");
  await p.keyboard.press("Escape");
  // ширина и наведение: пауза
  await p.mouse.move(200, 400); await p.waitForTimeout(3000); await shot("hover-pause");
  await p.mouse.move(200, 20); await p.waitForTimeout(800); await shot("hover-left");
  // меню каналов: ПКМ по каналу
  await p.click(".channel-select"); await p.waitForTimeout(400);
  await p.locator(".ch-row").first().click({ button: "right" }); await p.waitForTimeout(400); await shot("channel-ctx");
  await p.keyboard.press("Escape"); await p.keyboard.press("Escape");
  // смена профиля
  await p.click(".channel-select"); await p.waitForTimeout(300);
  await shot("channels-panel");
  // поиск ⋮
  await p.keyboard.press("Escape");
  await p.click('[title="Меню канала"]'); await p.waitForTimeout(400); await shot("more");
  await b.close();
})();
