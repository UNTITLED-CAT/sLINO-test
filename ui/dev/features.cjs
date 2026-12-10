// Новые функции 1.1 на стенде (slino-dev): свои команды, плейсхолдеры, встроенные команды, предпросмотр ссылок,
// загрузка файла, масштаб. Запуск: cargo run -p slino-dev -- 8790 (свежий), затем node ui/dev/features.cjs <адрес страницы стенда>
const { chromium } = require("playwright");
const fs = require("fs");
const shim = fs.readFileSync(__dirname + "/shim.js", "utf8");
const base = "file://" + __dirname + "/../dist/index.html";
const page = process.argv[2]; // http://127.0.0.1:PORT/page — печатает slino-dev
let fails = 0;
const ok = (c, what) => { console.log((c ? "OK   " : "FAIL ") + what); if (!c) fails++; };
(async () => {
  const b = await chromium.launch();
  const c = await b.newContext({ viewport: { width: 420, height: 700 } });
  await c.addInitScript(shim);
  const p = await c.newPage();
  p.on("pageerror", (e) => console.log("PAGEERROR", String(e).slice(0, 200)));
  await p.goto(base);
  await p.waitForTimeout(4000);
  const feed = async () => (await p.innerText(".feed")).replace(/\s+/g, " ");
  const send = async (t) => { await p.fill(".input textarea", t); await p.keyboard.press("Enter"); await p.waitForTimeout(700); };
  const until = async (fn, ms = 4000) => { for (let t = 0; t < ms; t += 200) { if (await fn()) return true; await p.waitForTimeout(200); } return false; };
  const toast = async () => (await p.innerText(".toast").catch(() => "")).replace(/\s+/g, " ");

  // 1. подсказка «/» из ядра: своя /hi и встроенные
  await p.fill(".input textarea", "/h"); await p.dispatchEvent(".input textarea", "input"); await p.waitForTimeout(300);
  const sug = await p.innerText(".suggest").catch(() => "");
  ok(sug.includes("/hi") && sug.includes("/help"), "подсказка команд: своя /hi и встроенная /help");
  await p.keyboard.press("Escape");
  // 2. своя команда с плейсхолдерами
  await send("/hi Боб");
  ok(/привет, Боб! это bobr в \w+/.test(await feed()), "своя команда /hi Боб раскрылась: {1} {me} {channel}");
  // 3. плейсхолдер в обычном сообщении
  await send("сейчас {date}, канал {channel}, {{не трогать}}");
  ok(await until(async () => /сейчас \d\d\.\d\d\.\d{4}, канал \w+, \{не трогать\}/.test(await feed())), "плейсхолдеры в обычном сообщении");
  // 4. /help — строка только для себя
  await send("/help");
  ok((await feed()).includes("/timeout ник [время]"), "/help показал список в ленте");
  // 5. неизвестная команда: всплывашка, текст остаётся в поле
  await send("/неткоманды");
  ok((await toast()).includes("неизвестная команда") && (await p.inputValue(".input textarea")) === "/неткоманды", "неизвестная команда: ошибка, текст вернулся в поле");
  await p.fill(".input textarea", "");
  // 6. /timeout через Helix стенда
  await send("/timeout troll 10m");
  ok((await toast()).includes("troll: таймаут 10 мин"), "/timeout troll 10m выполнен");
  // 7. предпросмотр ссылки
  if (page) {
    await send("смотри " + page);
    await until(async () => (await p.locator(`.feed a.link[href*="/page"]`).count()) > 0);
    const link = p.locator(`.feed a.link[href*="/page"]`).last();
    await link.hover();
    await until(async () => (await p.innerText(".link-preview").catch(() => "")).includes("стенда"));
    const lp = (await p.innerText(".link-preview").catch(() => "")).replace(/\s+/g, " ");
    ok(lp.includes("Страница стенда sLINO") && lp.includes("предпросмотр"), "предпросмотр ссылки: " + lp.slice(0, 80));
    ok(await p.locator(".link-preview img").count() === 1, "в предпросмотре есть картинка");
    await p.screenshot({ path: "/tmp/feat-preview.png" });
    await p.mouse.move(200, 650); await p.waitForTimeout(200);
    ok(await p.locator(".link-preview").count() === 0, "предпросмотр прячется, когда курсор ушёл");
  }
  // 8. загрузка файла: вставка из буфера → плашка → Загрузить → ссылка в поле
  await p.focus(".input textarea");
  await p.evaluate(() => {
    const dt = new DataTransfer();
    dt.items.add(new File([new Uint8Array([137, 80, 78, 71, 1, 2, 3])], "кот.png", { type: "image/png" }));
    document.querySelector(".input textarea").dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
  });
  await p.waitForTimeout(300);
  const bar = (await p.innerText(".upload-bar").catch(() => "")).replace(/\s+/g, " ");
  ok(bar.includes("кот.png") && bar.includes("127.0.0.1"), "плашка загрузки: " + bar);
  await p.screenshot({ path: "/tmp/feat-upload-bar.png" });
  await p.click(".upload-bar .mini"); await p.waitForTimeout(1200);
  ok((await p.inputValue(".input textarea")).includes("https://files.example/"), "ссылка загруженного файла в поле ввода");
  await p.fill(".input textarea", "");
  // 9. масштаб: Ctrl+= → 110 %, сохраняется в настройках ядра, Ctrl+0 → 100 %
  await p.keyboard.press("Control+Equal"); await p.waitForTimeout(500);
  const s1 = await p.evaluate(() => document.documentElement.dataset.scale);
  const core1 = await p.evaluate(() => new Promise((r) => window.__TAURI_INTERNALS__.invoke("core_call", { name: "settings.get", args: {} }).then((s) => r(s.ui_scale))));
  ok(s1 === "110" && core1 === 110, `Ctrl+= → масштаб ${s1} %, в ядре ${core1}`);
  await p.keyboard.press("Control+Digit0"); await p.waitForTimeout(400);
  ok(await p.evaluate(() => document.documentElement.dataset.scale) === "100", "Ctrl+0 → 100 %");
  // 10. настройки: новые разделы
  const s = await c.newPage();
  await s.goto(base + "?view=settings&section=commands"); await s.waitForTimeout(1200);
  ok((await s.locator("input").evaluateAll((l) => l.map((i) => i.value))).includes("/hi"), "раздел «Свои команды» показывает /hi");
  await s.screenshot({ path: "/tmp/feat-set-commands.png" });
  await s.goto(base + "?view=settings&section=uploader"); await s.waitForTimeout(1000);
  ok((await s.innerText("body")).includes("Адрес загрузки"), "раздел «Загрузчик файлов»");
  await s.screenshot({ path: "/tmp/feat-set-uploader.png" });
  await s.goto(base + "?view=settings&section=window"); await s.waitForTimeout(1000);
  ok((await s.innerText("body")).includes("Масштаб интерфейса"), "раздел «Окно»: масштаб и предпросмотр");
  await b.close();
  console.log(fails ? `ПРОВАЛОВ: ${fails}` : "Все проверки прошли");
  process.exit(fails ? 1 : 0);
})();
