// node cdp.mjs eval <url part> <expression> | bridge <cmd> [json params]
// For kde_gates.py, inside the toolbox: CDP on CDP_PORT, against the Rimba on the nested KWin.
import { cdp, bridge } from '../lib.mjs';

const [what, a, b] = process.argv.slice(2);
const v = what === 'bridge' ? await bridge(a, b ? JSON.parse(b) : {}) : await cdp(a, b);
console.log(JSON.stringify(v ?? null));
