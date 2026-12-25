"use strict";
// Everything is made here, in the page: no tracker, no outside library.
const $ = (id) => document.getElementById(id);
const all = (selector) => [...document.querySelectorAll(selector)];
const root = document.documentElement;
const store = {
  get(key) { try { return localStorage.getItem(key); } catch { return null; } },
  set(key, value) { try { localStorage.setItem(key, value); } catch { /* private window */ } },
};

// ------------------------------------------------------------------ language
const EN = {
  pageTitle: "OxyVibe: the equalizer for Windows",
  skip: "Skip to content",
  navSee: "Discover", navLearn: "Tutorials", navInstall: "Install", navAsk: "Questions",
  github: "View on GitHub",
  title: "Shape the sound of everything you hear.",
  lead: "OxyVibe is an equalizer for Windows: music, games, movies, calls. Try it here, then install it in two minutes.",
  download: "Install OxyVibe", project: "View the project on GitHub",
  facts: "Windows 11, 12 MB, free, no account and no ads.",
  play: "Play the sound", stop: "Stop the sound", bypass: "Hold: hear the original",
  presets: "Presets", styles: "Style",
  pNeutral: "Neutral", pBass: "Bass", pElectro: "Electro", pVoice: "Voice",
  bass: "Bass", mids: "Mids", treble: "Treble",
  deskNote: "This demo imitates Simple mode in your browser. The loop is made by the page. Start at a moderate volume.",
  seeTitle: "Three styles, the same equalizer",
  seeIntro: "Pick a style: the page changes with it, just like the app.",
  sClub: "Nightclub", sSober: "Sober", sStudio: "Studio",
  shotAlt: "The OxyVibe window", miniAlt: "The OxyVibe mini panel",
  f1t: "Simple or precise", f1: "Three controls to go fast, or up to 20 bands with 5 kinds of filters.",
  f2t: "Presets to share", f2: "11 are included. Make your own, keep your favourites on top and share them in a small file.",
  f3t: "Ready for your headphones", f3: "Import AutoEq corrections, made for thousands of models.",
  f4t: "Always on", f4: "The equalizer keeps working when the window is closed, without showing anything.",
  f5t: "Gentle on the battery", f5: "On battery, animations slow down or stop. The sound does not change.",
  f6t: "Nothing leaves your PC", f6: "No account, no statistics. The internet is only used for updates.",
  miniTitle: "A mini panel to play in peace",
  miniText: "Open it from the icon near the clock. Move it out of the way, and pin it above your game.",
  miniKeys: "Prefer the keyboard? Choose shortcuts to turn the equalizer off or change preset, wherever you are.",
  learnTitle: "Short tutorials", learnIntro: "Five minutes each. Play a song you know well before you start.",
  t1: "Make your first sound", t1a: "On the left, choose a preset close to what you listen to, such as “Rock”.",
  t1b: "Move one control at a time, by 2 or 3 dB.", t1c: "Hold “Hear the original” to compare.",
  t1d: "Click “Save” and give it a name.", t1e: "A double-click sets a control back to zero.",
  t2: "Get more bass without distortion", t2a: "Raise “Bass” to about +5 dB.",
  t2b: "Add a little “Bass boost” for the deepest notes.", t2c: "Leave “Clipping guard” on.",
  t2d: "If the sound gets muddy, switch to Advanced mode and lower the area around 250 Hz a little.",
  t2e: "Small speakers struggle with very low notes: on headphones, the difference is much clearer.",
  t3: "Soften a harsh voice", t3a: "Click “Advanced”, then “Curve”.",
  t3b: "Double-click the curve, around 3 or 4 kHz, to add a point.", t3c: "Lower this point by about 3 dB.",
  t3d: "Move it slowly from left to right, and keep the most pleasant spot.",
  t3e: "If the “s” sounds hiss, look between 5 and 8 kHz instead.",
  t4: "Correct your headphones with AutoEq", t4a: "Look for your headphones in the AutoEq project.",
  t4b: "Download their “ParametricEQ” file.", t4c: "In OxyVibe, click “Import…” and choose this file.",
  t4d: "Keep this base, then add your own taste on top in Simple mode.", t4e: "Open the AutoEq project",
  t5: "Share a preset", t5a: "Click “…” next to your preset, then “Export…”.",
  t5b: "Send the .oxyvibe file to anyone you like.", t5c: "They double-click it: the preset is added to their list.",
  t6: "Use your own wallpaper, even a moving one", t6a: "Open the settings with the gear at the top right.",
  t6b: "Under “OxyVibe wallpaper”, click “Choose a file…”.", t6c: "Pick a picture, a GIF or an MP4 video.",
  t6d: "Adjust “Wallpaper visibility” so that the text stays easy to read.",
  t6e: "On battery, the animation freezes to save energy.",
  installTitle: "Install in three steps",
  i1t: "Download the file", i1: "A single 12 MB file, published on the GitHub page of the project.",
  i2t: "Open it", i2: "Windows may show a warning, because OxyVibe is not signed yet. Click “More info”, then “Run anyway”.",
  i3t: "Choose your outputs", i3: "Choose your language, tick your headphones or speakers, click “Install” and accept the request from Windows.",
  askTitle: "Common questions",
  q1: "Why does Windows show a warning?", a1: "A digital signature costs money, and OxyVibe is free. The code is public: anyone can check what the program does, or build it themselves.",
  q2: "Can I go back?", a2: "Yes. Uninstall OxyVibe from the Windows settings: your original audio settings are put back.",
  q3: "Does it work with games?", a3: "Yes, as with anything that goes through Windows sound. Programs that use ASIO or exclusive mode are not affected.",
  q4: "What about Bluetooth?", a4: "OxyVibe was tested with a wired Realtek output. Bluetooth and HDMI are not tested yet: your feedback on GitHub is welcome.",
  q5: "What about Windows 10?", a5: "It is planned for version 22H2, but it has not been tested yet.",
  foot: "OxyVibe is free software under the GPL-3.0 licence, provided without warranty.",
  code: "Source code", versions: "Versions", report: "Report a problem",
  helpTitle: "Your download is starting", h1: "Open OxyVibe-Installer.exe in your downloads.",
  h2: "If Windows shows a warning: “More info”, then “Run anyway”.", h3: "Choose your audio outputs, then click “Install”.", ok: "Got it",
};
// The French words are the ones of the page itself.
const FR = { pageTitle: document.title, stop: "Arrêter le son", presets: "Préréglages", styles: "Style" };
// French marks stay with their word at the end of a line.
const tie = (s) => s.replace(/(\u00ab) | (?=[\u00bb:;?!])|(?<=\d) (?=k?Hz|dB|Mo)/g, "$1\u00a0");
all("[data-i]").forEach((e) => { FR[e.dataset.i] = tie(e.textContent); });
all("[data-alt]").forEach((e) => { FR[e.dataset.alt] = e.alt; });
let words = FR;

function speak(language) {
  words = language === "fr" ? FR : EN;
  root.lang = language;
  document.title = words.pageTitle;
  all("[data-i]").forEach((e) => { e.textContent = words[e.dataset.i]; });
  all("[data-alt]").forEach((e) => { e.alt = words[e.dataset.alt]; });
  all("[data-label]").forEach((e) => e.setAttribute("aria-label", words[e.dataset.label]));
  $("lang").textContent = language === "fr" ? "EN" : "FR";
  $("lang").setAttribute("aria-label", language === "fr" ? "Switch to English" : "Passer en français");
  if (sound.playing) $("play").textContent = words.stop;
  show();
}

// --------------------------------------------------------------------- style
function dress(style) {
  root.dataset.style = style;
  $("shot").src = `images/${style}.jpg`;
  all("[data-look]").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.look === style)));
  readColors();
  draw();
}

// --------------------------------------------------------------------- sound
// Same shapes as the Simple mode of the app.
const SHAPES = [["lowshelf", 250, 0.75], ["peaking", 1700, 0.5], ["highshelf", 5000, 0.65]];
const RATE = 48000;
const sound = { playing: false, bypass: false, gains: [0, 0, 0], context: null };

/** Two bars of music, computed once. */
async function compose() {
  const beat = 60 / 112;
  const c = new OfflineAudioContext(2, Math.round(beat * 8 * RATE), RATE);
  const out = c.createDynamicsCompressor();
  out.connect(c.destination);
  const voice = (type, freq, at, long, level, filter, pan = 0) => {
    const o = c.createOscillator(), g = c.createGain(), f = c.createBiquadFilter(), p = c.createStereoPanner();
    o.type = type; o.frequency.value = freq; f.frequency.value = filter; p.pan.value = pan;
    g.gain.setValueAtTime(0, at);
    g.gain.linearRampToValueAtTime(level, at + 0.008);
    g.gain.exponentialRampToValueAtTime(0.001, at + long);
    o.connect(f).connect(g).connect(p).connect(out);
    o.start(at); o.stop(at + long);
    return o;
  };
  const noise = c.createBuffer(1, RATE / 2, RATE);
  noise.getChannelData(0).forEach((_, i, d) => { d[i] = Math.random() * 2 - 1; });
  const hit = (at, long, level, type, freq) => {
    const s = c.createBufferSource(), g = c.createGain(), f = c.createBiquadFilter();
    s.buffer = noise; f.type = type; f.frequency.value = freq;
    g.gain.setValueAtTime(level, at);
    g.gain.exponentialRampToValueAtTime(0.001, at + long);
    s.connect(f).connect(g).connect(out);
    s.start(at, 0, long);
  };
  for (let i = 0; i < 8; i++) {
    const at = i * beat;
    const kick = voice("sine", 150, at, 0.32, 0.9, 4000);
    kick.frequency.exponentialRampToValueAtTime(46, at + 0.12);
    if (i % 2) hit(at, 0.18, 0.35, "bandpass", 1900);
    hit(at + beat / 2, 0.06, 0.22, "highpass", 7500);
    hit(at + beat * 0.75, 0.04, 0.1, "highpass", 9000);
    const bass = [55, 55, 65.4, 49][Math.floor(i / 2)];
    voice("sawtooth", bass, at + beat / 2, beat * 0.45, 0.32, 420);
    voice("sawtooth", bass, at + beat * 0.75, beat * 0.22, 0.24, 420);
  }
  [[220, 261.6, 329.6], [196, 261.6, 329.6], [196, 246.9, 293.7], [174.6, 220, 293.7]].forEach((chord, i) => {
    chord.forEach((f, n) => {
      voice("triangle", f * 2, i * beat * 2, beat * 1.9, 0.11, 5000, (n - 1) * 0.6);
      voice("sawtooth", f * 2.004, i * beat * 2 + beat, beat * 0.9, 0.035, 3800, (1 - n) * 0.6);
    });
  });
  return c.startRendering();
}

async function prepare() {
  const c = new AudioContext({ sampleRate: RATE });
  const music = await compose();
  const input = c.createGain();
  sound.filters = SHAPES.map(([type, freq, q]) => {
    const f = c.createBiquadFilter();
    f.type = type; f.frequency.value = freq; f.Q.value = q;
    return f;
  });
  const guard = c.createDynamicsCompressor();
  guard.threshold.value = -4; guard.ratio.value = 20; guard.attack.value = 0.002; guard.knee.value = 3;
  sound.analyser = c.createAnalyser();
  sound.analyser.fftSize = 4096;
  sound.analyser.smoothingTimeConstant = 0.6;
  sound.volume = c.createGain();
  sound.volume.gain.value = 0;
  [input, ...sound.filters, guard, sound.analyser, sound.volume, c.destination].reduce((a, b) => { a.connect(b); return b; });
  const loop = c.createBufferSource();
  loop.buffer = music; loop.loop = true;
  loop.connect(input);
  loop.start();
  sound.context = c;
  applyGains();
}

function applyGains() {
  if (!sound.context) return;
  const now = sound.context.currentTime;
  sound.filters.forEach((f, i) => f.gain.setTargetAtTime(sound.bypass ? 0 : sound.gains[i], now, 0.02));
}

async function toggle() {
  $("play").disabled = true;
  try {
    if (!sound.context) await prepare();
    sound.playing = !sound.playing;
    const now = sound.context.currentTime;
    if (sound.playing) await sound.context.resume();
    sound.volume.gain.setTargetAtTime(sound.playing ? 0.4 : 0, now, 0.04);
    if (!sound.playing) setTimeout(() => { if (!sound.playing) sound.context.suspend(); }, 300);
  } catch {
    sound.playing = false;
  }
  $("play").disabled = false;
  $("play").setAttribute("aria-pressed", String(sound.playing));
  $("play").textContent = sound.playing ? words.stop : words.play;
  if (sound.playing) requestAnimationFrame(tick); else draw();
}

// ------------------------------------------------------------------- picture
const canvas = $("scope"), pen = canvas.getContext("2d");
const calm = matchMedia("(prefers-reduced-motion: reduce)");
let colors = {}, levels = null;

function readColors() {
  const s = getComputedStyle(root);
  for (const k of ["bass", "mids", "treble", "line", "dim"]) colors[k] = s.getPropertyValue(`--${k}`).trim();
}

/** Response of one shape, with the usual audio formulas. */
function gainAt([type, f0, q], gain, freq) {
  if (!gain) return 0;
  const a = 10 ** (gain / 40), w0 = (2 * Math.PI * f0) / RATE, cs = Math.cos(w0);
  // The shelves of browsers have a fixed slope and ignore the width.
  const alpha = type === "peaking" ? Math.sin(w0) / (2 * q) : (Math.sin(w0) / 2) * Math.SQRT2;
  const r = 2 * Math.sqrt(a) * alpha, s = type === "lowshelf" ? 1 : -1;
  const [b, c] = type === "peaking"
    ? [[1 + alpha * a, -2 * cs, 1 - alpha * a], [1 + alpha / a, -2 * cs, 1 - alpha / a]]
    : [
        [a * (a + 1 - s * (a - 1) * cs + r), 2 * s * a * (a - 1 - s * (a + 1) * cs), a * (a + 1 - s * (a - 1) * cs - r)],
        [a + 1 + s * (a - 1) * cs + r, -2 * s * (a - 1 + s * (a + 1) * cs), a + 1 + s * (a - 1) * cs - r],
      ];
  const w = (2 * Math.PI * freq) / RATE;
  const size = (k) => Math.hypot(k[0] + k[1] * Math.cos(w) + k[2] * Math.cos(2 * w), k[1] * Math.sin(w) + k[2] * Math.sin(2 * w));
  return 20 * Math.log10(size(b) / size(c));
}

const BARS = 64;
function listen() {
  const bins = new Float32Array(sound.analyser.frequencyBinCount);
  sound.analyser.getFloatFrequencyData(bins);
  const bin = (f) => (f * sound.analyser.fftSize) / RATE;
  levels = Array.from({ length: BARS }, (_, i) => {
    const from = bin(20 * 1000 ** (i / BARS)), to = Math.max(bin(20 * 1000 ** ((i + 1) / BARS)), from + 1);
    let top = -200;
    for (let k = Math.floor(from); k <= to; k++) top = Math.max(top, bins[k] ?? -200);
    const tilt = (i / BARS - 0.5) * 30;
    return Math.min(1, Math.max(0, (top + tilt + 88) / 72));
  });
}

function draw() {
  const ratio = Math.min(devicePixelRatio || 1, 2);
  const w = canvas.clientWidth, h = canvas.clientHeight;
  if (canvas.width !== Math.round(w * ratio)) { canvas.width = w * ratio; canvas.height = h * ratio; }
  pen.setTransform(ratio, 0, 0, ratio, 0, 0);
  pen.clearRect(0, 0, w, h);
  const x = (f) => (Math.log10(f / 20) / 3) * w, y = (db) => h * (0.46 - db / 40);

  pen.font = '12px "Segoe UI", system-ui, sans-serif';
  pen.strokeStyle = colors.line; pen.fillStyle = colors.dim; pen.lineWidth = 1;
  for (const [f, name] of [[50, "50 Hz"], [200, "200 Hz"], [1000, "1 kHz"], [5000, "5 kHz"], [10000, "10 kHz"]]) {
    if (f === 10000 && w < 520) continue;
    pen.beginPath(); pen.moveTo(x(f), 0); pen.lineTo(x(f), h - 20); pen.stroke();
    pen.textAlign = "center"; pen.fillText(name, x(f), h - 4);
  }
  pen.beginPath(); pen.moveTo(0, y(0)); pen.lineTo(w, y(0)); pen.stroke();

  const paint = pen.createLinearGradient(0, 0, w, 0);
  paint.addColorStop(0, colors.bass); paint.addColorStop(0.5, colors.mids); paint.addColorStop(1, colors.treble);
  const floor = h - 20;
  if (levels && sound.playing) {
    const px = (i) => ((i + 0.5) / BARS) * w, py = (i) => floor - levels[i] * floor * 0.92;
    pen.beginPath(); pen.moveTo(0, floor); pen.lineTo(0, py(0));
    for (let i = 1; i < BARS - 1; i++) pen.quadraticCurveTo(px(i), py(i), (px(i) + px(i + 1)) / 2, (py(i) + py(i + 1)) / 2);
    pen.lineTo(w, py(BARS - 1)); pen.lineTo(w, floor);
    pen.globalAlpha = 0.32; pen.fillStyle = paint; pen.fill(); pen.globalAlpha = 1;
  }
  pen.beginPath();
  for (let i = 0; i <= 200; i++) {
    const f = 20 * 1000 ** (i / 200);
    const db = sound.bypass ? 0 : SHAPES.reduce((sum, s, n) => sum + gainAt(s, sound.gains[n], f), 0);
    pen[i ? "lineTo" : "moveTo"]((i / 200) * w, y(db));
  }
  pen.strokeStyle = paint; pen.lineWidth = 3; pen.lineJoin = "round"; pen.stroke();
}

let last = 0;
function tick(now) {
  if (!sound.playing) return;
  requestAnimationFrame(tick);
  if (document.hidden || now - last < (calm.matches ? 120 : 30)) return;
  last = now;
  listen();
  draw();
  const low = levels.slice(0, 14).reduce((a, b) => a + b, 0) / 14;
  $("essayer").style.setProperty("--force", calm.matches ? 15 : Math.round(low * 75));
}

// ------------------------------------------------------------------ controls
function show() {
  sound.gains.forEach((g, i) => {
    const f = $(`f${i}`), at = ((g + 12) / 24) * 100;
    const number = Math.abs(g).toLocaleString(root.lang);
    const text = `${g > 0 ? "+" : g < 0 ? "−" : ""}${number} dB`;
    f.value = g;
    f.setAttribute("aria-valuetext", text);
    f.style.setProperty("--a", `${Math.min(at, 50)}%`);
    f.style.setProperty("--b", `${Math.max(at, 50)}%`);
    $(`o${i}`).textContent = text;
  });
  const now = sound.gains.join();
  all("[data-set]").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.set === now)));
  applyGains();
  if (!sound.playing) draw();
}

all("[data-set]").forEach((b) => b.addEventListener("click", () => { sound.gains = b.dataset.set.split(",").map(Number); show(); }));
[0, 1, 2].forEach((i) => {
  $(`f${i}`).addEventListener("input", (e) => { sound.gains[i] = Number(e.target.value); show(); });
  $(`f${i}`).addEventListener("dblclick", () => { sound.gains[i] = 0; show(); });
});
$("play").addEventListener("click", toggle);

const hold = (on) => { if (sound.bypass !== on) { sound.bypass = on; applyGains(); draw(); } };
$("bypass").addEventListener("pointerdown", (e) => { e.target.setPointerCapture(e.pointerId); hold(true); });
["pointerup", "pointercancel", "blur"].forEach((n) => $("bypass").addEventListener(n, () => hold(false)));
$("bypass").addEventListener("keydown", (e) => { if (e.key === " " || e.key === "Enter") { e.preventDefault(); hold(true); } });
$("bypass").addEventListener("keyup", () => hold(false));

all("[data-look]").forEach((b) => b.addEventListener("click", () => dress(b.dataset.look)));
$("lang").addEventListener("click", () => {
  const next = root.lang === "fr" ? "en" : "fr";
  store.set("language", next);
  speak(next);
});
// The download goes on by itself; this explains what comes next.
all('a[href$=".exe"]').forEach((a) => a.addEventListener("click", () => $("help").showModal()));
new ResizeObserver(draw).observe(canvas);

readColors();
speak(store.get("language") ?? (navigator.language.startsWith("fr") ? "fr" : "en"));
