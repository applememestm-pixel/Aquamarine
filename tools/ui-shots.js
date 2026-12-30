// Screenshots of the built UI with a mocked Tauri — to see how it looks from
// a session that can't build the UI itself. CI prints them into the job log
// as base64 JPEG between "=====SHOT <name>" and "=====END".
//   node tools/ui-shots.js <ui/dist> <outDir> [card colour]
const { chromium } = require('playwright');
const http = require('http'), fs = require('fs'), path = require('path');
const [dist, out, card = '#F2EEE6'] = process.argv.slice(2);
fs.mkdirSync(out, { recursive: true });
const MIME = { '.js': 'text/javascript', '.css': 'text/css', '.html': 'text/html', '.svg': 'image/svg+xml', '.png': 'image/png', '.woff2': 'font/woff2', '.json': 'application/json', '.webp': 'image/webp' };
const srv = http.createServer((q, r) => {
  let p = path.join(dist, decodeURIComponent(q.url.split('?')[0]));
  if (!fs.existsSync(p) || fs.statSync(p).isDirectory()) p = path.join(dist, 'index.html');
  r.writeHead(200, { 'content-type': MIME[path.extname(p)] || 'application/octet-stream' });
  fs.createReadStream(p).pipe(r);
}).listen(5199);

const mock = (card) => `
localStorage.setItem("aqua.lang", "ru");
localStorage.setItem("aqua-profile", JSON.stringify({ display_name: "apple", about: "Привет!", phone: "+7 999 123-45-67", birthday: "25 сентября", favourite_music: "",
  banner_a: "#ffffff", banner_b: "#ffffff", card: "${card}", card_i: 62, card_g: 60, pattern: "🌸", estatus: "⭐", status: "" }));
let n = 0;
window.__TAURI_INTERNALS__ = {
  metadata: { currentWindow: { label: "main" }, currentWebview: { label: "main", windowLabel: "main" } },
  transformCallback: (cb) => { const id = ++n; window["_" + id] = cb; return id; },
  convertFileSrc: (p) => p,
  invoke: async (cmd, args) => {
    (window.__cmds = window.__cmds || []).push(cmd);
    if (cmd === "get_messages_delta") return { rev: 1, full: true, keep: 0, tail: [], changed: await window.__TAURI_INTERNALS__.invoke("get_messages", args) };
    // The send sheet (pasted picture): a temp file, its bytes, the send.
    if (cmd === "save_temp_file") return "/tmp/pasted.png";
    if (cmd === "read_user_image") return Array.from(atob("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="), (c) => c.charCodeAt(0));
    if (/^attach_/.test(cmd)) return { cid: "x", size: 1 };
    if (cmd === "capsules_mine") return [];
    // Navidrome add-on (lib/music.ts): a relay with music, a few albums.
    if (cmd === "account_boot") return { slot: "a", store: null };
    if (cmd === "accounts_list") return [];
    if (cmd === "music_status") return { server: { enabled: true, tag: "t1", bot: "music" }, own: null };
    if (cmd === "music_url") return "";
    if (cmd === "music_api") {
      const al = (i) => ({ id: "a" + i, name: ["Night Drive", "Blue World", "Glass Garden", "Neon Rain", "Paper Moon", "Low Tide"][i], artist: ["Ave Mujica", "Kino", "Aurora", "M83", "Grimes", "Cigarettes"][i], year: 2019 + i, songCount: 9 });
      const so = (i) => ({ id: "s" + i, title: ["The Whole Blue World", "Gruppa krovi", "Runaway", "Midnight City"][i % 4], artist: ["Ave Mujica", "Kino", "Aurora", "M83"][i % 4], album: "Blue World", duration: 200 + i * 17 });
      const m = args && args.method;
      if (m === "getAlbumList2") return { albumList2: { album: [0, 1, 2, 3, 4, 5].map(al) } };
      if (m === "getPlaylists") return { playlists: { playlist: [{ id: "p1", name: "Chill", songCount: 12 }, { id: "p2", name: "Gym", songCount: 30 }] } };
      if (m === "getStarred2") return { starred2: { song: [0, 1, 2].map(so) } };
      if (m === "search3") return { searchResult3: { song: [0, 1, 2, 3].map(so), album: [al(1)], artist: [{ id: "r1", name: "Kino" }] } };
      return {};
    }
    // A chat with a few messages (menus, ticks, the call screen).
    if (cmd === "get_messages" && window.__shotChat && args && args.peerId === "bocchi") {
      const tx = (id, from, text, time) => ({ id, from, time, meta: null, kind: { type: "text", content: { text } } });
      return [tx("b1", "bocchi", "Привет! Как дела?", "21:40"), tx("b2", "apple", "Норм, смотри что сделал", "21:41"),
        tx("b3", "bocchi", "Круто выглядит", "21:42"), tx("b4", "apple", "Галочки теперь читаемые", "21:43")];
    }
    if (cmd === "list_chats" && window.__shotChat) return [{ id: "bocchi", name: "Bocchi", letter: "B", gradient: "linear-gradient(135deg,#FF6FA8,#7B5CFF)", preview: "Галочки теперь читаемые", preview_is_typing: false, preview_by_me: true, has_lock: true, time: "21:43", unread: 0, online: true, verified: false, channel: false, live: true }];
    if (cmd === "get_messages" && window.__shotTrack) return [{ id: "m1", from: "apple", time: "12:00", meta: null,
      kind: { type: "text", content: { text: '[track:v1]{"id":"s0","title":"The Whole Blue World","artist":"Ave Mujica","album":"Blue World","dur":260,"src":"server","nd":"t1"}' } } }];
    if (cmd === "init_app") return { has_identity: true, registered: true, username: "apple", session_fingerprint: "ab12 cd34", opk_available: 10, spk_rotates_in_days: 5, connected: true, server_url: "http://127.0.0.1:7777", uid: "A1B2C3D4" };
    if (cmd === "list_chats") return [{ id: "__saved__", name: "Saved Messages", letter: "☁", gradient: "linear-gradient(135deg,#7B5CFF,#00E5C7)", preview: "Note to self — only you see this", preview_is_typing: false, preview_by_me: true, has_lock: true, time: "", unread: 0, online: true, verified: true, channel: false, live: true }];
    // A bot of mine with a constructor spec (BotMaker.svelte).
    if (cmd === "list_bots") return [{ username: "shopbot", token: "aqbot_0000", display_name: "Shop", hint: "0000" }];
    if (cmd === "bot_spec") return { about: "Цены и запись", start: { text: "Привет! Я бот магазина.", buttons: [[{ text: "Цены", goto: "prices" }], [{ text: "Сайт", url: "https://example.com" }]] },
      commands: [{ command: "prices", description: "Цены", reply: { text: "Стрижка — 1000 ₽" } }], keywords: [{ words: "цена, стоимость", reply: { text: "Смотрите /prices" } }], fallback: { text: "Не понял — нажмите /start" } };
    if (cmd === "list_local_media") return { packs: [], gifs: [], stickers_dir: "", gifs_dir: "" };
    if (cmd.startsWith("plugin:event|listen")) return ++n;
    if (/^(get_messages|list_)/.test(cmd)) return [];
    return null;
  },
};`;

(async () => {
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 1500, height: 880 }, locale: 'ru-RU' });
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  const shot = (name) => p.screenshot({ path: path.join(out, name + '.jpg'), type: 'jpeg', quality: 72 });
  await p.addInitScript(mock(card));
  await p.goto('http://127.0.0.1:5199/');
  await p.waitForTimeout(2500);
  // First-start offers (passcode…): "Not now".
  for (let i = 0; i < 3; i++) {
    const later = p.getByText(/^(Не сейчас|Not now)$/).first();
    if (!(await later.count())) break;
    await later.click().catch(() => {}); await p.waitForTimeout(600);
  }
  await shot('1-main');
  // Bottom strip: the account card and the message bar should line up.
  console.log('boxes', JSON.stringify(await p.evaluate(() => Object.fromEntries(['.user-panel', '.composer', '.composer .input-wrap'].map((q) => {
    const r = document.querySelector(q)?.getBoundingClientRect(); return [q, r && [r.top, r.bottom, r.height]]; })))));
  const steps = [
    ['2-panel', async () => { await p.locator('.user-panel .who, .user-panel button').first().click(); }],
    ['3-view', async () => { await p.getByText(/^(Мой профиль|Edit profile)$/).first().click(); }],
    ['4-edit', async () => { await p.getByText(/^(Редактировать профиль|Edit my profile)$/).first().click(); }],
    ['5-edit-down', async () => { await p.locator('.ed-left').evaluate((e) => e.scrollTo(0, 9999)); }],
    ['6-pick', async () => { await p.locator('.ed-left').evaluate((e) => e.scrollTo(0, 0)); await p.locator('.es-cur').click(); }],
    ['7-date', async () => { await p.keyboard.press('Escape'); await p.locator('.bd-btn').click(); }],
  ];
  for (const [name, fn] of steps) {
    try { await fn(); await p.waitForTimeout(700); await shot(name); }
    catch (e) { errs.push(name + ': ' + e.message.split('\n')[0]); break; }
  }
  // The same main screen in the light theme: nothing may stay dark-on-dark.
  try {
    await p.keyboard.press('Escape'); await p.keyboard.press('Escape');
    await p.evaluate(() => { const s = JSON.parse(localStorage.getItem('aqua-settings') || '{}'); s.mode = 'light'; localStorage.setItem('aqua-settings', JSON.stringify(s)); });
    await p.reload(); await p.waitForTimeout(2500);
    for (let i = 0; i < 3; i++) { const l = p.getByText(/^(Не сейчас|Not now)$/).first(); if (!(await l.count())) break; await l.click().catch(() => {}); await p.waitForTimeout(500); }
    await shot('8-light');
  } catch (e) { errs.push('8-light: ' + e.message.split('\n')[0]); }
  // Navidrome: a track card in Saved Messages, then the music page from 📎.
  try {
    await p.evaluate(() => { const s = JSON.parse(localStorage.getItem('aqua-settings') || '{}'); s.mode = 'dark'; s.navidrome = true; localStorage.setItem('aqua-settings', JSON.stringify(s)); });
    await p.addInitScript(() => { window.__shotTrack = true; });
    await p.reload(); await p.waitForTimeout(2500);
    for (let i = 0; i < 3; i++) { const l = p.getByText(/^(Не сейчас|Not now)$/).first(); if (!(await l.count())) break; await l.click().catch(() => {}); await p.waitForTimeout(500); }
    await p.getByText(/^(Saved Messages|Избранное)$/).first().click(); await p.waitForTimeout(1200);
    await shot('9-track');
    // Shift+Enter must make a new line in the message box, not send.
    try {
      const box = p.locator('.composer [contenteditable="true"]').first();
      await box.click(); await p.keyboard.type('one'); await p.keyboard.press('Shift+Enter'); await p.keyboard.type('two');
      console.log('shiftEnter', JSON.stringify(await box.evaluate((e) => ({ html: e.innerHTML, text: e.innerText, h: e.getBoundingClientRect().height }))));
      await p.keyboard.press('Control+A'); await p.keyboard.press('Delete');
    } catch (e) { errs.push('shiftEnter: ' + e.message.split('\n')[0]); }
    // A pasted picture: the send sheet opens; Enter in its caption must send
    // (it used to close the sheet and send nothing).
    try {
      const box = p.locator('.composer [contenteditable="true"]').first();
      await box.click();
      await box.evaluate(async (el) => {
        const c = document.createElement('canvas'); c.width = 40; c.height = 30;
        const bl = await new Promise((r) => c.toBlob(r, 'image/png'));
        const dt = new DataTransfer(); dt.items.add(new File([bl], 'image.png', { type: 'image/png' }));
        el.dispatchEvent(new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true }));
      });
      await p.waitForTimeout(800);
      const open = await p.locator('.sd').count();
      await p.keyboard.type('caption'); await p.keyboard.press('Enter'); await p.waitForTimeout(1200);
      const cmds = await p.evaluate(() => window.__cmds.filter((c) => /^(attach_|read_user_image)/.test(c)));
      console.log('sendSheet', JSON.stringify({ open, closed: !(await p.locator('.sd').count()), cmds }));
      if (!cmds.some((c) => c.startsWith('attach_'))) errs.push('sendSheet: Enter sent nothing');
    } catch (e) { errs.push('sendSheet: ' + e.message.split('\n')[0]); }
    await p.locator('.attach-btn').first().click(); await p.waitForTimeout(600);
    await p.getByText(/^(Музыка|Music)$/).first().click(); await p.waitForTimeout(1500);
    await shot('10-music');
  } catch (e) { errs.push('music: ' + e.message.split('\n')[0]); }
  // Settings → About: the links must start at the left edge.
  try {
    await p.locator('.user-panel button[aria-label="Настройки"], .user-panel button[aria-label="Settings"]').first().click(); await p.waitForTimeout(900);
    await p.getByText(/^(Об Aquamarine|About Aquamarine)$/).first().click(); await p.waitForTimeout(800);
    await shot('11-about');
  } catch (e) { errs.push('about: ' + e.message.split('\n')[0]); }
  // Phone: the emoji panel docked, the composer must sit right on its top edge.
  try {
    const ph = await b.newPage({ viewport: { width: 412, height: 915 }, locale: 'ru-RU', userAgent: 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Mobile Safari/537.36' });
    ph.on('pageerror', (e) => errs.push('phone: ' + e.message));
    await ph.addInitScript(mock(card));
    await ph.goto('http://127.0.0.1:5199/'); await ph.waitForTimeout(2500);
    for (let i = 0; i < 3; i++) { const l = ph.getByText(/^(Не сейчас|Not now)$/).first(); if (!(await l.count())) break; await l.click().catch(() => {}); await ph.waitForTimeout(500); }
    await ph.screenshot({ path: path.join(out, '12a-phone-list.jpg'), type: 'jpeg', quality: 72 });
    await ph.getByText(/^(Saved Messages|Избранное)$/).first().click(); await ph.waitForTimeout(1000);
    await ph.screenshot({ path: path.join(out, '12b-phone-chat.jpg'), type: 'jpeg', quality: 72 });
    await ph.locator('[data-emoji-anchor]').first().click(); await ph.waitForTimeout(1200);
    console.log('dock', JSON.stringify(await ph.evaluate(() => {
      const c = document.querySelector('.main-pane .composer')?.getBoundingClientRect();
      const pnl = document.querySelector('.panel.docked')?.getBoundingClientRect();
      return { composerBottom: c && c.bottom, panelTop: pnl && pnl.top };
    })));
    await ph.screenshot({ path: path.join(out, '12-phone-picker.jpg'), type: 'jpeg', quality: 72 });
    // Full-screen windows on a phone must reach every edge (a global cap
    // used to stop them 16px short and shift them by the backdrop's 8px).
    await ph.keyboard.press('Escape'); await ph.evaluate(() => window.__aquaBack && window.__aquaBack()); await ph.waitForTimeout(600);
    await ph.evaluate(() => window.__aquaBack && window.__aquaBack()); await ph.waitForTimeout(600);
    await ph.locator('.drawer-trigger:visible').click();
    await ph.locator('.mobile-drawer').getByRole('button', { name: /^(Настройки|Settings)$/ }).click();
    await ph.waitForTimeout(900);
    const fit = await ph.evaluate(() => [...document.querySelectorAll('[role=dialog][aria-modal=true][data-phone-full]')].map((e) => {
      const r = e.getBoundingClientRect(); return { c: e.className.split(' ')[0], ok: r.left <= 0.5 && r.top <= 0.5 && Math.abs(r.right - innerWidth) <= 0.5 && Math.abs(r.bottom - innerHeight) <= 0.5, r: [r.left, r.top, r.right, r.bottom] }; }));
    console.log('phoneFull', JSON.stringify(fit));
    if (fit.some((x) => !x.ok)) errs.push('phone: a full-screen window does not fill the screen ' + JSON.stringify(fit));
  } catch (e) { errs.push('phone: ' + e.message.split('\n')[0]); }
  // Phone, a chat: the long-press menu (Telegram's three cards), the
  // selection ⋮ menu, the ticks, and the full-screen call.
  try {
    const ph = await b.newPage({ viewport: { width: 412, height: 915 }, locale: 'ru-RU', hasTouch: true, isMobile: true, deviceScaleFactor: 1,
      userAgent: 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Mobile Safari/537.36' });
    ph.on('pageerror', (e) => errs.push('phone2: ' + e.message));
    await ph.addInitScript(() => { window.__shotChat = true; });
    await ph.addInitScript(mock(card));
    await ph.goto('http://127.0.0.1:5199/'); await ph.waitForTimeout(2500);
    for (let i = 0; i < 3; i++) { const l = ph.getByText(/^(Не сейчас|Not now)$/).first(); if (!(await l.count())) break; await l.click({ force: true, timeout: 5000 }).catch(() => {}); await ph.waitForTimeout(500); }
    await ph.locator('text=Bocchi >> visible=true').first().tap({ force: true }); await ph.waitForTimeout(1200);
    await ph.screenshot({ path: path.join(out, '13a-phone-ticks.jpg'), type: 'jpeg', quality: 80 });
    await ph.locator('text=Круто выглядит >> visible=true').first().tap({ force: true }); await ph.waitForTimeout(900);
    await ph.screenshot({ path: path.join(out, '13b-phone-msg-menu.jpg'), type: 'jpeg', quality: 80 });
    const sel = ph.locator('.ctx-item').filter({ hasText: /Выбрать|Select/ }).last();
    if (await sel.count()) { await sel.click({ force: true }); await ph.waitForTimeout(500); }
    await ph.locator('.sel-more-wrap .sel-act').first().click({ force: true, timeout: 5000 }).catch(() => {}); await ph.waitForTimeout(600);
    await ph.screenshot({ path: path.join(out, '13c-phone-select-more.jpg'), type: 'jpeg', quality: 80 });
    await ph.evaluate(() => window.__aquaBack && window.__aquaBack()); await ph.waitForTimeout(300);
    await ph.keyboard.press('Escape'); await ph.waitForTimeout(400);
    await ph.locator('.call-btn').first().click({ force: true, timeout: 5000 }).catch(() => {}); await ph.waitForTimeout(500);
    const voice = ph.locator('[role=menuitem]').filter({ hasText: /Голос|Voice|Аудио|Audio|Позвонить|Call/ }).first();
    if (await voice.count()) await voice.click({ force: true, timeout: 5000 }).catch(() => {});
    await ph.waitForTimeout(1200);
    await ph.screenshot({ path: path.join(out, '13d-phone-call.jpg'), type: 'jpeg', quality: 80 });
    // Folded: a slim strip under the header, then hang up.
    await ph.evaluate(() => window.__aquaBack && window.__aquaBack()); await ph.waitForTimeout(600);
    await ph.screenshot({ path: path.join(out, '13d2-phone-call-strip.jpg'), type: 'jpeg', quality: 80 });
    await ph.locator('.mini .cb.hang').first().click({ force: true, timeout: 5000 }).catch(() => {}); await ph.waitForTimeout(1500);
    // Comments / thread: a screen of its own on a phone.
    await ph.locator('text=Круто выглядит >> visible=true').first().tap({ force: true }); await ph.waitForTimeout(900);
    await ph.locator('.ctx-item').filter({ hasText: /Ветка|Thread|Комментарии/ }).first().click({ force: true, timeout: 5000 }).catch(() => {});
    await ph.waitForTimeout(700);
    await ph.screenshot({ path: path.join(out, '13e-phone-thread.jpg'), type: 'jpeg', quality: 80 });
    // The folder editor: a screen of its own, cards not squeezed.
    for (let i = 0; i < 3; i++) { await ph.evaluate(() => window.__aquaBack && window.__aquaBack()); await ph.waitForTimeout(400); }
    await ph.locator('.folder-edit >> visible=true').first().tap({ force: true }); await ph.waitForTimeout(700);
    await ph.locator('.fm-add >> visible=true').first().tap({ force: true }); await ph.waitForTimeout(800);
    await ph.screenshot({ path: path.join(out, '13f-phone-folder.jpg'), type: 'jpeg', quality: 80 });
  } catch (e) { errs.push('phone2: ' + e.message.split('\n')[0]); }
  // Phone: the attach sheet opens low with the actions on top (Telegram);
  // a long text gets the "expand into an article" button.
  try {
    const ph = await b.newPage({ viewport: { width: 412, height: 915 }, locale: 'ru-RU', hasTouch: true, isMobile: true, deviceScaleFactor: 1,
      userAgent: 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Mobile Safari/537.36' });
    ph.on('pageerror', (e) => errs.push('phone3: ' + e.message));
    await ph.addInitScript(() => { window.__shotChat = true; });
    await ph.addInitScript(mock(card));
    await ph.goto('http://127.0.0.1:5199/'); await ph.waitForTimeout(2500);
    for (let i = 0; i < 3; i++) { const l = ph.getByText(/^(Не сейчас|Not now)$/).first(); if (!(await l.count())) break; await l.click({ force: true, timeout: 5000 }).catch(() => {}); await ph.waitForTimeout(500); }
    await ph.locator('text=Bocchi >> visible=true').first().tap({ force: true }); await ph.waitForTimeout(1200);
    await ph.locator('.attach-btn >> visible=true').first().click({ force: true, timeout: 5000 }); await ph.waitForTimeout(1200);
    console.log('attachSheet', JSON.stringify(await ph.evaluate(() => {
      const r = document.querySelector('.attach-pop.sheet')?.getBoundingClientRect();
      const d = document.querySelector('.ap-dock')?.getBoundingClientRect();
      return { sheet: r && [r.left, r.top, r.right, r.bottom], dock: d && [d.left, d.top, d.right, d.bottom], w: innerWidth };
    })));
    await ph.screenshot({ path: path.join(out, '14a-phone-attach-low.jpg'), type: 'jpeg', quality: 80 });
    await ph.evaluate(() => window.__aquaBack && window.__aquaBack()); await ph.waitForTimeout(700);
    const box = ph.locator('.composer [contenteditable] >> visible=true').first();
    await box.click({ force: true }).catch(() => {});
    await ph.keyboard.type('Первая строка'); await ph.keyboard.press('Shift+Enter'); await ph.keyboard.type('вторая'); await ph.keyboard.press('Shift+Enter'); await ph.keyboard.type('и третья');
    await ph.waitForTimeout(500);
    await ph.screenshot({ path: path.join(out, '14b-phone-expand.jpg'), type: 'jpeg', quality: 80 });
    // …and now the sheet with text typed: it used to shrink to a strip on the right.
    await ph.locator('.attach-btn >> visible=true').first().click({ force: true, timeout: 5000 }).catch(() => {}); await ph.waitForTimeout(1200);
    const wide = await ph.evaluate(() => { const r = document.querySelector('.attach-pop.sheet')?.getBoundingClientRect(); return r ? Math.round(r.width) : 0; });
    console.log('attachSheetWithText', wide);
    if (wide && wide < 400) errs.push('phone3: the attach sheet is ' + wide + 'px wide with text typed');
    await ph.screenshot({ path: path.join(out, '14c-phone-attach-text.jpg'), type: 'jpeg', quality: 80 });
  } catch (e) { errs.push('phone3: ' + e.message.split('\n')[0]); }
  // The bot constructor (desktop): Settings → Bots → the bot → Open the constructor.
  try {
    const pg = await b.newPage({ viewport: { width: 1300, height: 880 }, locale: 'ru-RU' });
    pg.on('pageerror', (e) => errs.push('botmaker: ' + e.message));
    await pg.addInitScript(mock(card));
    await pg.addInitScript(() => { const s = JSON.parse(localStorage.getItem('aqua-settings') || '{}'); s.advancedSettings = true; localStorage.setItem('aqua-settings', JSON.stringify(s)); });
    await pg.goto('http://127.0.0.1:5199/'); await pg.waitForTimeout(2500);
    for (let i = 0; i < 3; i++) { const l = pg.getByText(/^(Не сейчас|Not now)$/).first(); if (!(await l.count())) break; await l.click().catch(() => {}); await pg.waitForTimeout(500); }
    // Desktop: Settings is the gear of the user panel (the rail's last button is Contacts).
    await pg.locator('.user-panel button[aria-label="Настройки"], .user-panel button[aria-label="Settings"], button[aria-label="Настройки"] >> visible=true').first().click({ force: true, timeout: 5000 }); await pg.waitForTimeout(900);
    await pg.locator('.nav .nav-item').filter({ hasText: /(Боты|Bots)/ }).first().click({ force: true, timeout: 5000 }); await pg.waitForTimeout(900);
    await pg.locator('.bot-row').first().click({ timeout: 5000 }); await pg.waitForTimeout(600);
    await pg.getByText(/^(Открыть конструктор|Open the constructor)$/).first().click({ timeout: 5000 }); await pg.waitForTimeout(1200);
    await pg.screenshot({ path: path.join(out, '15-botmaker.jpg'), type: 'jpeg', quality: 76 });
  } catch (e) { errs.push('botmaker: ' + e.message.split('\n')[0]); }
  // Settings, every section top to bottom (desktop, then phone): "s-<n>-<id>-<part>".
  // Only with SHOTS_SETTINGS=1 (the log gets big).
  if (process.env.SHOTS_SETTINGS) {
    const tourOf = async (pg, tag) => {
      const sh = (n) => pg.screenshot({ path: path.join(out, n + '.jpg'), type: 'jpeg', quality: 62 });
      await pg.evaluate(() => { const s = JSON.parse(localStorage.getItem('aqua-settings') || '{}'); s.advancedSettings = true; s.mode = 'dark'; localStorage.setItem('aqua-settings', JSON.stringify(s)); });
      await pg.reload(); await pg.waitForTimeout(2500);
      for (let i = 0; i < 3; i++) { const l = pg.getByText(/^(Не сейчас|Not now)$/).first(); if (!(await l.count())) break; await l.click().catch(() => {}); await pg.waitForTimeout(400); }
      const openSettings = async () => {
        const btn = pg.locator('.user-panel button[aria-label="Настройки"], .user-panel button[aria-label="Settings"], button[aria-label="Настройки"] >> visible=true').first();
        await btn.click({ force: true, timeout: 5000 }); await pg.waitForTimeout(900);
      };
      await openSettings();
      const n = await pg.locator('.nav .nav-item:not(.adv-toggle)').count();
      for (let i = 0; i < n; i++) {
        try {
          let item = pg.locator('.nav .nav-item:not(.adv-toggle)').nth(i);
          if (!(await item.isVisible().catch(() => false))) { await pg.evaluate(() => window.__aquaBack && window.__aquaBack()); await pg.waitForTimeout(500); item = pg.locator('.nav .nav-item:not(.adv-toggle)').nth(i); }
          const label = ((await item.innerText()).split('\n')[0] || 'x').trim().replace(/[^\p{L}\p{N}]+/gu, '_').slice(0, 24);
          await item.click({ force: true, timeout: 5000 }); await pg.waitForTimeout(800);
          const c = pg.locator('.content >> visible=true').first();
          const total = await c.evaluate((e) => e.scrollHeight).catch(() => 0);
          const view = await c.evaluate((e) => e.clientHeight).catch(() => 1);
          for (let part = 0, y = 0; part < 5; part++, y += view - 40) {
            await c.evaluate((e, y) => e.scrollTo(0, y), y).catch(() => {});
            await pg.waitForTimeout(250);
            await sh(`s-${tag}-${String(i).padStart(2, '0')}-${label}-${part}`);
            if (y + view >= total) break;
          }
          if (tag === 'phone') { await pg.evaluate(() => window.__aquaBack && window.__aquaBack()); await pg.waitForTimeout(500); }
        } catch (e) { errs.push(`settings ${tag} ${i}: ` + e.message.split('\n')[0]); }
      }
    };
    try { await p.setViewportSize({ width: 1366, height: 820 }); await tourOf(p, 'pc'); } catch (e) { errs.push('settings pc: ' + e.message.split('\n')[0]); }
    try {
      const ph = await b.newPage({ viewport: { width: 412, height: 915 }, locale: 'ru-RU', hasTouch: true, isMobile: true, deviceScaleFactor: 1,
        userAgent: 'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Mobile Safari/537.36' });
      ph.on('pageerror', (e) => errs.push('phone: ' + e.message));
      await ph.addInitScript(mock(card));
      await ph.goto('http://127.0.0.1:5199/'); await ph.waitForTimeout(2500);
      await tourOf(ph, 'phone');
    } catch (e) { errs.push('settings phone: ' + e.message.split('\n')[0]); }
  }
  console.log(errs.join('\n') || 'no errors');
  for (const f of fs.readdirSync(out).filter((f) => f.endsWith('.jpg')).sort()) {
    console.log('=====SHOT ' + f);
    console.log(fs.readFileSync(path.join(out, f)).toString('base64'));
    console.log('=====END');
  }
  await b.close(); srv.close();
})();
