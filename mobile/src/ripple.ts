// Material 3 ripples: a circle grows from where the finger touches a button, list row or
// card, then fades when the finger lifts. One listener for the whole page.
const TARGETS = "button:not(:disabled), .tree-row, .ripple";

document.addEventListener(
  "pointerdown",
  (e) => {
    const el = (e.target as HTMLElement).closest<HTMLElement>(TARGETS);
    if (!el || el.closest(".no-ripple") || e.button !== 0) return;
    const r = el.getBoundingClientRect();
    const size = Math.hypot(r.width, r.height) * 2;
    const wave = document.createElement("span");
    wave.className = "ripple-wave";
    wave.style.width = wave.style.height = `${size}px`;
    wave.style.left = `${e.clientX - r.left - size / 2}px`;
    wave.style.top = `${e.clientY - r.top - size / 2}px`;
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
