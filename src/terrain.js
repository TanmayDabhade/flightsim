import * as THREE from 'three';
import { BufferGeometryUtils } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
const mergeBufferGeometries = (g, groups) => BufferGeometryUtils.mergeBufferGeometries(g, groups);
import { SITES, COAST, WATER_Y } from './sites.js';
import { RUNWAY_ENDS, outsideSite, clearOfSites, endFrame, toWorld } from './layout.js';
import { fbm, ridged, noise, rng, smoothstep, lerp } from './noise.js';

const D2R = Math.PI / 180;
export const TERRAIN_SIZE = 40000;

/* ---------- height field (shared by rendering and physics) ---------- */
export function coastZ(x) {
  return COAST + 420 * Math.sin(x / 2100 + 1.3) + 230 * Math.sin(x / 820 + 0.4) + (fbm(x / 1500, 3.7, 3) - 0.5) * 300;
}
const AIRPORTS = SITES.filter(s => s.kind === 'airport');
const APPROACHES = RUNWAY_ENDS.filter(e => !e.carrier);
const HILL_LIST = [];
for (const s of AIRPORTS) (s.hills || []).forEach(h => { const [x, z] = toWorld(s, h.x, h.z); HILL_LIST.push({ x, z, r: h.r, h: h.h }); });
const TAN_CAP = Math.tan(2.3 * D2R);

export function terrainHeight(x, z) {
  const d = z - coastZ(x);                                     // positive out to sea
  if (d > 1400) return WATER_Y - 40;
  const inland = -d;
  const rolling = Math.max(0, (fbm(x / 2600, z / 2600, 5) - 0.36) * 110);
  const dc = Math.hypot(x + 300, z + 900);
  const mAmp = smoothstep(5000, 10500, dc) * smoothstep(1200, 5200, inland) * smoothstep(19000, 15000, Math.max(Math.abs(x), Math.abs(z)));
  const mountains = mAmp > 0 ? Math.pow(ridged(x / 4600, z / 4600, 5), 1.35) * 1900 * mAmp : 0;
  let land = 3 + rolling + mountains;
  for (const hl of HILL_LIST) {
    const q = ((x - hl.x) ** 2 + (z - hl.z) ** 2) / (hl.r * hl.r);
    if (q < 6) land += hl.h * Math.exp(-q * 2.2) * (0.85 + 0.3 * noise(x / 180, z / 180));
  }
  // a small step at the waterline keeps land and sea from z-fighting over a wide band when seen from afar
  let h = d > 0 ? WATER_Y - 2.5 - Math.min(36, d * 0.05) : lerp(0.4, land, smoothstep(0, 900, inland));
  // airfields are flat at y = 0
  for (const s of AIRPORTS) {
    const o = outsideSite(s, x, z);
    if (o < 650) h = lerp(0, h, smoothstep(120, 650, o));
  }
  // keep every approach path below a 2.3° slope
  for (const e of APPROACHES) {
    const f = endFrame(e, x, z);
    if (f.along < -200 || f.along > 16000) continue;
    const cap = 12 + Math.max(0, f.along - 300) * TAN_CAP;
    if (h > cap) h = lerp(h, cap, smoothstep(1500, 600, Math.abs(f.cross)));
  }
  return h;
}

/* ---------- textures ---------- */
function canvas(w, h = w) { const c = document.createElement('canvas'); c.width = w; c.height = h; return c; }
const hexRGB = h => [(h >> 16) & 255, (h >> 8) & 255, h & 255];
const mix3 = (a, b, t) => [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];

function detailTexture(renderer) {
  const N = 256, c = canvas(N), g = c.getContext('2d'), img = g.createImageData(N, N);
  for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
    // tileable: sample noise on a torus-like wrap by blending
    const n = 0.55 * noise(x / 6, y / 6) + 0.3 * noise(x / 2.2 + 50, y / 2.2) + 0.15 * Math.random();
    const nw = 0.55 * noise((x - N) / 6, y / 6) + 0.3 * noise((x - N) / 2.2 + 50, y / 2.2) + 0.15 * Math.random();
    const t = x / N, v = n * (1 - t) + nw * t;
    const k = Math.round(100 + v * 56), i = (y * N + x) * 4;
    img.data[i] = k; img.data[i + 1] = k; img.data[i + 2] = k; img.data[i + 3] = 255;
  }
  g.putImageData(img, 0, 0);
  const t = new THREE.CanvasTexture(c);
  t.wrapS = t.wrapT = THREE.RepeatWrapping; t.anisotropy = renderer.capabilities.getMaxAnisotropy();
  return t;
}

/* ---------- terrain mesh ---------- */
const COL = {
  seabed: hexRGB(0x8a8466), sand: hexRGB(0xcdbb8e), grass: hexRGB(0x6b8a47), grassDry: hexRGB(0x8a9352), grassDeep: hexRGB(0x58773c),
  mown: hexRGB(0x7c9c52), forest: hexRGB(0x3b5631), rock: hexRGB(0x80796d), alpine: hexRGB(0x7b8065), snow: hexRGB(0xeef1f3),
};
export const forestMask = (x, z) => fbm(x / 1700 + 40, z / 1700 - 20, 4);

export function buildTerrain(scene, renderer) {
  const SEG = 448, S = TERRAIN_SIZE, step = S / SEG, V = SEG + 1;
  const geo = new THREE.PlaneGeometry(S, S, SEG, SEG);
  geo.rotateX(-Math.PI / 2);
  const pos = geo.attributes.position, H = new Float32Array(V * V);
  for (let i = 0; i < pos.count; i++) { H[i] = terrainHeight(pos.getX(i), pos.getZ(i)); pos.setY(i, H[i]); }
  geo.computeVertexNormals();

  // colour map: base colour per grid point, then farmland, roads and villages painted on top
  const small = canvas(V), sg = small.getContext('2d'), img = sg.createImageData(V, V);
  for (let r = 0; r < V; r++) for (let c = 0; c < V; c++) {
    const i = r * V + c, h = H[i], x = -S / 2 + c * step, z = -S / 2 + r * step;
    const hx = H[r * V + Math.min(V - 1, c + 1)] - H[r * V + Math.max(0, c - 1)];
    const hz = H[Math.min(V - 1, r + 1) * V + c] - H[Math.max(0, r - 1) * V + c];
    const slope = Math.hypot(hx, hz) / (2 * step);
    let col;
    if (h < WATER_Y - 0.3) col = COL.seabed;
    else if (h < 2.6 && z > coastZ(x) - 1400) col = COL.sand;
    else {
      const n = fbm(x / 900, z / 900, 3);
      col = mix3(COL.grassDeep, COL.grassDry, smoothstep(0.35, 0.7, n));
      col = mix3(col, COL.grass, 0.45);
      if (forestMask(x, z) > 0.56 && h < 900 && slope < 0.45) col = mix3(col, COL.forest, smoothstep(0.56, 0.6, forestMask(x, z)));
      col = mix3(col, COL.alpine, smoothstep(500, 950, h));
      col = mix3(col, COL.rock, smoothstep(0.28, 0.6, slope));
      if (slope < 0.75) col = mix3(col, COL.snow, smoothstep(1150, 1350, h + noise(x / 300, z / 300) * 120));
      const near = Math.min(...AIRPORTS.map(s => outsideSite(s, x, z)));
      if (near < 400) col = mix3(col, COL.mown, smoothstep(400, 100, near));
    }
    const k = i * 4, j = 0.94 + Math.random() * 0.08;
    img.data[k] = col[0] * j; img.data[k + 1] = col[1] * j; img.data[k + 2] = col[2] * j; img.data[k + 3] = 255;
  }
  sg.putImageData(img, 0, 0);
  const TEX = 4096, big = canvas(TEX), g = big.getContext('2d');
  g.imageSmoothingEnabled = true; g.drawImage(small, 0, 0, TEX, TEX);
  const px = x => (x + S / 2) / S * TEX, pz = z => (z + S / 2) / S * TEX, pm = m => m / S * TEX;
  const heightAt = (x, z) => { const c = Math.round((x + S / 2) / step), r = Math.round((z + S / 2) / step); return (c < 0 || r < 0 || c >= V || r >= V) ? -99 : H[r * V + c]; };
  const flatAt = (x, z, rad) => { const hs = [[0, 0], [rad, 0], [-rad, 0], [0, rad], [0, -rad]].map(([a, b]) => heightAt(x + a, z + b)); return Math.min(...hs) > 1 && Math.max(...hs) - Math.min(...hs) < 25 && Math.max(...hs) < 180; };

  // farmland: clusters of rectangular fields in a shared orientation
  const R = rng(11), fieldCols = ['#c9b27a', '#8fa257', '#a4ad5e', '#7d9448', '#b59b66', '#8b7355', '#cfc15a', '#6f8b43', '#9fb16a'];
  for (let k = 0; k < 90; k++) {
    const cx = (R() - 0.5) * 20000, cz = (R() - 0.5) * 18000 - 1500;
    if (!flatAt(cx, cz, 700) || !clearOfSites(cx, cz, 500)) continue;
    const ang = R() * Math.PI, nx = 3 + Math.floor(R() * 5), nz = 3 + Math.floor(R() * 5), fw = 160 + R() * 220, fd = 160 + R() * 260;
    g.save(); g.translate(px(cx), pz(cz)); g.rotate(ang);
    for (let a = 0; a < nx; a++) for (let b = 0; b < nz; b++) {
      const lx = (a - nx / 2) * fw, lz = (b - nz / 2) * fd;
      const wx = cx + lx * Math.cos(ang) - lz * Math.sin(ang), wz = cz + lx * Math.sin(ang) + lz * Math.cos(ang);
      if (!flatAt(wx, wz, 150) || forestMask(wx, wz) > 0.56 || !clearOfSites(wx, wz, 250)) continue;
      g.globalAlpha = 0.78 + R() * 0.2; g.fillStyle = fieldCols[Math.floor(R() * fieldCols.length)];
      g.fillRect(pm(lx) + 0.6, pm(lz) + 0.6, pm(fw) - 1.2, pm(fd) - 1.2);
      if (R() < 0.5) {                                     // furrow stripes
        g.globalAlpha = 0.12; g.fillStyle = '#000';
        for (let s = 0; s < fw; s += 24) g.fillRect(pm(lx + s), pm(lz) + 0.6, 0.6, pm(fd) - 1.2);
      }
    }
    g.restore();
  }
  g.globalAlpha = 1;

  // roads between the airfields, the harbour town and the villages
  const villages = [];
  for (let k = 0; villages.length < 9 && k < 400; k++) {
    const x = (R() - 0.5) * 18000, z = (R() - 0.5) * 14000 - 1000;
    if (flatAt(x, z, 300) && clearOfSites(x, z, 900) && villages.every(v => Math.hypot(v.x - x, v.z - z) > 2500)) villages.push({ x, z });
  }
  const nodes = [...AIRPORTS.map(s => { const b = s.bounds; return { x: toWorld(s, b.x1 + 60, 0)[0], z: toWorld(s, b.x1 + 60, 0)[1] }; }), ...villages];
  g.strokeStyle = '#8f8c84'; g.lineCap = 'round'; g.lineJoin = 'round';
  const road = (a, b, w) => {
    g.lineWidth = w; g.beginPath(); g.moveTo(px(a.x), pz(a.z));
    const n = Math.ceil(Math.hypot(b.x - a.x, b.z - a.z) / 600);
    for (let i = 1; i <= n; i++) {
      const t = i / n, j = i < n ? (noise(a.x / 900 + i, b.z / 900) - 0.5) * 500 : 0;
      g.lineTo(px(a.x + (b.x - a.x) * t + j), pz(a.z + (b.z - a.z) * t - j));
    }
    g.stroke();
  };
  nodes.forEach((a, i) => {
    const near = nodes.map((b, j) => ({ b, d: Math.hypot(b.x - a.x, b.z - a.z), j })).filter(o => o.j !== i).sort((p, q) => p.d - q.d).slice(0, 2);
    near.forEach(o => { if (o.j > i || o.d > 9000) road(a, o.b, pm(9)); });
  });
  villages.forEach(v => { g.fillStyle = 'rgba(120,112,100,.55)'; g.beginPath(); g.arc(px(v.x), pz(v.z), pm(260), 0, Math.PI * 2); g.fill(); });

  const map = new THREE.CanvasTexture(big);
  map.encoding = THREE.sRGBEncoding; map.anisotropy = renderer.capabilities.getMaxAnisotropy();
  const detail = detailTexture(renderer);
  const mat = new THREE.MeshStandardMaterial({ map, roughness: 0.96, metalness: 0 });
  mat.onBeforeCompile = sh => {
    sh.uniforms.detailMap = { value: detail };
    sh.fragmentShader = sh.fragmentShader
      .replace('#include <map_pars_fragment>', '#include <map_pars_fragment>\nuniform sampler2D detailMap;')
      .replace('#include <map_fragment>', `#include <map_fragment>
        vec3 dA = texture2D( detailMap, vUv * ${(S / 28).toFixed(1)} ).rgb;
        vec3 dB = texture2D( detailMap, vUv * ${(S / 190).toFixed(1)} ).rgb;
        diffuseColor.rgb *= 1.0 + ( dA - 0.5 ) * 1.1 + ( dB - 0.5 ) * 0.8;`);
  };
  // One mesh per tile, all sharing the same vertex buffers, so tiles behind the camera are culled.
  const TILES = 8, per = SEG / TILES, idx = geo.index.array;
  for (let tr = 0; tr < TILES; tr++) for (let tc = 0; tc < TILES; tc++) {
    const ids = [], box = new THREE.Box3();
    for (let r = tr * per; r < (tr + 1) * per; r++) for (let c = tc * per; c < (tc + 1) * per; c++) {
      const q = (r * SEG + c) * 6;                                 // PlaneGeometry writes 6 indices per grid cell
      for (let k = 0; k < 6; k++) ids.push(idx[q + k]);
    }
    for (let r = tr * per; r <= (tr + 1) * per; r++) for (let c = tc * per; c <= (tc + 1) * per; c++) {
      const i = r * V + c; box.expandByPoint(new THREE.Vector3(pos.getX(i), H[i], pos.getZ(i)));
    }
    const tile = new THREE.BufferGeometry();
    for (const [name, attr] of Object.entries(geo.attributes)) tile.setAttribute(name, attr);
    tile.setIndex(ids);
    tile.boundingBox = box; tile.boundingSphere = box.getBoundingSphere(new THREE.Sphere());
    const mesh = new THREE.Mesh(tile, mat);
    mesh.receiveShadow = true;
    scene.add(mesh);
  }

  buildTrees(scene, flatAt, R);
  buildVillages(scene, villages, R);
  return { villages };
}

/* ---------- trees ---------- */
function coloured(geo, hex) {
  const c = new THREE.Color(hex).convertSRGBToLinear(), n = geo.attributes.position.count, a = new Float32Array(n * 3);
  for (let i = 0; i < n; i++) { a[i * 3] = c.r; a[i * 3 + 1] = c.g; a[i * 3 + 2] = c.b; }
  geo.setAttribute('color', new THREE.BufferAttribute(a, 3));
  return geo.index ? geo.toNonIndexed() : geo;
}
function conifer() {
  const parts = [coloured(new THREE.CylinderGeometry(0.25, 0.35, 3, 5).translate(0, 1.5, 0), 0x5a4632)];
  [[3.4, 7, 3.5], [2.7, 6, 6.5], [1.9, 5, 9.2], [1.1, 3.6, 11.6]].forEach(([r, h, y]) =>
    parts.push(coloured(new THREE.ConeGeometry(r, h, 7).translate(0, y, 0), 0x2f4a2c)));
  return mergeBufferGeometries(parts.map(p => p.index ? p.toNonIndexed() : p));
}
function broadleaf() {
  const trunk = coloured(new THREE.CylinderGeometry(0.3, 0.45, 4.5, 5).translate(0, 2.25, 0), 0x5b4a36);
  const crown = [[0, 7.4, 0, 3.6], [1.6, 6.4, 0.8, 2.6], [-1.4, 6.6, -0.9, 2.7], [0.3, 9.0, -0.4, 2.5]].map(([x, y, z, r]) =>
    coloured(new THREE.IcosahedronGeometry(r, 0).translate(x, y, z), 0x4a6a34));
  return mergeBufferGeometries([trunk, ...crown].map(p => p.index ? p.toNonIndexed() : p));
}
// Distant stand-ins: one cone, or one crown, in the same colours.
function coniferFar() { return coloured(new THREE.ConeGeometry(3.0, 11, 5, 1, true).translate(0, 6.5, 0), 0x2f4a2c); }
function broadleafFar() { return coloured(new THREE.IcosahedronGeometry(4.2, 0).translate(0, 7.4, 0), 0x4a6a34); }

// Trees are binned into square cells, each with a full-detail and a low-poly instanced mesh sharing one set of
// instance buffers. Every frame a cell shows one of the two (or neither) by distance, and cells outside the
// view are frustum-culled, so only a few hundred thousand triangles of forest are drawn, not 1.6 million.
const TREE_CELL = 1500, TREE_NEAR = 2200, TREE_FAR = 7500;
const treeCells = [];
export function updateTrees(x, z) {
  for (const c of treeCells) {
    const d = Math.max(0, Math.hypot(c.x - x, c.z - z) - c.r);
    c.near.visible = d < TREE_NEAR; c.far.visible = d >= TREE_NEAR && d < TREE_FAR;
  }
}
function buildTrees(scene, flatAt, R) {
  const kinds = [{ geo: conifer(), far: coniferFar(), n: 9000 }, { geo: broadleaf(), far: broadleafFar(), n: 7000 }];
  const mat = new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.9, flatShading: true });
  const d = new THREE.Object3D(), col = new THREE.Color();
  kinds.forEach((k, ki) => {
    const mesh = { setMatrixAt(i, m) { this.m[i] = m.clone(); }, setColorAt(i, c) { this.c[i] = c.clone(); }, m: [], c: [] };
    let n = 0, tries = 0;
    while (n < k.n && tries++ < k.n * 30) {
      const x = (R() - 0.5) * 22000, z = (R() - 0.5) * 20000 - 1000;
      const fm = forestMask(x, z);
      const inForest = fm > 0.56, edge = !inForest && R() < 0.012;       // sparse hedgerow trees
      if (!inForest && !edge) continue;
      const h = terrainHeight(x, z);
      if (h < 2 || h > (ki === 0 ? 1100 : 700) || !clearOfSites(x, z, 260)) continue;
      if (APPROACHES.some(e => { const f = endFrame(e, x, z); return f.along > -300 && f.along < 2500 && Math.abs(f.cross) < 160; })) continue;
      if (ki === 1 && h > 500 && R() < 0.7) continue;                     // broadleaf thins out with height
      const s = 0.75 + R() * 0.75;
      d.position.set(x, h - 0.3, z); d.rotation.y = R() * 6.28; d.scale.set(s, s * (0.85 + R() * 0.4), s); d.updateMatrix();
      mesh.setMatrixAt(n, d.matrix);
      mesh.setColorAt(n, col.setHSL(0.25 + R() * 0.07, 0.35 + R() * 0.25, 0.75 + R() * 0.35));
      n++;
    }
    const cells = new Map(), p = new THREE.Vector3();
    for (let i = 0; i < n; i++) {
      p.setFromMatrixPosition(mesh.m[i]);
      const key = `${Math.floor(p.x / TREE_CELL)},${Math.floor(p.z / TREE_CELL)}`;
      if (!cells.has(key)) cells.set(key, []);
      cells.get(key).push(i);
    }
    for (const list of cells.values()) {
      const box = new THREE.Box3();
      list.forEach(i => box.expandByPoint(p.setFromMatrixPosition(mesh.m[i])));
      box.max.y += 20; box.expandByScalar(8);
      const sphere = box.getBoundingSphere(new THREE.Sphere());
      // geometries share the tree's vertex buffers; only the culling bounds are per cell
      const view = src => {
        const g = new THREE.BufferGeometry();
        for (const [name, attr] of Object.entries(src.attributes)) g.setAttribute(name, attr);
        g.boundingBox = box; g.boundingSphere = sphere; return g;
      };
      const near = new THREE.InstancedMesh(view(k.geo), mat, list.length), far = new THREE.InstancedMesh(view(k.far), mat, list.length);
      list.forEach((i, j) => { near.setMatrixAt(j, mesh.m[i]); near.setColorAt(j, mesh.c[i]); });
      far.instanceMatrix = near.instanceMatrix; far.instanceColor = near.instanceColor;
      near.frustumCulled = far.frustumCulled = true;           // r128 turns this off for instanced meshes
      scene.add(near, far);
      treeCells.push({ x: sphere.center.x, z: sphere.center.z, r: sphere.radius, near, far });
    }
  });
  updateTrees(0, 0);
}

/* ---------- villages ---------- */
function buildVillages(scene, villages, R) {
  const body = new THREE.BoxGeometry(1, 1, 1).translate(0, 0.5, 0);
  const roof = new THREE.CylinderGeometry(0.72, 0.72, 1.02, 3, 1).rotateZ(Math.PI / 2).scale(1, 0.5, 1).translate(0, 1.18, 0);
  const house = mergeBufferGeometries([coloured(body, 0xe4dccb), coloured(roof.toNonIndexed(), 0x8e4a3a)]);
  const n = villages.length * 60;
  const mesh = new THREE.InstancedMesh(house, new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.85 }), n);
  const d = new THREE.Object3D(), col = new THREE.Color(); let k = 0;
  villages.forEach(v => {
    const rot = R() * Math.PI;
    for (let i = 0; i < 60; i++) {
      const a = R() * Math.PI * 2, r = Math.sqrt(R()) * 240, x = v.x + Math.cos(a) * r, z = v.z + Math.sin(a) * r;
      const h = terrainHeight(x, z);
      if (h < 1) continue;
      d.position.set(x, h - 0.2, z); d.rotation.y = rot + (R() < 0.5 ? 0 : Math.PI / 2);
      d.scale.set(8 + R() * 6, 5 + R() * 3, 10 + R() * 8); d.updateMatrix();
      mesh.setMatrixAt(k, d.matrix); mesh.setColorAt(k, col.setHSL(0.08, 0.1 + R() * 0.2, 0.8 + R() * 0.25)); k++;
    }
  });
  mesh.count = k; mesh.castShadow = true; scene.add(mesh);
}
