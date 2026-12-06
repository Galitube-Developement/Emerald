// Graph view: every note and link, coloured by top folder. Drag to pan, pinch to zoom,
// tap a dot to see the note, double-tap to open it. "This note" shows only the open note
// and its neighbours.
import { useEffect, useMemo, useRef, useState } from "react";
import { folderOf, leaf } from "../api";
import { haptic } from "../haptics";
import { Icon } from "../icons";
import { useStore } from "../store";
import { useBack } from "../ui";

interface N {
  id: string;
  x: number;
  y: number;
  vx: number;
  vy: number;
  deg: number;
  color: string;
}

const COLORS = ["#2ecc71", "#4aa8ff", "#f0a73a", "#c678dd", "#ff6b81", "#1abc9c", "#e5c07b", "#56b6c2"];

export function Graph() {
  const s = useStore();
  const canvas = useRef<HTMLCanvasElement>(null);
  const [local, setLocal] = useState(false);
  const [picked, setPicked] = useState<string | null>(null);
  const close = () => s.setOverlay(null);
  useBack(true, () => (picked ? setPicked(null) : close()));

  const { nodes, edges } = useMemo(() => {
    const exists = new Set(s.notes);
    let edges: Array<[string, string]> = [];
    for (const n of s.index) for (const l of n.links) if (exists.has(l) && l !== n.path) edges.push([n.path, l]);
    let ids = s.notes;
    if (local && s.open) {
      const near = new Set([s.open]);
      for (const [a, b] of edges) {
        if (a === s.open) near.add(b);
        if (b === s.open) near.add(a);
      }
      ids = ids.filter((i) => near.has(i));
      edges = edges.filter(([a, b]) => near.has(a) && near.has(b));
    }
    const folders = [...new Set(ids.map((i) => i.split("/")[0]).filter((_, k) => ids[k].includes("/")))].sort();
    const nodes: N[] = ids.map((id, i) => {
      const a = (i / ids.length) * Math.PI * 2;
      const r = 40 + Math.sqrt(ids.length) * 18;
      const top = id.includes("/") ? id.split("/")[0] : "";
      return { id, x: Math.cos(a) * r + Math.random(), y: Math.sin(a) * r + Math.random(), vx: 0, vy: 0, deg: 0, color: top ? COLORS[folders.indexOf(top) % COLORS.length] : "#8a9399" };
    });
    const byId = new Map(nodes.map((n) => [n.id, n]));
    for (const [a, b] of edges) {
      byId.get(a)!.deg++;
      byId.get(b)!.deg++;
    }
    return { nodes, edges };
  }, [s.index, s.notes, local, s.open]);

  const view = useRef({ x: 0, y: 0, k: 1 });
  const pickedRef = useRef(picked);
  pickedRef.current = picked;

  useEffect(() => {
    const c = canvas.current!;
    const ctx = c.getContext("2d")!;
    const byId = new Map(nodes.map((n) => [n.id, n]));
    let ticks = 0;
    let frame = 0;
    const dpr = devicePixelRatio || 1;
    const resize = () => {
      c.width = c.clientWidth * dpr;
      c.height = c.clientHeight * dpr;
    };
    resize();
    window.addEventListener("resize", resize);
    const css = getComputedStyle(document.documentElement);
    const fg = css.getPropertyValue("--text").trim() || "#ddd";
    const line = css.getPropertyValue("--line").trim() || "#444";
    const accent = css.getPropertyValue("--accent").trim() || "#2ecc71";

    const step = () => {
      // Repel every pair, pull linked notes together, drift to the centre.
      const n = nodes.length;
      const cool = Math.max(0.02, 1 - ticks / 300);
      for (let i = 0; i < n; i++) {
        const a = nodes[i];
        for (let j = i + 1; j < n; j++) {
          const b = nodes[j];
          const dx = a.x - b.x;
          const dy = a.y - b.y;
          const d2 = dx * dx + dy * dy + 0.01;
          if (d2 > 90000) continue;
          const f = 900 / d2;
          a.vx += dx * f;
          a.vy += dy * f;
          b.vx -= dx * f;
          b.vy -= dy * f;
        }
      }
      for (const [ia, ib] of edges) {
        const a = byId.get(ia)!;
        const b = byId.get(ib)!;
        const dx = b.x - a.x;
        const dy = b.y - a.y;
        const d = Math.sqrt(dx * dx + dy * dy) || 1;
        const f = (d - 60) * 0.02;
        a.vx += (dx / d) * f;
        a.vy += (dy / d) * f;
        b.vx -= (dx / d) * f;
        b.vy -= (dy / d) * f;
      }
      for (const p of nodes) {
        p.vx -= p.x * 0.004;
        p.vy -= p.y * 0.004;
        p.x += Math.max(-20, Math.min(20, p.vx * cool));
        p.y += Math.max(-20, Math.min(20, p.vy * cool));
        p.vx *= 0.5;
        p.vy *= 0.5;
      }
      ticks++;
    };

    const draw = () => {
      const { x, y, k } = view.current;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, c.width, c.height);
      ctx.translate(c.clientWidth / 2 + x, c.clientHeight / 2 + y);
      ctx.scale(k, k);
      ctx.strokeStyle = line;
      ctx.lineWidth = 1 / k;
      ctx.beginPath();
      for (const [ia, ib] of edges) {
        const a = byId.get(ia)!;
        const b = byId.get(ib)!;
        ctx.moveTo(a.x, a.y);
        ctx.lineTo(b.x, b.y);
      }
      ctx.stroke();
      ctx.font = `${11 / Math.max(k, 0.6)}px Roboto, system-ui, sans-serif`;
      ctx.textAlign = "center";
      for (const p of nodes) {
        const r = 4 + Math.min(8, Math.sqrt(p.deg) * 2);
        ctx.beginPath();
        ctx.arc(p.x, p.y, r, 0, Math.PI * 2);
        ctx.fillStyle = p.color;
        ctx.fill();
        if (p.id === s.open || p.id === pickedRef.current) {
          ctx.lineWidth = 2.5 / k;
          ctx.strokeStyle = accent;
          ctx.stroke();
        }
        if (k > 0.7 || p.deg > 3 || p.id === pickedRef.current) {
          ctx.fillStyle = fg;
          ctx.fillText(leaf(p.id), p.x, p.y + r + 12 / Math.max(k, 0.6));
        }
      }
    };

    // Draw only while the layout settles or something on screen changed: a graph that
    // sits still costs nothing.
    let drawn = "";
    const loop = () => {
      const moving = ticks < 300;
      if (moving) step();
      const { x, y, k } = view.current;
      const now = `${x},${y},${k},${pickedRef.current},${c.width},${c.height}`;
      if (moving || now !== drawn) {
        draw();
        drawn = now;
      }
      frame = requestAnimationFrame(loop);
    };
    loop();
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener("resize", resize);
    };
  }, [nodes, edges]);

  // ---------------------------------------------------------------- touch
  const pointers = useRef(new Map<number, { x: number; y: number }>());
  const gesture = useRef<{ dist: number; k: number; moved: boolean; lastTap: number; tapId: string | null }>({ dist: 0, k: 1, moved: false, lastTap: 0, tapId: null });
  const hit = (cx: number, cy: number) => {
    const c = canvas.current!;
    const r = c.getBoundingClientRect();
    const { x, y, k } = view.current;
    const gx = (cx - r.left - c.clientWidth / 2 - x) / k;
    const gy = (cy - r.top - c.clientHeight / 2 - y) / k;
    let best: N | null = null;
    let bd = (24 / k) ** 2;
    for (const p of nodes) {
      const d = (p.x - gx) ** 2 + (p.y - gy) ** 2;
      if (d < bd) {
        bd = d;
        best = p;
      }
    }
    return best;
  };
  const onDown = (e: React.PointerEvent) => {
    (e.target as HTMLElement).setPointerCapture(e.pointerId);
    pointers.current.set(e.pointerId, { x: e.clientX, y: e.clientY });
    gesture.current.moved = false;
    if (pointers.current.size === 2) {
      const [a, b] = [...pointers.current.values()];
      gesture.current.dist = Math.hypot(a.x - b.x, a.y - b.y);
      gesture.current.k = view.current.k;
    }
  };
  const onMove = (e: React.PointerEvent) => {
    const prev = pointers.current.get(e.pointerId);
    if (!prev) return;
    const cur = { x: e.clientX, y: e.clientY };
    if (Math.hypot(cur.x - prev.x, cur.y - prev.y) > 2) gesture.current.moved = true;
    if (pointers.current.size === 1) {
      view.current.x += cur.x - prev.x;
      view.current.y += cur.y - prev.y;
    }
    pointers.current.set(e.pointerId, cur);
    if (pointers.current.size === 2) {
      const [a, b] = [...pointers.current.values()];
      const d = Math.hypot(a.x - b.x, a.y - b.y);
      view.current.k = Math.max(0.2, Math.min(4, (gesture.current.k * d) / (gesture.current.dist || d)));
    }
  };
  const onUp = (e: React.PointerEvent) => {
    pointers.current.delete(e.pointerId);
    if (gesture.current.moved || pointers.current.size > 0) return;
    const p = hit(e.clientX, e.clientY);
    const now = Date.now();
    if (p && gesture.current.tapId === p.id && now - gesture.current.lastTap < 350) {
      void s.openNote(p.id);
      return;
    }
    gesture.current.lastTap = now;
    gesture.current.tapId = p?.id ?? null;
    if (p) haptic.tick();
    setPicked(p?.id ?? null);
  };

  return (
    <div className="graph">
      <header className="topbar">
        <button className="icon-btn" onClick={close} aria-label="Close graph">
          <Icon name="back" />
        </button>
        <div className="title-area">
          <div className="title">
            <span className="name">Graph</span>
          </div>
        </div>
        <div className="segmented">
          <button className={!local ? "on" : ""} onClick={() => setLocal(false)}>
            All
          </button>
          <button className={local ? "on" : ""} disabled={!s.open} onClick={() => setLocal(true)}>
            This note
          </button>
        </div>
      </header>
      <canvas
        ref={canvas}
        className="graph-canvas"
        onPointerDown={onDown}
        onPointerMove={onMove}
        onPointerUp={onUp}
        onPointerCancel={(e) => pointers.current.delete(e.pointerId)}
        onWheel={(e) => (view.current.k = Math.max(0.2, Math.min(4, view.current.k * (e.deltaY < 0 ? 1.1 : 0.9))))}
      />
      <div className="graph-hint muted small">{nodes.length} notes · {edges.length} links · pinch to zoom</div>
      {picked && (
        <div className="graph-card">
          <div>
            <div className="name">{leaf(picked)}</div>
            <div className="muted small">{folderOf(picked) || "Top level"}</div>
          </div>
          <button className="primary" onClick={() => s.openNote(picked)}>
            Open
          </button>
        </div>
      )}
    </div>
  );
}
