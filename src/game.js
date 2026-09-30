import * as THREE from 'three';
import { toggleFullscreen } from './desktop.js';
import { SITES, DECK_H, WATER_Y } from './sites.js';
import { buildJet } from './jet.js';
import { setupEnvironment, SUN_DIR } from './environment.js';
import { createHud } from './hud.js';
import { buildCockpit, EYE } from './cockpit.js';
import { createEfb } from './efb.js';
import { buildPlan, departureFix, sequence } from './plan.js';
import { routeTo, departure, standNear, hasStands } from './taxi.js';
import { G, ALPHA_STALL, FLAP_NAMES, rotateSpeed, stepSystems, stepAir, stepGround, toAir, toGround, setAttitude, thrustAcc } from './flight.js';
import {
  GEAR, RUNWAY_ENDS, PAVED_TYPES, buildWorld, surfaceAt, terrainHeight, obstacleAt, deckLanding, coastZ,
  toWorld, toLocal, endFrame, updateLandingAids, updateWorld, showRoute,
} from './world.js';

const D2R = Math.PI / 180;
const TAKEOFF_ALT = 91;
const CAT_ACCEL = 18, TRAP_DECEL = 24, WORLD_LIMIT = 12000;
const $ = id => document.getElementById(id);
const clamp = (v, a, b) => Math.max(a, Math.min(b, v));

/* ---------- renderer & scene ---------- */
const renderer = new THREE.WebGLRenderer({ canvas: $('gl'), antialias: true, powerPreference: 'high-performance' });
const MAX_RATIO = Math.min(devicePixelRatio || 1, 1.5);
renderer.setPixelRatio(MAX_RATIO);
renderer.shadowMap.enabled = true;
renderer.shadowMap.type = THREE.PCFSoftShadowMap;
renderer.physicallyCorrectLights = false;
const scene = new THREE.Scene();
const camera = new THREE.PerspectiveCamera(60, 1, 0.3, 30000);
const env = setupEnvironment(scene, renderer);
const hud = createHud($('hudc'));
// The cockpit is a scene of its own, drawn after the world over a cleared depth buffer with a 2 cm near plane.
const pitScene = new THREE.Scene(), pitCam = new THREE.PerspectiveCamera(60, 1, 0.02, 20);
const cockpit = buildCockpit(pitScene);
pitScene.environment = scene.environment; cockpit.setSun(SUN_DIR);
renderer.autoClear = false;
const efb = createEfb({ coastZ, drawPlan, onDest: setDest, onContact: () => { if (running && live()) towerCall(); } });

const jet = buildJet();
buildWorld(scene, renderer, jet);
const { plane } = jet;
scene.add(plane);

/* ---------- game state ---------- */
const S = {};
let running = false, camMode = 0, camInit = true, muted = false;
let sel = { site: SITES[0], start: 'parking' };

function reset() {
  const site = sel.site, st = site.starts[sel.start] || Object.values(site.starts)[0];
  const [x, z] = toWorld(site, st.x, st.z);
  const h = site.kind === 'carrier' ? DECK_H : 0;
  Object.assign(S, { x, z, alt: h, yaw: site.yaw + st.yaw, pitch: 0, roll: 0, speed: 0, throttle: 0, vs: 0,
    q: new THREE.Quaternion(), v: new THREE.Vector3(), w: new THREE.Vector3(), elev: 0, ail: 0, rud: 0, alpha: 0, beta: 0, gload: 1,
    onGround: true, phase: 'ground', tookOff: false, td: null, trap: 0, time: 0,
    gear: true, gearPos: 1, hook: false, hookPos: 0, notice: '', noticeT: 0,
    flapSel: 1, tef: 30, lef: 12, flapSched: false,      // take-off flaps: HALF
    atc: 'none', cleared: false, dep: null, stand: null, route: null, routeSite: null, incursion: false, landings: 0, fuel: 10.8, plan: null,
    site, start: st, cat: st.cat !== undefined ? { ...site.cats[st.cat], state: 'ready', t: 0 } : null });
  setAttitude(S, S.yaw, 0, 0);
  S.surf = surfaceAt(x, z);
  setRoute(null);
  if (site.kind === 'carrier') S.atc = 'cat';
  else if (st.route) taxiOut(site, false);
  else { S.dep = departure(site); S.atc = 'cleared'; S.cleared = true; }
  newPlan(site);
  camInit = true;
}

/* ---------- flight plan: built on departure, flown by the HUD and map, edited on the EFB ---------- */
let planDest = null;                                               // null: back to where we started
function newPlan(origin) {
  const depEnd = origin.kind === 'carrier' ? null : (S.dep && S.dep.site === origin ? S.dep.end : departure(origin).end);
  S.plan = buildPlan({ origin, dest: planDest || origin, dep: departureFix(origin, depEnd), x: S.x, z: S.z });
}
function setDest(site) {
  planDest = site;
  if (S.onGround) newPlan(S.site);
  else S.plan = buildPlan({ origin: S.plan ? S.plan.origin : S.site, dest: site, x: S.x, z: S.z });   // airborne: straight to the approach
  notice(`Flight plan: ${S.plan.origin.code} to ${site.name}`);
}

const keys = new Set();
const k = (...c) => c.some(x => keys.has(x));
const live = () => S.phase !== 'crashed' && S.phase !== 'done';
function notice(msg) { S.notice = msg; S.noticeT = 2.5; }
/* ---------- keyboard stick: taps give small inputs, holding ramps to full; sensitivity scales both ---------- */
const settings = (() => { try { return { sens: 1, ...JSON.parse(localStorage.getItem('circuit-settings') || '{}') }; } catch (e) { return { sens: 1 }; } })();
function setSens(v, announce) {
  settings.sens = Math.round(clamp(v, 0.3, 2) * 20) / 20;
  try { localStorage.setItem('circuit-settings', JSON.stringify(settings)); } catch (e) {}
  const pct = Math.round(settings.sens * 100);
  if ($('sens')) { $('sens').value = pct; $('sensVal').textContent = pct + '%'; }
  if ($('sensTxt')) $('sensTxt').textContent = `Stick ${pct}%`;
  if (announce && S.q) notice(`Control sensitivity ${pct}%`);
}
const held = { pitch: 0, roll: 0, yaw: 0 }, heldSign = { pitch: 0, roll: 0, yaw: 0 };
// Stick convention: ↑/W pushes the nose down, ↓/S pulls it up.
function readInput(dt) {
  const raw = {
    pitch: (k('ArrowDown', 'KeyS') ? 1 : 0) - (k('ArrowUp', 'KeyW') ? 1 : 0),
    roll: (k('ArrowRight', 'KeyD') ? 1 : 0) - (k('ArrowLeft', 'KeyA') ? 1 : 0),
    yaw: (k('KeyX') ? 1 : 0) - (k('KeyZ') ? 1 : 0),
  };
  const fine = k('AltLeft', 'AltRight') ? 0.4 : 1, ramp = 0.55 / settings.sens, out = {};
  for (const a of ['pitch', 'roll', 'yaw']) {
    if (raw[a] !== heldSign[a]) { held[a] = 0; heldSign[a] = raw[a]; }
    if (raw[a]) held[a] += dt;
    out[a] = raw[a] * Math.min(1, 0.3 + held[a] / ramp) * settings.sens * fine;
  }
  out.throttle = (k('KeyE', 'ShiftLeft', 'ShiftRight') ? 1 : 0) - (k('KeyQ') ? 1 : 0);
  return out;
}

/* ---------- tower, taxi routes and parking ---------- */
const CALLSIGN = 'Circuit 1';
const me = msg => efb.log(CALLSIGN, msg, S.time, true);          // our side of the conversation, for the EFB log
function radio(from, msg) {
  efb.log(from, msg, S.time);
  const box = $('radio'), line = document.createElement('div');
  line.innerHTML = '<b></b> <span></span>';
  line.querySelector('b').textContent = from + ':'; line.querySelector('span').textContent = msg;
  box.prepend(line);
  while (box.children.length > 3) box.lastChild.remove();
  setTimeout(() => line.classList.add('old'), 9000);
  setTimeout(() => line.remove(), 14000);
}
function setRoute(site, pts) {
  S.route = site ? pts : null; S.routeSite = site || null;
  showRoute(site || SITES[0], site ? pts : null);
}
function taxiOut(site, announce = true) {
  const dep = departure(site), [lx, lz] = toLocal(site, S.x, S.z);
  const pts = S.start.route && S.phase === 'ground' && !S.landings && S.atc === 'none' ? S.start.route : routeTo(site, lx, lz, dep.goal);
  if (!pts) { radio('Tower', `${CALLSIGN}, unable to find you a route. Taxi to a taxiway and call again.`); return; }
  S.dep = dep; S.atc = 'taxiOut'; S.cleared = false; S.incursion = false;
  setRoute(site, pts);
  newPlan(site);
  if (announce) radio(`${site.name} Tower`, `${CALLSIGN}, taxi to runway ${dep.end.name} via the green lights, hold short.`);
}
function inHoldZone() {
  if (!S.dep || S.surf.type === 'runway') return false;
  const rw = S.dep.end.rw, [lx, lz] = toLocal(S.dep.site, S.x, S.z);
  return Math.abs(lx - rw.x) < rw.hw + 45 && lz > rw.rect.z0 - 60 && lz < rw.rect.z1 + 60;
}
function airfieldHere() {
  const [s, d] = nearestSite();
  return s.kind === 'airport' && d < Math.sqrt(s.r2) + 600 ? s : null;
}
function towerCall() {
  if (!S.onGround) {
    const [s] = nearestSite();
    if (s.kind === 'carrier') {
      me(`${CALLSIGN}, Hornet ball, ${S.fuel.toFixed(1)}.`);
      radio('Paddles', `${CALLSIGN}, roger ball. Gear, hook${S.hook ? '' : ' (hook is up!)'}, and fly the meatball.`);
    } else {
      me(`${s.name} Tower, ${CALLSIGN}, inbound, full stop.`);
      const rwy = S.plan && S.plan.dest === s ? `runway ${S.plan.arr.name}` : 'any runway';
      radio(`${s.name} Tower`, `${CALLSIGN}, cleared to land ${rwy}. Wind calm.`);
    }
    return;
  }
  if (S.surf.type === 'deck') me(`Deck, ${CALLSIGN}, ready for the cat.`);
  else if (S.atc === 'taxiOut' && inHoldZone()) me(`Tower, ${CALLSIGN}, holding short runway ${S.dep.end.name}, ready for departure.`);
  else if (!S.td) me(`Ground, ${CALLSIGN}, request taxi${planDest && planDest !== S.site ? `, IFR to ${planDest.name}` : ''}.`);
  if (S.surf.type === 'deck') {
    if (S.cat) return radio('Deck', `${CALLSIGN}, you're on the catapult. Full power when ready.`);
    if (S.speed > 0.5 || S.phase === 'rollout') return radio('Deck', `${CALLSIGN}, stop first, then we'll spot you on the cat.`);
    return spotOnCatapult(S.surf.site);
  }
  const site = airfieldHere();
  if (!site) return radio('Tower', `${CALLSIGN}, you're not at an airfield we can see.`);
  if (S.phase === 'rollout') return radio(`${site.name} Tower`, `${CALLSIGN}, slow down and exit the runway first.`);
  if (S.atc === 'taxiOut' && inHoldZone()) {
    S.atc = 'cleared'; S.cleared = true;
    return radio(`${site.name} Tower`, `${CALLSIGN}, runway ${S.dep.end.name}, cleared for takeoff.`);
  }
  if (S.atc === 'cleared') return radio(`${site.name} Tower`, `${CALLSIGN}, you're already cleared for takeoff on runway ${S.dep.end.name}.`);
  taxiOut(site);
}
function spotOnCatapult(site) {
  S.site = site;
  const st = site.starts.catapult, [x, z] = toWorld(site, st.x, st.z);
  Object.assign(S, { x, z, alt: DECK_H, speed: 0, throttle: 0, trap: 0, phase: 'ground', tookOff: false, atc: 'cat',
    cat: { ...site.cats[st.cat], state: 'ready', t: 0 }, hook: false, flapSel: 1 });           // launch with flaps HALF
  setAttitude(S, site.yaw + st.yaw, 0, 0);
  newPlan(site);
  camInit = true;
  radio('Deck', `${CALLSIGN}, spotted on cat 1. Hook up, full power to launch.`);
}
function landed() {
  // landing report, then carry on: taxi in (or get spotted on the cat)
  const r = landingScore();
  S.landings++; S.phase = 'ground'; S.tookOff = false; S.td = null;
  showReport('Landed', r.text);
  const site = S.surf.site;
  if (S.plan && S.plan.dest === site) S.plan.active = S.plan.wps.length;   // arrived
  if (site && site.kind === 'carrier') {
    S.trap = 0; S.atc = 'deck'; S.site = site;
    radio('Deck', `${CALLSIGN}, nice trap. Call when you want the catapult.`);
    return;
  }
  if (site && hasStands(site)) {
    const [lx, lz] = toLocal(site, S.x, S.z), sn = standNear(site, lx, lz);
    const pts = routeTo(site, lx, lz, sn.node);
    S.stand = sn; S.atc = 'taxiIn'; S.site = site;
    setRoute(site, pts);
    radio(`${site.name} Tower`, `${CALLSIGN}, welcome to ${site.name}. Exit the runway and taxi to stand ${sn.st.id}.`);
  } else S.atc = 'none';
}
const menuOpen = () => !$('menu').classList.contains('hidden');
const cardOpen = () => !$('card').classList.contains('hidden');
addEventListener('keydown', e => {
  // macOS never sends keyup for keys pressed while Cmd is held, so leave Cmd shortcuts to the system.
  if (e.metaKey) { keys.clear(); return; }
  if (e.code === 'KeyF' && !e.repeat) { toggleFullscreen(); return; }
  if (menuOpen()) { menuKey(e); return; }
  if (['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Space'].includes(e.code)) e.preventDefault();
  keys.add(e.code);
  if (e.repeat) return;
  if (e.code === 'Escape') openMenu();
  else if (e.code === 'KeyR') start();
  else if (e.code === 'KeyC') { camMode = 1 - camMode; camInit = true; look3.free = false; look3.headYaw = look3.headPitch = 0; }
  else if (e.code === 'KeyM') muted = !muted;
  else if (e.code === 'KeyI') $('keys').classList.toggle('hidden');
  else if (e.code === 'KeyG' && running && live()) {
    if (S.onGround && S.gear) notice('The gear stays down on the ground.');
    else S.gear = !S.gear;
  }
  else if (e.code === 'KeyH' && running && live()) S.hook = !S.hook;
  else if (e.code === 'KeyV' && running && live()) {        // flap switch: AUTO -> HALF -> FULL -> AUTO
    S.flapSel = (S.flapSel + 1) % 3;
    notice(`Flaps ${FLAP_NAMES[S.flapSel]}${S.flapSel && S.speed > 250 / 1.944 ? ' (too fast: AUTO until below 250 kt)' : ''}`);
  }
  else if (e.code === 'KeyT' && running && live()) towerCall();
  else if (e.code === 'KeyB' && running) efb.toggle();
  else if (e.code === 'BracketLeft' || e.code === 'BracketRight') setSens(settings.sens + (e.code === 'BracketRight' ? 0.1 : -0.1), true);
  else if (e.code === 'Enter' && cardOpen()) start();
});
addEventListener('keyup', e => keys.delete(e.code));
addEventListener('blur', () => keys.clear());
$('go').addEventListener('click', e => { e.currentTarget.blur(); start(); });
$('change').addEventListener('click', e => { e.currentTarget.blur(); openMenu(); });

/* ---------- best scores, per landing site ---------- */
function bests() { try { return JSON.parse(localStorage.getItem('circuit-best-v2') || '{}') || {}; } catch (e) { return {}; } }
function saveBest(id, rec) {
  const b = bests(); b[id] = rec;
  try { localStorage.setItem('circuit-best-v2', JSON.stringify(b)); } catch (e) {}
}

/* ---------- menu ---------- */
function runwayList(s) {
  if (s.kind === 'carrier') return 'Catapult launch · arrested landing';
  return s.rws.map(r => r.name).join(' · ');
}
function buildMenu() {
  const box = $('sites');
  SITES.forEach((s, i) => {
    const b = document.createElement('button');
    b.type = 'button'; b.className = 'site'; b.dataset.i = i;
    b.setAttribute('role', 'radio');
    b.innerHTML = `<canvas width="360" height="220" aria-hidden="true"></canvas>
      <span class="site-top"><span class="site-name">${s.name}</span><span class="chip chip-${s.difficulty.toLowerCase()}">${s.difficulty}</span></span>
      <span class="site-rw num">${s.code} · ${runwayList(s)}</span>
      <span class="site-blurb">${s.blurb}</span>
      <span class="site-best"></span>`;
    b.addEventListener('click', () => select(i));
    b.addEventListener('dblclick', () => { select(i); start(); });
    box.appendChild(b);
    drawPlan(b.querySelector('canvas'), s);
  });
  document.querySelectorAll('[data-start]').forEach(b => b.addEventListener('click', () => {
    if (sel.site.kind === 'carrier') return;
    if (sel.start !== b.dataset.start) dropResume();
    sel.start = b.dataset.start; syncMenu();
  }));
  $('fly').addEventListener('click', e => { e.currentTarget.blur(); start(); });
}
function dropResume() { resumable = false; $('menuHint').textContent = ''; }
function select(i) {
  if (SITES[i] !== sel.site) { dropResume(); planDest = null; }
  sel.site = SITES[i];
  if (sel.site.kind !== 'carrier' && sel.start === 'catapult') sel.start = 'parking';
  syncMenu();
}
function syncMenu() {
  const carrier = sel.site.kind === 'carrier', b = bests();
  document.querySelectorAll('.site').forEach(el => {
    const s = SITES[+el.dataset.i], on = s === sel.site;
    el.classList.toggle('on', on); el.setAttribute('aria-checked', on);
    el.tabIndex = on ? 0 : -1;
    const best = b[s.id];
    el.querySelector('.site-best').textContent = best ? `Best landing here: ${best.score}` : 'No landing here yet';
  });
  document.querySelectorAll('[data-start]').forEach(el => {
    const on = carrier ? el.dataset.start === 'parking' : el.dataset.start === sel.start;
    el.classList.toggle('on', on); el.setAttribute('aria-checked', on);
    el.disabled = carrier;
  });
  $('startLbl1').textContent = carrier ? 'Catapult' : 'Parking';
  $('startNote').textContent = carrier
    ? 'You start on the bow catapult. Go to full throttle and it fires.'
    : sel.start === 'parking'
      ? `Taxi from the apron along the green lights to runway ${sel.site.starts.parking.rwy}.`
      : `Lined up on runway ${sel.site.starts.runway.rwy}, ready to go.`;
  if (!running && !resumable) reset();
}
function menuKey(e) {
  if (e.code.startsWith('Arrow') && document.activeElement && document.activeElement.matches('input')) return;   // let the slider have its arrow keys
  const i = SITES.indexOf(sel.site);
  if (e.code === 'ArrowRight' || e.code === 'ArrowDown') { e.preventDefault(); select((i + 1) % SITES.length); focusSel(); }
  else if (e.code === 'ArrowLeft' || e.code === 'ArrowUp') { e.preventDefault(); select((i + SITES.length - 1) % SITES.length); focusSel(); }
  else if ((e.code === 'KeyP' || e.code === 'KeyU') && sel.site.kind !== 'carrier') {
    const want = e.code === 'KeyP' ? 'parking' : 'runway';
    if (sel.start !== want) { dropResume(); sel.start = want; syncMenu(); }
  }
  else if (e.code === 'Enter' && !e.repeat && !(document.activeElement && document.activeElement.matches('[data-start]'))) { e.preventDefault(); start(); }
  else if (e.code === 'Escape' && resumable) { e.preventDefault(); closeMenu(); }
}
const focusSel = () => document.querySelector('.site.on')?.focus();
let resumable = false;
function openMenu() {
  efb.close();
  resumable = running && S.phase !== 'crashed' && S.phase !== 'done';
  running = false; keys.clear();
  $('card').classList.add('hidden');
  $('menu').classList.remove('hidden');
  document.body.classList.add('in-menu');
  $('menuHint').textContent = resumable ? 'Esc to resume your flight.' : '';
  if (!resumable) reset();
  syncMenu(); setTimeout(focusSel, 30);
}
function closeMenu() {
  $('menu').classList.add('hidden'); document.body.classList.remove('in-menu');
  running = true; resumable = false;
}

// Plan view of a site, north up, drawn from the same data the physics uses.
function drawPlan(cv, s) {
  const g = cv.getContext('2d'), W = cv.width, H = cv.height, b = s.bounds;
  g.fillStyle = s.kind === 'carrier' ? '#1f4a62' : '#34503a'; g.fillRect(0, 0, W, H);
  const corners = [[b.x0, b.z0], [b.x1, b.z0], [b.x1, b.z1], [b.x0, b.z1]].map(([x, z]) => toWorld(s, x, z));
  const xs = corners.map(c => c[0]), zs = corners.map(c => c[1]);
  const cx = (Math.min(...xs) + Math.max(...xs)) / 2, cz = (Math.min(...zs) + Math.max(...zs)) / 2;
  const sc = 0.86 * Math.min(W / (Math.max(...xs) - Math.min(...xs)), H / (Math.max(...zs) - Math.min(...zs)));
  const P = (lx, lz) => { const [x, z] = toWorld(s, lx, lz); return [W / 2 + (x - cx) * sc, H / 2 + (z - cz) * sc]; };
  const poly = (pts, fill) => { g.fillStyle = fill; g.beginPath(); pts.forEach((p, i) => { const [x, y] = P(p[0], p[1]); i ? g.lineTo(x, y) : g.moveTo(x, y); }); g.closePath(); g.fill(); };
  const rect = (r, fill) => poly([[r.x0, r.z0], [r.x1, r.z0], [r.x1, r.z1], [r.x0, r.z1]], fill);
  const seg = (a, c, w, col) => { g.strokeStyle = col; g.lineWidth = w; g.lineCap = 'round'; g.beginPath(); g.moveTo(...P(a[0], a[1])); g.lineTo(...P(c[0], c[1])); g.stroke(); };
  if (s.kind === 'carrier') {
    poly(s.deck, '#8c949b');
    seg(s.landLocal(0, 0), s.landLocal(0, -s.landing.len), 1.5, '#f3efe6');
    s.cats.forEach(c => seg([c.x, c.z0], [c.x, c.z1], 1.5, '#ffb547'));
    rect(s.island, '#3a4047');
  } else {
    s.aprons.forEach(a => rect(a, '#8b9096'));
    s.segs.forEach(q => seg([q.ax, q.az], [q.bx, q.bz], Math.max(2.5, q.w * sc), '#8b9096'));
    s.rws.forEach(r => rect(r.rect, '#f3efe6'));
    s.segs.forEach(q => seg([q.ax, q.az], [q.bx, q.bz], 1, '#f2c230'));
    const r0 = s.starts.parking;
    const [px, py] = P(r0.x, r0.z); g.fillStyle = '#3cff7a'; g.beginPath(); g.arc(px, py, 4, 0, Math.PI * 2); g.fill();
  }
  g.fillStyle = 'rgba(243,239,230,.8)'; g.font = '600 14px "Barlow Condensed", sans-serif'; g.fillText('N ↑', W - 34, 20);
}

/* ---------- flow ---------- */
function start() {
  initAudio(); reset(); hud.reset(); running = true; resumable = false;
  look3.free = false; look3.dist = CHASE_DIST; look3.headYaw = look3.headPitch = 0;
  $('radio').innerHTML = ''; $('report').classList.remove('show'); efb.clearLog();
  if (S.atc === 'taxiOut') radio(`${S.site.name} Ground`, `${CALLSIGN}, taxi to runway ${S.dep.end.name} via the green lights, hold short.`);
  else if (S.atc === 'cleared') radio(`${S.site.name} Tower`, `${CALLSIGN}, runway ${S.dep.end.name}, cleared for takeoff.`);
  else if (S.atc === 'cat') radio('Deck', `${CALLSIGN}, on cat 1. Full power when ready.`);
  $('card').classList.add('hidden'); $('menu').classList.add('hidden'); document.body.classList.remove('in-menu');
}
function showCard(title, cls, text) {
  $('cardTitle').textContent = title; $('cardTitle').className = cls;
  $('cardText').textContent = text;
  $('card').classList.remove('hidden');
  setTimeout(() => $('go').focus(), 50);
}
function crash(msg) {
  S.phase = 'crashed'; S.speed = 0; S.throttle = 0;
  S.q.multiply(new THREE.Quaternion().setFromAxisAngle(new THREE.Vector3(0, 0, 1), -0.9));
  showCard('Crashed', 'bad', msg + ' Press R or Fly again to retry, or pick another airport.');
}
function landingScore() {
  const { fpm: f, off, site, deck, wire } = S.td, fpm = Math.round(f);
  let score, grade;
  if (deck) {
    const base = wire ? [650, 850, 1000, 850][wire - 1] : 300;
    score = Math.max(0, Math.round(base - Math.max(0, fpm - 400) * 0.4 - off * 6));
    grade = wire === 3 ? 'OK 3-wire. Perfect trap' : wire ? `Caught the ${wire}-wire` : 'Stopped without a wire';
  } else {
    score = Math.max(0, Math.round(1000 - fpm * 0.9 - off * 9));
    grade = fpm < 250 ? 'Butter-smooth landing' : fpm < 500 ? 'Smooth landing' : fpm < 750 ? 'Firm landing' : 'Hard but safe landing';
  }
  const prev = bests()[site.id];
  let bestNote = '';
  if (!prev || score > prev.score) { saveBest(site.id, { score, fpm }); bestNote = ' New best here.'; }
  return { score, text: `${grade} at ${site.name}: ${fpm} ft/min, ${off.toFixed(1)} m off the centerline. Score ${score}.${bestNote}` };
}
let reportTimer = 0;
function showReport(title, text) {
  $('reportTitle').textContent = title; $('reportText').textContent = text;
  $('report').classList.add('show');
  clearTimeout(reportTimer); reportTimer = setTimeout(() => $('report').classList.remove('show'), 9000);
}
function touchdown(surf) {
  S.alt = surf.h;
  const fpm = -S.vs * 196.85, deck = surf.type === 'deck';
  if (surf.type === 'water') return crash('You went into the sea.');
  if (S.gearPos < 0.97) return crash(S.gear ? 'The gear was still coming down. Lower it earlier with G.' : 'Belly landing. Lower the gear with G before touchdown.');
  if (surf.type === 'grass' && surf.h > 3) return crash('You flew into the terrain.');
  if (surf.type !== 'runway' && !deck) return crash('You touched down off the runway.');
  if (S.vs < (deck ? -7.5 : -4.6)) return crash(`You hit the ${deck ? 'deck' : 'runway'} too hard at ${Math.round(fpm)} ft/min. Aim for under ${deck ? 1400 : 900}.`);
  if (Math.abs(S.roll) > 12 * D2R) return crash(`A wing tip struck the ${deck ? 'deck' : 'runway'}. Level the wings before touchdown.`);
  if (S.pitch < -4 * D2R) return crash('You landed nose-first. Raise the nose slightly just before touchdown.');
  S.onGround = true; toGround(S);
  if (S.tookOff) {
    const dl = deck ? deckLanding(S.x, S.z) : null, wire = dl && S.hookPos > 0.9 ? dl.wire : 0;
    if (deck && dl.wire && !wire) notice('Hook up. You rolled over the wires.');
    if (wire) S.trap = wire;
    if (!S.td) S.td = { fpm, off: deck ? dl.off : Math.abs(surf.lx - surf.rw.x), site: surf.site, deck, wire };
    S.phase = 'rollout';
  } else S.phase = 'ground';
}
const alignedWith = site => Math.abs(Math.sin(S.yaw - site.yaw)) < Math.sin(8 * D2R);

/* ---------- physics ---------- */
function update(dt) {
  if (!live()) return;
  S.time += dt;
  S.fuel = Math.max(0.4, S.fuel - dt * (S.throttle * 0.004 + (S.throttle > 0.9 ? 0.02 : 0) + 0.0003));
  if (S.plan && !S.onGround && sequence(S.plan, S.x, S.z)) {
    const w = S.plan.wps[S.plan.active];
    if (w) notice(`Next waypoint ${w.id}: ${w.alt.toLocaleString('en-US')} ft`);
  }
  if (S.noticeT > 0) S.noticeT -= dt;
  stepSystems(S, readInput(dt), dt);
  const brake = k('Space');
  const surf = S.surf = surfaceAt(S.x, S.z), paved = PAVED_TYPES.has(surf.type);

  // rolled off the end (or side) of the carrier deck
  if (S.onGround && surf.h < S.alt - 0.3) {
    S.onGround = false; S.phase = 'air'; S.td = null; S.trap = 0; S.cat = null; toAir(S);
  }

  if (S.onGround) {
    let extra = 0, lockSteer = false, holdPitch = null;
    if (S.cat) {
      lockSteer = true;
      if (S.cat.state === 'ready') {
        S.speed = 0; extra = -1e3;
        S.cat.t = S.throttle > 0.95 ? S.cat.t + dt : 0;
        if (S.cat.t > 0.8) S.cat.state = 'firing';
      } else { extra = CAT_ACCEL; holdPitch = 5 * D2R; }
    }
    if (S.trap) { extra = -(TRAP_DECEL + thrustAcc(S.throttle, S.alt)); lockSteer = true; }
    const lift = stepGround(S, dt, { paved, brake, extra, lockSteer, holdPitch });
    if (lift > G * 1.02 && (S.elev > 0 || S.cat)) {
      if (surf.type !== 'runway' && surf.type !== 'deck') return crash('Take off from a runway, not the taxiway.');
      S.onGround = false; S.phase = 'air'; S.cat = null; S.td = null; S.trap = 0; toAir(S);
      if (S.route) setRoute(null);
      S.atc = 'airborne';
      return;
    }
    if (!paved && S.speed > 15) return crash('You rolled off the pavement at speed.');
    const bump = S.speed > 0.5 && obstacleAt(S.x, S.z, S.alt + 2);
    if (bump) return crash(bump.kind === 'aircraft' ? 'You taxied into a parked aircraft.' : 'You taxied into a building.');
    if (S.phase === 'rollout' && S.td && (S.surf.type === 'deck' ? S.speed < 0.5 : S.speed < 16) && paved) return landed();
    if (S.atc === 'taxiIn' && S.stand) {
      const [sx, sz] = toWorld(S.site, S.stand.st.x, S.stand.st.z);
      if (Math.hypot(S.x - sx, S.z - sz) < 9 && S.speed < 0.5) {
        S.atc = 'parked'; setRoute(null);
        radio(`${S.site.name} Ground`, `${CALLSIGN}, parked at stand ${S.stand.st.id}. Call when ready to taxi.`);
        showReport('Parked', `Stand ${S.stand.st.id}, ${S.site.name}. Landings this session: ${S.landings}. Press T to taxi out again.`);
      }
    }
    if (S.atc === 'taxiOut' && !S.cleared && !S.incursion && surf.type === 'runway' && S.dep && surf.rw === S.dep.end.rw) {
      S.incursion = true;
      radio(`${S.dep.site.name} Tower`, `${CALLSIGN}, you entered runway ${S.dep.end.name} without clearance! Call for takeoff clearance.`);
    }
  } else {
    const prevAlt = S.alt;
    stepAir(S, dt);
    const here = S.surf = surfaceAt(S.x, S.z);
    const hit = obstacleAt(S.x, S.z, S.alt);
    if (hit) return crash({ island: "You hit the carrier's island.", aircraft: 'You hit a parked aircraft.' }[hit.kind] || 'You flew into a building.');
    if (!S.tookOff && S.alt - here.h > TAKEOFF_ALT) {
      S.tookOff = true;
      const [ns] = nearestSite();
      if (ns.kind === 'airport' && S.atc === 'airborne') radio(`${ns.name} Tower`, `${CALLSIGN}, airborne. Have a good flight.`);
    }
    if (S.alt <= here.h) {
      if (here.type === 'deck' && prevAlt < here.h - 1.5) return crash('You flew into the side of the carrier. Stay on the glide path.');
      touchdown(here);
    }
  }
}

/* ---------- guidance ---------- */
function nearestSite() {
  let best = null, bd = Infinity;
  for (const s of SITES) { const d = Math.hypot(s.x - S.x, s.z - S.z); if (d < bd) { bd = d; best = s; } }
  return [best, bd];
}
function guidance() {
  const fx = -Math.sin(S.yaw), fz = -Math.cos(S.yaw), rx = Math.cos(S.yaw), rz = -Math.sin(S.yaw);
  if (S.onGround && S.route && S.atc === 'taxiOut') return `Green lights lead to runway ${S.dep.end.name}.`;
  if (S.onGround && S.route && S.atc === 'taxiIn') return `Green lights lead to stand ${S.stand.st.id}.`;
  // final approach to any runway end we're lined up with
  let fin = null;
  for (const e of RUNWAY_ENDS) {
    const f = endFrame(e, S.x, S.z);
    const lfz = -Math.cos(S.yaw - e.frame.yaw);                // our heading along the landing frame's z
    if (lfz * e.dir < 0.85 || f.along < 0 || f.along > 9000 || Math.abs(f.cross) > 450) continue;
    if (!fin || f.along < fin.f.along) fin = { e, f };
  }
  if (fin && !S.onGround) {
    const { e, f } = fin;
    const diff = (S.alt - e.h) - f.along * Math.tan(e.glide * D2R);
    const vert = diff > 20 ? 'high, lose some height' : diff < -20 ? 'low, add power' : 'on the glide path';
    const lat = Math.abs(f.cross) < (e.carrier ? 3 : 8) ? 'on centerline' : (f.cross * (e.dir < 0 ? 1 : -1) > 0 ? 'right of centerline' : 'left of centerline');
    const label = e.carrier ? 'Carrier' : `Runway ${e.name}`;
    return `${label}: ${vert}, ${lat}. ${(f.along / 1000).toFixed(1)} km to go.`;
  }
  if (S.onGround) return '';
  const w = S.plan && S.plan.wps[S.plan.active];
  if (w && w.kind !== 'rwy') {
    const dx = w.x - S.x, dz = w.z - S.z, ang = Math.atan2(dx * rx + dz * rz, dx * fx + dz * fz) / D2R;
    const side = Math.abs(ang) < 8 ? 'straight ahead' : `${Math.round(Math.abs(ang))}° ${ang > 0 ? 'right' : 'left'}`;
    return `Next ${w.id}: ${(Math.hypot(dx, dz) / 1000).toFixed(1)} km, ${side}, at ${w.alt.toLocaleString('en-US')} ft.`;
  }
  const [s, d] = nearestSite();
  const dx = s.x - S.x, dz = s.z - S.z;
  const ang = Math.atan2(dx * rx + dz * rz, dx * fx + dz * fz) / D2R;
  const side = Math.abs(ang) < 8 ? 'straight ahead' : `${Math.round(Math.abs(ang))}° ${ang > 0 ? 'right' : 'left'}`;
  const rw = s.kind === 'carrier' ? `land heading ${String(s.hdg).padStart(3, '0')}°` : `runways ${s.rws.map(r => r.name).join(', ')}`;
  return `Nearest: ${s.name} ${(d / 1000).toFixed(1)} km, ${side}. ${rw}.`;
}
/** Where the HUD steers: the runway (or deck) aim point when on final, else the nearest airfield or ship. */
function navTarget() {
  let fin = null;
  for (const e of RUNWAY_ENDS) {
    const f = endFrame(e, S.x, S.z), lfz = -Math.cos(S.yaw - e.frame.yaw);
    if (lfz * e.dir < 0.7 || f.along < 0 || f.along > 12000 || Math.abs(f.cross) > 900) continue;
    if (!fin || f.along < fin.f.along) fin = { e, f };
  }
  // with a plan, only its own arrival runway counts as final, and only from the final approach fix on
  const w = S.plan && S.plan.wps[S.plan.active];
  if (fin && w && !(fin.e === S.plan.arr && (w.kind === 'faf' || w.kind === 'rwy'))) fin = null;
  if (fin && !S.onGround) {
    const { e } = fin, [x, z] = toWorld(e.frame, e.rw.x, e.aimZ);
    return { x, y: e.h, z, label: e.carrier ? 'CVN' : `RWY ${e.name}`, glide: e.glide, final: true };
  }
  if (w) return { x: w.x, y: w.alt / 3.281, z: w.z, label: w.id, final: false };
  const [s] = nearestSite();
  return { x: s.x, y: s.kind === 'carrier' ? DECK_H : 0, z: s.z, label: s.code, final: false };
}
function hudMode() {
  if (S.onGround) return S.surf && (S.surf.type === 'runway' || S.surf.type === 'deck') && !S.td ? 'T/O' : 'TAXI';
  if (!S.tookOff) return 'T/O';
  return S.gear ? 'LDG' : 'NAV';
}
function taskText() {
  const surf = S.surf;
  if (S.phase === 'ground') {
    if (S.cat) {
      if (S.cat.state === 'firing') return 'Catapult firing. Pull back gently once you leave the bow.';
      if (S.throttle < 0.95) return 'On the catapult. Go to full throttle (hold E or Shift) to launch.';
      return 'Full power. Stand by for the launch.';
    }
    if (S.atc === 'deck') return 'Trapped. Press T and the deck crew will spot you on the catapult.';
    if (S.atc === 'taxiIn') return `Taxi to stand ${S.stand.st.id} along the green lights and stop in the yellow box.`;
    if (S.atc === 'parked') return `Parked at stand ${S.stand.st.id}. Press T to request taxi for another flight.`;
    if (S.atc === 'taxiOut' && !S.cleared) {
      if (inHoldZone()) return `Hold short of runway ${S.dep.end.name}. Press T for takeoff clearance.`;
      if (S.speed < 1 && S.throttle < 0.08) return 'Add a little throttle with E to start taxiing.';
      return `Taxi along the green lights to runway ${S.dep.end.name}. Steer with Z / X or ← →, brake with Space.`;
    }
    if (S.atc === 'none' && surf.type !== 'runway') return 'Press T to call the tower for taxi instructions.';
    if (surf.type !== 'runway' && surf.type !== 'deck') return `Cleared for takeoff. Taxi onto runway ${S.dep ? S.dep.end.name : ''} and line up.`;
    if (!alignedWith(surf.site)) return 'Turn onto the runway and line up with the centerline.';
    const vr = rotateSpeed(S);
    if (S.throttle < 0.95 && S.speed < vr) return 'Full throttle: hold E or Shift.';
    if (S.speed < vr) return `Rolling. At ${Math.round(vr * 1.944)} kt, pull back with S or ↓.`;
    return 'Pull back (S or ↓) to lift off.';
  }
  if (S.phase === 'air' && !S.tookOff) return S.gear ? 'Climb above 300 ft and raise the gear with G.' : S.flapSel ? 'Flaps to AUTO with V before 250 kt.' : 'Climb above 300 ft.';
  if (S.phase === 'air') {
    const [ns] = nearestSite();
    if (ns.kind === 'carrier') return `Carrier trap: ${S.gear ? '' : 'gear down (G), '}${S.flapSel === 2 ? '' : 'flaps FULL (V), '}${S.hook ? '' : 'hook down (H), '}fly the ball and catch a wire.`;
    return S.gear ? 'Line up with any runway, or the carrier, and land.' : 'Pick a runway or the carrier, lower the gear with G, and land.';
  }
  if (S.phase === 'rollout') {
    if (surf.type === 'deck') return S.trap ? `Trapped on the ${S.trap}-wire.` : 'Bolter! Full throttle, and pull up (S or ↓) off the deck.';
    return 'Slow down with Space, then exit the runway.';
  }
  return '';
}

/* ---------- audio: jet roar and whine ---------- */
let actx, noiseFilt, noiseGain, whine, whineGain;
function initAudio() {
  if (actx) return;
  try {
    actx = new (window.AudioContext || window.webkitAudioContext)();
    const buf = actx.createBuffer(1, actx.sampleRate * 2, actx.sampleRate), data = buf.getChannelData(0);
    for (let i = 0; i < data.length; i++) data[i] = Math.random() * 2 - 1;
    const noise = actx.createBufferSource(); noise.buffer = buf; noise.loop = true;
    noiseFilt = actx.createBiquadFilter(); noiseFilt.type = 'lowpass'; noiseFilt.frequency.value = 300;
    noiseGain = actx.createGain(); noiseGain.gain.value = 0;
    noise.connect(noiseFilt); noiseFilt.connect(noiseGain); noiseGain.connect(actx.destination);
    whine = actx.createOscillator(); whine.type = 'sine';
    whineGain = actx.createGain(); whineGain.gain.value = 0;
    whine.connect(whineGain); whineGain.connect(actx.destination);
    noise.start(); whine.start();
  } catch (e) { actx = null; }
}
function updateAudio() {
  if (!actx) return;
  const t = actx.currentTime;
  const on = running && !muted && S.phase !== 'crashed' && S.phase !== 'done';
  noiseGain.gain.setTargetAtTime(on ? 0.05 + S.throttle * 0.12 : 0, t, 0.2);
  noiseFilt.frequency.setTargetAtTime(250 + S.throttle * 2200, t, 0.3);
  whineGain.gain.setTargetAtTime(on ? 0.006 + S.throttle * 0.008 : 0, t, 0.2);
  whine.frequency.setTargetAtTime(700 + S.throttle * 1500 + S.speed * 1.5, t, 0.4);
}

/* ---------- HUD + map ---------- */
const mapCv = $('map'), mctx = mapCv.getContext('2d');
let lastTask = '', lastNote = '', lastWarn = '', hudWarn = '';
function drawMap() {
  const W = mapCv.width, c = W / 2;
  const R = S.onGround ? 1500 : 6000, s = c / R;
  const fx = -Math.sin(S.yaw), fz = -Math.cos(S.yaw), rx = Math.cos(S.yaw), rz = -Math.sin(S.yaw);
  const toMap = (x, z) => { const dx = x - S.x, dz = z - S.z; return [c + (dx * rx + dz * rz) * s, c - (dx * fx + dz * fz) * s]; };
  const path = (pts, site) => { mctx.beginPath(); pts.forEach((p, i) => { const w = site ? toWorld(site, p[0], p[1]) : p; const m = toMap(w[0], w[1]); i ? mctx.lineTo(m[0], m[1]) : mctx.moveTo(m[0], m[1]); }); };
  const line = (pts, site, color, width, dash) => {
    mctx.strokeStyle = color; mctx.lineWidth = width; mctx.setLineDash(dash || []);
    path(pts, site); mctx.stroke(); mctx.setLineDash([]);
  };
  mctx.clearRect(0, 0, W, W);
  mctx.save();
  mctx.beginPath(); mctx.arc(c, c, c - 2, 0, Math.PI * 2); mctx.clip();
  mctx.fillStyle = 'rgba(20,48,40,.85)'; mctx.fillRect(0, 0, W, W);
  mctx.fillStyle = 'rgba(30,70,100,.9)';
  { const pts = []; for (let x = S.x - R * 1.6; x <= S.x + R * 1.6; x += R / 12) pts.push([x, coastZ(x) - 250]); pts.push([S.x + R * 1.6, S.z + R * 3], [S.x - R * 1.6, S.z + R * 3]); path(pts); mctx.fill(); }
  mctx.strokeStyle = 'rgba(143,211,255,.25)'; mctx.lineWidth = 2;
  [R / 2.5, R / 1.25].forEach(r => { mctx.beginPath(); mctx.arc(c, c, r * s, 0, Math.PI * 2); mctx.stroke(); });
  for (const st of SITES) {
    if (Math.hypot(st.x - S.x, st.z - S.z) > R * 1.6 + 3000) continue;
    if (st.kind === 'carrier') {
      mctx.fillStyle = '#c9ced3'; path(st.deck, st); mctx.fill();
      line([[0, 3000], [0, 0]].map(([x, z]) => st.landLocal(x, z)), st, 'rgba(255,181,71,.5)', 2, [8, 8]);
      continue;
    }
    st.rws.forEach(r => line([[r.x, -r.len / 2 - 5000], [r.x, r.len / 2 + 5000]], st, 'rgba(255,181,71,.4)', 2, [8, 8]));
    st.segs.forEach(g => line([[g.ax, g.az], [g.bx, g.bz]], st, 'rgba(200,205,210,.7)', Math.max(2, g.w * s), null));
    st.rws.forEach(r => line([[r.x, -r.len / 2], [r.x, r.len / 2]], st, '#f3efe6', Math.max(5, r.w * s), null));
  }
  if (S.onGround && S.route) line(S.route, S.routeSite, '#3cff7a', 3, [6, 5]);
  if (S.plan && S.plan.active < S.plan.wps.length) line([[S.x, S.z], ...S.plan.wps.slice(S.plan.active).map(w => [w.x, w.z])], null, '#ff5ad2', 2.5, null);
  mctx.restore();
  const [ns] = nearestSite();
  const rc = toMap(ns.x, ns.z), dd = Math.hypot(rc[0] - c, rc[1] - c);
  if (dd > c - 10) {
    const ang = Math.atan2(rc[1] - c, rc[0] - c);
    mctx.fillStyle = '#ffb547'; mctx.beginPath();
    const px = c + Math.cos(ang) * (c - 12), py = c + Math.sin(ang) * (c - 12);
    mctx.moveTo(px + Math.cos(ang) * 10, py + Math.sin(ang) * 10);
    mctx.lineTo(px + Math.cos(ang + 2.4) * 10, py + Math.sin(ang + 2.4) * 10);
    mctx.lineTo(px + Math.cos(ang - 2.4) * 10, py + Math.sin(ang - 2.4) * 10);
    mctx.fill();
  }
  mctx.fillStyle = '#ffb547'; mctx.beginPath();
  mctx.moveTo(c, c - 14); mctx.lineTo(c + 9, c + 10); mctx.lineTo(c, c + 5); mctx.lineTo(c - 9, c + 10); mctx.closePath(); mctx.fill();
  mctx.strokeStyle = 'rgba(143,211,255,.5)'; mctx.lineWidth = 2;
  mctx.beginPath(); mctx.arc(c, c, c - 2, 0, Math.PI * 2); mctx.stroke();
}
// HUD text and classes are written only when they change, so the page does no style or layout work
// on frames where nothing on the HUD moved.
const hudText = new Map(), hudCls = new Map();
function txt(id, v) { if (hudText.get(id) !== v) { hudText.set(id, v); $(id).textContent = v; } }
function cls(id, name, on) { const k = id + '.' + name; if (hudCls.get(k) !== on) { hudCls.set(k, on); $(id).classList.toggle(name, on); } }
function updateHUD() {
  const agl = S.alt - (S.surf ? S.surf.h : 0);
  txt('spd', String(Math.round(S.speed * 1.944)));
  txt('alt', String(Math.round(Math.max(0, agl) * 3.281)));
  const fpm = Math.round(S.vs * 196.85 / 10) * 10;
  txt('vs', `${fpm > 0 ? '+' : ''}${fpm} ft/min`);
  const thr = Math.round(S.throttle * 100);
  if (hudText.get('thr') !== thr) { hudText.set('thr', thr); $('thr').style.width = thr + '%'; }
  txt('thrp', thr + '%');
  let hdg = Math.round(((-S.yaw / D2R) % 360 + 360) % 360); if (hdg === 0) hdg = 360;
  txt('hdg', String(hdg).padStart(3, '0') + '°');
  const braking = k('Space') && S.onGround;
  txt('brk', braking ? 'Brakes on' : 'Brakes off');
  cls('brk', 'on', braking);
  txt('gearTxt', S.gearPos > 0.97 ? 'Gear down' : S.gearPos < 0.03 ? 'Gear up' : 'Gear moving');
  cls('gearTxt', 'on', S.gearPos > 0.03);
  txt('hookTxt', S.hookPos > 0.9 ? 'Hook down' : S.hookPos < 0.1 ? 'Hook up' : 'Hook moving');
  cls('hookTxt', 'on', S.hookPos > 0.1);
  txt('flapTxt', `Flaps ${FLAP_NAMES[S.flapSel]}`);
  cls('flapTxt', 'on', S.flapSel > 0);
  txt('gAoa', `${S.gload.toFixed(1)} G · AoA ${Math.round(S.alpha / D2R)}°`);
  cls('gAoa', 'hot', S.gload > 7.5 || S.alpha > ALPHA_STALL * 0.9);
  txt('bank', `Bank ${Math.round(Math.abs(S.roll) / D2R)}° ${Math.abs(S.roll) < 0.02 ? '' : S.roll > 0 ? 'R' : 'L'}`);
  const t = running ? taskText() : '';
  if (t !== lastTask) { $('task').textContent = t; lastTask = t; }
  const note = running ? guidance() : '';
  if (note !== lastNote) { $('mapnote').textContent = note; lastNote = note; }
  let w = ''; hudWarn = '';
  if (running && S.phase === 'air') {
    const terr = terrainHeight(S.x + -Math.sin(S.yaw) * S.speed * 6, S.z + -Math.cos(S.yaw) * S.speed * 6);
    const [ns, nd] = nearestSite();
    if (S.alpha > ALPHA_STALL * 0.92 || S.speed < 42 - S.tef * 0.1) [w, hudWarn] = ['Stall. Push the nose down (↑) and add throttle.', 'STALL'];
    else if (terr > S.surf.h + 25 && S.alt < terr + 60) [w, hudWarn] = ['Terrain ahead. Pull up.', 'PULL UP'];
    else if (agl < 200 && Math.abs(S.roll) > 100 * D2R) [w, hudWarn] = ['Inverted and low. Roll upright.', 'ROLL'];
    else if (S.gload > 8.5) [w, hudWarn] = ['Over-G. Ease off the stick.', 'OVER-G'];
    else if (S.tookOff && !S.gear && agl < 180 && S.vs < 0) [w, hudWarn] = ['Gear up. Press G to lower it.', 'GEAR'];
    else if (S.tookOff && ns.kind === 'carrier' && nd < 3000 && !S.hook && agl < 400) [w, hudWarn] = ['Hook up. Press H to lower it.', 'HOOK'];
    else if (agl < 60 && S.vs < -7) [w, hudWarn] = ['Sinking fast. Pull up.', 'SINK RATE'];
    else if (agl < 40 && Math.abs(S.roll) > 20 * D2R) [w, hudWarn] = ['Level the wings.', 'WINGS'];
    else if (Math.hypot(S.x, S.z - 2500) > WORLD_LIMIT) w = 'Too far out. Turn back toward the airfields.';
    else if (S.flapSched) [w, hudWarn] = ['Flaps blown back to AUTO above 250 kt. Set AUTO with V, or slow down.', 'FLAP SCHED'];
  } else if (running && S.onGround && S.surf.type !== 'runway' && S.surf.type !== 'deck' && S.speed > 16) w = 'Taxi slower, under 30 kt.';
  else if (running && S.phase === 'rollout' && S.surf.type === 'deck' && !S.trap) [w, hudWarn] = ['Bolter. Full power, go around.', 'BOLTER'];
  if (!w && S.noticeT > 0) w = S.notice;
  if (w !== lastWarn) { $('warn').textContent = w; $('warn').classList.toggle('show', !!w); lastWarn = w; }
  drawMap();
}

/* ---------- render ---------- */
// Adaptive resolution: if frames run long for a couple of seconds, render fewer pixels (down to 60% of the
// normal resolution); when there's headroom again, step back up. The HUD is HTML and stays sharp either way.
const res = { ratio: MAX_RATIO, avg: 1 / 60, calm: 0, cool: 0 };
function adaptResolution(rawDt) {
  if (rawDt <= 0 || rawDt > 0.25) return;                    // tab switches and hitches aren't the renderer's fault
  res.avg += (rawDt - res.avg) * 0.05;
  res.cool -= rawDt;
  if (res.cool > 0) return;
  const min = Math.max(0.6, MAX_RATIO * 0.6);
  if (res.avg > 1 / 45 && res.ratio > min) { res.ratio = Math.max(min, res.ratio - 0.1); res.calm = 0; res.cool = 2; }
  else if (res.avg < 1 / 57) {
    res.calm += rawDt;
    if (res.calm > 6 && res.ratio < MAX_RATIO) { res.ratio = Math.min(MAX_RATIO, res.ratio + 0.1); res.calm = 0; res.cool = 2; }
    else return;
  } else { res.calm = 0; return; }
  renderer.setPixelRatio(res.ratio); resize();
}
function resize() {
  const w = innerWidth, h = innerHeight;
  renderer.setSize(w, h, false); camera.aspect = w / h; camera.updateProjectionMatrix();
}
addEventListener('resize', resize); resize();

const tmp = new THREE.Vector3(), look = new THREE.Vector3(), target = new THREE.Vector3();
const camOff = new THREE.Vector3();   // camera position relative to the jet, as of the last frame
const camUp = new THREE.Vector3(0, 1, 0), worldUp = new THREE.Vector3(0, 1, 0);
const headQ = new THREE.Quaternion(), headE = new THREE.Euler();

// Where the chase camera points: the direction of travel, eased so turns and loops show the jet moving.
const chase = { heading: 0, climb: 0 };
function updateChase(dt) {
  let hdg = S.yaw, climb = 0;
  if (!S.onGround && S.v) {
    const h = Math.hypot(S.v.x, S.v.z), sp = S.v.length();
    if (h > 12 && h > sp * 0.25) hdg = Math.atan2(-S.v.x, -S.v.z);
    else hdg = chase.heading;                          // near-vertical: hold the last heading
    climb = clamp(Math.asin(clamp(S.v.y / Math.max(sp, 1), -1, 1)), -0.6, 0.6);
  }
  if (camInit) { chase.heading = hdg; chase.climb = climb; return; }
  let d = hdg - chase.heading;
  d = Math.atan2(Math.sin(d), Math.cos(d));
  chase.heading += d * (1 - Math.exp(-dt * 2.2));
  chase.climb += (climb - chase.climb) * (1 - Math.exp(-dt * 1.8));
}

/* ---------- mouse camera: drag to look around, wheel to zoom, double-click to lock behind the jet ---------- */
const CHASE_DIST = 22;
const PIT_FOV = 60;
const look3 = { free: false, yaw: 0, pitch: 0.2, dist: CHASE_DIST, headYaw: 0, headPitch: 0, drag: null, pitFov: PIT_FOV };
const gl = $('gl');
const flying = () => !menuOpen() && !cardOpen();
gl.addEventListener('pointerdown', e => {
  if (!flying() || e.button !== 0) return;
  look3.drag = { x: e.clientX, y: e.clientY, moved: false };
  gl.setPointerCapture(e.pointerId);
});
gl.addEventListener('pointermove', e => {
  const d = look3.drag;
  if (!d) return;
  const dx = e.clientX - d.x, dy = e.clientY - d.y;
  if (!d.moved && Math.hypot(dx, dy) < 3) return;
  if (!d.moved && camMode === 0 && !look3.free) {
    // start orbiting from wherever the chase camera is now, so nothing jumps
    const off = tmp.copy(camera.position).sub(plane.position), r = Math.max(1, off.length());
    look3.pitch = Math.asin(clamp(off.y / r, -1, 1));
    look3.yaw = Math.atan2(off.x, off.z) - chase.heading;
    look3.dist = clamp(r, 8, 250);
  }
  d.moved = true; look3.free = true; gl.classList.add('dragging');
  d.x = e.clientX; d.y = e.clientY;
  if (camMode === 0) {
    look3.yaw -= dx * 0.006;
    look3.pitch = clamp(look3.pitch + dy * 0.005, -0.25, 1.45);
  } else {
    look3.headYaw = clamp(look3.headYaw - dx * 0.005, -2.6, 2.6);
    look3.headPitch = clamp(look3.headPitch - dy * 0.005, -0.9, 1.3);
  }
});
const endDrag = e => { if (look3.drag) { look3.drag = null; gl.classList.remove('dragging'); try { gl.releasePointerCapture(e.pointerId); } catch (_) {} } };
gl.addEventListener('pointerup', endDrag);
gl.addEventListener('pointercancel', endDrag);
gl.addEventListener('wheel', e => {
  if (!flying()) return;
  e.preventDefault();
  if (camMode === 0) look3.dist = clamp(look3.dist * Math.exp(e.deltaY * 0.0012), 8, 250);
  else look3.pitFov = clamp(look3.pitFov * Math.exp(e.deltaY * 0.0008), 30, 85);   // cockpit: zoom in on the panel or out for the view
}, { passive: false });
gl.addEventListener('dblclick', () => {
  if (!flying()) return;
  look3.free = false; look3.dist = CHASE_DIST; look3.pitFov = PIT_FOV;
});
/* ---------- the pilot's head: turns on the neck, leans to look behind, sags under G, shakes in buffet ---------- */
const NECK = new THREE.Vector3(0, -0.1, 0.09);                     // neck pivot, relative to the eye
const head = { eye: new THREE.Vector3(), g: 0, shake: new THREE.Vector3() };
function headPose(dt) {
  const yaw = look3.headYaw, pitch = look3.headPitch;
  // eye = neck + the neck-to-eye offset turned with the head
  head.eye.copy(NECK).negate().applyQuaternion(headQ).add(NECK).add(EYE);
  head.eye.x -= Math.sin(yaw) * 0.09 * Math.min(1, Math.abs(yaw) / 1.2);                 // lean toward the side you look to
  head.eye.z -= Math.max(0, -pitch) * 0.08; head.eye.y -= Math.max(0, -pitch) * 0.03;  // lean forward to look down
  const live = running && S.phase !== 'crashed';
  const gTarget = live && !S.onGround ? clamp((S.gload - 1) * 0.011, -0.03, 0.07) : 0;
  head.g += (gTarget - head.g) * Math.min(1, dt * 4);
  head.eye.y -= head.g;
  // buffet near the stall, and the runway rumbling through the wheels
  const buffet = live ? (!S.onGround ? clamp((S.alpha / ALPHA_STALL - 0.8) * 5, 0, 1) * 0.006 : clamp(S.speed / 70, 0, 1) * 0.0018) : 0;
  const t = clock * 31;
  head.shake.set(Math.sin(t * 1.3) + Math.sin(t * 2.9), Math.sin(t * 1.7 + 1) + Math.sin(t * 3.7), 0).multiplyScalar(buffet);
  head.eye.add(head.shake);
  head.eye.y = Math.min(head.eye.y, 1.13);                          // the canopy is right above you
}
let last = performance.now(), orbit = 0.6, clock = 0;
function frame(now) {
  const raw = (now - last) / 1000, dt = clamp(raw, 0, 0.05); last = now; clock += dt;   // the first rAF timestamp can predate `last`
  adaptResolution(raw);
  if (running) update(dt);

  plane.position.set(S.x, S.alt + GEAR, S.z);
  plane.quaternion.copy(S.q);
  jet.update(dt, { throttle: S.throttle, elev: clamp(S.elev, -1, 1), ail: clamp(S.ail, -1, 1), rud: clamp(S.rud, -1, 1), gearPos: S.gearPos, hookPos: S.hookPos, flap: S.tef, live: live() && running });

  updateChase(dt);
  let fov = 60;
  if (menuOpen() && !resumable) {
    // slow hero orbit around the jet (or the ship) while choosing
    orbit += dt * 0.07;
    const carrier = S.site.kind === 'carrier', r = carrier ? 75 : 24;
    camera.position.set(S.x + Math.cos(orbit) * r, S.alt + (carrier ? 30 : 5.5), S.z + Math.sin(orbit) * r);
    camera.up.set(0, 1, 0); camera.lookAt(S.x, S.alt + (carrier ? 6 : 2), S.z);
    camInit = true; fov = carrier ? 55 : 42;
  } else if (camMode === 0 && look3.free) {
    // free orbit around the jet: angles are relative to its heading, so the view turns with it
    // (the offset from the jet is what's eased, not the world position, so speed never stretches the distance)
    const a = chase.heading + look3.yaw, p = look3.pitch, d = look3.dist;
    tmp.set(Math.sin(a) * Math.cos(p), Math.sin(p), Math.cos(a) * Math.cos(p)).multiplyScalar(d);
    camOff.lerp(tmp, 1 - Math.exp(-dt * 14));
    camera.position.copy(plane.position).add(camOff);
    camera.position.y = Math.max(camera.position.y, surfaceAt(camera.position.x, camera.position.z).h + 1.5);
    camUp.lerp(worldUp, 1 - Math.exp(-dt * 5)).normalize();
    camera.up.copy(camUp);
    look.copy(plane.position); look.y += 1;
    camera.lookAt(look);
  } else if (camMode === 0) {
    // locked chase: a fixed following distance, whatever the speed or throttle. The camera keeps a level
    // horizon and only its direction (the eased flight path) lags, so the jet rolls, pitches and slides
    // around in the frame without ever drifting further back.
    const g = chase.climb;
    tmp.set(Math.sin(chase.heading) * Math.cos(g), -Math.sin(g), Math.cos(chase.heading) * Math.cos(g))
      .multiplyScalar(look3.dist).add(plane.position);
    tmp.y += 4.2;
    tmp.y = Math.max(tmp.y, surfaceAt(tmp.x, tmp.z).h + 1.8);
    camera.position.copy(tmp);
    if (camInit) { camUp.copy(worldUp); camInit = false; }
    camUp.lerp(worldUp, 1 - Math.exp(-dt * 5)).normalize();
    look.copy(plane.position); look.y += 1.2;
    camera.up.copy(camUp);
    camera.lookAt(look);
  } else {
    // cockpit: drag to turn your head, double-click to look ahead again, wheel to zoom
    if (!look3.free) { look3.headYaw *= Math.exp(-dt * 6); look3.headPitch *= Math.exp(-dt * 6); }
    headQ.setFromEuler(headE.set(look3.headPitch, look3.headYaw, 0, 'YXZ'));
    headPose(dt);
    camera.position.copy(head.eye).applyQuaternion(plane.quaternion).add(plane.position);
    camera.quaternion.copy(plane.quaternion).multiply(headQ);
    fov = look3.pitFov;
  }
  camOff.copy(camera.position).sub(plane.position);
  // Near plane as far out as the view allows: depth precision scales with it, and a close near plane makes
  // paint, taxiways and the coastline flicker against what's under them at a distance.
  const camAgl = camera.position.y - Math.max(WATER_Y, terrainHeight(camera.position.x, camera.position.z));
  const near = camMode === 1 && !(menuOpen() && !resumable) ? 0.5 : clamp(Math.min(camAgl * 0.25, look3.dist * 0.3), 1, 6);
  let proj = Math.abs(camera.near - near) > 0.05;
  if (proj) camera.near = near;
  if (Math.abs(camera.fov - fov) > 0.01) { camera.fov += (fov - camera.fov) * Math.min(1, dt * 3); proj = true; }
  if (proj) camera.updateProjectionMatrix();

  const inPit = camMode === 1 && !(menuOpen() && !resumable);       // the camera is in the seat
  jet.pilot.visible = jet.canopy.visible = !inPit;
  const nav = inPit ? navTarget() : null, brake = k('Space') && S.onGround;
  if (inPit) cockpit.update(dt, { S, position: plane.position, warn: hudWarn, brake, map: mapCv, target: nav.label });
  const cockpitHud = inPit && !menuOpen() && !cardOpen() && running;
  if (cockpitHud !== document.body.classList.contains('cockpit')) document.body.classList.toggle('cockpit', cockpitHud);
  if (cockpitHud && live()) {
    const combiner = cockpit.combCorners.map(v => v.clone().applyMatrix4(cockpit.root.matrixWorld));
    hud.draw(camera, S, { agl: S.alt - (S.surf ? S.surf.h : 0), mode: hudMode(), target: nav, warn: hudWarn, brake, combiner });
  } else hud.clear();

  target.set(S.x, S.alt, S.z);
  env.update(camera, target, dt);
  updateWorld(dt, clock, S.x, S.z);
  updateLandingAids(S.x, S.z, S.alt); updateHUD(); updateAudio();
  if (efb.open) efb.update(dt, { S, plan: S.plan, near: nearestSite()[0], fuel: S.fuel, time: S.time, depName: S.dep ? S.dep.end.name : '',
    taxi: S.route && S.routeSite ? S.route.map(p => toWorld(S.routeSite, p[0], p[1])) : null });
  renderer.clear();
  renderer.render(scene, camera);
  if (inPit) {
    pitCam.position.copy(camera.position); pitCam.quaternion.copy(camera.quaternion);
    if (pitCam.fov !== camera.fov || pitCam.aspect !== camera.aspect) { pitCam.fov = camera.fov; pitCam.aspect = camera.aspect; pitCam.updateProjectionMatrix(); }
    renderer.clearDepth();
    renderer.render(pitScene, pitCam);
  }
  requestAnimationFrame(frame);
}

buildMenu();
$('sens').addEventListener('input', e => setSens(e.target.value / 100));
setSens(settings.sens);
openMenu();
requestAnimationFrame(t => { frame(t); document.getElementById('loading')?.remove(); });
