import React from 'react';
import ReactDOM from 'react-dom/client';
import App from './App';
import { installContextMenus } from './contextMenu';
import './generated/tokens.css';
import './styles.css';

// No browser menu or browser keys; our own native menus instead.
installContextMenus();
ReactDOM.createRoot(document.getElementById('root')!).render(<React.StrictMode><App /></React.StrictMode>);
