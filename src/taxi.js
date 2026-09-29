// Taxi routing: a graph over each airport's taxiways, runway centrelines and parking stands, with Dijkstra
// for tower-issued routes. Everything is in the site's local frame.
import { SITES } from './sites.js';
import { inRect } from './layout.js';

const key = (x, z) => `${Math.round(x * 10)},${Math.round(z * 10)}`;
function project(ax, az, bx, bz, x, z) {
  const dx = bx - ax, dz = bz - az, L2 = dx * dx + dz * dz;
  const t = L2 ? Math.max(0, Math.min(1, ((x - ax) * dx + (z - az) * dz) / L2)) : 0;
  return { t, x: ax + dx * t, z: az + dz * t, d: Math.hypot(x - ax - dx * t, z - az - dz * t) };
}

function buildGraph(s) {
  const nodes = new Map(), edges = [];
  const node = (x, z) => { const k = key(x, z); if (!nodes.has(k)) nodes.set(k, { k, x, z, adj: [] }); return nodes.get(k); };
  const link = (a, b, cost = 1) => {
    if (a === b) return;
    const w = Math.hypot(a.x - b.x, a.z - b.z) * cost;
    a.adj.push({ n: b, w }); b.adj.push({ n: a, w }); edges.push({ a, b, cost });
  };
  // polylines to split: taxiway segments and runway centrelines
  const lines = s.segs.map(g => ({ ax: g.ax, az: g.az, bx: g.bx, bz: g.bz, pts: [], cost: 1 }));
  const rwLines = s.rws.map(r => ({ ax: r.x, az: r.z - r.len / 2, bx: r.x, bz: r.z + r.len / 2, pts: [], cost: 3, rw: r }));
  const all = [...lines, ...rwLines];
  all.forEach(l => { l.pts.push({ t: 0, x: l.ax, z: l.az }, { t: 1, x: l.bx, z: l.bz }); });
  // taxiway endpoints lying on another line split it
  lines.forEach(l => [[l.ax, l.az], [l.bx, l.bz]].forEach(([x, z]) => all.forEach(m => {
    if (m === l) return;
    const p = project(m.ax, m.az, m.bx, m.bz, x, z);
    if (p.d < 1.5) m.pts.push({ t: p.t, x: p.x, z: p.z });
  })));
  // taxiway ends inside a runway connect to the centreline
  const spurs = [];
  lines.forEach(l => [[l.ax, l.az], [l.bx, l.bz]].forEach(([x, z]) => rwLines.forEach(m => {
    if (!inRect({ x0: m.rw.rect.x0 - 3, x1: m.rw.rect.x1 + 3, z0: m.rw.rect.z0, z1: m.rw.rect.z1 }, x, z)) return;
    const p = project(m.ax, m.az, m.bx, m.bz, x, z);
    m.pts.push({ t: p.t, x: p.x, z: p.z }); spurs.push([x, z, p.x, p.z]);
  })));
  // stands connect straight across the apron to the nearest taxiway
  const standNodes = (s.stands || []).map(st => {
    let best = null;
    lines.forEach(l => { const p = project(l.ax, l.az, l.bx, l.bz, st.x, st.z); if (!best || p.d < best.p.d) best = { l, p }; });
    best.l.pts.push({ t: best.p.t, x: best.p.x, z: best.p.z });
    return { st, entry: [best.p.x, best.p.z] };
  });
  all.forEach(l => {
    l.pts.sort((a, b) => a.t - b.t);
    for (let i = 0; i < l.pts.length - 1; i++) link(node(l.pts[i].x, l.pts[i].z), node(l.pts[i + 1].x, l.pts[i + 1].z), l.cost);
  });
  spurs.forEach(([x, z, px, pz]) => link(node(x, z), node(px, pz)));
  standNodes.forEach(sn => { sn.node = node(sn.st.x, sn.st.z); link(sn.node, node(...sn.entry)); });
  return { nodes, edges, stands: standNodes };
}

const GRAPHS = new Map();
export function graphFor(s) {
  if (!GRAPHS.has(s.id)) GRAPHS.set(s.id, buildGraph(s));
  return GRAPHS.get(s.id);
}

/** Shortest taxi route (local points) from a local position to a goal node. */
export function routeTo(s, fx, fz, goal) {
  const g = graphFor(s);
  // start from the nearest point on any edge
  let best = null;
  g.edges.forEach(e => { const p = project(e.a.x, e.a.z, e.b.x, e.b.z, fx, fz); if (!best || p.d < best.p.d) best = { e, p }; });
  if (!best) return null;
  const dist = new Map(), prev = new Map(), open = new Set();
  const seed = (n, w) => { dist.set(n, w); prev.set(n, null); open.add(n); };
  const { e, p } = best, c = e.cost;
  seed(e.a, Math.hypot(p.x - e.a.x, p.z - e.a.z) * c);
  const wb = Math.hypot(p.x - e.b.x, p.z - e.b.z) * c;
  if (!dist.has(e.b) || wb < dist.get(e.b)) seed(e.b, wb);
  while (open.size) {
    let u = null;
    open.forEach(n => { if (!u || dist.get(n) < dist.get(u)) u = n; });
    open.delete(u);
    if (u === goal) break;
    u.adj.forEach(({ n, w }) => {
      const nd = dist.get(u) + w;
      if (!dist.has(n) || nd < dist.get(n)) { dist.set(n, nd); prev.set(n, u); open.add(n); }
    });
  }
  if (!dist.has(goal)) return null;
  const pts = [];
  for (let n = goal; n; n = prev.get(n)) pts.unshift([n.x, n.z]);
  pts.unshift([p.x, p.z]);
  if (Math.hypot(fx - p.x, fz - p.z) > 2) pts.unshift([fx, fz]);
  return pts.filter((q, i) => i === 0 || Math.hypot(q[0] - pts[i - 1][0], q[1] - pts[i - 1][1]) > 0.5);
}

/** The departure runway end for a site and the centreline node where you line up on it. */
export function departure(s) {
  const e = s.rws.flatMap(r => r.ends).find(en => en.name === s.starts.runway.rwy);
  const g = graphFor(s);
  let goal = null;
  g.nodes.forEach(n => {
    if (Math.abs(n.x - e.rw.x) > 0.5 || n.z < e.rw.rect.z0 - 1 || n.z > e.rw.rect.z1 + 1 || Math.abs(n.z - e.thrZ) < 5) return;
    if (!goal || Math.abs(n.z - e.thrZ) < Math.abs(goal.z - e.thrZ)) goal = n;
  });
  return { end: e, goal, site: s };
}

/** Free stand nearest a local point (ignores the stand the jet is on). */
export function standNear(s, x, z) {
  const g = graphFor(s);
  return g.stands.slice().sort((a, b) => Math.hypot(a.st.x - x, a.st.z - z) - Math.hypot(b.st.x - x, b.st.z - z))[0] || null;
}
export const hasStands = s => !!(s.stands && s.stands.length);
export { SITES };
