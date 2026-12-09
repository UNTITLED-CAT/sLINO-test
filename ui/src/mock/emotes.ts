// Эмоуты-заглушки: нарисованы SVG прямо здесь, чтобы макет работал без сети.
import type { EmoteSet } from "../types/needed";

const svg = (body: string) =>
  "data:image/svg+xml;utf8," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">${body}</svg>`);

const face = (fill: string, inner: string, extra = "") =>
  svg(`${extra}<circle cx="32" cy="34" r="26" fill="${fill}"/>${inner}`);

const eyes = `<circle cx="23" cy="29" r="4" fill="#1b1b22"/><circle cx="41" cy="29" r="4" fill="#1b1b22"/>`;

export const EMOTE_ART: Record<string, { url: string; zw?: boolean; provider: string }> = {
  bobrHi: {
    provider: "twitch",
    url: face("#b07a4f", `${eyes}<rect x="27" y="40" width="5" height="8" fill="#fff"/><rect x="32" y="40" width="5" height="8" fill="#fff"/><path d="M24 40h16" stroke="#1b1b22" stroke-width="3" stroke-linecap="round"/>`,
      `<circle cx="12" cy="14" r="7" fill="#8a5a36"/><circle cx="52" cy="14" r="7" fill="#8a5a36"/>`),
  },
  meowYes: {
    provider: "7tv",
    url: face("#f2b25c", `${eyes}<path d="M24 42q8 7 16 0" stroke="#1b1b22" stroke-width="3" fill="none" stroke-linecap="round"/>`,
      `<path d="M8 22 14 2 28 14Z M56 22 50 2 36 14Z" fill="#e39b3d"/>`),
  },
  slinoHype: {
    provider: "7tv",
    url: face("#7c5cff", `<path d="M18 30l6-5 6 5M34 30l6-5 6 5" stroke="#fff" stroke-width="3.5" fill="none" stroke-linecap="round"/><ellipse cx="32" cy="45" rx="9" ry="6" fill="#1b1b22"/>`),
  },
  LULz: {
    provider: "bttv",
    url: face("#ffd34d", `<path d="M18 28q5-5 10 0M36 28q5-5 10 0" stroke="#1b1b22" stroke-width="3" fill="none" stroke-linecap="round"/><path d="M20 38q12 16 24 0Z" fill="#1b1b22"/><path d="M14 30q-3 8 2 10M50 30q3 8-2 10" stroke="#4fc3ff" stroke-width="3" fill="none"/>`),
  },
  sadge: {
    provider: "bttv",
    url: face("#6f8fb3", `${eyes}<path d="M24 47q8-7 16 0" stroke="#1b1b22" stroke-width="3" fill="none" stroke-linecap="round"/><path d="M41 34q-2 6 1 8" stroke="#bfe6ff" stroke-width="3" fill="none"/>`),
  },
  coolBobr: {
    provider: "ffz",
    url: face("#b07a4f", `<rect x="14" y="24" width="15" height="9" rx="3" fill="#111"/><rect x="35" y="24" width="15" height="9" rx="3" fill="#111"/><path d="M29 27h6" stroke="#111" stroke-width="3"/><path d="M25 43q7 5 14 0" stroke="#1b1b22" stroke-width="3" fill="none" stroke-linecap="round"/>`),
  },
  heartEyes: {
    provider: "ffz",
    url: face("#ff8fa3", `<path d="M23 34l-6-6a3.5 3.5 0 0 1 6-4 3.5 3.5 0 0 1 6 4Z M41 34l-6-6a3.5 3.5 0 0 1 6-4 3.5 3.5 0 0 1 6 4Z" fill="#d6203f"/><path d="M24 43q8 6 16 0" stroke="#1b1b22" stroke-width="3" fill="none" stroke-linecap="round"/>`),
  },
  manulStare: {
    provider: "7tv",
    url: face("#9e9488", `<circle cx="23" cy="31" r="7" fill="#f6e27a"/><circle cx="41" cy="31" r="7" fill="#f6e27a"/><circle cx="23" cy="31" r="3" fill="#111"/><circle cx="41" cy="31" r="3" fill="#111"/><path d="M28 44h8" stroke="#1b1b22" stroke-width="3" stroke-linecap="round"/>`,
      `<path d="M10 24 12 10 24 16Z M54 24 52 10 40 16Z" fill="#857b70"/>`),
  },
  okHand: {
    provider: "twitch",
    url: svg(`<circle cx="32" cy="32" r="28" fill="#2bd47d"/><path d="M20 33l8 8 16-18" stroke="#fff" stroke-width="6" fill="none" stroke-linecap="round" stroke-linejoin="round"/>`),
  },
  // zero-width: накладывается на предыдущий эмоут
  partyHat: {
    provider: "7tv",
    zw: true,
    url: svg(`<path d="M32 0 46 24H18Z" fill="#ff5ca8"/><circle cx="32" cy="2" r="4" fill="#ffe14d"/><path d="M24 14h16" stroke="#ffe14d" stroke-width="3"/>`),
  },
};

export const EMOTE_NAMES = Object.keys(EMOTE_ART);

const set = (provider: EmoteSet["provider"], title: string, names: string[]): EmoteSet => ({
  provider, title,
  emotes: names.map((n) => ({ id: n, name: n, url: EMOTE_ART[n].url, zero_width: !!EMOTE_ART[n].zw })),
});

export const EMOTE_SETS: EmoteSet[] = [
  set("recent", "Недавние", ["bobrHi", "slinoHype", "LULz", "manulStare"]),
  set("twitch", "Twitch", ["bobrHi", "okHand"]),
  set("7tv", "7TV", ["meowYes", "slinoHype", "manulStare", "partyHat"]),
  set("bttv", "BTTV", ["LULz", "sadge"]),
  set("ffz", "FFZ", ["coolBobr", "heartEyes"]),
];
