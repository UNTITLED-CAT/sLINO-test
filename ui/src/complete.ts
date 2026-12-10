// Автодополнение в поле ввода: «:» эмоуты, «/» команды, «@» ники, Tab по слову — как в Chatterino.
import { allMessages, emoteSets, inputHelp } from "./state";

export type Suggestion = { kind: "emote" | "command" | "user"; value: string; label: string; hint?: string; img?: string };

/** Команды для «/»: свои команды профиля и встроенные — список даёт ядро (input.commands). */
const commands = () => inputHelp.commands.map((c) => [c.name, c.custom ? "своя: " + c.description : (c.args ? c.args + " — " : "") + c.description] as [string, string]);

const uniqueEmotes = () => {
  const seen = new Map<string, { name: string; url: string; provider: string }>();
  for (const s of emoteSets) if (s.provider !== "recent") for (const e of s.emotes) if (!seen.has(e.name)) seen.set(e.name, { name: e.name, url: e.url, provider: s.title });
  return [...seen.values()];
};

const users = () => {
  const seen = new Map<string, string>();
  for (const m of [...allMessages()].reverse()) if (!seen.has(m.author.login)) seen.set(m.author.login, m.author.display_name);
  return [...seen.entries()];
};

/** Слово под кареткой: [начало, конец, текст]. */
export function wordAt(text: string, caret: number): [number, number, string] {
  let a = caret;
  while (a > 0 && !/\s/.test(text[a - 1])) a--;
  let b = caret;
  while (b < text.length && !/\s/.test(text[b])) b++;
  return [a, b, text.slice(a, b)];
}

const has = (hay: string, needle: string) => hay.toLowerCase().includes(needle.toLowerCase());
const starts = (hay: string, needle: string) => hay.toLowerCase().startsWith(needle.toLowerCase());
const rank = <T>(xs: T[], key: (x: T) => string, q: string) =>
  xs.filter((x) => has(key(x), q)).sort((x, y) => Number(starts(key(y), q)) - Number(starts(key(x), q)));

/** Подсказки для слова; tab=true — Tab по обычному слову (эмоуты и ники без префикса). */
export function suggest(word: string, atStart: boolean, tab = false): Suggestion[] {
  if (word.startsWith(":") && word.length >= 2) {
    return rank(uniqueEmotes(), (e) => e.name, word.slice(1)).slice(0, 8)
      .map((e) => ({ kind: "emote", value: e.name, label: e.name, hint: e.provider, img: e.url }));
  }
  if (word.startsWith("/") && atStart) {
    return commands().filter(([c]) => starts(c, word)).slice(0, 8).map(([c, h]) => ({ kind: "command", value: c, label: c, hint: h }));
  }
  if (word.startsWith("@") && word.length >= 2) {
    return rank(users(), ([l, d]) => l + " " + d, word.slice(1)).slice(0, 8)
      .map(([l, d]) => ({ kind: "user", value: "@" + l, label: d, hint: "@" + l }));
  }
  if (tab && word.length >= 2) {
    const em = rank(uniqueEmotes(), (e) => e.name, word).map((e) => ({ kind: "emote" as const, value: e.name, label: e.name, hint: e.provider, img: e.url }));
    const us = rank(users(), ([l, d]) => l + " " + d, word).map(([l, d]) => ({ kind: "user" as const, value: l, label: d, hint: "@" + l }));
    return [...em, ...us].slice(0, 8);
  }
  return [];
}
