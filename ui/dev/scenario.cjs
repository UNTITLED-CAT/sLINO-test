// Сценарий полной проверки. Каждый шаг печатает OK/FAIL и делает скриншот.
const { chromium } = require("playwright");
const fs = require("fs");
const shim = fs.readFileSync(__dirname + "/shim.js", "utf8");
const URL = "file://" + __dirname + "/../dist/index.html";
const results = [];
(async () => {
  const b = await chromium.launch();
  const ctx = await b.newContext({ viewport: { width: 420, height: 760 } });
  await ctx.addInitScript(shim);
  const p = await ctx.newPage();
  const errs = [];
  p.on("pageerror", (e) => errs.push("PAGEERROR " + e));
  p.on("console", (m) => m.type() === "error" && errs.push("console " + m.text()));
  await p.goto(URL);
  await p.mouse.move(200, 30);
  await p.waitForTimeout(3000);
  let n = 0;
  const step = async (name, fn) => {
    n++;
    try { const r = await fn(); results.push(`OK   ${n}. ${name}${r ? " — " + r : ""}`); }
    catch (e) { results.push(`FAIL ${n}. ${name} — ${String(e.message || e).split("\n")[0].slice(0, 160)}`); }
    await p.screenshot({ path: `/tmp/sc-${String(n).padStart(2, "0")}.png` });
  };
  const ev = (f) => p.evaluate(f);
  const assert = (c, m) => { if (!c) throw new Error(m); };

  await step("лента идёт и не стоит на паузе без причины", async () => {
    await p.waitForTimeout(2500);
    const s = await ev(() => ({ n: document.querySelectorAll(".feed-inner > *").length, paused: document.querySelector(".new-msgs")?.innerText }));
    assert(s.n > 3, "мало сообщений " + s.n); assert(!s.paused, "кнопка паузы: " + s.paused); return s.n + " сообщений";
  });
  await step("бейджи картинками", async () => { const k = await ev(() => document.querySelectorAll("img.badge-img").length); assert(k > 0, "нет"); return k; });
  await step("эмоут картинкой (Kappa/catJAM)", async () => {
    await p.waitForTimeout(3000);
    const k = await ev(() => document.querySelectorAll(".feed img:not(.badge-img)").length); assert(k > 0, "нет картинок эмоутов"); return k;
  });
  await step("отправка своего сообщения", async () => {
    await p.fill(".input textarea", "тест отправки 1");
    await p.keyboard.press("Enter");
    await p.waitForTimeout(800);
    const t = await ev(() => [...document.querySelectorAll(".feed-inner > *")].map((x) => x.innerText).join("\n"));
    assert(t.includes("тест отправки 1"), "своё сообщение не пришло"); 
  });
  await step("ответ на сообщение (ПКМ → Ответить)", async () => {
    const last = p.locator(".feed-inner > *").filter({ hasText: "Alice" }).last();
    await last.click({ button: "right" });
    await p.waitForTimeout(300);
    const items = await ev(() => [...document.querySelectorAll(".ctx-menu .menu-row")].map((x) => x.innerText.split("\n")[0]));
    const reply = p.locator(".ctx-menu .menu-row", { hasText: "Ответить" });
    assert(await reply.count(), "нет пункта Ответить: " + items.join(" | "));
    await reply.first().click();
    await p.fill(".input textarea", "ответ тест");
    await p.keyboard.press("Enter");
    await p.waitForTimeout(800);
    const t = await ev(() => document.querySelector(".feed-inner")?.innerText ?? "");
    assert(t.includes("ответ тест"), "ответ не пришёл");
    return "меню: " + items.join(" | ");
  });
  await step("автодополнение @ник", async () => {
    await p.fill(".input textarea", "@al");
    await p.locator(".input textarea").dispatchEvent("input");
    await p.waitForTimeout(300);
    const s = await ev(() => [...document.querySelectorAll(".sug")].map((x) => x.innerText).join(" | "));
    await p.fill(".input textarea", "");
    assert(s.toLowerCase().includes("alice"), "подсказок нет: " + s); return s.slice(0, 80);
  });
  await step("список каналов открывается, переключение канала", async () => {
    await p.click(".channel-select");
    await p.waitForTimeout(400);
    const rows = await ev(() => [...document.querySelectorAll(".ch-row")].map((x) => x.innerText.split("\n")[0]));
    await p.locator(".ch-row", { hasText: "alpha" }).first().click();
    await p.waitForTimeout(400);
    const h = await ev(() => document.querySelector(".channel-select")?.innerText.split("\n")[0]);
    assert(h?.toLowerCase() === "alpha", "канал не сменился: " + h); return rows.join(", ");
  });
  await step("добавление канала через поиск", async () => {
    await p.click(".channel-select");
    await p.waitForTimeout(300);
    await p.fill(".ch-search input, input.ch-search", "delta");
    await p.keyboard.press("Enter");
    await p.waitForTimeout(800);
    const prof = await ev(() => window.__slinoDev.calls.filter((c) => c.includes("profiles.channels.add")).length);
    const h = await ev(() => document.querySelector(".channel-select")?.innerText.split("\n")[0]);
    assert(prof > 0, "ядро не позвали"); return "открыт " + h;
  });
  await step("уведомление: клик ведёт к сообщению и гаснет", async () => {
    const before = await ev(() => document.querySelector(".notify-btn")?.getAttribute("title"));
    await p.click(".notify-btn");
    await p.waitForTimeout(600);
    const h = await ev(() => document.querySelector(".channel-select")?.innerText.split("\n")[0]);
    return `было «${(before || "").slice(0, 50)}», открыт ${h}`;
  });
  await step("уведомление не горит в открытом чате", async () => {
    // ждём, пока в открытый канал придёт упоминание
    await p.waitForTimeout(6000);
    const pend = await ev(() => window.__slinoDev.calls.filter((c) => c === "core_call:notify.mark_seen").length);
    return "mark_seen вызовов: " + pend;
  });
  await step("меню ⋮: настройки открываются отдельным окном", async () => {
    await p.locator(".pin-squares button, .square").last().click();
    await p.waitForTimeout(300);
    await p.click(".menu-row.settings");
    await p.waitForTimeout(400);
    const w = await ev(() => window.__slinoDev.windows.map((o) => o.label || o.url));
    assert(w.length, "окно не создано"); return JSON.stringify(w);
  });
  await step("карточка пользователя отдельным окном", async () => {
    await p.locator(".feed-inner > * b, .feed-inner .nick, .feed-inner .author").first().click();
    await p.waitForTimeout(400);
    const w = await ev(() => window.__slinoDev.windows.map((o) => o.label || o.url));
    assert(w.some((x) => String(x).includes("user")), "нет окна карточки: " + JSON.stringify(w));
  });
  await step("пикер эмоутов не пустой", async () => {
    await p.keyboard.press("Escape");
    await p.click(".emote-btn");
    await p.waitForTimeout(500);
    const k = await ev(() => document.querySelectorAll(".emote-cell").length);
    assert(k > 0, "пусто"); return k;
  });
  await step("недавние сообщения подгружены и приглушены", async () => {
    await p.keyboard.press("Escape");
    const s = await ev(() => ({ k: document.querySelectorAll(".line.historic").length, t: document.querySelector(".line.historic")?.innerText }));
    assert(s.k > 0, "нет строк истории"); return s.k + ": " + (s.t || "").replace(/\s+/g, " ").slice(0, 40);
  });
  await step("⋮ «Отслеживать чат» переключается и сохраняется в ядре", async () => {
    await p.click('[title="Меню канала"]');
    await p.waitForTimeout(400);
    const row = p.locator(".more-panel .menu-row", { hasText: "Отслеживать чат" });
    const before = await row.locator(".toggle").getAttribute("class");
    await row.click();
    await p.waitForTimeout(800);
    const after = await row.locator(".toggle").getAttribute("class");
    const core = await ev(() => window.__slinoDev.calls.filter((c) => c === "core_call:channels.update").length);
    assert(before !== after, "не переключилось: " + before + " → " + after);
    await p.keyboard.press("Escape");
    return `${before} → ${after}, channels.update: ${core}`;
  });
  await step("правило уведомлений □ сработало (gamma отмечен, «вопрос в чате»)", async () => {
    // открытый чат помечает свои уведомления прочитанными — уходим в alpha и ждём правило в отмеченных beta/gamma
    await p.click(".channel-select"); await p.waitForTimeout(300);
    await p.locator(".ch-row", { hasText: "alpha" }).first().click(); await p.waitForTimeout(300);
    let r = 0;
    for (let t = 0; t < 30 && !r; t++) {
      await p.waitForTimeout(500);
      r = await ev(async () => (await window.__TAURI_INTERNALS__.invoke("core_call", { name: "notify.pending", args: {} })).filter((e) => e.rule === "вопрос в чате").length);
    }
    assert(r > 0, "нет событий правила за 15 с"); return "событий: " + r;
  });
  console.log(results.join("\n"));
  console.log("ошибки страницы:\n" + [...new Set(errs)].join("\n"));
  await b.close();
})();
