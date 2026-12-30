// A tab row or a favorite's tile dragged onto a space's name (Spaces.svelte) goes to that space.

let marked: HTMLElement | null = null;

/** The space whose name is at x, y (it is lit as a place to drop), or null. */
export function overSpace(x: number, y: number): number | null {
  // While something is carried the names stand up out of the cabinet, to be dropped on.
  document.documentElement.classList.add('is-carrying');
  const el = document.elementFromPoint(x, y)?.closest<HTMLElement>('[data-space]') ?? null;
  if (el !== marked) {
    marked?.classList.remove('is-drop');
    el?.classList.add('is-drop');
    marked = el;
  }
  return el ? Number(el.dataset.space) : null;
}

/** The drag ended. */
export function leaveSpaces(): void {
  document.documentElement.classList.remove('is-carrying');
  marked?.classList.remove('is-drop');
  marked = null;
}
