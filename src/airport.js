import * as THREE from 'three';
import { inRect, pavedLocal, toWorld } from './layout.js';
import { terrainHeight } from './terrain.js';
import { glowTexture } from './environment.js';
import { buildAirliner } from './jet.js';
import { rng } from './noise.js';
import { graphFor } from './taxi.js';

const lin = hex => new THREE.Color(hex).convertSRGBToLinear();
function canvas(w, h = w) { const c = document.createElement('canvas'); c.width = w; c.height = h; return c; }
let renderer;
function tex(c, { srgb = true, repeat = false } = {}) {
  const t = new THREE.CanvasTexture(c);
  if (srgb) t.encoding = THREE.sRGBEncoding;
  if (repeat) t.wrapS = t.wrapT = THREE.RepeatWrapping;
  t.anisotropy = renderer.capabilities.getMaxAnisotropy();
  return t;
}

/* ---------- procedural surface textures ---------- */
function asphaltCanvas(base, seed) {
  const N = 512, c = canvas(N), g = c.getContext('2d'), R = rng(seed);
  g.fillStyle = base; g.fillRect(0, 0, N, N);
  for (let i = 0; i < 38000; i++) {
    const v = R() < 0.5 ? 255 : 0;
    g.fillStyle = `rgba(${v},${v},${v},${0.03 + R() * 0.07})`; g.fillRect(R() * N, R() * N, 1 + R() * 1.5, 1 + R() * 1.5);
  }
  for (let i = 0; i < 18; i++) {                                     // patches and repairs
    g.fillStyle = `rgba(${R() < 0.6 ? '0,0,0' : '255,255,255'},${0.03 + R() * 0.05})`;
    g.fillRect(R() * N, R() * N, 30 + R() * 140, 20 + R() * 90);
  }
  g.strokeStyle = 'rgba(20,20,20,0.35)'; g.lineWidth = 1;          // cracks
  for (let i = 0; i < 10; i++) {
    let x = R() * N, y = R() * N; g.beginPath(); g.moveTo(x, y);
    for (let k = 0; k < 8; k++) { x += (R() - 0.5) * 40; y += (R() - 0.5) * 40; g.lineTo(x, y); }
    g.stroke();
  }
  return c;
}
function concreteCanvas() {
  const N = 512, c = canvas(N), g = c.getContext('2d'), R = rng(21);
  g.fillStyle = '#a6a49c'; g.fillRect(0, 0, N, N);
  for (let sx = 0; sx < 4; sx++) for (let sy = 0; sy < 4; sy++) {           // slabs with slightly different tone
    g.fillStyle = `rgba(${R() < 0.5 ? '0,0,0' : '255,255,255'},${R() * 0.06})`; g.fillRect(sx * 128, sy * 128, 128, 128);
  }
  for (let i = 0; i < 20000; i++) { g.fillStyle = `rgba(0,0,0,${R() * 0.06})`; g.fillRect(R() * N, R() * N, 1.5, 1.5); }
  for (let i = 0; i < 14; i++) {                                              // oil stains
    const x = R() * N, y = R() * N, r = 8 + R() * 30, gr = g.createRadialGradient(x, y, 0, x, y, r);
    gr.addColorStop(0, 'rgba(30,28,25,0.22)'); gr.addColorStop(1, 'rgba(30,28,25,0)'); g.fillStyle = gr; g.fillRect(x - r, y - r, r * 2, r * 2);
  }
  g.strokeStyle = 'rgba(40,40,40,0.55)'; g.lineWidth = 2;
  for (let k = 0; k <= 4; k++) { g.beginPath(); g.moveTo(k * 128, 0); g.lineTo(k * 128, N); g.stroke(); g.beginPath(); g.moveTo(0, k * 128); g.lineTo(N, k * 128); g.stroke(); }
  return c;
}
function paintCanvas() {
  const N = 256, c = canvas(N), g = c.getContext('2d'), R = rng(4);
  g.fillStyle = '#ffffff'; g.fillRect(0, 0, N, N);
  g.globalCompositeOperation = 'destination-out';
  for (let i = 0; i < 2600; i++) { g.fillStyle = `rgba(0,0,0,${R() * 0.5})`; g.fillRect(R() * N, R() * N, 1 + R() * 3, 1 + R() * 3); }
  return c;
}
function rubberCanvas() {
  const c = canvas(256, 1024), g = c.getContext('2d'), R = rng(9);
  for (let i = 0; i < 420; i++) {
    const x = 20 + R() * 216, y0 = R() * 700, len = 60 + R() * 300, a = (1 - y0 / 1024) * (0.05 + R() * 0.14);
    const gr = g.createLinearGradient(0, y0, 0, y0 + len);
    gr.addColorStop(0, `rgba(10,10,10,${a})`); gr.addColorStop(1, 'rgba(10,10,10,0)');
    g.fillStyle = gr; g.fillRect(x, y0, 2 + R() * 6, len);
  }
  return c;
}
function corrugatedCanvas(base) {
  const c = canvas(256, 64), g = c.getContext('2d');
  g.fillStyle = base; g.fillRect(0, 0, 256, 64);
  for (let x = 0; x < 256; x += 8) { g.fillStyle = 'rgba(0,0,0,0.12)'; g.fillRect(x, 0, 3, 64); g.fillStyle = 'rgba(255,255,255,0.08)'; g.fillRect(x + 4, 0, 2, 64); }
  return c;
}
function facadeCanvas(kind) {
  const c = canvas(256, 256), g = c.getContext('2d');
  if (kind === 'glass') {
    g.fillStyle = '#9aa8b0'; g.fillRect(0, 0, 256, 256);
    g.fillStyle = '#6d7c86'; for (let x = 0; x < 256; x += 32) g.fillRect(x, 0, 3, 256);
    for (let y = 0; y < 256; y += 64) g.fillRect(0, y, 256, 4);
  } else {
    g.fillStyle = '#d9d4c8'; g.fillRect(0, 0, 256, 256);
    g.fillStyle = '#34414a'; for (let y = 18; y < 256; y += 64) g.fillRect(0, y, 256, 26);
    g.fillStyle = '#c9c3b5'; for (let x = 0; x < 256; x += 32) for (let y = 18; y < 256; y += 64) g.fillRect(x, y, 3, 26);
  }
  return c;
}

let M = null;
function mats() {
  if (M) return M;
  const asphalt = tex(asphaltCanvas('#58585a', 1), { repeat: true }), taxi = tex(asphaltCanvas('#626264', 2), { repeat: true });
  const concrete = tex(concreteCanvas(), { repeat: true }), paint = tex(paintCanvas(), { repeat: true });
  const off = n => ({ polygonOffset: true, polygonOffsetFactor: -n, polygonOffsetUnits: -n * 2 });
  M = {
    runway: new THREE.MeshStandardMaterial({ map: asphalt, roughness: 0.92, ...off(2) }),
    taxi: new THREE.MeshStandardMaterial({ map: taxi, roughness: 0.9, ...off(2) }),
    apron: new THREE.MeshStandardMaterial({ map: concrete, roughness: 0.85, ...off(2) }),
    rubber: new THREE.MeshStandardMaterial({ map: tex(rubberCanvas()), transparent: true, depthWrite: false, roughness: 0.8, color: 0xffffff, ...off(3) }),
    white: new THREE.MeshStandardMaterial({ color: lin(0xeeede6), map: paint, transparent: true, roughness: 0.6, ...off(4) }),
    yellow: new THREE.MeshStandardMaterial({ color: lin(0xf0bf2c), map: paint, transparent: true, roughness: 0.6, ...off(4) }),
    concreteWall: new THREE.MeshStandardMaterial({ color: lin(0xd6d1c6), roughness: 0.85 }),
    roof: new THREE.MeshStandardMaterial({ color: lin(0x8f969c), roughness: 0.6, metalness: 0.4 }),
    dark: new THREE.MeshStandardMaterial({ color: lin(0x2b2f33), roughness: 0.7 }),
    metal: new THREE.MeshStandardMaterial({ color: lin(0xb9bec2), roughness: 0.4, metalness: 0.7 }),
    glass: new THREE.MeshStandardMaterial({ color: lin(0x3b5362), roughness: 0.05, metalness: 0.85, envMapIntensity: 1.3 }),
    orange: new THREE.MeshStandardMaterial({ color: lin(0xff6a1a), roughness: 0.6 }),
    glow: glowTexture(),
    paintTex: paint, concreteTex: concrete,
  };
  return M;
}

/* ---------- flat pieces in a site's local frame ---------- */
function worldUV(geo, tile) {
  const p = geo.attributes.position, uv = geo.attributes.uv;
  for (let i = 0; i < p.count; i++) uv.setXY(i, p.getX(i) / tile, p.getY(i) / tile);
  return geo;
}
function flat(parent, w, l, x, z, mat, y = 0.02, tile = 0) {
  const geo = new THREE.PlaneGeometry(w, l);
  if (tile) worldUV(geo, tile);
  const m = new THREE.Mesh(geo, mat);
  m.rotation.x = -Math.PI / 2; m.position.set(x, y, z); m.receiveShadow = true; parent.add(m); return m;
}
const flatRect = (p, r, mat, y, tile) => flat(p, r.x1 - r.x0, r.z1 - r.z0, (r.x0 + r.x1) / 2, (r.z0 + r.z1) / 2, mat, y, tile);
function flatSeg(p, ax, az, bx, bz, w, mat, y = 0.02, tile = 0) {
  const dx = bx - ax, dz = bz - az, len = Math.hypot(dx, dz);
  const m = flat(p, w, len, (ax + bx) / 2, (az + bz) / 2, mat, y, tile);
  m.rotation.z = Math.atan2(-dx, -dz); return m;
}
/** Glowing points (runway/taxi lights) plus small fixtures. */
function lights(parent, pts, color, size = 1.6, fixture = true) {
  if (!pts.length) return null;
  const geo = new THREE.BufferGeometry();
  geo.setAttribute('position', new THREE.Float32BufferAttribute(pts.flatMap(p => [p[0], p[2] ?? 0.45, p[1]]), 3));
  color = lin(color);
  const pm = new THREE.Points(geo, new THREE.PointsMaterial({ color, map: mats().glow, size, sizeAttenuation: true, transparent: true,
    depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: false }));
  parent.add(pm);
  if (fixture) {
    const im = new THREE.InstancedMesh(new THREE.CylinderGeometry(0.12, 0.15, 0.4, 6), new THREE.MeshBasicMaterial({ color, toneMapped: false }), pts.length);
    const d = new THREE.Object3D();
    pts.forEach((p, i) => { d.position.set(p[0], (p[2] ?? 0.45) - 0.2, p[1]); d.updateMatrix(); im.setMatrixAt(i, d.matrix); });
    parent.add(im);
  }
  return pm;
}
function textTexture(w, h, draw) { const c = canvas(w, h); draw(c.getContext('2d'), w, h); return tex(c); }

/* ---------- runways ---------- */
const approachLights = [];            // { end, sprite, bars: [[x,z,y]], group }
function buildRunway(g, s, rw) {
  const m = mats(), { x, z, len, w } = rw;
  flatRect(g, rw.rect, m.runway, 0.02, 30);
  for (let d = -len / 2 + 120; d < len / 2 - 100; d += 60) flat(g, 0.9, 30, x, z + d, m.white, 0.05);
  const bars = Math.floor((w / 2 - 4) / 4.5);
  rw.ends.forEach(e => {
    const sgn = -e.dir;                                                 // +1 for the +z end
    flat(g, 0.9, len - 10, x + sgn * (w / 2 - 1.5), z, m.white, 0.05);
    for (let i = 0; i < bars * 2; i++) {
      const bx = (i < bars ? -1 : 1) * (4 + (i % bars) * 4.5);
      flat(g, 2.4, 40, x + bx, z + sgn * (len / 2 - 30), m.white, 0.05);
    }
    flat(g, Math.min(9, w / 5), 55, x - w / 4.5, e.aimZ, m.white, 0.05);
    flat(g, Math.min(9, w / 5), 55, x + w / 4.5, e.aimZ, m.white, 0.05);
    // touchdown zone bars
    [150, 450, 600].forEach(dd => [-1, 1].forEach(k => flat(g, 1.8, 22, x + k * w / 4.5, z + sgn * (len / 2 - dd), m.white, 0.05)));
    // rubber deposits in the touchdown zone
    const rb = flat(g, w * 0.55, 800, x, z + sgn * (len / 2 - 520), m.rubber, 0.04);
    rb.rotation.z = sgn > 0 ? Math.PI : 0;
    // runway designator
    const num = e.name.slice(0, 2), sfx = e.name.slice(2);
    const t = textTexture(128, 256, (c, W, H) => {
      c.fillStyle = '#eeede6'; c.textAlign = 'center'; c.textBaseline = 'middle';
      c.font = '700 118px "Barlow Condensed", sans-serif'; c.fillText(num, W / 2, sfx ? 80 : H / 2);
      if (sfx) c.fillText(sfx, W / 2, 196);
      c.globalCompositeOperation = 'destination-out'; c.drawImage(m.paintTex.image, 0, 0, W, H);
    });
    const nm = flat(g, Math.min(12, w * 0.3), Math.min(24, w * 0.6), x, z + sgn * (len / 2 - 80),
      new THREE.MeshStandardMaterial({ map: t, transparent: true, roughness: 0.6, polygonOffset: true, polygonOffsetFactor: -4, polygonOffsetUnits: -8 }), 0.06);
    if (sgn < 0) nm.rotation.z = Math.PI;
    buildApproachLights(g, s, rw, e);
    buildPapi(g, e);
  });
  const edge = [], thr = [], ends = [];
  for (let d = -len / 2; d <= len / 2; d += 60) edge.push([x - w / 2 - 1, z + d], [x + w / 2 + 1, z + d]);
  for (let o = -w / 2; o <= w / 2; o += 3) { thr.push([x + o, z + len / 2 + 1.5], [x + o, z - len / 2 - 1.5]); ends.push([x + o, z + len / 2 - 0.5], [x + o, z - len / 2 + 0.5]); }
  lights(g, edge, 0xfff0c8, 2.2);
  lights(g, thr, 0x3cff7a, 2.0);
  lights(g, ends, 0xff3b30, 1.2, false);
  // windsock beside the main-direction threshold
  const e0 = rw.ends[0];
  const [wx, wz] = [x - w / 2 - 60, e0.aimZ + 150];
  const pole = new THREE.Mesh(new THREE.CylinderGeometry(0.1, 0.12, 7, 6), m.metal); pole.position.set(wx, 3.5, wz); g.add(pole);
  const sockG = new THREE.ConeGeometry(0.55, 3.6, 12, 1, true); sockG.rotateZ(Math.PI / 2); sockG.translate(-1.8, 0, 0);
  const sock = new THREE.Mesh(sockG, new THREE.MeshStandardMaterial({ map: textTexture(64, 16, (c) => { for (let i = 0; i < 5; i++) { c.fillStyle = i % 2 ? '#f4f2ec' : '#ff5a1a'; c.fillRect(i * 12.8, 0, 12.8, 16); } }), side: THREE.DoubleSide, roughness: 0.8 }));
  sock.position.set(wx, 6.6, wz); sock.rotation.y = 0.9; sock.rotation.z = -0.12; sock.castShadow = true; g.add(sock);
}

function buildApproachLights(g, s, rw, e) {
  const m = mats(), sgn = -e.dir, start = rw.z + sgn * rw.len / 2, pts = [], bars = [];
  const poleGeo = new THREE.CylinderGeometry(0.08, 0.1, 1, 5); poleGeo.translate(0, 0.5, 0);
  const poles = new THREE.InstancedMesh(poleGeo, m.metal, 32 * 3);
  const d = new THREE.Object3D(); let n = 0;
  for (let k = 1; k <= 30; k++) {
    const lz = start + sgn * k * 30, [wx, wz] = toWorld(s, rw.x, lz);
    const ground = Math.max(0, terrainHeight(wx, wz));
    const y = Math.max(ground + 0.8, 0.8 + (k * 30) * 0.004);
    const width = k === 10 ? 30 : 4.5;
    for (let o = -width / 2; o <= width / 2 + 0.01; o += width > 5 ? 1.5 : 1.125) pts.push([rw.x + o, lz, y]);
    bars.push([rw.x, lz, y]);
    if (y - ground > 1.2) [-1, 1].forEach(side => {
      if (n >= poles.count) return;
      d.position.set(rw.x + side * width / 2.2, ground, lz); d.scale.set(1, y - ground, 1); d.updateMatrix(); poles.setMatrixAt(n++, d.matrix);
    });
  }
  poles.count = n; g.add(poles);
  lights(g, pts, 0xfff6e6, 2.4, false);
  const sprite = new THREE.Sprite(new THREE.SpriteMaterial({ map: m.glow, color: 0xffffff, blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false, transparent: true }));
  sprite.scale.setScalar(9); g.add(sprite);
  approachLights.push({ end: e, sprite, bars });
}

export const papiSets = [];
function buildPapi(g, e) {
  const m = mats(), set = { end: e, lights: [] }, side = e.dir < 0 ? -1 : 1;
  for (let i = 0; i < 4; i++) {
    const x = e.rw.x + side * (e.rw.hw + 12 + i * 9);
    const box = new THREE.Mesh(new THREE.BoxGeometry(2.2, 1.1, 1.4), m.dark); box.position.set(x, 0.9, e.aimZ); box.castShadow = true; g.add(box);
    const face = new THREE.Mesh(new THREE.PlaneGeometry(1.6, 0.6), new THREE.MeshBasicMaterial({ color: 0xff3b30, toneMapped: false }));
    face.position.set(x, 0.95, e.aimZ - e.dir * 0.71); if (e.dir > 0) face.rotation.y = Math.PI; g.add(face);
    const glow = new THREE.Sprite(new THREE.SpriteMaterial({ map: m.glow, color: 0xff3b30, blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false, transparent: true }));
    glow.position.copy(face.position); glow.scale.setScalar(6); g.add(glow);
    set.lights.push({ face, glow });
  }
  papiSets.push(set);
}

/* ---------- taxiways ---------- */
const signCache = new Map();
function signTexture(taxi, rwy) {
  const key = taxi + '|' + rwy;
  if (!signCache.has(key)) signCache.set(key, textTexture(384, 96, (c, W, H) => {
    c.fillStyle = '#16171a'; c.fillRect(0, 0, 130, H);
    c.strokeStyle = '#f2c230'; c.lineWidth = 6; c.strokeRect(8, 8, 114, H - 16);
    c.fillStyle = '#c8261f'; c.fillRect(130, 0, W - 130, H);
    c.textAlign = 'center'; c.textBaseline = 'middle'; c.font = '700 60px "Barlow Condensed", sans-serif';
    c.fillStyle = '#f2c230'; c.fillText(taxi, 65, H / 2 + 3);
    c.fillStyle = '#ffffff'; c.fillText(rwy, 130 + (W - 130) / 2, H / 2 + 3);
  }));
  return signCache.get(key);
}
function buildTaxiways(g, s) {
  const m = mats();
  s.segs.forEach(sg => {
    flatSeg(g, sg.ax, sg.az, sg.bx, sg.bz, sg.w, m.taxi, 0.02, 30);
    flatSeg(g, sg.ax, sg.az, sg.bx, sg.bz, 0.5, m.yellow, 0.05);
    // edge lines
    const dx = sg.bx - sg.ax, dz = sg.bz - sg.az, l = Math.hypot(dx, dz), nx = -dz / l, nz = dx / l, o = sg.w / 2 - 0.6;
    [1, -1].forEach(k => flatSeg(g, sg.ax + nx * o * k, sg.az + nz * o * k, sg.bx + nx * o * k, sg.bz + nz * o * k, 0.25, m.yellow, 0.05));
  });
  s.joints.forEach(j => {
    if (s.rws.some(r => inRect(r.rect, j.x, j.z))) return;
    const geo = new THREE.CircleGeometry(j.r, 28); worldUV(geo, 30);
    const c = new THREE.Mesh(geo, m.taxi); c.rotation.x = -Math.PI / 2; c.position.set(j.x, 0.02, j.z); c.receiveShadow = true; g.add(c);
  });
  s.aprons.forEach(a => {
    flatRect(g, a, m.apron, 0.02, 20);
    // stand lead-in lines
  });
  // parking stands: yellow box, lead-in line from the taxiway, painted stand number
  graphFor(s).stands.forEach(({ st, entry }) => {
    const B = 9;
    [[-B, -B, B, -B], [B, -B, B, B], [B, B, -B, B], [-B, B, -B, -B]].forEach(([ax, az, bx, bz]) => flatSeg(g, st.x + ax, st.z + az, st.x + bx, st.z + bz, 0.5, m.yellow, 0.06));
    flatSeg(g, entry[0], entry[1], st.x, st.z, 0.4, m.yellow, 0.055);
    const t = textTexture(128, 128, (c, W, H) => {
      c.fillStyle = '#f0bf2c'; c.font = `700 ${st.id.length > 1 ? 70 : 96}px "Barlow Condensed", sans-serif`; c.textAlign = 'center'; c.textBaseline = 'middle';
      c.fillText(st.id, W / 2, H / 2 + 4);
    });
    const label = flat(g, 6, 6, st.x + (entry[0] < st.x ? B - 4 : -B + 4), st.z, new THREE.MeshStandardMaterial({ map: t, transparent: true, roughness: 0.6,
      polygonOffset: true, polygonOffsetFactor: -4, polygonOffsetUnits: -8 }), 0.07);
    label.rotation.z = entry[0] < st.x ? -Math.PI / 2 : Math.PI / 2;      // readable when taxiing in from the taxiway
  });

  const edge = [];
  s.segs.forEach(sg => {
    const dx = sg.bx - sg.ax, dz = sg.bz - sg.az, len = Math.hypot(dx, dz), nx = -dz / len, nz = dx / len, off = sg.w / 2 + 1;
    for (let d = 0; d <= len; d += 30) {
      const px = sg.ax + dx * d / len, pz = sg.az + dz * d / len;
      [[px + nx * off, pz + nz * off], [px - nx * off, pz - nz * off]].forEach(p => { if (!pavedLocal(s, p[0], p[1])) edge.push(p); });
    }
  });
  lights(g, edge, 0x3d7bff, 1.8);

  s.segs.forEach(sg => {
    [[sg.ax, sg.az, sg.bx, sg.bz], [sg.bx, sg.bz, sg.ax, sg.az]].forEach(([px, pz, qx, qz]) => {
      const rw = s.rws.find(r => inRect({ x0: r.rect.x0 - 3, x1: r.rect.x1 + 3, z0: r.rect.z0, z1: r.rect.z1 }, px, pz));
      if (!rw || qx === px) return;
      const D = rw.hw + 28, t = (Math.sign(qx - rw.x) * D - (px - rw.x)) / (qx - px);
      if (t <= 0 || t >= 1) return;
      const len = Math.hypot(qx - px, qz - pz), ux = (qx - px) / len, uz = (qz - pz) / len;
      const hx = px + (qx - px) * t, hz = pz + (qz - pz) * t, nx = -uz, nz = ux;
      [0, 1.2, 3.2, 4.4].forEach((o, k) => {
        const cx = hx + ux * o, cz = hz + uz * o;
        if (k < 2) flatSeg(g, cx - nx * sg.w / 2, cz - nz * sg.w / 2, cx + nx * sg.w / 2, cz + nz * sg.w / 2, 0.4, m.yellow, 0.06);
        else for (let q = -sg.w / 2; q < sg.w / 2; q += 2.2) flatSeg(g, cx + nx * q, cz + nz * q, cx + nx * (q + 1.2), cz + nz * (q + 1.2), 0.4, m.yellow, 0.06);
      });
      // stop-bar lights across the hold point
      const stop = []; for (let q = -sg.w / 2 + 1; q < sg.w / 2; q += 2.5) stop.push([hx + nx * q - ux * 1, hz + nz * q - uz * 1]);
      lights(g, stop, 0xff4a2a, 1.1, false);
      const lx = -uz, lz = ux, sx = hx + ux * 6 + lx * (sg.w / 2 + 6), sz = hz + uz * 6 + lz * (sg.w / 2 + 6);
      const face = new THREE.MeshStandardMaterial({ map: signTexture(sg.name, rw.name), roughness: 0.5, emissive: 0xffffff, emissiveMap: signTexture(sg.name, rw.name), emissiveIntensity: 0.15 });
      const side = new THREE.MeshStandardMaterial({ color: lin(0x16171a), roughness: 0.7 });
      const sign = new THREE.Mesh(new THREE.BoxGeometry(6, 1.5, 0.35), [side, side, side, side, face, face]);
      sign.position.set(sx, 1.4, sz); sign.rotation.y = Math.atan2(ux, uz); sign.castShadow = true; g.add(sign);
      [-2.2, 2.2].forEach(o => {
        const leg = new THREE.Mesh(new THREE.BoxGeometry(0.15, 0.7, 0.15), side);
        leg.position.set(sx + Math.cos(sign.rotation.y) * o, 0.35, sz - Math.sin(sign.rotation.y) * o); g.add(leg);
      });
    });
  });
}

/* ---------- buildings ---------- */
function buildBuildings(g, s, jet) {
  const m = mats();
  const put = (geo, mat, x, y, z) => { const o = new THREE.Mesh(geo, mat); o.position.set(x, y, z); o.castShadow = true; o.receiveShadow = true; g.add(o); return o; };
  const apronC = s.aprons.length ? s.aprons.map(a => [(a.x0 + a.x1) / 2, (a.z0 + a.z1) / 2]) : [[0, 0]];
  const R = rng(s.x | 0);
  (s.buildings || []).forEach(o => {
    if (o.type === 'hangar') {
      const [ax, az] = apronC.reduce((b, c) => Math.hypot(c[0] - o.x, c[1] - o.z) < Math.hypot(b[0] - o.x, b[1] - o.z) ? c : b);
      const alongX = Math.abs(ax - o.x) > Math.abs(az - o.z);            // door faces the apron along x
      const span = alongX ? o.d : o.w, depth = alongX ? o.w : o.d;
      const wallTex = tex(corrugatedCanvas('#bfc4c8'), { repeat: true }); wallTex.repeat.set(depth / 6, 1);
      const walls = put(new THREE.BoxGeometry(o.w, o.h, o.d), new THREE.MeshStandardMaterial({ map: wallTex, roughness: 0.55, metalness: 0.45 }), o.x, o.h / 2, o.z);
      void walls;
      const roofTex = tex(corrugatedCanvas('#9aa1a7'), { repeat: true }); roofTex.repeat.set(span / 4, depth / 30);
      // half-cylinder arch: axis along z, flattened, then turned to run along x when the door faces x
      const roofGeo = new THREE.CylinderGeometry(span / 2, span / 2, depth, 24, 1, true, -Math.PI / 2, Math.PI);
      roofGeo.rotateX(-Math.PI / 2); roofGeo.scale(1, 0.32, 1);
      if (alongX) roofGeo.rotateY(Math.PI / 2);
      put(roofGeo, new THREE.MeshStandardMaterial({ map: roofTex, roughness: 0.5, metalness: 0.5, side: THREE.DoubleSide }), o.x, o.h, o.z);
      // arched gable ends and the door
      const sx = alongX ? Math.sign(ax - o.x) : 0, sz = alongX ? 0 : Math.sign(az - o.z);
      const doorTex = tex(corrugatedCanvas('#7d868d'), { repeat: true }); doorTex.repeat.set(span / 8, 1);
      const door = put(new THREE.PlaneGeometry(span * 0.9, o.h * 0.92), new THREE.MeshStandardMaterial({ map: doorTex, roughness: 0.5, metalness: 0.5 }),
        o.x + sx * (o.w / 2 + 0.05), o.h * 0.46, o.z + sz * (o.d / 2 + 0.05));
      door.rotation.y = alongX ? sx * Math.PI / 2 : (sz > 0 ? 0 : Math.PI);
      [-1, 1].forEach(k => {
        const gable = put(new THREE.CircleGeometry(span / 2, 24, 0, Math.PI), m.concreteWall,
          o.x + (alongX ? k * o.w / 2 : 0), o.h, o.z + (alongX ? 0 : k * o.d / 2));
        gable.scale.set(1, 0.32, 1);
        gable.rotation.y = alongX ? Math.PI / 2 * k : (k > 0 ? 0 : Math.PI);
      });
    } else if (o.type === 'tower') {
      put(new THREE.BoxGeometry(16, 7, 16), m.concreteWall, o.x, 3.5, o.z);
      put(new THREE.CylinderGeometry(2.6, 3.6, o.h, 12), m.concreteWall, o.x, o.h / 2, o.z);
      put(new THREE.CylinderGeometry(6.4, 5.2, 1.2, 8), m.concreteWall, o.x, o.h + 0.6, o.z);
      put(new THREE.CylinderGeometry(6.2, 5.4, 4.2, 8), m.glass, o.x, o.h + 3.3, o.z);
      put(new THREE.CylinderGeometry(7, 6.6, 0.8, 8), m.roof, o.x, o.h + 5.8, o.z);
      put(new THREE.CylinderGeometry(0.1, 0.1, 7, 4), m.metal, o.x + 2, o.h + 9.5, o.z);
      const beacon = new THREE.Sprite(new THREE.SpriteMaterial({ map: m.glow, color: 0xff3b30, blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false, transparent: true }));
      beacon.position.set(o.x + 2, o.h + 13, o.z); beacon.scale.setScalar(2.5); g.add(beacon);
    } else if (o.type === 'terminal') {
      put(new THREE.BoxGeometry(o.w, o.h, o.d), m.concreteWall, o.x, o.h / 2, o.z);
      [-1, 1].forEach(k => {
        const gt = tex(facadeCanvas('glass'), { repeat: true }); gt.repeat.set(o.d / 8, 1);
        const f = put(new THREE.PlaneGeometry(o.d, o.h * 0.8), new THREE.MeshStandardMaterial({ map: gt, color: lin(0x5b7383), roughness: 0.06, metalness: 0.85, envMapIntensity: 1.4 }),
          o.x + k * (o.w / 2 + 0.05), o.h * 0.45, o.z);
        f.rotation.y = k * Math.PI / 2; f.castShadow = false;
      });
      put(new THREE.BoxGeometry(o.w + 14, 1.2, o.d + 16), new THREE.MeshStandardMaterial({ color: lin(0xeeeeea), roughness: 0.5, metalness: 0.2 }), o.x + 2, o.h + 0.6, o.z);
      for (let zz = o.z - o.d / 2; zz <= o.z + o.d / 2; zz += 25) put(new THREE.CylinderGeometry(0.4, 0.4, o.h, 8), m.metal, o.x + o.w / 2 + 6, o.h / 2, zz);
      for (let k = 0; k < 12; k++) put(new THREE.BoxGeometry(6, 2.5, 8), m.roof, o.x + (R() - 0.5) * o.w * 0.6, o.h + 2.4, o.z + (R() - 0.5) * o.d * 0.9);
    } else if (o.type === 'bridge') {
      const b = put(new THREE.BoxGeometry(o.w, 3, 3.2), new THREE.MeshStandardMaterial({ color: lin(0xcfd2d4), roughness: 0.45, metalness: 0.5 }), o.x, o.h + 1.5, o.z);
      void b;
      put(new THREE.CylinderGeometry(2.6, 2.6, 3.4, 12), m.metal, o.x + o.w / 2, o.h + 1.5, o.z);
      [o.x - o.w / 4, o.x + o.w / 3].forEach(px => put(new THREE.CylinderGeometry(0.3, 0.3, o.h, 6), m.metal, px, o.h / 2, o.z));
    } else if (o.type === 'office') {
      const ft = tex(facadeCanvas('office'), { repeat: true }); ft.repeat.set(Math.max(1, o.d / 12), Math.max(1, o.h / 4));
      const ft2 = ft.clone(); ft2.needsUpdate = true; ft2.repeat.set(Math.max(1, o.w / 12), Math.max(1, o.h / 4));
      const side = new THREE.MeshStandardMaterial({ map: ft, roughness: 0.55, metalness: 0.2 }), end = new THREE.MeshStandardMaterial({ map: ft2, roughness: 0.55, metalness: 0.2 });
      put(new THREE.BoxGeometry(o.w, o.h, o.d), [side, side, m.roof, m.roof, end, end], o.x, o.h / 2, o.z);
      put(new THREE.BoxGeometry(o.w * 0.3, 2, o.d * 0.2), m.roof, o.x, o.h + 1, o.z);
    } else if (o.type === 'tank') {
      put(new THREE.CylinderGeometry(o.r, o.r, o.h, 24), new THREE.MeshStandardMaterial({ color: lin(0xecebe6), roughness: 0.4, metalness: 0.3 }), o.x, o.h / 2, o.z);
      put(new THREE.ConeGeometry(o.r * 1.02, o.r * 0.25, 24), m.metal, o.x, o.h + o.r * 0.125, o.z);
      put(new THREE.CylinderGeometry(o.r + 0.05, o.r + 0.05, 0.4, 24), m.dark, o.x, o.h * 0.7, o.z);
    } else if (o.type === 'lot') {
      const lt = textTexture(64, 256, (c, W, H) => { c.fillStyle = '#5a5a5c'; c.fillRect(0, 0, W, H); c.fillStyle = '#e8e8e2'; for (let y = 0; y < H; y += 16) c.fillRect(0, y, W * 0.45, 2); c.fillRect(W / 2 - 1, 0, 2, H); });
      lt.wrapT = THREE.RepeatWrapping; lt.repeat.set(1, o.d / 40);
      flat(g, o.w, o.d, o.x, o.z, new THREE.MeshStandardMaterial({ map: lt, roughness: 0.9, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -4 }));
      const car = new THREE.BoxGeometry(1.8, 1.4, 4.4); car.translate(0, 0.7, 0);
      const cars = new THREE.InstancedMesh(car, new THREE.MeshStandardMaterial({ roughness: 0.3, metalness: 0.6 }), 160);
      const d = new THREE.Object3D(), col = new THREE.Color(), palette = [0xdddddd, 0x222222, 0x8a9199, 0x2a4a7a, 0x8a2222, 0xb0b4b8, 0xe8e2d0];
      let n = 0;
      for (let zz = o.z - o.d / 2 + 3; zz < o.z + o.d / 2 - 3 && n < 160; zz += 3) [-1, 1].forEach(k => {
        if (R() < 0.35 || n >= 160) return;
        d.position.set(o.x + k * o.w * 0.28, 0, zz); d.rotation.y = Math.PI / 2; d.updateMatrix();
        cars.setMatrixAt(n, d.matrix); cars.setColorAt(n, col.setHex(palette[Math.floor(R() * palette.length)]).convertSRGBToLinear()); n++;
      });
      cars.count = n; cars.castShadow = true; g.add(cars);
    }
  });
  // apron flood-light masts
  s.aprons.forEach(a => [[a.x1 - 6, a.z0 + 6], [a.x1 - 6, a.z1 - 6]].forEach(([x, z]) => {
    put(new THREE.CylinderGeometry(0.3, 0.45, 24, 8), m.metal, x, 12, z);
    put(new THREE.BoxGeometry(3, 1.2, 1.2), m.dark, x, 24, z);
  }));
  // parked aircraft
  s.parked.forEach(p => {
    const obj = p.type === 'airliner' ? buildAirliner() : jet.parkedCopy(R() < 0.5);
    obj.position.set(p.x, p.type === 'airliner' ? 0 : 1.6, p.z); obj.rotation.y = p.yaw; g.add(obj);
  });
}

export function buildAirport(g, s, r, jet) {
  renderer = r;
  s.rws.forEach(rw => buildRunway(g, s, rw));
  buildTaxiways(g, s);
  buildBuildings(g, s, jet);
}

/** Sequenced flashers racing toward each nearby threshold. */
export function updateAirports(time, x, z) {
  approachLights.forEach(a => {
    const s = a.end.site, near = Math.hypot(s.x - x, s.z - z) < 9000;
    a.sprite.visible = near;
    if (!near) return;
    const k = a.bars.length - 1 - Math.floor((time * 2 % 1) * a.bars.length), b = a.bars[Math.max(0, k)];
    a.sprite.position.set(b[0], b[2] + 0.4, b[1]);
  });
}
