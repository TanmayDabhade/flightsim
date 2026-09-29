// CPU port of three's Preetham Sky shader + ACES + sRGB, so fog and ambient colours can match the sky.
const totalRayleigh = [5.804542996261093e-6, 1.3562911419845635e-5, 3.0265902468824876e-5];
const MieConst = [1.8399918514433978e14, 2.7798023919660528e14, 4.0790479543861094e14];
const cutoffAngle = 1.6110731556870734, steepness = 1.5, EE = 1000;

export function aces(c, exposure) {
  const v = c.map(x => x * exposure / 0.6);
  const i = [
    0.59719 * v[0] + 0.35458 * v[1] + 0.04823 * v[2],
    0.07600 * v[0] + 0.90834 * v[1] + 0.01566 * v[2],
    0.02840 * v[0] + 0.13383 * v[1] + 0.83777 * v[2],
  ];
  const f = i.map(x => (x * (x + 0.0245786) - 0.000090537) / (x * (0.983729 * x + 0.4329510) + 0.238081));
  return [
    1.60475 * f[0] - 0.53108 * f[1] - 0.07367 * f[2],
    -0.10208 * f[0] + 1.10813 * f[1] - 0.00605 * f[2],
    -0.00327 * f[0] - 0.07276 * f[1] + 1.07602 * f[2],
  ].map(x => Math.min(1, Math.max(0, x)));
}
export const toSRGB = x => x <= 0.0031308 ? x * 12.92 : 1.055 * Math.pow(x, 1 / 2.4) - 0.055;

/** Display-space (sRGB 0–1) colour of the sky in `dir` for the given Sky uniforms and tone-mapping exposure. */
export function skyColor(dir, sunDir, params, exposure) {
  return aces(skyRadiance(dir, sunDir, params), exposure).map(toSRGB);
}

/** Linear, pre-tone-mapping sky radiance (what the environment map captures). */
export function skyRadiance(dir, sunDir, { turbidity, rayleigh, mieCoefficient, mieDirectionalG }) {
  const sunY = sunDir[1];
  const sunE = EE * Math.max(0, 1 - Math.exp(-((cutoffAngle - Math.acos(Math.max(-1, Math.min(1, sunY)))) / steepness)));
  const sunfade = 1 - Math.min(1, Math.max(0, 1 - Math.exp(sunY * 450000 / 450000)));
  const rc = rayleigh - (1 - sunfade);
  const betaR = totalRayleigh.map(x => x * rc);
  const betaM = MieConst.map(x => 0.434 * (0.2 * turbidity) * 10e-18 * x * mieCoefficient);
  const zen = Math.acos(Math.max(0, dir[1]));
  const inv = 1 / (Math.cos(zen) + 0.15 * Math.pow(93.885 - zen * 180 / Math.PI, -1.253));
  const sR = 8.4e3 * inv, sM = 1.25e3 * inv;
  const Fex = betaR.map((b, i) => Math.exp(-(b * sR + betaM[i] * sM)));
  const cosT = dir[0] * sunDir[0] + dir[1] * sunDir[1] + dir[2] * sunDir[2];
  const rPhase = 3 / (16 * Math.PI) * (1 + Math.pow(cosT * 0.5 + 0.5, 2));
  const g = mieDirectionalG, g2 = g * g;
  const mPhase = 1 / (4 * Math.PI) * ((1 - g2) / Math.pow(1 - 2 * g * cosT + g2, 1.5));
  const out = [0, 1, 2].map(i => {
    const ratio = (betaR[i] * rPhase + betaM[i] * mPhase) / (betaR[i] + betaM[i]);
    let Lin = Math.pow(sunE * ratio * (1 - Fex[i]), 1.5);
    const mixT = Math.min(1, Math.max(0, Math.pow(1 - sunY, 5)));
    Lin *= 1 + (Math.pow(sunE * ratio * Fex[i], 0.5) - 1) * mixT;
    const L0 = 0.1 * Fex[i];
    const tex = (Lin + L0) * 0.04 + [0, 0.0003, 0.00075][i];
    return Math.pow(tex, 1 / (1.2 + 1.2 * sunfade));
  });
  return out;
}
