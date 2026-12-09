// Части, не вошедшие в первый аудит
const { chromium } = require("playwright");
const fs = require("fs");
const shim = fs.readFileSync(__dirname + "/shim.js", "utf8");
const base = "file://" + __dirname + "/../dist/index.html";
(async () => {
  const b = await chromium.launch();
  const mk = async (w, h, url) => { const c = await b.newContext({ viewport: { width: w, height: h } }); await c.addInitScript(shim); const p = await c.newPage(); p.on("pageerror", (e) => console.log("PAGEERROR", String(e).slice(0, 150))); await p.goto(base + (url || "")); return p; };
  let n = 40; const shot = (p, name) => p.screenshot({ path: `/tmp/ux-${++n}-${name}.png` });
  const txt = async (p, s = "body") => (await p.innerText(s).catch(() => "—")).replace(/\s+/g, " ").slice(0, 300);
  const p = await mk(420, 700); await p.mouse.move(200, 20); await p.waitForTimeout(6000);
  // ответ: ПКМ → Ответить, полоса ответа
  await p.locator(".line").nth(-2).click({ button: "right" }); await p.waitForTimeout(300);
  await p.click("text=Ответить"); await p.waitForTimeout(400); await shot(p, "reply-bar");
  await p.keyboard.press("Escape");
  // свой закреп
  await p.click(".pin"); await p.waitForTimeout(500); await p.click("text=+ Свой закреп"); await p.waitForTimeout(300);
  await p.keyboard.type("правила: не спойлерить"); await p.keyboard.press("Enter"); await p.waitForTimeout(600);
  await shot(p, "own-pin-edit"); await p.mouse.click(200, 500); await p.waitForTimeout(500); await shot(p, "own-pin");
  // переименование канала (F2 в списке)
  await p.click(".channel-select"); await p.waitForTimeout(400);
  await p.locator(".ch-row").first().click({ button: "right" }); await p.waitForTimeout(300);
  await p.click("text=Переименовать…").catch(() => {}); await p.waitForTimeout(300);
  await p.keyboard.type("Шахматы"); await p.keyboard.press("Enter"); await p.waitForTimeout(600); await shot(p, "renamed");
  // создание профиля из панели
  await p.click(".prof-add, button[title*='профиль'], .profiles button:last-child").catch(() => {}); await p.waitForTimeout(500); await shot(p, "profile-add");
  console.log("после + профиль:", await txt(p, ".channels-panel"));
  await p.keyboard.press("Escape"); await p.keyboard.press("Escape");
  // анонимный режим
  await p.click('[title="Меню канала"]'); await p.waitForTimeout(300); await p.click(".anon-row"); await p.waitForTimeout(800);
  await p.keyboard.press("Escape"); await shot(p, "anon-on");
  console.log("поле в анонимном:", await p.getAttribute(".input textarea", "placeholder"));
  await p.click('[title="Меню канала"]'); await p.click(".anon-row"); await p.waitForTimeout(800); await p.keyboard.press("Escape");
  // тред
  const t = await mk(420, 600, "?view=thread&channel=gamma&root=" + encodeURIComponent(await p.evaluate(() => document.querySelector(".line[data-id]")?.dataset.id)));
  await t.waitForTimeout(1500); await shot(t, "thread"); console.log("тред:", await txt(t));
  // отдельный чат
  const c = await mk(380, 520, "?view=chat&login=alpha"); await c.waitForTimeout(3000); await shot(c, "popout-chat"); console.log("отдельный чат:", await txt(c));
  // карточка модератора (стенд: я модер везде)
  const u = await mk(380, 560, "?view=user&login=carl&channel=gamma"); await u.waitForTimeout(2000); await shot(u, "card-mod"); console.log("карточка:", await txt(u));
  // настройки: игнор, цвета, заметки, условие
  const s = await mk(860, 640, "?view=settings&section=ignores"); await s.waitForTimeout(1200); await shot(s, "set-ignores");
  await s.goto(base + "?view=settings&section=user_colors"); await s.waitForTimeout(1000); await shot(s, "set-colors");
  await s.goto(base + "?view=settings&section=user_notes"); await s.waitForTimeout(1000); await shot(s, "set-notes");
  await s.goto(base + "?view=settings&section=watch_rules"); await s.waitForTimeout(1000);
  await s.click("text=Условие").catch(() => {}); await s.waitForTimeout(500); await shot(s, "set-condition");
  await s.goto(base + "?view=settings&section=accounts"); await s.waitForTimeout(1000);
  await s.click("text=Импорт из Leafyrino"); await s.waitForTimeout(1200); await shot(s, "set-import");
  console.log("импорт:", await txt(s, ".set-main, main, body"));
  await s.goto(base + "?view=settings"); await s.waitForTimeout(800); await s.fill("input[placeholder^='Поиск']", "цвет"); await s.waitForTimeout(500); await shot(s, "set-search");
  // клавиатура: Tab по главному окну
  for (let i = 0; i < 6; i++) await p.keyboard.press("Tab");
  await shot(p, "keyboard-focus");
  console.log("фокус:", await p.evaluate(() => document.activeElement?.outerHTML.slice(0, 120)));
  await b.close();
})();
