import './styles/fonts.css';
import './styles/tokens.css';
import './styles/base.css';
import './lib/theme';
import { mount } from 'svelte';
import App from './App.svelte';

mount(App, { target: document.getElementById('app')! });
