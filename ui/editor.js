'use strict';
// 템플릿 편집기 화면. 영역은 격자 칸 단위({c, r, w, h})로 다루고, 저장할 때 화면 비율(0~1)로 바꾼다.

// 개발용 가짜 아이콘(실제로는 Rust가 실행 파일 아이콘을 PNG data URL로 넣어 준다).
const fakeIcon = (bg, fg, d) => 'data:image/svg+xml,' + encodeURIComponent(
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect x="2" y="2" width="28" height="28" rx="7" fill="${bg}"/><path d="${d}" fill="none" stroke="${fg}" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/></svg>`);

// 브라우저에서 단독으로 열었을 때(개발용) 쓰는 표본 데이터.
const SAMPLE = {
  config: {
    active: '개발 작업', gap: 8, drag_modifier: 'shift', theme: 'auto',
    hotkeys: { zone: 'ctrl+alt+{n}', launch: 'ctrl+alt+0', next: 'ctrl+alt+t' },
    templates: [
      { name: '좌우 2분할', hotkey: 'ctrl+alt+f1', zones: [{ x: 0, y: 0, w: 0.5, h: 1 }, { x: 0.5, y: 0, w: 0.5, h: 1 }] },
      { name: '개발 작업', hotkey: 'ctrl+alt+f3', launch_hotkey: 'ctrl+alt+shift+1', monitor: 1, grid: [12, 6], zones: [
        { x: 0, y: 0, w: 7 / 12, h: 1, app: { path: 'C:\\Program Files\\Microsoft VS Code\\Code.exe', reuse: true } },
        { x: 7 / 12, y: 0, w: 5 / 12, h: 0.5, app: { path: 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe', args: '--new-window http://localhost:5173', reuse: true } },
        { x: 7 / 12, y: 0.5, w: 3 / 12, h: 0.5, app: { path: 'C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe', reuse: true } },
        { x: 10 / 12, y: 0.5, w: 2 / 12, h: 0.5 },
      ] },
    ],
  },
  apps: [
    { path: 'C:\\Program Files\\Microsoft VS Code\\Code.exe', title: 'main.rs - WindowSplit' },
    { path: 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe', title: 'localhost:5173' },
    { path: 'C:\\Windows\\explorer.exe', title: 'mockups' },
  ],
  monitors: [{ w: 1366, h: 720, primary: true }, { w: 1920, h: 1080, primary: false }],
  icons: {
    'c:\\program files\\microsoft vs code\\code.exe': fakeIcon('#1F6FD8', '#fff', 'M12 10l-5 6 5 6M20 10l5 6-5 6'),
    'c:\\windows\\explorer.exe': fakeIcon('#F2B530', '#6B4A00', 'M7 11h7l2 2h9v10H7z'),
  },
  current: 0,
  error: null,
};
const INIT = window.__INIT__ || SAMPLE;
const send = (msg) => (window.ipc ? window.ipc.postMessage(JSON.stringify(msg)) : console.log('ipc', JSON.stringify(msg)));

const $ = (id) => document.getElementById(id);
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));

// 영역 번호 색. 라이트 8색은 화면 오버레이(overlay.rs)와 같은 값이다 — 바꾸면 Rust 쪽 테스트가 깨진다.
const COLORS = ['#2F6FEB', '#0F9D8C', '#E2801B', '#7D55E6', '#D0407A', '#0A8FC2', '#6E8B1F', '#B5562E'];
// 다크 테마(편집기 전용): 어두운 바탕에서 탁해 보이지 않도록 밝힌 톤.
const COLORS_DARK = ['#5B8FF5', '#2BB8A6', '#F09A3E', '#9C7BF0', '#E8679A', '#3BB0DE', '#9DBB45', '#D9784F'];
// 라이트 테마에서 흰 숫자를 얹는 배지 색. 밝은 색(청록·주황·하늘·올리브·분홍)은 진하게 해서 4.5:1을 넘긴다.
const INKS = ['#2F6FEB', '#0B7D70', '#A85A0A', '#7D55E6', '#C0356D', '#0878A3', '#5A7318', '#B5562E'];
// 테마마다 --z1…--z8(영역 색), --zi1…--zi8(배지 바탕)을 한 번만 정의한다. 영역은 var(--zN)을 참조하므로 테마를 바꾸면 CSS만으로 색이 바뀐다.
document.head.appendChild(Object.assign(document.createElement('style'), {
  textContent: `:root,[data-theme="light"]{${COLORS.map((c, i) => `--z${i + 1}:${c};--zi${i + 1}:${INKS[i]};`).join('')}}`
    + `[data-theme="dark"]{${COLORS_DARK.map((c, i) => `--z${i + 1}:${c};--zi${i + 1}:${c};`).join('')}}`,
}));
const zvar = (i) => `var(--z${(i % 8) + 1})`;
const zvars = (i) => `--c:${zvar(i)};--ci:var(--zi${(i % 8) + 1})`;

const DENSITIES = [[6, 4], [12, 6], [16, 9]];
const MAX_GRID = 24;
// name이 있으면 그대로, key가 있으면 번역한 이름을 보여준다.
const PRESETS = [
  { key: 'p2', zones: [[0, 0, 1 / 2, 1], [1 / 2, 0, 1 / 2, 1]] },
  { key: 'p3', zones: [[0, 0, 1 / 3, 1], [1 / 3, 0, 1 / 3, 1], [2 / 3, 0, 1 / 3, 1]] },
  { name: '2 × 2', zones: [[0, 0, 1 / 2, 1 / 2], [1 / 2, 0, 1 / 2, 1 / 2], [0, 1 / 2, 1 / 2, 1 / 2], [1 / 2, 1 / 2, 1 / 2, 1 / 2]] },
  { key: 'p21', zones: [[0, 0, 2 / 3, 1], [2 / 3, 0, 1 / 3, 1]] },
  { key: 'pMain', zones: [[0, 0, 2 / 3, 1], [2 / 3, 0, 1 / 3, 1 / 2], [2 / 3, 1 / 2, 1 / 3, 1 / 2]] },
];
// 값이 '<'로 시작하면 SVG 내용 그대로, 아니면 path의 d.
const ICONS = {
  plus: 'M12 5v14M5 12h14', close: 'M6 6l12 12M18 6L6 18', chev: 'M6 9l6 6 6-6',
  undo: 'M9 14L4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 0 11H11', redo: 'M15 14l5-5-5-5M20 9H9.5a5.5 5.5 0 0 0 0 11H13',
  trash: 'M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3', grid: 'M3 3h18v18H3zM3 9h18M3 15h18M9 3v18M15 3v18',
  info: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v5M12 7.8v.1', folder: 'M3 7.5A2 2 0 0 1 5 5.5h4l2 2h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
  cut: 'M6 15a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM18 15a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM8 16L19 4M16 16L5 4',
  minus: 'M5 12h14', copy: 'M9 9h11v11H9zM15 9V4H4v11h5', paste: 'M8 5H5v15h14V5h-3M8 3h8v4H8z', gap: 'M4 4h6v16H4zM14 4h6v16h-6z',
  play: 'M7 5v14l12-7z', none: 'M5 5l14 14M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z',
  check: 'M5 12.5l4.5 4.5L19 7.5', alert: 'M12 3.5L2.5 20h19zM12 10v4.5M12 17.3v.1',
  cursor: 'M6 3l13 7.5-5.8 1.6L10.5 18z', monitor: 'M3 4h18v12H3zM9 20h6M12 16v4',
  more: '<path d="M5 12h.01M12 12h.01M19 12h.01" stroke-width="3"/>',
  layout: 'M3 4h18v16H3zM11 4v16M11 12h10',
  gear: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>',
  moon: 'M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5z',
  auto: '<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M12 4v12" /><path d="M12 4h7a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-7z" fill="currentColor" stroke="none"/><path d="M9 20h6M12 16v4"/>',
};
const ic = (name) => {
  const body = ICONS[name];
  return `<svg class="ic" viewBox="0 0 24 24" fill="${name === 'play' ? 'currentColor' : 'none'}" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${body.startsWith('<') ? body : `<path d="${body}"/>`}</svg>`;
};
// 아이콘을 아직 못 얻은 앱의 타일 글리프(실존 상표 대신 일반 기호).
const GLYPHS = {
  code: 'M8.5 7.5L4 12l4.5 4.5M15.5 7.5L20 12l-4.5 4.5M13.5 5l-3 14',
  globe: 'M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17zM3.5 12h17M12 3.5c2.4 2.6 3.6 5.4 3.6 8.5s-1.2 5.9-3.6 8.5c-2.4-2.6-3.6-5.4-3.6-8.5S9.6 6.1 12 3.5z',
  term: 'M3 4.5h18v15H3zM7 9.5l3 2.5-3 2.5M12.5 15H17',
  folder: 'M3 7.5A2 2 0 0 1 5 5.5h4l2 2h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z',
  doc: 'M6.5 3h7.5l4 4v14h-11.5zM14 3v4h4M9.5 12h5M9.5 16h5',
  note: 'M5 3.5h14v17H5zM8.5 8.5h7M8.5 12h7M8.5 15.5h4',
  chat: 'M4 5.5h16v10.5H10l-5 4v-4H4zM8.5 10.5h.01M12 10.5h.01M15.5 10.5h.01',
  video: 'M3 6.5h12.5v11H3zM15.5 10.5l5.5-3v9l-5.5-3',
  sheet: 'M4 4h16v16H4zM4 9.5h16M4 14.5h16M10 4v16',
};

// ───────────── 설정 ↔ 편집 모델 변환 ─────────────

const aligned = (v, n) => Math.abs(v * n - Math.round(v * n)) < 1e-3;
/** 모든 경계가 격자선에 맞는 칸 수를 고른다. 선호값부터 보고, 없으면 가장 작은 값. */
function pickCount(edges, preferred) {
  const all = [...preferred, ...Array.from({ length: MAX_GRID }, (_, i) => i + 1)];
  return all.find((n) => edges.every((v) => aligned(v, n))) || preferred[0];
}
function toCells(z, cols, rows) {
  const c = clamp(Math.round(z.x * cols), 0, cols - 1);
  const r = clamp(Math.round(z.y * rows), 0, rows - 1);
  return {
    c, r,
    w: clamp(Math.round((z.x + z.w) * cols) - c, 1, cols - c),
    h: clamp(Math.round((z.y + z.h) * rows) - r, 1, rows - r),
  };
}
const gridCount = (v) => clamp(Math.round(Number(v)) || 1, 1, MAX_GRID);
function fromConfig(t) {
  const cols = t.grid ? gridCount(t.grid[0]) : pickCount(t.zones.flatMap((z) => [z.x, z.x + z.w]), [12, 6, 16]);
  const rows = t.grid ? gridCount(t.grid[1]) : pickCount(t.zones.flatMap((z) => [z.y, z.y + z.h]), [6, 4, 9]);
  return {
    name: t.name, hotkey: t.hotkey || '', launch: t.launch_hotkey || '', monitor: t.monitor || 0, cols, rows, // monitor 0 = 지정 안 함
    zones: t.zones.map((z) => ({ ...toCells(z, cols, rows), app: z.app ? { ...z.app } : null })),
  };
}
const frac = (n, d) => Math.round((n / d) * 1e6) / 1e6;
function toConfig(t) {
  const out = { name: t.name.trim(), grid: [t.cols, t.rows] };
  if (t.hotkey) out.hotkey = t.hotkey;
  if (t.launch) out.launch_hotkey = t.launch;
  if (t.monitor) out.monitor = t.monitor;
  out.zones = t.zones.map((z) => {
    const zone = { x: frac(z.c, t.cols), y: frac(z.r, t.rows), w: frac(z.w, t.cols), h: frac(z.h, t.rows) };
    if (z.app && z.app.path) {
      const app = { path: z.app.path, reuse: z.app.reuse !== false };
      if (z.app.args) app.args = z.app.args;
      if (z.app.match) app.match = z.app.match;
      if (z.app.title) app.title = z.app.title;
      zone.app = app;
    }
    return zone;
  });
  return out;
}

// ───────────── 상태와 실행 취소 ─────────────

/** 고를 수 있는 모니터 번호의 개수. 설정에 저장되며, 지금 연결된 모니터 수에 따라 바뀌지 않는다. */
const slotsOf = (cfg) => Math.max(1, cfg.monitor_count || INIT.monitors.length, ...cfg.templates.map((t) => t.monitor || 0));
/** 설정의 active 이름에 해당하는 템플릿 번호. 없으면 0(저장할 때 첫 템플릿이 활성이 된다). */
const activeOf = (cfg) => Math.max(0, cfg.templates.findIndex((t) => t.name === cfg.active));
const clone = (v) => JSON.parse(JSON.stringify(v));
/** 아이콘 표는 경로를 소문자로 바꾼 값을 키로 쓴다. */
const lowerKeys = (map) => Object.fromEntries(Object.entries(map || {}).map(([k, v]) => [k.toLowerCase(), v]));

const S = {
  cfg: INIT.config,
  tpls: INIT.config.templates.map(fromConfig),
  ti: activeOf(INIT.config),
  // 활성 템플릿은 이름이 아니라 번호로 따라간다. 이름을 고치는 도중 다른 템플릿과 이름이 잠깐 같아져도 활성이 넘어가지 않게.
  act: activeOf(INIT.config),
  sel: null, // 선택한 영역 번호
  filling: null,
  apps: INIT.apps || [],
  icons: lowerKeys(INIT.icons), // 경로(소문자) → 아이콘 data URL
  customGrid: false,
  advOpen: false,
  dirty: false,
  testing: false, // 앱 묶음 테스트가 도는 중
  testTi: -1, // 테스트를 시작한 템플릿 번호(그 템플릿에서만 영역에 진행 표시를 한다)
  testDone: 0, // 테스트가 모두 성공한 시각. 잠깐 "배치됨" 표시를 띄운다.
  fx: null, // 막 생긴 영역의 등장 효과: { t: 시각, idx: [영역 번호…] }
  win: { maximized: false, focused: true },
  clip: null, // 복사한 영역: { fw, fh(화면 대비 크기), app }
  slots: slotsOf(INIT.config),
  // 마지막으로 불러오거나 저장한 설정. 바깥에서 설정이 바뀌었을 때 편집기에서 손대지 않은 값을 가려내는 기준.
  base: clone(INIT.config),
  // 트레이가 지금 모니터마다 쓰는 템플릿: [{ mon(1부터), name }]. null = 트레이가 떠 있지 않음, undefined = 모름(표시하지 않음).
  active: INIT.active,
  activating: null, // 켜 달라고 보낸 템플릿 이름(onActive가 올 때까지 단추를 막는다)
  testFails: null, // 마지막 테스트에서 실패한 영역: { 영역 번호: 'launch' | 'window' }. 다음 편집·테스트 때 지운다.
};
const MAX_MONITORS = 6;
const tpl = () => S.tpls[S.ti];
const snapshot = () => JSON.stringify({ tpls: S.tpls, ti: S.ti, gap: S.cfg.gap, act: S.act, slots: S.slots, language: S.cfg.language, theme: S.cfg.theme });
let undoStack = [];
let redoStack = [];
let last = snapshot();
/**
 * 저장될 내용만 뽑은 비교 열쇠(보고 있는 탭, 저장 안 되는 표시용 값은 뺀다).
 * 실행 취소로 마지막 저장 상태와 같아지면 '저장됨'으로 돌아가게 하는 데 쓴다.
 */
const savedKeyOf = (o) => JSON.stringify({
  t: o.tpls.map(toConfig), gap: +o.gap || 0, act: o.act, slots: o.slots,
  language: o.language || 'auto', theme: o.theme === 'light' || o.theme === 'dark' ? o.theme : 'auto',
});
/** 설정 파일 모양(cfg)에서 같은 열쇠를 만든다. */
const cfgKeyOf = (cfg) => savedKeyOf({ tpls: cfg.templates.map(fromConfig), gap: cfg.gap, act: activeOf(cfg), slots: slotsOf(cfg), language: cfg.language, theme: cfg.theme });
let savedKey = savedKeyOf(JSON.parse(last)); // 마지막으로 불러오거나 저장한 상태
const isDirty = (snap) => savedKeyOf(JSON.parse(snap)) !== savedKey;

/** 상태를 바꾼 뒤 부른다. 실행 취소 지점을 남긴다. */
function commit({ keepTest = false } = {}) {
  const now = snapshot();
  if (now === last) return;
  undoStack.push(last);
  if (undoStack.length > 200) undoStack.shift();
  redoStack = [];
  last = now;
  S.dirty = isDirty(now);
  // 영역별 테스트 결과는 편집하면 더는 맞지 않으므로 지운다.
  if (S.testFails && !keepTest && S.testTi === S.ti) {
    S.testFails = null;
    queueMicrotask(() => {
      if (!drag) renderZones();
      renderCards();
    });
  }
  renderFoot();
  renderStatus(); // "저장하고 켜기" ↔ "이 템플릿 켜기"
}
function restore(snap) {
  resetEditing();
  const o = JSON.parse(snap);
  const end = o.tpls.length - 1;
  Object.assign(S, { tpls: o.tpls, ti: clamp(o.ti, 0, end), act: clamp(o.act, 0, end), slots: o.slots, sel: null, dirty: isDirty(snap) });
  S.cfg.gap = o.gap;
  S.cfg.language = o.language;
  S.cfg.theme = o.theme;
  last = snap;
  render();
}
function undo() {
  if (!undoStack.length) return;
  redoStack.push(last);
  restore(undoStack.pop());
}
function redo() {
  if (!redoStack.length) return;
  undoStack.push(last);
  restore(redoStack.pop());
}

/** 목록에서 `from`번을 빼서 `to`번에 넣었을 때, 원래 `i`번이던 항목의 새 번호. */
function movedIndex(i, from, to) {
  if (i === from) return to;
  if (from < i && i <= to) return i - 1;
  if (to <= i && i < from) return i + 1;
  return i;
}

// ───────────── 테마 ─────────────

const darkQuery = matchMedia('(prefers-color-scheme: dark)');
const themePref = () => (S.cfg.theme === 'light' || S.cfg.theme === 'dark' ? S.cfg.theme : 'auto');
let sentTheme = themePref(); // Rust에 마지막으로 알린 테마 설정(창 테두리·그림자를 바로 맞추게)
/** 테마를 화면에 적용한다. "auto"는 Windows 앱 모드(prefers-color-scheme)를 따른다. */
function applyTheme() {
  const pref = themePref();
  document.documentElement.dataset.theme = pref === 'auto' ? (darkQuery.matches ? 'dark' : 'light') : pref;
  if (pref !== sentTheme) {
    sentTheme = pref;
    send({ cmd: 'theme', value: pref });
  }
}
darkQuery.addEventListener('change', applyTheme);

// ───────────── 영역 계산 ─────────────

const overlaps = (a, b) => a.c < b.c + b.w && b.c < a.c + a.w && a.r < b.r + b.h && b.r < a.r + a.h;
/** 격자 안에 있고 다른 영역과 겹치지 않는지. `skip`번 영역은 비교에서 뺀다. */
function fits(rect, skip) {
  const t = tpl();
  if (![rect.c, rect.r, rect.w, rect.h].every(Number.isInteger)) return false;
  if (rect.w < 1 || rect.h < 1 || rect.c < 0 || rect.r < 0 || rect.c + rect.w > t.cols || rect.r + rect.h > t.rows) return false;
  return t.zones.every((z, i) => i === skip || !overlaps(rect, z));
}
function freeCells() {
  const t = tpl();
  const used = new Set();
  for (const z of t.zones) for (let c = z.c; c < z.c + z.w; c++) for (let r = z.r; r < z.r + z.h; r++) used.add(c + ',' + r);
  return t.cols * t.rows - used.size;
}
const hasOverlap = () => tpl().zones.some((a, i) => tpl().zones.some((b, j) => j > i && overlaps(a, b)));
const pct = (n, d) => Math.round((n / d) * 100) + '%';

function appName(path) {
  const trimmed = String(path).replace(/[\\/]+$/, '');
  const file = trimmed.split(/[\\/]/).pop() || String(path);
  return file.replace(/\.exe$/i, '') || file;
}
/** 아이콘이 없을 때 쓸 글리프. 알 만한 종류가 아니면 null(머리글자 타일). */
function glyphOf(path) {
  const p = String(path).toLowerCase();
  const n = appName(p);
  if (/^(https?:|www\.)/.test(p) || /^(chrome|msedge|firefox|brave|opera|vivaldi|whale|iexplore)$/.test(n)) return 'globe';
  if (/^(code|code - insiders|devenv|idea64|pycharm64|webstorm64|rider64|sublime_text|notepad\+\+|cursor|zed)$/.test(n)) return 'code';
  if (/^(wt|windowsterminal|cmd|powershell|pwsh|wsl|bash|conhost)$/.test(n)) return 'term';
  if (n === 'explorer' || /[\\/]$/.test(p)) return 'folder';
  if (/^(notepad|wordpad)$/.test(n) || /\.(txt|md|log|ini)$/.test(p)) return 'note';
  if (n === 'excel' || /\.(xlsx?|csv)$/.test(p)) return 'sheet';
  if (/^(winword|hwp|acrord32|acrobat|powerpnt)$/.test(n) || /\.(docx?|hwpx?|pdf|pptx?)$/.test(p)) return 'doc';
  if (/^(kakaotalk|slack|teams|ms-teams|discord|telegram|line)$/.test(n)) return 'chat';
  if (/^(zoom|webex|obs64)$/.test(n)) return 'video';
  return null;
}
/** 앱 타일: 추출한 아이콘이 있으면 그 그림, 없으면 이름으로 정한 색의 그라데이션 글리프(또는 머리글자). */
function appTile(path, size) {
  const s = size ? ` style="--s:${size}px"` : '';
  const key = String(path).toLowerCase();
  const tile = `data-icon="${esc(key)}"`;
  const url = S.icons[key];
  if (url) return `<span class="gt img" ${tile}${s}><img src="${esc(url)}" alt="" draggable="false"></span>`;
  const name = appName(path);
  let hash = 0;
  for (const ch of name.toLowerCase()) hash = (hash * 31 + ch.charCodeAt(0)) % 360;
  const glyph = glyphOf(path);
  const inner = glyph
    ? `<svg viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="${GLYPHS[glyph]}"/></svg>`
    : `<b>${esc(name.charAt(0).toUpperCase() + name.slice(1, 2).toLowerCase())}</b>`;
  return `<span class="gt" ${tile} style="--a:hsl(${hash} 52% 46%)${size ? `;--s:${size}px` : ''}">${inner}</span>`;
}
/** 앱을 지정하지 않은 영역의 빈 타일. */
const noAppTile = (size) => `<span class="gnone"${size ? ` style="--s:${size}px"` : ''}>${size && size < 26 ? '' : ic('plus')}</span>`;
function prettyKey(hk) {
  return hk.split('+').map((k) => (k.length <= 1 ? k.toUpperCase() : k.charAt(0).toUpperCase() + k.slice(1))).join('+');
}
/** 단축키를 키캡 여러 개로. `combo`는 보기 좋게 바꾼 문자열(prettyKey 결과). */
const keys = (combo) => (combo ? `<span class="keys">${combo.split('+').map((k) => `<kbd class="kbd">${esc(k)}</kbd>`).join('')}</span>` : '');
function zoneHotkey(i) {
  const pattern = (S.cfg.hotkeys && S.cfg.hotkeys.zone) || '';
  return i < 9 && pattern.includes('{n}') ? prettyKey(pattern.replace('{n}', i + 1)) : '';
}
const thumb = (t) => `<span class="thumb">${t.zones.map((z, i) => `<b style="left:${(z.c / t.cols) * 100}%;top:${(z.r / t.rows) * 100}%;width:${(z.w / t.cols) * 100}%;height:${(z.h / t.rows) * 100}%;background:${zvar(i)}"></b>`).join('')}</span>`;
/** 분할 모양 미리보기(영역 색 사각형). */
const sameRect = (a, b) => a.c === b.c && a.r === b.r && a.w === b.w && a.h === b.h;
function presetOn(p, t) {
  return p.zones.length === t.zones.length && p.zones.every(([x, y, w, h]) => {
    const rect = toCells({ x, y, w, h }, t.cols, t.rows);
    return t.zones.some((z) => sameRect(z, rect));
  });
}
function presetSvg(p, w, h) {
  return `<svg class="pv" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}" aria-hidden="true">${p.zones.map(([x, y, zw, zh], i) => `<rect x="${x * w + 1}" y="${y * h + 1}" width="${zw * w - 2}" height="${zh * h - 2}" rx="2" style="fill:color-mix(in srgb,${zvar(i)} 34%,transparent);stroke:${zvar(i)}" stroke-width="1.4"/>`).join('')}</svg>`;
}
/** 템플릿이 쓰는 모니터 설명: { name, dims }. */
function monInfo(t) {
  if (!t.monitor) return { name: tr('cursorMon'), dims: '' };
  const m = INIT.monitors[t.monitor - 1];
  return { name: tr('monN', t.monitor), dims: m ? `${m.w} × ${m.h}${m.primary ? ` · ${tr('primary')}` : ''}` : tr('monGoneShort') };
}

// ───────────── 켜진 템플릿(트레이 상태) ─────────────

/** 트레이가 아는(저장된) 이름. 한 번도 저장하지 않았거나 이름을 고친 뒤 저장하지 않았으면 null. */
function savedName(t) {
  const n = t.name.trim();
  return !t.fresh && S.base.templates.some((x) => x.name.trim() === n) ? n : null;
}
/** 이 템플릿이 지금 켜져 있는 모니터 번호들(작은 수부터). 모르거나 꺼져 있으면 []. */
function monsOn(t) {
  const n = savedName(t);
  if (!Array.isArray(S.active) || !n) return [];
  return [...new Set(S.active.filter((a) => a && a.name === n).map((a) => +a.mon))].sort((a, b) => a - b);
}
/** 켜짐 여부. 트레이 상태를 모르거나(undefined) 트레이가 없으면(null) null. */
const isOn = (t) => (Array.isArray(S.active) ? monsOn(t).length > 0 : null);
const multiMon = () => INIT.monitors.length > 1;
/** "Shift 끌기" 처럼 창을 놓는 방법의 짧은 이름. */
const dragUse = () => (dragKeyName() ? tr('dragUse', dragKeyName()) : tr('dragUseNone'));

// ───────────── 그리기 ─────────────

/** 고정된 화면 문구(HTML의 data-i18n, data-i18n-tip)와 언어 선택 칸을 지금 언어로 맞춘다. */
let staticKey = '';
function renderStatic() {
  LANG = resolveLanguage(S.cfg.language, INIT.system_language);
  const chosen = Object.hasOwn(I18N, S.cfg.language) ? S.cfg.language : 'auto';
  // 언어가 그대로면 다시 그리지 않는다(언어 선택 칸이 열린 채 다시 만들어지지 않게).
  if (staticKey === LANG + chosen) return;
  staticKey = LANG + chosen;
  document.documentElement.lang = LANG;
  if (!$('intro').hidden) renderIntro();
  for (const el of document.querySelectorAll('[data-i18n]')) el.textContent = tr(el.dataset.i18n);
  for (const el of document.querySelectorAll('[data-i18n-tip]')) {
    el.title = tr(el.dataset.i18nTip);
    if (el.tagName !== 'DIV') el.setAttribute('aria-label', tr(el.dataset.i18nTip));
  }
  $('lang').title = tr('langTip');
  $('lang').setAttribute('aria-label', tr('language'));
  $('lang').innerHTML = `<option value="auto">${tr('langAuto')}</option>`
    + LANGUAGES.map(([code, name]) => `<option value="${code}">${name}</option>`).join('');
  $('lang').value = chosen;
  $('addTpl').innerHTML = `${ic('plus')}<span class="atl">${tr('newTpl')}</span>`;
  $('gear').innerHTML = ic('gear');
  $('delTpl').innerHTML = ic('trash');
  for (const b of document.querySelectorAll('[data-clr]')) {
    b.innerHTML = ic('close');
    b.title = tr('clearKey');
    b.setAttribute('aria-label', tr('clearKey'));
  }
  renderWinState();
}

// 키보드로 누를 수 있는 요소의 속성. `on`이 있으면 눌림 상태를 함께 알린다.
const BTN = 'tabindex="0" role="button"';
const pressed = (on) => `${BTN} aria-pressed="${on ? 'true' : 'false'}"`;

/** 포커스가 있던 요소를 다시 찾을 선택자(id 또는 data-* 속성). */
function focusSelector(el) {
  if (el.id) return '#' + CSS.escape(el.id);
  const parts = Object.entries(el.dataset).map(([k, v]) => `[data-${k.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase())}="${CSS.escape(v)}"]`);
  return parts.length ? parts.join('') : null;
}
/** innerHTML을 바꾸되, 그 안에 포커스가 있었으면 새로 만든 같은 요소로 옮긴다(키보드로 쓰는 중에 포커스를 잃지 않게). */
function setHTML(el, html) {
  const active = document.activeElement;
  const key = active && active !== el && el.contains(active) ? focusSelector(active) : null;
  el.innerHTML = html;
  const again = key && el.querySelector(key);
  if (again) again.focus({ preventScroll: true });
}

// ───────────── 키보드: 묶음마다 Tab 정지점 하나(roving tabindex) ─────────────
// 묶음 안에서는 화살표로 움직이고, Tab은 다음 묶음으로 건너간다. 묶음에 다시 들어오면 마지막 항목으로 간다.
const ROVES = {
  titlebar: { sel: '[data-tab]:not([hidden]), #more:not([hidden]), #addTpl, #gear', def: '.tab.on', keys: 'h' },
  bar: { sel: '[data-density], #gcols, #grows, [data-preset], #gap, [data-act]:not(:disabled)', def: '[data-density].on, #gcols', keys: 'h' },
  zones: { sel: '.blk', def: '.blk.sel', keys: null }, // 무대 영역: 화살표는 영역 이동(zoneKey)
  mons: { sel: '.mon[role="button"]:not(.off)', def: '.mon.on', keys: 'h' },
  cards: { sel: '.zhead', def: '.zhead[aria-expanded="true"]', keys: 'v' },
};
const roveMem = {}; // 묶음 id → 마지막으로 포커스가 있던 항목의 선택자
const roveItems = (id) => [...$(id).querySelectorAll(ROVES[id].sel)].filter((el) => !el.disabled);
/** 묶음에서 한 항목만 Tab으로 갈 수 있게(tabindex 0) 하고 나머지는 -1로 둔다. 다시 그린 뒤마다 부른다. */
function rove(id) {
  const items = roveItems(id);
  if (!items.length) return;
  const pick = (s) => (s ? items.find((el) => el.matches(s)) : null);
  const cur = items.find((el) => el === document.activeElement) || pick(roveMem[id]) || pick(ROVES[id].def) || items[0];
  for (const el of items) el.tabIndex = el === cur ? 0 : -1;
}
/** 지금 Tab 정지점인 항목(F6으로 그 묶음에 들어갈 때). */
const roveCurrent = (id) => roveItems(id).find((el) => el.tabIndex === 0) || roveItems(id)[0] || null;
function roveOf(el) {
  return el instanceof Element ? Object.keys(ROVES).find((id) => $(id).contains(el) && el.matches(ROVES[id].sel)) || null : null;
}
/** 묶음 안 화살표 이동. 처리했으면 true. */
function roveKey(e, el) {
  const id = roveOf(el);
  if (!id || !ROVES[id].keys || e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return false;
  const [prev, next] = ROVES[id].keys === 'h' ? ['ArrowLeft', 'ArrowRight'] : ['ArrowUp', 'ArrowDown'];
  if (![prev, next, 'Home', 'End'].includes(e.key)) return false;
  if (el.tagName === 'INPUT' && (e.key === 'Home' || e.key === 'End')) return false;
  e.preventDefault();
  const items = roveItems(id);
  const at = items.indexOf(el);
  const to = items[e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : clamp(at + (e.key === next ? 1 : -1), 0, items.length - 1)];
  if (to) {
    to.focus();
    if (to.tagName === 'INPUT') try { to.select(); } catch { /* 숫자 칸은 select가 없을 수 있다 */ }
  }
  return true;
}
document.addEventListener('focusin', (e) => {
  const id = roveOf(e.target);
  if (id) {
    roveMem[id] = focusSelector(e.target);
    rove(id);
  }
  syncKf();
});
document.addEventListener('focusout', () => queueMicrotask(syncKf));

/** 키보드 포커스가 있는 영역(무대 블록 또는 오른쪽 목록 줄)을 양쪽에서 함께 강조한다. */
let kfZone = null;
function syncKf() {
  const a = document.activeElement;
  const z = a && a.matches && a.matches('#zones .blk') ? +a.dataset.z : a && a.matches && a.matches('.zhead') ? +a.dataset.zh : null;
  for (const el of document.querySelectorAll('.kf')) el.classList.remove('kf');
  if (z !== null) {
    document.querySelector(`#zones .blk[data-z="${z}"]`)?.classList.add('kf');
    document.querySelector(`[data-card="${z}"]`)?.classList.add('kf');
  }
  if (z !== kfZone) {
    kfZone = z;
    renderHint();
  }
}
/** 무대에서 키보드 포커스를 받은 영역 번호(없으면 null). */
const focusedBlk = () => (document.activeElement && document.activeElement.matches('#zones .blk') ? +document.activeElement.dataset.z : null);

function render() {
  if (S.sel !== null && S.sel >= tpl().zones.length) S.sel = null;
  applyTheme();
  renderStatic();
  renderTabs();
  renderBar();
  renderGrid();
  renderCards();
  renderForm();
  renderFoot();
}

/** 번호가 적힌 모니터 그림. */
const monIcon = (n) => `<svg class="mico" viewBox="0 0 24 19" aria-hidden="true"><rect class="s" x="1.5" y="1.5" width="21" height="12.5" rx="2.2"/><path class="st" d="M9 17.5h6M12 14v3.5"/><text x="12" y="10.6" text-anchor="middle">${n}</text></svg>`;

/** "사용 중" 또는 "사용 중 · 모니터 1, 2"(모니터가 2대 이상일 때). 꺼져 있으면 ''. */
function onLabel(t) {
  const mons = monsOn(t);
  if (!mons.length) return '';
  return multiMon() ? `${tr('tabOn')} · ${mons.map((n) => tr('monN', n)).join(', ')}` : tr('tabOn');
}
/** 탭 툴팁: 이름 · 모니터 · 전환 키 · 앱 묶음 키 · 사용 중. */
const tabTitle = (t) => [t.name || tr('noName'), monInfo(t).name, t.hotkey ? tr('tipSwitch', prettyKey(t.hotkey)) : '',
  t.launch ? tr('tipLaunch', prettyKey(t.launch)) : '', onLabel(t)].filter(Boolean).join(' · ');
function renderTabs() {
  if (reorder?.kind === 'tab') return;
  const canDelete = S.tpls.length > 1;
  setHTML($('tabs'), S.tpls.map((t, i) => {
    const mons = monsOn(t);
    // 켜진 템플릿: 초록 점. 모니터가 2대 이상이면 어느 모니터인지 작은 숫자를 함께 적는다.
    const on = mons.length ? `<span class="ton" title="${esc(onLabel(t))}" aria-label="${esc(onLabel(t))}">${multiMon() ? mons.join('·') : ''}</span>` : '';
    // ×는 마우스용. 키보드는 탭에서 Delete(확인 대화상자)로 지운다.
    return `
    <div class="tab ${i === S.ti ? 'on' : ''}" data-tab="${i}" title="${esc(tabTitle(t))}" ${pressed(i === S.ti)}>${thumb(t)}<span class="nm">${esc(t.name) || tr('noName')}</span>${on}${t.monitor ? `<span class="mb">${t.monitor}</span>` : ''}
      ${canDelete ? `<span class="x" data-close="${i}" title="${tr('delTpl')} (Delete)" aria-hidden="true">${ic('close')}</span>` : ''}</div>`;
  }).join(''));
  fitTabs();
}
/** 제목 표시줄에 다 들어가지 않는 탭은 뒤에서부터 숨기고 "⋯ N" 단추로 모은다. 선택한 탭은 항상 보인다. */
let hiddenTabs = [];
function fitTabs() {
  const box = $('tabs');
  const more = $('more');
  const els = [...box.children];
  els.forEach((el) => { el.hidden = false; });
  hiddenTabs = [];
  const label = () => {
    more.innerHTML = `${ic('more')}<span class="cnt">${hiddenTabs.length || 1}</span>`;
    more.title = tr('moreTpl', hiddenTabs.length);
    more.setAttribute('aria-label', more.title);
  };
  more.hidden = true;
  if (box.scrollWidth <= box.clientWidth + 1) {
    closeMore();
    return rove('titlebar');
  }
  more.hidden = false;
  label(); // 단추 자리를 먼저 잡아 두고 잰다
  const order = els.map((_, i) => i).filter((i) => i !== S.ti).reverse();
  for (let pass = 0; pass < 2; pass++) {
    while (box.scrollWidth > box.clientWidth + 1 && order.length) {
      const i = order.shift();
      els[i].hidden = true;
      hiddenTabs.push(i);
    }
    label(); // 숫자 자릿수가 바뀌면 단추 너비도 바뀌므로 한 번 더 잰다
  }
  hiddenTabs.sort((a, b) => a - b);
  // 숨길 탭이 없으면(선택 탭 하나만 남은 경우) "⋯ 0"을 띄우지 않는다.
  if (!hiddenTabs.length) {
    more.hidden = true;
    closeMore();
  }
  rove('titlebar');
}

function renderBar() {
  const t = tpl();
  const preset = DENSITIES.findIndex(([c, r]) => c === t.cols && r === t.rows);
  const custom = S.customGrid || preset < 0;
  // 좁은 창에서는 글자(.t)를 숨기고 아이콘만 남기므로, 같은 뜻을 툴팁으로도 둔다.
  setHTML($('bar'), `
    <span class="tlabel" title="${tr('density')}">${ic('grid')}<span class="t">${tr('density')}</span></span>
    <div class="seg" role="group" aria-label="${tr('density')}">${DENSITIES.map(([c, r], i) => `<span class="${!custom && i === preset ? 'on' : ''}" data-density="${i}" ${pressed(!custom && i === preset)}>${c} × ${r}</span>`).join('')}${custom
      ? `<span class="on custom"><span class="cn">${tr('custom')}</span><input id="gcols" type="number" min="1" max="${MAX_GRID}" value="${t.cols}" aria-label="${tr('gcols')}"><i class="mute">×</i><input id="grows" type="number" min="1" max="${MAX_GRID}" value="${t.rows}" aria-label="${tr('grows')}"></span>`
      : `<span data-density="custom" ${BTN}>${tr('custom')}</span>`}</div>
    <span class="vsep"></span>
    <div class="presets" role="group" aria-label="${tr('presets')}">${PRESETS.map((p, i) => {
      const on = presetOn(p, t);
      const name = p.name || tr(p.key);
      return `<span class="pbtn${on ? ' on' : ''}" data-preset="${i}" aria-label="${esc(name)}" title="${esc(tr('presetTip', name))}" ${pressed(on)}>${presetSvg(p, 28, 18)}<span class="t">${name}</span><span class="ts">${p.name || tr(p.key + 's')}</span></span>`;
    }).join('')}</div>
    <span class="grow"></span>
    <span class="tlabel help" title="${tr('gap')} — ${tr('gapTip')}">${ic('gap')}<span class="t">${tr('gap')}</span>${ic('info')}</span>
    <div class="custom"><input id="gap" type="number" min="0" max="64" value="${S.cfg.gap}" aria-label="${tr('gap')} (px) — ${tr('gapTip')}" title="${tr('gapTip')}"><span class="mute">px</span></div>
    <span class="vsep"></span>
    <button class="ibtn" data-act="undo" title="${tr('undo')}" aria-label="${tr('undo')}" ${undoStack.length ? '' : 'disabled'}>${ic('undo')}</button>
    <button class="ibtn" data-act="redo" title="${tr('redo')}" aria-label="${tr('redo')}" ${redoStack.length ? '' : 'disabled'}>${ic('redo')}</button>
    <span class="vsep"></span>
    <button class="btn ghost" data-act="clear" title="${tr('clear')}" aria-label="${tr('clear')}" ${t.zones.length ? '' : 'disabled'}>${ic('trash')}<span class="t">${tr('clearShort')}</span></button>`);
  rove('bar');
}

/** 캔버스에 보이는 영역 간격(px). 실제 간격을 따르되 너무 붙거나 벌어지지 않게 한다. */
const gapPx = () => clamp(Math.round(+S.cfg.gap || 0), 3, 12);
/**
 * 격자 크기는 편집 창 크기로만 정해진다(CSS로 무대를 꽉 채움). 탭, 모니터, 격자 밀도, 영역 편집과는 무관하게 항상 같은 크기다.
 * 여기서는 빈 칸 점·격자선을 그릴 칸 간격(--tw, --th)만 잰다.
 */
function layout() {
  const grid = $('zones');
  const t = tpl();
  const g = gapPx();
  const box = grid.getBoundingClientRect();
  grid.style.setProperty('--g', g + 'px');
  grid.style.setProperty('--tw', (box.width - g) / t.cols + 'px');
  grid.style.setProperty('--th', (box.height - g) / t.rows + 'px');
}

let gridKey = '';
function renderGrid() {
  const t = tpl();
  if (gridKey !== `${t.cols}x${t.rows}`) {
    gridKey = `${t.cols}x${t.rows}`;
    // minmax(0, 1fr): 칸 안의 내용이 칸 크기를 밀어내지 못하게 해서 모든 칸이 항상 같은 크기가 되게 한다.
    $('zones').style.gridTemplateColumns = `repeat(${t.cols},minmax(0,1fr))`;
    $('zones').style.gridTemplateRows = `repeat(${t.rows},minmax(0,1fr))`;
  }
  layout();
  renderZones();
  renderStage();
}

const place = (z) => `grid-column:${z.c + 1}/${z.c + z.w + 1};grid-row:${z.r + 1}/${z.r + z.h + 1}`;
const HANDLES = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'].map((h) => `<span class="h ${h}" data-h="${h}"></span>`).join('');

/** 앱 묶음 테스트 진행 표시(영역 오른쪽 위 칩). */
function testChip(i) {
  if (S.testTi !== S.ti || !tpl().zones[i]?.app) return '';
  if (S.testing) return `<span class="chip run"><span class="spin"></span><span class="ct">${tr('chipRun')}</span></span>`;
  const why = failOf(i);
  if (why) {
    const label = tr(why === 'launch' ? 'chipNoRun' : 'chipNoWin');
    return `<span class="chip bad" title="${esc(label)}">${ic('alert')}<span class="ct">${label}</span></span>`;
  }
  if (Date.now() - S.testDone < 2600) return `<span class="chip ok">${ic('check')}<span class="ct">${tr('chipDone')}</span></span>`;
  return '';
}
/** 마지막 테스트에서 `i`번 영역이 실패한 까닭('launch' | 'window'). 이 템플릿의 테스트가 아니거나 성공했으면 null. */
const failOf = (i) => (S.testFails && S.testTi === S.ti && !S.testing && tpl().zones[i]?.app ? S.testFails[i] || null : null);
/** 막 생긴 영역이면 튀어나오는 효과. 다시 그려도 이어지도록 지난 시간만큼 음수 지연을 준다. */
function popFx(i) {
  if (!S.fx || !S.fx.idx.includes(i)) return null;
  const el = Date.now() - S.fx.t - S.fx.idx.indexOf(i) * 35;
  return el < 220 ? -Math.max(0, el) : null;
}
const sizeLabel = (z, t) => `<b>${tr('cells', z.w, z.h)}</b><i> · ${pct(z.w, t.cols)} × ${pct(z.h, t.rows)}</i>`;
function zoneHTML(z, i, swap) {
  const app = z.app;
  const sel = i === S.sel;
  const key = zoneHotkey(i);
  const pop = popFx(i);
  const cls = ['blk', sel && 'sel', swap && swap.includes(i) && 'swap', drag && drag.i === i && drag.type === 'resize' && 'rz',
    drag && drag.i === i && drag.type === 'move' && drag.moved && 'mv', pop !== null && 'zpop', S.testing && S.testTi === S.ti && app && 'run',
    failOf(i) && 'fail'].filter(Boolean).join(' ');
  const chip = testChip(i);
  const t = tpl();
  const label = `${tr('zoneN', i + 1)} · ${app ? appName(app.path) : tr('appNone')} · ${tr('tech', tr('cells', z.w, z.h), pct(z.w, t.cols), pct(z.h, t.rows))}`;
  // 무대 영역도 키보드로 다룬다: 묶음 전체가 Tab 정지점 하나(rove), 화살표 = 이동, Shift+화살표 = 크기.
  return `
    <div class="${cls}" data-z="${i}" tabindex="-1" role="button" aria-label="${esc(label)}" aria-pressed="${sel}" style="${place(z)};${zvars(i)}${pop !== null ? `;animation-delay:${pop}ms` : ''}">
      <div class="zc"><span class="zn">${i + 1}</span>${app ? appTile(app.path) : noAppTile()}<span class="ztx"><span class="za ${app ? '' : 'none'}">${app ? esc(appName(app.path)) : tr('appAdd')}</span>${keys(key)}</span></div>
      ${chip ? `<span class="zchip">${chip}</span>` : ''}<span class="sz">${sizeLabel(z, t)}</span>${sel ? HANDLES : ''}
    </div>`;
}
/** `paint`: 칠하는 중인 사각형, `swap`: 자리를 바꿀 두 영역 번호. */
function renderZones(paint, swap) {
  const t = tpl();
  setHTML($('zones'), t.zones.map((z, i) => zoneHTML(z, i, swap)).join('')); // 키보드로 옮기는 중이면 포커스를 지킨다
  if (paint) setPaint(paint);
  rove('zones');
  renderHint();
  syncKf();
}
/** 칠하는 중인 사각형만 옮긴다. 영역들은 다시 만들지 않는다. */
function setPaint(rect) {
  let el = $('zones').querySelector('.paint');
  if (!el) {
    el = document.createElement('div');
    $('zones').appendChild(el);
  }
  el.className = 'paint' + (rect.ok ? '' : ' bad');
  el.style.cssText = place(rect);
}

/** 무대 머리줄(모니터·격자 정보)과 빈 템플릿 안내. */
function renderStage() {
  const t = tpl();
  const m = monInfo(t);
  $('stagehd').innerHTML = `<span class="smon">${ic('monitor')}<b>${esc(m.name)}</b><span>${esc(m.dims)}</span></span><span class="gsz">${tr('gridInfo', t.cols, t.rows, S.cfg.gap)}</span>`;
  const onb = $('onb');
  onb.hidden = t.zones.length > 0;
  if (!onb.hidden) {
    onb.innerHTML = `<div class="onbh"><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="2" y="3" width="11" height="18" rx="3" fill="#1A6FE0"/><rect x="15" y="3" width="7" height="8" rx="2.2" fill="#4E9BFF"/><rect x="15" y="13" width="7" height="8" rx="2.2" fill="#F28C28"/></svg>
      <div><b>${tr('onbTitle')}</b><small>${tr('onbSub')}</small></div></div>
      <div class="onbp" role="group" aria-label="${tr('presets')}">${PRESETS.map((p, i) => `<span class="pbtn" data-preset="${i}" ${BTN}>${presetSvg(p, 28, 18)}${p.name || tr(p.key)}</span>`).join('')}</div>`;
  }
}

/** 설정의 드래그 배치 키를 해석: 'off' | 'none' | 정규화된 키 조합('Shift', 'Ctrl+Shift' 등). */
function dragMode() {
  const raw = String(S.cfg.drag_modifier ?? 'shift').trim().toLowerCase();
  if (!raw || raw === 'none') return 'none';
  if (raw === 'off' || raw === 'disabled') return 'off';
  const parts = raw.split('+').map((s) => s.trim());
  let mask = 0;
  let valid = parts.length > 0;
  for (const p of parts) {
    if (p === 'shift') mask |= 1;
    else if (p === 'ctrl' || p === 'control') mask |= 2;
    else if (p === 'alt') mask |= 4;
    else valid = false;
  }
  if (!valid || !mask) return 'Shift';
  return [[2, 'Ctrl'], [4, 'Alt'], [1, 'Shift']].filter(([b]) => mask & b).map(([, n]) => n).join('+');
}
/** 설정의 드래그 배치 키를 사람이 읽는 이름으로. "none"(키 없이)이나 "off"(사용 안 함)이면 ''. */
function dragKeyName() {
  const m = dragMode();
  return m === 'none' || m === 'off' ? '' : m;
}
/** 창을 영역에 놓는 방법 안내: 드래그 키(설정값대로) + 영역 단축키. */
function dropHint() {
  const m = dragMode();
  const pattern = (S.cfg.hotkeys && S.cfg.hotkeys.zone) || '';
  const via = pattern.includes('{n}') ? ' ' + tr('hintSend', prettyKey(pattern.replace('{n}', tr('numWord')))) : '';
  const drag = m === 'off' ? tr('hintDragOff') : m === 'none' ? tr('hintDragNone') : tr('hintDrag', m);
  return drag + via;
}
/** 캔버스 아래 한 줄 도움말(지금 상황에 맞는 것 하나)과 상태 알약. */
function renderHint() {
  const t = tpl();
  const free = freeCells();
  let text;
  let cls = '';
  let fit = null; // 한 줄에 맞춰 고를 문구들(긴 것부터)
  const zone = S.sel !== null ? S.sel : focusedBlk();
  if (S.testing && S.testTi === S.ti) {
    text = tr('hintTest');
    cls = 'act';
  } else if (!t.zones.length) {
    text = tr('hintEmpty');
  } else if (zone !== null) {
    fit = ['hintSel', 'hintSelMid', 'hintSelShort'].map((k) => tr(k, zone + 1));
    text = fit[0];
  } else {
    // 영역이 다 만들어졌으면 이제 "창을 영역에 놓는 법"을 알려 준다. 빈 칸이 남았을 때만 칠하기 안내를 앞에 붙인다.
    // 이 템플릿이 꺼져 있으면(트레이가 쓰지 않으면) 먼저 켜야 한다는 말을 앞에 붙인다.
    const off = isOn(t) === false ? tr('hintOff') + ' ' : '';
    fit = [...new Set([(free ? tr('hintPaint') + ' ' : '') + off + dropHint(), off + dropHint(), dropHint(), off.trim() || dropHint()])];
    text = fit[0];
  }
  const pill = hasOverlap() ? `<span class="pill warn" title="${tr('overlap')}">${ic('alert')}${tr('overlap')}</span>`
    : !t.zones.length ? `<span class="pill">${ic('info')}${tr('pillEmpty')}</span>`
      : free ? `<span class="pill" title="${tr('freeLeft', free)}">${ic('info')}${tr('pillFree', free)}<span class="long">&nbsp;${tr('pillFreeLong')}</span></span>`
        : `<span class="pill ok">${ic('check')}${tr('pillFull')}</span>`;
  $('hint').innerHTML = `<div class="ht ${cls}" title="${esc(text)}">${ic(cls ? 'play' : 'info')}<span>${esc(text)}</span></div>${pill}`;
  if (fit) {
    // 선택 안내는 한 줄을 넘기지 않는다: 넓으면 긴 문구, 좁으면 짧은 문구.
    const span = $('hint').querySelector('.ht > span');
    span.classList.add('one');
    for (const s of fit) {
      span.textContent = s;
      if (span.scrollWidth <= span.clientWidth + 1) break;
    }
  }
}

/** 실행 인수가 쓰이지 않을 수 있는 설정: 인수 있음 + 떠 있는 창 재사용 + 창 제목 조건 없음. */
const argsIgnored = (app) => !!(app && (app.args || '').trim() && app.reuse !== false && !(app.title || '').trim());
let shownSel = null; // 오른쪽 목록에서 마지막으로 펼쳐 보인 영역(선택이 바뀔 때만 그 줄로 스크롤한다)
let shownZone = null;
let cardsDeferred = false;
function cardHeader(z, i) {
  const key = zoneHotkey(i);
  const app = z.app;
  const chip = testChip(i);
  // 접힌 줄의 부제목: 창 제목 조건 · 실행 파일(인수가 있으면 파일 이름 + 인수). 길면 말줄임, 툴팁에 전체.
  const file = app ? String(app.path).split(/[\\/]/).pop() : '';
  const sub = app ? [app.title ? `“${app.title}”` : '', (app.args || '').trim() ? `${file} ${app.args.trim()}` : app.path].filter(Boolean).join(' · ') : tr('placeOnly');
  return `<span class="nb">${i + 1}</span>${app ? appTile(app.path, 30) : noAppTile(30)}
          <span class="zname"><b>${app ? esc(appName(app.path)) : tr('appNone')}</b><small title="${esc(sub)}">${esc(sub)}</small></span>
          ${chip || keys(key)}`;
}

// Keep the active input and its IME composition alive during asynchronous updates.
$('cards').addEventListener('focusout', () => {
  if (cardsDeferred) requestAnimationFrame(() => {
    if (cardsDeferred && !document.activeElement?.matches('#cards input')) renderCards();
  });
});
function renderCards() {
  if (reorder?.kind === 'card') {
    reorder.dirtyCards = true;
    return;
  }
  const t = tpl();
  const hk = S.cfg.hotkeys || {};
  // "모두 실행" 키. 템플릿 전용 키(launch_hotkey)는 언제 눌러도 이 템플릿을 켜고 앱을 실행한다(main.rs on_hotkey).
  // 공통 키(hotkeys.launch)는 마우스가 있는 화면에 켜진 템플릿의 앱을 실행하므로, 이 템플릿이 켜져 있을 때만 이 앱들이 열린다.
  // 그래서 전용 키가 있으면 그것을 보여 주고, 없으면 공통 키를 보여 준다. 툴팁에 둘 다 적는다.
  const runKey = t.launch || hk.launch;
  const runTip = [t.launch ? tr('runAllTpl', prettyKey(t.launch)) : '', hk.launch ? tr('runAllGlobal', prettyKey(hk.launch)) : ''].filter(Boolean).join('\n');
  $('ghd').innerHTML = `<span title="${tr('hdSub')}">${tr('hdZones')}<span class="cnt">${t.zones.length}</span></span>`
    + (runKey ? `<span class="hdnote" title="${esc(runTip)}"><span class="lt">${tr('runAll')}</span>${keys(prettyKey(runKey))}</span>` : '');
  const panel = $('panel');
  const folded = S.sel !== null && !!t.zones[S.sel];
  panel.classList.toggle('zsel', folded);
  $('tmore').hidden = !folded;
  if (folded) {
    const sum = [monInfo(t).name, t.hotkey ? prettyKey(t.hotkey) : ''].filter(Boolean).join(' · ');
    $('tmore').innerHTML = `${ic('chev')}<span>${tr('tplMore')}</span><small>${esc(sum)}</small>`;
    $('tmore').title = tr('tplMoreTip');
  }
  if (folded && shownZone === t.zones[S.sel] && document.activeElement?.matches('#cards input')) {
    for (const row of $('cards').querySelectorAll('[data-card]')) {
      const i = +row.dataset.card;
      if (!t.zones[i]) continue;
      row.querySelector('.zhead').innerHTML = cardHeader(t.zones[i], i);
      row.classList.toggle('fail', !!failOf(i));
    }
    cardsDeferred = true;
    return;
  }
  cardsDeferred = false;
  shownZone = folded ? t.zones[S.sel] : null;
  const top = panel.scrollTop;
  if (!t.zones.length) {
    setHTML($('cards'), `<div class="zempty">${tr('emptyCards')}</div>`);
    shownSel = null;
    return;
  }
  const qi = (tip) => `<span class="qi" title="${esc(tip)}" aria-hidden="true">${ic('info')}</span>`;
  setHTML($('cards'), t.zones.map((z, i) => {
    const app = z.app;
    const on = i === S.sel;
    const why = app && failOf(i);
    const open = S.advOpen || !!app?.args?.trim() || !!app?.title?.trim() || app?.reuse === false || !!why;
    const whyText = why === 'launch' ? tr('whyLaunch') : why ? ((app.title || '').trim() ? tr('whyWinTitle', app.title.trim()) : app.reuse === false ? tr('whyWinNew') : tr('whyWin')) : '';
    const body = on ? `
      <div class="zbody">
        <div class="apl"><input class="path" data-path="${i}" value="${app ? esc(app.path) : ''}" placeholder="${esc(tr('pathPh'))}" title="${esc(app ? `${app.path}\n${tr('pathTip')}` : tr('pathTip'))}" aria-label="${esc(tr('pathTip'))}" spellcheck="false" autocomplete="off">
          <span class="btn sm" data-pick="${i}" ${BTN} aria-haspopup="menu">${app ? tr('changeApp') : tr('setApp')}${ic('chev')}</span></div>
        ${why ? `<p class="warnl bad" role="note">${ic('alert')}<span>${esc(whyText)}</span><span class="btn sm" data-fix="${i}" ${BTN}>${tr('fixIt')}</span></p>` : ''}
        ${app ? `
        <button class="tmore advt" data-adv="${i}" aria-expanded="${open}" aria-controls="adv-${i}">${ic('chev')}<span>${tr('advOpts')}</span></button>
        <div class="adv" id="adv-${i}" ${open ? '' : 'hidden'}>
          <div class="fld"><label class="label" for="args-${i}">${tr('args')}</label><input id="args-${i}" class="inp" data-field="args" data-z="${i}" value="${esc(app.args || '')}" placeholder="${tr('argsPh')}" spellcheck="false"></div>
          <div class="fld"><label class="label" for="title-${i}" title="${esc(tr('titleTip'))}">${tr('title')}${qi(tr('titleTip'))}</label><input id="title-${i}" class="inp" data-field="title" data-z="${i}" value="${esc(app.title || '')}" placeholder="${tr('titlePh')}" title="${esc(tr('titleTip'))}" spellcheck="false"></div>
          <div class="rowt" title="${esc(tr('reuseTip'))}"><span class="toggle ${app.reuse !== false ? 'on' : ''}" data-reuse="${i}" tabindex="0" role="switch" aria-checked="${app.reuse !== false}" aria-label="${tr('reuse')}" aria-description="${esc(tr('reuseTip'))}"></span><div class="grow"><div>${tr('reuse')}${qi(tr('reuseTip'))}</div><div class="small mute">${tr('reuseSub')}</div></div></div>
          <p class="warnl" data-argwarn="${i}" role="note" ${argsIgnored(app) ? '' : 'hidden'}>${ic('alert')}<span>${tr('argsWarn')}</span><span class="btn sm" data-reuse-off="${i}" ${BTN}>${tr('reuseOff')}</span></p>
          </div>`
        : `<p class="note">${tr('noteNoApp')}</p>`}
        <div class="zfoot"><span class="tech">${tr('tech', tr('cells', z.w, z.h), pct(z.w, t.cols), pct(z.h, t.rows))}</span><span class="btn sm ghost danger" data-del="${i}" title="${tr('delZone')}" ${BTN}>${ic('trash')}<span class="t">${tr('delZone')}</span></span></div>
      </div>` : '';
    return `
      <div class="zrow card ${on ? 'on' : ''} ${why ? 'fail' : ''}" data-card="${i}" style="${zvars(i)}">
        <div class="zhead" data-zh="${i}" ${BTN} aria-expanded="${on}">${cardHeader(z, i)}</div>${body}
      </div>`;
  }).join(''));
  panel.scrollTop = top;
  // 긴 경로는 끝(파일 이름)이 보이게 둔다. 고치는 중인 칸은 건드리지 않는다.
  for (const el of $('cards').querySelectorAll('input[data-path]')) if (el !== document.activeElement) el.scrollLeft = el.scrollWidth;
  if (folded) panel.style.setProperty('--tch', panel.querySelector('.tcard').offsetHeight + 8 + 'px');
  if (S.sel !== null && S.sel !== shownSel) {
    const row = document.querySelector(`[data-card="${S.sel}"]`);
    if (row) row.scrollIntoView({ block: 'nearest' });
  }
  shownSel = S.sel;
  rove('cards');
  syncKf();
}

const canAddSlot = () => S.slots < MAX_MONITORS;
/** 마지막 모니터 번호는 그 번호를 쓰는 템플릿이 없을 때만 지울 수 있다. */
const canDelSlot = () => S.slots > 1 && !S.tpls.some((x) => x.monitor === S.slots);

// 단축키 입력 칸: 요소 id → 템플릿 필드.
const HOTKEY_FIELDS = { hk: 'hotkey', hkl: 'launch' };
let capturing = null; // 지금 키 입력을 받고 있는 칸의 id
const hkMsg = {}; // 칸 id → 지금 보이는 오류·안내 { text, kind }
function renderForm() {
  const t = tpl();
  if (document.activeElement !== $('name')) $('name').value = t.name;
  $('name').title = `${tr('lblName')} — ${tr('renameTip')}`;
  const m = monInfo(t);
  $('tsub').textContent = [m.name, m.dims, tr('zonesN', t.zones.length)].filter(Boolean).join(' · ');
  $('delTpl').disabled = S.tpls.length < 2;
  for (const [id, field] of Object.entries(HOTKEY_FIELDS)) {
    $(id).classList.toggle('rec', capturing === id);
    $(id).innerHTML = capturing === id
      ? `<span class="dot"></span>${tr('pressKey')}`
      : t[field] ? keys(prettyKey(t[field])) : `<span class="ph">${tr('hkPh')}</span>`;
    document.querySelector(`[data-clr="${id}"]`).hidden = !t[field] || capturing === id;
    renderKerr(id);
  }
  // 적용할 모니터: 지정 안 함(커서 위치) 또는 모니터 번호. 번호 목록은 설정에 저장된 고정 목록이라
  // 모니터를 뽑거나 꽂아도 바뀌지 않는다. 지금 연결되지 않은 번호는 점선으로만 구분한다.
  const chip = (n) => {
    const mon = INIT.monitors[n - 1];
    const title = mon ? `${mon.w} × ${mon.h}${mon.primary ? ` · ${tr('primary')}` : ''}` : tr('monGone');
    const label = `${tr('monN', n)} · ${title}`;
    // 주 모니터는 작은 표시를 붙인다(해상도가 같은 모니터끼리 구분되게).
    const badge = mon && mon.primary ? `<span class="pm" aria-hidden="true">${tr('primaryShort')}</span>` : '';
    // 자리가 넉넉하면 짧은 글자("1 · 주", "2")를 보이고 작은 배지는 숨긴다(CSS 컨테이너 질의).
    const text = `<span class="ml" aria-hidden="true">${mon && mon.primary ? `${n} · ${tr('primaryMon')}` : n}</span>`;
    return `<div class="mon scr ${t.monitor === n ? 'on' : ''} ${mon ? '' : 'gone'}" data-mon="${n}" title="${label}" aria-label="${label}" ${pressed(t.monitor === n)}>${monIcon(n)}${badge}${text}</div>`;
  };
  // 쓸 수 없는 도구 버튼은 Tab으로도 건너뛴다.
  const tool = (ok, attr, label, icon) => `<div class="mon tool ${ok ? '' : 'off'}" ${attr} title="${label}" aria-label="${label}" ${ok ? BTN : 'role="button" aria-disabled="true"'}>${ic(icon)}</div>`;
  $('mons').classList.toggle('many', S.slots >= 4);
  $('mons').dataset.n = Math.min(S.slots, 4);
  setHTML($('mons'), `<div class="mon cur ${t.monitor ? '' : 'on'}" data-mon="0" title="${tr('cursorTip')}" aria-label="${tr('cursor')}" ${pressed(!t.monitor)}>${ic('cursor')}<span class="cl">${tr('cursor')}</span></div>`
    + Array.from({ length: S.slots }, (_, i) => chip(i + 1)).join('')
    // 추가/지우기 버튼은 항상 같은 자리에 두고, 쓸 수 없을 때는 흐리게만 한다(줄 모양이 탭마다 달라지지 않게).
    + tool(canAddSlot(), 'data-mon-add="1"', tr('monAdd'), 'plus')
    + tool(canDelSlot(), 'data-mon-del="1"', S.slots > 1 ? tr('monDel', S.slots) : tr('monMin'), 'minus'));
  rove('mons');
  renderStatus();
  const hasApp = t.zones.some((z) => z.app);
  $('test').innerHTML = S.testing ? `<span class="spin"></span>${tr('testRunning')}` : `${ic('play')}${tr('test')}`;
  $('test').disabled = S.testing || !hasApp;
  $('test').title = S.testing ? '' : hasApp ? tr('testTip') : tr('testNeedApp');
  // 꺼진 까닭을 툴팁에만 두지 않고 단추 옆에 적는다.
  $('testHint').textContent = !S.testing && !hasApp ? tr('testNeedApp') : '';
  // 지금 영역에 놓여 있는 창으로 앱 채우기(R22).
  $('fill').innerHTML = S.filling ? `<span class="spin"></span><span class="t">${tr('fill')}</span>` : `${ic('layout')}<span class="t">${tr('fill')}</span>`;
  $('fill').title = tr('fillTip');
  $('fill').setAttribute('aria-label', tr('fill'));
  $('fill').disabled = !!S.filling || !t.zones.length;
  $('test').setAttribute('aria-busy', S.testing);
  renderNameErr();
}

/**
 * 템플릿 카드의 켜기 상태 줄: "지금 켜짐 · 모니터 1" / "꺼져 있음 — 켜야 Shift 끌기·단축키에 쓰입니다" + [이 템플릿 켜기].
 * 저장하지 않은 변경이 있으면 단추가 "저장하고 켜기"가 된다. 트레이가 없으면(null) 안내만, 모르면(undefined) 숨긴다.
 */
function renderStatus() {
  const box = $('tstat');
  const t = tpl();
  if (S.active === undefined) {
    box.hidden = true;
    return;
  }
  box.hidden = false;
  let cls;
  let title;
  let sub = '';
  let btn = '';
  if (S.active === null) {
    cls = 'none';
    title = tr('stNoTray');
    sub = tr('stNoTraySub');
  } else if (isOn(t)) {
    cls = 'on';
    title = tr('stOn') + (multiMon() ? ' · ' + monsOn(t).map((n) => tr('monN', n)).join(', ') : '');
  } else {
    const known = !!savedName(t);
    cls = 'off';
    title = tr(known ? 'stOff' : 'stNew');
    sub = dragMode() === 'off'
      ? tr(known ? 'stOffSubNoDrag' : 'stNewSubNoDrag')
      : tr(known ? 'stOffSub' : 'stNewSub', dragUse());
    const busy = S.activating !== null || !!saving;
    const label = busy ? `<span class="spin"></span>${tr('actBusy')}` : `${ic('play')}${tr(S.dirty || !known ? 'actSaveOn' : 'actOn')}`;
    btn = `<button class="btn sm primary" id="actBtn" ${busy ? 'disabled aria-busy="true"' : ''}>${label}</button>`;
  }
  box.className = 'tstat ' + cls;
  setHTML(box, `<span class="sdot" aria-hidden="true"></span><b class="stt">${esc(title)}</b>${btn}${sub ? `<small class="sts">${esc(sub)}</small>` : ''}`);
}
let pendingActivate = null; // 저장이 끝나면 켤 템플릿 이름("저장하고 켜기")
let activateTimer = 0;
/** [이 템플릿 켜기] / [저장하고 켜기]. 트레이는 저장된 템플릿만 알므로, 저장할 것이 있으면 먼저 저장한다. */
function activateCurrent() {
  const t = tpl();
  if (S.activating !== null || S.active === null || saving) return;
  if (S.dirty || !savedName(t)) {
    pendingActivate = t.name.trim();
    if (!save()) pendingActivate = null;
    return;
  }
  sendActivate(savedName(t));
}
function sendActivate(name) {
  S.activating = name;
  clearTimeout(activateTimer);
  // 응답(onActive)이 오지 않으면 단추를 다시 풀어 준다.
  activateTimer = setTimeout(() => {
    S.activating = null;
    renderStatus();
  }, 5000);
  send({ cmd: 'activate', name });
  renderStatus();
}
$('tstat').addEventListener('click', (e) => {
  if (e.target.closest('#actBtn')) activateCurrent();
});

/** 아래 줄의 저장 상태 표시. */
function renderFoot() {
  $('save').disabled = !!saving;
  $('save').setAttribute('aria-busy', String(!!saving));
  $('dirty').className = 'state ' + (S.dirty ? 'dirty' : 'clean');
  $('dirty').innerHTML = S.dirty ? `<i></i>${tr('unsaved')}` : `${ic('check')}${tr('savedState')}`;
}
let saveFxTimer = 0;
/** 저장 단추에 체크 표시를 잠깐 그린다. */
function saveFx() {
  const b = $('save');
  b.classList.remove('ok');
  void b.offsetWidth; // 효과를 처음부터 다시 시작
  b.classList.add('ok');
  clearTimeout(saveFxTimer);
  saveFxTimer = setTimeout(() => b.classList.remove('ok'), 1600);
}

/** 창 단추(최대화↔복원 그림)와 비활성 창 표시. */
function renderWinState() {
  const root = document.documentElement;
  root.classList.toggle('maxed', !!S.win.maximized);
  root.classList.toggle('blur', S.win.focused === false);
  const label = tr(S.win.maximized ? 'restoreWin' : 'maximize');
  $('wmax').title = label;
  $('wmax').setAttribute('aria-label', label);
}

let toastTimer = 0;
let toastMs = 0; // 지금 알림이 저절로 사라지기까지의 시간. 0이면 사용자가 닫을 때까지 둔다.
/**
 * 아래쪽 알림. 여러 줄 오류(설정 파일 오류처럼 백업 경로가 들어 있는 것)는 읽고 복사할 수 있도록
 * 사용자가 닫을 때까지(× 또는 Esc) 둔다. 그 밖의 오류는 글자 수에 맞춰 더 오래 두고,
 * 마우스를 올려 둔 동안은 사라지지 않는다.
 */
let toastAct = null; // 알림 단추를 눌렀을 때 할 일
/** `opts.action`: { label, run } — 알림 안에 단추를 붙인다(이때는 닫을 때까지 둔다). */
function toast(text, isError, opts = {}) {
  const el = $('toast');
  text = String(text);
  const sticky = !!opts.action || (isError && text.includes('\n'));
  el.className = 'toast' + (isError ? ' err' : '') + (sticky ? ' sticky' : '');
  $('live').textContent = isError ? '' : text;
  $('alert').textContent = isError ? text : '';
  el.innerHTML = `<span class="tic">${ic(isError ? 'alert' : 'check')}</span><span class="msg"></span>`
    + (opts.action ? `<button class="btn sm primary tact" data-toast-act="1">${esc(opts.action.label)}</button>` : '')
    + (sticky ? `<button class="x" data-toast-close="1" title="${tr('close')} (Esc)" aria-label="${tr('close')}">${ic('close')}</button>` : '');
  el.querySelector('.msg').textContent = text;
  toastAct = opts.action ? opts.action.run : null;
  el.hidden = false;
  toastMs = sticky ? 0 : isError ? Math.max(5000, text.length * 70) : 2500;
  armToast();
}
function armToast() {
  clearTimeout(toastTimer);
  if (toastMs) toastTimer = setTimeout(hideToast, toastMs);
}
function hideToast() {
  clearTimeout(toastTimer);
  $('toast').hidden = true;
  toastAct = null;
}
$('toast').addEventListener('mouseenter', () => clearTimeout(toastTimer));
$('toast').addEventListener('mouseleave', armToast);
$('toast').addEventListener('click', (e) => {
  if (e.target.closest('[data-toast-close]')) hideToast();
  if (e.target.closest('[data-toast-act]')) {
    const run = toastAct;
    hideToast();
    if (run) run();
  }
});

// ───────────── 격자 조작: 칠하기, 이동, 크기 변경 ─────────────

/** 마우스 위치를 격자 좌표(소수)로 바꾼다. 칸 한 개 + 간격 하나가 한 칸 폭이고, 바깥 여백의 절반부터 센다. */
function gridPos(e) {
  const box = $('zones').getBoundingClientRect();
  const t = tpl();
  const g = gapPx();
  return {
    col: (e.clientX - box.left - g / 2) / ((box.width - g) / t.cols),
    row: (e.clientY - box.top - g / 2) / ((box.height - g) / t.rows),
  };
}
let drag = null;
// A preview is not committed yet. Apply model-changing replies after mouseup
// or rollback, so they cannot commit transient coordinates or replace a drag target.
const pendingReplies = [];
function deferReply(callback) {
  if (!drag && !reorder) return false;
  pendingReplies.push(callback);
  return true;
}
function flushReplies() {
  if (pendingReplies.length) queueMicrotask(() => {
    if (!drag && !reorder) pendingReplies.splice(0).forEach((callback) => callback());
  });
}

function showTip(e, text) {
  const wrap = drag.wrap || (drag.wrap = $('wrap').getBoundingClientRect());
  const tip = $('tip');
  if (tip.hidden || tip.textContent !== text) {
    tip.textContent = text;
    tip.hidden = false;
    drag.tipWidth = tip.offsetWidth;
  }
  tip.style.left = clamp(e.clientX - wrap.left + 16, 0, wrap.width - drag.tipWidth) + 'px';
  tip.style.top = clamp(e.clientY - wrap.top + 20, 0, wrap.height - 30) + 'px';
}

function setGuides(i) {
  const grid = $('zones');
  grid.querySelectorAll('.guide').forEach((el) => el.remove());
  const t = tpl();
  const z = t.zones[i];
  if (!z) return;
  const others = t.zones.filter((_, j) => j !== i);
  const xs = [z.c, z.c + z.w].filter((x) => x > 0 && x < t.cols && others.some((o) => o.c === x || o.c + o.w === x));
  const ys = [z.r, z.r + z.h].filter((y) => y > 0 && y < t.rows && others.some((o) => o.r === y || o.r + o.h === y));
  const guides = (lines, dir) => lines.map((k) => `<i class="guide ${dir}" style="--k:${k}" aria-hidden="true"></i>`).join('');
  grid.insertAdjacentHTML('beforeend', guides(xs, 'v') + guides(ys, 'h'));
}

function previewZone(zone) {
  const el = drag.el;
  el.style.gridColumn = `${zone.c + 1}/${zone.c + zone.w + 1}`;
  el.style.gridRow = `${zone.r + 1}/${zone.r + zone.h + 1}`;
  el.querySelector('.sz').innerHTML = sizeLabel(zone, tpl());
  el.classList.toggle('mv', drag.type === 'move' && drag.moved);
}

$('zones').addEventListener('mousedown', (e) => {
  if (e.button !== 0 || drag || reorder) return;
  stopCapture();
  if (document.activeElement?.matches('input, select, .kcap')) document.activeElement.blur();
  closeMenu();
  closePops();
  const t = tpl();
  const pos = gridPos(e);
  const handle = e.target.closest('[data-h]');
  const block = e.target.closest('.blk');
  if (block) {
    const i = +block.dataset.z;
    const changed = S.sel !== i;
    S.sel = i;
    drag = { type: handle ? 'resize' : 'move', handle: handle && handle.dataset.h, i, from: pos, orig: { ...t.zones[i] } };
    if (changed) {
      renderZones();
      renderCards();
    }
    drag.el = $('zones').querySelector(`.blk[data-z="${i}"]`);
    if (handle) drag.el.classList.add('rz');
  } else {
    const previous = S.sel;
    S.sel = null;
    const cell = { c: clamp(Math.floor(pos.col), 0, t.cols - 1), r: clamp(Math.floor(pos.row), 0, t.rows - 1) };
    drag = { type: 'paint', previous, start: cell, rect: { ...cell, w: 1, h: 1 } };
    drag.rect.ok = fits(drag.rect, -1);
    $('zones').classList.add('dragging'); // 칠하는 동안만 격자선을 보인다
    renderZones(drag.rect);
    renderCards();
  }
  e.preventDefault();
});

// 마우스 움직임은 화면을 그리는 주기(requestAnimationFrame)마다 마지막 것 하나만 처리한다.
let moveEvent = null;
let moveFrame = 0;
document.addEventListener('mousemove', (e) => {
  if (!drag) return;
  if (!moveFrame) moveFrame = requestAnimationFrame(flushMove);
  moveEvent = e;
});
function flushMove() {
  moveFrame = 0;
  const e = moveEvent;
  moveEvent = null;
  if (e && drag) dragMove(e);
}

function dragMove(e) {
  const t = tpl();
  const pos = gridPos(e);
  $('zones').classList.add('dragging');
  drag.previewed = true;
  if (drag.type === 'paint') {
    $('onb').hidden = true;
    const c = clamp(Math.floor(pos.col), 0, t.cols - 1);
    const r = clamp(Math.floor(pos.row), 0, t.rows - 1);
    const rect = { c: Math.min(c, drag.start.c), r: Math.min(r, drag.start.r), w: Math.abs(c - drag.start.c) + 1, h: Math.abs(r - drag.start.r) + 1 };
    const old = drag.rect;
    if (!sameRect(rect, old)) {
      rect.ok = fits(rect, -1);
      drag.rect = rect;
      setPaint(rect);
    }
    showTip(e, drag.rect.ok ? tr('paintTip', drag.rect.w, drag.rect.h, t.zones.length + 1) : tr('overlapTip'));
    return;
  }
  const o = drag.orig;
  const zone = t.zones[drag.i];
  let next;
  if (drag.type === 'move') {
    // 커서가 다른 영역 위에 있으면 이동 대신 "자리 바꾸기"가 된다.
    const c = Math.floor(pos.col);
    const r = Math.floor(pos.row);
    const over = t.zones.findIndex((z, j) => j !== drag.i && c >= z.c && c < z.c + z.w && r >= z.r && r < z.r + z.h);
    if (drag.swap !== over) {
      $('zones').querySelectorAll('.swap').forEach((el) => el.classList.remove('swap'));
      drag.swap = over;
      if (over >= 0) {
        Object.assign(zone, o);
        drag.moved = false;
        previewZone(zone);
        drag.el.classList.remove('blocked');
        drag.el.classList.add('swap');
        $('zones').querySelector(`.blk[data-z="${over}"]`)?.classList.add('swap');
        $('zones').querySelectorAll('.guide').forEach((el) => el.remove());
      }
    }
    if (over >= 0) return showTip(e, tr('swapTip', drag.i + 1, over + 1));
    next = {
      c: clamp(o.c + Math.round(pos.col - drag.from.col), 0, t.cols - o.w),
      r: clamp(o.r + Math.round(pos.row - drag.from.row), 0, t.rows - o.h),
      w: o.w, h: o.h,
    };
  } else {
    let [left, top, right, bottom] = [o.c, o.r, o.c + o.w, o.r + o.h];
    if (drag.handle.includes('w')) left = clamp(Math.round(pos.col), 0, right - 1);
    if (drag.handle.includes('e')) right = clamp(Math.round(pos.col), left + 1, t.cols);
    if (drag.handle.includes('n')) top = clamp(Math.round(pos.row), 0, bottom - 1);
    if (drag.handle.includes('s')) bottom = clamp(Math.round(pos.row), top + 1, t.rows);
    next = { c: left, r: top, w: right - left, h: bottom - top };
  }
  const ok = fits(next, drag.i);
  drag.el.classList.toggle('blocked', !ok);
  if (!ok) return showTip(e, tr('overlapTip'));
  if (!sameRect(zone, next)) {
    Object.assign(zone, next);
    drag.moved = true;
    previewZone(zone);
    setGuides(drag.i);
  }
  if (!drag.moved) $('tip').hidden = true;
  if (drag.moved) showTip(e, `${tr('cells', zone.w, zone.h)} · ${pct(zone.w, t.cols)} × ${pct(zone.h, t.rows)}`);
}

function finishDrag() {
  const done = drag;
  drag = null;
  moveEvent = null;
  cancelAnimationFrame(moveFrame);
  moveFrame = 0;
  $('tip').hidden = true;
  $('zones').classList.remove('dragging');
  flushReplies();
  return done;
}

function cancelDrag(redraw = true) {
  if (!drag) return;
  const done = finishDrag();
  if (done.type === 'paint') S.sel = done.previous;
  else Object.assign(tpl().zones[done.i], done.orig);
  if (redraw) render();
}

document.addEventListener('mouseup', (e) => {
  if (!drag || e.button !== 0) return;
  cancelAnimationFrame(moveFrame);
  flushMove();
  const done = finishDrag();
  if (done.type === 'paint') {
    if (done.rect.ok) {
      const { c, r, w, h } = done.rect;
      tpl().zones.push({ c, r, w, h, app: null });
      S.sel = tpl().zones.length - 1;
      popIn([S.sel]);
    }
  } else if (done.type === 'move' && done.swap >= 0) {
    // 두 영역의 자리(위치·크기)만 맞바꾼다. 번호와 앱은 각 영역을 따라간다.
    const [a, b] = [tpl().zones[done.i], tpl().zones[done.swap]];
    const place = ({ c, r, w, h }) => ({ c, r, w, h });
    const [pa, pb] = [place(done.orig), place(b)];
    Object.assign(a, pb);
    Object.assign(b, pa);
  } else if (!done.moved && !done.el.classList.contains('blocked')) {
    done.el.classList.remove('rz');
    if (!done.previewed) return;
  }
  commit();
  render();
});

/** 새로 생긴 영역들이 튀어나오며 나타나게 한다(다음 그리기부터 적용). */
function popIn(idx) {
  S.fx = { t: Date.now(), idx };
}

// ───────────── 잘라내기, 복사, 붙여넣기 ─────────────

function copyZone(i) {
  const t = tpl();
  const z = t.zones[i];
  S.clip = { fw: z.w / t.cols, fh: z.h / t.rows, app: z.app ? { ...z.app } : null };
}
function cutZone(i) {
  copyZone(i);
  deleteZone(i, true);
}
/** 복사한 영역을 `at` 칸(없으면 첫 빈자리)에 붙여 넣는다. 격자가 다른 템플릿에도 비율을 맞춰 넣는다. */
function pasteZone(at) {
  if (!S.clip) return;
  const t = tpl();
  const w = clamp(Math.round(S.clip.fw * t.cols), 1, t.cols);
  const h = clamp(Math.round(S.clip.fh * t.rows), 1, t.rows);
  const spots = [];
  if (at) spots.push({ c: clamp(at.c, 0, t.cols - w), r: clamp(at.r, 0, t.rows - h) });
  for (let r = 0; r + h <= t.rows; r++) for (let c = 0; c + w <= t.cols; c++) spots.push({ c, r });
  const spot = spots.find((p) => fits({ ...p, w, h }, -1));
  if (!spot) return toast(tr('noRoom', w, h), true);
  t.zones.push({ ...spot, w, h, app: S.clip.app ? { ...S.clip.app } : null });
  S.sel = t.zones.length - 1;
  popIn([S.sel]);
  commit();
  render();
}

let ctxAction = null;
/** 오른쪽 클릭 메뉴. `zone`이 null이면 빈 칸을 누른 것. */
function openContext(e, zone, cell) {
  e.preventDefault();
  closeMenu();
  closePops();
  if (zone !== null && S.sel !== zone) {
    S.sel = zone;
    renderZones();
    renderCards();
  }
  const item = (act, icon, label, key, cls) => `<div class="it ${cls || ''}" data-ctx="${act}" role="menuitem" tabindex="-1" ${cls === 'off' ? 'aria-disabled="true"' : ''}>${ic(icon)}<div class="t">${label}</div><span class="key">${key}</span></div>`;
  const hasApp = zone !== null && tpl().zones[zone].app;
  $('ctx').innerHTML = zone !== null
    ? item('cut', 'cut', tr('cut'), 'Ctrl+X') + item('copy', 'copy', tr('copy'), 'Ctrl+C') + item('paste', 'paste', tr('paste'), 'Ctrl+V', S.clip ? '' : 'off')
      + '<hr>' + (hasApp ? item('noapp', 'none', tr('unassign'), '') : '') + item('delete', 'trash', tr('del'), 'Del', 'danger')
    : item('paste', 'paste', tr('pasteHere'), 'Ctrl+V', S.clip ? '' : 'off');
  ctxAction = (act) => {
    if (act === 'cut') cutZone(zone);
    if (act === 'copy') copyZone(zone);
    if (act === 'paste') pasteZone(cell);
    if (act === 'delete') deleteZone(zone);
    if (act === 'noapp') setApp(zone, null);
  };
  const menu = $('ctx');
  menu.hidden = false;
  menu.style.left = clamp(e.clientX, 8, innerWidth - menu.offsetWidth - 8) + 'px';
  menu.style.top = clamp(e.clientY, 8, innerHeight - menu.offsetHeight - 8) + 'px';
  // Shift+F10·메뉴 키로 열었으면 첫 항목에 포커스(↑/↓, Enter, Esc).
  ctxReturn = e.kbd ? document.activeElement : null;
  if (e.kbd) menu.querySelector('.it:not(.off)')?.focus();
}
let ctxReturn = null; // 키보드로 연 메뉴를 닫으면 포커스를 돌려줄 곳
/** `refocus`: 키보드로 열었던 메뉴면 포커스를 원래 영역(없으면 무대)으로 돌려준다. */
function closeContext(refocus) {
  const back = ctxReturn;
  ctxReturn = null;
  $('ctx').hidden = true;
  ctxAction = null;
  if (refocus && back) (back.isConnected ? back : roveCurrent('zones'))?.focus();
}
/** 무대 영역을 키보드로 다룰 때의 오른쪽 클릭 메뉴(영역 가운데에 연다). */
function openContextFor(i) {
  const el = document.querySelector(`#zones .blk[data-z="${i}"]`);
  if (!el) return;
  const box = el.getBoundingClientRect();
  openContext({ preventDefault() {}, clientX: box.left + box.width / 2, clientY: box.top + box.height / 2, kbd: true }, i, null);
  ctxKbdAt = Date.now();
}
let ctxKbdAt = 0; // 키보드로 메뉴를 연 시각(같은 키가 만드는 contextmenu 이벤트로 다시 열지 않게)
$('zones').addEventListener('contextmenu', (e) => {
  if (Date.now() - ctxKbdAt < 400) return e.preventDefault();
  const block = e.target.closest('.blk');
  const pos = gridPos(e);
  const cell = { c: clamp(Math.floor(pos.col), 0, tpl().cols - 1), r: clamp(Math.floor(pos.row), 0, tpl().rows - 1) };
  openContext(e, block ? +block.dataset.z : null, block ? null : cell);
});
$('cards').addEventListener('contextmenu', (e) => {
  const card = e.target.closest('[data-card]');
  if (card && !e.target.closest('input')) openContext(e, +card.dataset.card, null);
});
$('ctx').addEventListener('click', (e) => {
  const item = e.target.closest('[data-ctx]');
  if (!item || item.classList.contains('off')) return;
  const run = ctxAction;
  const back = ctxReturn;
  closeContext();
  run(item.dataset.ctx);
  // 키보드로 열었던 메뉴: 포커스를 영역(지워졌으면 무대의 다른 영역)으로 돌려준다.
  if (back) {
    const again = back.isConnected ? back : roveCurrent('zones');
    if (again) again.focus();
  }
});
document.addEventListener('mousedown', (e) => {
  if (!e.target.closest('#ctx')) closeContext();
});

// ───────────── 끌어서 순서 바꾸기: 상단 탭(좌우), 영역 목록(위아래) ─────────────

/** 탭 끌기: 잡은 탭은 커서를 따라 좌우로만 움직이고, 나머지 탭은 한 칸씩 미끄러져 자리를 내준다. 탭 크기는 변하지 않는다. */
function dragTab(e) {
  const { items, boxes, from } = reorder;
  const picked = boxes[from];
  const dx = clamp(e.clientX - reorder.x, boxes[0].left - picked.left, boxes.at(-1).right - picked.right);
  let to = from;
  if (dx < 0) {
    while (to > 0 && picked.left + dx < boxes[to - 1].center) to--;
  } else if (dx > 0) {
    while (to < items.length - 1 && picked.right + dx > boxes[to + 1].center) to++;
  }
  const gap = boxes[1].left - boxes[0].right;
  const step = picked.width + gap;
  items[from].classList.add('lift');
  items[from].style.transform = `translateX(${dx}px)`;
  if (reorder.to === to) return;
  reorder.to = to;
  items.forEach((el, i) => {
    if (i === from) return;
    const shift = from < i && i <= to ? -step : to <= i && i < from ? step : 0;
    el.classList.add('slide');
    el.style.transform = `translateX(${shift}px)`;
  });
}

let reorder = null;
let orderFrame = 0;
function flushReorder() {
  orderFrame = 0;
  if (!reorder?.event) return;
  const { items, from, event } = reorder;
  reorder.event = null;
  if (reorder.kind === 'tab') return dragTab(event);
  const others = items.filter((_, i) => i !== from);
  const before = others.filter((el) => {
    const box = el.getBoundingClientRect();
    return box.top + box.height / 2 < event.clientY;
  }).length;
  if (reorder.to === before) return;
  reorder.to = before;
  items.forEach((el) => el.classList.remove('ins-before', 'ins-after'));
  items[from].classList.add('dragging');
  if (before !== from && others.length) {
    if (before < others.length) others[before].classList.add('ins-before');
    else others.at(-1).classList.add('ins-after');
  }
}
function cancelReorder() {
  if (!reorder) return;
  cancelAnimationFrame(orderFrame);
  orderFrame = 0;
  for (const el of reorder.items) {
    el.classList.remove('ins-before', 'ins-after', 'dragging', 'lift', 'slide');
    el.style.removeProperty('transform');
  }
  const { dirtyCards, items } = reorder;
  reorder = null;
  // Keep the header alive through click. A selection or move may redraw it first.
  if (dirtyCards) requestAnimationFrame(() => {
    if (items[0].isConnected) renderCards();
  });
  flushReplies();
}

document.addEventListener('mousemove', (e) => {
  if (!reorder) return;
  if (!reorder.active && Math.hypot(e.clientX - reorder.x, e.clientY - reorder.y) < 6) return;
  reorder.active = true;
  reorder.event = e;
  if (!orderFrame) orderFrame = requestAnimationFrame(flushReorder);
});
document.addEventListener('mouseup', (e) => {
  if (!reorder || e.button !== 0) return;
  cancelAnimationFrame(orderFrame);
  flushReorder();
  let { kind, from, to, active, items } = reorder;
  if (kind === 'tab' && to !== undefined) {
    [from, to] = [+items[from].dataset.tab, +items[to].dataset.tab];
  }
  cancelReorder();
  if (!active) return;
  if (to !== undefined && to !== from) {
    const list = kind === 'tab' ? S.tpls : tpl().zones;
    list.splice(to, 0, list.splice(from, 1)[0]);
    if (kind === 'tab') {
      S.ti = to;
      S.act = movedIndex(S.act, from, to);
      S.testTi = movedIndex(S.testTi, from, to);
    } else {
      S.sel = to;
    }
    commit({ keepTest: kind === 'tab' });
  }
  render();
});
$('cards').addEventListener('mousedown', (e) => {
  const head = e.target.closest('.zhead');
  if (e.button !== 0 || !head || drag || reorder) return;
  const items = [...$('cards').querySelectorAll('[data-card]')];
  if (items.length < 2) return;
  reorder = { kind: 'card', items, from: +head.closest('[data-card]').dataset.card, x: e.clientX, y: e.clientY };
});

// ───────────── 템플릿·영역 편집 동작 ─────────────

/** `quiet`: 잘라내기처럼 지운 것이 뻔할 때는 알림을 띄우지 않는다. */
function deleteZone(i, quiet) {
  tpl().zones.splice(i, 1);
  S.sel = null;
  commit();
  render();
  if (!quiet) toast(tr('zoneDeleted', i + 1));
}

function setGrid(cols, rows) {
  const t = tpl();
  cols = clamp(Math.round(cols) || t.cols, 1, MAX_GRID);
  rows = clamp(Math.round(rows) || t.rows, 1, MAX_GRID);
  if (cols === t.cols && rows === t.rows) return render();
  // 기존 영역을 새 격자의 가장 가까운 칸으로 옮긴다.
  t.zones = t.zones.map((z) => ({
    ...toCells({ x: z.c / t.cols, y: z.r / t.rows, w: z.w / t.cols, h: z.h / t.rows }, cols, rows),
    app: z.app,
  }));
  t.cols = cols;
  t.rows = rows;
  commit();
  render();
}

function applyPreset(p) {
  const t = tpl();
  // A narrow custom grid may not have enough cells for this layout.
  t.cols = Math.max(t.cols, new Set(p.zones.map(([x]) => x)).size);
  t.rows = Math.max(t.rows, new Set(p.zones.map(([, y]) => y)).size);
  const apps = t.zones.map((z) => z.app);
  t.zones = p.zones.map(([x, y, w, h], i) => ({ ...toCells({ x, y, w, h }, t.cols, t.rows), app: apps[i] || null }));
  S.sel = null;
  popIn(t.zones.map((_, i) => i));
  commit();
  render();
}

let nextFresh = 0;
function addTemplate() {
  let n = S.tpls.length + 1;
  while (S.tpls.some((t) => t.name === tr('newTplN', n))) n++;
  S.tpls.push({ name: tr('newTplN', n), hotkey: '', launch: '', monitor: 0, cols: 12, rows: 6, zones: [], fresh: ++nextFresh }); // fresh: 아직 한 번도 저장 안 됨
  S.ti = S.tpls.length - 1;
  S.sel = null;
  commit();
  render();
  $('name').focus();
  $('name').select();
}

async function deleteTemplate(i) {
  stopCapture();
  const t = S.tpls[i];
  if (!t || S.tpls.length < 2) return;
  if (!(await ask({ title: tr('delTitle'), body: tr('confirmDel', t.name || tr('noName')), ok: tr('delOk'), danger: true }))) return;
  if (S.tpls[i] !== t) return; // 묻는 동안 목록이 바뀌었으면 그만둔다
  S.tpls.splice(i, 1);
  // 활성 템플릿을 지우면 첫 템플릿이 활성이 된다.
  S.act = S.act === i ? 0 : S.act > i ? S.act - 1 : S.act;
  if (i === S.testTi) resetTest();
  else if (i < S.testTi) S.testTi -= 1;
  if (i < S.ti) S.ti -= 1;
  else S.ti = Math.min(S.ti, S.tpls.length - 1);
  S.sel = null;
  commit({ keepTest: true });
  render();
}

function selectTab(index) {
  if (index === S.ti || !S.tpls[index]) return;
  stopCapture();
  // 탭은 mousedown에서 포커스를 가져가지 않으므로, 입력 중이던 칸(이름·인수 등)을 먼저 끝낸다.
  // 그대로 두면 change가 오지 않아 고친 내용이 기록되지 않고(닫을 때 확인도 없이 사라짐),
  // 포커스가 남은 이름 칸에 이전 템플릿 이름이 남아 새 템플릿에 덮어쓰인다.
  const active = document.activeElement;
  if (active && active !== document.body && !$('tabs').contains(active)) active.blur();
  commit();
  S.ti = index;
  S.sel = null;
  S.customGrid = false;
  for (const id of Object.keys(HOTKEY_FIELDS)) hkMsg[id] = null;
  last = snapshot(); // 탭 전환만으로는 실행 취소 지점을 만들지 않는다.
  render();
}

$('tabs').addEventListener('click', (e) => {
  const close = e.target.closest('[data-close]');
  if (close) return deleteTemplate(+close.dataset.close);
});
$('addTpl').addEventListener('click', addTemplate);
$('delTpl').addEventListener('click', () => deleteTemplate(S.ti));
// 탭은 누르는 순간 선택하고, 그대로 좌우로 끌면 순서를 바꾼다.
$('tabs').addEventListener('mousedown', (e) => {
  const tab = e.target.closest('[data-tab]');
  if (e.button !== 0 || !tab || drag || reorder || e.target.closest('[data-close]')) return;
  selectTab(+tab.dataset.tab);
  // 선택하면서 숨은 탭 구성이 바뀔 수 있으므로, 다시 그린 뒤의 보이는 탭에서 위치를 잰다.
  const all = [...document.querySelectorAll('[data-tab]:not([hidden])')];
  const from = all.findIndex((el) => +el.dataset.tab === S.ti);
  if (all.length < 2 || from < 0) return;
  const boxes = all.map((el) => {
    const { left, right, width } = el.getBoundingClientRect();
    return { left, right, width, center: (left + right) / 2 };
  });
  reorder = { kind: 'tab', items: all, boxes, from, x: e.clientX, y: e.clientY };
  e.preventDefault();
});

function onPreset(e) {
  const preset = e.target.closest('[data-preset]');
  if (preset) applyPreset(PRESETS[+preset.dataset.preset]);
}
$('onb').addEventListener('click', onPreset);
$('bar').addEventListener('click', (e) => {
  const density = e.target.closest('[data-density]');
  const act = e.target.closest('[data-act]');
  if (density) {
    if (density.dataset.density === 'custom') {
      S.customGrid = true;
      renderBar();
      $('gcols').focus();
      $('gcols').select();
    } else {
      S.customGrid = false;
      setGrid(...DENSITIES[+density.dataset.density]);
    }
  } else if (e.target.closest('[data-preset]')) {
    onPreset(e);
  } else if (act) {
    if (act.dataset.act === 'undo') undo();
    if (act.dataset.act === 'redo') redo();
    if (act.dataset.act === 'clear') {
      tpl().zones = [];
      S.sel = null;
      commit();
      render();
    }
  }
});
$('bar').addEventListener('input', (e) => {
  if (e.target.id === 'gap') {
    S.cfg.gap = clamp(Math.round(+e.target.value) || 0, 0, 64);
    layout(); // 캔버스 간격을 바로 미리 보여 준다
    renderStage();
  }
});
$('bar').addEventListener('change', (e) => {
  if (e.target.id === 'gcols' || e.target.id === 'grows') setGrid(+$('gcols').value, +$('grows').value);
  if (e.target.id === 'gap') {
    commit();
    renderBar();
  }
});

$('cards').addEventListener('click', (e) => {
  if (e.target.closest('[data-adv]')) {
    S.advOpen = !S.advOpen;
    return renderCards();
  }
  const del = e.target.closest('[data-del]');
  const pick = e.target.closest('[data-pick]');
  const reuse = e.target.closest('[data-reuse]');
  const card = e.target.closest('[data-card]');
  if (del) return deleteZone(+del.dataset.del);
  const fix = e.target.closest('[data-fix]');
  if (fix) return fixZone(+fix.dataset.fix);
  const off = e.target.closest('[data-reuse-off]');
  if (off) {
    tpl().zones[+off.dataset.reuseOff].app.reuse = false;
    commit();
    renderCards();
    const sw = $('cards').querySelector(`[data-reuse="${off.dataset.reuseOff}"]`);
    if (sw) sw.focus();
    return;
  }
  if (reuse) {
    const app = tpl().zones[+reuse.dataset.reuse].app;
    app.reuse = app.reuse === false;
    commit();
    return renderCards();
  }
  if (card && S.sel !== +card.dataset.card && !e.target.closest('input')) {
    S.sel = +card.dataset.card;
    renderZones();
    renderCards();
  }
  if (pick) openMenu(+pick.dataset.pick);
});
$('cards').addEventListener('input', (e) => {
  const field = e.target.dataset.field;
  if (!field) return;
  const i = +e.target.dataset.z;
  const app = tpl().zones[i]?.app;
  if (!app) return;
  app[field] = e.target.value;
  const warn = $('cards').querySelector(`[data-argwarn="${i}"]`);
  if (warn) warn.hidden = !argsIgnored(app);
});
/** 경로 칸에 직접 적은 값(실행 파일 경로, wt·code 같은 명령, URL)을 앱으로 지정한다. 빈 값이면 무시하고 원래 값으로 돌린다. */
function applyPath(el) {
  const i = +el.dataset.path;
  const zone = tpl().zones[i];
  if (!zone) return;
  const value = el.value.trim().replace(/^"(.*)"$/, '$1');
  const old = zone.app ? zone.app.path : '';
  if (!value || value === old) {
    el.value = old;
    return;
  }
  if (zone.app) zone.app.path = value;
  else zone.app = { path: value, args: '', reuse: true };
  commit();
  shownZone = null;
  render();
}
$('cards').addEventListener('change', (e) => {
  if (e.target.dataset.path !== undefined) return applyPath(e.target);
  commit();
});
$('cards').addEventListener('keydown', (e) => {
  const el = e.target;
  if (el.dataset.path === undefined) return;
  if (e.key === 'Enter') {
    e.preventDefault();
    applyPath(el);
  } else if (e.key === 'Escape') {
    // 고치던 내용을 버리고 원래 경로로 돌린다(선택 해제까지 가지 않게).
    e.stopPropagation();
    const zone = tpl().zones[+el.dataset.path];
    el.value = zone && zone.app ? zone.app.path : '';
    el.blur();
  }
});

// ───────────── 앱 선택 메뉴 ─────────────

let menuZone = null;
let keyActivated = false; // 지금 누름이 키보드(Enter/Space)로 온 것인지
function openMenu(i) {
  closePops();
  menuZone = i;
  send({ cmd: 'apps' }); // 목록을 새로 받아 오면 onApps가 메뉴를 다시 그린다.
  renderMenu();
  // 키보드로 열었으면 첫 항목으로 포커스를 옮겨 화살표·Enter로 고를 수 있게 한다.
  if (keyActivated) $('menu').querySelector('.it')?.focus();
}
/** `refocus`: 메뉴 안에 있던 포커스를 메뉴를 연 칸으로 돌려준다(Esc로 닫을 때). */
function closeMenu(refocus) {
  const zone = menuZone;
  menuZone = null;
  $('menu').hidden = true;
  const anchor = refocus && document.querySelector(`[data-pick="${zone}"]`);
  if (anchor) anchor.focus();
}
function renderMenu() {
  if (menuZone === null) return;
  const anchor = document.querySelector(`[data-pick="${menuZone}"]`);
  if (!anchor) return closeMenu();
  const menu = $('menu');
  const cur = tpl().zones[menuZone] && tpl().zones[menuZone].app;
  const curPath = cur ? cur.path.toLowerCase() : null;
  const item = (key, icon, body, on) => `<div class="it ${on ? 'cur' : ''}" data-app="${key}" tabindex="0" role="menuitem">${icon}<div class="t">${body}</div>${on ? ic('check') : ''}</div>`;
  setHTML(menu, `
    ${item('none', noAppTile(28), `<div class="b">${tr('appNone')}</div><div class="small mute">${tr('appNoneSub')}</div>`, !cur)}
    <h4>${tr('running')}</h4>
    ${S.apps.map((a, i) => item(i, appTile(a.path, 28), `<div class="b">${esc(appName(a.path))}</div><div class="small mute">${esc(a.title)}</div>`, curPath === a.path.toLowerCase() && (!a.match_title || cur.title === a.title))).join('') || `<div class="small mute" style="padding:6px 10px">${tr('noWindows')}</div>`}
    <hr>
    ${item('browse', `<span class="gt plain" style="--s:28px">${ic('folder')}</span>`, `<div>${tr('browse')}</div>`)}`);
  menu.hidden = false;
  const box = anchor.getBoundingClientRect();
  const height = menu.offsetHeight;
  menu.style.left = clamp(box.right - menu.offsetWidth, 8, innerWidth - menu.offsetWidth - 8) + 'px';
  menu.style.top = (box.bottom + 4 + height > innerHeight - 8 ? Math.max(8, box.top - height - 4) : box.bottom + 4) + 'px';
}
function setApp(i, path, title, template = tpl()) {
  const zone = template.zones[i];
  if (!zone) return;
  zone.app = path ? { path, args: '', reuse: true } : null;
  if (zone.app && title) zone.app.title = title;
  if (template === tpl()) S.sel = i;
  commit();
  render();
}
/** 테스트에서 실패한 영역을 펼치고, 고칠 칸(실행 실패 → 경로, 창 못 찾음 → 창 제목 조건)에 포커스를 둔다. */
function fixZone(i) {
  if (!S.testFails?.[i] || !S.tpls[S.testTi]?.zones[i]?.app) return;
  if (S.ti !== S.testTi) selectTab(S.testTi);
  if (!failOf(i)) return;
  S.sel = i;
  render();
  const why = failOf(i);
  const el = $('cards').querySelector(why === 'launch' || !tpl().zones[i].app ? `input[data-path="${i}"]` : `input[data-field="title"][data-z="${i}"]`);
  if (el) {
    el.scrollIntoView({ block: 'nearest' });
    el.focus();
    el.select();
  }
}
// 영역을 고르면 접히는 템플릿 설정을 다시 펼친다(영역 선택을 푼다).
$('tmore').addEventListener('click', () => {
  S.sel = null;
  render();
  $('panel').scrollTop = 0;
  const first = roveCurrent('mons');
  if (first) first.focus();
});
// [지금 배치 가져오기]: 지금 각 영역에 놓인 창의 프로그램을 받아 영역의 앱으로 넣는다(onFill).
let nextRequest = 0;
let fillTimer = 0;
let testTimer = 0;
let chipTimer = 0;
let testRequest = null;
let browseZone = null;
function resetTest() {
  clearTimeout(testTimer);
  clearTimeout(chipTimer);
  testRequest = null;
  S.testing = false;
  S.testDone = 0;
  S.testFails = null;
  S.testTi = -1;
}
function refreshTestChips() {
  if (deferReply(refreshTestChips)) return;
  renderZones();
  renderCards();
}
function resetEditing() {
  stopCapture();
  cancelDrag(false);
  cancelReorder();
  closeMenu();
  closeContext();
  closePops();
  resetTest();
  clearTimeout(fillTimer);
  S.filling = null;
  browseZone = null;
  for (const id of Object.keys(HOTKEY_FIELDS)) hkMsg[id] = null;
  hideToast();
}
$('fill').addEventListener('click', () => {
  if (S.filling || !tpl().zones.length) return;
  const request = ++nextRequest;
  S.filling = { request, template: tpl(), zones: tpl().zones.map((zone) => ({ zone, before: JSON.stringify(zone) })) };
  clearTimeout(fillTimer);
  fillTimer = setTimeout(() => window.editor.onFill(null, request), 5000);
  send({ cmd: 'fill', request, template: toConfig(tpl()), gap: +S.cfg.gap || 0 });
  renderForm();
});
$('menu').addEventListener('click', (e) => {
  const item = e.target.closest('[data-app]');
  if (!item) return;
  const zone = menuZone;
  const which = item.dataset.app;
  closeMenu(keyActivated); // 키보드로 골랐으면 포커스를 앱 선택 칸으로 돌려준다.
  if (which === 'browse') {
    if (browseZone) return;
    browseZone = { template: tpl(), zone: tpl().zones[zone] };
    send({ cmd: 'browse' });
  } else {
    const app = which === 'none' ? null : S.apps[+which];
    setApp(zone, app?.path, app?.match_title ? app.title : null);
  }
});
document.addEventListener('mousedown', (e) => {
  if (menuZone !== null && !e.target.closest('#menu') && !e.target.closest('[data-pick]')) closeMenu();
});
// 키보드로 메뉴 밖(다른 입력 칸 등)으로 나가면 닫는다.
$('menu').addEventListener('focusout', (e) => {
  if (menuZone !== null && e.relatedTarget && !$('menu').contains(e.relatedTarget) && !e.relatedTarget.closest('[data-pick]')) closeMenu();
});

// ───────────── 제목 표시줄: 숨은 탭 메뉴, 설정, 창 단추 ─────────────

/** 팝오버를 단추 아래에 놓는다. `right`면 단추 오른쪽 끝에 맞춘다. */
function placePop(pop, anchor, right) {
  pop.hidden = false;
  const box = anchor.getBoundingClientRect();
  const x = right ? box.right - pop.offsetWidth : box.left;
  pop.style.left = clamp(x, 8, innerWidth - pop.offsetWidth - 8) + 'px';
  pop.style.top = box.bottom + 6 + 'px';
  pop.style.maxHeight = innerHeight - box.bottom - 16 + 'px';
}
function openMore() {
  closeMenu();
  closeSettings();
  const pop = $('morepop');
  setHTML(pop, `<h4>${tr('moreTpl', hiddenTabs.length)}</h4>` + hiddenTabs.map((i) => {
    const t = S.tpls[i];
    const m = monInfo(t);
    return `<div class="it" data-more="${i}" tabindex="0" role="menuitem">${thumb(t)}<div class="t"><div class="b">${esc(t.name) || tr('noName')}</div><div class="small mute">${esc([m.name, t.hotkey ? prettyKey(t.hotkey) : ''].filter(Boolean).join(' · '))}</div></div></div>`;
  }).join(''));
  placePop(pop, $('more'));
  if (keyActivated || document.activeElement === $('more')) pop.querySelector('.it')?.focus();
}
function closeMore() {
  $('morepop').hidden = true;
}
$('more').addEventListener('click', () => ($('morepop').hidden ? openMore() : closeMore()));
$('morepop').addEventListener('click', (e) => {
  const item = e.target.closest('[data-more]');
  if (!item) return;
  closeMore();
  selectTab(+item.dataset.more);
});

const THEMES = [['auto', 'themeAuto', 'auto'], ['light', 'themeLight', 'sun'], ['dark', 'themeDark', 'moon']];
function renderSettings() {
  $('themeSeg').setAttribute('aria-label', tr('theme'));
  const pref = themePref();
  setHTML($('themeSeg'), THEMES.map(([v, key, icon]) => `<span data-theme-opt="${v}" ${pressed(pref === v)}>${ic(icon)}${tr(key)}</span>`).join(''));
  const hk = S.cfg.hotkeys || {};
  const zone = (hk.zone || '').includes('{n}') ? `${keys(prettyKey(hk.zone.replace('{n}', 1)))}<span class="mute">…</span>${keys(prettyKey(hk.zone.replace('{n}', 9)))}` : '';
  const dm = dragMode();
  const drop = dm === 'off'
    ? `<span class="mute">${tr('dragOff')}</span>`
    : dm === 'none'
      ? `<span>${tr('dragWin')}</span>`
      : `${keys(dm)}<span class="mute">+</span><span>${tr('dragWin')}</span>`;
  // 편집기 안에서만 쓰는 키: 구역 이동(F6), 무대 영역 옮기기·크기(화살표).
  const or = '<span class="mute">/</span>';
  const regions = `${keys('F6')}${or}${keys('Shift+F6')}`;
  const zoneEdit = `${keys('←↑→↓')}${or}${keys('Shift')}<span class="mute">+</span><span>${tr('kArrows')}</span>`;
  $('gkeys').innerHTML = `<div class="pophd sm"><span>${tr('kGlobal')}</span></div>`
    + [['hkDrop', drop], ['hkLaunchAll', hk.launch ? keys(prettyKey(hk.launch)) : ''], ['hkNext', hk.next ? keys(prettyKey(hk.next)) : ''], ['hkZone', zone]]
    .filter(([, v]) => v).map(([key, v]) => `<div class="sfl"><span>${tr(key)}</span><span class="kv">${v}</span></div>`).join('')
    + `<div class="msep"></div><div class="pophd sm"><span>${tr('kEditor')}</span></div>`
    + [['kRegions', regions], ['kZoneEdit', zoneEdit]].map(([key, v]) => `<div class="sfl"><span>${tr(key)}</span><span class="kv">${v}</span></div>`).join('');
}
function openSettings() {
  closeMenu();
  closeMore();
  renderSettings();
  placePop($('settings'), $('gear'), true);
  $('lang').focus(); // 키보드로 바로 이어서 고를 수 있게 첫 컨트롤로
}
function closeSettings() {
  $('settings').hidden = true;
}
function closePops() {
  closeMore();
  closeSettings();
}
$('gear').addEventListener('click', () => ($('settings').hidden ? openSettings() : closeSettings()));
$('settings').addEventListener('click', (e) => {
  const opt = e.target.closest('[data-theme-opt]');
  if (!opt || opt.dataset.themeOpt === themePref()) return;
  // 테마는 바로 미리 보이고, 저장하면 설정에 남는다(언어와 같은 흐름).
  S.cfg.theme = opt.dataset.themeOpt;
  applyTheme();
  commit();
  renderSettings();
});
document.addEventListener('mousedown', (e) => {
  if (!e.target.closest('#settings, #gear')) closeSettings();
  if (!e.target.closest('#morepop, #more')) closeMore();
});

// 창 단추. ✕는 아래 "닫기" 단추와 같은 흐름(저장 안 한 변경 확인)을 탄다.
$('wmin').addEventListener('click', () => send({ cmd: 'win', op: 'min' }));
$('wmax').addEventListener('click', () => send({ cmd: 'win', op: 'max' }));
$('wclose').addEventListener('click', () => cancel());
// 제목 표시줄 빈 곳: 누르면 창 이동, 빠르게 두 번 누르면 최대화↔복원.
// 끌기가 시작되면 마우스를 Windows가 가져가 dblclick이 오지 않으므로, 두 번째 mousedown(detail 2)에서 처리한다.
// detail이 1로 다시 세어지는 경우에 대비해 누른 간격도 직접 잰다.
let barDown = { t: 0, x: 0, y: 0 };
$('titlebar').addEventListener('mousedown', (e) => {
  if (e.button !== 0 || e.target.closest('.tab, button, [role="button"], input, select')) return;
  e.preventDefault();
  const now = Date.now();
  if (e.detail === 2 || (now - barDown.t < 500 && Math.hypot(e.screenX - barDown.x, e.screenY - barDown.y) < 6)) {
    barDown.t = 0;
    return send({ cmd: 'win', op: 'max' });
  }
  barDown = { t: now, x: e.screenX, y: e.screenY };
  send({ cmd: 'win', op: 'drag' });
});

// ───────────── 템플릿 이름, 단축키, 간격 ─────────────

$('name').addEventListener('input', () => {
  tpl().name = $('name').value;
  S.dirty = isDirty(snapshot());
  renderTabs();
  renderStatus();
  renderFoot();
  renderNameErr();
});
$('name').addEventListener('change', commit);
$('mons').addEventListener('click', (e) => {
  const item = e.target.closest('[data-mon]');
  if (e.target.closest('[data-mon-add]')) {
    if (!canAddSlot()) return;
    S.slots += 1;
  } else if (e.target.closest('[data-mon-del]')) {
    if (!canDelSlot()) return;
    S.slots -= 1;
  } else if (item) {
    tpl().monitor = +item.dataset.mon;
  } else {
    return;
  }
  commit();
  render();
});

const KEY_NAMES = { Space: 'space', Tab: 'tab', Enter: 'enter', PageUp: 'pgup', PageDown: 'pgdn', End: 'end', Home: 'home', ArrowLeft: 'left', ArrowUp: 'up', ArrowRight: 'right', ArrowDown: 'down', Backquote: '`' };
function keyName(code) {
  if (/^Key[A-Z]$/.test(code)) return code.slice(3).toLowerCase();
  if (/^Digit\d$/.test(code)) return code.slice(5);
  if (/^F\d{1,2}$/.test(code)) return code.toLowerCase();
  return KEY_NAMES[code] || null;
}
/** 이 조합을 이미 쓰는 곳의 이름. `ti`번 템플릿의 `field` 칸 자신은 뺀다. 없으면 null. */
function normalizeHotkey(combo) {
  const parts = String(combo || '').toLowerCase().split('+').map((key) => key.trim().replace(/^control$/, 'ctrl'));
  return [...new Set(parts)].sort().join('+');
}
function hotkeyOwner(combo, ti, field) {
  const hk = S.cfg.hotkeys || {};
  const key = normalizeHotkey(combo);
  if (!key) return null;
  const matches = (value) => key === normalizeHotkey(value);
  if (matches(hk.launch)) return tr('ownLaunch');
  if (matches(hk.next)) return tr('ownNext');
  if (hk.zone?.includes('{n}') && Array.from({ length: 9 }, (_, n) => hk.zone.replace('{n}', n + 1)).some(matches)) return tr('ownZone');
  for (const [i, t] of S.tpls.entries()) {
    for (const [f, what] of [['hotkey', 'ownSwitch'], ['launch', 'ownTplLaunch']]) {
      if (matches(t[f]) && !(i === ti && f === field)) return tr(what, t.name.trim() || tr('noName'));
    }
  }
  return null;
}
function stopCapture(id = capturing) {
  if (!capturing || capturing !== id) return;
  capturing = null;
  hkMsg[id] = null;
  send({ cmd: 'capture', on: false });
  renderForm();
}
for (const [id, field] of Object.entries(HOTKEY_FIELDS)) {
  const el = $(id);
  // 입력을 받는 동안만 전역 단축키를 잠시 꺼서, 이미 쓰이는 조합도 여기까지 들어오게 한다.
  const start = () => {
    if (capturing === id) return;
    stopCapture();
    capturing = id;
    hkMsg[id] = null; // "Enter를 누른 다음…" 안내는 받기 시작하면 필요 없다
    send({ cmd: 'capture', on: true });
    renderForm();
  };
  // 입력 받기를 끝낸다. 포커스는 이 칸에 그대로 둔다(키보드로 이어서 Tab 이동할 수 있게).
  el.addEventListener('click', start);
  el.addEventListener('blur', () => {
    stopCapture(id);
    hotkeyError(id, '');
  });
  el.addEventListener('keydown', (e) => {
    // 수정키 없는 Tab은 칸을 빠져나가는 데 쓴다. 막으면 키보드만으로는 이 칸에서 나갈 수 없다.
    if (e.key === 'Tab' && !e.ctrlKey && !e.altKey && !e.metaKey) return;
    const plain = !e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey;
    if (capturing !== id) {
      // 입력을 끝낸 뒤: Enter·Space로 다시 받기 시작, Backspace·Delete로 지우기. 나머지(Ctrl+S 등)는 그대로 흘려보낸다.
      if (plain && (e.key === 'Enter' || e.key === ' ')) {
        e.preventDefault();
        e.stopPropagation();
        return start();
      }
      if (!(plain && (e.key === 'Backspace' || e.key === 'Delete'))) {
        // 입력 대기가 아닌데 단축키처럼 누르면(Ctrl+Alt+K 등) 바꾸는 법을 알려 준다.
        // 편집기 단축키(Ctrl+S·Z·Y·C·X·V)는 그대로 동작하게 둔다.
        const editorKey = e.ctrlKey && !e.altKey && !e.metaKey && /^Key[SZYCXV]$/.test(e.code);
        if ((e.ctrlKey || e.altKey || e.metaKey) && keyName(e.code) && !editorKey) {
          e.preventDefault();
          hotkeyError(id, tr('hkPressEnter'), 'info');
        }
        return;
      }
    }
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') {
      hotkeyError(id, '');
      return stopCapture(id);
    }
    if (plain && (e.key === 'Backspace' || e.key === 'Delete')) {
      tpl()[field] = '';
    } else {
      const key = keyName(e.code);
      if (!key) return; // 수정키만 누른 상태이거나 지원하지 않는 키
      if (!e.ctrlKey && !e.altKey && !e.metaKey) return hotkeyError(id, tr('needMod'));
      const combo = [e.ctrlKey && 'ctrl', e.altKey && 'alt', e.shiftKey && 'shift', e.metaKey && 'win', key].filter(Boolean).join('+');
      const owner = hotkeyOwner(combo, S.ti, field);
      if (owner) return hotkeyError(id, tr('inUse', prettyKey(combo), owner));
      tpl()[field] = combo;
    }
    hotkeyError(id, '');
    commit();
    if (capturing === id) stopCapture(id);
    else renderForm();
    renderTabs();
  });
}
/**
 * 단축키 칸 바로 아래의 오류 문구. 아래쪽 알림 대신 그 칸에 붙여, 지정에 성공하거나 칸을 떠나면 바로 사라지게 한다.
 * 빈 문자열이면 숨긴다.
 */
function hotkeyError(id, text, kind = 'err') {
  hkMsg[id] = text ? { text, kind } : null;
  renderKerr(id);
}
/** Alt도 Win도 없는 조합(Ctrl+글자, Ctrl+Shift+글자 등)은 다른 프로그램의 단축키를 가로챌 수 있다. 막지는 않고 알린다. */
const riskyKey = (combo) => !!combo && !/(^|\+)(alt|win)\+/.test(combo);
/**
 * 단축키 칸 아래 문구: 방금 생긴 오류·안내(hkMsg)가 우선이고, 없으면 지금 값이 위험한 조합일 때 노란 안내를 계속 보인다.
 * kind: 'err'(빨강) | 'info'(회색) | 'warn'(노랑).
 */
function renderKerr(id) {
  const box = $(id + 'Err');
  let m = hkMsg[id];
  if (!m && capturing !== id && riskyKey(tpl()[HOTKEY_FIELDS[id]])) m = { text: tr('hkRisky'), kind: 'warn' };
  const text = m ? m.text : '';
  if (box.textContent !== text) box.textContent = text;
  box.hidden = !text;
  box.className = 'kerr' + (m ? ' ' + m.kind : '');
  box.setAttribute('role', m && m.kind === 'err' ? 'alert' : 'status');
  $(id).classList.toggle('bad', !!m && m.kind === 'err');
}
// 단축키 옆 × 단추: 그 단축키를 지운다(입력 칸에서 Backspace와 같음).
document.querySelector('.tcard').addEventListener('click', (e) => {
  const clr = e.target.closest('[data-clr]');
  if (!clr) return;
  tpl()[HOTKEY_FIELDS[clr.dataset.clr]] = '';
  hotkeyError(clr.dataset.clr, '');
  commit();
  renderForm();
  renderTabs();
});

// ───────────── 저장, 테스트, 닫기 ─────────────

function nameProblem(t) {
  const name = t.name.trim();
  if (!name) return tr('needName');
  return S.tpls.some((other) => t !== other && other.name.trim() === name) ? tr('dupName', name) : '';
}
function renderNameErr() {
  const msg = nameProblem(tpl());
  const box = $('nameErr');
  if (box.textContent !== msg) box.textContent = msg;
  box.hidden = !msg;
  $('name').classList.toggle('bad', !!msg);
  $('name').setAttribute('aria-invalid', String(!!msg));
}
function problem() {
  const names = new Set();
  for (const [i, t] of S.tpls.entries()) {
    const name = t.name.trim();
    if (!name) return [i, tr('needName')];
    if (names.has(name)) return [i, tr('dupName', name)];
    if (!t.zones.length) return [i, tr('noZonesIn', name)];
    names.add(name);
  }
  return null;
}
/** 저장을 요청했으면 true, 고칠 것이 있어 요청하지 못했으면 false. */
function save() {
  if (saving || externalBusy || dlgDone || drag || reorder) return false;
  commitInput();
  const bad = problem();
  if (bad) {
    S.ti = bad[0];
    S.sel = null;
    render();
    toast(bad[1], true);
    return false;
  }
  const templates = S.tpls.map(toConfig);
  const active = (templates[S.act] || templates[0]).name;
  const fresh = S.tpls.filter((t) => t.fresh).sort((a, b) => (b === tpl()) - (a === tpl()));
  saving = {
    config: clone({ ...S.cfg, active, gap: +S.cfg.gap || 0, monitor_count: S.slots, templates }),
    key: savedKeyOf(JSON.parse(snapshot())),
    fresh: new Map(fresh.map((t) => [t.fresh, t.name.trim()])),
  };
  renderFoot();
  renderStatus();
  send({ cmd: 'save', config: saving.config });
  return true;
}
let saving = null;
// A new template's token survives undo, rename and tab reordering, even during a save.
function clearSavedFlags(fresh) {
  if (!fresh.size) return;
  const clear = (templates) => {
    for (const t of templates) if (fresh.has(t.fresh)) delete t.fresh;
  };
  const clean = (snap) => {
    if (!snap.includes('"fresh":')) return snap;
    const data = JSON.parse(snap);
    clear(data.tpls);
    return JSON.stringify(data);
  };
  clear(S.tpls);
  last = clean(last);
  undoStack = undoStack.map(clean);
  redoStack = redoStack.map(clean);
}
function commitInput() {
  const active = document.activeElement;
  if (active?.matches('input, textarea, select')) active.blur();
  commit();
}
let closing = null; // 닫기 확인 대화상자를 띄운 동안(✕를 여러 번 눌러도 하나만)
async function cancel() {
  if (closing || dlgDone) return;
  cancelDrag();
  cancelReorder();
  stopCapture();
  commitInput();
  if (S.dirty) {
    closing = ask({ title: tr('closeTitle'), body: tr('confirmClose'), ok: tr('closeOk'), danger: true });
    const ok = await closing;
    closing = null;
    if (!ok) return;
  }
  send({ cmd: 'cancel' });
}
$('save').addEventListener('click', save);
$('cancel').addEventListener('click', cancel);
$('test').addEventListener('click', () => {
  // 끝날 때(onTestDone)까지 버튼을 막는다. 여러 번 눌러 같은 앱이 겹쳐 뜨지 않게.
  if (S.testing || !tpl().zones.some((z) => z.app)) return;
  resetTest();
  // A later blur must not invalidate a result for the exact input we sent.
  commit();
  S.testing = true;
  S.testTi = S.ti;
  const request = ++nextRequest;
  testRequest = { request, template: tpl(), zones: tpl().zones.map((zone) => ({ zone, app: JSON.stringify(zone.app) })) };
  testTimer = setTimeout(() => window.editor.onTestDone([0, 0, tr('testTimeout')], request), 30000);
  send({ cmd: 'test', request, template: toConfig(tpl()), gap: +S.cfg.gap || 0 });
  renderForm();
  if (!drag) renderZones();
  renderCards();
  toast(tr('testing'));
});
// 언어를 바꾸면 화면은 바로 바뀌고, 저장하면 트레이 메뉴에도 적용된다.
$('lang').addEventListener('change', () => {
  S.cfg.language = $('lang').value;
  commit();
  render();
  renderSettings();
});

// ───────────── 확인 대화상자(confirm 대신) ─────────────

let dlgDone = null; // 열린 대화상자를 끝내는 함수(true = 확인)
/**
 * 앱 디자인의 확인 대화상자. 위험한 동작(danger)은 빨간 단추로 두고, 열 때 포커스를 [취소]에 둔다.
 * Esc = 취소, Enter = 포커스가 있는 단추(열 때의 기본 단추). 포커스는 대화상자 안에 가둔다.
 */
function ask({ title, body, ok, cancel, danger }) {
  closeMenu();
  closeContext();
  closePops();
  if (dlgDone) dlgDone(false);
  const back = document.activeElement;
  $('dlgT').textContent = title;
  $('dlgB').textContent = body;
  $('dlgOk').textContent = ok;
  $('dlgOk').className = 'btn ' + (danger ? 'dangerfill' : 'primary');
  $('dlgNo').textContent = cancel || tr('dlgCancel');
  $('dlg').hidden = false;
  (danger ? $('dlgNo') : $('dlgOk')).focus();
  return new Promise((resolve) => {
    dlgDone = (value) => {
      dlgDone = null;
      $('dlg').hidden = true;
      if (back && back.isConnected && back !== document.body) back.focus({ preventScroll: true });
      resolve(value);
      queueMicrotask(drainExternal);
    };
  });
}
$('dlgOk').addEventListener('click', () => dlgDone && dlgDone(true));
$('dlgNo').addEventListener('click', () => dlgDone && dlgDone(false));
/** 대화상자가 떠 있는 동안의 키. 다른 단축키(Ctrl+S, Delete 등)는 막는다. */
const ctrlOnly = (e) => e.ctrlKey && !e.altKey && !e.metaKey;
function dlgKey(e) {
  if (ctrlOnly(e) && ['KeyC', 'KeyA'].includes(e.code)) return;
  const btns = [$('dlgOk'), $('dlgNo')];
  if (e.key === 'Escape') {
    e.preventDefault();
    if (dlgDone) dlgDone(false);
  } else if (e.key === 'Tab' || e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
    e.preventDefault();
    const at = btns.indexOf(document.activeElement);
    btns[at === 0 ? 1 : 0].focus();
  } else if (e.key === 'Enter' || e.key === ' ') {
    // 단추 위면 그 단추가 눌린다(기본 동작). 포커스가 밖으로 샜으면 기본 단추로 돌려놓는다.
    if (!btns.includes(document.activeElement)) {
      e.preventDefault();
      btns[0].focus();
    }
  } else if (ctrlOnly(e) || e.key === 'Delete' || e.key === 'F6') {
    e.preventDefault();
  }
}

// ───────────── 첫 실행 안내 ─────────────

let introBack = null;
let introUpgrade = false;
/** `upgrade`: 처음 쓰는 사람의 3단계 대신 "이번 버전에서 바뀐 점"(설정 메뉴의 다시 보기는 늘 3단계). */
function openIntro(upgrade = false) {
  closeMenu();
  closeContext();
  closePops();
  introBack = document.activeElement;
  introUpgrade = upgrade;
  renderIntro();
  $('intro').hidden = false;
  $('introGo').focus();
}
function renderIntro() {
  const upgrade = introUpgrade;
  const refocus = document.activeElement === $('introGo');
  const hk = S.cfg.hotkeys || {};
  const zoneKeys = (hk.zone || '').includes('{n}') ? `${keys(prettyKey(hk.zone.replace('{n}', 1)))}<span class="mute">…</span>${keys(prettyKey(hk.zone.replace('{n}', 9)))}` : '';
  const dm = dragMode();
  const dropKeys = dm === 'off'
    ? ''
    : dm === 'none'
      ? `<span>${tr('dragWin')}</span>`
      : `${keys(dm)}<span class="mute">+</span><span>${tr('dragWin')}</span>`;
  const step = (n, title, body, extra = '') => `<li><span class="inum">${n}</span><div><b>${title}</b><small>${body}</small>${extra}</div></li>`;
  $('intro').innerHTML = `
    <div class="icard" role="dialog" aria-labelledby="introT" aria-describedby="introL">
      <div class="ihd"><svg viewBox="0 0 24 24" aria-hidden="true"><rect x="2" y="3" width="11" height="18" rx="3" fill="#1A6FE0"/><rect x="15" y="3" width="7" height="8" rx="2.2" fill="#4E9BFF"/><rect x="15" y="13" width="7" height="8" rx="2.2" fill="#F28C28"/></svg>
        <div><h2 id="introT">${upgrade ? tr('newT', esc(INIT.version || '0.9.0')) : tr('introTitle')}</h2><p id="introL">${tr(upgrade ? 'newLead' : 'introLead')}</p></div></div>
      <ol class="isteps">${upgrade ? `
        ${step(1, tr('newS1T'), tr('newS1'))}
        ${step(2, tr('newS2T'), tr('newS2'))}
        ${step(3, tr('newS3T'), tr('newS3'))}` : `
        ${step(1, tr('introS1T'), tr('introS1'))}
        ${step(2, tr('introS2T'), tr('introS2'))}
        ${step(3, tr('introS3T'), esc(dropHint()), `<span class="ikeys">${[dropKeys, zoneKeys].filter(Boolean).join('<span class="mute">·</span>')}</span>`)}`}
      </ol>
      <div class="ift"><button class="btn primary" id="introGo">${tr('introGo')}</button></div>
    </div>`;
  if (refocus) $('introGo').focus({ preventScroll: true });
}
function closeIntro() {
  if ($('intro').hidden) return;
  $('intro').hidden = true;
  send({ cmd: 'introSeen' });
  const back = introBack && introBack.isConnected && introBack !== document.body ? introBack : roveCurrent('titlebar');
  introBack = null;
  if (back) back.focus({ preventScroll: true });
}
$('intro').addEventListener('click', (e) => {
  if (e.target.closest('#introGo')) closeIntro();
});
/** 안내가 떠 있을 때: Esc로 닫고, 안내 안에 포커스가 있으면 Tab을 [시작하기]에 둔다. 처리했으면 true. */
function introKey(e) {
  if (e.key === 'F6') {
    e.preventDefault();
    return true;
  }
  if (e.key === 'Escape') {
    e.preventDefault();
    closeIntro();
    return true;
  }
  if (e.key === 'Tab' && $('intro').contains(document.activeElement)) {
    e.preventDefault();
    $('introGo').focus();
    return true;
  }
  return false;
}
$('introAgain').addEventListener('click', () => {
  closeSettings();
  openIntro();
});

// ───────────── F6: 구역 순환(탭 줄 → 도구 줄 → 무대 → 오른쪽 패널 → 아래 단추줄) ─────────────

const REGIONS = [
  ['#titlebar', () => roveCurrent('titlebar')],
  ['#bar', () => roveCurrent('bar')],
  ['#host', () => roveCurrent('zones') || (!$('onb').hidden && $('onb').querySelector('[data-preset]'))],
  ['#panel', () => $('name')],
  ['.foot', () => [$('save'), $('cancel'), $('test')].find((b) => !b.disabled)],
];
function cycleRegion(dir) {
  closeMenu();
  closeContext();
  closePops();
  const el = document.activeElement;
  let at = el instanceof Element ? REGIONS.findIndex(([sel]) => el.closest(sel)) : -1;
  if (at < 0) at = dir > 0 ? -1 : REGIONS.length;
  for (let k = 1; k <= REGIONS.length; k++) {
    const target = REGIONS[(((at + dir * k) % REGIONS.length) + REGIONS.length) % REGIONS.length][1]();
    if (target && target.offsetParent !== null) {
      target.focus();
      return;
    }
  }
}

// ───────────── 무대 영역 키보드 조작 ─────────────

const ARROWS = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
/**
 * 포커스된 무대 영역 `i`의 키: 화살표 = 격자 한 칸 이동, Shift+화살표 = 오른쪽/아래 가장자리로 크기 한 칸,
 * Enter·Space = 선택(오른쪽 카드 펼침), Delete = 삭제, Shift+F10·메뉴 키 = 오른쪽 클릭 메뉴. 처리했으면 true.
 */
function zoneKey(e, i) {
  const z = tpl().zones[i];
  if (!z) return false;
  if (ARROWS[e.key] && !e.ctrlKey && !e.altKey && !e.metaKey) {
    e.preventDefault();
    const [dx, dy] = ARROWS[e.key];
    const next = e.shiftKey ? { c: z.c, r: z.r, w: z.w + dx, h: z.h + dy } : { c: z.c + dx, r: z.r + dy, w: z.w, h: z.h };
    // 겹침·격자 밖은 마우스로 옮길 때와 같은 규칙(fits)으로 막는다.
    if (fits(next, i)) {
      Object.assign(z, next);
      commit();
      renderZones();
      renderCards();
      renderTabs();
      renderBar();
    }
    return true;
  }
  if ((e.key === 'Enter' || e.key === ' ') && !e.ctrlKey && !e.altKey && !e.metaKey) {
    e.preventDefault();
    if (!e.repeat && S.sel !== i) {
      S.sel = i;
      renderZones();
      renderCards();
    }
    return true;
  }
  if (e.key === 'Delete' && !e.ctrlKey && !e.altKey && !e.metaKey) {
    e.preventDefault();
    deleteZone(i);
    // 지운 자리의 다음 영역(없으면 마지막 영역)으로 포커스를 옮긴다.
    const items = roveItems('zones');
    if (items.length && !$('zones').contains(document.activeElement)) items[Math.min(i, items.length - 1)].focus();
    return true;
  }
  if ((e.shiftKey && e.key === 'F10') || e.key === 'ContextMenu') {
    e.preventDefault();
    openContextFor(i);
    return true;
  }
  return false;
}

function cancelGestures() {
  cancelDrag();
  cancelReorder();
  stopCapture();
}
window.addEventListener('blur', cancelGestures);
document.addEventListener('keydown', (e) => {
  if (e.isComposing) return;
  if (!$('dlg').hidden) return dlgKey(e);
  if (drag || reorder) {
    if (e.key === 'Escape') cancelGestures();
    if (!e.altKey && !e.metaKey) e.preventDefault();
    return;
  }
  const el = e.target instanceof Element ? e.target : document.body;
  const typing = el.matches('input, textarea, select');
  const ctrl = ctrlOnly(e);
  if (ctrl && e.code === 'KeyC' && !window.getSelection()?.isCollapsed) return;
  const popup = document.querySelector('.pop:not([hidden])');
  if (popup) {
    if (e.key === 'Escape') {
      e.preventDefault();
      if (popup === $('ctx')) return closeContext(true);
      if (popup === $('menu')) return closeMenu(true);
      const back = popup === $('settings') ? $('gear') : $('more');
      closePops();
      return back.focus();
    }
    if (e.key === 'Tab') {
      e.preventDefault();
      const items = [...popup.querySelectorAll('select, input, button, [tabindex="0"], .it:not(.off)')]
        .filter((x) => !x.disabled && !x.matches('.off, [aria-disabled="true"]') && x.offsetParent !== null);
      if (items.length) {
        const index = items.indexOf(el);
        const at = index < 0 && e.shiftKey ? 0 : index;
        items[(at + (e.shiftKey ? -1 : 1) + items.length) % items.length].focus();
      }
      return;
    }
    if (e.key === 'F6' || (ctrl && e.code === 'KeyS')) e.preventDefault();
    if (!popup.contains(el)) return;
  } else {
    if (!$('intro').hidden && introKey(e)) return;
    if (ctrl && e.code === 'KeyS') {
      e.preventDefault();
      return save();
    }
    if (e.key === 'F6') {
      e.preventDefault();
      return cycleRegion(e.shiftKey ? -1 : 1);
    }
  }
  if (roveKey(e, el)) return;
  if (typing) return;
  // 탭에서 Delete(또는 Ctrl+W): 확인 대화상자를 거쳐 템플릿을 지운다.
  if (el.matches('[data-tab]') && ((e.key === 'Delete' && !e.ctrlKey && !e.altKey && !e.metaKey) || (ctrl && e.code === 'KeyW'))) {
    e.preventDefault();
    return deleteTemplate(+el.dataset.tab);
  }
  if (el.matches('#zones .blk') && zoneKey(e, +el.dataset.z)) return;
  // 키보드로 누르기: 버튼 역할을 하는 요소(div·span)에서 Enter나 Space.
  const role = el.getAttribute('role');
  if ((e.key === 'Enter' || e.key === ' ') && /^(button|switch|menuitem)$/.test(role || '') && el.tagName !== 'BUTTON' && !el.matches('.kcap')) {
    e.preventDefault();
    if (e.repeat) return;
    if (el.matches('[data-tab]')) return selectTab(+el.dataset.tab);
    keyActivated = true;
    try {
      el.click();
    } finally {
      keyActivated = false;
    }
    return;
  }
  // 메뉴(앱 선택·숨은 탭·오른쪽 클릭) 안에서는 위아래 화살표로 항목을 옮겨 다닌다.
  const pop = el.closest('#menu, #morepop, #ctx');
  if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && pop) {
    e.preventDefault();
    const items = [...pop.querySelectorAll('.it:not(.off)')];
    const at = items.indexOf(el);
    const next = items[(at + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length];
    if (next) next.focus();
    return;
  }
  // 복사·잘라내기: 선택한 영역, 없으면 키보드 포커스가 있는 영역.
  if (popup) return;
  const target = S.sel !== null ? S.sel : focusedBlk();
  if (ctrl && target !== null && (e.code === 'KeyC' || e.code === 'KeyX')) {
    e.preventDefault();
    return e.code === 'KeyC' ? copyZone(target) : cutZone(target);
  }
  if (ctrl && e.code === 'KeyV') {
    e.preventDefault();
    return pasteZone(null);
  }
  if (e.key === 'Escape') {
    if (!$('toast').hidden && $('toast').classList.contains('sticky')) return hideToast();
    S.sel = null;
    renderZones();
    renderCards();
  } else if (e.key === 'Delete' && !e.ctrlKey && !e.altKey && !e.metaKey && (S.sel !== null || el.matches('.zhead'))) {
    e.preventDefault();
    const head = el.matches('.zhead');
    const i = head ? +el.dataset.zh : S.sel;
    deleteZone(i);
    if (head) {
      const rows = roveItems('cards');
      (rows[Math.min(i, rows.length - 1)] || $('name')).focus();
    }
  } else if (ctrl && e.code === 'KeyZ') {
    e.preventDefault();
    e.shiftKey ? redo() : undo();
  } else if (ctrl && e.code === 'KeyY') {
    e.preventDefault();
    redo();
  }
});
document.addEventListener('contextmenu', (e) => e.preventDefault());
let resizeFrame = 0;
function scheduleResize() {
  if (resizeFrame) return;
  resizeFrame = requestAnimationFrame(() => {
    resizeFrame = 0;
    if (drag) drag.wrap = null;
    cancelReorder();
    fitTabs();
    closeMenu();
    closeContext();
    closePops();
    layout();
    renderHint();
  });
}
window.addEventListener('resize', scheduleResize);
new ResizeObserver(scheduleResize).observe($('host'));

/**
 * 다시 불러오기를 거절했을 때: 바깥에서 바뀐 설정 `ext`를 받되, 편집기에서 직접 바꾼 값
 * (마지막으로 불러오거나 저장한 S.base와 다른 값)은 편집기 값을 지킨다.
 * 이 규칙을 지금 상태와 실행 취소 기록의 모든 시점에 똑같이 적용한다. 그래서 되돌려도
 * 그 시점에 손대지 않은 값은 바깥 값이고, 손댄 값만 편집기 값이다.
 * 다시 실행 기록은 비운다. 바깥 변경 전에 만든 "앞으로의" 편집이라, 다시 적용하면 바깥 변경을 덮어쓴다.
 */
function keepEdits(ext) {
  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  const lang = (v) => v || 'auto';
  const theme = (v) => v || 'auto';
  const key = (t) => JSON.stringify(toConfig(t)); // 저장될 모양으로 비교한다
  const nameOf = (t) => (t ? t.name.trim() : null);
  const activeName = (cfg) => nameOf(cfg.templates[activeOf(cfg)]);
  const baseTpls = S.base.templates.map(fromConfig);
  const extTpls = ext.templates.map(fromConfig);
  const baseAll = JSON.stringify(baseTpls.map(toConfig));
  const baseBy = new Map(baseTpls.map((t) => [nameOf(t), key(t)]));
  const extBy = new Map(extTpls.map((t) => [nameOf(t), t]));
  const before = { gap: S.base.gap, language: lang(S.base.language), theme: theme(S.base.theme), slots: slotsOf(S.base), active: activeName(S.base) };
  const outside = { gap: ext.gap, language: lang(ext.language), theme: theme(ext.theme), slots: slotsOf(ext), active: activeName(ext) };
  /** 한 시점의 상태 `o`(snapshot 모양)에 바깥 변경을 합친다. */
  const merge = (o) => {
    const shown = nameOf(o.tpls[o.ti]);
    const active = nameOf(o.tpls[o.act]);
    if (JSON.stringify(o.tpls.map(toConfig)) === baseAll) {
      // 템플릿을 하나도 손대지 않은 시점: 바깥 목록을 통째로 받는다(추가·삭제·순서 변경 포함).
      o.tpls = clone(extTpls);
    } else {
      // 템플릿마다(이름으로 짝지음) 손대지 않은 것만 바깥 것으로 바꾼다.
      o.tpls = o.tpls.map((t) => {
        const n = nameOf(t);
        return baseBy.get(n) === key(t) && extBy.has(n) ? clone(extBy.get(n)) : t;
      });
    }
    const end = o.tpls.length - 1;
    const at = (name, fallback) => {
      const i = o.tpls.findIndex((t) => nameOf(t) === name);
      return clamp(i >= 0 ? i : fallback, 0, end);
    };
    o.ti = at(shown, o.ti);
    const keepActive = !same(active, before.active) || same(outside.active, before.active);
    o.act = at(keepActive ? active : outside.active, o.act);
    if (same(o.gap, before.gap) && !same(outside.gap, before.gap)) o.gap = outside.gap;
    if (lang(o.language) === before.language && outside.language !== before.language) o.language = outside.language;
    if (theme(o.theme) === before.theme && outside.theme !== before.theme) o.theme = outside.theme;
    if (o.slots === before.slots && outside.slots !== before.slots) o.slots = outside.slots;
    o.slots = Math.max(1, o.slots, ...o.tpls.map((t) => t.monitor || 0));
    return o;
  };
  const now = merge(JSON.parse(snapshot()));
  if (!same(now.tpls[now.ti], tpl())) S.sel = null;
  Object.assign(S, { tpls: now.tpls, ti: now.ti, act: now.act, slots: now.slots });
  undoStack = undoStack.map((snap) => JSON.stringify(merge(JSON.parse(snap))));
  redoStack = [];
  S.cfg = { ...ext, gap: now.gap, language: now.language, theme: now.theme };
  S.base = clone(ext);
  last = snapshot();
  savedKey = cfgKeyOf(ext);
  S.dirty = isDirty(last);
}

// 창 프로세스(Rust)가 부르는 함수들.
let queuedExternal = null;
let externalBusy = false;
async function drainExternal() {
  if (externalBusy || !queuedExternal || saving || dlgDone) return;
  externalBusy = true;
  try {
    cancelGestures();
    commitInput();
    resetEditing();
    const reload = !S.dirty || (await ask({ title: tr('reloadTitle'), body: tr('confirmReload'), ok: tr('reloadOk'), cancel: tr('reloadKeep'), danger: true }));
    // Changes arriving while the decision is pending supersede the earlier file.
    const cfg = queuedExternal;
    queuedExternal = null;
    if (!reload) {
      // 편집 중인 화면은 그대로 두되, 편집기에서 직접 바꾸지 않은 설정은 바깥 값을 받아 둔다(저장할 때 되돌리지 않도록).
      keepEdits(cfg);
      return render();
    }
    const name = tpl().name;
    Object.assign(S, {
      cfg,
      tpls: cfg.templates.map(fromConfig),
      ti: Math.max(0, cfg.templates.findIndex((t) => t.name === name)),
      act: activeOf(cfg),
      sel: null,
      dirty: false,
      base: clone(cfg),
      slots: slotsOf(cfg),
    });
    undoStack = [];
    redoStack = [];
    last = snapshot();
    savedKey = savedKeyOf(JSON.parse(last));
    render();
    toast(tr('reloaded'));
  } finally {
    externalBusy = false;
    if (queuedExternal) queueMicrotask(drainExternal);
  }
}

window.editor = {
  onApps(list) {
    S.apps = list;
    renderMenu();
  },
  /** 지금 영역에 놓인 창 목록([{ zone, path, title }]). null이면 읽지 못함. */
  onFill(list, request) {
    const at = S.filling;
    if (!at || (request != null && at.request !== request)) return;
    clearTimeout(fillTimer);
    if (deferReply(() => window.editor.onFill(list, at.request))) return;
    S.filling = null;
    const t = at.template;
    if (!S.tpls.includes(t)) return renderForm();
    if (!Array.isArray(list)) {
      renderForm();
      return toast(tr('fillErr'), true);
    }
    const changed = [];
    for (const f of list) {
      const target = at.zones[+f.zone];
      if (!target || !f.path) continue;
      const { zone, before } = target;
      const i = t.zones.indexOf(zone);
      if (i < 0 || JSON.stringify(zone) !== before) continue;
      const same = zone.app && String(zone.app.path).toLowerCase() === String(f.path).toLowerCase();
      if (same && (!f.title || zone.app.title === f.title)) continue;
      // 같은 프로그램이면 인수·재사용 같은 세부 설정은 지킨다.
      if (same) zone.app.title = f.title;
      else zone.app = f.title ? { path: f.path, args: '', reuse: true, title: f.title } : { path: f.path, args: '', reuse: true };
      changed.push(i + 1);
    }
    if (!changed.length) {
      renderForm();
      return toast(list.length ? tr('fillSame') : tr('fillNone'), !list.length);
    }
    commit();
    render();
    toast(tr('fillDone', changed.join(', '), changed.length));
  },
  onBrowse(path) {
    const target = browseZone;
    if (target && deferReply(() => {
      if (browseZone === target) window.editor.onBrowse(path);
    })) return;
    browseZone = null;
    if (!path || !target || !S.tpls.includes(target.template)) return;
    const i = target.template.zones.indexOf(target.zone);
    if (i >= 0) setApp(i, path, null, target.template);
  },
  /** 나중에 얻은 앱 아이콘(경로 → data URL). 합친 뒤 아이콘이 보이는 곳을 다시 그린다. */
  onIcons(map) {
    const icons = lowerKeys(map);
    Object.assign(S.icons, icons);
    for (const tile of document.querySelectorAll('.gt[data-icon]')) {
      const url = icons[tile.dataset.icon];
      if (!url) continue;
      const image = document.createElement('img');
      image.alt = '';
      image.draggable = false;
      image.src = url;
      tile.classList.add('img');
      tile.replaceChildren(image);
    }
  },
  /** 창 상태가 바뀜(최대화·복원, 포커스). 포커스를 다시 얻으면 트레이 상태(켜진 템플릿)를 다시 묻는다. */
  onWindowState(state) {
    const was = S.win.focused;
    S.win = { maximized: !!(state && state.maximized), focused: !state || state.focused !== false };
    renderWinState();
    if (!S.win.focused) cancelGestures();
    if (!was && S.win.focused) send({ cmd: 'active' });
  },
  /** 트레이가 지금 모니터마다 쓰는 템플릿([{ mon, name }]). null이면 트레이가 떠 있지 않다. */
  onActive(list) {
    if (deferReply(() => window.editor.onActive(list))) return;
    const want = S.activating;
    S.active = Array.isArray(list) ? list.filter((a) => a && typeof a.name === 'string') : null;
    S.activating = null;
    clearTimeout(activateTimer);
    renderTabs();
    renderForm();
    renderHint();
    if (want && Array.isArray(S.active) && S.active.some((a) => a.name === want)) toast(tr('turnedOn', want));
  },
  onSaved() {
    if (!saving) return;
    if (deferReply(() => window.editor.onSaved())) return;
    const saved = saving;
    saving = null;
    S.base = saved.config;
    savedKey = saved.key;
    clearSavedFlags(saved.fresh);
    S.dirty = isDirty(snapshot());
    renderFoot();
    renderTabs();
    renderForm();
    renderHint();
    saveFx();
    queueMicrotask(drainExternal);
    const fresh = [...saved.fresh.values()];
    if (pendingActivate) {
      const name = pendingActivate;
      pendingActivate = null;
      toast(tr('saved'));
      return sendActivate(name);
    }
    // 처음 저장한 새 템플릿은 저장만으로는 켜지지 않는다. [지금 켜기]를 붙여 닫을 때까지 둔다.
    const off = fresh.filter((n) => !(Array.isArray(S.active) && S.active.some((a) => a.name === n)));
    if (off.length && S.active !== null) return toast(tr('savedOff', off[0]), false, { action: { label: tr('actNow'), run: () => sendActivate(off[0]) } });
    toast(tr('saved'));
  },
  onSaveError(message) {
    if (!saving) return;
    saving = null;
    pendingActivate = null;
    renderFoot();
    renderStatus();
    queueMicrotask(drainExternal);
    toast(message, true);
  },
  /**
   * `error`가 있으면 테스트를 시작하지도 못한 것이다. `fails`(새 형식): [{ zone(0부터), why: 'launch' | 'window' }].
   * 예전 형식([placed, failed, error])도 받는다.
   */
  onTestDone(result, request) {
    const at = testRequest;
    if (!at || (request != null && at.request !== request)) return;
    clearTimeout(testTimer);
    if (deferReply(() => window.editor.onTestDone(result, at.request))) return;
    const [placed, failed, error, fails] = result;
    testRequest = null;
    S.testing = false;
    S.testTi = S.tpls.indexOf(at.template);
    const list = [];
    if (!error && S.testTi >= 0 && Array.isArray(fails)) {
      for (const f of fails) {
        const target = f && at.zones[+f.zone];
        if (!target?.zone.app || JSON.stringify(target.zone.app) !== target.app) continue;
        const zone = at.template.zones.indexOf(target.zone);
        if (zone >= 0) list.push({ zone, why: f.why });
      }
    }
    S.testFails = list.length ? Object.fromEntries(list.map((f) => [+f.zone, f.why === 'launch' ? 'launch' : 'window'])) : null;
    // 모두 성공했을 때만 앱이 있는 영역에 잠깐 "배치됨"을 띄운다.
    S.testDone = !error && !failed && placed ? Date.now() : 0;
    if (S.testDone) chipTimer = setTimeout(refreshTestChips, 2700);
    renderForm();
    refreshTestChips();
    if (error) return toast(tr('testErr', error), true);
    if (list.length) {
      // 어느 영역이 왜 실패했는지 적는다: "1개 배치 — 영역 3: 창을 찾지 못했습니다".
      const why = list.map((f) => tr(f.why === 'launch' ? 'failLaunch' : 'failWin', +f.zone + 1)).join(' · ');
      const first = Math.min(...list.map((f) => +f.zone));
      return toast((placed ? tr('testPlaced', placed) + ' — ' : '') + why, true, { action: { label: tr('fixIt'), run: () => fixZone(first) } });
    }
    toast(failed ? tr('testFail', placed, failed) : tr('testOk', placed), failed > 0);
  },
  onCloseRequest: cancel,
  /** 편집기가 열려 있는 동안 트레이 메뉴에서 설정 파일이 바뀌었다(배치 저장, 켜질 때 앱 묶음 실행, 언어). */
  onExternalChange(cfg) {
    queuedExternal = cfg;
    return drainExternal();
  },
};

applyTheme();
render();
if (INIT.error) toast(tr('initErr', INIT.error), true);
if (INIT.intro && !INIT.selftest) openIntro(!!INIT.upgrade); // 처음 여는 편집기: 첫 실행 안내(예전 버전 사용자는 바뀐 점)
if (INIT.selftest) save(); // 자체 점검: 불러온 설정을 그대로 저장하고 종료한다.
