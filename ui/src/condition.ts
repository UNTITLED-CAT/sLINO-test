// Условия (И / ИЛИ / НЕ + проверки): человеческий текст и описание видов проверок для редактора.
// Общие для хайлайтов (ядро: Condition) и правил уведомлений (needed.ts: расширенный Condition).
import type { Condition } from "./types/needed";

export const ROLES: [string, string][] = [["broadcaster", "стример"], ["moderator", "модератор"], ["vip", "VIP"], ["subscriber", "подписчик"]];

/** Виды проверок. extended — только для правил уведомлений. */
export const LEAVES: { kind: string; label: string; extended?: boolean; make: () => Condition }[] = [
  { kind: "text_contains", label: "текст содержит", make: () => ({ text_contains: "" }) },
  { kind: "text_regex", label: "текст подходит под regex", make: () => ({ text_regex: "" }) },
  { kind: "author", label: "автор из списка", make: () => ({ author: [] }) },
  { kind: "author_role", label: "роль автора", make: () => ({ author_role: "moderator" }) },
  { kind: "first_message", label: "первое сообщение в канале", make: () => ({ first_message: true }) },
  { kind: "is_reply", label: "это ответ на сообщение", make: () => ({ is_reply: true }) },
  { kind: "highlight", label: "сработал хайлайт", extended: true, make: () => ({ highlight: "" }) },
  { kind: "stream", label: "стрим начался / закончился", extended: true, make: () => ({ stream: "online" }) },
  { kind: "rate_over", label: "чат оживился", extended: true, make: () => ({ rate_over: { messages: 30, per_seconds: 60 } }) },
  { kind: "cooldown_seconds", label: "не чаще, чем раз в", extended: true, make: () => ({ cooldown_seconds: 300 }) },
];

export const kindOf = (c: Condition) => Object.keys(c)[0];
export const isGroup = (c: Condition) => "all" in c || "any" in c;

/** Условие человеческим языком. */
export function conditionText(c: Condition): string {
  if ("all" in c) return c.all.length ? c.all.map(conditionText).join(" И ") : "всегда";
  if ("any" in c) return c.any.length ? "(" + c.any.map(conditionText).join(" ИЛИ ") + ")" : "никогда";
  if ("not" in c) return "НЕ " + conditionText(c.not);
  if ("author_role" in c) return `автор — ${ROLES.find((r) => r[0] === c.author_role)?.[1] ?? c.author_role}`;
  if ("author" in c) return `автор ∈ [${c.author.join(", ")}]`;
  if ("text_contains" in c) return `текст содержит «${c.text_contains}»`;
  if ("text_regex" in c) return `текст ~ /${c.text_regex}/`;
  if ("highlight" in c) return `хайлайт «${c.highlight}»`;
  if ("first_message" in c) return c.first_message ? "первое сообщение" : "не первое сообщение";
  if ("is_reply" in c) return c.is_reply ? "это ответ" : "не ответ";
  if ("stream" in c) return c.stream === "online" ? "стрим начался" : "стрим закончился";
  if ("rate_over" in c) return `> ${c.rate_over.messages} сообщ. за ${c.rate_over.per_seconds} с`;
  return `не чаще раза в ${c.cooldown_seconds} с`;
}
