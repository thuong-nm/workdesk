import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
// Fonts are bundled (no network): every unicode-range subset incl. Vietnamese (DESIGN.md → Typography).
import '@fontsource/patrick-hand/400.css';
import '@fontsource/nunito/400.css';
import '@fontsource/nunito/600.css';
import '@fontsource/jetbrains-mono/400.css';
import './styles/tokens.generated.css';
import './styles/themes.css';
import './index.css';
import { App } from './App';
import { initTheme } from './stores/theme';

async function boot() {
  initTheme();
  // Browser-only preview (`pnpm dev` opened in a normal browser): fake the Rust side with in-memory data.
  // Dead code in production builds and never active inside Tauri.
  if (import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)) {
    const { installMockBackend } = await import('./dev/mockBackend');
    installMockBackend();
  }
  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}

void boot();
