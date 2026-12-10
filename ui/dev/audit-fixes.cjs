// Проверка правок по аудиту удобства на стенде. Запуск: свежий slino-dev 8790, затем node ui/dev/audit-fixes.cjs
// (первый запуск проверяется отдельно: SLINO_DEV_FRESH=1 cargo run -p slino-dev -- 8791, затем node ui/dev/audit-fixes.cjs fresh)
const { chromium } = require("playwright");
const fs = require("fs");
const shim = fs.readFileSync(__dirname + "/shim.js", "utf8");
const base = "file://" + __dirname + "/../dist/index.html";
let fails = 0;
const ok = (c, what) => { console.log((c ? "OK   " : "FAIL ") + what); if (!c) fails++; };
(async () => {
  const b = await chromium.launch();
  const mk = async (w, h, url = "", ws) => {
    const c = await b.newContext({ viewport: { width: w, height: h } });
    if (ws) await c.addInitScript(`window.__SLINO_DEV_WS = "${ws}";`);
    await c.addInitScript(shim);
    const p = await c.newPage(); p.on("pageerror", (e) => console.log("PAGEERROR", String(e).slice(0, 200)));
    await p.goto(base + url); return p;
  };
  if (process.argv[2] === "fresh") {
    const p = await mk(420, 700, "", "ws://127.0.0.1:8791"); await p.waitForTimeout(2500);
    const t = (await p.innerText(".feed")).replace(/\s+/g, " ");
    ok(t.includes("Войдите в Twitch") && t.includes("Взять аккаунт из Leafyrino") && t.includes("Добавьте канал"), "К2: первый запуск — два шага: " + t.slice(0, 120));
    await p.screenshot({ path: "/tmp/audit-first-run.png" });
    const s = await mk(860, 640, "?view=settings", "ws://127.0.0.1:8791"); await s.waitForTimeout(1500);
    const nav = (await s.innerText(".set-nav, nav, aside").catch(() => "")).trim().split(/\n/)[0];
    ok(/Аккаунты/.test(nav), "В5: первый раздел настроек — " + nav);
    await b.close(); process.exit(fails ? 1 : 0);
  }
  const p = await mk(420, 700); await p.waitForTimeout(4500);
  // К3: 😊 открывает эмоуты и при тексте; ➤ только при тексте
  await p.fill(".input textarea", "текст ");
  ok(await p.locator(".input .send").count() === 1, "К3: ➤ видна при тексте");
  await p.click(".emote-btn"); await p.waitForTimeout(400);
  ok(await p.locator(".emotes-panel.open").count() === 1, "К3: 😊 открыл пикер, текст остался: " + (await p.inputValue(".input textarea")));
  // В4: поиск и недавние
  await p.fill(".emote-search", "cat"); await p.waitForTimeout(200);
  const found = await p.locator(".emotes-panel .emote-cell").count();
  ok(found >= 1, "В4: поиск эмоутов «cat» — " + found);
  await p.locator(".emotes-panel .emote-cell").first().click(); await p.fill(".emote-search", ""); await p.waitForTimeout(200);
  ok((await p.innerText(".emotes-panel")).toLowerCase().includes("недавние"), "В4: ряд «Недавние» после выбора");
  ok(await p.locator(".emotes-panel.open").count() === 1, "пикер не закрылся после выбора");
  await p.keyboard.press("Escape"); await p.fill(".input textarea", "");
  ok(await p.locator(".input .send").count() === 0, "К3: без текста ➤ нет");
  // К4: мёртвых кнопок нет
  await p.click(".pin"); await p.waitForTimeout(400);
  ok(!(await p.innerText(".pin-wrap")).includes("Клип"), "К4: нет кнопки «Клип»");
  await p.mouse.click(200, 400); await p.waitForTimeout(300);
  // М7: линия «до входа»
  ok(await p.locator(".history-line").count() === 1, "М7: линия «до входа» после недавних сообщений");
  // Д7: Esc закрывает ответ и после клика по ленте
  await p.locator(".line").nth(-2).click({ button: "right" }); await p.waitForTimeout(300);
  await p.click("text=Ответить"); await p.waitForTimeout(300);
  await p.mouse.click(200, 300); await p.keyboard.press("Escape"); await p.waitForTimeout(200);
  ok(await p.locator(".reply-bar:not(.conn-bar):not(.upload-bar)").count() === 0, "Д7: Esc закрыл ответ без фокуса в поле");
  // В2: список уведомлений по ПКМ, «Прочитать все»
  await p.waitForTimeout(3000);
  await p.click(".notify-btn", { button: "right" }); await p.waitForTimeout(300);
  const nl = (await p.innerText(".notify-list").catch(() => "")).replace(/\s+/g, " ");
  ok(nl.includes("Прочитать все"), "В2: список уведомлений: " + nl.slice(0, 100));
  await p.screenshot({ path: "/tmp/audit-notify-list.png" });
  await p.click(".notify-list .mini").catch(() => {}); await p.waitForTimeout(300);
  ok(await p.locator(".notify-btn.idle").count() === 1, "В2: после «Прочитать все» индикатор погас");
  // Д3: связи хватает — плашки нет
  ok(await p.locator(".conn-bar").count() === 0, "Д3: при живой связи плашки нет");
  // Д10: тред с неизвестным корнем
  const t = await mk(420, 600, "?view=thread&channel=gamma&id=nope"); await t.waitForTimeout(1500);
  ok((await t.innerText("body")).includes("сообщение не найдено"), "Д10: тред без корня — понятная подпись");
  // Д2: карточка в отдельном окне у модератора (стенд: я модер)
  const u = await mk(380, 560, "?view=user&login=carl&channel=gamma"); await u.waitForTimeout(2500);
  const card = (await u.innerText("body")).replace(/\s+/g, " ");
  ok(/10m|10 мин|Бан|бан/.test(card), "Д2: кнопки модерации в отдельной карточке: " + card.slice(0, 160));
  // В7, В8, Д5 в настройках
  const s = await mk(860, 640, "?view=settings&section=watch_rules"); await s.waitForTimeout(1500);
  ok((await s.innerText("body")).includes("все отмеченные ("), "В7: «все отмеченные (N)» вместо «пусто»");
  await s.goto(base + "?view=settings&section=profiles"); await s.waitForTimeout(1500);
  const sel = (await s.locator(".set-select").evaluateAll((l) => l.map((x) => x.value))).slice(-2);
  ok(sel.length >= 2 && sel[0] !== sel[1], "В8: перенос — разные профили: " + sel.join(" → "));
  await b.close();
  console.log(fails ? `ПРОВАЛОВ: ${fails}` : "Все проверки прошли");
  process.exit(fails ? 1 : 0);
})();
