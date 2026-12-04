// Material 3 ripples: a circle grows from where the finger touches a button, list row or
// card, then fades when the finger lifts. One listener for the whole page.
const TARGETS = "button:not(:disabled), .tree-row, .ripple";

document.addEventListener(
  "pointerdown",
  (e) => {
    const target = (e.target as HTMLElement).closest<HTMLElement>(TARGETS);
    if (!target || target.closest(".no-ripple") || e.button !== 0) return;
    // A button can keep its ripple inside one part, such as the pill of a navigation bar
    // tab; a touch outside that part starts the wave from the part's nearest edge.
    const el = target.querySelector<HTMLElement>(":scope > .ripple-host") ?? target;
    const r = el.getBoundingClientRect();
    const x = Math.min(Math.max(e.clientX, r.left), r.right) - r.left;
    const y = Math.min(Math.max(e.clientY, r.top), r.bottom) - r.top;
    const size = Math.hypot(r.width, r.height) * 2;
    const wave = document.createElement("span");
    wave.className = "ripple-wave";
    wave.style.width = wave.style.height = `${size}px`;
    wave.style.left = `${x - size / 2}px`;
    wave.style.top = `${y - size / 2}px`;
    el.appendChild(wave);
    const born = performance.now();
    const release = () => {
      // Let the wave grow for at least a moment, so a quick tap still shows it.
      const wait = Math.max(0, 180 - (performance.now() - born));
      setTimeout(() => {
        wave.classList.add("out");
        setTimeout(() => wave.remove(), 300);
      }, wait);
      window.removeEventListener("pointerup", release);
      window.removeEventListener("pointercancel", release);
    };
    window.addEventListener("pointerup", release);
    window.addEventListener("pointercancel", release);
  },
  { passive: true },
);
