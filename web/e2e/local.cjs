const { chromium } = require('playwright');
const fs = require('fs');
const os = require('os');
const path = require('path');
const crypto = require('crypto');
const { execSync, spawn } = require('child_process');
const BIN = process.env.ORBIT_LOCAL_BIN;
const UI = process.env.ORBIT_LOCAL_UI || path.join(__dirname, '..', 'dist-local');
const SHOTS = process.env.ORBIT_E2E_SHOTS || '.';
const CONTAINER = process.env.ORBIT_E2E_CONTAINER || 'orbit-probe-test-debian13-1';
const key = fs.readFileSync(process.env.ORBIT_E2E_KEY, 'utf8');
const out = [];
let failed = 0;
const ok = (name, cond, extra = '') => {
  if (!cond) failed++;
  out.push(`${cond ? 'PASS' : 'FAIL'} ${name} ${extra}`);
};
const HOST = execSync(`docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' ${CONTAINER}`).toString().trim().split(/\s+/)[0];
const DATA = fs.mkdtempSync(path.join(os.tmpdir(), 'orbit-local-e2e-'));
const KEY = crypto.randomBytes(32).toString('base64');
const FILE = '/home/orbit/orbit-local.txt';
const FILE_TEXT = 'local orbit bytes\nsecond line\n';

function startCore(dataKey) {
  return new Promise((res, rej) => {
    const proc = spawn(BIN, [UI], { env: { ...process.env, ORBIT_LOCAL_DATA: DATA, ORBIT_LOCAL_KEY: dataKey }, stdio: ['pipe', 'pipe', 'pipe'] });
    let text = '';
    let err = '';
    proc.stdout.on('data', d => {
      text += d;
      const m = text.match(/^(http:\/\/127\.0\.0\.1:\d+)\/enter\?k=\S+$/m);
      if (m) res({ proc, url: m[0], origin: m[1] });
    });
    proc.stderr.on('data', d => (err += d));
    proc.on('exit', code => rej(Object.assign(new Error('core exited ' + code), { code, err })));
  });
}

const stopCore = core => new Promise(res => {
  if (core.proc.exitCode != null) return res();
  core.proc.on('exit', () => res());
  core.proc.stdin.end('\n');
});

const SHELL = () => {
  window.__orbitE2E = true;
  window.__shell = { save: [], copy: [], open: [], haptic: [] };
  window.OrbitShell = {
    save: (id, name) => window.__shell.save.push([id, name]),
    copy: text => window.__shell.copy.push(text),
    open: url => window.__shell.open.push(url),
    haptic: kind => window.__shell.haptic.push(kind),
  };
};

const HOSTED = ['#email', '#glang', '#p-notify', '#p-plan', '#out', '#cfplan', '#akeys', '#tl-watch', '[data-kind="monitor"]', '.afail', '#plback', '#gate'];
const hostedLeft = page => page.evaluate(sel => sel.filter(s => document.querySelector(s)), HOSTED);
const WORDS = ['mon.title', 'app.notify', 'app.signout', 'plan.title', 'app.account', 'mon.none', 'cv.plans'];
const hostedWords = page => page.evaluate(keys => {
  const text = document.body.innerText;
  return keys.filter(k => window.I18N.en[k] && text.includes(window.I18N.en[k]));
}, WORDS);
const shot = (page, name) => page.screenshot({ path: `${SHOTS}/${name}.png` });
const back = page => page.evaluate(() => window.OrbitPage.back());

(async () => {
  execSync(`docker exec -u orbit ${CONTAINER} sh -c "printf 'local orbit bytes\\nsecond line\\n' > ${FILE}"`);
  let core = await startCore(KEY);
  const browser = await chromium.launch();
  const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, deviceScaleFactor: 2, locale: 'en-US' });
  await ctx.addInitScript(SHELL);
  const page = await ctx.newPage();
  const asked = [];
  page.on('request', r => asked.push(r.url()));
  const errs = [];
  page.on('pageerror', e => errs.push(String(e)));
  page.on('console', m => { if (m.type() === 'error' && /Content Security Policy/.test(m.text())) errs.push(m.text()); });

  await page.goto(core.url);
  await page.waitForFunction(() => window.__orbit && __orbit.app.unlocked, null, { timeout: 15000 });
  await page.waitForTimeout(800);
  ok('enters through the printed address without a gate', page.url() === core.origin + '/app/' && !(await page.$('#email')), page.url());
  ok('/api/me says local and the keys come from the seed', await page.evaluate(async () => {
    const m = await (await fetch('/api/me')).json();
    return m.local === true && __orbit.app.me.local === true && __orbit.keys.userId === 'local' && !!__orbit.keys.vault && !!__orbit.keys.cache;
  }));
  ok('fresh start: an empty server list with the add button', await page.evaluate(() => __orbit.app.vault.servers.length === 0 && !!document.getElementById('add')));
  await shot(page, 'local-list-390');
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.waitForTimeout(500);
  await shot(page, 'local-list-desktop');
  await page.setViewportSize({ width: 390, height: 844 });
  await page.waitForTimeout(300);
  ok('top level: no hosted control', (await hostedLeft(page)).length === 0, JSON.stringify(await hostedLeft(page)));
  ok('OrbitPage.back() answers false at the top level', (await back(page)) === false);

  await page.click('#prefs');
  await page.waitForSelector('#p-exp');
  await page.waitForTimeout(400);
  const about = await page.textContent('#p-about');
  ok('Settings: no account, plan, sign-out or notification row', (await hostedLeft(page)).length === 0 && (await hostedWords(page)).length === 0, JSON.stringify([await hostedLeft(page), await hostedWords(page)]));
  ok('Settings keeps theme, accent, motion, language, backup and shows the version', await page.evaluate(() => ['p-theme', 'p-acc', 'p-motion', 'p-lang', 'p-exp', 'p-imp'].every(id => document.getElementById(id))) && /Version/.test(about) && /Linux/.test(about), about.replace(/\s+/g, ' '));
  await shot(page, 'local-settings-390');
  await page.focus('#p-int .wr');
  await page.keyboard.press('ArrowRight');
  await page.waitForTimeout(600);
  ok('the wheel ticks through the shell', await page.evaluate(() => window.__shell.haptic.includes('tick')), JSON.stringify(await page.evaluate(() => window.__shell.haptic)));
  ok('OrbitPage.back() closes the sheet', (await back(page)) === true && (await page.waitForFunction(() => !document.getElementById('sheet').classList.contains('open')).then(() => true, () => false)));

  await page.click('#add');
  await page.waitForSelector('#f-host');
  await page.fill('#f-name', 'local-box');
  await page.fill('#f-host', HOST);
  await page.fill('#f-user', 'orbit');
  await page.fill('#f-port', '22');
  await page.fill('#f-key', key);
  await page.click('#f-add');
  const went = await page.waitForFunction(() => {
    const s = __orbit.app.vault.servers[0];
    const D = s && __orbit.data.get(s.id);
    return s && __orbit.app.live[s.id] && __orbit.app.live[s.id].state === 'live' && D && D.snap && D.snap.cpu;
  }, null, { timeout: 30000 }).then(() => true, () => false);
  ok('a server at the container\'s private address connects', went, HOST);
  await page.waitForTimeout(2500);
  await page.evaluate(() => { __orbit.app.tab = 'servers'; });
  ok('live figures in the list', await page.waitForFunction(() => { const b = document.querySelector('.srv .figs4 b'); return b && /\d/.test(b.textContent); }, null, { timeout: 10000 }).then(() => true, () => false));
  await page.click('.srv');
  await page.waitForSelector('#back', { timeout: 10000 });
  await page.waitForSelector('#grid .dcell, #mgrid .vital', { state: 'attached' });
  await page.waitForTimeout(2500);
  ok('detail: live figures and no hosted control', (await hostedLeft(page)).length === 0 && (await hostedWords(page)).length === 0 && (await page.evaluate(() => !/undefined|NaN|\[object/.test(document.getElementById('dvv').innerText))), JSON.stringify(await hostedLeft(page)));
  await shot(page, 'local-detail-390');
  const histFrom = asked.length;
  await page.click('#range [data-r="1440"]');
  await page.waitForTimeout(800);
  await page.click('#range [data-r="60"]');
  await page.waitForTimeout(800);
  const histBars = await page.evaluate(() => document.querySelectorAll('.hist').length > 0 && !!__orbit.data.get(__orbit.app.view.id) && !__orbit.data.get(__orbit.app.view.id).far);
  await page.click('#range [data-r="0"]');
  ok('the 1 h and 24 h ranges ask for no stored history', histBars && asked.slice(histFrom).every(u => !/\/monitor\//.test(u)), JSON.stringify(asked.slice(histFrom).filter(u => /monitor/.test(u))));

  await page.click('#tools');
  await page.waitForSelector('#tlist [data-kind="ports"]');
  await page.waitForTimeout(500);
  ok('Tools: no monitoring-key entry', (await hostedLeft(page)).length === 0 && (await hostedWords(page)).length === 0, JSON.stringify(await page.evaluate(() => [...document.querySelectorAll('#tlist [data-kind]')].map(e => e.dataset.kind))));
  await page.click('#tlist [data-kind="ports"]');
  await page.waitForSelector('#mback');
  await page.waitForFunction(() => document.querySelectorAll('#dvv table tbody tr, #dvv .lrow').length > 0, null, { timeout: 15000 }).catch(() => {});
  ok('a tool view shows the ports', await page.evaluate(() => document.querySelectorAll('#dvv table tbody tr, #dvv .lrow').length > 0));
  ok('OrbitPage.back() leaves a view', (await back(page)) === true && (await page.waitForFunction(() => __orbit.app.view.name === 'detail').then(() => true, () => false)));
  await page.waitForTimeout(500);

  await page.click('#shell');
  await page.waitForSelector('#tbox .xterm', { timeout: 15000 });
  await page.waitForFunction(() => document.getElementById('tdot').classList.contains('ok'), null, { timeout: 15000 });
  await page.waitForTimeout(600);
  await page.keyboard.type('echo orbit-$((6*7))\n');
  ok('terminal: a typed command shows its output', await page.waitForFunction(() => [...document.querySelectorAll('.xterm-rows > div')].some(r => r.textContent.trim() === 'orbit-42'), null, { timeout: 10000 }).then(() => true, () => false));
  await shot(page, 'local-term-390');
  await page.evaluate(() => { window.__orbitTerm.selectAll(); document.getElementById('tcopy').click(); });
  await page.waitForTimeout(300);
  ok('copy goes to the shell when the clipboard refuses', await page.evaluate(() => window.__shell.copy.some(t => t.includes('orbit-42'))));
  await page.click('#tback');
  await page.waitForSelector('#files');
  await page.waitForTimeout(500);

  await page.click('#files');
  ok('file listing', await page.waitForFunction(() => [...document.querySelectorAll('#flist .frow td:first-child')].some(td => td.textContent.includes('orbit-local.txt')), null, { timeout: 15000 }).then(() => true, () => false));
  await page.click('#flist .frow:has-text("orbit-local.txt")');
  await page.waitForSelector('#fdl');
  await page.click('#fdl');
  await page.waitForFunction(() => window.__shell.save.length === 1, null, { timeout: 10000 }).catch(() => {});
  const fileSave = await page.evaluate(async () => {
    const [id, name] = window.__shell.save[0] || [];
    if (!id) return null;
    const a = await fetch('/api/local/blob/' + id);
    const first = await a.text();
    const b = await fetch('/api/local/blob/' + id);
    return { name, first, disp: a.headers.get('content-disposition'), again: b.status };
  });
  ok('a file download reaches OrbitShell.save; its bytes are fetched once and match', !!fileSave && fileSave.name === 'orbit-local.txt' && fileSave.first === FILE_TEXT && fileSave.again === 404 && /attachment/.test(fileSave.disp || ''), JSON.stringify(fileSave));
  await shot(page, 'local-files-390');
  await back(page);
  await page.waitForSelector('#files');
  await page.waitForTimeout(400);
  await back(page);
  await page.waitForSelector('#prefs', { state: 'visible' });
  await page.waitForTimeout(400);

  await page.click('#prefs');
  await page.waitForSelector('#p-exp');
  await page.click('#p-exp');
  await page.waitForFunction(() => window.__shell.save.length === 2, null, { timeout: 10000 }).catch(() => {});
  const backup = await page.evaluate(async () => {
    const [id, name] = window.__shell.save[1] || [];
    if (!id) return null;
    const v = await (await fetch('/api/vault')).json();
    const j = await (await fetch('/api/local/blob/' + id)).json();
    return { name, same: j.orbit === 1 && j.user === 'local' && j.vault === v.blob };
  });
  ok('the backup export goes through OrbitShell.save', !!backup && backup.name === 'orbit-backup.json' && backup.same, JSON.stringify(backup));
  await back(page);

  await page.evaluate(() => {
    const a = document.createElement('a');
    a.href = 'https://example.com/orbit-docs';
    a.target = '_blank';
    a.id = 'xlink';
    a.textContent = 'external';
    a.style.cssText = 'position:fixed;left:120px;top:300px;z-index:99;padding:8px;background:#fff';
    document.body.appendChild(a);
  });
  await page.click('#xlink');
  await page.waitForTimeout(300);
  ok('a link to another origin opens through OrbitShell.open', await page.evaluate(() => window.__shell.open.length === 1 && window.__shell.open[0] === 'https://example.com/orbit-docs') && ctx.pages().length === 1);
  await page.evaluate(() => document.getElementById('xlink').remove());

  await page.evaluate(() => { __orbit.app.view = { range: 0, id: null, name: 'list' }; __orbit.app.tab = 'alerts'; });
  await page.waitForSelector('#apage');
  ok('the alerts log stays', !!(await page.$('#apage')) && (await hostedLeft(page)).length === 0);
  await page.evaluate(() => { __orbit.app.tab = 'overview'; });

  await page.evaluate(() => { __orbit.app.view = { range: 0, id: __orbit.app.vault.servers[0].id, name: 'detail' }; });
  await page.waitForSelector('#back');
  await page.waitForTimeout(1500);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.waitForTimeout(1200);
  await shot(page, 'local-detail-desktop');
  await page.click('#shell');
  await page.waitForSelector('#tbox .xterm', { timeout: 15000 });
  await page.waitForFunction(() => document.getElementById('tdot').classList.contains('ok'), null, { timeout: 15000 });
  await page.waitForTimeout(500);
  await page.keyboard.type('echo desk-$((6*7))\n');
  await page.waitForFunction(() => [...document.querySelectorAll('.xterm-rows > div')].some(r => r.textContent.trim() === 'desk-42'), null, { timeout: 10000 }).catch(() => {});
  await shot(page, 'local-term-desktop');
  await page.click('#tback');
  await page.waitForSelector('#files');
  await page.click('#back');
  await page.waitForSelector('#prefs', { state: 'visible' });
  await page.click('#prefs');
  await page.waitForSelector('#p-exp');
  await page.waitForTimeout(500);
  await shot(page, 'local-settings-desktop');
  ok('desktop: no hosted control', (await hostedLeft(page)).length === 0 && (await hostedWords(page)).length === 0);
  await back(page);
  await page.evaluate(() => { __orbit.app.view = { range: 0, id: null, name: 'list' }; });
  await page.waitForTimeout(400);

  await page.setViewportSize({ width: 390, height: 844 });
  await page.addStyleTag({ content: ':root { --sat: 47px; --sab: 34px; --sal: 0px; --sar: 0px; }' });
  await page.waitForTimeout(500);
  const sa = {};
  sa.list = await page.evaluate(() => ({ mark: document.querySelector('#ovv .wordmark').getBoundingClientRect().top, tab: document.getElementById('tab').getBoundingClientRect().bottom, globe: Math.round(document.querySelector('.gwrap').getBoundingClientRect().height), card: Math.round(document.querySelector('#left .card, #left section').getBoundingClientRect().top) }));
  await shot(page, 'local-insets-list-390');
  await page.click('#prefs');
  await page.waitForSelector('#p-exp');
  await page.waitForTimeout(500);
  sa.sheet = await page.evaluate(() => { const p = document.getElementById('panel'); return { pad: parseFloat(getComputedStyle(p).paddingBottom), top: p.getBoundingClientRect().top }; });
  await back(page);
  await page.waitForTimeout(400);
  await page.evaluate(() => { __orbit.app.view = { range: 0, id: __orbit.app.vault.servers[0].id, name: 'detail' }; });
  await page.waitForSelector('#back');
  await page.waitForTimeout(800);
  sa.detail = await page.evaluate(() => document.getElementById('back').getBoundingClientRect().top);
  await page.evaluate(() => scrollTo(0, 600));
  await page.waitForTimeout(400);
  sa.stuck = await page.evaluate(() => document.getElementById('back').getBoundingClientRect().top);
  await shot(page, 'local-insets-detail-390');
  await page.evaluate(() => scrollTo(0, 0));
  await page.click('#shell');
  await page.waitForSelector('#tbox .xterm', { timeout: 15000 });
  await page.waitForTimeout(800);
  sa.term = await page.evaluate(() => ({ back: document.getElementById('tback').getBoundingClientRect().top, box: document.getElementById('tbox').getBoundingClientRect().bottom, wrap: parseFloat(getComputedStyle(document.getElementById('twrap')).paddingBottom) }));
  await shot(page, 'local-insets-term-390');
  ok('safe areas: top bar, tab bar, sheet, detail header and terminal keep clear of simulated insets',
    sa.list.mark >= 47 && sa.list.tab <= 844 - 34 && sa.list.globe <= 320 && sa.list.card < 620 && sa.sheet.pad >= 34 + 28 && sa.detail >= 47 && sa.stuck >= 47 && sa.term.back >= 47 && sa.term.box <= 844 - 34 && sa.term.wrap >= 34,
    JSON.stringify(sa));
  await page.click('#tback');
  await page.waitForSelector('#files');

  const before = await page.evaluate(() => __orbit.app.vault.servers.map(s => s.name));
  await page.close();
  await stopCore(core);
  core = await startCore(KEY);
  const page2 = await ctx.newPage();
  page2.on('request', r => asked.push(r.url()));
  page2.on('pageerror', e => errs.push(String(e)));
  await page2.goto(core.url);
  await page2.waitForFunction(() => window.__orbit && __orbit.app.unlocked, null, { timeout: 15000 });
  await page2.waitForTimeout(600);
  const after = await page2.evaluate(() => __orbit.app.vault.servers.map(s => s.name));
  ok('after a restart with the same data directory and key the servers are still there', JSON.stringify(before) === JSON.stringify(after) && after.length === 1, JSON.stringify(after));
  await page2.close();
  await stopCore(core);
  const refused = await startCore(crypto.randomBytes(32).toString('base64')).then(c => stopCore(c).then(() => null), e => e);
  ok('with another key the core refuses to start', !!refused && refused.code !== 0 && /cannot be read with this data key/.test(refused.err || ''), refused ? String(refused.code) : 'started');

  const foreign = asked.filter(u => !u.startsWith(core.origin.replace(/:\d+$/, ':')) && !/^(data|blob):/.test(u));
  const ports = new Set(asked.filter(u => /^http:\/\/127\.0\.0\.1:/.test(u)).map(u => new URL(u).host));
  ok('every request went to the core\'s own origin', foreign.length === 0 && asked.length > 20, `${asked.length} requests, ${ports.size} origins (one per start); foreign: ${foreign.slice(0, 5).join(' ')}`);
  ok('no page errors', errs.length === 0, errs.slice(0, 3).join(' | '));
  await browser.close();
})()
  .catch(e => {
    failed++;
    out.push('FAIL crashed ' + (e && e.stack ? e.stack : e));
  })
  .finally(() => {
    try {
      execSync(`docker exec -u orbit ${CONTAINER} rm -f ${FILE}`);
    } catch (e) {}
    fs.rmSync(DATA, { recursive: true, force: true });
    console.log(out.join('\n'));
    process.exit(failed ? 1 : 0);
  });
