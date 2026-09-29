// Flight plans: a departure fix off the runway (or the bow), then an approach to the destination runway (or
// the carrier's angled deck) through an initial and a final approach fix on its extended centreline.
// Pure data and geometry; the EFB shows it, the HUD and map steer by it.
import { RUNWAY_ENDS, toWorld } from './layout.js';

const D2R = Math.PI / 180, FT = 3.281;

/** A point on a runway end's extended centreline, `d` metres before its aim point (negative: beyond it). */
export function onCentreline(e, d) { return toWorld(e.frame, e.rw.x, e.aimZ - d * e.dir); }
export const endsOf = site => RUNWAY_ENDS.filter(e => e.site === site);

/** The runway end whose approach starts closest to (x, z), so the arrival comes in from our side. */
export function pickArrival(site, x, z) {
  let best = null, bd = Infinity;
  for (const e of endsOf(site)) {
    const [ax, az] = onCentreline(e, e.carrier ? 10000 : 14000), d = Math.hypot(ax - x, az - z);
    if (d < bd) { bd = d; best = e; }
  }
  return best;
}

/** Where the departure leg ends: 5 km past the far end of the take-off runway, or 6 km off the bow. */
export function departureFix(site, depEnd) {
  if (site.kind === 'carrier') return toWorld(site, 0, -6000);
  return onCentreline(depEnd, -(depEnd.rw.len + 5000));
}

/**
 * Build a plan to `dest`. `dep` is the departure fix [x, z] (omit it once airborne); (x, z) is where we are.
 * Waypoints carry world x/z, a target altitude in feet and a kind: dep, iaf, faf, rwy.
 */
export function buildPlan({ origin, dest, dep, x, z }) {
  const wps = [];
  if (dep) wps.push({ id: 'DEP', name: `${origin.code} departure`, x: dep[0], z: dep[1], alt: 3000, kind: 'dep' });
  const from = wps.length ? wps[0] : { x, z };
  const arr = pickArrival(dest, from.x, from.z), glide = Math.tan(arr.glide * D2R);
  const iafD = arr.carrier ? 10000 : 14000, fafD = arr.carrier ? 5000 : 7000;
  const [ix, iz] = onCentreline(arr, iafD), [fx, fz] = onCentreline(arr, fafD), [rx, rz] = onCentreline(arr, 0);
  const rwy = arr.carrier ? 'CVN' : `RW${arr.name}`;
  wps.push(
    { id: 'IAF', name: `${rwy} initial approach`, x: ix, z: iz, alt: arr.carrier ? 1200 : 3000, kind: 'iaf' },
    { id: 'FAF', name: `${rwy} final approach fix`, x: fx, z: fz, alt: Math.round((arr.h + fafD * glide) * FT / 10) * 10, kind: 'faf' },
    { id: rwy, name: arr.carrier ? `${dest.name} deck` : `${dest.code} runway ${arr.name}`, x: rx, z: rz, alt: Math.round(arr.h * FT), kind: 'rwy', end: arr },
  );
  return { origin, dest, arr, wps, active: 0 };
}

/** Move to the next waypoint once we're close to the active one (the runway itself completes on landing). */
export function sequence(plan, x, z) {
  const wp = plan.wps[plan.active];
  if (!wp || wp.kind === 'rwy') return false;
  if (Math.hypot(wp.x - x, wp.z - z) < (wp.kind === 'faf' ? 1200 : 2000)) { plan.active++; return true; }
  return false;
}

export const bearing = (x0, z0, x1, z1) => ((-Math.atan2(-(x1 - x0), -(z1 - z0)) / D2R) % 360 + 360) % 360;
