// Airfields and the carrier. Every site is laid out in its own local frame: runways run along the
// local z axis, local -z points along `hdg` (degrees true), and +x is to the right of that heading.
// Units are metres. Taxiways are centreline polylines; each `pts` entry that ends on a runway edge
// gets hold-short bars and a sign automatically.

export const COAST = 5200;        // mean world z of the coastline (sea to the south)
export const WATER_Y = -1;        // sea level; airfields sit at y = 0
export const DECK_H = 18;         // carrier flight deck height (y)
export const AIM = 300;           // aiming-point distance from each runway threshold

export const SITES = [
  {
    id: 'home', name: 'Circuit Field', code: 'CRF', kind: 'airport',
    x: 0, z: 0, hdg: 0, difficulty: 'Easy',
    blurb: 'A quiet training field. One long runway, a parallel taxiway, and plenty of room.',
    runways: [{ x: 0, z: 0, len: 2200, w: 45 }],
    taxiways: [
      { name: 'A', w: 23, pts: [[190, -1070], [190, 1070]] },
      { name: 'A1', w: 23, pts: [[190, 1070], [20.5, 1070]] },
      { name: 'A2', w: 23, pts: [[190, 380], [20.5, 380]] },
      { name: 'A3', w: 23, pts: [[190, -380], [20.5, -380]] },
      { name: 'A4', w: 23, pts: [[190, -1070], [20.5, -1070]] },
    ],
    aprons: [{ x0: 199.5, x1: 450, z0: -170, z1: 260 }],
    buildings: [
      { type: 'hangar', x: 425, z: 30, w: 50, d: 60, h: 16 },
      { type: 'hangar', x: 425, z: 150, w: 50, d: 60, h: 16 },
      { type: 'tower', x: 390, z: -130, h: 28 },
      { type: 'office', x: 480, z: -60, w: 30, d: 60, h: 9 },
      { type: 'tank', x: 500, z: 240, r: 7, h: 10 },
      { type: 'tank', x: 500, z: 265, r: 7, h: 10 },
    ],
    stands: [{ id: '1', x: 320, z: 100 }, { id: '2', x: 320, z: 30 }, { id: '3', x: 320, z: 170 }, { id: '4', x: 260, z: 230 }],
    parked: [
      { type: 'jet', x: 300, z: -110, yaw: Math.PI / 2 },
      { type: 'jet', x: 350, z: -110, yaw: Math.PI / 2 },
      { type: 'jet', x: 400, z: -110, yaw: Math.PI / 2 },
    ],
    starts: {
      parking: { x: 320, z: 100, yaw: Math.PI / 2, route: [[320, 100], [190, 100], [190, 1070], [0, 1070]], rwy: '36' },
      runway: { x: 0, z: 1040, yaw: 0, rwy: '36' },
    },
  },
  {
    id: 'harbor', name: 'Harbor International', code: 'HBI', kind: 'airport',
    x: -4200, z: 3500, hdg: 80, difficulty: 'Medium',
    blurb: 'A big coastal airport with two parallel runways, high-speed exits and a long taxi out.',
    runways: [
      { x: -200, z: 0, len: 3200, w: 60 },
      { x: 200, z: 0, len: 2600, w: 45 },
    ],
    taxiways: [
      { name: 'A', w: 23, pts: [[-380, -1580], [-380, 1580]] },
      ...[1580, 800, 0, -800, -1580].map((z, i) => ({ name: `A${i + 1}`, w: 23, pts: [[-380, z], [-228, z]] })),
      { name: 'B', w: 23, pts: [[0, -1580], [0, 1580]] },
      { name: 'B1', w: 23, pts: [[0, 1580], [-172, 1580]] },
      { name: 'B2', w: 23, pts: [[0, -1580], [-172, -1580]] },
      ...[1280, 400, -400, -1280].map((z, i) => ({ name: `B${i + 3}`, w: 23, pts: [[0, z], [179.5, z]] })),
      // 30° high-speed exits for both landing directions
      { name: 'H1', w: 23, pts: [[179.5, -150], [0, -462]] },
      { name: 'H2', w: 23, pts: [[-228, 200], [-380, -63]] },
      { name: 'H3', w: 23, pts: [[179.5, 150], [0, 462]] },
      { name: 'H4', w: 23, pts: [[-228, -200], [-380, 63]] },
    ],
    aprons: [{ x0: -700, x1: -389, z0: -650, z1: 450 }],
    buildings: [
      { type: 'terminal', x: -760, z: -100, w: 60, d: 1000, h: 18 },
      ...[-500, -150, 200].map(z => ({ type: 'bridge', x: -712, z, w: 36, d: 5, h: 5 })),
      { type: 'tower', x: -720, z: 600, h: 48 },
      { type: 'hangar', x: -600, z: 580, w: 60, d: 70, h: 20 },
      { type: 'hangar', x: -500, z: 580, w: 60, d: 70, h: 20 },
      { type: 'office', x: -840, z: 520, w: 40, d: 80, h: 22 },
      { type: 'tank', x: -840, z: -700, r: 10, h: 14 },
      { type: 'tank', x: -840, z: -735, r: 10, h: 14 },
      { type: 'tank', x: -805, z: -735, r: 10, h: 14 },
      { type: 'lot', x: -860, z: 0, w: 60, d: 380 },
    ],
    stands: [{ id: 'M1', x: -520, z: 250 }, { id: 'M2', x: -520, z: -40 }, { id: 'M3', x: -520, z: -300 }, { id: 'M4', x: -520, z: -560 }],
    parked: [-500, -150, 200].map(z => ({ type: 'airliner', x: -650, z: z + 24, yaw: Math.PI / 2 })),
    city: { x0: -6200, x1: -2400, z0: 4250, z1: 5020, n: 260 },
    starts: {
      parking: { x: -560, z: 250, yaw: -Math.PI / 2, route: [[-560, 250], [-380, 250], [-380, 1580], [-200, 1580]], rwy: '08L' },
      runway: { x: -200, z: 1550, yaw: 0, rwy: '08L' },
    },
  },
  {
    id: 'ridge', name: 'Ridgeline Regional', code: 'RDG', kind: 'airport',
    x: 4300, z: -4000, hdg: 40, difficulty: 'Hard',
    blurb: 'A short, narrow strip squeezed between hills. Keep the circuit tight and the speed down.',
    runways: [{ x: 0, z: 0, len: 1600, w: 30 }],
    taxiways: [
      { name: 'A', w: 20, pts: [[110, -780], [110, 780]] },
      { name: 'A1', w: 20, pts: [[110, 780], [13, 780]] },
      { name: 'A2', w: 20, pts: [[110, 0], [13, 0]] },
      { name: 'A3', w: 20, pts: [[110, -780], [13, -780]] },
    ],
    aprons: [{ x0: 118, x1: 300, z0: -140, z1: 140 }],
    buildings: [
      { type: 'hangar', x: 325, z: -70, w: 40, d: 50, h: 13 },
      { type: 'hangar', x: 325, z: 10, w: 40, d: 50, h: 13 },
      { type: 'office', x: 330, z: 105, w: 34, d: 40, h: 8 },
      { type: 'tower', x: 345, z: 185, h: 18 },
    ],
    stands: [{ id: '1', x: 210, z: 40 }, { id: '2', x: 200, z: -30 }, { id: '3', x: 190, z: 105 }],
    parked: [{ type: 'jet', x: 250, z: -100, yaw: Math.PI / 2 }],
    hills: [
      { x: -1150, z: -250, r: 650, h: 360 },
      { x: 1350, z: 450, r: 720, h: 430 },
      { x: -1250, z: 1000, r: 520, h: 270 },
      { x: 1250, z: -1100, r: 560, h: 300 },
    ],
    starts: {
      parking: { x: 210, z: 40, yaw: Math.PI / 2, route: [[210, 40], [110, 40], [110, 780], [0, 780]], rwy: '04' },
      runway: { x: 0, z: 760, yaw: 0, rwy: '04' },
    },
  },
  {
    id: 'carrier', name: 'CVN Resolute', code: 'CVN', kind: 'carrier',
    x: 2400, z: 8600, hdg: 20, difficulty: 'Expert',
    blurb: 'Catapult launch off the bow, then trap a wire on the way back. Aim for the 3-wire.',
    // flight deck outline, bow toward local -z, with the angled deck overhanging to port
    deck: [[-28, 165], [30, 165], [38, 130], [40, 60], [40, -100], [32, -140], [18, -172], [-8, -172], [-22, -160],
      [-30, -125], [-36, -80], [-52, -45], [-54, -10], [-46, 40], [-38, 100], [-32, 140]],
    island: { x0: 28, x1: 38, z0: -20, z1: 30, h: 34 },
    // angled landing area: starts at the stern point (x, z), angled `angle`° to port; wires are metres past the stern
    landing: { x: 4, z: 165, angle: 9, hw: 12, len: 235, wires: [40, 52, 64, 76] },
    cats: [{ x: 10, z0: -40, z1: -172 }, { x: -10, z0: -40, z1: -165 }],
    parked: [
      { type: 'jet', x: 27, z: -62, yaw: 0.5 }, { type: 'jet', x: 27, z: -90, yaw: 0.5 }, { type: 'jet', x: 28, z: -118, yaw: 0.5 },
      { type: 'jet', x: 30, z: 60, yaw: 0.4 }, { type: 'jet', x: 30, z: 88, yaw: 0.4 }, { type: 'jet', x: 31, z: 116, yaw: 0.4 },
    ],
    starts: {
      catapult: { x: 10, z: -40, yaw: 0, cat: 0 },
    },
  },
];

export const siteById = id => SITES.find(s => s.id === id);
