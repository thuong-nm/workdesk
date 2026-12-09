import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
// Fonts are bundled (no network): every unicode-range subset incl. Vietnamese (DESIGN.md → Typography).
import '@fontsource/patrick-hand/400.css';
import '@fontsource/nunito/400.css';
import '@fontsource/nunito/600.css';
import '@fontsource/jetbrains-mono/400.css';
// The other themes' families (DESIGN.md → Themes); a face is only read when a theme uses it.
import '@fontsource/inter/300.css';
import '@fontsource/inter/400.css';
import '@fontsource/inter/600.css';
import '@fontsource/ibm-plex-sans/400.css';
import '@fontsource/ibm-plex-sans/600.css';
import '@fontsource/ibm-plex-mono/400.css';
import '@fontsource/be-vietnam-pro/400.css';
import '@fontsource/be-vietnam-pro/500.css';
import '@fontsource/be-vietnam-pro/600.css';
import './styles/tokens.generated.css';
import './styles/themes.css';
import './index.css';
import { App } from './App';
import { initTheme } from './stores/theme';
import { initLocale, useLocale } from './stores/locale';
import { guardFileDrops } from './lib/fileDrop';

/**
 * Components read `S` while rendering, so a language switch renders the app again from scratch. What is on screen
 * survives: the view, the Settings tab and the data live in stores, not in the components.
 */
function Root() {
  const locale = useLocale((s) => s.locale);
  return <App key={locale} />;
}

async function boot() {
  initTheme();
  initLocale();
  guardFileDrops();
  // Browser-only preview (`pnpm dev` opened in a normal browser): fake the Rust side with in-memory data.
  // Dead code in production builds and never active inside Tauri.
  if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) {
    const { installMockBackend } = await import('./dev/mockBackend');
    installMockBackend();
  }
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <Root />
    </StrictMode>,
  );
}

void boot();
