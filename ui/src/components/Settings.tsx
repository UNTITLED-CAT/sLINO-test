// Окно настроек. Ядро описывает, ЧТО можно настроить (settings.schema), интерфейс только рисует.
// Новое поле в ядре появляется здесь без правки интерфейса. Значения: settings.get (общие) и активный профиль;
// запись: settings.set / profiles.set { key, value: JSON }. Ошибку проверки ядро возвращает текстом, она показывается у поля.
// В Tauri это отдельное окно.
import { createEffect, createMemo, createResource, createSignal, For, type JSX, Match, onCleanup, Show, Switch } from "solid-js";
import { Portal } from "solid-js/web";
import { reconcile } from "solid-js/store";
import {
  accountLogin, accounts, appSettings, core, currentProfile, profiles, reloadProfiles, setAccounts, setAppSettings, setProfileAccount,
  setProfiles, setUi, toast, ui, useProfile,
} from "../state";
import type { Field } from "../types/Field";
import type { FieldKind } from "../types/FieldKind";
import type { Section } from "../types/Section";
import type { Condition, MigratePart } from "../types/needed";
import { conditionText, isGroup, kindOf, LEAVES, ROLES } from "../condition";
import { Icon } from "./Icon";

type Json = unknown;

// ---------- окно ----------
export function SettingsWindow() {
  const [schema] = createResource(() => core.call("settings.schema", {}));
  const [query, setQuery] = createSignal("");
  const [errors, setErrors] = createSignal<Record<string, string>>({});
  const [off, setOff] = createSignal({ x: 0, y: 0 });

  const sections = () => schema()?.sections ?? [];
  const q = () => query().trim().toLowerCase();
  const match = (f: Field) => !q() || (f.label + " " + (f.hint ?? "")).toLowerCase().includes(q());
  const visible = () => (q() ? sections().filter((s) => s.title.toLowerCase().includes(q()) || s.fields.some(match)) : sections());
  const current = createMemo(() => (q() ? null : sections().find((s) => s.id === ui.settings) ?? sections()[0]));

  const valueOf = (s: Section, key: string): Json =>
    s.scope === "app" ? (appSettings.v as Record<string, Json> | null)?.[key] : (currentProfile() as Record<string, Json>)[key];

  async function save(s: Section, key: string, value: Json) {
    const id = s.scope + "/" + key;
    const r = s.scope === "app"
      ? await core.call("settings.set", { key, value: JSON.stringify(value) })
      : await core.call("profiles.set", { key, value: JSON.stringify(value) });
    if ("Err" in r) { setErrors({ ...errors(), [id]: r.Err }); return; }
    const { [id]: _, ...rest } = errors();
    setErrors(rest);
    if (s.scope === "app") setAppSettings("v", reconcile(r.Ok as never));
    else setProfiles(ui.profile, reconcile(r.Ok as never));
  }

  const drag = (e: PointerEvent) => {
    if ((e.target as HTMLElement).closest("button, input")) return;
    const start = { x: e.clientX - off().x, y: e.clientY - off().y };
    const move = (ev: PointerEvent) => setOff({ x: ev.clientX - start.x, y: ev.clientY - start.y });
    const up = () => { window.removeEventListener("pointermove", move); window.removeEventListener("pointerup", up); };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  const key = (e: KeyboardEvent) => { if (e.key === "Escape" && !(e.target as HTMLElement).closest("input, textarea, select, .hotkey")) setUi("settings", null); };
  document.addEventListener("keydown", key);
  onCleanup(() => document.removeEventListener("keydown", key));

  const SectionView = (p: { s: Section }) => (
    <section class="set-section">
      <h3>
        {p.s.title}
        <span class="scope" classList={{ profile: p.s.scope === "profile" }}>
          {p.s.scope === "profile" ? `профиль «${currentProfile().name}»` : "общее"}
        </span>
      </h3>
      <For each={p.s.fields.filter((f) => !q() || p.s.title.toLowerCase().includes(q()) || match(f))}>
        {(f) => (
          <FieldRow
            field={f}
            value={valueOf(p.s, f.key)}
            onChange={(v) => save(p.s, f.key, v)}
            error={errors()[p.s.scope + "/" + f.key]}
          />
        )}
      </For>
    </section>
  );

  return (
    <Portal>
      <div class="settings-win glass-strong" style={{ transform: `translate(calc(-50% + ${off().x}px), calc(-50% + ${off().y}px))` }}>
        <div class="popup-title" onPointerDown={drag}>
          <span>⚙ Настройки sLINO</span>
          <span class="grow" />
          <span class="muted small">Профиль: {currentProfile().name}</span>
          <button class="icon-btn small-x" title="Закрыть (Esc)" onClick={() => setUi("settings", null)}><Icon name="close" size={14} /></button>
        </div>
        <div class="set-body">
          <nav class="set-nav">
            <input class="set-search" placeholder="Поиск настройки…" value={query()} onInput={(e) => setQuery(e.currentTarget.value)} />
            <For each={visible()}>
              {(s) => (
                <button classList={{ on: current()?.id === s.id }} onClick={() => { setQuery(""); setUi("settings", s.id); }}>
                  <span>{s.title}</span>
                  <Show when={s.scope === "profile"}><i title="Своё у каждого профиля">П</i></Show>
                </button>
              )}
            </For>
            <div class="set-nav-foot muted small">sLINO 1.1.0 · схема v{schema()?.version ?? "…"}</div>
          </nav>
          <div class="set-main">
            <Show when={schema()} fallback={<div class="muted pad">Загрузка схемы…</div>}>
              <Show when={current()} fallback={
                <For each={visible()} fallback={<div class="muted pad">Ничего не нашлось</div>}>{(s) => <SectionView s={s} />}</For>
              }>
                {(s) => <SectionView s={s()} />}
              </Show>
            </Show>
          </div>
        </div>
      </div>
    </Portal>
  );
}

// ---------- одно поле ----------
function FieldRow(p: { field: Field; value: Json; onChange: (v: Json) => void; error?: string }) {
  const wide = () => ["list", "table", "map", "custom"].includes(p.field.kind.type);
  return (
    <div class="set-field" classList={{ wide: wide() }}>
      <div class="set-label">
        <span>{p.field.label}</span>
        <Show when={p.field.hint}><small>{p.field.hint}</small></Show>
      </div>
      <div class="set-control">
        <Control kind={p.field.kind} value={p.value} optional={p.field.optional} onChange={p.onChange} label={p.field.label} />
        <Show when={p.error}><div class="set-error">{p.error}</div></Show>
      </div>
    </div>
  );
}

/** Значение по умолчанию для новой строки таблицы / элемента списка. */
function defaultFor(k: FieldKind, optional: boolean): Json {
  if (optional && k.type === "custom") return undefined;
  switch (k.type) {
    case "bool": return false;
    case "int": return k.min ?? 0;
    case "text": return "";
    case "choice": return k.options[0]?.value ?? "";
    case "color": return "#ffb02e";
    case "hotkey": return "";
    case "list": return [];
    case "table": return [];
    case "map": return {};
    case "custom": return null;
  }
}

/** Отрисовка по виду поля. compact — внутри ячейки таблицы. */
function Control(p: { kind: FieldKind; value: Json; optional: boolean; onChange: (v: Json) => void; label?: string; compact?: boolean }): JSX.Element {
  const k = p.kind;
  return (
    <Switch fallback={<span class="muted">неизвестный вид поля «{k.type}»</span>}>
      <Match when={k.type === "bool"}>
        <button class="toggle" classList={{ on: !!p.value }} role="switch" aria-checked={!!p.value} title={p.label} onClick={() => p.onChange(!p.value)}><i /></button>
      </Match>
      <Match when={k.type === "int" && k}>
        {(ik) => (
          <span class="set-int">
            <input
              type="number"
              value={(p.value as number) ?? ""}
              min={ik().min ?? undefined}
              max={ik().max ?? undefined}
              onChange={(e) => { const v = e.currentTarget.valueAsNumber; p.onChange(Number.isNaN(v) ? (p.optional ? null : 0) : Math.round(v)); }}
            />
            <Show when={ik().unit}><span class="muted">{ik().unit}</span></Show>
            <Show when={!p.compact && (ik().min !== null || ik().max !== null)}><small class="muted">{ik().min ?? "…"}–{ik().max ?? "…"}</small></Show>
          </span>
        )}
      </Match>
      <Match when={k.type === "text" && k}>
        {(tk) => (
          <input
            class="set-text"
            value={(p.value as string) ?? ""}
            placeholder={tk().placeholder ?? ""}
            maxLength={tk().max_len ?? undefined}
            onChange={(e) => p.onChange(e.currentTarget.value === "" && p.optional ? null : e.currentTarget.value)}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          />
        )}
      </Match>
      <Match when={k.type === "choice" && k}>
        {(ck) => (
          <select class="set-select" value={(p.value as string) ?? ""} onChange={(e) => p.onChange(e.currentTarget.value)}>
            <For each={ck().options}>{(o) => <option value={o.value}>{o.label}</option>}</For>
          </select>
        )}
      </Match>
      <Match when={k.type === "color"}><ColorInput value={(p.value as string) ?? "#ffffff"} onChange={p.onChange} compact={p.compact} /></Match>
      <Match when={k.type === "hotkey"}><HotkeyInput value={(p.value as string) ?? ""} onChange={p.onChange} /></Match>
      <Match when={k.type === "list" && k}>{(lk) => <ListControl kind={lk()} value={(p.value as Json[]) ?? []} onChange={p.onChange} />}</Match>
      <Match when={k.type === "table" && k}>{(tk) => <TableControl kind={tk()} value={(p.value as Record<string, Json>[]) ?? []} onChange={p.onChange} />}</Match>
      <Match when={k.type === "map" && k}>{(mk) => <MapControl kind={mk()} value={(p.value as Record<string, Json>) ?? {}} onChange={p.onChange} />}</Match>
      <Match when={k.type === "custom" && k}>
        {(ck) => (
          <Switch fallback={<div class="set-placeholder">Компонент «{ck().component}» в интерфейсе ещё не сделан</div>}>
            <Match when={ck().component === "condition"}><ConditionEditor value={(p.value as Condition | null | undefined) ?? null} onChange={(c) => p.onChange(c ?? undefined)} /></Match>
            <Match when={ck().component === "accounts"}><AccountsEditor /></Match>
            <Match when={ck().component === "profiles"}><ProfilesEditor /></Match>
          </Switch>
        )}
      </Match>
    </Switch>
  );
}

function ColorInput(p: { value: string; onChange: (v: string) => void; compact?: boolean }) {
  // input[type=color] не умеет альфу: прозрачность (#rrggbbaa) сохраняем из текста
  const base = () => p.value.slice(0, 7);
  const alpha = () => p.value.slice(7);
  return (
    <span class="set-color">
      <label class="swatch" style={{ background: p.value }}>
        <input type="color" value={base()} onChange={(e) => p.onChange(e.currentTarget.value + alpha())} />
      </label>
      <Show when={!p.compact}>
        <input class="set-text mono" value={p.value} maxLength={9} onChange={(e) => p.onChange(e.currentTarget.value.trim())} />
      </Show>
    </span>
  );
}

function HotkeyInput(p: { value: string; onChange: (v: string) => void }) {
  const [rec, setRec] = createSignal(false);
  const onKey = (e: KeyboardEvent) => {
    e.preventDefault();
    if (e.key === "Escape") { setRec(false); return; }
    if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
    const parts = [e.ctrlKey && "Ctrl", e.shiftKey && "Shift", e.altKey && "Alt", e.metaKey && "Win"].filter(Boolean);
    parts.push(e.key.length === 1 ? e.key.toUpperCase() : e.key);
    p.onChange(parts.join("+"));
    setRec(false);
  };
  return (
    <button class="hotkey" classList={{ rec: rec() }} onClick={() => setRec(true)} onKeyDown={(e) => rec() && onKey(e)} onBlur={() => setRec(false)}>
      {rec() ? "Нажмите сочетание… (Esc — отмена)" : p.value || "не задано"}
    </button>
  );
}

function ListControl(p: { kind: Extract<FieldKind, { type: "list" }>; value: Json[]; onChange: (v: Json[]) => void }) {
  const [draft, setDraft] = createSignal("");
  const simpleText = () => p.kind.item.type === "text";
  const add = () => {
    const v = simpleText() ? draft().trim() : defaultFor(p.kind.item, false);
    if (simpleText() && (!v || p.value.includes(v))) return;
    p.onChange([...p.value, v]);
    setDraft("");
  };
  return (
    <div class="set-list">
      <Show when={simpleText()} fallback={
        <For each={p.value}>
          {(v, i) => (
            <div class="set-list-row">
              <Control kind={p.kind.item} value={v} optional={false} onChange={(nv) => p.onChange(p.value.map((x, j) => (j === i() ? nv : x)))} compact />
              <button class="icon-btn small-x" title="Убрать" onClick={() => p.onChange(p.value.filter((_, j) => j !== i()))}><Icon name="close" size={12} /></button>
            </div>
          )}
        </For>
      }>
        <div class="chips">
          <For each={p.value} fallback={<span class="muted small">пусто</span>}>
            {(v, i) => <span class="chip removable">{String(v)}<button title="Убрать" onClick={() => p.onChange(p.value.filter((_, j) => j !== i()))}>×</button></span>}
          </For>
        </div>
      </Show>
      <div class="set-add">
        <Show when={simpleText()}>
          <input class="set-text" placeholder={p.kind.item_label} value={draft()} onInput={(e) => setDraft(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && add()} />
        </Show>
        <button class="pill" onClick={add}>+ {p.kind.item_label}</button>
      </div>
    </div>
  );
}

/** Короткая подпись сложной ячейки таблицы: условие текстом, список через запятую. */
function summary(k: FieldKind, v: Json, key = ""): string {
  if (v === undefined || v === null) return "нет";
  // В7: пустой список каналов у правила уведомлений значит «все отмеченные»
  if (key === "channels" && Array.isArray(v) && !v.length) {
    const n = Object.values(currentProfile().channel_meta).filter((m) => m?.watched).length;
    return `все отмеченные (${n})`;
  }
  if (k.type === "custom" && k.component === "condition") return conditionText(v as Condition);
  if (Array.isArray(v)) return v.length ? v.join(", ") : "пусто";
  return "задано";
}

/** Таблица: простые столбцы в строке, сложные (custom, list…) — раскрывающейся подстрокой под ней. */
function TableControl(p: { kind: Extract<FieldKind, { type: "table" }>; value: Record<string, Json>[]; onChange: (v: Json[]) => void }) {
  const inline = () => p.kind.columns.filter((c) => ["bool", "int", "text", "choice", "color", "hotkey"].includes(c.kind.type));
  const extra = () => p.kind.columns.filter((c) => !inline().includes(c));
  const [open, setOpen] = createSignal<string | null>(null);
  const set = (i: number, key: string, v: Json) => {
    const rows = p.value.map((r, j) => (j === i ? { ...r, [key]: v } : r));
    if (v === undefined) delete rows[i][key];
    p.onChange(rows);
  };
  const add = () => {
    const row: Record<string, Json> = {};
    for (const c of p.kind.columns) { const d = c.default !== undefined && c.default !== null ? (c.default as Json) : defaultFor(c.kind, c.optional); if (d !== undefined) row[c.key] = d; }
    p.onChange([...p.value, row]);
  };
  const move = (i: number, d: number) => {
    const rows = [...p.value];
    const [r] = rows.splice(i, 1);
    rows.splice(Math.max(0, Math.min(rows.length, i + d)), 0, r);
    p.onChange(rows);
  };
  return (
    <div class="set-table-wrap">
      <table class="set-table">
        <thead>
          <tr>
            <For each={inline()}>{(c) => <th title={c.hint ?? ""} classList={{ grow: c.kind.type === "text" }}>{c.label}</th>}</For>
            <th />
          </tr>
        </thead>
        <tbody>
          <For each={p.value} fallback={<tr><td colSpan={inline().length + 1} class="muted small pad">Пока пусто</td></tr>}>
            {(row, i) => (
              <>
                <tr>
                  <For each={inline()}>
                    {(c) => <td classList={{ grow: c.kind.type === "text" }}><Control kind={c.kind} value={row[c.key]} optional={c.optional} label={c.label} onChange={(v) => set(i(), c.key, v)} compact /></td>}
                  </For>
                  <td class="row-actions">
                    <button title="Выше" disabled={i() === 0} onClick={() => move(i(), -1)}>↑</button>
                    <button title="Ниже" disabled={i() === p.value.length - 1} onClick={() => move(i(), 1)}>↓</button>
                    <button title="Удалить" class="danger" onClick={() => p.onChange(p.value.filter((_, j) => j !== i()))}>×</button>
                  </td>
                </tr>
                <For each={extra()}>
                  {(c) => (
                    <tr class="sub-row">
                      <td colSpan={inline().length + 1}>
                        <button class="sub-toggle" onClick={() => setOpen(open() === `${i()}:${c.key}` ? null : `${i()}:${c.key}`)} title={c.hint ?? ""}>
                          <span class="chev-s" classList={{ open: open() === `${i()}:${c.key}` }}>›</span> {c.label}:{" "}
                          <span class="muted">{summary(c.kind, row[c.key], c.key)}</span>
                        </button>
                        <Show when={open() === `${i()}:${c.key}`}>
                          <div class="sub-body">
                            <Control kind={c.kind} value={row[c.key]} optional={c.optional} label={c.label} onChange={(v) => set(i(), c.key, v)} />
                          </div>
                        </Show>
                      </td>
                    </tr>
                  )}
                </For>
              </>
            )}
          </For>
        </tbody>
      </table>
      <button class="pill accent-soft" onClick={add}>+ {p.kind.add_label}</button>
    </div>
  );
}

function MapControl(p: { kind: Extract<FieldKind, { type: "map" }>; value: Record<string, Json>; onChange: (v: Json) => void }) {
  const [k, setK] = createSignal("");
  const entries = () => Object.entries(p.value);
  const add = () => {
    const key = k().trim();
    if (!key || key in p.value) return;
    p.onChange({ ...p.value, [key]: defaultFor(p.kind.value, false) });
    setK("");
  };
  return (
    <div class="set-table-wrap">
      <table class="set-table">
        <thead><tr><th class="grow">{p.kind.key_label}</th><th>{p.kind.value_label}</th><th /></tr></thead>
        <tbody>
          <For each={entries()} fallback={<tr><td colSpan={3} class="muted small pad">Пока пусто</td></tr>}>
            {([key, v]) => (
              <tr>
                <td class="grow">{key}</td>
                <td><Control kind={p.kind.value} value={v} optional={false} onChange={(nv) => p.onChange({ ...p.value, [key]: nv })} /></td>
                <td class="row-actions"><button class="danger" title="Удалить" onClick={() => { const { [key]: _, ...rest } = p.value; p.onChange(rest); }}>×</button></td>
              </tr>
            )}
          </For>
        </tbody>
      </table>
      <div class="set-add">
        <input class="set-text" placeholder={p.kind.key_label} value={k()} onInput={(e) => setK(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && add()} />
        <button class="pill" onClick={add}>+ Добавить</button>
      </div>
    </div>
  );
}

// ---------- редактор условий: дерево И / ИЛИ / НЕ ----------
/** extended — с проверками только для правил уведомлений (стрим, скорость чата, кулдаун, хайлайт). */
export function ConditionEditor(p: { value: Condition | null; onChange: (c: Condition | null) => void; extended?: boolean }) {
  return (
    <div class="cond">
      <Show when={p.value} fallback={
        <div class="cond-empty">
          <span class="muted small">Без условия: правило срабатывает всегда.</span>
          <button class="pill" onClick={() => p.onChange({ not: { author: ["nightbot"] } })}>+ Условие</button>
        </div>
      }>
        {(v) => (
          <>
            <CondNode node={v()} onChange={(c) => p.onChange(c)} extended={!!p.extended} root />
            <div class="cond-summary"><span class="muted">Итог:</span> {conditionText(v())}</div>
          </>
        )}
      </Show>
    </div>
  );
}

/** Узел дерева. НЕ — не отдельный узел, а переключатель на любом узле. */
function CondNode(p: { node: Condition; onChange: (c: Condition | null) => void; extended: boolean; root?: boolean }) {
  const negated = () => "not" in p.node;
  const inner = () => ("not" in p.node ? p.node.not : p.node);
  const wrap = (c: Condition): Condition => (negated() ? { not: c } : c);
  const toggleNot = () => p.onChange(negated() ? inner() : { not: inner() });

  const Head = (h: { children: JSX.Element }) => (
    <div class="cond-head">
      <button class="cond-not" classList={{ on: negated() }} aria-pressed={negated()} title={negated() ? "Условие отрицается. Клик — убрать НЕ" : "Клик — отрицать условие (НЕ)"} onClick={toggleNot}>{negated() ? "НЕ" : "—"}</button>
      {h.children}
      <button class="cond-x" title={p.root ? "Убрать условие" : "Убрать"} onClick={() => p.onChange(null)}>×</button>
    </div>
  );

  return (
    <Show when={isGroup(inner())} fallback={
      <div class="cond-leaf" classList={{ neg: negated() }}>
        <Head>
          <Leaf node={inner()} extended={p.extended} onChange={(c) => p.onChange(wrap(c))} />
        </Head>
        <Show when={p.root}>
          <div class="cond-add">
            <button onClick={() => p.onChange({ all: [p.node, LEAVES[0].make()] })}>+ И ещё</button>
            <button onClick={() => p.onChange({ any: [p.node, LEAVES[0].make()] })}>+ ИЛИ</button>
          </div>
        </Show>
      </div>
    }>
      {(() => {
        const op = () => ("all" in inner() ? "all" : "any") as "all" | "any";
        const kids = () => (inner() as Record<"all" | "any", Condition[]>)[op()];
        const setKids = (k: Condition[]) => p.onChange(wrap({ [op()]: k } as Condition));
        return (
          <div class="cond-group" classList={{ any: op() === "any", neg: negated() }}>
            <Head>
              <span class="seg mini-seg">
                <button classList={{ on: op() === "all" }} onClick={() => p.onChange(wrap({ all: kids() }))} title="Должны выполниться все">И</button>
                <button classList={{ on: op() === "any" }} onClick={() => p.onChange(wrap({ any: kids() }))} title="Достаточно одного">ИЛИ</button>
              </span>
              <span class="muted small">{op() === "all" ? "все условия" : "любое из условий"}</span>
              <span class="grow" />
            </Head>
            <div class="cond-kids">
              <For each={kids()}>
                {(k, i) => (
                  <CondNode
                    node={k}
                    extended={p.extended}
                    onChange={(c) => {
                      const next = c === null ? kids().filter((_, j) => j !== i()) : kids().map((x, j) => (j === i() ? c : x));
                      // группа из одного условия схлопывается в само условие
                      if (p.root && next.length === 1 && !negated()) p.onChange(next[0]);
                      else if (next.length === 0) p.onChange(null);
                      else setKids(next);
                    }}
                  />
                )}
              </For>
            </div>
            <div class="cond-add">
              <button onClick={() => setKids([...kids(), LEAVES[0].make()])}>+ проверка</button>
              <button onClick={() => setKids([...kids(), { any: [LEAVES[0].make()] }])}>+ группа</button>
            </div>
          </div>
        );
      })()}
    </Show>
  );
}

/** Одна проверка: вид + значение. */
function Leaf(p: { node: Condition; onChange: (c: Condition) => void; extended: boolean }) {
  const kind = () => kindOf(p.node);
  const n = () => p.node as unknown as Record<string, never>;
  const badRegex = () => {
    if (kind() !== "text_regex") return false;
    try { new RegExp(n().text_regex); return false; } catch { return true; }
  };
  return (
    <span class="cond-leaf-body">
      <select class="set-select" value={kind()} onChange={(e) => p.onChange(LEAVES.find((l) => l.kind === e.currentTarget.value)!.make())}>
        <For each={LEAVES.filter((l) => p.extended || !l.extended)}>{(l) => <option value={l.kind}>{l.label}</option>}</For>
      </select>
      <Switch>
        <Match when={kind() === "text_contains"}>
          <input class="set-text" value={n().text_contains} placeholder="слово или фраза" onChange={(e) => p.onChange({ text_contains: e.currentTarget.value })} />
        </Match>
        <Match when={kind() === "text_regex"}>
          <input class="set-text mono" classList={{ bad: badRegex() }} value={n().text_regex} placeholder="^!команда" title={badRegex() ? "Ошибка в regex: правило не сработает" : ""} onChange={(e) => p.onChange({ text_regex: e.currentTarget.value })} />
        </Match>
        <Match when={kind() === "author"}>
          <input class="set-text" value={(n().author as string[]).join(", ")} placeholder="nightbot, streamelements" onChange={(e) => p.onChange({ author: e.currentTarget.value.split(/[\s,]+/).map((x) => x.toLowerCase().replace(/^@/, "")).filter(Boolean) })} />
        </Match>
        <Match when={kind() === "author_role"}>
          <select class="set-select" value={n().author_role} onChange={(e) => p.onChange({ author_role: e.currentTarget.value } as Condition)}>
            <For each={ROLES}>{([v, l]) => <option value={v}>{l}</option>}</For>
          </select>
        </Match>
        <Match when={kind() === "first_message" || kind() === "is_reply"}>
          <select class="set-select" value={String(n()[kind()])} onChange={(e) => p.onChange({ [kind()]: e.currentTarget.value === "true" } as Condition)}>
            <option value="true">да</option><option value="false">нет</option>
          </select>
        </Match>
        <Match when={kind() === "highlight"}>
          <input class="set-text" value={n().highlight} placeholder="шаблон хайлайта" onChange={(e) => p.onChange({ highlight: e.currentTarget.value })} />
        </Match>
        <Match when={kind() === "stream"}>
          <select class="set-select" value={n().stream} onChange={(e) => p.onChange({ stream: e.currentTarget.value } as Condition)}>
            <option value="online">начался</option><option value="offline">закончился</option>
          </select>
        </Match>
        <Match when={kind() === "rate_over"}>
          <span class="set-int">
            <input type="number" min={1} value={(n().rate_over as { messages: number }).messages} onChange={(e) => p.onChange({ rate_over: { ...(n().rate_over as { messages: number; per_seconds: number }), messages: e.currentTarget.valueAsNumber } })} />
            <span class="muted">сообщ. за</span>
            <input type="number" min={1} value={(n().rate_over as { per_seconds: number }).per_seconds} onChange={(e) => p.onChange({ rate_over: { ...(n().rate_over as { messages: number; per_seconds: number }), per_seconds: e.currentTarget.valueAsNumber } })} />
            <span class="muted">с</span>
          </span>
        </Match>
        <Match when={kind() === "cooldown_seconds"}>
          <span class="set-int">
            <input type="number" min={1} value={n().cooldown_seconds} onChange={(e) => p.onChange({ cooldown_seconds: e.currentTarget.valueAsNumber })} />
            <span class="muted">с</span>
          </span>
        </Match>
      </Switch>
    </span>
  );
}

// ---------- аккаунты ----------
const LOGIN_URL = "https://chatterino.com/client_login";

function AccountsEditor() {
  const [text, setText] = createSignal("");
  const [error, setError] = createSignal("");
  const [confirm, setConfirm] = createSignal<string | null>(null);
  // Д8: Leafyrino не нашёлся сам — путь к его папке или settings.json вручную
  const [lfPath, setLfPath] = createSignal("");
  const [askPath, setAskPath] = createSignal(false);
  const usedBy = (id: string) => profiles.filter((p) => p.account === id).map((p) => p.name);

  const login = async () => {
    const r = await core.call("accounts.add_login_string", { text: text().trim() });
    if ("Err" in r) { setError(r.Err); return; }
    setError(""); setText("");
    setAccounts(await core.call("accounts.list", {}));
    toast("Вход выполнен: @" + r.Ok.login);
  };
  const importLeafyrino = async () => {
    const r = await core.call("accounts.import_leafyrino", { path: lfPath().trim() || null });
    if ("Err" in r) { setError(r.Err); setAskPath(true); return; }
    setError("");
    setAccounts(await core.call("accounts.list", {}));
    toast(r.Ok.length ? "Импортировано: " + r.Ok.map((a) => "@" + a.login).join(", ") : "Новых аккаунтов в Leafyrino нет");
  };
  const remove = async (id: string) => {
    if (confirm() !== id) { setConfirm(id); return; }
    const r = await core.call("accounts.remove", { user_id: id });
    setConfirm(null);
    if (!r) return;
    setAccounts(await core.call("accounts.list", {}));
    await reloadProfiles();
    toast(`Аккаунт @${r.account.login} удалён` + (r.detached_profiles.length ? `; без аккаунта: ${r.detached_profiles.join(", ")}` : ""));
  };

  return (
    <div class="acc">
      <For each={accounts} fallback={<div class="muted small">Аккаунтов нет: всё работает только на чтение.</div>}>
        {(a) => (
          <div class="acc-row">
            <div class="acc-ava">{a.login[0].toUpperCase()}</div>
            <div class="acc-main">
              <b>@{a.login}</b>
              <small class="muted">id {a.user_id} · {usedBy(a.user_id).length ? "профили: " + usedBy(a.user_id).join(", ") : "не привязан к профилю"}</small>
            </div>
            <button class="pill" classList={{ danger: confirm() === a.user_id }} onClick={() => remove(a.user_id)} onBlur={() => setConfirm(null)}>
              {confirm() === a.user_id ? "Точно удалить?" : "Удалить"}
            </button>
          </div>
        )}
      </For>
      <div class="acc-login">
        <div class="set-label"><span>Войти</span>
          <small>1) Откройте <a href={LOGIN_URL} target="_blank" rel="noreferrer">chatterino.com/client_login</a>, войдите через Twitch и нажмите «Copy». 2) Вставьте строку сюда. Токен хранится в Windows Credential Manager, не в файлах.</small>
        </div>
        <div class="set-add">
          <input class="set-text mono" type="password" placeholder="username=…;user_id=…;client_id=…;oauth_token=…" value={text()} onInput={(e) => setText(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && login()} />
          <button class="pill accent" disabled={!text().trim()} onClick={login}>Войти</button>
        </div>
        <Show when={error()}><div class="set-error">{error()}</div></Show>
        <div class="set-add">
          <button class="pill" onClick={importLeafyrino}>Импорт из Leafyrino</button>
          <small class="muted">берёт аккаунты из settings.json Leafyrino (файл читается только на этом компьютере)</small>
        </div>
        <Show when={askPath()}>
          <div class="set-add">
            <input class="set-text mono" placeholder="C:\Users\…\AppData\Roaming\Chatterino2\Settings\settings.json" value={lfPath()} onInput={(e) => setLfPath(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && importLeafyrino()} />
            <button class="pill" disabled={!lfPath().trim()} onClick={importLeafyrino}>Импорт отсюда</button>
          </div>
        </Show>
      </div>
    </div>
  );
}

// ---------- профили ----------
const PARTS: [MigratePart, string][] = [["channels", "Каналы"], ["highlights", "Хайлайты"], ["ignores", "Игнор (люди и фразы)"], ["user_colors", "Свои цвета ников"], ["pins", "Свои закрепы"], ["commands", "Свои команды"]];

function ProfilesEditor() {
  const [name, setName] = createSignal("");
  const [copyFrom, setCopyFrom] = createSignal<string>("");
  const [confirm, setConfirm] = createSignal<string | null>(null);
  const [from, setFrom] = createSignal(profiles[0]?.name ?? "");
  const [to, setTo] = createSignal(profiles[1]?.name ?? "");
  // профили приходят позже, чем рисуется окно: «откуда» и «куда» не должны совпадать (В8)
  createEffect(() => {
    if (!profiles.some((p) => p.name === from())) setFrom(profiles[0]?.name ?? "");
    if (to() === from() || !profiles.some((p) => p.name === to())) setTo(profiles.find((p) => p.name !== from())?.name ?? "");
  });
  const [parts, setParts] = createSignal<MigratePart[]>(["highlights", "ignores", "user_colors"]);
  const [mode, setMode] = createSignal<"merge" | "replace">("merge");
  const [error, setError] = createSignal("");

  const fail = (r: { Err: string } | { Ok: unknown }) => { if ("Err" in r) { setError(r.Err); return true; } setError(""); return false; };
  const create = async () => {
    const n = name().trim();
    const r = copyFrom() ? await core.call("profiles.copy", { from: copyFrom(), name: n }) : await core.call("profiles.create", { name: n });
    if (fail(r)) return;
    setName("");
    await reloadProfiles();
    toast(copyFrom() ? `Профиль «${n}» — копия «${copyFrom()}» (без аккаунта)` : `Профиль «${n}» создан`);
  };
  const remove = async (n: string) => {
    if (confirm() !== n) { setConfirm(n); return; }
    setConfirm(null);
    if (fail(await core.call("profiles.delete", { name: n }))) return;
    await reloadProfiles();
    toast(`Профиль «${n}» удалён`);
  };
  const doMigrate = async () => {
    if (!parts().length) { setError("Выберите, что переносить"); return; }
    if (fail(await core.call("profiles.migrate", { from: from(), to: to(), parts: parts(), mode: mode() }))) return;
    await reloadProfiles();
    toast(`Перенесено: «${from()}» → «${to()}»`);
  };

  return (
    <div class="prof">
      <For each={profiles}>
        {(p, i) => (
          <div class="prof-row" classList={{ active: ui.profile === i() }}>
            <div class="prof-main">
              <b>{p.name}</b>
              <small class="muted">{p.channels.length} канал(ов) · {p.highlights.length} хайлайт(ов){ui.profile === i() ? " · активный" : ""}</small>
            </div>
            <select class="set-select" value={p.account ?? ""} title="Аккаунт профиля" onChange={(e) => setProfileAccount(p.name, e.currentTarget.value || null)}>
              <option value="">без аккаунта (только чтение)</option>
              <For each={accounts}>{(a) => <option value={a.user_id}>@{a.login}</option>}</For>
            </select>
            <Show when={ui.profile !== i()} fallback={<span class="pill ghost">активный</span>}>
              <button class="pill" onClick={() => useProfile(i())}>Сделать активным</button>
            </Show>
            <button class="pill" classList={{ danger: confirm() === p.name }} disabled={ui.profile === i()} title={ui.profile === i() ? "Активный профиль удалить нельзя" : ""} onClick={() => remove(p.name)} onBlur={() => setConfirm(null)}>
              {confirm() === p.name ? "Точно?" : "Удалить"}
            </button>
          </div>
        )}
      </For>

      <div class="prof-block">
        <div class="set-label"><span>Новый профиль</span><small>Копия переносит всё, кроме аккаунта.</small></div>
        <div class="set-add">
          <input class="set-text" placeholder="Имя профиля" value={name()} onInput={(e) => setName(e.currentTarget.value)} onKeyDown={(e) => e.key === "Enter" && create()} />
          <select class="set-select" value={copyFrom()} onChange={(e) => setCopyFrom(e.currentTarget.value)}>
            <option value="">пустой</option>
            <For each={profiles}>{(p) => <option value={p.name}>копия «{p.name}»</option>}</For>
          </select>
          <button class="pill accent" disabled={!name().trim()} onClick={create}>Создать</button>
        </div>
      </div>

      <div class="prof-block">
        <div class="set-label"><span>Перенос данных между профилями</span><small>Заметки о пользователях общие для всех профилей и не переносятся.</small></div>
        <div class="set-add">
          <select class="set-select" value={from()} onChange={(e) => setFrom(e.currentTarget.value)}><For each={profiles}>{(p) => <option value={p.name}>{p.name}</option>}</For></select>
          <span class="muted">→</span>
          <select class="set-select" value={to()} onChange={(e) => setTo(e.currentTarget.value)}><For each={profiles.filter((p) => p.name !== from())}>{(p) => <option value={p.name}>{p.name}</option>}</For></select>
        </div>
        <div class="chips">
          <For each={PARTS}>
            {([k, l]) => (
              <label class="chip check-chip" classList={{ on: parts().includes(k) }}>
                <input type="checkbox" checked={parts().includes(k)} onChange={(e) => setParts(e.currentTarget.checked ? [...parts(), k] : parts().filter((x) => x !== k))} />{l}
              </label>
            )}
          </For>
        </div>
        <div class="set-add">
          <span class="seg mini-seg">
            <button classList={{ on: mode() === "merge" }} onClick={() => setMode("merge")}>Добавить к имеющимся</button>
            <button classList={{ on: mode() === "replace" }} onClick={() => setMode("replace")}>Заменить</button>
          </span>
          <button class="pill accent" disabled={!to() || from() === to()} onClick={doMigrate}>Перенести</button>
        </div>
      </div>
      <Show when={error()}><div class="set-error">{error()}</div></Show>
    </div>
  );
}
