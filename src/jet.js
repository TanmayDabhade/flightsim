import * as THREE from 'three';
import { loft, section, stationAt, airfoilSurface, mergeMeshes } from './geom.js';
import { glowTexture } from './environment.js';

const lin = hex => new THREE.Color(hex).convertSRGBToLinear();
function canvas(w, h = w) { const c = document.createElement('canvas'); c.width = w; c.height = h; return c; }
function tex(c, srgb = true) { const t = new THREE.CanvasTexture(c); if (srgb) t.encoding = THREE.sRGBEncoding; t.anisotropy = 8; return t; }

/* ---------- shared textures ---------- */
let SHARED = null;
function shared() {
  if (SHARED) return SHARED;
  // panel lines and subtle weathering over neutral grey (multiplied with the paint colour)
  const c = canvas(1024, 512), g = c.getContext('2d');
  g.fillStyle = '#e6e6e6'; g.fillRect(0, 0, 1024, 512);
  for (let i = 0; i < 260; i++) {
    g.fillStyle = `rgba(${Math.random() < 0.5 ? '0,0,0' : '255,255,255'},${0.02 + Math.random() * 0.04})`;
    g.fillRect(Math.random() * 1024, Math.random() * 512, 20 + Math.random() * 120, 10 + Math.random() * 60);
  }
  g.strokeStyle = 'rgba(40,44,48,.45)'; g.lineWidth = 1.2;
  for (let x = 0; x < 1024; x += 64 + Math.floor(Math.random() * 3) * 16) { g.beginPath(); g.moveTo(x, 0); g.lineTo(x, 512); g.stroke(); }
  for (let y = 0; y < 512; y += 40 + Math.floor(Math.random() * 3) * 12) {
    const x0 = Math.random() * 1024; g.beginPath(); g.moveTo(x0, y); g.lineTo(x0 + 200 + Math.random() * 500, y); g.stroke();
  }
  g.fillStyle = 'rgba(40,44,48,.35)';
  for (let i = 0; i < 1400; i++) g.fillRect(Math.random() * 1024, Math.random() * 512, 1.3, 1.3);
  const panel = tex(c);
  panel.wrapS = panel.wrapT = THREE.RepeatWrapping;

  const skin = new THREE.MeshStandardMaterial({ color: 0xffffff, map: panel, roughness: 0.55, metalness: 0.2, vertexColors: true });
  const skinFlat = new THREE.MeshStandardMaterial({ color: lin(0x98a1a9), map: panel, roughness: 0.55, metalness: 0.2 });
  SHARED = {
    panel, skin, skinFlat,
    radome: new THREE.MeshStandardMaterial({ color: lin(0x8d949a), roughness: 0.45, metalness: 0.1, polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -1 }),
    dark: new THREE.MeshStandardMaterial({ color: lin(0x1c1e21), roughness: 0.7, metalness: 0.2 }),
    intake: new THREE.MeshStandardMaterial({ color: lin(0x2a2d31), roughness: 0.8, side: THREE.BackSide }),
    metal: new THREE.MeshStandardMaterial({ color: lin(0x5e5852), roughness: 0.38, metalness: 0.85 }),
    burner: new THREE.MeshStandardMaterial({ color: lin(0x2a2522), roughness: 0.5, metalness: 0.7, emissive: new THREE.Color(1, 0.35, 0.1), emissiveIntensity: 0 }),
    tyre: new THREE.MeshStandardMaterial({ color: lin(0x1b1b1b), roughness: 0.9 }),
    hub: new THREE.MeshStandardMaterial({ color: lin(0xd8d8d4), roughness: 0.4, metalness: 0.6 }),
    strut: new THREE.MeshStandardMaterial({ color: lin(0xe6e6e2), roughness: 0.35, metalness: 0.7 }),
    white: new THREE.MeshStandardMaterial({ color: lin(0xf2f2ee), roughness: 0.4, metalness: 0.1 }),
    glass: new THREE.MeshStandardMaterial({ color: lin(0x2a3a44), roughness: 0.04, metalness: 0.6, transparent: true, opacity: 0.32, envMapIntensity: 1.6, depthWrite: false }),
    frame: new THREE.MeshStandardMaterial({ color: lin(0x7c858c), roughness: 0.5, metalness: 0.3 }),
    pit: new THREE.MeshStandardMaterial({ color: lin(0x25292d), roughness: 0.85 }),
    helmet: new THREE.MeshStandardMaterial({ color: lin(0xe9e7de), roughness: 0.35 }),
    visor: new THREE.MeshStandardMaterial({ color: lin(0x1a1508), roughness: 0.05, metalness: 0.9 }),
    flight: new THREE.MeshStandardMaterial({ color: lin(0x5a6048), roughness: 0.9 }),
    glow: glowTexture(),
  };
  return SHARED;
}

function decal(w, h, draw, opts = {}) {
  const c = canvas(Math.round(w * 256), Math.round(h * 256)), g = c.getContext('2d');
  draw(g, c.width, c.height);
  const m = new THREE.MeshStandardMaterial({ map: tex(c), transparent: true, roughness: 0.6, metalness: 0.1,
    polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2, side: opts.side || THREE.FrontSide });
  return new THREE.Mesh(new THREE.PlaneGeometry(w, h), m);
}

// fuselage stations: z, half-width, top, bottom, centre y, superellipse exponent
const FUS = [
  [-8.25, 0.02, 0.02, 0.02, 0.04, 2],
  [-7.9, 0.13, 0.12, 0.11, 0.04, 2],
  [-7.3, 0.27, 0.25, 0.22, 0.05, 2.1],
  [-6.5, 0.42, 0.39, 0.33, 0.06, 2.2],
  [-5.6, 0.56, 0.52, 0.42, 0.07, 2.4],
  [-4.7, 0.66, 0.62, 0.5, 0.08, 2.6],
  [-3.6, 0.75, 0.69, 0.56, 0.09, 2.8],
  [-2.4, 0.84, 0.72, 0.62, 0.08, 3],
  [-1.0, 0.93, 0.71, 0.67, 0.05, 3.2],
  [0.8, 0.99, 0.68, 0.69, 0.02, 3.4],
  [2.6, 1.01, 0.64, 0.66, 0.0, 3.4],
  [4.4, 1.01, 0.58, 0.6, 0.0, 3.4],
  [6.2, 0.99, 0.52, 0.52, 0.0, 3.2],
  [7.4, 0.97, 0.48, 0.47, 0.0, 3],
  [8.1, 0.95, 0.46, 0.45, 0.0, 3],
];
const fusW = z => stationAt(FUS, z)[0];

/** The single-seat twin-tail carrier fighter, nose toward -z, wheels touching y = -1.6. */
export function buildJet() {
  const M = { ...shared() };
  M.burner = M.burner.clone();
  const plane = new THREE.Group();
  const put = (geo, mat, x = 0, y = 0, z = 0, parent = plane, shadow = true) => {
    const m = new THREE.Mesh(geo, mat); m.position.set(x, y, z); m.castShadow = shadow; m.receiveShadow = true; parent.add(m); return m;
  };

  // a control surface on a hinge line h1→h2 (geometry given in parent space); rotate the pivot's x to deflect
  const hinged = (parent, geo, h1, h2, mat, prefer = 'x') => {
    const d = new THREE.Vector3().subVectors(h2, h1);
    if (d[prefer] < 0) d.negate();
    d.normalize();
    const pivot = new THREE.Group(); pivot.position.copy(h1); pivot.quaternion.setFromUnitVectors(new THREE.Vector3(1, 0, 0), d);
    pivot.updateMatrix(); geo.applyMatrix4(new THREE.Matrix4().copy(pivot.matrix).invert());
    put(geo, mat, 0, 0, 0, pivot); parent.add(pivot);
    return pivot;
  };
  const lerpSt = (a, b, t) => ({ le: a.le + (b.le - a.le) * t, chord: a.chord + (b.chord - a.chord) * t });

  /* fuselage, two-tone: darker grey on top */
  const fusGeo = loft(FUS.map(([z, w, t, b, yc, n]) => section(z, w, t, b, yc, n, 40)), { capStart: true, capEnd: true });
  {
    const n = fusGeo.attributes.normal, cols = new Float32Array(n.count * 3), top = lin(0x8b949c), bot = lin(0xaeb6bd);
    for (let i = 0; i < n.count; i++) {
      const t = THREE.MathUtils.smoothstep(n.getY(i), -0.25, 0.35), c = bot.clone().lerp(top, t);
      cols[i * 3] = c.r; cols[i * 3 + 1] = c.g; cols[i * 3 + 2] = c.b;
    }
    fusGeo.setAttribute('color', new THREE.BufferAttribute(cols, 3));
  }
  fusGeo.attributes.uv.array.forEach((v, i, a) => { a[i] = i % 2 ? v * 4 : v * 2; });
  put(fusGeo, M.skin);
  // radome tint over the first metre and a half
  put(loft(FUS.slice(0, 4).map(([z, w, t, b, yc, n]) => section(z, w, t, b, yc, n, 40)), { capStart: true }), M.radome);
  // dorsal spine behind the canopy
  put(loft([[-2.4, 0.08, 0.04], [-1.6, 0.36, 0.17], [0.5, 0.46, 0.22], [3.6, 0.4, 0.14], [5.4, 0.1, 0.02]]
    .map(([z, w, t]) => section(z, w, t, 0.06, stationAt(FUS, z)[1] + stationAt(FUS, z)[3] - 0.1, 2.4, 24)), { capStart: true, capEnd: true }), M.skinFlat);

  /* intakes under the LERX */
  [-1, 1].forEach(s => {
    const rings = [[-1.9, 0.3, 0.4], [-1.2, 0.34, 0.44], [0.4, 0.36, 0.44], [2.2, 0.28, 0.38], [3.6, 0.05, 0.1]]
      .map(([z, w, h]) => section(z, w, h, h, -0.3, 3.2, 24).map(p => p.setX(p.x + s * 1.02)));
    put(loft(rings, { capEnd: true }), M.skinFlat);
    const lip = put(new THREE.PlaneGeometry(0.56, 0.74), M.dark, s * 1.02, -0.3, -1.88);
    lip.rotation.y = Math.PI;                                       // dark intake face, visible from the front
    lip.castShadow = false;
    const duct = put(new THREE.CylinderGeometry(0.26, 0.26, 0.6, 16, 1, true), M.intake, s * 1.02, -0.3, -1.6);
    duct.rotation.x = Math.PI / 2;
  });

  /* LERX strakes blending into the wing roots */
  {
    const sh = new THREE.Shape();
    [[0.62, -5.6], [0.95, -4.0], [1.35, -2.6], [2.05, -0.9], [2.4, -0.4], [0.85, -0.4]].forEach(([x, z], i) => i ? sh.lineTo(x, -z) : sh.moveTo(x, -z));
    const g = new THREE.ExtrudeGeometry(sh, { depth: 0.07, bevelEnabled: true, bevelThickness: 0.025, bevelSize: 0.03, bevelSegments: 2 });
    g.rotateX(-Math.PI / 2); g.translate(0, 0.08, 0);
    put(g, M.skinFlat);
    const g2 = g.clone(); g2.scale(-1, 1, 1);
    put(g2, M.skinFlat);
  }

  /* wings: 5% airfoil, 26° leading-edge sweep, slight anhedral */
  const wingMap = side => (s, z, t) => new THREE.Vector3(side * s, 0.02 - (s - 0.95) * 0.05 + t, z);
  const WA = { s: 0.95, le: -0.8, chord: 4.4 }, WB = { s: 3.4, le: 0.39, chord: 2.98 }, WF = { s: 6.2, le: 1.76, chord: 1.6 };
  const wingAt = s => ({ s, ...(s <= WB.s ? lerpSt(WA, WB, (s - WA.s) / (WB.s - WA.s)) : lerpSt(WB, WF, (s - WB.s) / (WF.s - WB.s))) });
  const AIL = { s1: 3.7, s2: 5.85, c: 0.55 }, FLAP = { s1: 1.3, s2: 3.6, c: 0.78 };   // aileron outboard, flap inboard
  const cut = s => { const w = wingAt(s); return { s, le: w.le, chord: w.chord - AIL.c }; };
  const cutF = s => { const w = wingAt(s); return { s, le: w.le, chord: w.chord - FLAP.c }; };
  const wingSt = [WA, wingAt(FLAP.s1 - 0.01), cutF(FLAP.s1), cutF(WB.s), cutF(FLAP.s2), wingAt(FLAP.s2 + 0.01),
    wingAt(AIL.s1 - 0.01), cut(AIL.s1), cut(AIL.s2), wingAt(AIL.s2 + 0.01), WF];
  const wingUV = g => { g.attributes.uv.array.forEach((v, i, a) => { a[i] = v * 2; }); return g; };
  const ailerons = [-1, 1].map(side => {
    put(wingUV(airfoilSurface(wingSt, 0.05, wingMap(side))), M.skinFlat);
    const st = [AIL.s1 + 0.005, AIL.s2 - 0.005].map(s => { const w = wingAt(s); return { s, le: w.le + w.chord - AIL.c + 0.02, chord: AIL.c - 0.02 }; });
    const geo = airfoilSurface(st, 0.11, wingMap(side));
    return hinged(plane, geo, wingMap(side)(st[0].s, st[0].le, 0), wingMap(side)(st[1].s, st[1].le, 0), M.skinFlat, 'x');
  });
  // trailing-edge flaps on the same kind of hinge; positive rotation drops the trailing edge on both sides
  const flaps = [-1, 1].map(side => {
    const st = [FLAP.s1 + 0.005, FLAP.s2 - 0.005].map(s => { const w = wingAt(s); return { s, le: w.le + w.chord - FLAP.c + 0.02, chord: FLAP.c - 0.02 }; });
    return hinged(plane, airfoilSurface(st, 0.1, wingMap(side)), wingMap(side)(st[0].s, st[0].le, 0), wingMap(side)(st[1].s, st[1].le, 0), M.skinFlat, 'x');
  });

  /* wingtip rails and missiles */
  const navs = [];
  [-1, 1].forEach(side => {
    const x = side * 6.26, y = -0.27;
    const rail = put(new THREE.BoxGeometry(0.1, 0.12, 2.6), M.skinFlat, x, y, 2.5);
    const body = put(new THREE.CylinderGeometry(0.064, 0.064, 2.8, 12), M.white, x, y - 0.12, 2.1);
    body.rotation.x = Math.PI / 2;
    const nose = put(new THREE.ConeGeometry(0.064, 0.32, 12), M.dark, x, y - 0.12, 0.54); nose.rotation.x = -Math.PI / 2;
    for (let k = 0; k < 4; k++) {
      const a = k * Math.PI / 2 + Math.PI / 4;
      const fin = put(new THREE.BoxGeometry(0.01, 0.2, 0.3), M.white, x + Math.cos(a) * 0.11, y - 0.12 + Math.sin(a) * 0.11, 3.3);
      fin.rotation.z = a - Math.PI / 2;
      const can = put(new THREE.BoxGeometry(0.01, 0.14, 0.12), M.white, x + Math.cos(a) * 0.09, y - 0.12 + Math.sin(a) * 0.09, 1.0);
      can.rotation.z = a - Math.PI / 2;
    }
    void rail;
    navs.push({ pos: new THREE.Vector3(side * 6.2, -0.2, 1.9), color: side < 0 ? 0xff2a1a : 0x27ff5a });
  });

  /* centreline fuel tank */
  put(loft([[-2.4, 0.02], [-1.9, 0.24], [-1.0, 0.36], [1.6, 0.36], [2.8, 0.2], [3.3, 0.02]].map(([z, r]) => section(z, r, r, r, -1.1, 2, 20)), { capStart: true, capEnd: true }), M.skinFlat);
  put(new THREE.BoxGeometry(0.08, 0.35, 1.6), M.skinFlat, 0, -0.78, 0.4);

  /* twin vertical tails, canted out 20° */
  const tails = [], rudders = [];
  [-1, 1].forEach(side => {
    const g = new THREE.Group(); g.position.set(side * 0.72, 0.42, 0); g.rotation.z = -side * 0.35; plane.add(g);
    const F0 = { s: 0, le: 3.4, chord: 3.8 }, F1 = { s: 1.5, le: 4.45, chord: 2.7 }, F2 = { s: 3.0, le: 5.5, chord: 1.45 };
    const finAt = s => ({ s, ...(s <= F1.s ? lerpSt(F0, F1, s / F1.s) : lerpSt(F1, F2, (s - F1.s) / (F2.s - F1.s))) });
    const RUD = { s1: 0.3, s2: 1.8, c: 0.7 };
    const rcut = s => { const w = finAt(s); return { s, le: w.le, chord: w.chord - RUD.c }; };
    const finMap = (s, z, t) => new THREE.Vector3(t, s, z);
    put(airfoilSurface([F0, finAt(RUD.s1 - 0.01), rcut(RUD.s1), rcut(F1.s), rcut(RUD.s2), finAt(RUD.s2 + 0.01), F2], 0.045, finMap), M.skinFlat, 0, 0, 0, g);
    const rst = [RUD.s1 + 0.005, RUD.s2 - 0.005].map(s => { const w = finAt(s); return { s, le: w.le + w.chord - RUD.c + 0.02, chord: RUD.c - 0.02 }; });
    rudders.push(hinged(g, airfoilSurface(rst, 0.1, finMap), finMap(rst[0].s, rst[0].le, 0), finMap(rst[1].s, rst[1].le, 0), M.skinFlat, 'y'));
    // squadron band and modex on the outer face
    const d = decal(1.35, 0.7, (c, w, h) => {
      c.fillStyle = '#1a1c20'; c.beginPath(); c.moveTo(0, h * 0.2); c.lineTo(w, 0); c.lineTo(w, h * 0.34); c.lineTo(0, h * 0.54); c.fill();
      c.fillStyle = '#e8b93a'; c.fillRect(0, h * 0.54, w, h * 0.05);
      c.fillStyle = '#2a2d31'; c.font = `700 ${h * 0.36}px "Barlow Condensed", sans-serif`; c.textAlign = 'center';
      c.fillText('AB', w * 0.56, h * 0.95);
    });
    d.position.set(side * 0.08, 1.75, 5.35); d.rotation.y = side * Math.PI / 2;
    g.add(d);
    tails.push(g);
    navs.push({ pos: new THREE.Vector3(side * 0.72 + side * 1.05, 0.42 + 2.85, 6.9), color: 0xffffff, strobe: true });
  });

  /* stabilators on pivots */
  const stabs = [-1, 1].map(side => {
    const pivot = new THREE.Group(); pivot.position.set(side * 1.1, -0.05, 6.6); plane.add(pivot);
    const geo = airfoilSurface([{ s: 0, le: -1.3, chord: 2.8 }, { s: 2.45, le: 0.95, chord: 1.1 }], 0.04,
      (s, z, t) => new THREE.Vector3(side * s, t - s * 0.02, z));
    put(geo, M.skinFlat, 0, 0, 0, pivot);
    return pivot;
  });

  /* engine nozzles and afterburner flames */
  const flames = [];
  [-1, 1].forEach(side => {
    const x = side * 0.5;
    const noz = put(new THREE.CylinderGeometry(0.4, 0.45, 0.95, 20, 1, true), M.metal, x, -0.02, 8.45); noz.rotation.x = Math.PI / 2;
    const petals = put(new THREE.CylinderGeometry(0.43, 0.46, 0.96, 12, 1, true), M.dark, x, -0.02, 8.44); petals.rotation.x = Math.PI / 2;
    petals.scale.set(1.01, 1, 1.01); petals.material = M.metal;
    const back = put(new THREE.CircleGeometry(0.39, 20), M.burner, x, -0.02, 8.2);
    void back;
    const fg = new THREE.Group(); fg.position.set(x, -0.02, 8.9); plane.add(fg);
    const cone = (r, l, color, op) => {
      const g = new THREE.ConeGeometry(r, l, 20, 1, true); g.translate(0, l / 2, 0); g.rotateX(Math.PI / 2);
      g.scale(1, 1, 1);
      const m = new THREE.Mesh(g, new THREE.MeshBasicMaterial({ color, transparent: true, opacity: op, blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false, side: THREE.DoubleSide }));
      fg.add(m); return m;
    };
    const outer = cone(0.38, 1, 0xff7a2a, 0.55), core = cone(0.24, 1, 0x9ec8ff, 0.8);
    const diamonds = [0, 1, 2, 3, 4].map(k => {
      const sp = new THREE.Sprite(new THREE.SpriteMaterial({ map: M.glow, color: 0xffc27a, blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false, transparent: true }));
      sp.position.z = 0.55 + k * 0.62; fg.add(sp); return sp;
    });
    flames.push({ fg, outer, core, diamonds });
  });

  /* canopy on a hinge at its rear */
  const canopy = new THREE.Group(); canopy.position.set(0, 0.52, -2.2); plane.add(canopy);
  {
    const bubble = new THREE.Mesh(new THREE.SphereGeometry(1, 40, 20, 0, Math.PI * 2, 0, Math.PI / 2), M.glass);
    bubble.scale.set(0.56, 0.68, 1.6); bubble.position.set(0, 0, -1.6); bubble.renderOrder = 2; canopy.add(bubble);
    const arch = new THREE.Mesh(new THREE.TorusGeometry(1, 0.05, 8, 24, Math.PI), M.frame);
    arch.position.set(0, 0, -1.2); arch.scale.set(0.545, 0.66, 1); canopy.add(arch);
    const sill = new THREE.Mesh(new THREE.TorusGeometry(1, 0.03, 6, 48), M.frame);
    sill.rotation.x = Math.PI / 2; sill.scale.set(0.56, 1.6, 1); sill.position.set(0, 0.01, -1.6); canopy.add(sill);
  }
  // cockpit as seen from outside: coaming, seat, pilot (hidden in the cockpit view, which has its own interior)
  const pilot = new THREE.Group(); plane.add(pilot);
  put(new THREE.BoxGeometry(0.7, 0.1, 0.45), M.pit, 0, 0.76, -4.75, pilot, false);
  put(new THREE.BoxGeometry(0.5, 0.5, 0.25), M.pit, 0, 0.85, -3.55, pilot, false);
  put(new THREE.SphereGeometry(0.15, 16, 12), M.helmet, 0, 1.0, -3.85, pilot);
  const visor = put(new THREE.SphereGeometry(0.152, 16, 12, -0.9, 1.8, 1.1, 0.8), M.visor, 0, 1.0, -3.85, pilot); visor.rotation.y = Math.PI;
  put(new THREE.BoxGeometry(0.45, 0.35, 0.3), M.flight, 0, 0.75, -3.8, pilot);

  /* national insignia and markings */
  [-1, 1].forEach(side => {
    const z = -5.9, w = fusW(z), slope = Math.atan((fusW(z + 0.35) - fusW(z - 0.35)) / 0.7);
    const modex = decal(0.8, 0.34, (c, W, H) => {
      c.fillStyle = '#23262a'; c.font = `700 ${H * 0.95}px "Barlow Condensed", sans-serif`; c.textAlign = 'center'; c.textBaseline = 'middle';
      c.fillText('101', W / 2, H * 0.55);
    });
    modex.position.set(side * (w + 0.015), 0.06, z); modex.rotation.y = side * (Math.PI / 2 + slope); plane.add(modex);
    const star = decal(0.62, 0.34, (c, W, H) => {
      c.fillStyle = '#6e767d'; c.fillRect(0, H * 0.36, W, H * 0.28);
      c.beginPath(); c.arc(W / 2, H / 2, H * 0.48, 0, Math.PI * 2); c.fill();
      c.fillStyle = '#9aa2a9'; c.beginPath();
      for (let k = 0; k < 10; k++) { const a = -Math.PI / 2 + k * Math.PI / 5, r = k % 2 ? H * 0.17 : H * 0.42; c.lineTo(W / 2 + Math.cos(a) * r, H / 2 + Math.sin(a) * r); }
      c.fill();
    });
    star.position.set(side * (1.02 + 0.37), -0.28, 0.6); star.rotation.y = side * Math.PI / 2; plane.add(star);
    const navy = decal(0.9, 0.22, (c, W, H) => {
      c.fillStyle = '#6e767d'; c.font = `700 ${H * 0.9}px "Barlow Condensed", sans-serif`; c.textAlign = 'center'; c.textBaseline = 'middle';
      c.fillText('NAVY', W / 2, H * 0.55);
    });
    navy.position.set(side * (fusW(4.6) + 0.02), 0.1, 4.6); navy.rotation.y = side * Math.PI / 2; plane.add(navy);
  });
  // warning chevrons near the intakes
  [-1, 1].forEach(side => {
    const d = decal(0.3, 0.3, (c, W, H) => { c.fillStyle = '#c8261f'; c.beginPath(); c.moveTo(0, 0); c.lineTo(W, H / 2); c.lineTo(0, H); c.lineTo(W * 0.3, H / 2); c.fill(); });
    d.position.set(side * 1.02, 0.19, -1.5); d.rotation.x = -Math.PI / 2; d.rotation.z = side > 0 ? Math.PI : 0; plane.add(d);
  });

  /* landing gear and tail hook */
  const gear = new THREE.Group(); plane.add(gear);
  const wheel = (x, y, z, r, w) => {
    const t = put(new THREE.CylinderGeometry(r, r, w, 20), M.tyre, x, y, z, gear); t.rotation.z = Math.PI / 2;
    const h = put(new THREE.CylinderGeometry(r * 0.55, r * 0.55, w * 1.04, 16), M.hub, x, y, z, gear); h.rotation.z = Math.PI / 2;
  };
  const strut = (a, b, r, parent = gear, mat = M.strut) => {
    const d = new THREE.Vector3().subVectors(b, a), m = put(new THREE.CylinderGeometry(r, r, d.length(), 8), mat, 0, 0, 0, parent);
    m.position.copy(a).addScaledVector(d, 0.5); m.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), d.normalize());
  };
  // nose gear: twin wheels, launch bar
  strut(new THREE.Vector3(0, -0.4, -5.0), new THREE.Vector3(0, -1.34, -5.12), 0.07);
  wheel(-0.17, -1.35, -5.12, 0.25, 0.16); wheel(0.17, -1.35, -5.12, 0.25, 0.16);
  strut(new THREE.Vector3(0, -1.2, -5.1), new THREE.Vector3(0, -1.4, -5.7), 0.03);
  put(new THREE.BoxGeometry(0.03, 0.55, 1.1), M.skinFlat, 0.3, -0.62, -5.0, gear);
  // main gear
  [-1, 1].forEach(s => {
    strut(new THREE.Vector3(s * 1.0, -0.42, 1.0), new THREE.Vector3(s * 1.55, -1.22, 1.3), 0.08);
    strut(new THREE.Vector3(s * 1.0, -0.42, 2.0), new THREE.Vector3(s * 1.52, -1.1, 1.35), 0.045);
    wheel(s * 1.62, -1.22, 1.3, 0.38, 0.26);
    const door = put(new THREE.BoxGeometry(0.03, 0.62, 1.2), M.skinFlat, s * 1.3, -0.75, 1.5, gear); door.rotation.z = s * 0.25;
  });
  // arresting hook on its own hinge under the tail: stowed flat, swings down ~30°
  const hook = new THREE.Group(); hook.position.set(0, -0.45, 6.0); plane.add(hook);
  strut(new THREE.Vector3(0, 0, 0), new THREE.Vector3(0, -0.85, 2.1), 0.05, hook, M.dark);
  const hookTip = put(new THREE.BoxGeometry(0.14, 0.1, 0.26), M.dark, 0, -0.88, 2.16, hook);
  put(new THREE.BoxGeometry(0.15, 0.05, 0.08), new THREE.MeshStandardMaterial({ color: lin(0xe8c33a), roughness: 0.6 }), 0, -0.84, 1.9, hook);
  void hookTip;

  /* navigation lights and strobes */
  const lights = navs.map(n => {
    const bulb = put(new THREE.SphereGeometry(0.05, 8, 6), new THREE.MeshBasicMaterial({ color: lin(n.color), toneMapped: false }), n.pos.x, n.pos.y, n.pos.z, plane, false);
    const halo = new THREE.Sprite(new THREE.SpriteMaterial({ map: M.glow, color: lin(n.color), blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false, transparent: true }));
    halo.position.copy(n.pos); halo.scale.setScalar(0.9); plane.add(halo);
    return { ...n, bulb, halo };
  });
  // landing/taxi light on the nose gear
  const taxi = new THREE.Sprite(new THREE.SpriteMaterial({ map: M.glow, color: 0xfff6e0, blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false, transparent: true }));
  taxi.position.set(0, -0.95, -5.25); taxi.scale.setScalar(1.3); gear.add(taxi);

  let t = 0;
  const api = {
    plane, gear, canopy, pilot,
    /** Animate control surfaces, flames and lights. */
    update(dt, { throttle = 0, elev = 0, ail = 0, rud = 0, gearPos = 1, hookPos = 0, flap = 0, live = true } = {}) {
      t += dt;
      // stabilators: pitch plus differential for roll; ailerons; rudders (surface angles follow the eased inputs)
      stabs[0].rotation.x = -elev * 0.3 + ail * 0.15;
      stabs[1].rotation.x = -elev * 0.3 - ail * 0.15;
      ailerons[0].rotation.x = ail * 0.38;              // left aileron down for a right roll
      ailerons[1].rotation.x = -ail * 0.38;             // right aileron up
      rudders.forEach(r => { r.rotation.x = rud * 0.45; });
      flaps.forEach(f => { f.rotation.x = flap * Math.PI / 180; });   // trailing-edge flap, degrees
      hook.rotation.x = -0.38 + hookPos * 0.52;
      gear.visible = gearPos > 0.03;
      gear.scale.y = 0.04 + 0.96 * gearPos;
      const gearDown = gearPos > 0.97;
      const th = live ? throttle : 0, ab = Math.max(0, (th - 0.9) / 0.1), flick = 0.92 + Math.random() * 0.16;
      M.burner.emissiveIntensity = th * 1.5 + ab * 2;
      flames.forEach(f => {
        f.fg.visible = th > 0.03;
        f.outer.scale.set(0.8 + ab * 0.25, 0.8 + ab * 0.25, (0.6 + th * 1.6 + ab * 3.2) * flick);
        f.outer.material.opacity = 0.18 + th * 0.35 + ab * 0.3;
        f.outer.material.color.setHex(ab > 0 ? 0xff8a3a : 0xff6a2a);
        f.core.scale.set(1, 1, (0.5 + th * 1.2 + ab * 1.6) * flick);
        f.core.material.opacity = 0.35 + th * 0.4;
        f.diamonds.forEach((d, k) => { d.visible = ab > 0.05; d.scale.setScalar((0.55 - k * 0.07) * (0.7 + ab * 0.5) * flick); d.material.opacity = ab * (1 - k * 0.15); });
      });
      const strobe = (t % 1.2) < 0.06;
      lights.forEach(l => {
        if (l.strobe) { l.halo.scale.setScalar(strobe ? 4 : 0.001); l.bulb.visible = strobe; }
      });
      taxi.visible = gearDown;
    },
    /** A static copy for parking (shares geometry and materials). */
    parkedCopy(openCanopy = false) {
      const p = plane.clone(true);
      p.traverse(o => {
        if (o.isSprite || (o.material && o.material.blending === THREE.AdditiveBlending)) o.visible = false;
      });
      p.traverse(o => { if (o.material === M.burner) o.material = SHARED.burner; });
      if (openCanopy) p.children.filter(c => c.isGroup && c.position.z === -2.2).forEach(c => { c.rotation.x = 0.55; });
      return mergeMeshes(p, { deep: true });
    },
  };
  api.update(0, {});
  return api;
}

/* ---------- airliner (parked at gates) ---------- */
let AIRLINER = null;
export function buildAirliner() {
  if (AIRLINER) return AIRLINER.clone(true);
  const g = new THREE.Group(), M = shared();
  const white = new THREE.MeshStandardMaterial({ color: lin(0xf3f3f0), roughness: 0.35, metalness: 0.15 });
  const tail = new THREE.MeshStandardMaterial({ color: lin(0x1f4e8c), roughness: 0.4, metalness: 0.1 });
  const put = (geo, mat, x = 0, y = 0, z = 0) => { const m = new THREE.Mesh(geo, mat); m.position.set(x, y, z); m.castShadow = true; m.receiveShadow = true; g.add(m); return m; };
  const R = 2.0, L = [[-19, 0.05], [-18.4, 0.8], [-17.2, 1.5], [-15.5, 1.92], [-13, 2.0], [10, 2.0], [14, 1.7], [17, 1.05], [19.2, 0.3]];
  const yOf = z => z > 10 ? (z - 10) * 0.09 : 0;
  put(loft(L.map(([z, r]) => section(z, r, r, r, 3.6 + yOf(z), 2, 32)), { capStart: true, capEnd: true }), white);
  // windows and cockpit
  const win = side => {
    const c = canvas(2048, 64), x = c.getContext('2d');
    x.fillStyle = '#1f2a33'; for (let i = 0; i < 2048; i += 30) { x.beginPath(); x.roundRect ? x.roundRect(i + 8, 16, 14, 28, 6) : x.rect(i + 8, 16, 14, 28); x.fill(); }
    x.fillStyle = '#1f4e8c'; x.fillRect(0, 54, 2048, 6);
    const m = new THREE.Mesh(new THREE.PlaneGeometry(26, 0.8), new THREE.MeshStandardMaterial({ map: tex(c), transparent: true, roughness: 0.3, polygonOffset: true, polygonOffsetFactor: -2 }));
    m.position.set(side * (Math.sqrt(R * R - 0.16) + 0.02), 4.0, -1); m.rotation.y = side * Math.PI / 2; g.add(m);
  };
  win(-1); win(1);
  {
    // cockpit windscreen band: an arc over the top of the nose (the closing chord stays hidden inside the fuselage)
    const arc = (z, r) => Array.from({ length: 16 }, (_, i) => { const a = (25 + i / 15 * 130) * Math.PI / 180; return new THREE.Vector3(Math.cos(a) * r, 3.6 + Math.sin(a) * r, z); });
    const rOf = z => { for (let i = 0; i < L.length - 1; i++) if (z <= L[i + 1][0]) return L[i][1] + (L[i + 1][1] - L[i][1]) * (z - L[i][0]) / (L[i + 1][0] - L[i][0]); return 2; };
    put(loft([-17.9, -17.4, -16.9].map(z => arc(z, rOf(z) + 0.01))), new THREE.MeshStandardMaterial({ color: lin(0x10161b), roughness: 0.08, metalness: 0.6, polygonOffset: true, polygonOffsetFactor: -2 }));
  }
  // wings, engines, tail
  const wing = side => airfoilSurface([{ s: 1.8, le: -4.5, chord: 7.5 }, { s: 6, le: -2.2, chord: 4.6 }, { s: 17, le: 3.3, chord: 1.6 }], 0.1,
    (s, z, t) => new THREE.Vector3(side * s, 2.4 + (s - 1.8) * 0.09 + t, z));
  put(wing(-1), white); put(wing(1), white);
  [-1, 1].forEach(s => {
    const nac = put(loft([[-4.0, 1.05], [-3.6, 1.2], [-1.0, 1.15], [0.4, 0.75]].map(([z, r]) => section(z, r, r, r, 1.3, 2, 24)), { capEnd: true }), new THREE.MeshStandardMaterial({ color: lin(0xd4d7da), roughness: 0.3, metalness: 0.5 }));
    nac.position.x = s * 5.8; nac.position.z = -2.2;
    put(new THREE.CircleGeometry(0.95, 24), M.dark, s * 5.8, 1.3, -6.15).rotation.y = Math.PI;
    put(new THREE.BoxGeometry(0.3, 1.1, 3.2), white, s * 5.8, 2.1, -3.2);
  });
  put(airfoilSurface([{ s: 5.4, le: 11.5, chord: 6 }, { s: 12.5, le: 16.2, chord: 2.2 }], 0.1, (s, z, t) => new THREE.Vector3(t, s, z)), tail);
  [-1, 1].forEach(side => put(airfoilSurface([{ s: 0.8, le: 13.8, chord: 4 }, { s: 6.2, le: 16.8, chord: 1.5 }], 0.09,
    (s, z, t) => new THREE.Vector3(side * s, 4.6 + s * 0.08 + t, z)), white));
  // gear
  [[0, -15.5, 0.45], [-2.8, 1.2, 0.6], [2.8, 1.2, 0.6]].forEach(([x, z, r]) => {
    put(new THREE.CylinderGeometry(0.12, 0.12, 2.2, 8), M.strut, x, 1.6, z);
    const w = put(new THREE.CylinderGeometry(r, r, 0.5, 16), M.tyre, x, r, z); w.rotation.z = Math.PI / 2;
  });
  AIRLINER = mergeMeshes(g, { deep: true });
  return AIRLINER.clone(true);
}
