const $ = (s) => document.querySelector(s);
const scene = $('.scene'), stage = $('.stage'), win = $('.win'), bar = $('.bar');
const still = matchMedia('(prefers-reduced-motion: reduce)');
const span = (x, a, b) => { const t = Math.min(1, Math.max(0, (x - a) / (b - a))); return t * t * (3 - 2 * t); };

// The visitor's own system gets the filled button.
if (/Windows/.test(navigator.userAgent)) {
  const [l, w] = document.querySelectorAll('.get .btn');
  l.classList.add('btn--line'); w.classList.remove('btn--line'); w.after(l);
  $('.downloads__two').prepend($('.dl[data-os="windows"]'));
}

function measure() {
  scene.classList.toggle('runs', !still.matches); scene.classList.toggle('is-still', still.matches);
  const w = win.offsetWidth;
  scene.style.setProperty('--grow', innerWidth / w - 1);
  scene.style.setProperty('--lift', 0 - win.offsetTop + 'px');
  draw();
}
let due = false;
function draw() {
  due = false;
  if (still.matches) { bar.classList.toggle('is-past', scrollY > 40); return; }
  const run = scene.offsetHeight - stage.offsetHeight, y = run > 0 ? Math.min(1, Math.max(0, scrollY / run)) : 0;
  scene.style.setProperty('--p', span(y, 0, .55));
  scene.style.setProperty('--q', span(y, .22, .7));
  scene.style.setProperty('--g', span(y, .2, .8));
  scene.classList.toggle('is-moving', y > .22);
  const clear = y > .8 && scrollY < scene.offsetHeight - innerHeight * .35;
  scene.classList.toggle('is-clear', clear);
  if (!clear) peek(false);
  bar.classList.toggle('is-away', y > .3 && scrollY < scene.offsetHeight - 60);
  bar.classList.toggle('is-past', scrollY >= scene.offsetHeight - 60);
}
addEventListener('scroll', () => { if (!due) { due = true; requestAnimationFrame(draw); } }, { passive: true });
addEventListener('resize', measure); still.addEventListener('change', measure);

const btn = $('#peek');
function peek(on) { scene.classList.toggle('is-peek', on); btn.textContent = on ? 'Hide the sidebar' : 'Show the sidebar'; }
let away = false;
const line = $('.after p').firstChild;
function hold() { scene.style.setProperty('--q', away ? 1 : 0); btn.textContent = away ? 'Show the sidebar' : 'Hide the sidebar'; line.textContent = away ? 'Only the page. ' : 'The sidebar can step aside. '; }
btn.addEventListener('click', () => { if (still.matches) { away = !away; hold(); } else peek(!scene.classList.contains('is-peek')); });
let byEdge = false;
stage.addEventListener('pointermove', (e) => {
  if (e.pointerType !== 'mouse' || !scene.classList.contains('is-clear')) return;
  if (e.clientX < 24) { byEdge = true; peek(true); } else if (byEdge && e.clientX > innerWidth * .23) { byEdge = false; peek(false); }
});
document.querySelectorAll('[data-look]').forEach((b) => b.addEventListener('click', () => {
  document.querySelectorAll('[data-look]').forEach((o) => o.setAttribute('aria-pressed', o === b));
  const img = $('#look'); img.src = `img/${b.dataset.look}.webp`; img.alt = `The command bar finding a tab, two saved things and a visited page, in the ${b.textContent.toLowerCase()} look`;
}));
measure();
if (still.matches) hold();

// The working window. Rimba's own behaviour: the thing stays on the page, a small copy follows the
// pointer, the edge opens on the right, and what is let go there flies to the Shelf.
(() => {
  const rim = $('#rim'), side = $('#side'), shelf = $('#shelf'), wall = $('#wall'), page = $('#page'), toast = $('#toast'), zone = $('.zone'), open = $('#open'), boxbtn = $('#boxbtn');
  const OUT = 'cubic-bezier(0.23, 1, 0.32, 1)', phone = () => innerWidth <= 640;
  const el = (tag, props = {}, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids.filter(Boolean)); return e; };
  const pic = (img) => img && el('img', { src: `img/p-${img}.webp`, alt: '', draggable: false });
  const short = (t) => t.length > 34 ? t.slice(0, 32).replace(/\s\S*$/, '') + '\u2026' : t;
  let box = [['image', 'Fern, just before it opens', 'fern-emerging'], ['page', 'A year with six moss jars', 'moss-capsules'], ['quote', 'Half of the rain in this valley never reaches the ground.'], ['image', 'Leaves under the tall trees', 'hoh-leaves'], ['page', 'The case that carried ferns by sea', 'wardian-chelsea'], ['image', 'Wood sorrel', 'wood-sorrel']].map(([kind, title, img]) => ({ kind, title, img }));
  let hide = 0, peekAt = 0, busy = false;

  function draw() {
    shelf.replaceChildren(...box.slice(0, 6).map((x) => el('li', { title: x.title }, pic(x.img) || el('q', { textContent: short(x.title) }))));
    $('#count').textContent = box.length; boxbtn.setAttribute('aria-label', `Box, ${box.length} things`);
    const top = el('div', { className: 'wall__top' }, el('b', { textContent: `All ${box.length}` }), el('span', { textContent: `Unsorted ${box.length - 3}` }), el('span', { textContent: 'Terrariums 2' }), el('span', { textContent: 'Reading 1' }));
    wall.replaceChildren(top, el('ul', {}, ...box.map((x) => el('li', {}, pic(x.img), x.kind === 'quote' && el('q', { textContent: x.title }), x.kind === 'page' && el('b', { textContent: x.title })))));
  }
  const showSide = (ms) => { clearTimeout(peekAt); rim.classList.add('is-side'); if (ms) peekAt = setTimeout(() => rim.classList.remove('is-side'), ms); };
  const say = (text) => { clearTimeout(hide); toast.firstElementChild.textContent = text; toast.classList.add('is-on'); hide = setTimeout(() => toast.classList.remove('is-on'), 6000); };
  function show(on) {
    wall.hidden = !on; page.inert = on; boxbtn.setAttribute('aria-expanded', on); open.textContent = on ? 'Back to the page' : 'Open the Box';
    if (on) { rim.classList.remove('is-side'); if (!still.matches) wall.animate([{ opacity: 0, transform: 'translateY(10px)' }, { opacity: 1, transform: 'none' }], { duration: 260, easing: OUT }); }
  }
  open.addEventListener('click', () => show(wall.hidden)); boxbtn.addEventListener('click', () => show(wall.hidden));
  rim.addEventListener('keydown', (e) => { if (e.key === 'Escape' && !wall.hidden) { show(false); open.focus({ preventScroll: true }); } });
  toast.lastElementChild.addEventListener('click', () => { box.shift(); draw(); toast.classList.remove('is-on'); open.focus({ preventScroll: true }); });

  // The small copy, placed by its middle in the window.
  function ghost(b) {
    const r = b.getBoundingClientRect(), k = Math.min(1, (phone() ? 96 : rim.offsetWidth * .115) / r.width), im = b.querySelector('img');
    const w = b.dataset.kind === 'quote' ? rim.offsetWidth * (phone() ? .4 : .15) : r.width * k, g = el('div', { className: 'ghost' }, im ? im.cloneNode() : el('q', { textContent: b.dataset.title }));
    g.style.width = `${w}px`; if (im) g.style.height = `${im.getBoundingClientRect().height * k}px`;
    rim.append(g); return g;
  }
  const at = (g, x, y) => `${x - g.offsetWidth / 2}px ${y - g.offsetHeight / 2}px`;
  const inRim = (e) => { const r = rim.getBoundingClientRect(); return [e.clientX - r.left, e.clientY - r.top]; };
  const middle = (n) => { const r = n.getBoundingClientRect(), o = rim.getBoundingClientRect(); return [r.left - o.left + r.width / 2, r.top - o.top + r.height / 2]; };
  const atEdge = (x) => x > rim.offsetWidth * (phone() ? .7 : .87);
  const hold = (on) => { rim.classList.toggle('is-holding', on); if (!on) rim.classList.remove('is-over'); };

  async function save(b, g, from) {
    busy = true; rim.classList.add('is-over');
    const u = side.offsetWidth / 266, slot = [56 * u, 700 * u];
    if (phone()) showSide(3200);
    if (!still.matches) {
      const end = 72 * u / Math.max(g.offsetWidth, g.offsetHeight), [x, y] = from;
      await g.animate([{ translate: at(g, x, y), scale: 1, rotate: '0deg' }, { translate: at(g, (x + slot[0]) / 2, Math.min(y, slot[1]) - rim.offsetHeight * .14), scale: (1 + end) / 2, rotate: '-7deg', offset: .45 }, { translate: at(g, ...slot), scale: end, rotate: '0deg' }], { duration: 620, easing: 'cubic-bezier(0.65, 0, 0.35, 1)' }).finished;
    }
    g.remove(); hold(false); b.classList.remove('is-from');
    box.unshift({ kind: b.dataset.kind, title: b.dataset.title, img: b.dataset.img }); draw(); say('Saved to Unsorted');
    if (!still.matches) [...shelf.children].forEach((li, i) => i && li.animate([{ translate: `${-80 * u}px 0` }, { translate: '0 0' }], { duration: 320, easing: OUT }));
    busy = false;
  }
  async function press(b) {
    if (busy) return;
    busy = true; hold(true); b.classList.add('is-from');
    const g = ghost(b), a = middle(b.querySelector('img') || b), z = [rim.offsetWidth - (phone() ? 54 : rim.offsetWidth * .06), rim.offsetHeight / 2];
    g.style.translate = at(g, ...z);
    if (!still.matches) await g.animate([{ translate: at(g, ...a) }, { translate: at(g, ...z) }], { duration: 480, easing: 'cubic-bezier(0.65, 0, 0.35, 1)' }).finished;
    await save(b, g, z);
  }
  rim.querySelectorAll('.it').forEach((b) => {
    let s = null, g = null, moved = false;
    b.addEventListener('pointerdown', (e) => { if (e.button || busy) return; s = { x: e.clientX, y: e.clientY, lx: e.clientX, t: e.timeStamp, v: 0 }; moved = false; b.setPointerCapture(e.pointerId); });
    b.addEventListener('pointermove', (e) => {
      if (!s) return;
      if (!moved) { if (Math.hypot(e.clientX - s.x, e.clientY - s.y) < 6) return; moved = true; g = ghost(b); b.classList.add('is-from'); hold(true); }
      s.v = s.v * .6 + (e.clientX - s.lx) / Math.max(1, e.timeStamp - s.t) * .4; s.t = e.timeStamp; s.lx = e.clientX;
      const [x, y] = inRim(e); g.style.translate = at(g, x, y); rim.classList.toggle('is-over', e.clientX - s.x > 30 && atEdge(x));
    });
    const end = async (e) => {
      if (!s) return;
      const v = s.v, dx = e.clientX - s.x, p = inRim(e); s = null;
      if (!moved) return;
      const mine = g; g = null;
      if (e.type === 'pointerup' && dx > 30 && (v > .7 || atEdge(p[0]))) return void save(b, mine, p);
      hold(false);
      if (!still.matches) await mine.animate([{ translate: at(mine, ...p), opacity: 1 }, { translate: at(mine, ...middle(b.querySelector('img') || b)), opacity: 0 }], { duration: 320, easing: OUT }).finished;
      mine.remove(); b.classList.remove('is-from');
    };
    b.addEventListener('pointerup', end); b.addEventListener('pointercancel', end);
    b.addEventListener('click', () => { if (moved) { moved = false; return; } press(b); });
  });
  draw();
})();
