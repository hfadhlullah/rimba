<script lang="ts" module>
  let n = 0;
</script>

<script lang="ts">
  /** Rimba's mark: the R that is a leaf (assets/logo/rimba-mark.svg). */
  let { size = 24 }: { size?: number } = $props();
  const id = `rm${++n}`;
</script>

<svg class="mark" width={size} height={size} viewBox="19 40 653 653" aria-hidden="true">
  <defs>
    <linearGradient id="{id}b" x1="0.1" y1="0" x2="0.85" y2="1"><stop offset="0" stop-color="#93d838" /><stop offset="0.55" stop-color="#4fb03c" /><stop offset="1" stop-color="#258a3a" /></linearGradient>
    <linearGradient id="{id}l" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#1d7a36" /><stop offset="1" stop-color="#2a9641" /></linearGradient>
    <mask id="{id}m" maskUnits="userSpaceOnUse" x="0" y="0" width="720" height="720"><rect width="720" height="720" fill="#fff" /><path fill="#000" d="M480 203C290 196 104 368 46 606L40 606L40 720L64 720C72 640 86 560 116 492C196 318 330 236 480 203Z" /></mask>
  </defs>
  <g mask="url(#{id}m)">
    <path fill="url(#{id}l)" d="M312 558C400 520 478 472 522 432C574 505 618 572 646 638C540 642 380 624 312 558Z" />
    <path fill="url(#{id}b)" d="M45 610L45 235C45 125 125 40 235 40L440 40C560 40 646 130 646 252C646 345 598 420 522 455C440 500 360 530 300 552C200 590 112 640 66 692Z" />
  </g>
</svg>

<style>
  .mark { display: block; flex: none; }
</style>
