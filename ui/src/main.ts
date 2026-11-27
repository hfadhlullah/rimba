import './styles/fonts.css';
import './styles/tokens.css';
import './styles/base.css';
import './lib/theme';
import { mount } from 'svelte';
import App from './App.svelte';

// Drawn off-screen into a window of Rimba's own (`?osr`): see-through wherever the page paints nothing.
if (location.search.includes('osr')) document.documentElement.classList.add('osr');

mount(App, { target: document.getElementById('app')! });
