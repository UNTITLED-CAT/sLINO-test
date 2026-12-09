// Первый запуск глазами нового пользователя. Стенд: SLINO_DEV_FRESH=1 slino-dev 8791
const { chromium } = require("playwright");
const fs = require("fs");
const shim = fs.readFileSync(__dirname + "/shim.js", "utf8");
const base = "file://" + __dirname + "/../dist/index.html";
(async () => {
  const b = await chromium.launch();
  const ctx = await b.newContext({ viewport: { width: 420, height: 700 } });
  await ctx.addInitScript("window.__SLINO_DEV_WS='ws://127.0.0.1:8791';" + shim);
  const p = await ctx.newPage();
  const log = (...a) => console.log(...a);
  let n = 0; const shot = async (name, pg = p) => pg.screenshot({ path: `/tmp/ux-${String(++n).padStart(2, "0")}-${name}.png` });
  await p.goto(base); await p.waitForTimeout(2000);
  await shot("first-start");
  log("текст:", (await p.innerText("body")).replace(/\s+/g, " ").slice(0, 300));
  // попытка написать
  await p.click(".input textarea").catch((e) => log("нет поля", e.message.slice(0, 60)));
  await p.keyboard.type("привет"); await p.keyboard.press("Enter"); await p.waitForTimeout(600);
  await shot("type-without-account");
  log("тосты:", await p.evaluate(() => [...document.querySelectorAll(".toast")].map((t) => t.innerText)));
  // настройки → аккаунты (отдельное окно)
  const s = await ctx.newPage();
  await s.setViewportSize({ width: 860, height: 640 });
  await s.goto(base + "?view=settings&section=accounts"); await s.waitForTimeout(1500);
  await shot("settings-accounts", s);
  log("аккаунты:", (await s.innerText("body")).replace(/\s+/g, " ").slice(0, 500));
  const ta = s.locator("textarea, input[type=text], input:not([type])").first();
  await ta.fill("username=bobr;user_id=777;client_id=dev;oauth_token=devtoken").catch(() => {});
  const add = s.locator("button", { hasText: /Добавить|Войти/ }).first();
  await add.click().catch((e) => log("нет кнопки добавить", e.message.slice(0, 60)));
  await s.waitForTimeout(1000);
  await shot("settings-after-login", s);
  log("после входа:", (await s.innerText("body")).replace(/\s+/g, " ").slice(0, 400));
  await s.goto(base + "?view=settings&section=profiles"); await s.waitForTimeout(1200);
  await shot("settings-profiles", s);
  await s.goto(base + "?view=settings&section=watch_rules"); await s.waitForTimeout(1200);
  await s.click("text=+ Добавить правило").catch(() => {}); await s.waitForTimeout(800);
  await shot("settings-rule-added", s);
  await s.goto(base + "?view=settings&section=highlights"); await s.waitForTimeout(1200);
  await shot("settings-highlights", s);
  await s.goto(base + "?view=settings&section=chat"); await s.waitForTimeout(1200);
  await shot("settings-chat", s);
  // главное окно: добавить канал
  await p.reload(); await p.waitForTimeout(1500);
  await shot("main-after-login");
  await p.click("text=Добавить канал").catch(() => p.click(".channel-select"));
  await p.waitForTimeout(500);
  await p.keyboard.type("alpha"); await p.waitForTimeout(1200);
  await shot("search-alpha");
  await p.keyboard.press("Enter"); await p.waitForTimeout(2500);
  await shot("channel-added");
  log("после добавления:", (await p.innerText("body")).replace(/\s+/g, " ").slice(0, 300));
  await p.fill(".input textarea", "всем привет"); await p.keyboard.press("Enter"); await p.waitForTimeout(1500);
  await shot("sent");
  log("тосты:", await p.evaluate(() => [...document.querySelectorAll(".toast")].map((t) => t.innerText)));
  await p.waitForTimeout(5000);
  await shot("chat-flow");
  await b.close();
})();
