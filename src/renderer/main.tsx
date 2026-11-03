// Must be the first import: it installs `window.portyoshka`, which `api.ts`
// reads as soon as the App/store modules are evaluated.
import './portyoshka';
import { createRoot } from 'react-dom/client';
import { App } from './App';
import './index.css';

const container = document.getElementById('root');
if (container) {
  createRoot(container).render(<App />);
}
