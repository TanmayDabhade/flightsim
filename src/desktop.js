// Desktop-shell behaviour. Falls back to the browser Fullscreen API when run with plain `npm run dev`.
const inTauri = '__TAURI_INTERNALS__' in window;

export async function toggleFullscreen() {
  if (inTauri) {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    const win = getCurrentWindow();
    await win.setFullscreen(!(await win.isFullscreen()));
  } else if (document.fullscreenElement) {
    document.exitFullscreen();
  } else {
    document.documentElement.requestFullscreen?.();
  }
}

// A game window shouldn't show the web view's right-click menu or select HUD text.
if (!import.meta.env.DEV) addEventListener('contextmenu', e => e.preventDefault());
