import * as THREE from 'three';
import { BufferGeometryUtils } from 'three/examples/jsm/utils/BufferGeometryUtils.js';

/**
 * Skin a list of rings (each an array of Vector3 with the same length, implicitly closed) into one mesh.
 * u runs around each ring, v along the list. Ends can be capped with a fan.
 */
export function loft(rings, { capStart = false, capEnd = false } = {}) {
  const N = rings[0].length, M = rings.length, pos = [], uv = [], idx = [];
  const centroid = ring => ring.reduce((s, p) => s.add(p), new THREE.Vector3()).multiplyScalar(1 / ring.length);
  const triNormal = (a, b, c) => new THREE.Vector3().subVectors(b, a).cross(new THREE.Vector3().subVectors(c, a));
  rings.forEach((ring, j) => {
    for (let i = 0; i <= N; i++) {
      const p = ring[i % N];
      pos.push(p.x, p.y, p.z); uv.push(i / N, j / (M - 1));
    }
  });
  // side winding: pick the order whose normal points away from the ring's centre (tested on the widest ring)
  let jw = 0, best = -1;
  rings.forEach((r, j) => { if (j < M - 1) { const c = centroid(r), d = r[0].distanceTo(c); if (d > best) { best = d; jw = j; } } });
  const c0 = centroid(rings[jw]);
  let outward = 0;
  for (let i = 0; i < N; i++) outward += triNormal(rings[jw][i], rings[jw][(i + 1) % N], rings[jw + 1][i]).dot(new THREE.Vector3().subVectors(rings[jw][i], c0));
  const flip = outward < 0, W = N + 1;
  for (let j = 0; j < M - 1; j++) for (let i = 0; i < N; i++) {
    const a = j * W + i, b = a + 1, c = a + W, d = c + 1;
    if (flip) idx.push(a, c, b, b, c, d); else idx.push(a, b, c, b, d, c);
  }
  // caps face away from the neighbouring ring
  const cap = (ring, neighbour, v) => {
    const c = centroid(ring), away = new THREE.Vector3().subVectors(c, centroid(neighbour));
    const base = pos.length / 3;
    pos.push(c.x, c.y, c.z); uv.push(0.5, v);
    ring.forEach(p => { pos.push(p.x, p.y, p.z); uv.push(0.5, v); });
    const rev = triNormal(c, ring[0], ring[1]).dot(away) < 0;
    for (let i = 0; i < N; i++) {
      const a = base + 1 + i, b = base + 1 + (i + 1) % N;
      if (rev) idx.push(base, b, a); else idx.push(base, a, b);
    }
  };
  if (capStart) cap(rings[0], rings[1], 0);
  if (capEnd) cap(rings[M - 1], rings[M - 2], 1);
  const g = new THREE.BufferGeometry();
  g.setAttribute('position', new THREE.Float32BufferAttribute(pos, 3));
  g.setAttribute('uv', new THREE.Float32BufferAttribute(uv, 2));
  g.setIndex(idx);
  g.computeVertexNormals();
  return g;
}

/** Superellipse cross-section at z: half-width w, height above/below the centreline t/b, exponent n. */
export function section(z, w, t, b, yc = 0, n = 2.5, N = 32) {
  const pts = [];
  for (let i = 0; i < N; i++) {
    const a = i / N * Math.PI * 2, c = Math.cos(a), s = Math.sin(a);
    const x = w * Math.sign(c) * Math.pow(Math.abs(c), 2 / n);
    const y = yc + (s >= 0 ? t : b) * Math.sign(s) * Math.pow(Math.abs(s), 2 / n);
    pts.push(new THREE.Vector3(x, y, z));
  }
  return pts;
}

/** Interpolate a table of stations [z, ...values] at z. */
export function stationAt(table, z) {
  if (z <= table[0][0]) return table[0].slice(1);
  for (let i = 0; i < table.length - 1; i++) {
    const a = table[i], b = table[i + 1];
    if (z <= b[0]) { const t = (z - a[0]) / (b[0] - a[0]); return a.slice(1).map((v, k) => v + (b[k + 1] - v) * t); }
  }
  return table[table.length - 1].slice(1);
}

// symmetric NACA 00xx thickness distribution, cosine-spaced
const AF_N = 12;
const AIRFOIL = (() => {
  const top = [];
  for (let i = 0; i <= AF_N; i++) {
    const x = 0.5 * (1 - Math.cos(Math.PI * i / AF_N));
    const yt = 5 * (0.2969 * Math.sqrt(x) - 0.1260 * x - 0.3516 * x * x + 0.2843 * x ** 3 - 0.1036 * x ** 4);
    top.push([x, yt]);
  }
  // ring: trailing edge -> leading edge along the top, back along the bottom
  const ring = [];
  for (let i = AF_N; i >= 0; i--) ring.push([top[i][0], top[i][1]]);
  for (let i = 1; i < AF_N; i++) ring.push([top[i][0], -top[i][1]]);
  return ring;
})();

/**
 * A tapered lifting surface lofted between airfoil sections.
 * stations: [{ s, le, chord, off }] spanwise; map(s, z, t, off) returns the Vector3 for spanwise s,
 * chordwise z, thickness offset t. tc is thickness/chord.
 */
export function airfoilSurface(stations, tc, map) {
  const rings = stations.map(st => AIRFOIL.map(([x, y]) => map(st.s, st.le + x * st.chord, y * tc * st.chord, st.off || 0)));
  return loft(rings, { capStart: true, capEnd: true });
}

/**
 * Merge meshes under `root` that share a material into one mesh each (fewer draw calls).
 * deep: also bake nested groups (for static props such as parked aircraft); hidden objects are dropped.
 */
/**
 * Merge meshes that share a material into one draw call. With `cell` (metres), meshes are also bucketed by
 * where they sit in the root's frame, so a large site stays split into pieces the renderer can cull.
 */
export function mergeMeshes(root, { deep = false, cell = 0 } = {}) {
  root.updateMatrixWorld(true);
  const _c = new THREE.Vector3();
  const inv = new THREE.Matrix4().copy(root.matrixWorld).invert(), buckets = new Map(), drop = [];
  const visit = (o, visible) => {
    for (const m of [...o.children]) {
      const vis = visible && m.visible;
      if (m.isMesh && !m.isInstancedMesh && !Array.isArray(m.material) && (deep || !m.children.length)) {
        if (!vis) { if (deep) drop.push(m); continue; }
        let where = '';
        if (cell) {
          if (!m.geometry.boundingSphere) m.geometry.computeBoundingSphere();
          const c = _c.copy(m.geometry.boundingSphere.center).applyMatrix4(m.matrixWorld).applyMatrix4(inv);
          where = `${Math.floor(c.x / cell)},${Math.floor(c.z / cell)}`;
        }
        const key = [m.material.uuid, Object.keys(m.geometry.attributes).sort().join(','), m.castShadow, m.receiveShadow, m.renderOrder, where].join('|');
        if (!buckets.has(key)) buckets.set(key, []);
        buckets.get(key).push(m);
      } else if (deep && (m.isSprite || m.isPoints) && !vis) drop.push(m);
      if (deep && m.children.length) visit(m, vis);
    }
  };
  visit(root, true);
  drop.forEach(m => m.parent && m.parent.remove(m));
  for (const list of buckets.values()) {
    if (list.length < 2) continue;
    const geos = list.map(m => {
      const mat = new THREE.Matrix4().multiplyMatrices(inv, m.matrixWorld);
      return (m.geometry.index ? m.geometry.toNonIndexed() : m.geometry.clone()).applyMatrix4(mat);
    });
    const merged = BufferGeometryUtils.mergeBufferGeometries(geos);
    geos.forEach(g => g.dispose());
    if (!merged) continue;
    const mesh = new THREE.Mesh(merged, list[0].material);
    mesh.castShadow = list[0].castShadow; mesh.receiveShadow = list[0].receiveShadow; mesh.renderOrder = list[0].renderOrder;
    list.forEach(m => m.parent.remove(m));
    root.add(mesh);
  }
  if (deep) {                                            // drop groups left empty
    const prune = o => { [...o.children].forEach(c => { prune(c); if (!c.isMesh && !c.isSprite && !c.isPoints && !c.children.length) o.remove(c); }); };
    prune(root);
  }
  return root;
}
