import '@fontsource/barlow/400.css';
import '@fontsource/barlow/500.css';
import '@fontsource/barlow/600.css';
import '@fontsource/barlow-condensed/500.css';
import '@fontsource/barlow-condensed/600.css';
import '@fontsource/barlow-condensed/700.css';
import './style.css';

// Runway numbers and taxiway signs are painted onto canvases, so load the font before building the world.
await Promise.race([document.fonts.load('700 64px "Barlow Condensed"'), new Promise(r => setTimeout(r, 1500))]);
// let the loading message paint before the (synchronous) world build starts
await new Promise(r => requestAnimationFrame(() => setTimeout(r, 0)));
await import('./game.js');
