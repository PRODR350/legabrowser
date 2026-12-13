'use strict';
/* Lecteur des samples : un fichier déjà décodé part sans délai et boucle à l'échantillon près.
   Tant qu'il n'est pas arrivé, la balise audio le lit au fil du téléchargement. */
const Sounds = (() => {
  // Les sons longs sont lus en streaming : les décoder et les étirer sur le fil UI bloque la liste.
  const MAX_FILE = 2 << 20, MAX_SECONDS = 8, CACHE_BYTES = 12 << 20, BATCH_BYTES = 1 << 20;
  const cache = new Map();   // adresse → fichier décodé ou en cours de chargement, le plus ancien en tête
  let context = null, output = null, level = 1, queue = [], running = 0;
  let held = false;          // le son demandé n'est pas encore là : les préchargements attendent

  // Taille et date distinguent aussi un fichier remplacé par un autre de même taille.
  const version = (s) => `${s.size}-${s.mtime ?? 0}`;
  // La balise et le décodeur ont deux adresses : leurs chargements peuvent avancer séparément.
  const plain = (s) => `/api/samples/${s.id}/audio?preview=1&v=${version(s)}&stream=1`;
  const url = (s) => `/api/samples/${s.id}/audio?preview=1&v=${version(s)}`;
  // Les longs morceaux restent lus au fil de l'eau : les décoder en entier coûterait trop de mémoire.
  const fits = (s) => s.family === 'audio' && s.size <= MAX_FILE
    && (s.duration == null ? s.size <= (1 << 20) : s.duration <= MAX_SECONDS);
  const bufferBytes = (buffer) => buffer.length * buffer.numberOfChannels * 4;

  function audioOut() {
    if (!context) {
      context = new AudioContext({ latencyHint: 'interactive' });
      output = context.createGain();
      output.gain.value = level;
      output.connect(context.destination);
    }
    return output;
  }
  function trim() {
    let total = [...cache.values()].reduce((n, e) => n + e.bytes, 0);
    for (const [key, e] of cache) {
      if (total <= CACHE_BYTES) break;
      if (!e.buffer) continue;
      cache.delete(key);
      total -= e.bytes;
    }
  }
  function fetchSound(s, background) {
    const key = url(s);
    let e = cache.get(key);
    if (e) {
      cache.delete(key);
      cache.set(key, e);
      return e;
    }
    e = { buffer: null, bytes: 0, stretched: null, abort: new AbortController() };
    audioOut();
    const options = { signal: e.abort.signal, priority: background ? 'low' : 'high' };
    e.done = readSound(context, key, options)
      .then((buffer) => {
        e.buffer = buffer;
        e.bytes = bufferBytes(buffer);
        trim();
        return buffer;
      })
      .catch(() => { if (cache.get(key) === e) cache.delete(key); return null; });
    cache.set(key, e);
    return e;
  }
  function pump() {
    while (!held && running < 1 && queue.length) {
      running++;
      fetchSound(queue.shift(), true).done.finally(() => { running--; pump(); });
    }
  }
  /** Remplace la liste d'attente des préchargements, dans la limite d'un volume raisonnable. */
  function prefetch(list) {
    let bytes = 0;
    queue = [];
    for (const s of list) {
      if (!fits(s) || cache.has(url(s)) || queue.some((x) => url(x) === url(s)) || bytes + s.size > BATCH_BYTES) continue;
      queue.push(s);
      bytes += s.size;
    }
    pump();
  }
  /** Le survol a priorité sur les voisins, sans ouvrir de téléchargements supplémentaires. */
  function warm(s) {
    if (held || !fits(s) || cache.has(url(s))) return;
    let bytes = s.size;
    queue = [s, ...queue.filter((x) => url(x) !== url(s))].filter((x, i) => {
      if (!i) return true;
      if (bytes + x.size > BATCH_BYTES) return false;
      bytes += x.size;
      return true;
    });
    pump();
  }
  function release() {
    held = false;
    pump();
  }
  // Un fichier demandé à l'écoute passe devant : les autres chargements en cours lui rendent la bande passante.
  function giveWay(key) {
    queue = [];
    for (const [k, e] of cache) {
      if (e.buffer || k === key) continue;
      e.abort.abort();
      cache.delete(k);
    }
  }

  /* Change la durée sans changer la hauteur : tranches recouvertes, chacune recalée sur la forme d'onde.
     `wrap` fait se raccorder la fin sur le début, pour qu'une boucle reste sans couture. */
  function stretch(input, rate, wrap) {
    const n = input.length, m = Math.max(1, Math.round(n / rate));
    const size = 2 * Math.max(32, Math.round(input.sampleRate * 0.010)), reach = size / 2;
    const frames = Math.max(1, Math.round(m / (size / 2))), hop = m / frames;
    const channels = Array.from({ length: input.numberOfChannels }, (_, c) => input.getChannelData(c));
    const mix = new Float32Array(n);
    for (const data of channels) for (let i = 0; i < n; i++) mix[i] += data[i];
    const at = wrap ? (i) => ((i % n) + n) % n : (i) => (i < 0 ? 0 : i >= n ? n - 1 : i);
    const alike = (a, b) => {
      let dot = 0, energy = 1e-9;
      for (let i = 0; i < size / 2; i += 8) {
        const v = mix[at(a + i)];
        dot += v * mix[at(b + i)];
        energy += v * v;
      }
      return dot / Math.sqrt(energy);
    };
    const starts = [0];
    for (let k = 1; k < frames; k++) {
      const ideal = Math.round(k * hop * (n / m)), after = starts[k - 1] + Math.round(hop);
      // La dernière tranche doit aussi précéder correctement la première.
      const before = wrap && k === frames - 1 ? n - Math.round(hop) : null;
      const score = (p) => alike(p, after) + (before === null ? 0 : alike(p, before));
      let best = ideal, top = -Infinity;
      for (let d = -reach; d <= reach; d += 8) { const v = score(ideal + d); if (v > top) { top = v; best = ideal + d; } }
      const coarse = best;
      for (let d = -7; d <= 7; d++) { const v = score(coarse + d); if (v > top) { top = v; best = coarse + d; } }
      starts.push(best);
    }
    const out = context.createBuffer(channels.length, m, input.sampleRate);
    const weight = new Float32Array(m), shape = new Float32Array(size);
    for (let i = 0; i < size; i++) shape[i] = 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / size);
    channels.forEach((data, c) => {
      const to = out.getChannelData(c);
      starts.forEach((from, k) => {
        const o = Math.round(k * hop);
        for (let i = 0; i < size; i++) {
          let j = o + i;
          if (j >= m) { if (!wrap) break; j %= m; }
          to[j] += data[at(from + i)] * shape[i];
          if (!c) weight[j] += shape[i];
        }
      });
      for (let i = 0; i < m; i++) if (weight[i] > 1e-3) to[i] /= weight[i];
    });
    return out;
  }

  /** Même interface que l'élément <audio>, avec en plus `load(sample)` et `region`. */
  function player(media) {
    const self = new EventTarget();
    let sample = null, entry = null, region = null;
    let buffered = false, started = false, heard = false;
    let paused = true, looping = false, speed = 1;
    let voice = null, offset = 0, since = 0, timer = 0, stretching = 0;

    const emit = (type) => { self[`on${type}`]?.(); self.dispatchEvent(new Event(type)); };
    const repeats = () => looping || Boolean(region);
    function rendered() {
      if (speed === 1) return entry.buffer;
      const key = `${speed.toFixed(4)}:${repeats()}`;
      if (entry.stretched?.key !== key) {
        entry.stretched = { key, buffer: stretch(entry.buffer, speed, repeats()) };
        entry.bytes = bufferBytes(entry.buffer) + bufferBytes(entry.stretched.buffer);
        trim();
      }
      return entry.stretched.buffer;
    }
    const bounds = (buffer) => (region ? [region[0] * buffer.duration, region[1] * buffer.duration] : [0, buffer.duration]);
    /** Position dans le tampon joué, en secondes de ce tampon. */
    function position() {
      if (paused || !voice) return offset;
      const t = offset + Math.max(0, context.currentTime - since);
      const [a, b] = bounds(voice.buffer);
      if (repeats() && t >= b) return a + ((t - a) % (b - a || 1));
      return Math.min(t, voice.buffer.duration);
    }
    function applyLoop() {
      const [a, b] = bounds(voice.buffer);
      voice.source.loop = repeats();
      voice.source.loopStart = a;
      voice.source.loopEnd = b;
    }
    function silence() {
      if (!voice) return;
      const { source, gain } = voice;
      voice = null;
      source.onended = null;
      // Fondu de quelques millisecondes : couper net ferait un clic.
      gain.gain.setTargetAtTime(0, context.currentTime, 0.003);
      source.stop(context.currentTime + 0.02);
    }
    function sound(delay = 0) {
      silence();
      const buffer = rendered(), source = context.createBufferSource(), gain = context.createGain();
      source.buffer = buffer;
      source.connect(gain).connect(output);
      voice = { buffer, source, gain };
      applyLoop();
      offset = Math.min(offset, buffer.duration);
      since = context.currentTime + delay;
      source.start(since, offset);
      source.onended = () => {
        voice = null;
        offset = buffer.duration;
        paused = true;
        emit('pause');
        emit('ended');
      };
    }
    // Change un réglage pendant l'écoute sans perdre la place.
    function keepPlace(apply, rebuild) {
      if (!buffered || paused || !voice) return apply();
      const where = position() / voice.buffer.duration;
      apply();
      const buffer = rebuild ? rendered() : voice.buffer;
      offset = where * buffer.duration;
      since = context.currentTime;
      if (buffer !== voice.buffer) sound();
      else applyLoop();
    }
    function dropMedia() {
      clearInterval(timer);
      media.pause();
      media.removeAttribute('src');
      media.load();
    }
    /** La balise audio laisse la place au fichier décodé, à `where` (fraction) et dans `delay` secondes. */
    function takeOver(where, delay) {
      const playing = !media.paused;
      buffered = true;
      release();
      clearInterval(timer);
      if (delay) media.loop = false;
      else dropMedia();
      offset = where * rendered().duration;
      paused = !playing;
      if (playing) {
        sound(delay);
        if (!heard) emit('play');
      }
    }
    function watch() {
      if (buffered || media.paused || !media.duration) return;
      const end = media.duration;
      if (!entry?.buffer) {
        if (region && media.currentTime >= region[1] * end) media.currentTime = region[0] * end;
        return;
      }
      if (region) return takeOver(region[0], 0);
      if (!looping) return;
      if (speed !== 1) rendered();
      // Relais au raccord de la boucle : à partir de là, elle tourne sans blanc.
      const left = (end - media.currentTime) / media.playbackRate;
      if (left < 0.12) takeOver(0, Math.max(0.001, left));
    }
    function stream() {
      media.src = plain(sample);
      media.loop = looping;
      media.defaultPlaybackRate = media.playbackRate = speed;
      if (!entry) return;
      const mine = entry;
      mine.done.then((buffer) => {
        // Arrivé avant que la balise audio ne se fasse entendre : autant partir de lui.
        if (buffer && entry === mine && !buffered && !heard && (speed === 1 || repeats())) takeOver(0, 0);
      });
    }

    media.addEventListener('playing', () => {
      heard = true;
      // Démarrer le décodage après le son : un deuxième Play ou → repart alors du tampon.
      // La boucle garde sa priorité immédiate ; une écoute simple attend un court instant.
      const mine = sample;
      if (!buffered && !entry && fits(mine)) {
        const prepare = () => {
          if (sample !== mine || buffered || entry) return;
          giveWay(url(mine));
          entry = fetchSound(mine, false);
          entry.done.finally(() => sample === mine && release());
        };
        if (repeats()) prepare(); else setTimeout(prepare, 250);
      }
      if (entry && !entry.buffer) entry.done.finally(() => sample === mine && release());
      else release();
      clearInterval(timer);
      if (!buffered) timer = setInterval(watch, 15);
    });
    media.addEventListener('error', () => {
      // Format refusé par la balise audio : le serveur en prépare une version qu'elle lira.
      if (sample && [3, 4].includes(media.error?.code) && media.src.endsWith(plain(sample))) {
        media.src = `${plain(sample)}&repair=1`;
        if (!buffered && started) media.play().catch(() => {});
        return;
      }
      release();
    });
    for (const type of ['play', 'pause', 'ended']) {
      media.addEventListener(type, () => {
        if (buffered) return;
        if (type !== 'play') clearInterval(timer);
        emit(type);
      });
    }

    self.load = (s) => {
      silence();
      clearTimeout(stretching);
      if (started) dropMedia();
      sample = s;
      region = null;
      started = buffered = heard = false;
      paused = true;
      offset = 0;
      entry = null;
      const known = cache.get(url(s));
      if (!known?.buffer) giveWay(url(s));
      held = !known?.buffer;
      if (known && fits(s)) entry = fetchSound(s, false);
    };
    self.play = () => {
      if (!sample) return Promise.resolve();
      audioOut();
      context.resume();
      if (!started) {
        started = true;
        // À un autre tempo sans boucle, la balise audio garde la hauteur avec un meilleur rendu.
        buffered = Boolean(entry?.buffer) && (speed === 1 || repeats());
        if (!buffered) stream();
      } else if (!buffered && media.paused && entry?.buffer && (speed === 1 || repeats())) {
        const where = Number.isFinite(media.duration) && media.duration > 0 ? media.currentTime / media.duration : 0;
        takeOver(where, 0);
      }
      if (!buffered) return media.play();
      if (paused) {
        if (offset >= rendered().duration - 0.001) offset = bounds(rendered())[0];
        paused = false;
        sound();
        emit('play');
      }
      return Promise.resolve();
    };
    self.pause = () => {
      if (!buffered) return media.pause();
      if (paused) return;
      offset = position();
      silence();
      paused = true;
      emit('pause');
    };
    self.restart = () => {
      if (!sample) return;
      if (!buffered && entry?.buffer && (speed === 1 || repeats())) {
        takeOver(0, 0);
        if (self.paused) self.play();
        return;
      }
      self.currentTime = 0;
      if (self.paused) self.play();
    };

    Object.defineProperties(self, {
      paused: { get: () => (buffered ? paused : media.paused) },
      duration: { get: () => (buffered ? entry.buffer.duration : started ? media.duration : NaN) },
      currentTime: {
        get: () => (buffered ? (position() / (voice?.buffer || rendered()).duration) * entry.buffer.duration : started ? media.currentTime : 0),
        set: (t) => {
          if (!buffered) { media.currentTime = t; return; }
          offset = (t / entry.buffer.duration) * rendered().duration;
          if (!paused) sound();
        },
      },
      loop: {
        get: () => looping,
        set: (v) => {
          keepPlace(() => (looping = v));
          media.loop = v;
          if (v && started && !buffered && !entry && fits(sample)) {
            giveWay(url(sample));
            entry = fetchSound(sample, false);
          }
        },
      },
      region: {
        get: () => region,
        set: (v) => {
          keepPlace(() => (region = v));
          if (v && started && !buffered) {
            if (entry?.buffer) takeOver(v[0], 0);
            else if (!entry && fits(sample)) {
              giveWay(url(sample));
              entry = fetchSound(sample, false);
            }
          }
        },
      },
      playbackRate: {
        set: (r) => {
          if (r === speed) return;
          media.playbackRate = r;
          clearTimeout(stretching);
          if (!buffered || paused) { speed = r; return; }
          // Pendant la saisie d'un tempo, seul le dernier chiffre déclenche le recalcul.
          stretching = setTimeout(() => keepPlace(() => (speed = r), true), 150);
        },
      },
      defaultPlaybackRate: { set: (r) => (media.defaultPlaybackRate = r) },
      preservesPitch: { set: (v) => (media.preservesPitch = v) },
      volume: {
        get: () => level,
        set: (v) => {
          level = Number(v);
          media.volume = level;
          if (output) output.gain.value = level;
        },
      },
    });
    return self;
  }

  return { player, prefetch, warm, stretch, output: audioOut };
})();
