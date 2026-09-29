import * as THREE from 'three';
import { SITES, DECK_H, WATER_Y } from './sites.js';
import { RUNWAY_ENDS, OBSTACLES, inRect, inPoly, segDist, toLocal, toWorld, endFrame } from './layout.js';
import { terrainHeight, buildTerrain, coastZ, updateTrees } from './terrain.js';
import { buildAirport, updateAirports, papiSets } from './airport.js';
import { buildCarrier } from './carrier.js';
import { glowTexture } from './environment.js';
import { mergeMeshes } from './geom.js';

export { RUNWAY_ENDS, toLocal, toWorld, endFrame, terrainHeight, coastZ };
export const GEAR = 1.6;
const D2R = Math.PI / 180;
const CARRIER = SITES.find(s => s.kind === 'carrier');
const PAPI_WHITE = new THREE.Color(1, 1, 1), PAPI_RED = new THREE.Color(0xff3b30).convertSRGBToLinear();

/** What's under a world point: { type, h, site?, rw?, lx?, lz? } */
export function surfaceAt(x, z) {
  for (const s of SITES) {
    const dx = x - s.x, dz = z - s.z;
    if (dx * dx + dz * dz > s.r2) continue;
    const [lx, lz] = toLocal(s, x, z);
    if (s.kind === 'carrier') {
      if (inPoly(s.deck, lx, lz)) return { type: 'deck', h: DECK_H, site: s, lx, lz };
      continue;
    }
    const rw = s.rws.find(r => inRect(r.rect, lx, lz));
    if (rw) return { type: 'runway', h: 0, site: s, rw, lx, lz };
    if (s.segs.some(g => segDist(g, lx, lz) <= g.w / 2) || s.joints.some(j => (lx - j.x) ** 2 + (lz - j.z) ** 2 <= j.r * j.r))
      return { type: 'taxi', h: 0, site: s, lx, lz };
    if (s.aprons.some(a => inRect(a, lx, lz))) return { type: 'apron', h: 0, site: s, lx, lz };
  }
  const h = terrainHeight(x, z);
  return h < WATER_Y ? { type: 'water', h: WATER_Y } : { type: 'grass', h };
}
export const PAVED_TYPES = new Set(['runway', 'taxi', 'apron', 'deck']);

/** Buildings, parked aircraft and the carrier island. */
export function obstacleAt(x, z, alt) {
  return OBSTACLES.find(o => alt < o.top && (x - o.x) ** 2 + (z - o.z) ** 2 < o.r * o.r) || null;
}

/** Arrested landing: which wire (1–4, 0 = bolter) and distance from the landing-area centreline. */
export function deckLanding(x, z) {
  const [lx, lz] = toLocal(CARRIER.landFrame, x, z), d = -lz, W = CARRIER.landing.wires;
  let wire = 0;
  if (Math.abs(lx) <= 15 && d > -3) for (let i = 0; i < W.length; i++) if (d <= W[i] + 1) { wire = i + 1; break; }
  return { wire, off: Math.abs(lx) };
}

const siteGroups = new Map();
let carrierApi = null;
export function buildWorld(scene, renderer, jet) {
  buildTerrain(scene, renderer);
  for (const s of SITES) {
    const g = new THREE.Group();
    g.position.set(s.x, 0, s.z); g.rotation.y = s.yaw;
    if (s.kind === 'carrier') carrierApi = buildCarrier(g, s, jet);
    else buildAirport(g, s, renderer, jet);
    mergeMeshes(g, { cell: 400 });
    scene.add(g); siteGroups.set(s.id, g);
  }
}

export function updateWorld(dt, time, x, z) {
  updateAirports(time, x, z);
  updateTrees(x, z);
  if (carrierApi) carrierApi.update(dt);
}

/** PAPIs at every runway end and the carrier's lens. */
export function updateLandingAids(x, z, alt) {
  for (const p of papiSets) {
    const { along } = endFrame(p.end, x, z);
    const ang = along > 0 ? Math.atan2(alt - p.end.h + GEAR, along) / D2R : 0;
    p.lights.forEach((l, i) => {
      const c = ang > p.end.thr[i] ? PAPI_WHITE : PAPI_RED;
      l.face.material.color.copy(c); l.glow.material.color.copy(c);
    });
  }
  if (carrierApi) {
    const e = RUNWAY_ENDS.find(r => r.carrier), { along } = endFrame(e, x, z);
    carrierApi.setBall(along > 0 ? Math.atan2(alt - e.h + GEAR, along) / D2R - e.glide : 0);
  }
}

let routeMesh = null, routeTex = null;
/** Green taxi-route lights for the chosen start (or none). */
export function showRoute(site, route) {
  if (routeMesh) { routeMesh.parent.remove(routeMesh); routeMesh.geometry.dispose(); routeMesh = null; }
  if (!route) return;
  const pts = [];
  for (let i = 0; i < route.length - 1; i++) {
    const [ax, az] = route[i], [bx, bz] = route[i + 1], len = Math.hypot(bx - ax, bz - az);
    for (let dd = 0; dd < len; dd += 15) pts.push(ax + (bx - ax) * dd / len, 0.3, az + (bz - az) * dd / len);
  }
  routeTex = routeTex || glowTexture();
  const geo = new THREE.BufferGeometry(); geo.setAttribute('position', new THREE.Float32BufferAttribute(pts, 3));
  routeMesh = new THREE.Points(geo, new THREE.PointsMaterial({ color: new THREE.Color(0x3cff7a).convertSRGBToLinear(), map: routeTex, size: 1.8, sizeAttenuation: true, transparent: true,
    depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: false }));
  siteGroups.get(site.id).add(routeMesh);
}
