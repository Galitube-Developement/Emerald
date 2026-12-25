// Touch gestures: long press, horizontal swipe, pull to refresh, drag to dismiss.
// Each hook returns props to spread on an element. They use pointer events, so they also
// work with a mouse while trying the app on a computer.
import { useRef, type PointerEvent as RPointerEvent } from "react";
import { flingDirection } from "./fling";
import { haptic } from "./haptics";

type PE = RPointerEvent<HTMLElement>;

/** Call `onLong` after the finger rests ~450 ms without moving; `onTap` for a short tap. */
export function useLongPress(onLong: (e: { x: number; y: number }) => void, onTap?: () => void, ms = 450) {
  const s = useRef<{ x: number; y: number; t: number; fired: boolean; moved: boolean } | null>(null);
  const cancel = () => {
    if (s.current) clearTimeout(s.current.t);
  };
  return {
    onPointerDown: (e: PE) => {
      if (e.button !== 0) return;
      const st = { x: e.clientX, y: e.clientY, fired: false, moved: false, t: 0 };
      st.t = window.setTimeout(() => {
        st.fired = true;
        haptic.press();
        onLong({ x: st.x, y: st.y });
      }, ms);
      s.current = st;
    },
    onPointerMove: (e: PE) => {
      const st = s.current;
      if (st && Math.hypot(e.clientX - st.x, e.clientY - st.y) > 10) {
        st.moved = true;
        cancel();
      }
    },
    onPointerUp: () => {
      cancel();
      const st = s.current;
      s.current = null;
      if (st && !st.fired && !st.moved) onTap?.();
    },
    onPointerCancel: () => {
      cancel();
      s.current = null;
    },
    onContextMenu: (e: React.MouseEvent) => {
      // Android shows its own menu on long press over text; ours replaces it.
      e.preventDefault();
    },
  };
}

/**
 * A row that slides left under the finger to reveal an action. Letting go past
 * `threshold` px calls `onSwipe`. The row's transform is set directly for smoothness.
 */
export function useSwipeRow(onSwipe: () => void, threshold = 110) {
  const s = useRef<{ x: number; y: number; dx: number; locked: "h" | "v" | null; el: HTMLElement; armed: boolean } | null>(null);
  return {
    onPointerDown: (e: PE) => {
      s.current = { x: e.clientX, y: e.clientY, dx: 0, locked: null, el: e.currentTarget, armed: false };
    },
    onPointerMove: (e: PE) => {
      const st = s.current;
      if (!st) return;
      const dx = e.clientX - st.x;
      const dy = e.clientY - st.y;
      if (!st.locked && Math.hypot(dx, dy) > 8) st.locked = Math.abs(dx) > Math.abs(dy) * 1.3 && dx < 0 ? "h" : "v";
      if (st.locked !== "h") return;
      st.dx = Math.min(0, dx);
      st.el.style.transition = "none";
      st.el.style.transform = `translateX(${st.dx}px)`;
      st.el.parentElement?.classList.add("swiping");
      const armed = -st.dx > threshold;
      if (armed !== st.armed) {
        st.armed = armed;
        st.el.parentElement?.classList.toggle("armed", armed);
        haptic.tick();
      }
    },
    onPointerUp: () => {
      const st = s.current;
      s.current = null;
      if (!st || st.locked !== "h") return;
      st.el.style.transition = "";
      st.el.parentElement?.classList.remove("armed");
      if (st.armed) {
        st.el.style.transform = "translateX(-100%)";
        setTimeout(onSwipe, 160);
      } else {
        st.el.style.transform = "";
        st.el.parentElement?.classList.remove("swiping");
      }
    },
    onPointerCancel: () => {
      const st = s.current;
      s.current = null;
      if (st) {
        st.el.style.transform = "";
        st.el.parentElement?.classList.remove("swiping", "armed");
      }
    },
  };
}

/** Whether something under the finger scrolls sideways itself, like a wide table or code block. */
function scrollsSideways(from: EventTarget, within: HTMLElement) {
  for (let el = from as HTMLElement | null; el && el !== within; el = el.parentElement) {
    if (el.scrollWidth > el.clientWidth + 1 && /auto|scroll/.test(getComputedStyle(el).overflowX)) return true;
  }
  return false;
}

/** Horizontal fling anywhere on an element: left or right, for paging. */
export function useFling(onLeft?: () => void, onRight?: () => void) {
  const s = useRef<{ x: number; y: number; t: number; row: boolean } | null>(null);
  return {
    onTouchStart: (e: React.TouchEvent<HTMLElement>) => {
      s.current = null;
      const el = e.target as HTMLElement;
      // Sheets and dialogs drawn over the element, and sliders, keep their own drags.
      if (e.touches.length !== 1 || el.closest(".scrim, input[type=range]") || scrollsSideways(el, e.currentTarget)) return;
      s.current = { x: e.touches[0].clientX, y: e.touches[0].clientY, t: Date.now(), row: !!el.closest(".row-wrap") };
    },
    onTouchEnd: (e: React.TouchEvent) => {
      const st = s.current;
      s.current = null;
      if (!st || window.getSelection()?.toString()) return;
      const t = e.changedTouches[0];
      const dir = flingDirection({ x: st.x, dx: t.clientX - st.x, dy: t.clientY - st.y, ms: Date.now() - st.t });
      // Swiping a row to the left moves that note to the Trash instead.
      if (dir === "left" && !st.row) onLeft?.();
      else if (dir === "right") onRight?.();
    },
    onTouchCancel: () => {
      s.current = null;
    },
  };
}

/** Pull down at the top of a scrolling list to refresh. Returns props and a ref for the indicator. */
export function usePullToRefresh(onRefresh: () => void, distance = 72) {
  const s = useRef<{ y: number; d: number; armed: boolean } | null>(null);
  const indicator = useRef<HTMLDivElement>(null);
  const set = (d: number) => {
    const el = indicator.current;
    if (!el) return;
    el.style.transform = `translateY(${Math.min(d, distance * 1.4) - 40}px) rotate(${d * 3}deg)`;
    el.style.opacity = String(Math.min(1, d / distance));
  };
  return {
    indicator,
    props: {
      onTouchStart: (e: React.TouchEvent<HTMLElement>) => {
        s.current = e.currentTarget.scrollTop <= 0 ? { y: e.touches[0].clientY, d: 0, armed: false } : null;
      },
      onTouchMove: (e: React.TouchEvent<HTMLElement>) => {
        const st = s.current;
        if (!st) return;
        st.d = Math.max(0, (e.touches[0].clientY - st.y) * 0.5);
        set(st.d);
        const armed = st.d > distance;
        if (armed !== st.armed) {
          st.armed = armed;
          haptic.tick();
        }
      },
      onTouchEnd: () => {
        const st = s.current;
        s.current = null;
        if (!st) return;
        const el = indicator.current;
        if (el) {
          el.style.transition = "transform .2s, opacity .2s";
          setTimeout(() => el && (el.style.transition = ""), 220);
        }
        set(0);
        if (st.armed) onRefresh();
      },
      // Android took the touch over (a notification, its own gesture): put things back.
      onTouchCancel: () => {
        s.current = null;
        set(0);
      },
    },
  };
}

/** Drag a bottom sheet down by its handle; past a third of its height it closes. */
export function useDragDown(sheet: React.RefObject<HTMLElement | null>, onClose: () => void) {
  const s = useRef<{ y: number; d: number; t: number } | null>(null);
  return {
    onPointerDown: (e: PE) => {
      e.currentTarget.setPointerCapture(e.pointerId);
      s.current = { y: e.clientY, d: 0, t: Date.now() };
    },
    onPointerMove: (e: PE) => {
      const st = s.current;
      if (!st || !sheet.current) return;
      st.d = Math.max(0, e.clientY - st.y);
      sheet.current.style.transition = "none";
      sheet.current.style.transform = `translateY(${st.d}px)`;
    },
    onPointerUp: () => {
      const st = s.current;
      s.current = null;
      const el = sheet.current;
      if (!st || !el) return;
      el.style.transition = "";
      const fling = st.d > 40 && Date.now() - st.t < 250;
      if (st.d > el.offsetHeight / 3 || fling) onClose();
      else el.style.transform = "";
    },
  };
}
