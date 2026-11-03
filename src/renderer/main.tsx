// Must be the first import: it installs `window.portyoshka`, which `api.ts`
// reads as soon as the App/store modules are evaluated.
import './portyoshka';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import { useStore } from './store';
import './index.css';

function removeBootSplash() {
  document.getElementById('boot')?.remove();
}

const container = document.getElementById('root');
if (container) {
  createRoot(container).render(<App />);

  // Keep the static splash up until there is real content to show: on a first
  // launch (no cached snapshot) React would otherwise flash the empty-library
  // state while the IPC round-trips finish.
  const hideBoot = () => {
    requestAnimationFrame(() => {
      requestAnimationFrame(removeBootSplash);
    });
  };
  if (useStore.getState().library.length > 0) {
    hideBoot();
  } else {
    const unsubscribe = useStore.subscribe((state) => {
      if (state.library.length > 0 || state.errors.length > 0) {
        unsubscribe();
        hideBoot();
      }
    });
    // Never leave the splash covering a failed/crashed load.
    window.setTimeout(() => {
      unsubscribe();
      removeBootSplash();
    }, 4000);
  }
}
