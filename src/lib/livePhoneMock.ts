// A made-up iPhone for the plain browser (live.html without Tauri), in the same shape as
// lib/livePhone. It draws a home screen and one app with a long list on the canvas, so a click, a
// drag, the wheel and typing visibly do something. Dev only: never part of a build.
//
//   http://localhost:1420/live.html                 the note before the first use, then it starts
//   http://localhost:1420/live.html?told            starts at once
//   http://localhost:1420/live.html?state=locked    a moment of picture, then that state: starting,
//                                                   locked, faceId, unreachable, notPaired, noTools,
//                                                   lost, busy, inUse, noVideo, noPicture, hidden, paused
//   http://localhost:1420/live.html?turned          the phone lies on its side (&turn: it turns 4 s in)
//   http://localhost:1420/live.html?se              a phone with a Home button: square corners
//   http://localhost:1420/live.html?app             opens in the list, to scroll and type
import { ref } from "vue";
import type { LiveButton, LivePhone, LiveState } from "./livePhone";

const APPS = ["Pantry", "Trails", "Ledger", "Radio", "Parcel", "Tides", "Sketch", "Almanac", "Lantern", "Harbor", "Quill", "Orchard"];
const DOCK = ["Calls", "Mail", "Web", "Songs"];
const TONES = ["#c23a25", "#2f7d3a", "#93650f", "#1f6f78", "#7c3f6b", "#6b4842"];
const ROWS = (
  "Oat milk,Sourdough,Lemons,Butter,Brown rice,Black beans,Olive oil,Garlic,Yellow onions,Spinach,Eggs,Greek yogurt,Honey,Coffee beans," +
  "Dark chocolate,Sea salt,Peppercorns,Tomatoes,Basil,Parmesan,Spaghetti,Chickpeas,Tahini,Cumin,Limes,Cilantro,Tortillas,Avocados,Red cabbage," +
  "Carrots,Ginger,Soy sauce,Rice noodles,Peanuts,Scallions,Maple syrup,Rolled oats,Blueberries,Walnuts,Cinnamon"
).split(",");
const FONT = '"Segoe UI Variable", "Segoe UI", Inter, sans-serif';
const ROW = 52;
const LIST_TOP = 168;

export function mockLivePhone(search = location.search): LivePhone {
  const params = new URLSearchParams(search);
  const wanted = params.get("state") as LiveState | null;
  const portrait = params.has("se") ? { width: 375, height: 667 } : { width: 393, height: 852 };
  const flip = (s: { width: number; height: number }) => ({ width: s.height, height: s.width });
  const state = ref<LiveState>("off");
  const size = ref(params.has("turned") ? flip(portrait) : portrait);

  let canvas: HTMLCanvasElement | null = null;
  let frame = 0;
  const timers: number[] = [];
  const later = (fn: () => void, ms: number) => timers.push(window.setTimeout(fn, ms));

  // What's on the made-up phone.
  let app: string | null = params.has("app") ? APPS[0] : null;
  let switcher = false;
  let spotlight = false;
  let scroll = 0;
  let glide = 0;
  let query = "";
  const ticked = new Set<string>();
  let volume = 0.5;
  let volumeUntil = 0;
  let held = "";
  let finger: { x: number; y: number; x0: number; y0: number; at: number; scroll0: number; moved: boolean; lastY: number; lastAt: number } | null = null;

  const rows = () => ROWS.filter((r) => r.toLowerCase().includes(query.trim().toLowerCase()));
  const found = () => [...APPS, ...DOCK].filter((a) => a.toLowerCase().startsWith(query.trim().toLowerCase())).slice(0, 5);
  const maxScroll = () => Math.max(0, rows().length * ROW + 40 - (size.value.height - LIST_TOP));
  const clampScroll = () => (scroll = Math.min(maxScroll(), Math.max(0, scroll)));

  /** Where each home screen icon is, in points. */
  function icons() {
    const { width: w, height: h } = size.value;
    const cols = w > h ? 6 : 4;
    const side = Math.min(w, h) * 0.155;
    const gap = (w - cols * side) / (cols + 1);
    const top = w > h ? 44 : 96;
    const grid = APPS.map((name, i) => ({ name, x: gap + (i % cols) * (side + gap), y: top + Math.floor(i / cols) * (side + 34), side, tone: TONES[i % TONES.length] }));
    const dockGap = (w - 32 - DOCK.length * side) / (DOCK.length + 1);
    const dock = DOCK.map((name, i) => ({ name, x: 16 + dockGap + i * (side + dockGap), y: h - side - 40, side, tone: TONES[(i + 3) % TONES.length] }));
    return { grid, dock, side };
  }

  function draw() {
    frame = 0;
    const c = canvas;
    if (!c || state.value === "off" || state.value === "starting") return;
    const { width: w, height: h } = size.value;
    const dpr = Math.max(2, window.devicePixelRatio || 1);
    if (c.width !== w * dpr || c.height !== h * dpr) {
      c.width = w * dpr;
      c.height = h * dpr;
    }
    const g = c.getContext("2d")!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.textBaseline = "middle";
    const text = (s: string, x: number, y: number, px: number, color: string, weight = 500, align: CanvasTextAlign = "left") => {
      g.font = `${weight} ${px}px ${FONT}`;
      g.fillStyle = color;
      g.textAlign = align;
      g.fillText(s, x, y);
    };
    const box = (x: number, y: number, bw: number, bh: number, r: number, color: string) => {
      g.fillStyle = color;
      g.beginPath();
      g.roundRect(x, y, bw, bh, r);
      g.fill();
    };
    const now = performance.now();

    if (app && !switcher) {
      // One app: a title, a search box that takes what's typed, and a list to scroll and tick.
      g.fillStyle = "#fffaf0";
      g.fillRect(0, 0, w, h);
      if (glide) {
        scroll += glide;
        glide *= 0.94;
        if (Math.abs(glide) < 0.3 || scroll <= 0 || scroll >= maxScroll()) glide = 0;
      }
      clampScroll();
      const list = rows();
      g.save();
      g.beginPath();
      g.rect(0, LIST_TOP, w, h - LIST_TOP);
      g.clip();
      list.forEach((r, i) => {
        const y = LIST_TOP + i * ROW - scroll;
        if (y < LIST_TOP - ROW || y > h) return;
        const on = ticked.has(r);
        g.strokeStyle = on ? "#3f9a4b" : "#b8a598";
        g.lineWidth = 1.5;
        g.beginPath();
        g.arc(34, y + ROW / 2, 10, 0, Math.PI * 2);
        if (on) {
          g.fillStyle = "#3f9a4b";
          g.fill();
        }
        g.stroke();
        text(r, 58, y + ROW / 2, 16, on ? "#6f5b55" : "#2b1614", 400);
        g.fillStyle = "#e9dfcf";
        g.fillRect(58, y + ROW - 1, w - 58, 1);
      });
      if (!list.length) text(`Nothing called "${query.trim()}"`, w / 2, LIST_TOP + 60, 15, "#6f5b55", 400, "center");
      g.restore();
      text("Home", 30, 66, 16, "#c23520", 500);
      text("\u2039", 16, 64, 26, "#c23520", 400);
      text(app, 20, 108, 30, "#2b1614", 600);
      box(16, 132, w - 32, 30, 10, "#f2e9db");
      text(query || "Search", 28, 147, 15, query ? "#2b1614" : "#6f5b55", 400);
      if (query) {
        g.font = `400 15px ${FONT}`;
        g.fillStyle = "#c23520";
        g.fillRect(29 + g.measureText(query).width, 138, 1.5, 18);
      }
      if (maxScroll() > 0) box(w - 5, LIST_TOP + ((h - LIST_TOP - 60) * scroll) / maxScroll(), 3, 44, 2, "rgb(43 22 20 / 0.35)");
    } else {
      // Home: a warm wallpaper, twelve apps, a dock. Typing goes into the search pill.
      const sky = g.createLinearGradient(0, 0, 0, h);
      sky.addColorStop(0, "#f7c9a3");
      sky.addColorStop(0.55, "#ef8f6b");
      sky.addColorStop(1, "#8a3f4d");
      g.fillStyle = sky;
      g.fillRect(0, 0, w, h);
      g.fillStyle = "rgb(255 244 223 / 0.35)";
      g.beginPath();
      g.arc(w * 0.72, h * 0.42, Math.min(w, h) * 0.34, 0, Math.PI * 2);
      g.fill();
      const { grid, dock, side } = icons();
      box(16, h - side - 56, w - 32, side + 32, 30, "rgb(255 244 223 / 0.3)");
      for (const i of [...grid, ...dock]) {
        const pressed = finger && !finger.moved && hit(finger.x, finger.y)?.name === i.name;
        const grow = held === i.name ? 5 : 0;
        box(i.x - grow, i.y - grow, i.side + grow * 2, i.side + grow * 2, i.side * 0.24, i.tone);
        if (pressed) box(i.x, i.y, i.side, i.side, i.side * 0.24, "rgb(0 0 0 / 0.3)");
        text(i.name[0], i.x + i.side / 2, i.y + i.side / 2 + 1, i.side * 0.46, "#fff4df", 600, "center");
        if (grid.includes(i)) text(i.name, i.x + i.side / 2, i.y + i.side + 13, 12, "#fff4df", 500, "center");
      }
      if (held) {
        box(w / 2 - 110, h * 0.56, 220, 44, 14, "rgb(43 22 20 / 0.9)");
        text(`Holding ${held}`, w / 2, h * 0.56 + 22, 15, "#fff4df", 500, "center");
      }
      if (w <= h) {
        box(w / 2 - 70, h - side - 104, 140, 30, 15, "rgb(255 244 223 / 0.3)");
        text(query || "Search", w / 2, h - side - 89, 14, "#fff4df", 500, "center");
      }
      if (spotlight) {
        g.fillStyle = "rgb(26 19 18 / 0.72)";
        g.fillRect(0, 0, w, h);
        box(16, 84, w - 32, 40, 14, "#fffaf0");
        text(query || "Search your iPhone", 32, 105, 16, query ? "#2b1614" : "#6f5b55", 400);
        found().forEach((a, i) => text(a, 32, 156 + i * 40, 17, "#fff4df", i ? 400 : 600));
      }
      if (switcher) {
        g.fillStyle = "rgb(26 19 18 / 0.72)";
        g.fillRect(0, 0, w, h);
        const cw = w * 0.62;
        const ch = h * 0.62;
        box((w - cw) / 2, (h - ch) / 2, cw, ch, 28, "#fffaf0");
        text(app ?? APPS[0], w / 2, (h - ch) / 2 - 22, 15, "#fff4df", 500, "center");
        text("Click the card to open it", w / 2, h / 2, 14, "#6f5b55", 400, "center");
      }
    }

    // The top of every screen: the time, a battery, and the island on phones that have one.
    const ink = app && !switcher ? "#2b1614" : "#fff4df";
    const time = new Date().toLocaleTimeString([], { hour: "numeric", minute: "2-digit" }).replace(/\s?[AP]M/i, "");
    if (w <= h) {
      text(time, portrait.height > 700 ? 52 : 28, portrait.height > 700 ? 32 : 14, 15, ink, 600, "center");
      box(w - 52, portrait.height > 700 ? 26 : 8, 24, 12, 4, ink);
      if (portrait.height > 700) box(w / 2 - 60, 12, 120, 36, 18, "#000");
    }
    box(w / 2 - 68, h - 13, 136, 5, 3, ink);
    if (now < volumeUntil) {
      box(18, h * 0.24, 8, 150, 4, "rgb(43 22 20 / 0.55)");
      box(18, h * 0.24 + 150 * (1 - volume), 8, 150 * volume, 4, "#fff4df");
    }
    if (glide || now < volumeUntil) paint();
  }
  const paint = () => (frame ||= requestAnimationFrame(draw));

  /** Which home screen icon is under a point (0 to 1). */
  function hit(x: number, y: number) {
    const { width: w, height: h } = size.value;
    const { grid, dock } = icons();
    return [...grid, ...dock].find((i) => x * w >= i.x && x * w <= i.x + i.side && y * h >= i.y && y * h <= i.y + i.side);
  }
  const home = () => {
    app = null;
    switcher = spotlight = false;
    query = "";
    scroll = glide = 0;
  };
  function tap(x: number, y: number) {
    const { width: w, height: h } = size.value;
    if (spotlight) {
      const a = found()[Math.floor((y * h - 136) / 40)];
      home();
      if (a) app = a;
    } else if (switcher) {
      switcher = false;
      app ??= APPS[0];
    } else if (y * h > h - 26) home();
    else if (!app) {
      const icon = hit(x, y);
      if (icon) app = icon.name;
    } else if (y * h < 84 && x * w < 110) home();
    else if (y * h > LIST_TOP) {
      const r = rows()[Math.floor((y * h - LIST_TOP + scroll) / ROW)];
      if (r) ticked.has(r) ? ticked.delete(r) : ticked.add(r);
    }
  }

  const live = () => state.value === "live";
  return {
    state,
    size,
    start(c) {
      canvas = c;
      state.value = "starting";
      const first = wanted === "starting" || wanted === "unreachable" || wanted === "notPaired" || wanted === "noTools" || wanted === "busy" || wanted === "inUse" || wanted === "noVideo";
      // Asked to go on from a state it was left in: the picture comes back.
      const again = timers.length > 0;
      if (first && !again) return void (wanted !== "starting" && later(() => (state.value = wanted), 900));
      later(() => {
        state.value = "live";
        paint();
        if (wanted && !first && !again) later(() => (state.value = wanted), 700);
        if (params.has("turn") && !again) later(() => ((size.value = flip(size.value)), paint()), 4000);
      }, 700);
    },
    stop() {
      timers.forEach((t) => window.clearTimeout(t));
      cancelAnimationFrame(frame);
      frame = 0;
      state.value = "off";
    },
    pointer(kind, x, y) {
      if (!live()) return;
      const now = performance.now();
      if (kind === "down") {
        held = "";
        glide = 0;
        finger = { x, y, x0: x, y0: y, at: now, scroll0: scroll, moved: false, lastY: y, lastAt: now };
      } else if (finger && kind === "move") {
        const h = size.value.height;
        if (Math.hypot(x - finger.x0, y - finger.y0) * h > 8) finger.moved = true;
        if (app && finger.moved) {
          scroll = finger.scroll0 - (y - finger.y0) * h;
          glide = (-(y - finger.lastY) * h * 16) / Math.max(8, now - finger.lastAt);
        }
        Object.assign(finger, { x, y, lastY: y, lastAt: now });
      } else if (finger) {
        const f = finger;
        finger = null;
        if (kind === "up") {
          // A finger in from the left edge goes back; one up from the bottom bar goes home.
          if ((f.x0 < 0.05 && x - f.x0 > 0.25) || (f.y0 > 0.95 && f.y0 - y > 0.15)) home();
          else if (!f.moved && now - f.at > 500) held = hit(x, y)?.name ?? "";
          else if (!f.moved) tap(x, y);
        }
        if (!app) glide = 0;
      }
      paint();
    },
    wheel(dx, dy) {
      if (!live()) return;
      scroll += dy || dx;
      paint();
    },
    key(e) {
      if (!live()) return false;
      if (e.type !== "keydown") return true;
      if (e.altKey && e.key === "ArrowLeft") home();
      else if (e.key === "Backspace") query = query.slice(0, -1);
      else if (spotlight && (e.key === "Escape" || e.key === "Enter")) {
        const a = e.key === "Enter" ? found()[0] : null;
        home();
        if (a) app = a;
      } else if (e.key === "Escape") query = "";
      else if (e.key === "ArrowDown" || e.key === "ArrowUp") scroll += e.key === "ArrowDown" ? ROW : -ROW;
      else if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) query += e.key;
      scroll = e.key.length === 1 || e.key === "Backspace" ? 0 : scroll;
      paint();
      return true;
    },
    text(s) {
      if (!live()) return;
      query += s.replace(/\s+/g, " ");
      paint();
    },
    press(b: LiveButton) {
      if (!live()) return;
      if (b === "home") home();
      else if (b === "switcher") switcher = !switcher;
      else if (b === "spotlight") {
        const open = !spotlight;
        home();
        spotlight = open;
      } else if (b === "lock") state.value = "locked";
      else {
        volume = Math.min(1, Math.max(0, volume + (b === "volumeUp" ? 0.1 : -0.1)));
        volumeUntil = performance.now() + 1500;
      }
      paint();
    },
    showAnyway() {
      if (state.value === "hidden") state.value = "live";
      paint();
    },
  };
}
