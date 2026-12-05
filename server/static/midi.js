'use strict';
/* Pré-écoute MIDI : instruments synthétisés ou one-shots de la bibliothèque, et petit piano roll. */

const isScore = (s) => s.family === 'midi' && ['mid', 'midi', 'rmi', 'kar'].includes(s.ext);

const INSTRUMENTS = [
  ['piano', 'Piano'], ['epiano', 'Piano électrique'], ['bass', 'Basse'], ['sub808', '808'], ['lead', 'Lead'], ['pluck', 'Pluck'],
  ['pad', 'Pad'], ['strings', 'Cordes'], ['brass', 'Cuivres'], ['guitar', 'Guitare'], ['bell', 'Cloches'], ['synth', 'Synthé'],
  ['kit', 'Batterie · mes one-shots'], ['drums', 'Batterie · synthé'],
];
const DRUM_KINDS = ['kick', 'snare', 'clap', 'hat', 'cymbal', 'tom', 'perc'];
const BY_CATEGORY = {
  808: 'sub808', bass: 'bass', lead: 'lead', pad: 'pad', ambience: 'pad', pluck: 'pluck', arp: 'pluck', chord: 'piano', keys: 'piano',
  melody: 'piano', guitar: 'guitar', strings: 'strings', brass: 'brass', synth: 'synth', fx: 'synth', vocal: 'pad',
  drums: 'kit', ...Object.fromEntries(DRUM_KINDS.map((k) => [k, 'kit'])),
};
// Catégorie de la bibliothèque dont les one-shots peuvent remplacer chaque instrument.
const SAMPLE_CATEGORY = {
  piano: 'keys', epiano: 'keys', bass: 'bass', sub808: '808', lead: 'lead', pluck: 'pluck', pad: 'pad', strings: 'strings',
  brass: 'brass', guitar: 'guitar', synth: 'synth',
};
// Les basses écrites trop haut sont redescendues par octaves jusqu'à leur registre.
const CEILING = { bass: 52, sub808: 45 };
const GM_DRUMS = {
  35: 'kick', 36: 'kick', 37: 'snare', 38: 'snare', 39: 'clap', 40: 'snare', 41: 'tom', 42: 'hat', 43: 'tom', 44: 'hat', 45: 'tom',
  46: 'openhat', 47: 'tom', 48: 'tom', 49: 'cymbal', 50: 'tom', 51: 'cymbal', 52: 'cymbal', 53: 'cymbal', 55: 'cymbal', 57: 'cymbal', 59: 'cymbal',
};
// Familles d'instruments General MIDI, par tranches de numéros de programme.
const GM_PROGRAMS = [[4, 'piano'], [8, 'epiano'], [16, 'bell'], [24, 'pad'], [32, 'guitar'], [40, 'bass'], [56, 'strings'], [80, 'brass'], [88, 'lead'], [96, 'pad'], [104, 'synth'], [112, 'guitar'], [120, 'bell'], [128, 'synth']];
const BLACK_KEYS = [1, 3, 6, 8, 10];
const LOOKAHEAD = 1.2; // large : les minuteries ralentissent quand la fenêtre est masquée
const frequency = (key) => 440 * 2 ** ((key - 69) / 12);

/* ---------- son ---------- */
let ctx = null, master, reverb, noise;

function audioContext() {
  if (ctx) return ctx;
  ctx = new AudioContext();
  const limiter = ctx.createDynamicsCompressor();
  limiter.threshold.value = -12;
  limiter.connect(ctx.destination);
  master = ctx.createGain();
  master.connect(limiter);
  // Petite salle : bruit qui s'éteint, différent à gauche et à droite.
  const room = ctx.createBuffer(2, ctx.sampleRate * 1.6, ctx.sampleRate);
  for (let c = 0; c < 2; c++) {
    const d = room.getChannelData(c);
    for (let i = 0; i < d.length; i++) d[i] = (Math.random() * 2 - 1) * (1 - i / d.length) ** 3;
  }
  reverb = ctx.createConvolver();
  reverb.buffer = room;
  reverb.connect(master);
  noise = ctx.createBuffer(1, ctx.sampleRate * 2, ctx.sampleRate);
  const n = noise.getChannelData(0);
  for (let i = 0; i < n.length; i++) n[i] = Math.random() * 2 - 1;
  return ctx;
}

function envelope(when, length, peak, attack, decay, sustain, release) {
  const g = ctx.createGain();
  g.gain.setValueAtTime(0, when);
  g.gain.linearRampToValueAtTime(peak, when + attack);
  g.gain.setTargetAtTime(peak * sustain, when + attack, decay / 3);
  g.gain.setTargetAtTime(0, when + Math.max(attack, length), release / 4);
  return g;
}
function filter(type, from, to, when, time, q = 1) {
  const f = ctx.createBiquadFilter();
  f.type = type;
  f.Q.value = q;
  f.frequency.setValueAtTime(Math.min(from, 18000), when);
  if (to !== from) f.frequency.setTargetAtTime(Math.min(to, 18000), when, time);
  return f;
}
function oscillator(type, freq, detune, when, end, target) {
  const o = ctx.createOscillator();
  o.type = type;
  o.frequency.value = freq;
  o.detune.value = detune;
  o.connect(target);
  o.start(when);
  o.stop(end);
  return o;
}
function vibrato(oscillators, when, end, cents) {
  const lfo = ctx.createOscillator(), depth = ctx.createGain();
  lfo.frequency.value = 5.4;
  depth.gain.setValueAtTime(0, when);
  depth.gain.linearRampToValueAtTime(cents, when + 0.45);
  lfo.connect(depth);
  oscillators.forEach((o) => depth.connect(o.detune));
  lfo.start(when);
  lfo.stop(end);
}

// Synthés tenus : oscillateurs, filtre et enveloppe.
const SYNTHS = {
  bass: { waves: [['sawtooth', 1, -4], ['square', 1, 4], ['sine', 0.5, 0]], cut: (f) => [f * 12, f * 3, 0.07, 5], env: [0.004, 0.25, 0.75, 0.12], level: 0.3 },
  lead: { waves: [['sawtooth', 1, -9], ['sawtooth', 1, 9], ['square', 2, 0]], cut: () => [7000, 4500, 0.2, 1], env: [0.012, 0.2, 0.8, 0.18], level: 0.13, vibrato: 12, wet: 0.2 },
  pluck: { waves: [['sawtooth', 1, -6], ['square', 1, 6]], cut: (f) => [8000, f * 1.4, 0.06, 4], env: [0.002, 0.35, 0.04, 0.14], level: 0.25, wet: 0.22 },
  pad: { waves: [['sawtooth', 1, -16], ['sawtooth', 1, -5], ['sawtooth', 1, 6], ['sawtooth', 1, 15], ['sine', 0.5, 0]], cut: () => [700, 2200, 0.6, 0.7], env: [0.35, 0.6, 0.9, 0.8], level: 0.075, wet: 0.45 },
  strings: { waves: [['sawtooth', 1, -10], ['sawtooth', 1, 1], ['sawtooth', 1, 11]], cut: () => [1800, 4200, 0.25, 0.5], env: [0.16, 0.5, 0.9, 0.4], level: 0.1, vibrato: 14, wet: 0.35 },
  brass: { waves: [['sawtooth', 1, -6], ['sawtooth', 1, 6]], cut: (f) => [f * 1.5, Math.max(1800, f * 6), 0.05, 1.5], env: [0.045, 0.3, 0.82, 0.14], level: 0.16, vibrato: 8, wet: 0.2 },
  synth: { waves: [['sawtooth', 1, -22], ['sawtooth', 1, -11], ['sawtooth', 1, 0], ['sawtooth', 1, 11], ['sawtooth', 1, 22], ['square', 0.5, 0]], cut: () => [7500, 2800, 0.25, 1], env: [0.008, 0.35, 0.7, 0.22], level: 0.065, wet: 0.2 },
};

function send(node, bus, wet) {
  node.connect(bus.dry);
  if (!wet) return;
  const g = ctx.createGain();
  g.gain.value = wet;
  node.connect(g).connect(bus.wet);
}

function playSynth(name, key, velocity, when, length, bus) {
  const s = SYNTHS[name], f = frequency(key), end = when + length + s.env[3] + 0.2;
  const amp = envelope(when, length, s.level * velocity, ...s.env);
  const [from, to, time, q] = s.cut(f);
  const low = filter('lowpass', from, to, when, time, q);
  const list = s.waves.map(([type, ratio, detune]) => oscillator(type, f * ratio, detune, when, end, low));
  if (s.vibrato) vibrato(list, when, end, s.vibrato);
  low.connect(amp);
  send(amp, bus, s.wet);
}

const saturation = Float32Array.from({ length: 1024 }, (_, i) => Math.tanh((i / 511.5 - 1) * 2.6));
function play808(key, velocity, when, length, bus) {
  const f = frequency(key), end = when + length + 0.4;
  const drive = ctx.createWaveShaper();
  drive.curve = saturation;
  const o = oscillator('sine', f * 3.2, 0, when, end, drive);
  o.frequency.setValueAtTime(f * 3.2, when);
  o.frequency.exponentialRampToValueAtTime(f, when + 0.045);
  const amp = envelope(when, length, 0.42 * velocity, 0.003, 1.8, 0.35, 0.18);
  drive.connect(amp);
  send(amp, bus, 0);
}

// Instruments à son décroissant : calculés une fois par note, puis rejoués.
const rendered = new Map();
function damped(data, rate, freq, amp, decay) {
  const w = (2 * Math.PI * freq) / rate, r = Math.exp(-decay / rate), a = 2 * r * Math.cos(w), b = r * r;
  let y1 = amp * r * Math.sin(w), y2 = 0;
  for (let i = 1; i < data.length; i++) {
    data[i] += y1;
    [y1, y2] = [a * y1 - b * y2, y1];
  }
}
const RENDER = {
  piano(data, rate, f, key) {
    const brightness = 1 + Math.max(0, key - 60) / 40;
    for (let k = 1; k <= 11; k++) {
      // Cordes réelles : les partiels sont un peu plus hauts que les multiples exacts.
      const partial = f * k * Math.sqrt(1 + 0.0004 * k * k);
      if (partial > rate / 2.2) break;
      const amp = (k === 1 ? 1 : 0.8 / k ** 1.35), decay = (0.7 + 0.5 * k) * brightness;
      damped(data, rate, partial * 1.0004, amp * 0.5, decay);
      damped(data, rate, partial * 0.9996, amp * 0.5, decay * 1.25);
    }
    for (let i = 0; i < rate * 0.03; i++) data[i] += (Math.random() * 2 - 1) * 0.25 * Math.exp((-i / rate) * 190);
  },
  epiano(data, rate, f) {
    for (let i = 0; i < data.length; i++) {
      const t = i / rate, w = 2 * Math.PI * f * t;
      data[i] = Math.sin(w + 1.6 * Math.exp(-3 * t) * Math.sin(w)) * Math.exp(-1.5 * t) + 0.18 * Math.sin(w * 14) * Math.exp(-32 * t);
    }
  },
  bell(data, rate, f) {
    for (let i = 0; i < data.length; i++) {
      const t = i / rate, w = 2 * Math.PI * f * t;
      data[i] = Math.sin(w + 3.2 * Math.exp(-2.2 * t) * Math.sin(w * 3.5)) * Math.exp(-1.9 * t);
    }
  },
  guitar(data, rate, f) {
    // Corde pincée (Karplus-Strong).
    const size = Math.max(2, Math.round(rate / f - 0.5));
    const string = Float32Array.from({ length: size }, () => Math.random() * 2 - 1);
    for (let i = 1; i < size; i++) string[i] = (string[i] + string[i - 1]) / 2;
    for (let i = 0, p = 0; i < data.length; i++, p = (p + 1) % size) {
      data[i] = string[p] * 1.4;
      string[p] = (string[p] + string[(p + 1) % size]) * 0.4985;
    }
    return f / (rate / (size + 0.5));
  },
};
const LEVEL = { piano: 0.34, epiano: 0.3, bell: 0.2, guitar: 0.36 };

function renderNote(name, key) {
  const id = `${name}:${key}`;
  let note = rendered.get(id);
  if (!note) {
    const rate = 32000, buffer = ctx.createBuffer(1, rate * 3.5, rate), data = buffer.getChannelData(0);
    const tune = RENDER[name](data, rate, frequency(key), key) || 1;
    for (let i = 0; i < 90; i++) data[i] *= i / 90;
    for (let i = 0; i < 3200; i++) data[data.length - 1 - i] *= i / 3200;
    rendered.set(id, (note = { buffer, tune }));
  }
  return note;
}

function playBuffer(buffer, speed, level, when, length, bus, wet) {
  const source = ctx.createBufferSource(), amp = ctx.createGain();
  source.buffer = buffer;
  source.playbackRate.value = speed;
  amp.gain.setValueAtTime(level, when);
  source.connect(amp);
  send(amp, bus, wet);
  source.start(when);
  if (length != null) {
    amp.gain.setTargetAtTime(0, when + length, 0.07);
    source.stop(when + length + 0.5);
  }
}

function playDrum(kind, key, velocity, when, bus) {
  const burst = (type, freq, at, decay, level) => {
    const source = ctx.createBufferSource(), f = filter(type, freq, freq, at, 1), amp = ctx.createGain();
    source.buffer = noise;
    amp.gain.setValueAtTime(level * velocity, at);
    amp.gain.exponentialRampToValueAtTime(0.001, at + decay);
    source.connect(f).connect(amp);
    send(amp, bus, 0.08);
    source.start(at, Math.random());
    source.stop(at + decay);
  };
  const tone = (type, from, to, decay, level) => {
    const amp = ctx.createGain();
    amp.gain.setValueAtTime(level * velocity, when);
    amp.gain.exponentialRampToValueAtTime(0.001, when + decay);
    const o = oscillator(type, from, 0, when, when + decay, amp);
    o.frequency.setValueAtTime(from, when);
    o.frequency.exponentialRampToValueAtTime(to, when + Math.min(decay, 0.12));
    send(amp, bus, 0);
  };
  if (kind === 'kick') { tone('sine', 160, 46, 0.42, 0.9); burst('lowpass', 3000, when, 0.015, 0.35); }
  else if (kind === 'snare') { tone('triangle', 230, 170, 0.13, 0.35); burst('highpass', 1300, when, 0.2, 0.45); }
  else if (kind === 'clap') [0, 0.012, 0.026].forEach((d, i) => burst('bandpass', 1400, when + d, i === 2 ? 0.22 : 0.02, 0.7));
  else if (kind === 'hat') burst('highpass', 7500, when, 0.055, 0.3);
  else if (kind === 'openhat') burst('highpass', 7000, when, 0.36, 0.25);
  else if (kind === 'cymbal') burst('highpass', 4800, when, 1.4, 0.25);
  else if (kind === 'tom') { const f = 70 + (key - 41) * 12; tone('sine', Math.max(90, f * 1.8), Math.max(60, f), 0.34, 0.55); }
  else { tone('triangle', 520, 340, 0.09, 0.3); burst('bandpass', 3200, when, 0.07, 0.25); }
}

/* ---------- one-shots de la bibliothèque ---------- */
const decoded = new Map(), lists = new Map();

function oneShots(category) {
  if (!lists.has(category)) {
    const query = new URLSearchParams({ family: 'audio', category, dur_max: 8, limit: 60, sort: 'name' });
    lists.set(category, api(`/api/samples?${query}`).then((r) => r.items.filter((s) => s.kind !== 'loop')).catch(() => []));
  }
  return lists.get(category);
}

/** Télécharge et décode un son ; si le navigateur le refuse, demande au serveur une version convertie. */
function readSound(context, address, options) {
  const read = (from) => fetch(from, options)
    .then((r) => { if (!r.ok) throw new Error('Sample illisible'); return r.arrayBuffer(); })
    .then((data) => context.decodeAudioData(data));
  return read(address).catch((e) => {
    if (e.name !== 'EncodingError') throw e;
    return read(`${address}&repair=1`);
  });
}

function loadSample(id) {
  if (!decoded.has(id)) {
    decoded.set(id, readSound(audioContext(), `/api/samples/${id}/audio?preview=1`)
      .catch((e) => { decoded.delete(id); throw e; }));
  }
  return decoded.get(id);
}

/** Hauteur d'un one-shot par autocorrélation ; null si le son n'a pas de note nette. */
function detectPitch(buffer) {
  const d = buffer.getChannelData(0), rate = buffer.sampleRate;
  let peak = 0;
  for (const v of d) peak = Math.max(peak, Math.abs(v));
  const start = Math.max(0, d.findIndex((v) => Math.abs(v) > peak * 0.3)) + Math.floor(rate * 0.04);
  const longest = Math.floor(rate / 28), shortest = Math.floor(rate / 1200);
  const size = Math.min(4096, d.length - start - longest);
  if (size < 1024 || !peak) return null;
  const score = new Float32Array(longest + 1);
  for (let lag = shortest; lag <= longest; lag++) {
    let product = 0, energy = 0;
    for (let i = start; i < start + size; i++) {
      product += d[i] * d[i + lag];
      energy += d[i] * d[i] + d[i + lag] * d[i + lag];
    }
    score[lag] = energy ? (2 * product) / energy : 0;
  }
  let lag = shortest;
  while (lag < longest && score[lag] > 0) lag++;
  const peaks = [];
  for (lag += 1; lag < longest; lag++) if (score[lag] >= score[lag - 1] && score[lag] > score[lag + 1]) peaks.push(lag);
  const best = Math.max(0, ...peaks.map((p) => score[p]));
  if (best < 0.45) return null;
  const p = peaks.find((x) => score[x] >= best * 0.9);
  const shift = (score[p - 1] - score[p + 1]) / (2 * (score[p - 1] - 2 * score[p] + score[p + 1]) || 1);
  return 69 + 12 * Math.log2(rate / (p + shift) / 440);
}

/** Note d'origine : la hauteur mesurée, calée sur la tonalité connue quand elles concordent. */
function rootOf(sample, buffer) {
  const measured = detectPitch(buffer);
  const pc = sample.key ? NOTES.indexOf(sample.key.split(' ')[0]) : -1;
  if (measured == null) return 60 + Math.max(0, pc);
  if (pc < 0) return Math.round(measured);
  const near = pc + 12 * Math.round((measured - pc) / 12);
  return Math.abs(near - measured) <= 1.5 ? near : Math.round(measured);
}

async function kitPiece(kind) {
  const list = await oneShots(kind === 'openhat' ? 'hat' : kind);
  const open = (s) => /open/i.test(s.name);
  const sample = kind === 'openhat' ? list.find(open) : (kind === 'hat' && list.find((s) => !open(s))) || list[0];
  return sample ? loadSample(sample.id).catch(() => null) : null;
}

/* ---------- lecture ---------- */
// Même interface que l'élément <audio>, pour que le lecteur pilote les deux de la même façon.
const scoreDeck = {
  score: null, item: null, paused: true, duration: NaN, bpm: 120, choice: 'auto', voices: [],
  offset: 0, started: 0, next: 0, cycle: 0, bus: null, timer: 0, loads: 0, looping: false, speed: 1, gain: 0.8,
  onplay: () => {}, onpause: () => {},

  get currentTime() {
    if (this.paused) return this.offset;
    const t = Math.max(this.offset, this.virtual(ctx.currentTime));
    return this.looping ? t % this.duration : Math.min(t, this.duration);
  },
  set currentTime(t) {
    if (!this.score) return;
    const playing = !this.paused;
    if (playing) this.stop();
    this.offset = Math.min(Math.max(0, t), this.duration);
    if (playing) this.start();
  },
  get loop() { return this.looping; },
  set loop(v) { this.change(() => (this.looping = v)); },
  set playbackRate(r) { if (r !== this.speed) this.change(() => (this.speed = r)); },
  set volume(v) {
    this.gain = Number(v);
    if (master) master.gain.value = this.gain;
  },
  change(apply) {
    if (this.paused) return apply();
    const t = this.currentTime;
    this.stop();
    apply();
    this.offset = t;
    this.start();
  },
  virtual(at) { return this.offset + (at - this.started) * this.speed; },

  async load(item) {
    const no = ++this.loads;
    this.pause();
    this.score = null;
    this.duration = NaN;
    const score = await api(`/api/samples/${item.id}/notes`);
    if (no !== this.loads) return false;
    audioContext();
    master.gain.value = this.gain;
    const bar = 240 / score.bpm;
    this.item = item;
    this.bpm = score.bpm;
    this.offset = 0;
    this.pending = score;
    const keys = score.notes.map((n) => n[2]).sort((a, b) => a - b);
    this.median = keys[keys.length >> 1];
    this.low = keys[0];
    this.high = keys[keys.length - 1];
    this.choice = localStorage.getItem(`midi:${item.category}`) || 'auto';
    await this.prepare(score);
    if (no !== this.loads) return false;
    this.score = score;
    this.duration = Math.max(1, Math.ceil(score.duration / bar - 0.02)) * bar;
    return true;
  },

  autoInstrument(program = 0) {
    const named = BY_CATEGORY[this.item.category];
    if (named) return named;
    if (program) return GM_PROGRAMS.find(([below]) => program < below)[1];
    return this.median < 48 ? 'bass' : 'piano';
  },
  instrumentFor([, , , , channel, program]) {
    if (this.choice.startsWith('s:')) return this.choice;
    if (channel === 9) return this.choice === 'drums' ? 'drums' : 'kit';
    return this.choice === 'auto' ? this.autoInstrument(program) : this.choice;
  },

  async prepare(score) {
    let sample = null, root = 60;
    if (this.choice.startsWith('s:')) {
      try {
        const id = Number(this.choice.slice(2));
        const info = await api(`/api/samples/${id}`);
        sample = await loadSample(id);
        root = rootOf(info, sample);
      } catch {
        this.choice = 'auto';
      }
    }
    const kit = new Map();
    const voices = [];
    for (const note of score.notes) {
      const name = this.instrumentFor(note);
      let key = note[2];
      if (name === 'kit' || name === 'drums') {
        const category = this.item.category;
        const kind = note[4] !== 9 && DRUM_KINDS.includes(category) ? category : GM_DRUMS[key] || 'perc';
        if (name === 'kit' && !kit.has(kind)) kit.set(kind, await kitPiece(kind));
        voices.push({ drum: kind, key, buffer: name === 'kit' ? kit.get(kind) : null });
      } else if (name.startsWith('s:')) {
        // Octaves entières seulement : l'harmonie est gardée et le sample reste naturel.
        const shift = 12 * Math.round((root - this.median) / 12);
        voices.push({ sample, speed: 2 ** ((key + shift - root) / 12) });
      } else {
        if (CEILING[name]) key -= 12 * Math.max(0, Math.ceil((this.median - CEILING[name]) / 12));
        if (RENDER[name]) renderNote(name, key);
        voices.push({ name, key });
      }
    }
    this.voices = voices;
  },

  async choose(value) {
    if (!this.pending) return;
    this.choice = value;
    localStorage.setItem(`midi:${this.item.category}`, value);
    const score = this.score, playing = !this.paused, at = this.currentTime;
    if (!score) return;
    this.pause();
    await this.prepare(score);
    if (this.score !== score) return;
    this.offset = at;
    if (playing) await this.play();
  },

  sound(index, when, length) {
    const voice = this.voices[index], velocity = (this.score.notes[index][3] / 127) ** 1.4;
    if (voice.sample) playBuffer(voice.sample, voice.speed, 0.7 * velocity, when, length, this.bus, 0.15);
    else if (voice.drum && voice.buffer) playBuffer(voice.buffer, 1, 0.8 * velocity, when, null, this.bus, 0.05);
    else if (voice.drum) playDrum(voice.drum, voice.key, velocity, when, this.bus);
    else if (voice.name === 'sub808') play808(voice.key, velocity, when, length, this.bus);
    else if (RENDER[voice.name]) {
      const { buffer, tune } = renderNote(voice.name, voice.key);
      playBuffer(buffer, tune, LEVEL[voice.name] * velocity, when, length, this.bus, 0.28);
    } else playSynth(voice.name, voice.key, velocity, when, length, this.bus);
  },

  start() {
    const dry = ctx.createGain(), wet = ctx.createGain();
    dry.connect(master);
    wet.connect(reverb);
    this.bus = { dry, wet };
    this.started = ctx.currentTime + 0.06;
    this.cycle = 0;
    const notes = this.score.notes;
    // Les notes déjà commencées au point de reprise sonnent pour la durée qui leur reste.
    notes.forEach((n, i) => {
      if (n[0] < this.offset && n[0] + n[1] > this.offset + 0.05 && !this.voices[i].drum) this.sound(i, this.started, (n[0] + n[1] - this.offset) / this.speed);
    });
    const first = notes.findIndex((n) => n[0] >= this.offset - 0.001);
    this.next = first < 0 ? notes.length : first;
    this.paused = false;
    this.schedule();
    this.timer = setInterval(() => this.schedule(), 100);
  },
  schedule() {
    const notes = this.score.notes, horizon = this.virtual(ctx.currentTime + LOOKAHEAD);
    for (;;) {
      if (this.next >= notes.length) {
        if (!this.looping) break;
        this.next = 0;
        this.cycle++;
      }
      const note = notes[this.next], at = this.cycle * this.duration + note[0];
      if (at >= horizon) break;
      this.sound(this.next, Math.max(ctx.currentTime, this.started + (at - this.offset) / this.speed), note[1] / this.speed);
      this.next++;
    }
    if (!this.looping && this.virtual(ctx.currentTime) >= this.duration) {
      this.stop(true);
      this.offset = this.duration;
      this.onpause();
    }
  },
  // Chaque lecture a son propre bus : le couper fait taire les notes déjà programmées.
  stop(ringOut = false) {
    clearInterval(this.timer);
    this.paused = true;
    const bus = this.bus;
    if (!bus) return;
    if (!ringOut) for (const g of [bus.dry, bus.wet]) g.gain.setTargetAtTime(0, ctx.currentTime, 0.012);
    setTimeout(() => { bus.dry.disconnect(); bus.wet.disconnect(); }, ringOut ? 2500 : 150);
  },
  async play() {
    if (!this.score || !this.paused) return;
    await ctx.resume();
    if (!this.paused) return;
    if (this.offset >= this.duration - 0.01) this.offset = 0;
    this.start();
    this.onplay();
  },
  pause() {
    if (this.paused) return;
    const at = this.currentTime;
    this.stop();
    this.offset = at;
    this.onpause();
  },

  /* ---------- piano roll ---------- */
  view(time) {
    const bar = 240 / this.bpm;
    // Long morceau : une page de 8 mesures qui suit la lecture.
    const span = this.duration > bar * 16 ? bar * 8 : this.duration;
    const from = Math.floor(Math.min(time, this.duration - 0.001) / span) * span;
    return { from, span };
  },
  keysWidth: 11,
  timeAt(x, width) {
    const { from, span } = this.view(this.currentTime);
    return from + (Math.max(0, x - this.keysWidth) / (width - this.keysWidth)) * span;
  },
  draw(canvas) {
    fitCanvas(canvas);
    const g = canvas.getContext('2d'), w = canvas.width, hgt = canvas.height;
    g.clearRect(0, 0, w, hgt);
    if (!this.score) return;
    const time = this.currentTime, { from, span } = this.view(time);
    const spare = Math.max(0, 12 - (this.high - this.low + 1));
    const low = this.low - Math.floor(spare / 2), high = this.high + Math.ceil(spare / 2);
    const row = hgt / (high - low + 1), left = this.keysWidth * dpr(), x = (t) => left + ((t - from) / span) * (w - left);
    g.fillStyle = '#ffffff0a';
    g.fillRect(left, 0, w - left, hgt);
    for (let k = low; k <= high; k++) {
      if (!BLACK_KEYS.includes(k % 12)) continue;
      g.fillStyle = '#00000045';
      g.fillRect(left, (high - k) * row, w - left, row);
    }
    const beat = 60 / this.bpm;
    for (let i = Math.round(from / beat); i * beat < from + span - 0.001; i++) {
      g.fillStyle = i % 4 ? '#ffffff0d' : '#ffffff26';
      g.fillRect(Math.round(x(i * beat)), 0, 1, hgt);
    }
    const held = new Set();
    for (const [start, length, key, velocity] of this.score.notes) {
      if (start + length <= from || start >= from + span) continue;
      const on = time > 0 && time >= start && time < start + length;
      if (on) held.add(key);
      g.globalAlpha = on ? 1 : 0.5 + velocity / 254;
      g.fillStyle = on ? '#ffffff' : time >= start + length ? '#34d9ae' : '#9d84ff';
      const a = Math.max(left, x(start)), b = Math.min(w, x(start + length));
      const height = Math.max(2 * dpr(), row - dpr());
      g.beginPath();
      g.roundRect(a, (high - key) * row + (row - height) / 2, Math.max(2 * dpr(), b - a - dpr()), height, Math.min(2 * dpr(), height / 2));
      g.fill();
    }
    g.globalAlpha = 1;
    for (let k = low; k <= high; k++) {
      g.fillStyle = held.has(k) ? '#34d9ae' : BLACK_KEYS.includes(k % 12) ? '#23262f' : '#c9ccd8';
      g.fillRect(0, (high - k) * row, left - 2 * dpr(), Math.max(1, row - 0.5));
    }
    if (time > 0 && time < this.duration) {
      g.fillStyle = '#fff';
      g.fillRect(Math.round(x(time)), 0, 1.5 * dpr(), hgt);
    }
  },

  /* ---------- choix du son ---------- */
  async fillChoices(select) {
    const auto = this.autoInstrument(this.pending?.notes[0]?.[5]);
    const label = (id) => INSTRUMENTS.find((i) => i[0] === id)[1];
    const current = this.choice.startsWith('s:') || this.choice === 'auto' ? auto : this.choice;
    const category = SAMPLE_CATEGORY[current];
    const group = (name, options) => {
      const g = document.createElement('optgroup');
      g.label = name;
      g.append(...options);
      return g;
    };
    const mine = category ? await oneShots(category) : [];
    select.replaceChildren(
      new Option(`Auto · ${label(auto)}`, 'auto'),
      group('Instruments', INSTRUMENTS.map(([id, name]) => new Option(name, id))),
      ...(mine.length ? [group(`Mes one-shots · ${category}`, mine.map((s) => new Option(s.name, `s:${s.id}`)))] : []),
    );
    // Sample choisi dans une autre catégorie que celle affichée : il reste dans la liste.
    if (![...select.options].some((o) => o.value === this.choice)) select.add(new Option('Mon sample', this.choice));
    select.value = this.choice;
  },
};
