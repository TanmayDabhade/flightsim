import * as THREE from 'three';
import { DECK_H, WATER_Y } from './sites.js';
import { loft, stationAt } from './geom.js';
import { glowTexture } from './environment.js';
import { rng } from './noise.js';

const lin = hex => new THREE.Color(hex).convertSRGBToLinear();
function canvas(w, h = w) { const c = document.createElement('canvas'); c.width = w; c.height = h; return c; }
const D2R = Math.PI / 180;
const GEAR = 1.6;
const BALL_RED = new THREE.Color(0xff2a1a).convertSRGBToLinear(), BALL_AMBER = new THREE.Color(0xffb020).convertSRGBToLinear();

// hull stations: z, half-width at the gallery deck, half-width at the waterline, keel depth
const HULL = [
  [-177, 1.5, 0.3, -2], [-168, 8, 1.8, -6], [-152, 15, 5.5, -10], [-125, 23, 11.5, -12], [-85, 29.5, 17.5, -12.5],
  [-25, 32, 20, -12.5], [70, 32, 20, -12.5], [120, 31, 19, -11.5], [150, 29.5, 16.5, -8.5], [166, 28, 14.5, -4],
];

function hullGeometry() {
  const top = DECK_H - 3, rings = [];
  for (let z = HULL[0][0]; z <= HULL[HULL.length - 1][0] + 0.01; z += 4) {
    const [T, Wl, keel] = stationAt(HULL, z);
    const right = [[T, top], [T * 0.985, top - 5], [Wl + (T - Wl) * 0.55, 3], [Wl, WATER_Y], [Wl * 0.96, -5], [Wl * 0.78, -8.5], [Wl * 0.42, keel + 0.8], [0.01, keel]];
    const left = right.slice().reverse().map(([x, y]) => [-x, y]);
    rings.push([...right, ...left.slice(1)].map(([x, y]) => new THREE.Vector3(x, y, z)));
  }
  const g = loft(rings, { capStart: true, capEnd: true });
  const p = g.attributes.position, col = new Float32Array(p.count * 3);
  const grey = lin(0x737b83), greyHi = lin(0x7f878e), boot = lin(0x1d1f22), red = lin(0x6f2a26);
  for (let i = 0; i < p.count; i++) {
    const y = p.getY(i);
    const c = y < WATER_Y - 0.4 ? red : y < WATER_Y + 1.1 ? boot : grey.clone().lerp(greyHi, Math.min(1, (y - 1) / 14));
    col[i * 3] = c.r; col[i * 3 + 1] = c.g; col[i * 3 + 2] = c.b;
  }
  g.setAttribute('color', new THREE.BufferAttribute(col, 3));
  return g;
}

/* ---------- flight deck painting ---------- */
function deckTexture(s) {
  const X0 = -56, X1 = 42, Z0 = -176, Z1 = 168, PPM = 9;
  const W = (X1 - X0) * PPM, H = (Z1 - Z0) * PPM, c = canvas(W, H), g = c.getContext('2d'), R = rng(5);
  const P = (x, z) => [(x - X0) * PPM, (z - Z0) * PPM];
  const L = (lx, d) => P(...s.landLocal(lx, -d));
  const path = pts => { g.beginPath(); pts.forEach((p, i) => i ? g.lineTo(...p) : g.moveTo(...p)); g.closePath(); };
  // clip everything to the deck outline
  path(s.deck.map(([x, z]) => P(x, z))); g.clip();
  g.fillStyle = '#3c3f43'; g.fillRect(0, 0, W, H);
  for (let i = 0; i < 26000; i++) {                               // non-skid speckle
    g.fillStyle = R() < 0.5 ? 'rgba(255,255,255,0.05)' : 'rgba(0,0,0,0.08)';
    g.fillRect(R() * W, R() * H, 1 + R() * 2, 1 + R() * 2);
  }
  for (let i = 0; i < 70; i++) {                                  // large mottling
    g.fillStyle = `rgba(${R() < 0.5 ? '0,0,0' : '90,90,90'},${0.04 + R() * 0.05})`;
    g.beginPath(); g.ellipse(R() * W, R() * H, 20 + R() * 120, 20 + R() * 200, R() * 3, 0, Math.PI * 2); g.fill();
  }
  // tyre rubber and exhaust streaks in the landing area and along the catapults
  g.lineCap = 'round';
  for (let i = 0; i < 260; i++) {
    const lx = (R() - 0.5) * 12, d0 = 15 + R() * 80, d1 = d0 + 40 + R() * 150;
    g.strokeStyle = `rgba(10,10,10,${0.05 + R() * 0.12})`; g.lineWidth = 2 + R() * 5;
    g.beginPath(); g.moveTo(...L(lx, d0)); g.lineTo(...L(lx + (R() - 0.5) * 2, d1)); g.stroke();
  }
  s.cats.forEach(ct => {
    for (let i = 0; i < 40; i++) {
      const x = ct.x + (R() - 0.5) * 4; g.strokeStyle = `rgba(10,10,10,${0.05 + R() * 0.1})`; g.lineWidth = 2 + R() * 4;
      g.beginPath(); g.moveTo(...P(x, ct.z0 + 10)); g.lineTo(...P(x, ct.z1)); g.stroke();
    }
  });
  // tie-down pad eyes
  g.fillStyle = 'rgba(0,0,0,0.35)';
  for (let x = X0; x < X1; x += 4.5) for (let z = Z0; z < Z1; z += 4.5) g.fillRect(...P(x, z), 2, 2);

  const line = (a, b, w, col, dash) => {
    g.strokeStyle = col; g.lineWidth = w * PPM; g.setLineDash(dash ? dash.map(v => v * PPM) : []);
    g.beginPath(); g.moveTo(...a); g.lineTo(...b); g.stroke(); g.setLineDash([]);
  };
  const Lw = s.landing.hw, Llen = s.landing.len;
  // landing area: solid edges, dashed centreline, stern ramp stripes
  line(L(-Lw, 0), L(-Lw, Llen), 0.45, '#ecebe4');
  line(L(Lw, 0), L(Lw, Llen), 0.45, '#ecebe4');
  line(L(0, 2), L(0, Llen), 0.35, '#ecebe4', [3, 3]);
  for (let k = -Lw; k < Lw; k += 3) { g.fillStyle = (k / 3) % 2 ? '#ecebe4' : '#c8261f'; path([L(k, 0), L(k + 3, 0), L(k + 3, 1.2), L(k, 1.2)]); g.fill(); }
  // red/white foul line along the starboard side of the landing area
  for (let d = 0; d < Llen; d += 4) line(L(Lw + 1.5, d), L(Lw + 1.5, d + 2), 0.5, (d / 4) % 2 ? '#ecebe4' : '#c8261f');
  // wires painted pendant markers
  s.landing.wires.forEach(d => { line(L(-14, d), L(14, d), 0.3, '#1a1a1a'); [-14, 14].forEach(x => line(L(x, d - 1), L(x, d + 1), 0.7, '#ecebe4')); });
  // catapult tracks, shuttle, jet blast deflector outlines
  s.cats.forEach(ct => {
    line(P(ct.x, ct.z0), P(ct.x, ct.z1 + 1), 0.25, '#9ea3a8');
    line(P(ct.x - 1.6, ct.z0), P(ct.x - 1.6, ct.z1 + 3), 0.18, '#ecebe4', [2, 3]);
    line(P(ct.x + 1.6, ct.z0), P(ct.x + 1.6, ct.z1 + 3), 0.18, '#ecebe4', [2, 3]);
    g.strokeStyle = '#e8c33a'; g.lineWidth = 0.35 * PPM; g.strokeRect(...P(ct.x - 6, ct.z0 + 4), 12 * PPM, 5 * PPM);
    g.fillStyle = 'rgba(232,195,58,0.25)'; g.fillRect(...P(ct.x - 6, ct.z0 + 4), 12 * PPM, 5 * PPM);
  });
  // elevators and deck-edge safety line
  [[40, -75, -52], [40, 36, 58], [40, 68, 90]].forEach(([x, z0, z1]) => {
    g.strokeStyle = '#e8c33a'; g.lineWidth = 0.3 * PPM; g.strokeRect(...P(x - 16, z0), 16 * PPM, (z1 - z0) * PPM);
  });
  g.strokeStyle = '#ecebe4'; g.lineWidth = 0.3 * PPM; g.setLineDash([2 * PPM, 2 * PPM]);
  path(s.deck.map(([x, z]) => { const cx = x * 0.97, cz = z * 0.992; return P(cx, cz); })); g.stroke(); g.setLineDash([]);
  // big bow number, readable from aft
  g.fillStyle = '#ecebe4'; g.font = `700 ${22 * PPM}px "Barlow Condensed", sans-serif`; g.textAlign = 'center'; g.textBaseline = 'middle';
  g.fillText('73', ...P(4, -135));
  g.font = `700 ${7 * PPM}px "Barlow Condensed", sans-serif`; g.fillText('73', ...L(0, Llen - 20));

  const t = new THREE.CanvasTexture(c); t.encoding = THREE.sRGBEncoding; t.anisotropy = 16;
  return { tex: t, X0, Z0, W: X1 - X0, H: Z1 - Z0 };
}

function foamTexture() {
  const c = canvas(256, 512), g = c.getContext('2d'), R = rng(8);
  for (let i = 0; i < 2600; i++) {
    const y = R() * 512, spread = 20 + y / 512 * 110, x = 128 + (R() - 0.5) * 2 * spread;
    const a = (1 - y / 512) * (0.25 + R() * 0.4);
    g.fillStyle = `rgba(255,255,255,${a})`; g.beginPath(); g.arc(x, y, 1 + R() * 4, 0, Math.PI * 2); g.fill();
  }
  const t = new THREE.CanvasTexture(c); t.encoding = THREE.sRGBEncoding; return t;
}

export function buildCarrier(g, s, jet) {
  const grey = new THREE.MeshStandardMaterial({ color: lin(0x7a8289), roughness: 0.7, metalness: 0.25 });
  const greyDark = new THREE.MeshStandardMaterial({ color: lin(0x4d545a), roughness: 0.75, metalness: 0.2 });
  const glass = new THREE.MeshStandardMaterial({ color: lin(0x1b252c), roughness: 0.06, metalness: 0.7 });
  const white = new THREE.MeshStandardMaterial({ color: lin(0xe8e8e4), roughness: 0.5 });
  const black = new THREE.MeshStandardMaterial({ color: lin(0x1a1b1d), roughness: 0.8 });
  const put = (geo, mat, x, y, z, parent = g) => { const m = new THREE.Mesh(geo, mat); m.position.set(x, y, z); m.castShadow = true; m.receiveShadow = true; parent.add(m); return m; };

  /* hull */
  put(hullGeometry(), new THREE.MeshStandardMaterial({ vertexColors: true, roughness: 0.72, metalness: 0.2 }), 0, 0, 0);
  // hangar bay openings and hull details
  [[1, 40, 64], [1, -70, -48], [-1, 90, 110]].forEach(([side, z0, z1]) => {
    const m = put(new THREE.PlaneGeometry(z1 - z0, 6), black, side * 31.85, 10.5, (z0 + z1) / 2); m.rotation.y = side * Math.PI / 2;
  });
  [-1, 1].forEach(side => {                                    // anchors
    const a = put(new THREE.BoxGeometry(0.4, 2.6, 2.2), black, side * 7.4, 9, -160); a.rotation.y = side * 0.5;
  });

  /* flight deck: slab plus painted top */
  const shape = new THREE.Shape();
  s.deck.forEach(([x, z], i) => i ? shape.lineTo(x, -z) : shape.moveTo(x, -z));
  const slab = new THREE.ExtrudeGeometry(shape, { depth: 3, bevelEnabled: false });
  slab.rotateX(-Math.PI / 2);
  put(slab, greyDark, 0, DECK_H - 3.02, 0);
  const D = deckTexture(s);
  const top = new THREE.ShapeGeometry(shape);
  top.rotateX(-Math.PI / 2);
  const tp = top.attributes.position, uv = top.attributes.uv;
  for (let i = 0; i < tp.count; i++) uv.setXY(i, (tp.getX(i) - D.X0) / D.W, 1 - (tp.getZ(i) - D.Z0) / D.H);
  const deck = put(top, new THREE.MeshStandardMaterial({ map: D.tex, roughness: 0.88, metalness: 0.05 }), 0, DECK_H + 0.01, 0);
  deck.castShadow = false;
  // catwalk lip under the deck edge
  const lip = new THREE.ExtrudeGeometry(shape, { depth: 0.6, bevelEnabled: true, bevelThickness: 0, bevelSize: 1.2, bevelSegments: 1 });
  lip.rotateX(-Math.PI / 2);
  put(lip, black, 0, DECK_H - 1.6, 0);

  /* arresting wires across the angled deck */
  const wireMat = new THREE.MeshStandardMaterial({ color: lin(0x2b2b2b), roughness: 0.4, metalness: 0.8 });
  const landYaw = s.landing.angle * D2R;
  s.landing.wires.forEach(d => {
    const [x, z] = s.landLocal(0, -d);
    const w = put(new THREE.CylinderGeometry(0.07, 0.07, 30, 6), wireMat, x, DECK_H + 0.14, z);
    w.rotation.set(0, landYaw, Math.PI / 2);
    [-15, 15].forEach(lx => { const [sx, sz] = s.landLocal(lx, -d); put(new THREE.BoxGeometry(0.8, 0.3, 0.5), greyDark, sx, DECK_H + 0.15, sz).rotation.y = landYaw; });
  });
  // catapult shuttles and raised jet blast deflectors (lowered for the jet on cat 1)
  s.cats.forEach((ct, i) => {
    put(new THREE.BoxGeometry(0.5, 0.2, 1.2), greyDark, ct.x, DECK_H + 0.1, ct.z0 - 1);
    const jbd = put(new THREE.BoxGeometry(12, 0.3, 5), greyDark, ct.x, DECK_H + 0.2 + (i ? 1.6 : 0), ct.z0 + 6.5);
    jbd.rotation.x = i ? -1.1 : 0;
  });

  /* island */
  const I = s.island, ix = (I.x0 + I.x1) / 2;
  put(new THREE.BoxGeometry(10, 10, 50), grey, ix, DECK_H + 5, 5);
  put(new THREE.BoxGeometry(9.2, 6, 40), grey, ix + 0.3, DECK_H + 13, 3);
  put(new THREE.BoxGeometry(9.4, 1.4, 40.2), glass, ix + 0.3, DECK_H + 14.2, 3);        // flag bridge windows
  put(new THREE.BoxGeometry(8.4, 4.2, 24), grey, ix + 0.6, DECK_H + 18.1, 0);
  const bw = put(new THREE.BoxGeometry(8.8, 1.6, 24.4), glass, ix + 0.6, DECK_H + 18.6, 0); bw.castShadow = false;
  put(new THREE.BoxGeometry(9.6, 0.4, 25.2), greyDark, ix + 0.6, DECK_H + 20.3, 0);
  // mast, yards and radars
  put(new THREE.CylinderGeometry(0.45, 0.7, 16, 8), grey, ix + 0.6, DECK_H + 28, -2);
  [[-1, 0.3, 25], [1, 0.3, 26]].forEach(([k, r, y]) => {
    const leg = put(new THREE.CylinderGeometry(r, r, 11, 6), grey, ix + 0.6 + k * 2.2, DECK_H + y, -2 + 1.5);
    leg.rotation.z = k * 0.18;
  });
  put(new THREE.BoxGeometry(7, 0.35, 0.35), greyDark, ix + 0.6, DECK_H + 31, -2);
  put(new THREE.BoxGeometry(5, 0.3, 0.3), greyDark, ix + 0.6, DECK_H + 34, -2);
  const radarA = new THREE.Group(); radarA.position.set(ix + 0.6, DECK_H + 36.4, -2); g.add(radarA);
  put(new THREE.BoxGeometry(5.5, 1.4, 0.35), greyDark, 0, 0, 0, radarA);
  const radarB = new THREE.Group(); radarB.position.set(ix + 0.3, DECK_H + 23, 16); g.add(radarB);
  const arr = put(new THREE.BoxGeometry(4.2, 4.2, 0.4), greyDark, 0, 0, 0, radarB); arr.rotation.x = -0.25;
  put(new THREE.CylinderGeometry(0.6, 0.8, 2, 8), grey, ix + 0.3, DECK_H + 21, 16);
  for (let k = 0; k < 6; k++) put(new THREE.CylinderGeometry(0.06, 0.06, 5 + (k % 3) * 2, 4), greyDark, ix - 2 + k * 1.1, DECK_H + 22 + (k % 3), -12 + k * 3);
  // hull number on both faces of the island
  const numTex = (() => {
    const c = canvas(512, 256), x = c.getContext('2d');
    x.font = '700 230px "Barlow Condensed", sans-serif'; x.textAlign = 'center'; x.textBaseline = 'middle';
    x.fillStyle = '#1d2024'; x.fillText('73', 262, 138); x.fillStyle = '#f1f0ea'; x.fillText('73', 256, 132);
    const t = new THREE.CanvasTexture(c); t.encoding = THREE.sRGBEncoding; return t;
  })();
  [-1, 1].forEach(side => {
    const n = new THREE.Mesh(new THREE.PlaneGeometry(9, 4.5), new THREE.MeshStandardMaterial({ map: numTex, transparent: true, roughness: 0.6, polygonOffset: true, polygonOffsetFactor: -2 }));
    n.position.set(ix + side * 5.02, DECK_H + 6, 12); n.rotation.y = side * Math.PI / 2; g.add(n);
  });
  // close-in weapons and sponsons at the deck corners
  [[35, -125], [-33, -118], [33, 158], [-33, 156]].forEach(([x, z]) => {
    put(new THREE.CylinderGeometry(3, 3.4, 1.4, 12), grey, x, DECK_H - 7, z);
    put(new THREE.CylinderGeometry(0.9, 1.1, 2.2, 12), white, x, DECK_H - 5.2, z);
    put(new THREE.SphereGeometry(0.9, 12, 8, 0, Math.PI * 2, 0, Math.PI / 2), white, x, DECK_H - 4.1, z);
  });

  /* landing lens ("meatball") on the port side of the landing area */
  const [mx, mz] = s.landLocal(-22, -s.landing.wires[2] + 8);
  const lens = new THREE.Group(); lens.position.set(mx, DECK_H, mz); lens.rotation.y = landYaw; g.add(lens);
  put(new THREE.BoxGeometry(1.8, 4.2, 1), black, 0, 2.6, 0, lens);
  const glow = glowTexture();
  const lightSprite = (color, x, y, size) => {
    const sp = new THREE.Sprite(new THREE.SpriteMaterial({ map: glow, color: lin(color), blending: THREE.AdditiveBlending, depthWrite: false, toneMapped: false, transparent: true }));
    sp.position.set(x, y, 0.6); sp.scale.setScalar(size); lens.add(sp); return sp;
  };
  for (let k = 0; k < 5; k++) { lightSprite(0x27ff5a, -2.2 - k * 0.8, 2.6, 1.1); lightSprite(0x27ff5a, 2.2 + k * 0.8, 2.6, 1.1); }
  const ball = lightSprite(0xffb020, 0, 2.6, 2.6);
  [-1.1, 1.1].forEach(x => put(new THREE.BoxGeometry(0.15, 2.6, 0.15), greyDark, x, 1.3, 0, lens));

  /* parked aircraft */
  s.parked.forEach(p => {
    const j = jet.parkedCopy(Math.random() < 0.5);
    j.position.set(p.x, DECK_H + GEAR, p.z); j.rotation.y = p.yaw; g.add(j);
  });

  /* bow wave and wake */
  const foam = foamTexture();
  const foamMat = new THREE.MeshBasicMaterial({ map: foam, transparent: true, depthWrite: false, opacity: 0.85, toneMapped: false,
    polygonOffset: true, polygonOffsetFactor: -4, polygonOffsetUnits: -4 });
  const wake = new THREE.Mesh(new THREE.PlaneGeometry(90, 1400), foamMat);
  wake.rotation.x = -Math.PI / 2; wake.position.set(0, WATER_Y + 0.05, 165 + 700); g.add(wake);
  [-1, 1].forEach(side => {
    const bw2 = new THREE.Mesh(new THREE.PlaneGeometry(30, 140), foamMat);
    bw2.rotation.x = -Math.PI / 2; bw2.rotation.z = side * 0.42; bw2.position.set(side * 20, WATER_Y + 0.06, -120); g.add(bw2);
  });

  return {
    update(dt) { radarA.rotation.y += dt * 1.6; radarB.rotation.y += dt * 0.9; },
    /** Glide-slope deviation in degrees (+ high): moves the ball up/down, red when dangerously low. */
    setBall(dev) {
      ball.position.y = 2.6 + Math.max(-1.8, Math.min(1.8, dev * 1.6));
      ball.material.color.copy(dev < -0.9 ? BALL_RED : BALL_AMBER);
    },
  };
}
