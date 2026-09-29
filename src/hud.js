// Fighter head-up display for the cockpit view, drawn on a 2-D canvas over the 3-D view.
// Everything is collimated: symbols are directions, not places, projected through the camera. Body-fixed
// symbols (boresight, data blocks, tapes) ride with the jet; the pitch ladder, flight-path marker, glideslope
// and target markers are conformal, so they sit on the real horizon and the real runway.
import * as THREE from 'three';

const D2R = Math.PI / 180;
const GREEN = '#7dff8c', HALO = 'rgba(0,24,8,0.45)';
export const WIN = { az: 17, top: 9, bottom: -14.5 };        // combiner field of view, degrees off the boresight (sits above the glare shield)
const LADDER_TOP = WIN.top - 5.5;                    // the ladder stays clear of the heading tape
const ON_SPEED = 7.5, BRACKET = 1.0;                 // approach angle of attack and the E-bracket's half height
const LADDER_GAP = 2.4, LADDER_HALF = 7.5;           // ladder rung gap (centre) and half width, degrees

const _q = new THREE.Quaternion(), _v = new THREE.Vector3(), _d = new THREE.Vector3(), _c = new THREE.Vector3();
const _F = new THREE.Vector3(), _U = new THREE.Vector3(), _R = new THREE.Vector3();

export function createHud(canvas) {
  const g = canvas.getContext('2d');
  let W = 0, H = 0, dpr = 1, f = 1, drawn = false, gmax = 1;

  function size() {
    dpr = Math.min(devicePixelRatio || 1, 2);
    W = innerWidth; H = innerHeight;
    canvas.width = Math.round(W * dpr); canvas.height = Math.round(H * dpr);
  }
  addEventListener('resize', size); size();

  /* ---------- projection ---------- */
  // screen point of a world direction, or null when it's behind the viewer
  function proj(dir) {
    _v.copy(dir).applyQuaternion(_q);
    if (_v.z > -1e-4) return null;
    return [W / 2 + (_v.x / -_v.z) * f, H / 2 - (_v.y / -_v.z) * f];
  }
  const body = (az, el) => _d.copy(_F).addScaledVector(_R, Math.tan(az * D2R)).addScaledVector(_U, Math.tan(el * D2R));
  const pb = (az, el) => proj(body(az, el));
  // direction at a world heading (radians, our yaw convention) and pitch (degrees), nudged `side` degrees right
  const world = (yaw, pitch, side = 0) => {
    const p = pitch * D2R, c = Math.cos(p), t = Math.tan(side * D2R);
    return _d.set(-Math.sin(yaw) * c + Math.cos(yaw) * t, Math.sin(p), -Math.cos(yaw) * c - Math.sin(yaw) * t);
  };
  const pw = (yaw, pitch, side) => proj(world(yaw, pitch, side));

  /* ---------- drawing helpers: a dark halo under crisp green, readable on sky and ground ---------- */
  let path = null;
  const begin = () => { path = new Path2D(); };
  const line = (a, b) => { if (a && b) { path.moveTo(a[0], a[1]); path.lineTo(b[0], b[1]); } };
  const poly = (pts, close) => { if (pts.some(p => !p)) return; path.moveTo(...pts[0]); pts.slice(1).forEach(p => path.lineTo(...p)); if (close) path.closePath(); };
  const circle = (c, r) => { if (c) { path.moveTo(c[0] + r, c[1]); path.arc(c[0], c[1], r, 0, Math.PI * 2); } };
  function stroke(width = 1.6, dash = null) {
    g.setLineDash(dash || []);
    g.lineCap = 'round'; g.lineJoin = 'round';
    g.strokeStyle = HALO; g.lineWidth = width + 2.2; g.stroke(path);
    g.strokeStyle = GREEN; g.lineWidth = width; g.stroke(path);
    g.setLineDash([]);
  }
  function text(s, p, { size = 15, align = 'center', base = 'middle', weight = 600 } = {}) {
    if (!p) return;
    g.font = `${weight} ${size}px "Barlow Condensed", "Arial Narrow", sans-serif`;
    g.textAlign = align; g.textBaseline = base;
    g.lineWidth = 3; g.strokeStyle = HALO; g.strokeText(s, p[0], p[1]);
    g.fillStyle = GREEN; g.fillText(s, p[0], p[1]);
  }
  function box(p, w, h) { if (p) poly([[p[0] - w / 2, p[1] - h / 2], [p[0] + w / 2, p[1] - h / 2], [p[0] + w / 2, p[1] + h / 2], [p[0] - w / 2, p[1] + h / 2]], true); }
  const pad = (n, k) => String(n).padStart(k, '0');

  /**
   * Draw one frame. `S` is the flight state, `info` carries what the sim knows beyond the jet:
   * { agl, mode, target: { x, y, z, label, glide?, final }, warn, brake, combiner?: [4 world points] }.
   */
  function draw(camera, S, info) {
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, W, H);
    drawn = true;
    _q.copy(camera.quaternion).invert();
    f = (H / 2) / Math.tan(camera.fov * D2R / 2);
    const ppd = f * Math.tan(D2R);                                // pixels per degree near the centre
    _F.set(0, 0, -1).applyQuaternion(S.q); _U.set(0, 1, 0).applyQuaternion(S.q); _R.set(1, 0, 0).applyQuaternion(S.q);
    if (!pb(0, 0)) return;                                        // looking away from the combiner

    // combiner outline and clip
    // the combiner glass's real outline when the cockpit supplies it (so leaning moves it), else the nominal field
    const corners = info.combiner ? info.combiner.map(p => proj(_c.copy(p).sub(camera.position)))
      : [pb(-WIN.az, WIN.top), pb(WIN.az, WIN.top), pb(WIN.az, WIN.bottom), pb(-WIN.az, WIN.bottom)];
    if (corners.some(c => !c)) return;
    g.save();
    g.beginPath(); corners.forEach((c, i) => i ? g.lineTo(...c) : g.moveTo(...c)); g.closePath(); g.clip();

    if (!S.onGround && S.speed > 1) gmax = Math.max(gmax, S.gload);
    const hdgDeg = ((-S.yaw / D2R) % 360 + 360) % 360;
    const airborne = !S.onGround;

    // velocity: the flight path (or the nose's heading while rolling on the ground)
    const vel = new THREE.Vector3();
    if (airborne && S.v.lengthSq() > 4) vel.copy(S.v).normalize(); else vel.set(-Math.sin(S.yaw), 0, -Math.cos(S.yaw));
    const hs = Math.hypot(vel.x, vel.z), track = hs > 0.2 ? Math.atan2(-vel.x, -vel.z) : S.yaw;
    const fpa = Math.asin(THREE.MathUtils.clamp(vel.y, -1, 1)) / D2R;
    // the marker in body angles, held inside the combiner (and crossed out) when the path leaves it
    _v.copy(vel);
    const vb = { x: _v.dot(_R), y: _v.dot(_U), z: _v.dot(_F) };
    let faz = Math.atan2(vb.x, vb.z) / D2R, fel = Math.atan2(vb.y, vb.z) / D2R, limited = false;
    if (vb.z <= 0 || Math.abs(faz) > WIN.az - 3 || fel > WIN.top - 3 || fel < WIN.bottom + 3) {
      limited = true;
      faz = THREE.MathUtils.clamp(vb.z > 0 ? faz : Math.sign(vb.x) * WIN.az, -WIN.az + 3, WIN.az - 3);
      fel = THREE.MathUtils.clamp(vb.z > 0 ? fel : Math.sign(vb.y) * WIN.top, WIN.bottom + 3, WIN.top - 3);
    }
    const fpm = pb(faz, fel);

    /* ---------- pitch ladder, centred on the flight path's track ---------- */
    g.save();
    const lc = [pb(-WIN.az, LADDER_TOP), pb(WIN.az, LADDER_TOP), pb(WIN.az, WIN.bottom), pb(-WIN.az, WIN.bottom)];
    g.beginPath(); lc.forEach((c, i) => i ? g.lineTo(...c) : g.moveTo(...c)); g.closePath(); g.clip();
    begin(); const dashed = new Path2D(), labels = [];
    for (let p = -85; p <= 85; p += 5) {
      if (Math.abs(p - fpa) > 26) continue;
      if (p === 0) {                                              // horizon: long, with a gap for the marker
        line(pw(track, 0, -LADDER_HALF * 3), pw(track, 0, -LADDER_GAP));
        line(pw(track, 0, LADDER_GAP), pw(track, 0, LADDER_HALF * 3));
        continue;
      }
      const tip = p > 0 ? -1.1 : 1.1;                             // tips bend toward the horizon
      [-1, 1].forEach(s => {
        const inner = pw(track, p, s * LADDER_GAP), outer = pw(track, p, s * LADDER_HALF), end = pw(track, p + tip, s * LADDER_HALF);
        if (!inner || !outer) return;
        if (p > 0) { line(inner, outer); line(outer, end); }
        else {
          const sub = new Path2D(); sub.moveTo(...inner); sub.lineTo(...outer); if (end) sub.lineTo(...end);
          dashed.addPath(sub);
        }
        labels.push([String(p), pw(track, p, s * (LADDER_HALF + 2.1))]);
      });
    }
    stroke(1.5);
    path = dashed; stroke(1.5, [7, 5]);
    labels.forEach(([s, pt]) => text(s, pt, { size: 14 }));
    g.restore();

    /* ---------- boresight (the waterline "W") ---------- */
    const wl = pb(0, 0);
    begin();
    poly([[wl[0] - 22, wl[1]], [wl[0] - 11, wl[1]], [wl[0] - 5.5, wl[1] + 7], [wl[0], wl[1]], [wl[0] + 5.5, wl[1] + 7], [wl[0] + 11, wl[1]], [wl[0] + 22, wl[1]]]);
    stroke(1.6);

    /* ---------- flight-path marker ---------- */
    begin();
    circle(fpm, 7);
    line([fpm[0] - 7, fpm[1]], [fpm[0] - 20, fpm[1]]); line([fpm[0] + 7, fpm[1]], [fpm[0] + 20, fpm[1]]);
    line([fpm[0], fpm[1] - 7], [fpm[0], fpm[1] - 15]);
    if (limited) { line([fpm[0] - 10, fpm[1] - 10], [fpm[0] + 10, fpm[1] + 10]); line([fpm[0] - 10, fpm[1] + 10], [fpm[0] + 10, fpm[1] - 10]); }
    stroke(1.8);

    /* ---------- approach: AoA E-bracket beside the marker, glideslope line, touchdown box ---------- */
    const t = info.target;
    if (info.mode === 'LDG') {
      const top = pb(faz, -ON_SPEED + BRACKET), mid = pb(faz, -ON_SPEED), bot = pb(faz, -ON_SPEED - BRACKET);
      if (top && mid && bot) {
        const x = fpm[0] - 30;
        begin();
        poly([[x + 6, top[1]], [x, top[1]], [x, bot[1]], [x + 6, bot[1]]]);
        line([x, mid[1]], [x + 5, mid[1]]);
        stroke(1.6);
      }
      if (t && t.final) {
        begin();
        line(pw(track, -t.glide, -LADDER_HALF * 1.6), pw(track, -t.glide, -LADDER_GAP));
        line(pw(track, -t.glide, LADDER_GAP), pw(track, -t.glide, LADDER_HALF * 1.6));
        stroke(1.2, [4, 6]);
      }
    }
    if (t) {
      const dir = new THREE.Vector3(t.x - camera.position.x, t.y - camera.position.y, t.z - camera.position.z);
      const p = proj(dir);
      if (p) {
        begin();
        if (t.final) box(p, 16, 10);                               // touchdown aim point
        else poly([[p[0], p[1] - 8], [p[0] + 8, p[1]], [p[0], p[1] + 8], [p[0] - 8, p[1]]], true);   // steering diamond
        stroke(1.6);
      }
    }

    /* ---------- heading tape across the top ---------- */
    const hc = pb(0, WIN.top - 3), span = 12, sc = ppd * 1.05;
    if (hc) {
      begin();
      for (let d = Math.ceil((hdgDeg - span) / 5) * 5; d <= hdgDeg + span; d += 5) {
        const x = hc[0] + (d - hdgDeg) * sc, major = ((d % 10) + 10) % 10 === 0;
        line([x, hc[1]], [x, hc[1] - (major ? 9 : 5)]);
        if (major) text(pad(((d % 360) + 360) % 360, 3), [x, hc[1] - 17], { size: 14 });
      }
      poly([[hc[0] - 6, hc[1] + 10], [hc[0], hc[1] + 3], [hc[0] + 6, hc[1] + 10]]);   // lubber caret
      if (t) {                                                    // bearing bug to the target
        let rel = (-Math.atan2(-(t.x - S.x), -(t.z - S.z)) / D2R + 360) % 360 - hdgDeg;     // compass bearing minus heading
        rel = ((rel + 540) % 360) - 180;
        const x = hc[0] + THREE.MathUtils.clamp(rel, -span, span) * sc;
        poly([[x - 5, hc[1] + 2], [x + 5, hc[1] + 2], [x + 5, hc[1] + 7], [x - 5, hc[1] + 7]], true);
      }
      stroke(1.4);
    }

    /* ---------- speed (left) and altitude (right) boxes with their data blocks ---------- */
    const kt = Math.round(S.speed * 1.944), altFt = Math.round(S.alt * 3.281), aglFt = Math.round(Math.max(0, info.agl) * 3.281);
    const L = pb(-WIN.az + 4.5, -0.5), Rr = pb(WIN.az - 4.5, -0.5);
    if (L && Rr) {
      begin(); box(L, 58, 26); box(Rr, 70, 26); stroke(1.5);
      text(String(kt), L, { size: 20, weight: 700 });
      text(altFt.toLocaleString('en-US'), Rr, { size: 20, weight: 700 });
      const vv = Math.round(S.vs * 196.85 / 10) * 10;
      text(`${vv > 0 ? '+' : ''}${vv}`, [Rr[0], Rr[1] - 26], { size: 15 });
      if (aglFt < 5000) text(`R ${aglFt}`, [Rr[0], Rr[1] + 27], { size: 15 });
      const mach = S.speed / 340;
      [`M ${mach.toFixed(2)}`, `G ${S.gload.toFixed(1)}`, `α ${(S.alpha / D2R).toFixed(1)}`, `MAX ${gmax.toFixed(1)}`]
        .forEach((s, i) => text(s, [L[0] - 26, L[1] + 27 + i * 18], { size: 15, align: 'left' }));
    }

    /* ---------- bank scale and pointer at the bottom ---------- */
    const bc = pb(0, WIN.bottom + 7.5);
    if (bc) {
      const rad = 46;
      begin();
      [-45, -30, -20, -10, 0, 10, 20, 30, 45].forEach(a => {
        const r = a * D2R, len = a % 30 === 0 ? 8 : 5;
        line([bc[0] + Math.sin(r) * rad, bc[1] + Math.cos(r) * rad], [bc[0] + Math.sin(r) * (rad + len), bc[1] + Math.cos(r) * (rad + len)]);
      });
      const r = THREE.MathUtils.clamp(S.roll, -Math.PI / 2, Math.PI / 2), px = bc[0] + Math.sin(r) * (rad - 2), py = bc[1] + Math.cos(r) * (rad - 2);
      const nx = -Math.sin(r), ny = -Math.cos(r), tx = Math.cos(r), ty = -Math.sin(r);
      poly([[px, py], [px + nx * 9 + tx * 5, py + ny * 9 + ty * 5], [px + nx * 9 - tx * 5, py + ny * 9 - ty * 5]], true);
      stroke(1.4);
    }

    /* ---------- bottom corners: master mode and systems (left), steering (right) ---------- */
    const bl = pb(-WIN.az + 1.5, WIN.bottom + 2), br = pb(WIN.az - 1.5, WIN.bottom + 2);
    if (bl) {
      const flap = S.flapSched ? 'FLAP SCHED' : S.flapSel === 1 ? 'FLAP H' : S.flapSel === 2 ? 'FLAP F' : '';
      const sys = [S.gearPos > 0.97 ? 'GEAR' : S.gearPos > 0.03 ? 'GEAR ↕' : '', flap, S.hookPos > 0.9 ? 'HOOK' : '', info.brake ? 'BRK' : ''].filter(Boolean).join('  ');
      text(info.mode, [bl[0], bl[1] - 36], { size: 16, align: 'left', weight: 700 });
      text(`THR ${Math.round(S.throttle * 100)}${S.throttle > 0.9 ? ' AB' : ''}`, [bl[0], bl[1] - 18], { size: 15, align: 'left' });
      text(sys, bl, { size: 15, align: 'left' });
    }
    if (br && t) {
      const nm = Math.hypot(t.x - S.x, t.z - S.z) / 1852;
      text(t.label, [br[0], br[1] - 36], { size: 15, align: 'right' });
      text(`${nm.toFixed(1)} NM`, [br[0], br[1] - 18], { size: 15, align: 'right' });
      if (S.speed > 20 && airborne) {
        const s = Math.round(nm * 1852 / Math.max(20, S.speed * hs));
        text(`${Math.floor(s / 60)}:${pad(s % 60, 2)}`, br, { size: 15, align: 'right' });
      }
    }

    /* ---------- warnings, flashing above the boresight ---------- */
    if (info.warn && (performance.now() % 700) < 450) text(info.warn, pb(0, 3), { size: 26, weight: 700 });

    g.restore();
  }

  return {
    draw,
    clear() { if (drawn) { g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, canvas.width, canvas.height); drawn = false; } },
    reset() { gmax = 1; },
  };
}
