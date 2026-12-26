// Strata Extract : la page des vidéos, et celle des comptes (un onglet des réglages du Core).
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@strata/ui/styles.css';
import './extract.css';
import { ContextMenuHost, DialogHost, Toasts, installEscape, installTooltips, setLang } from '@strata/ui';
import { Accounts } from './Accounts';
import { App } from './App';

setLang('fr');
installTooltips();
installEscape();

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    {location.pathname === '/comptes' ? <Accounts /> : <App />}
    <Toasts />
    <DialogHost />
    <ContextMenuHost />
  </StrictMode>,
);
