import * as THREE from 'three';
import { Sky } from 'three/examples/jsm/objects/Sky.js';
import { Lensflare, LensflareElement } from 'three/examples/jsm/objects/Lensflare.js';
import { WATER_Y } from './sites.js';
import { skyColor } from './skycolor.js';
import { rng } from './noise.js';

const D2R = Math.PI / 180;
export const EXPOSURE = 0.4;
const SKY = { turbidity: 2, rayleigh: 0.6, mieCoefficient: 0.005, mieDirectionalG: 0.8 };
const SUN_EL = 38, SUN_AZ = 35;                          // degrees; azimuth measured from +z (south) toward +x (east)
export const SUN_DIR = new THREE.Vector3(
  Math.cos(SUN_EL * D2R) * Math.sin(SUN_AZ * D2R), Math.sin(SUN_EL * D2R), Math.cos(SUN_EL * D2R) * Math.cos(SUN_AZ * D2R));

function canvas(w, h = w) { const c = document.createElement('canvas'); c.width = w; c.height = h; return c; }

/** Soft round glow, used for lights, flares and the sun. */
export function glowTexture(inner = 'rgba(255,255,255,1)', size = 128) {
  const c = canvas(size), g = c.getContext('2d'), r = size / 2;
  const gr = g.createRadialGradient(r, r, 0, r, r, r);
  gr.addColorStop(0, inner); gr.addColorStop(0.18, inner.replace(/[\d.]+\)$/, '0.55)'));
  gr.addColorStop(0.5, inner.replace(/[\d.]+\)$/, '0.12)')); gr.addColorStop(1, 'rgba(0,0,0,0)');
  g.fillStyle = gr; g.fillRect(0, 0, size, size);
  const t = new THREE.CanvasTexture(c); t.encoding = THREE.sRGBEncoding; return t;
}

function cloudTexture(seed) {
  const R = rng(seed), N = 256, c = canvas(N), g = c.getContext('2d');
  for (let i = 0; i < 22; i++) {
    const x = N * (0.2 + R() * 0.6), y = N * (0.35 + R() * 0.35 - (Math.abs(x / N - 0.5) < 0.2 ? R() * 0.15 : 0)), r = N * (0.1 + R() * 0.16);
    const gr = g.createRadialGradient(x, y, 0, x, y, r);
    gr.addColorStop(0, 'rgba(255,255,255,0.85)'); gr.addColorStop(0.6, 'rgba(255,255,255,0.45)'); gr.addColorStop(1, 'rgba(255,255,255,0)');
    g.fillStyle = gr; g.beginPath(); g.arc(x, y, r, 0, Math.PI * 2); g.fill();
  }
  // lit tops, grey flat bottoms
  g.globalCompositeOperation = 'source-atop';
  const sh = g.createLinearGradient(0, N * 0.2, 0, N * 0.8);
  sh.addColorStop(0, '#ffffff'); sh.addColorStop(0.55, '#eef1f4'); sh.addColorStop(1, '#a9b3bf');
  g.fillStyle = sh; g.fillRect(0, 0, N, N);
  g.globalCompositeOperation = 'destination-out';
  g.fillStyle = 'rgba(0,0,0,1)'; g.fillRect(0, N * 0.78, N, N);            // flat base
  const t = new THREE.CanvasTexture(c); t.encoding = THREE.sRGBEncoding; return t;
}

function waterNormals() {
  const N = 256, c = canvas(N), g = c.getContext('2d'), img = g.createImageData(N, N), R = rng(3);
  const waves = Array.from({ length: 24 }, (_, i) => {
    const f = 1 + Math.floor(R() * (i < 8 ? 4 : 14)), a = R() * Math.PI * 2;
    return { fx: Math.round(Math.cos(a) * f), fy: Math.round(Math.sin(a) * f), amp: 1 / (1 + f * 0.9), ph: R() * 6.28 };
  });
  for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
    let dx = 0, dy = 0;
    for (const w of waves) {
      const k = 2 * Math.PI / N, ph = k * (w.fx * x + w.fy * y) + w.ph, cs = Math.cos(ph) * w.amp;
      dx += cs * w.fx; dy += cs * w.fy;
    }
    const nx = -dx * 0.35, ny = -dy * 0.35, l = Math.hypot(nx, ny, 1), i = (y * N + x) * 4;
    img.data[i] = (nx / l * 0.5 + 0.5) * 255; img.data[i + 1] = (ny / l * 0.5 + 0.5) * 255; img.data[i + 2] = (1 / l * 0.5 + 0.5) * 255; img.data[i + 3] = 255;
  }
  g.putImageData(img, 0, 0);
  const t = new THREE.CanvasTexture(c); t.wrapS = t.wrapT = THREE.RepeatWrapping; return t;
}

export function setupEnvironment(scene, renderer) {
  renderer.outputEncoding = THREE.sRGBEncoding;
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = EXPOSURE;

  // Preetham sky, patched to use the real camera position so it can follow the camera at a modest scale
  const sky = new Sky();
  sky.material.fragmentShader = sky.material.fragmentShader
    .replace('const vec3 cameraPos = vec3( 0.0, 0.0, 0.0 );', '')
    .replace('vWorldPosition - cameraPos', 'vWorldPosition - cameraPosition');
  sky.material.vertexShader = sky.material.vertexShader.replace('gl_Position.z = gl_Position.w; // set z to camera.far', '');
  sky.material.depthTest = false; sky.material.depthWrite = false;
  sky.renderOrder = -1; sky.frustumCulled = false;
  sky.scale.setScalar(20000);
  const u = sky.material.uniforms;
  Object.entries(SKY).forEach(([k, v]) => { u[k].value = v; });
  u.sunPosition.value.copy(SUN_DIR);
  scene.add(sky);

  // image-based lighting from the sky
  const pmrem = new THREE.PMREMGenerator(renderer);
  scene.environment = pmrem.fromScene(sky, 0, 0.1, 100000).texture;
  pmrem.dispose();

  // haze matched to the horizon colour (fog is applied in display space)
  const dirs = [0, 1, 2, 3, 4, 5, 6, 7].map(i => {
    const a = i / 8 * Math.PI * 2; return skyColor([Math.cos(a), 0.03, Math.sin(a)], SUN_DIR.toArray(), SKY, EXPOSURE);
  });
  const avg = [0, 1, 2].map(k => dirs.reduce((s, c) => s + c[k], 0) / dirs.length);
  scene.fog = new THREE.FogExp2(new THREE.Color(avg[0], avg[1], avg[2]), 0.000085);

  const sun = new THREE.DirectionalLight(new THREE.Color(0xfff2e0).convertSRGBToLinear(), 3.0);
  sun.castShadow = true;
  sun.shadow.mapSize.set(2048, 2048);
  Object.assign(sun.shadow.camera, { left: -60, right: 60, top: 60, bottom: -60, near: 1, far: 1200 });
  sun.shadow.bias = -0.0004; sun.shadow.normalBias = 0.04;
  scene.add(sun, sun.target);

  // lens flare riding along the sun direction
  const flare = new Lensflare();
  flare.addElement(new LensflareElement(glowTexture('rgba(255,248,230,1)', 256), 520, 0, new THREE.Color(1, 0.96, 0.9)));
  const ring = glowTexture('rgba(170,200,255,0.5)', 64);
  [[60, 0.35], [90, 0.55], [140, 0.75], [70, 0.95]].forEach(([s, d]) => flare.addElement(new LensflareElement(ring, s, d)));
  scene.add(flare);

  // cumulus clouds
  const cloudMats = [11, 23, 37, 41].map(seed => new THREE.SpriteMaterial({ map: cloudTexture(seed), transparent: true, depthWrite: false, toneMapped: false, opacity: 0.92, fog: true }));
  const R = rng(99), clouds = new THREE.Group();
  for (let k = 0; k < 55; k++) {
    const cx = (R() - 0.5) * 30000, cz = (R() - 0.5) * 30000, cy = 1700 + R() * 900, n = 6 + Math.floor(R() * 9), size = 0.8 + R() * 0.9;
    for (let i = 0; i < n; i++) {
      const sp = new THREE.Sprite(cloudMats[Math.floor(R() * cloudMats.length)]), s = (240 + R() * 320) * size;
      sp.position.set(cx + (R() - 0.5) * 700 * size, cy + R() * 140 * size, cz + (R() - 0.5) * 500 * size);
      sp.scale.set(s, s * 0.75, 1); clouds.add(sp);
    }
  }
  scene.add(clouds);

  // sea: glossy, animated ripples, reflecting the sky through the environment map
  const normals = waterNormals();
  normals.repeat.set(1300, 1300);
  const water = new THREE.Mesh(new THREE.PlaneGeometry(80000, 80000),
    new THREE.MeshStandardMaterial({ color: new THREE.Color(0x0e3a50).convertSRGBToLinear(), roughness: 0.08, metalness: 0,
      normalMap: normals, normalScale: new THREE.Vector2(0.45, 0.45), envMapIntensity: 1.1 }));
  water.rotation.x = -Math.PI / 2; water.position.y = WATER_Y; water.receiveShadow = true;
  water.renderOrder = 1;          // after the land, so the depth test skips the sea everywhere it is hidden
  scene.add(water);

  // Shadow-map centre snapped to whole texels in the light's frame, so shadows don't crawl as the jet moves.
  const lightRot = new THREE.Matrix4().lookAt(SUN_DIR, new THREE.Vector3(), new THREE.Vector3(0, 1, 0));
  const lightInv = lightRot.clone().invert(), texel = (sun.shadow.camera.right - sun.shadow.camera.left) / sun.shadow.mapSize.x;
  const snapped = new THREE.Vector3();
  return {
    sun,
    update(camera, target, dt) {
      sky.position.copy(camera.position);
      snapped.copy(target).applyMatrix4(lightInv);
      snapped.x = Math.round(snapped.x / texel) * texel; snapped.y = Math.round(snapped.y / texel) * texel;
      snapped.applyMatrix4(lightRot);
      sun.position.copy(snapped).addScaledVector(SUN_DIR, 500);
      sun.target.position.copy(snapped);
      flare.position.copy(camera.position).addScaledVector(SUN_DIR, 20000);
      normals.offset.x += dt * 0.0035; normals.offset.y += dt * 0.0021;
    },
  };
}
