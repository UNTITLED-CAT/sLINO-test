// Подмена Tauri для стенда: интерфейс в обычном браузере ходит в настоящее ядро (slino-dev) по WebSocket.
// Подключается до загрузки страницы (Playwright addInitScript). Адрес: window.__SLINO_DEV_WS или ws://127.0.0.1:8790.
(() => {
  const url = window.__SLINO_DEV_WS || "ws://127.0.0.1:8790";
  const ws = new WebSocket(url);
  const open = new Promise((r) => ws.addEventListener("open", r));
  const cbs = new Map(), pending = new Map(), idx = new Map();
  let n = 1, id = 1;
  window.__slinoDev = { calls: [], windows: [], errors: [] };
  ws.addEventListener("message", (ev) => {
    const m = JSON.parse(ev.data);
    if ("cb" in m) {
      const i = idx.get(m.cb) ?? 0; idx.set(m.cb, i + 1);
      cbs.get(m.cb)?.({ message: m.message, index: i });
    } else if (pending.has(m.id)) {
      const [ok, fail] = pending.get(m.id); pending.delete(m.id);
      "err" in m ? fail(m.err) : ok(m.ok);
    }
  });
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
    transformCallback(cb) { const i = n++; cbs.set(i, cb); return i; },
    unregisterCallback(i) { cbs.delete(i); },
    convertFileSrc: (p) => p,
    async invoke(cmd, args) {
      window.__slinoDev.calls.push(cmd + (args?.name ? ":" + args.name : ""));
      await open;
      if (cmd === "core_call") {
        const my = id++;
        return new Promise((ok, fail) => { pending.set(my, [ok, fail]); ws.send(JSON.stringify({ id: my, call: args.name, args: args.args })); });
      }
      if (cmd === "core_on") { ws.send(JSON.stringify({ sub: args.name, cb: args.channel.id })); return null; }
      if (cmd === "plugin:webview|create_webview_window") { window.__slinoDev.windows.push(args.options); return null; }
      if (cmd.startsWith("plugin:webview|get_all") || cmd.startsWith("plugin:window|get_all")) return [];
      return null; // перетаскивание, свернуть, закрыть, фокус
    },
  };
})();
