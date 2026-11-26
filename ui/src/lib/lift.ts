// The concept's lift (canopy.js `Lift`): a lifted thing scales up a little, follows the pointer
// with a lag, and tilts with its sideways speed (at most 6 degrees). Transform only. With
// reduced motion there is no lift: it sits at the pointer. One module for tabs, Favorites, Shelf
// tiles and Box cards.

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
const reduced = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

export class Lift {
  x: number;
  y: number;
  tx: number;
  ty: number;
  s = 1;
  ts: number;
  tilt = 0;
  running = true;
  samples: [number, number, number][] = [];
  private raf = 0;

  /** `el` is a fixed-position element of size w x h whose centre starts at (cx, cy). */
  constructor(public el: HTMLElement, cx: number, cy: number, public w: number, public h: number, startScale = 1) {
    this.x = this.tx = cx;
    this.y = this.ty = cy;
    this.s = startScale;
    this.ts = reduced() ? 1 : 1.04;
    el.style.left = '0';
    el.style.top = '0';
    el.style.width = `${w}px`;
    el.style.height = `${h}px`;
    this.paint();
    let last = performance.now();
    const step = (now: number) => {
      if (!this.running) return;
      const dt = Math.min(50, now - last) / 16.7;
      last = now;
      const still = reduced();
      const k = still ? 1 : 1 - Math.pow(0.66, dt);
      const ks = still ? 1 : 1 - Math.pow(0.75, dt);
      const px = this.x;
      this.x += (this.tx - this.x) * k;
      this.y += (this.ty - this.y) * k;
      this.s += (this.ts - this.s) * ks;
      const want = still ? 0 : clamp(((this.x - px) / dt) * 0.55, -6, 6);
      this.tilt += (want - this.tilt) * (1 - Math.pow(0.8, dt));
      this.paint();
      this.raf = requestAnimationFrame(step);
    };
    this.raf = requestAnimationFrame(step);
  }

  private tf(x: number, y: number, rot: number, sc: number) {
    return `translate(${(x - this.w / 2).toFixed(1)}px, ${(y - this.h / 2).toFixed(1)}px) rotate(${rot.toFixed(2)}deg) scale(${sc.toFixed(3)})`;
  }

  paint() {
    this.el.style.transform = this.tf(this.x, this.y, this.tilt, this.s);
  }

  moveTo(cx: number, cy: number) {
    this.tx = cx;
    this.ty = cy;
    this.samples.push([performance.now(), cx, cy]);
    if (this.samples.length > 6) this.samples.shift();
  }

  /** Pixels per ms over the last few moves. */
  velocity(): [number, number] {
    const s = this.samples;
    if (s.length < 2) return [0, 0];
    const a = s[0];
    const b = s[s.length - 1];
    const dt = Math.max(16, b[0] - a[0]);
    return [(b[1] - a[1]) / dt, (b[2] - a[2]) / dt];
  }

  /** Glide to a rect (its centre), settle the tilt, optionally shrink and fade; then `done`. */
  land(rect: { left: number; top: number; width: number; height: number }, opts: { scale?: number; fade?: boolean; ms?: number } = {}, done?: () => void) {
    this.running = false;
    cancelAnimationFrame(this.raf);
    const cx = rect.left + rect.width / 2;
    const cy = rect.top + rect.height / 2;
    const sc = opts.scale ?? rect.width / this.w;
    if (reduced()) {
      done?.();
      return;
    }
    const a = this.el.animate(
      [
        { transform: this.tf(this.x, this.y, this.tilt, this.s), opacity: 1 },
        { transform: this.tf(cx, cy, 0, sc), opacity: opts.fade ? 0 : 1 }
      ],
      { duration: opts.ms ?? 220, easing: 'cubic-bezier(0.23, 1, 0.32, 1)', fill: 'forwards' }
    );
    a.onfinish = () => done?.();
  }

  remove() {
    this.running = false;
    cancelAnimationFrame(this.raf);
  }
}
