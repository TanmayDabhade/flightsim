// Pure geometry derived from sites.js: local frames, runway ends, paved areas and obstacles. No three.js here.
import { SITES, DECK_H, AIM } from './sites.js';

const D2R = Math.PI / 180;
const PAPI_THR = [3.5, 3.17, 2.83, 2.5];

export const inRect = (r, x, z) => x >= r.x0 && x <= r.x1 && z >= r.z0 && z <= r.z1;
export function inPoly(pts, x, z) {
  let inside = false;
  for (let i = 0, j = pts.length - 1; i < pts.length; j = i++) {
    const [xi, zi] = pts[i], [xj, zj] = pts[j];
    if ((zi > z) !== (zj > z) && x < (xj - xi) * (z - zi) / (zj - zi) + xi) inside = !inside;
  }
  return inside;
}
export function segDist(g, x, z) {
  const dx = g.bx - g.ax, dz = g.bz - g.az;
  const t = Math.max(0, Math.min(1, ((x - g.ax) * dx + (z - g.az) * dz) / (dx * dx + dz * dz)));
  return Math.hypot(x - g.ax - dx * t, z - g.az - dz * t);
}

/** A frame is { x, z, hdg, yaw, cos, sin }: local -z points along hdg, +x to its right. */
export function makeFrame(x, z, hdg) {
  return { x, z, hdg, yaw: -hdg * D2R, cos: Math.cos(hdg * D2R), sin: Math.sin(hdg * D2R) };
}
export function toLocal(f, x, z) {
  const dx = x - f.x, dz = z - f.z;
  return [dx * f.cos + dz * f.sin, -dx * f.sin + dz * f.cos];
}
export function toWorld(f, lx, lz) {
  return [f.x + lx * f.cos - lz * f.sin, f.z + lx * f.sin + lz * f.cos];
}
const rwyNum = hdg => String(((Math.round(hdg / 10) % 36) + 36) % 36 || 36).padStart(2, '0');

export const RUNWAY_ENDS = [];
/** Obstacles in world space: circles { x, z, r, top } — buildings are split into several circles. */
export const OBSTACLES = [];

for (const s of SITES) {
  Object.assign(s, makeFrame(s.x, s.z, s.hdg));
  s.rws = []; s.segs = []; s.joints = []; s.aprons = s.aprons || []; s.parked = s.parked || [];
  const b = { x0: Infinity, x1: -Infinity, z0: Infinity, z1: -Infinity };
  const grow = (x, z, m = 0) => { b.x0 = Math.min(b.x0, x - m); b.x1 = Math.max(b.x1, x + m); b.z0 = Math.min(b.z0, z - m); b.z1 = Math.max(b.z1, z + m); };
  const base = s.kind === 'carrier' ? DECK_H : 0;
  if (s.kind === 'carrier') {
    s.deck.forEach(([x, z]) => grow(x, z));
    const L = s.landing, a = L.angle * D2R;
    // landing frame in carrier-local coords: origin at the stern point, -z toward the angled deck's far end
    s.landLocal = (lx, lz) => [L.x + lx * Math.cos(a) + lz * Math.sin(a), L.z - lx * Math.sin(a) + lz * Math.cos(a)];
    const [ox, oz] = toWorld(s, L.x, L.z);
    s.landFrame = makeFrame(ox, oz, s.hdg - L.angle);
    RUNWAY_ENDS.push({ site: s, frame: s.landFrame, rw: { x: 0, hw: L.hw }, dir: -1, aimZ: -L.wires[2], h: DECK_H,
      name: s.name, glide: 3.5, thr: PAPI_THR.map(t => t + 0.5), carrier: true });
  } else {
    const multi = s.runways.length > 1;
    for (const r of s.runways) {
      const rw = { ...r, hw: r.w / 2, rect: { x0: r.x - r.w / 2, x1: r.x + r.w / 2, z0: r.z - r.len / 2, z1: r.z + r.len / 2 } };
      const suffix = dir => !multi || r.x === 0 ? '' : ((r.x < 0) === (dir < 0) ? 'L' : 'R');
      rw.ends = [-1, 1].map(dir => {
        const e = { site: s, frame: s, rw, dir, h: 0, glide: 3, thr: PAPI_THR,
          aimZ: r.z - dir * (r.len / 2 - AIM), thrZ: r.z - dir * r.len / 2,
          name: rwyNum(dir < 0 ? s.hdg : s.hdg + 180) + suffix(dir) };
        RUNWAY_ENDS.push(e); return e;
      });
      rw.name = `${rw.ends[0].name}-${rw.ends[1].name}`;
      s.rws.push(rw);
      grow(rw.rect.x0, rw.rect.z0, 40); grow(rw.rect.x1, rw.rect.z1, 40);
    }
    for (const t of s.taxiways) {
      for (let i = 0; i < t.pts.length - 1; i++) {
        const [ax, az] = t.pts[i], [bx, bz] = t.pts[i + 1];
        s.segs.push({ ax, az, bx, bz, w: t.w, name: t.name });
      }
      t.pts.forEach(([x, z]) => { s.joints.push({ x, z, r: t.w * 1.1 }); grow(x, z, t.w); });
    }
    s.aprons.forEach(a => { grow(a.x0, a.z0); grow(a.x1, a.z1); });
  }
  // obstacles: buildings and parked aircraft, as circles covering each footprint
  const addRect = (cx, cz, w, d, top, kind = 'building') => {
    const r = Math.min(w, d) / 2, n = Math.max(1, Math.ceil(Math.max(w, d) / Math.min(w, d)));
    for (let i = 0; i < n; i++) {
      const t = n === 1 ? 0 : (i / (n - 1) - 0.5);
      const [lx, lz] = w > d ? [cx + t * (w - 2 * r), cz] : [cx, cz + t * (d - 2 * r)];
      const [x, z] = toWorld(s, lx, lz);
      OBSTACLES.push({ x, z, r: r * 1.15, top: base + top, kind });
    }
  };
  (s.buildings || []).forEach(o => {
    grow(o.x, o.z, Math.max(o.w || o.r || 10, o.d || o.r || 10));
    if (o.type === 'tower') addRect(o.x, o.z, 12, 12, o.h + 6);
    else if (o.type === 'tank') addRect(o.x, o.z, o.r * 2, o.r * 2, o.h);
    else if (o.type !== 'lot' && o.type !== 'bridge') addRect(o.x, o.z, o.w, o.d, o.h + (o.type === 'hangar' ? o.w * 0.18 : 0));
  });
  s.parked.forEach(p => {
    const [x, z] = toWorld(s, p.x, p.z);
    if (p.type === 'airliner') OBSTACLES.push({ x, z, r: 19, top: base + 12, kind: 'aircraft' });
    else OBSTACLES.push({ x, z, r: 7.5, top: base + 5, kind: 'aircraft' });
  });
  if (s.island) { const I = s.island; addRect((I.x0 + I.x1) / 2, (I.z0 + I.z1) / 2, I.x1 - I.x0, I.z1 - I.z0, I.h, 'island'); }
  s.bounds = b;
  s.r2 = Math.max(b.x0 ** 2, b.x1 ** 2) + Math.max(b.z0 ** 2, b.z1 ** 2);
}

export function pavedLocal(s, x, z) {
  return s.rws.some(r => inRect(r.rect, x, z)) || s.segs.some(g => segDist(g, x, z) <= g.w / 2)
    || s.joints.some(j => (x - j.x) ** 2 + (z - j.z) ** 2 <= j.r * j.r) || s.aprons.some(a => inRect(a, x, z));
}

/** Distance outside a site's footprint (0 inside), in metres. */
export function outsideSite(s, x, z) {
  const [lx, lz] = toLocal(s, x, z), b = s.bounds;
  const dx = Math.max(b.x0 - lx, 0, lx - b.x1), dz = Math.max(b.z0 - lz, 0, lz - b.z1);
  return Math.hypot(dx, dz);
}
export const clearOfSites = (x, z, m) => SITES.every(s => outsideSite(s, x, z) > m);

/** Distance before the aim point (m, positive while approaching) and lateral offset, in a runway end's frame. */
export function endFrame(e, x, z) {
  const [lx, lz] = toLocal(e.frame, x, z);
  return { along: (e.aimZ - lz) * e.dir, cross: lx - e.rw.x, lx, lz };
}
