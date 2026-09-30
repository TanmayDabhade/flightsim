// The cockpit interior, seen only from the pilot's seat. It lives in its own scene and is drawn in a second
// pass after the world (with the depth buffer cleared and a 2 cm near plane), so glass and switches inches
// from the eye don't cost the world any depth precision. Coordinates are the jet's: nose toward -z, metres.
import * as THREE from 'three';
import { WIN } from './hud.js';
import { rng } from './noise.js';

const D2R = Math.PI / 180;
export const EYE = new THREE.Vector3(0, 1.06, -4.05);
const lin = hex => new THREE.Color(hex).convertSRGBToLinear();
function canvas(w, h = w) { const c = document.createElement('canvas'); c.width = w; c.height = h; return c; }
function tex(c) { const t = new THREE.CanvasTexture(c); t.encoding = THREE.sRGBEncoding; t.anisotropy = 8; return t; }

// canopy bubble (matches the exterior canopy in jet.js): centre, and semi-axes across, up and along
const BUB = { y: 0.52, z: -3.8, a: 0.56, h: 0.68, l: 1.6 };
const bubbleAt = z => { const k = Math.sqrt(Math.max(0, 1 - ((z - BUB.z) / BUB.l) ** 2)); return { a: BUB.a * k, h: BUB.h * k }; };

// the HUD combiner: a glass plate half a metre ahead of the eye that exactly frames the HUD's field of view
const COMB_D = 0.5, COMB_Z = EYE.z - COMB_D;
const COMB = { x: COMB_D * Math.tan(WIN.az * D2R), y0: EYE.y + COMB_D * Math.tan(WIN.bottom * D2R), y1: EYE.y + COMB_D * Math.tan(WIN.top * D2R) };

const INK = '#e8e6dc', PANEL = '#353a3f', PANEL_DK = '#25292d';
const GREEN = '#7dff8c';

/* ---------- panel and console faces (painted once) ---------- */
// Panel face: 0.96 m x 0.56 m, local x from -0.48, y from 0 at the bottom edge.
const PW = 0.96, PH = 0.56, PPX = 1100;
const SCREENS = {
  lddi: { x: -0.245, y: 0.36, s: 0.15 },
  rddi: { x: 0.245, y: 0.36, s: 0.15 },
  ampcd: { x: 0, y: 0.155, s: 0.17 },
};
const UFC = { x: 0, y: 0.43, w: 0.2, h: 0.2 };
function panelFace() {
  const c = canvas(Math.round(PW * PPX), Math.round(PH * PPX)), g = c.getContext('2d'), R = rng(5);
  const X = x => (x + PW / 2) * PPX, Y = y => (PH - y) * PPX, M = m => m * PPX;
  g.fillStyle = PANEL; g.fillRect(0, 0, c.width, c.height);
  for (let i = 0; i < 9000; i++) { g.fillStyle = `rgba(${R() < 0.5 ? '0,0,0' : '255,255,255'},${R() * 0.035})`; g.fillRect(R() * c.width, R() * c.height, 2, 2); }
  const sub = (x, y, w, h) => {                                   // a sub-panel with screws
    g.fillStyle = PANEL_DK; g.fillRect(X(x - w / 2), Y(y + h / 2), M(w), M(h));
    g.strokeStyle = 'rgba(0,0,0,.6)'; g.lineWidth = 2; g.strokeRect(X(x - w / 2), Y(y + h / 2), M(w), M(h));
    g.fillStyle = '#6d747b';
    [[-1, -1], [1, -1], [1, 1], [-1, 1]].forEach(([a, b]) => { g.beginPath(); g.arc(X(x + a * (w / 2 - 0.007)), Y(y + b * (h / 2 - 0.007)), 3, 0, 7); g.fill(); });
  };
  const label = (s, x, y, size = 13, col = INK) => { g.fillStyle = col; g.font = `600 ${size}px "Barlow Condensed", sans-serif`; g.textAlign = 'center'; g.textBaseline = 'middle'; g.fillText(s, X(x), Y(y)); };
  // display bezels, with button legends
  for (const [k, s] of Object.entries(SCREENS)) {
    const b = s.s + 0.05;
    sub(s.x, s.y, b, b);
    g.fillStyle = '#0a0c0d'; g.fillRect(X(s.x - s.s / 2 - 0.004), Y(s.y + s.s / 2 + 0.004), M(s.s + 0.008), M(s.s + 0.008));
    const legends = k === 'ampcd' ? ['MAP', 'SCL', 'DCL', 'N-UP', 'TUP'] : k === 'lddi' ? ['ADI', 'ENG', 'FCS', 'BIT', 'CHK'] : ['SMS', 'FUEL', 'HSI', 'RDR', 'TAC'];
    for (let i = 0; i < 5; i++) {
      const t = (i - 2) / 5 * s.s;
      label(legends[i], s.x + t, s.y + s.s / 2 + 0.018, 11);
    }
  }
  // up-front control: scratchpad windows and keypad legends
  sub(UFC.x, UFC.y, UFC.w, UFC.h);
  label('UFC', UFC.x - UFC.w / 2 + 0.018, UFC.y + UFC.h / 2 - 0.012, 11);
  ['1', '2', '3', '4', '5', '6', '7', '8', '9', 'CLR', '0', 'ENT'].forEach((s, i) => label(s, UFC.x - 0.04 + (i % 3) * 0.04, UFC.y - 0.005 - Math.floor(i / 3) * 0.028 + 0.012, 11));
  // left: landing gear, flaps, lights
  sub(-0.395, 0.19, 0.12, 0.3); label('LDG GEAR', -0.395, 0.325, 13);
  ['L', 'N', 'R'].forEach((s, i) => label(s, -0.43 + i * 0.035, 0.265, 11));
  label('FLAPS', -0.395, 0.118, 12); label('AUTO  HALF  FULL', -0.395, 0.05, 10, '#b9c0c6');
  // right: standby instruments and the hook
  sub(0.395, 0.19, 0.12, 0.3); label('STBY', 0.395, 0.325, 13); label('HOOK', 0.395, 0.07, 12);
  // caution lights across the top
  sub(-0.3, 0.505, 0.14, 0.05); sub(0.3, 0.505, 0.14, 0.05);
  label('MASTER CAUTION', -0.3, 0.47, 10); label('L FIRE     APU     R FIRE', 0.3, 0.47, 10);
  sub(-0.395, 0.425, 0.12, 0.055); sub(0.395, 0.425, 0.12, 0.055);
  label('MASTER ARM', -0.395, 0.445, 10); label('SPIN   RECOVERY', 0.395, 0.445, 10);
  return tex(c);
}
// Consoles: 0.22 m wide, 1.3 m long, painted as rows of sub-panels.
const CW = 0.22, CL = 1.3, CPX = 800;
const CONSOLE_PANELS = {
  left: [['FUEL', 0.16], ['COMM', 0.2], ['EXT LT', 0.16], ['THROTTLE', 0.36], ['APU', 0.14], ['FCS', 0.16]],
  right: [['ECS', 0.18], ['DEFOG', 0.14], ['INT LT', 0.18], ['SNSR', 0.2], ['KY-58', 0.16], ['OXY', 0.14], ['CANOPY', 0.16]],
};
function consoleFace(side, controls) {
  const c = canvas(Math.round(CW * CPX), Math.round(CL * CPX)), g = c.getContext('2d'), R = rng(side === 'left' ? 17 : 23);
  g.fillStyle = PANEL_DK; g.fillRect(0, 0, c.width, c.height);
  let z = 0.02;
  for (const [name, len] of CONSOLE_PANELS[side]) {
    const y0 = z * CPX, h = (len - 0.012) * CPX;
    g.fillStyle = PANEL; g.fillRect(8, y0, c.width - 16, h);
    g.strokeStyle = 'rgba(0,0,0,.55)'; g.lineWidth = 2; g.strokeRect(8, y0, c.width - 16, h);
    g.fillStyle = INK; g.font = '600 16px "Barlow Condensed", sans-serif'; g.textAlign = 'center'; g.fillText(name, c.width / 2, y0 + 16);
    if (name !== 'THROTTLE') {
      const n = 2 + Math.floor(R() * 3);
      for (let i = 0; i < n; i++) {
        const u = (i + 0.5) / n, v = 0.45 + R() * 0.35;
        const px = 16 + u * (c.width - 32), py = y0 + v * h;
        const knob = R() < 0.4;
        controls.push({ u: px / c.width, v: py / c.height, knob });
        g.fillStyle = '#c9ccc9'; g.font = '500 11px "Barlow Condensed", sans-serif';
        g.fillText(['ON', 'OFF', 'AUTO', 'NORM', 'TEST', 'VOL', 'BRT', 'MODE'][Math.floor(R() * 8)], px, py - 16);
      }
    } else {                                                          // the throttle quadrant's slot
      g.fillStyle = '#0d0f10'; g.fillRect(c.width * 0.42, y0 + 30, c.width * 0.16, h - 50);
      g.fillStyle = INK; g.font = '600 12px "Barlow Condensed", sans-serif';
      ['MAX', 'MIL', 'IDLE', 'OFF'].forEach((s, i) => g.fillText(s, c.width * 0.22, y0 + 44 + i * (h - 70) / 3));
    }
    z += len;
  }
  return tex(c);
}

/* ---------- the live displays ---------- */
function screen(size = 256) {
  const c = canvas(size), t = tex(c);
  return { c, g: c.getContext('2d'), t, mat: new THREE.MeshBasicMaterial({ map: t, toneMapped: false }) };
}
function drawText(g, s, x, y, size = 15, align = 'center', col = GREEN) {
  g.fillStyle = col; g.font = `600 ${size}px "Barlow Condensed", sans-serif`; g.textAlign = align; g.textBaseline = 'middle'; g.fillText(s, x, y);
}
function drawADI(g, W, st) {                                       // left DDI: attitude with speed and altitude
  const { S } = st, c = W / 2;
  g.save(); g.fillStyle = '#020403'; g.fillRect(0, 0, W, W);
  g.beginPath(); g.arc(c, c + 6, 78, 0, 7); g.clip();
  g.translate(c, c + 6); g.rotate(-S.roll);
  const ppd = 3.2, off = S.pitch / D2R * ppd;
  g.fillStyle = '#1f5f8f'; g.fillRect(-200, -400 + off, 400, 400);
  g.fillStyle = '#5a3d1f'; g.fillRect(-200, off, 400, 400);
  g.strokeStyle = '#f2f2f2'; g.lineWidth = 2; g.beginPath(); g.moveTo(-200, off); g.lineTo(200, off); g.stroke();
  g.lineWidth = 1.5; g.font = '600 12px "Barlow Condensed", sans-serif'; g.fillStyle = '#f2f2f2'; g.textAlign = 'left'; g.textBaseline = 'middle';
  for (let p = -30; p <= 30; p += 10) {
    if (!p) continue;
    const y = off - p * ppd; g.beginPath(); g.moveTo(-22, y); g.lineTo(22, y); g.stroke(); g.fillText(String(Math.abs(p)), 26, y);
  }
  g.restore();
  g.strokeStyle = '#ffcc33'; g.lineWidth = 3;
  g.beginPath(); g.moveTo(c - 40, c + 6); g.lineTo(c - 12, c + 6); g.lineTo(c - 6, c + 12); g.moveTo(c + 40, c + 6); g.lineTo(c + 12, c + 6); g.lineTo(c + 6, c + 12); g.stroke();
  drawText(g, String(Math.round(S.speed * 1.944)), 30, 30, 20, 'center');
  drawText(g, String(Math.round(S.alt * 3.281)), W - 34, 30, 20, 'center');
  drawText(g, 'KCAS', 30, 48, 11); drawText(g, 'ALT', W - 34, 48, 11);
  const hdg = Math.round(((-S.yaw / D2R) % 360 + 360) % 360);
  drawText(g, String(hdg).padStart(3, '0'), c, 16, 17);
  drawText(g, `α ${(S.alpha / D2R).toFixed(1)}   G ${S.gload.toFixed(1)}`, c, W - 14, 14);
}
function drawENG(g, W, st) {                                       // right DDI: engines, fuel and configuration
  const { S } = st, th = S.throttle, ab = th > 0.9;
  g.fillStyle = '#020403'; g.fillRect(0, 0, W, W);
  drawText(g, 'ENG', W / 2, 14, 15);
  const rpm = Math.round(62 + th * 38), egt = Math.round(380 + th * 480 + (ab ? 60 : 0)), ff = Math.round(900 + th * 9000 + (ab ? 18000 : 0));
  [['RPM', rpm, rpm / 102], ['EGT', egt, egt / 950], ['FF', ff, ff / 30000]].forEach(([k, v, f], i) => {
    const y = 42 + i * 44;
    drawText(g, k, 22, y, 13, 'left');
    [0, 1].forEach(e => {
      const x = 70 + e * 92;
      g.strokeStyle = GREEN; g.lineWidth = 1.5; g.strokeRect(x, y - 7, 78, 14);
      g.fillStyle = GREEN; g.fillRect(x + 1, y - 6, 76 * Math.min(1, f), 12);
      drawText(g, String(v), x + 39, y + 16, 13);
    });
  });
  drawText(g, `FUEL ${st.fuel.toFixed(1)}K LB   ${ab ? 'AB' : th > 0.02 ? 'MIL' : 'IDLE'}`, W / 2, 178, 14);
  const gear = S.gearPos > 0.97 ? 'DOWN' : S.gearPos < 0.03 ? 'UP' : 'TRANSIT';
  drawText(g, `GEAR ${gear}   HOOK ${S.hookPos > 0.9 ? 'DN' : 'UP'}`, W / 2, 204, 14, 'center', S.gearPos > 0.03 && S.gearPos < 0.97 ? '#ffcc33' : GREEN);
  drawText(g, `FLAPS ${['AUTO', 'HALF', 'FULL'][S.flapSel]} ${Math.round(S.tef)}°   BRK ${st.brake ? 'ON' : 'OFF'}`, W / 2, 228, 14, 'center', S.flapSched ? '#ffcc33' : GREEN);
}
function drawMAP(g, W, st) {                                       // centre display: the moving map from the HUD
  g.fillStyle = '#020403'; g.fillRect(0, 0, W, W);
  if (st.map) g.drawImage(st.map, 18, 26, W - 36, W - 36);
  drawText(g, 'TSD', 22, 12, 13, 'left'); drawText(g, st.target ? st.target : '', W - 12, 12, 13, 'right');
}
function drawSTBY(g, W, H, st) {                                   // standby airspeed, altimeter and attitude
  const { S } = st;
  g.fillStyle = PANEL_DK; g.fillRect(0, 0, W, H);
  const dial = (cy, frac, txt) => {
    const cx = W / 2, r = W * 0.42;
    g.fillStyle = '#0b0c0d'; g.beginPath(); g.arc(cx, cy, r, 0, 7); g.fill();
    g.strokeStyle = '#d8d8d0'; g.lineWidth = 2;
    for (let i = 0; i < 10; i++) { const a = i / 10 * Math.PI * 2; g.beginPath(); g.moveTo(cx + Math.sin(a) * r * 0.78, cy - Math.cos(a) * r * 0.78); g.lineTo(cx + Math.sin(a) * r * 0.95, cy - Math.cos(a) * r * 0.95); g.stroke(); }
    const a = frac * Math.PI * 2; g.strokeStyle = '#ffffff'; g.lineWidth = 3;
    g.beginPath(); g.moveTo(cx, cy); g.lineTo(cx + Math.sin(a) * r * 0.8, cy - Math.cos(a) * r * 0.8); g.stroke();
    drawText(g, txt, cx, cy + r * 0.45, 13, 'center', '#e8e6dc');
  };
  dial(H * 0.18, S.speed * 1.944 / 800, 'KT');
  dial(H * 0.5, (S.alt * 3.281 % 1000) / 1000, 'ALT');
  // attitude ball
  const cx = W / 2, cy = H * 0.82, r = W * 0.42;
  g.save(); g.beginPath(); g.arc(cx, cy, r, 0, 7); g.clip();
  g.translate(cx, cy); g.rotate(-S.roll);
  const off = S.pitch / D2R * 1.4;
  g.fillStyle = '#e8e6dc'; g.fillRect(-r * 2, -r * 2 + off, r * 4, r * 2);
  g.fillStyle = '#1b1b1b'; g.fillRect(-r * 2, off, r * 4, r * 2);
  g.restore();
  g.strokeStyle = '#ff9a1a'; g.lineWidth = 3; g.beginPath(); g.moveTo(cx - r * 0.6, cy); g.lineTo(cx + r * 0.6, cy); g.stroke();
}

/* ---------- builder ---------- */
export function buildCockpit(scene) {
  const root = new THREE.Group(); scene.add(root);
  const R = rng(31);
  const mat = (hex, rough = 0.8, metal = 0.1, extra = {}) => new THREE.MeshStandardMaterial({ color: lin(hex), roughness: rough, metalness: metal, ...extra });
  const M = {
    panel: mat(0x353a3f, 0.85), dark: mat(0x1f2225, 0.85), black: mat(0x0e0f10, 0.6),
    frame: mat(0x6f777e, 0.5, 0.4), metal: mat(0xa7adb2, 0.35, 0.8), rubber: mat(0x151617, 0.95),
    seat: mat(0x3d4630, 0.9), cushion: mat(0x2c2f24, 0.95), suit: mat(0x55603f, 0.92), glove: mat(0x2a2521, 0.8),
    yellow: mat(0xf2c230, 0.6), knob: mat(0x151515, 0.5, 0.2), toggle: mat(0xc8ccd0, 0.3, 0.8), key: mat(0x2a2d31, 0.6),
    boot: mat(0x1a1715, 0.7),
  };
  const put = (geo, m, x = 0, y = 0, z = 0, parent = root) => { const o = new THREE.Mesh(geo, m); o.position.set(x, y, z); parent.add(o); return o; };
  const box = (w, h, d, m, x, y, z, parent) => put(new THREE.BoxGeometry(w, h, d), m, x, y, z, parent);
  const limb = (a, b, r, m, parent = root) => {                   // a cylinder from a to b
    const d = new THREE.Vector3().subVectors(b, a), o = put(new THREE.CylinderGeometry(r, r * 0.9, d.length(), 10), m, 0, 0, 0, parent);
    o.position.copy(a).addScaledVector(d, 0.5); o.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), d.normalize()); return o;
  };
  const V = (x, y, z) => new THREE.Vector3(x, y, z);

  /* tub: floor, side walls, sills, footwell and rear bulkhead (closes every view below the canopy rail) */
  box(1.0, 0.02, 1.9, M.dark, 0, -0.2, -4.05);
  [-1, 1].forEach(s => {
    box(0.03, 0.8, 1.9, M.panel, s * 0.5, 0.17, -4.05);
    box(0.08, 0.035, 1.9, M.frame, s * 0.52, 0.56, -4.05);                  // canopy rail
  });
  box(1.0, 0.55, 0.03, M.dark, 0, 0.07, -5.0);
  box(1.0, 0.8, 0.03, M.dark, 0, 0.17, -3.1);

  /* consoles, with switches and knobs */
  const controls = { left: [], right: [] };
  ['left', 'right'].forEach(side => {
    const s = side === 'left' ? -1 : 1, cx = s * 0.37, cz = -4.62 + CL / 2;
    box(CW, 0.58, CL, M.panel, cx, 0.1, cz);
    const top = put(new THREE.PlaneGeometry(CW, CL), new THREE.MeshStandardMaterial({ map: consoleFace(side, controls[side]), roughness: 0.8 }), cx, 0.392, cz);
    top.rotation.x = -Math.PI / 2;
    const tg = new THREE.CylinderGeometry(0.004, 0.004, 0.03, 6), kg = new THREE.CylinderGeometry(0.014, 0.016, 0.018, 16);
    controls[side].forEach(({ u, v, knob }) => {
      const x = cx - CW / 2 + u * CW, z = cz - CL / 2 + v * CL;
      if (knob) put(kg, M.knob, x, 0.402, z);
      else { const t = put(tg, M.toggle, x, 0.405, z); t.rotation.x = R() < 0.5 ? 0.35 : -0.35; }
    });
  });

  /* instrument panel, tilted away at the top */
  const panel = new THREE.Group(); panel.position.set(0, 0.28, -4.67); panel.rotation.x = -15 * D2R; root.add(panel);
  put(new THREE.PlaneGeometry(PW, PH), new THREE.MeshStandardMaterial({ map: panelFace(), roughness: 0.8 }), 0, PH / 2, 0, panel);
  box(PW, PH, 0.04, M.dark, 0, PH / 2, -0.021, panel);
  const P = (x, y, z = 0) => V(x, y, z);                              // panel-local point
  // live displays
  const disp = { lddi: screen(), rddi: screen(), ampcd: screen() };
  for (const [k, s] of Object.entries(SCREENS)) put(new THREE.PlaneGeometry(s.s, s.s), disp[k].mat, s.x, s.y, 0.002, panel);
  // bezel pushbuttons
  const btnGeo = new THREE.BoxGeometry(0.016, 0.011, 0.008), btns = [];
  for (const s of Object.values(SCREENS)) for (let i = 0; i < 5; i++) {
    const t = (i - 2) / 5 * s.s, e = s.s / 2 + 0.013;
    btns.push(P(s.x + t, s.y + e), P(s.x + t, s.y - e), P(s.x - e, s.y + t), P(s.x + e, s.y + t));
  }
  // UFC keypad
  for (let i = 0; i < 12; i++) btns.push(P(UFC.x - 0.04 + (i % 3) * 0.04, UFC.y - 0.005 - Math.floor(i / 3) * 0.028));
  const bm = new THREE.InstancedMesh(btnGeo, M.key, btns.length), dd = new THREE.Object3D();
  btns.forEach((p, i) => { dd.position.set(p.x, p.y, 0.004); dd.updateMatrix(); bm.setMatrixAt(i, dd.matrix); });
  panel.add(bm);
  // UFC scratchpad: a small live display
  const pad = screen(128);
  const padMesh = put(new THREE.PlaneGeometry(0.15, 0.03), pad.mat, UFC.x, UFC.y + 0.065, 0.002, panel);
  pad.c.height = 26; pad.t.needsUpdate = true; void padMesh;
  // standby instruments
  const stby = { c: canvas(96, 256) }; stby.g = stby.c.getContext('2d'); stby.t = tex(stby.c);
  put(new THREE.PlaneGeometry(0.075, 0.2), new THREE.MeshBasicMaterial({ map: stby.t, toneMapped: false }), 0.395, 0.18, 0.002, panel);
  // gear handle (a wheel-shaped knob on a lever) and its three lights
  const gearPivot = new THREE.Group(); gearPivot.position.set(-0.395, 0.2, 0.01); panel.add(gearPivot);
  box(0.012, 0.09, 0.012, M.metal, 0, 0, 0.02, gearPivot).position.set(0, 0.045, 0.02);
  const wheel = put(new THREE.CylinderGeometry(0.02, 0.02, 0.014, 20), M.toggle, 0, 0.09, 0.03, gearPivot); wheel.rotation.x = Math.PI / 2;
  const lampGeo = new THREE.PlaneGeometry(0.022, 0.016);
  const gearLamps = [0, 1, 2].map(i => put(lampGeo, new THREE.MeshBasicMaterial({ color: 0x0c1a0c, toneMapped: false }), -0.43 + i * 0.035, 0.29, 0.003, panel));
  // flap switch: a toggle that leans toward AUTO, HALF or FULL on the legend under it
  const flapPivot = new THREE.Group(); flapPivot.position.set(-0.395, 0.093, 0.004); panel.add(flapPivot);
  put(new THREE.CylinderGeometry(0.009, 0.009, 0.006, 16), M.metal, 0, 0, 0, flapPivot).rotation.x = Math.PI / 2;
  const flapLever = new THREE.Group(); flapPivot.add(flapLever);
  limb(V(0, 0, 0.003), V(0, -0.028, 0.016), 0.0035, M.toggle, flapLever);
  // hook handle
  const hookPivot = new THREE.Group(); hookPivot.position.set(0.395, 0.1, 0.01); panel.add(hookPivot);
  box(0.03, 0.012, 0.012, M.metal, 0, 0, 0.02, hookPivot);
  box(0.03, 0.018, 0.018, M.yellow, 0.02, 0, 0.03, hookPivot);
  // caution lights
  const lamp = (x, y, w, h, off) => put(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: off, toneMapped: false }), x, y, 0.003, panel);
  const caution = lamp(-0.3, 0.505, 0.12, 0.03, 0x1e1606);
  const fires = [lamp(0.255, 0.505, 0.035, 0.026, 0x1c0606), lamp(0.345, 0.505, 0.035, 0.026, 0x1c0606)];
  lamp(0.3, 0.505, 0.03, 0.026, 0x0b0b0b);
  const armLamp = lamp(-0.395, 0.42, 0.05, 0.022, 0x0f140f);
  void fires; void armLamp;

  /* glare shield (tapered to fit under the windscreen), side bolsters, and the HUD */
  const gs = new THREE.Shape();
  gs.moveTo(-0.36, 0); gs.lineTo(0.36, 0); gs.lineTo(0.19, 0.38); gs.lineTo(-0.19, 0.38); gs.closePath();
  const gsGeo = new THREE.ExtrudeGeometry(gs, { depth: 0.06, bevelEnabled: false });
  gsGeo.rotateX(-Math.PI / 2); gsGeo.translate(0, 0.84, 0);             // shape y becomes -z (forward), extrusion goes up to 0.90
  const glare = put(gsGeo, M.black, 0, 0, -4.62); void glare;
  const lip = put(new THREE.CylinderGeometry(0.028, 0.028, 0.72, 12), M.rubber, 0, 0.872, -4.62); lip.rotation.z = Math.PI / 2;
  [-1, 1].forEach(s => box(0.12, 0.26, 0.34, M.dark, s * 0.42, 0.65, -4.79));      // side bolsters, kept under the glass
  // HUD: projector housing under the combiner, side posts and the combiner glass
  box(COMB.x * 1.7, 0.06, 0.3, M.black, 0, COMB.y0 - 0.03, COMB_Z - 0.1);
  box(COMB.x * 1.5, 0.012, 0.06, M.dark, 0, COMB.y0 - 0.002, COMB_Z + 0.03);   // control panel face
  [-1, 1].forEach(s => limb(V(s * (COMB.x + 0.008), COMB.y0 - 0.01, COMB_Z), V(s * (COMB.x + 0.008), COMB.y1 + 0.004, COMB_Z - 0.02), 0.0045, M.black));
  const combGlass = new THREE.MeshStandardMaterial({ color: lin(0x9fe8b0), roughness: 0.04, metalness: 0.9, transparent: true, opacity: 0.1, depthWrite: false, side: THREE.DoubleSide });
  const comb = put(new THREE.PlaneGeometry(COMB.x * 2, COMB.y1 - COMB.y0), combGlass, 0, (COMB.y0 + COMB.y1) / 2, COMB_Z);
  comb.renderOrder = 3;
  const combCorners = [V(-COMB.x, COMB.y1, COMB_Z), V(COMB.x, COMB.y1, COMB_Z), V(COMB.x, COMB.y0, COMB_Z), V(-COMB.x, COMB.y0, COMB_Z)];

  /* canopy: windscreen arch with mirrors, rear arch, side bows, and the glass */
  const arch = (z, r) => {
    const { a, h } = bubbleAt(z);
    const o = put(new THREE.TorusGeometry(1, r, 8, 40, Math.PI), M.frame, 0, BUB.y, z); o.scale.set(a - r, h - r, 1); return { a, h };
  };
  const wa = -4.42, w = arch(wa, 0.022); arch(-3.25, 0.03);
  [-1, 1].forEach(s => {                                               // windscreen side bows
    const z1 = -4.98, b = bubbleAt(z1), ang = 48 * D2R;
    limb(V(s * (w.a - 0.02) * Math.cos(ang), BUB.y + (w.h - 0.02) * Math.sin(ang), wa), V(s * (b.a - 0.02) * Math.cos(ang), BUB.y + (b.h - 0.02) * Math.sin(ang), z1), 0.012, M.frame);
  });
  [-1, 1].forEach(s => {                                               // rear-view mirrors on the arch, out to the sides
    const th = 62 * D2R, x = s * (w.a - 0.045) * Math.cos(th), y = BUB.y + (w.h - 0.045) * Math.sin(th);
    const m = box(0.065, 0.028, 0.006, M.metal, x, y, wa + 0.02); m.rotation.z = s * (th - Math.PI / 2); m.rotation.y = s * -0.3;
  });
  const glass = new THREE.MeshStandardMaterial({ color: lin(0xd8ecff), roughness: 0.03, metalness: 0.6, transparent: true, opacity: 0.07, envMapIntensity: 1.2, depthWrite: false, side: THREE.BackSide });
  const bubble = put(new THREE.SphereGeometry(1, 48, 20, 0, Math.PI * 2, 0, Math.PI / 2), glass, 0, BUB.y, BUB.z);
  bubble.scale.set(BUB.a, BUB.h, BUB.l); bubble.renderOrder = 2;

  /* ejection seat */
  const seat = new THREE.Group(); root.add(seat);
  box(0.42, 0.1, 0.46, M.cushion, 0, 0.27, -4.05, seat);
  box(0.46, 0.12, 0.5, M.seat, 0, 0.17, -4.03, seat);
  const back = new THREE.Group(); back.position.set(0, 0.3, -3.88); back.rotation.x = 17 * D2R; seat.add(back);   // reclined 17°
  box(0.4, 0.72, 0.1, M.cushion, 0, 0.36, 0, back);
  box(0.36, 0.34, 0.2, M.seat, 0, 0.9, 0.07, back);                   // headbox
  [-1, 1].forEach(s => box(0.035, 1.15, 0.08, M.dark, s * 0.225, 0.56, 0.05, back));
  const stripes = canvas(64, 64), sg = stripes.getContext('2d');
  sg.fillStyle = '#f2c230'; sg.fillRect(0, 0, 64, 64); sg.fillStyle = '#111'; for (let i = -64; i < 64; i += 16) { sg.beginPath(); sg.moveTo(i, 64); sg.lineTo(i + 8, 64); sg.lineTo(i + 72, 0); sg.lineTo(i + 64, 0); sg.fill(); }
  const handle = put(new THREE.TorusGeometry(0.05, 0.009, 8, 20, Math.PI), new THREE.MeshStandardMaterial({ map: tex(stripes), roughness: 0.6 }), 0, 0.3, -4.29, seat);
  handle.rotation.x = -Math.PI / 2 + 0.3;

  /* rudder pedals */
  const pedals = [-1, 1].map(s => box(0.08, 0.14, 0.02, M.metal, s * 0.15, -0.06, -4.78));

  /* stick */
  const stick = new THREE.Group(); stick.position.set(0, 0.02, -4.28); root.add(stick);
  put(new THREE.ConeGeometry(0.06, 0.1, 16), M.rubber, 0, 0.03, 0, stick);
  limb(V(0, 0, 0), V(0, 0.4, 0.03), 0.012, M.dark, stick);
  const grip = box(0.04, 0.11, 0.05, M.black, 0, 0.45, 0.035, stick); grip.rotation.x = 0.2;
  box(0.012, 0.012, 0.012, M.toggle, 0, 0.51, 0.02, stick);

  /* throttles on the left console */
  const throttle = new THREE.Group(); throttle.position.set(-0.37, 0.39, -3.95); root.add(throttle);
  [-1, 1].forEach(s => limb(V(s * 0.018, 0, 0), V(s * 0.018, 0.08, -0.02), 0.008, M.metal, throttle));
  const tgrip = box(0.07, 0.05, 0.1, M.black, 0, 0.1, -0.03, throttle); tgrip.rotation.x = -0.2;

  /* the pilot: legs, boots, and gloved hands on the stick and throttle */
  const suit = new THREE.Group(); root.add(suit);
  [-1, 1].forEach(s => {
    const hip = V(s * 0.1, 0.36, -3.95), knee = V(s * 0.13, 0.45, -4.36), ankle = V(s * 0.15, -0.07, -4.66);
    limb(hip, knee, 0.075, M.suit, suit); limb(knee, ankle, 0.055, M.suit, suit);
    put(new THREE.SphereGeometry(0.062, 12, 10), M.suit, knee.x, knee.y, knee.z, suit);
    box(0.1, 0.1, 0.24, M.boot, ankle.x, ankle.y - 0.03, ankle.z - 0.07, suit);
  });
  put(new THREE.SphereGeometry(0.045, 12, 10), M.glove, 0, 0.47, 0.06, stick).scale.set(1, 1.3, 1.2);
  put(new THREE.SphereGeometry(0.045, 12, 10), M.glove, 0.01, 0.12, 0.0, throttle).scale.set(1.2, 1, 1.4);
  // forearms ride with the stick and throttle, so the hands never come apart from them
  limb(V(0.01, 0.44, 0.07), V(0.2, 0.48, 0.46), 0.045, M.suit, stick);
  limb(V(0.01, 0.12, 0.02), V(0.11, 0.16, 0.28), 0.045, M.suit, throttle);

  /* lighting inside: the scene's sky light via its environment map, and a sun matching the world's */
  const sun = new THREE.DirectionalLight(new THREE.Color(0xfff2e0).convertSRGBToLinear(), 1.6);
  const ambient = new THREE.HemisphereLight(0xbfd6ff, 0x3a3226, 0.35);
  scene.add(sun, sun.target, ambient);

  /* ---------- per frame ---------- */
  let redraw = 0;
  const pads = { last: '' };
  return {
    root, combCorners,
    setSun(dir) { sun.position.copy(dir).multiplyScalar(10); sun.target.position.set(0, 0, 0); },
    update(dt, st) {
      const { S } = st;
      root.position.copy(st.position); root.quaternion.copy(S.q);
      root.updateMatrixWorld(true);
      stick.rotation.set(S.elev * 0.22, 0, -S.ail * 0.22);
      throttle.position.z = -3.95 - S.throttle * 0.2;
      pedals[0].position.z = -4.78 + S.rud * 0.04; pedals[1].position.z = -4.78 - S.rud * 0.04;
      gearPivot.rotation.x = (1 - S.gearPos) * 0.9;
      hookPivot.rotation.z = S.hookPos * -0.6;
      flapLever.rotation.z += ([-0.75, 0, 0.75][S.flapSel] - flapLever.rotation.z) * Math.min(1, dt * 20);
      const transit = S.gearPos > 0.03 && S.gearPos < 0.97;
      gearLamps.forEach(l => l.material.color.setHex(S.gearPos > 0.97 ? 0x3cff5a : transit ? 0xff3322 : 0x0c1a0c));
      caution.material.color.setHex(st.warn && (performance.now() % 700) < 450 ? 0xffb020 : 0x1e1606);
      redraw -= dt;
      if (redraw > 0) return;
      redraw = 0.1;                                                      // displays refresh at 10 Hz
      const d = { ...st, fuel: S.fuel };
      drawADI(disp.lddi.g, 256, d); disp.lddi.t.needsUpdate = true;
      drawENG(disp.rddi.g, 256, d); disp.rddi.t.needsUpdate = true;
      drawMAP(disp.ampcd.g, 256, d); disp.ampcd.t.needsUpdate = true;
      drawSTBY(stby.g, 96, 256, d); stby.t.needsUpdate = true;
      const scratch = st.target || '';
      if (scratch !== pads.last) {
        pads.last = scratch;
        pad.g.fillStyle = '#020403'; pad.g.fillRect(0, 0, 128, 26); drawText(pad.g, scratch, 64, 13, 16); pad.t.needsUpdate = true;
      }
    },
  };
}
