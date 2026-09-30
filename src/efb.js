// Electronic flight bag: a tablet that slides up on B, with the flight plan, a moving map, the airport
// diagram and the radio log. It is plain DOM over the 3-D view and never takes keyboard focus, so the
// flight controls keep working while it's open.
import { SITES } from './sites.js';
import { toWorld } from './layout.js';
import { bearing } from './plan.js';

const FT = 3.281, NM = 1852, D2R = Math.PI / 180;
const TABS = [['plan', 'Plan'], ['map', 'Map'], ['apt', 'Airport'], ['atc', 'ATC']];
const RANGES = [3, 6, 12, 25, 50];                       // map radius, NM
const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const pad = (n, k = 2) => String(n).padStart(k, '0');
const clock = t => `${pad(Math.floor(t / 60))}:${pad(Math.floor(t % 60))}`;
const ete = (m, v) => v > 20 ? clock(m / v) : '--:--';

// Radio frequencies and ATIS letter, fixed per field
export const freqs = s => {
  const i = SITES.indexOf(s);
  return s.kind === 'carrier' ? { twr: ['Paddles', '305.40'], gnd: ['Deck', '264.10'] }
    : { twr: ['Tower', (118.1 + i * 0.35).toFixed(3)], gnd: ['Ground', (121.7 + i * 0.25).toFixed(3)] };
};

export function createEfb({ coastZ, drawPlan, onDest, onContact }) {
  const el = document.createElement('div');
  el.id = 'efb'; el.className = 'efb'; el.setAttribute('aria-hidden', 'true');
  el.innerHTML = `
    <div class="efb-screen">
      <div class="efb-bar"><span class="efb-time num"></span><nav class="efb-tabs">${TABS.map(([k, n]) => `<button type="button" data-tab="${k}">${n}</button>`).join('')}</nav><span class="efb-close">B to close</span></div>
      <section data-page="plan">
        <div class="efb-row"><span class="efb-k">Route</span><b class="efb-route"></b></div>
        <div class="efb-row efb-dest"><span class="efb-k">Destination</span>${SITES.map(s => `<button type="button" class="chip-btn" data-dest="${s.id}">${s.code}</button>`).join('')}</div>
        <table class="efb-legs"><thead><tr><th>Wpt</th><th>Brg</th><th>Dist</th><th>Alt</th><th>ETE</th></tr></thead><tbody></tbody></table>
        <div class="efb-sum"></div>
      </section>
      <section data-page="map"><canvas width="1040" height="560"></canvas>
        <div class="efb-zoom"><button type="button" data-zoom="-1">−</button><span class="num"></span><button type="button" data-zoom="1">+</button></div></section>
      <section data-page="apt"><div class="efb-apt"><canvas width="360" height="220"></canvas><div class="efb-apt-info"></div></div></section>
      <section data-page="atc">
        <div class="efb-atc-head"></div>
        <div class="efb-log" aria-live="off"></div>
        <div class="efb-row"><button type="button" class="efb-contact">Contact <kbd>T</kbd></button><span class="efb-atc-state"></span></div>
      </section>
    </div>`;
  document.body.appendChild(el);
  const $ = s => el.querySelector(s);
  // buttons act on pointer-down and never keep focus (Space is the wheel brakes)
  el.addEventListener('mousedown', e => e.preventDefault());
  let open = false, tab = 'plan', range = 1, last = 0, lastMap = 0, st = null, aptFor = null;
  const log = [];

  el.addEventListener('click', e => {
    const b = e.target.closest('button'); if (!b) return;
    if (b.dataset.tab) setTab(b.dataset.tab);
    else if (b.dataset.dest) onDest(SITES.find(s => s.id === b.dataset.dest));
    else if (b.dataset.zoom) { range = Math.max(0, Math.min(RANGES.length - 1, range - +b.dataset.zoom)); lastMap = 0; }
    else if (b.classList.contains('efb-contact')) onContact();
    last = 0;
  });
  function setTab(k) {
    tab = k;
    el.querySelectorAll('[data-tab]').forEach(b => b.classList.toggle('on', b.dataset.tab === k));
    el.querySelectorAll('[data-page]').forEach(p => p.classList.toggle('on', p.dataset.page === k));
    last = lastMap = 0; aptFor = null;
    if (k === 'atc') renderLog();
  }
  setTab('plan');

  /* ---------- pages ---------- */
  function renderPlan() {
    const { plan, S } = st, v = S.speed;
    $('.efb-route').textContent = plan ? `${plan.origin.code} → ${plan.wps.map(w => w.id).join(' → ')}` : '—';
    el.querySelectorAll('[data-dest]').forEach(b => b.classList.toggle('on', plan && b.dataset.dest === plan.dest.id));
    if (!plan) { $('.efb-legs tbody').innerHTML = ''; return; }
    let px = S.x, pz = S.z, total = 0, rows = '';
    plan.wps.forEach((w, i) => {
      const done = i < plan.active, act = i === plan.active;
      const d = done ? 0 : Math.hypot(w.x - px, w.z - pz), brg = done ? '' : pad(Math.round(bearing(px, pz, w.x, w.z)) % 360 || 360, 3) + '°';
      if (!done) { total += d; px = w.x; pz = w.z; }
      rows += `<tr class="${done ? 'done' : act ? 'act' : ''}"><td><b>${esc(w.id)}</b><small>${esc(w.name)}</small></td><td class="num">${brg}</td>`
        + `<td class="num">${done ? '✓' : (d / NM).toFixed(1)}</td><td class="num">${w.alt.toLocaleString('en-US')}</td><td class="num">${done ? '' : ete(total, v)}</td></tr>`;
    });
    $('.efb-legs tbody').innerHTML = rows;
    const w = plan.wps[plan.active];
    $('.efb-sum').innerHTML = w
      ? `Next <b>${esc(w.id)}</b> at ${w.alt.toLocaleString('en-US')} ft · ${(total / NM).toFixed(1)} NM to go · ETA ${ete(total, v)} · Fuel ${st.fuel.toFixed(1)}k lb`
      : 'Arrived.';
  }
  function renderApt() {
    const s = st.plan ? st.plan.dest : st.near;
    if (aptFor === s) return;
    aptFor = s;
    drawPlan($('.efb-apt canvas'), s);
    const f = freqs(s);
    let html = `<h3>${esc(s.name)} <span class="num">${s.code}</span></h3><p class="efb-dim">${esc(s.blurb)}</p>`;
    if (s.kind === 'carrier') html += `<p>Angled deck, 4 arresting wires. Glide slope 3.5°. Hook down, fly the ball, aim for the 3-wire.</p>`;
    else {
      html += '<table class="efb-rw"><thead><tr><th>Runway</th><th>Length</th><th>Width</th><th>Hdg</th></tr></thead><tbody>'
        + s.rws.map(r => `<tr><td><b>${r.name}</b></td><td class="num">${Math.round(r.len * FT).toLocaleString('en-US')} ft</td><td class="num">${Math.round(r.w * FT)} ft</td>`
        + `<td class="num">${pad(Math.round(s.hdg) % 360 || 360, 3)}° / ${pad(Math.round(s.hdg + 180) % 360 || 360, 3)}°</td></tr>`).join('') + '</tbody></table>';
      if (s.stands) html += `<p>Stands ${s.stands.map(t => t.id).join(', ')} · Elevation 0 ft</p>`;
    }
    html += `<p class="num">${f.twr[0]} ${f.twr[1]} · ${f.gnd[0]} ${f.gnd[1]}</p>`;
    $('.efb-apt-info').innerHTML = html;
  }
  function renderAtc() {
    const s = st.near, f = freqs(s), S = st.S;
    const atis = String.fromCharCode(65 + (SITES.indexOf(s) * 7 + Math.floor(st.time / 600)) % 26);
    const rwy = s.kind === 'carrier' ? `recovery heading ${pad(s.hdg, 3)}°` : `landing and departing runway ${st.depName || s.rws[0].ends[0].name}`;
    $('.efb-atc-head').innerHTML = `<div><b>${esc(s.name)}</b> <span class="num">${f.twr[0]} ${f.twr[1]} · ${f.gnd[0]} ${f.gnd[1]}</span></div>`
      + `<div class="efb-dim">Information ${atis}: wind calm, visibility 10 km, few clouds 5000 ft, temperature 18, altimeter 29.92, ${rwy}.</div>`;
    const state = { none: 'No clearance. Contact for taxi.', taxiOut: `Taxi to runway ${st.depName}, hold short.`, cleared: `Cleared for take-off, runway ${st.depName}.`,
      airborne: 'Airborne. Contact when inbound.', taxiIn: 'Taxi to your stand.', parked: 'Parked.', cat: 'On the catapult.', deck: 'On deck. Contact for the cat.' }[S.atc] || '';
    $('.efb-atc-state').textContent = state;
  }
  function renderLog() {
    $('.efb-log').innerHTML = log.map(m => `<div class="${m.me ? 'me' : ''}"><span class="num">${m.t}</span><b>${esc(m.from)}</b> ${esc(m.msg)}</div>`).join('');
    $('.efb-log').scrollTop = 1e6;
  }

  /* ---------- north-up moving map ---------- */
  function renderMap() {
    const cv = $('[data-page="map"] canvas'), dpr = Math.min(devicePixelRatio || 1, 2);
    // match the canvas to its on-screen size; drawing units are 4/3 of a CSS pixel, so labels stay legible on any screen
    const cw = Math.round(cv.clientWidth * dpr), ch = Math.round(cv.clientHeight * dpr);
    if (cw && (cv.width !== cw || cv.height !== ch)) { cv.width = cw; cv.height = ch; }
    const g = cv.getContext('2d'), k = dpr * 0.75;
    g.setTransform(k, 0, 0, k, 0, 0);
    const W = cv.width / k, H = cv.height / k, S = st.S;
    const R = RANGES[range] * NM, sc = Math.min(W, H) / 2 / R, cx = W / 2, cy = H / 2;
    const P = (x, z) => [cx + (x - S.x) * sc, cy + (z - S.z) * sc];
    g.fillStyle = '#23402e'; g.fillRect(0, 0, W, H);
    // sea
    g.fillStyle = '#1b3b55'; g.beginPath();
    const x0 = S.x - W / 2 / sc - 200, x1 = S.x + W / 2 / sc + 200, step = (x1 - x0) / 80;
    for (let x = x0; x <= x1; x += step) { const [px, py] = P(x, coastZ(x) - 250); x === x0 ? g.moveTo(px, py) : g.lineTo(px, py); }
    g.lineTo(W + 10, H + 10); g.lineTo(-10, H + 10); g.closePath(); g.fill();
    // range rings
    g.strokeStyle = 'rgba(143,211,255,.22)'; g.lineWidth = 1.5; g.font = '600 20px "Barlow Condensed", sans-serif'; g.fillStyle = 'rgba(143,211,255,.6)';
    [0.5, 1].forEach(f => { g.beginPath(); g.arc(cx, cy, R * f * sc, 0, 7); g.stroke(); g.fillText(`${RANGES[range] * f} NM`, cx + 6, cy - R * f * sc + 20); });
    // fields and the ship
    for (const s of SITES) {
      const [sx, sy] = P(s.x, s.z);
      if (sx < -200 || sy < -200 || sx > W + 200 || sy > H + 200) continue;
      g.fillStyle = '#e8e6dc';
      if (s.kind === 'carrier') {
        g.beginPath(); s.deck.forEach(([lx, lz], i) => { const [px, py] = P(...toWorld(s, lx, lz)); i ? g.lineTo(px, py) : g.moveTo(px, py); }); g.closePath(); g.fill();
        if (sc * 300 < 6) { g.beginPath(); g.arc(sx, sy, 4, 0, 7); g.fill(); }
      } else s.rws.forEach(r => {
        const c = [[r.rect.x0, r.rect.z0], [r.rect.x1, r.rect.z0], [r.rect.x1, r.rect.z1], [r.rect.x0, r.rect.z1]].map(([lx, lz]) => P(...toWorld(s, lx, lz)));
        g.strokeStyle = '#e8e6dc'; g.lineWidth = Math.max(3, r.w * sc); g.beginPath();
        g.moveTo((c[0][0] + c[1][0]) / 2, (c[0][1] + c[1][1]) / 2); g.lineTo((c[2][0] + c[3][0]) / 2, (c[2][1] + c[3][1]) / 2); g.stroke();
      });
      g.fillStyle = '#ffffff'; g.font = '600 22px "Barlow Condensed", sans-serif'; g.fillText(s.code, sx + 14, sy - 12);
    }
    // the route: flown legs dim, the active leg bright, from the jet onward
    const plan = st.plan;
    if (plan) {
      const pts = plan.wps.map(w => P(w.x, w.z));
      g.lineWidth = 3; g.setLineDash([]);
      for (let i = 0; i < pts.length; i++) {
        const a = i === plan.active ? P(S.x, S.z) : i === 0 ? null : pts[i - 1];
        if (!a || i < plan.active) continue;
        g.strokeStyle = i === plan.active ? '#ff5ad2' : 'rgba(255,90,210,.65)';
        g.beginPath(); g.moveTo(...a); g.lineTo(...pts[i]); g.stroke();
      }
      plan.wps.forEach((w, i) => {
        const [px, py] = pts[i], done = i < plan.active;
        g.fillStyle = done ? 'rgba(255,255,255,.35)' : i === plan.active ? '#ff5ad2' : '#ffffff';
        g.beginPath(); g.moveTo(px, py - 8); g.lineTo(px + 8, py); g.lineTo(px, py + 8); g.lineTo(px - 8, py); g.closePath(); g.fill();
        g.font = '600 20px "Barlow Condensed", sans-serif'; g.fillText(`${w.id} ${w.alt.toLocaleString('en-US')}`, px + 12, py + 18);
      });
    }
    // taxi route on the ground
    if (st.taxi && st.taxi.length) {
      g.strokeStyle = '#3cff7a'; g.lineWidth = 3; g.setLineDash([8, 6]); g.beginPath();
      st.taxi.forEach(([x, z], i) => { const [px, py] = P(x, z); i ? g.lineTo(px, py) : g.moveTo(px, py); }); g.stroke(); g.setLineDash([]);
    }
    // the jet
    const hdg = -S.yaw;
    g.save(); g.translate(cx, cy); g.rotate(hdg);
    g.fillStyle = '#ffb547'; g.beginPath(); g.moveTo(0, -16); g.lineTo(11, 12); g.lineTo(0, 6); g.lineTo(-11, 12); g.closePath(); g.fill();
    g.restore();
    g.fillStyle = 'rgba(8,20,32,.75)'; g.fillRect(0, 0, W, 34);
    g.fillStyle = '#e8e6dc'; g.font = '600 22px "Barlow Condensed", sans-serif';
    g.fillText(`GS ${Math.round(S.speed * 1.944)} KT   ALT ${Math.round(S.alt * FT).toLocaleString('en-US')} FT   HDG ${pad(Math.round(((hdg / D2R) % 360 + 360) % 360) || 360, 3)}°`, 12, 25);
    g.fillText('N ↑', W - 46, 25);
    $('.efb-zoom span').textContent = `${RANGES[range]} NM`;
  }

  return {
    get open() { return open; },
    toggle() {
      open = !open; el.classList.toggle('show', open); el.setAttribute('aria-hidden', String(!open));
      document.body.classList.toggle('efb-open', open);
      last = lastMap = 0; aptFor = null; if (open) renderLog();
    },
    close() { if (open) this.toggle(); },
    log(from, msg, time, me = false) {
      log.push({ from, msg, t: clock(time), me }); if (log.length > 60) log.shift();
      if (open && tab === 'atc') renderLog();
    },
    clearLog() { log.length = 0; },
    /** Called every frame with { S, plan, near, fuel, time, depName, taxi }. Redraws a few times a second. */
    update(dt, state) {
      if (!open) return;
      st = state;
      $('.efb-time').textContent = `T+${clock(state.time)}`;
      last -= dt; lastMap -= dt;
      if (tab === 'map' && lastMap <= 0) { lastMap = 0.1; renderMap(); }
      if (last > 0) return;
      last = 0.25;
      if (tab === 'plan') renderPlan();
      else if (tab === 'apt') renderApt();
      else if (tab === 'atc') renderAtc();
    },
  };
}
