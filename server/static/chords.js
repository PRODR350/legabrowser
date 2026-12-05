/* Générateur d'accords : gammes, styles, ambiances, progressions, voix et jeu. Rien de la page ici. */
const CX_SHARP = ['C', 'C#', 'D', 'D#', 'E', 'F', 'F#', 'G', 'G#', 'A', 'A#', 'B'];
const CX_FLAT = ['C', 'Db', 'D', 'Eb', 'E', 'F', 'Gb', 'G', 'Ab', 'A', 'Bb', 'B'];
const CX_KEYS = ['C', 'C♯ / D♭', 'D', 'E♭', 'E', 'F', 'F♯ / G♭', 'G', 'A♭', 'A', 'B♭', 'B'];
const cxMod = (n) => ((n % 12) + 12) % 12;
const CX_MAJOR = [0, 2, 4, 5, 7, 9, 11];

// nom, intervalles, famille de progressions, écart avec la majeure parente (pour écrire ♯ ou ♭)
const CX_SCALES = {
  major: ['Majeure (ionien)', [0, 2, 4, 5, 7, 9, 11], 'maj', 0],
  minor: ['Mineure naturelle', [0, 2, 3, 5, 7, 8, 10], 'min', 9],
  harmonic: ['Mineure harmonique', [0, 2, 3, 5, 7, 8, 11], 'min', 9],
  melodic: ['Mineure mélodique', [0, 2, 3, 5, 7, 9, 11], 'min', 9],
  dorian: ['Dorien', [0, 2, 3, 5, 7, 9, 10], 'dorian', 2],
  phrygian: ['Phrygien', [0, 1, 3, 5, 7, 8, 10], 'phrygian', 4],
  lydian: ['Lydien', [0, 2, 4, 6, 7, 9, 11], 'lydian', 5],
  mixolydian: ['Mixolydien', [0, 2, 4, 5, 7, 9, 10], 'mixolydian', 7],
  locrian: ['Locrien', [0, 1, 3, 5, 6, 8, 10], 'locrian', 11],
  harmmajor: ['Majeure harmonique', [0, 2, 4, 5, 7, 8, 11], 'maj', 0],
  phrygdom: ['Phrygien dominant (oriental)', [0, 1, 4, 5, 7, 8, 10], 'phrygdom', 4],
  doubleharm: ['Double harmonique (byzantine)', [0, 1, 4, 5, 7, 8, 11], 'doubleharm', 0],
  hungarian: ['Mineure hongroise', [0, 2, 3, 6, 7, 8, 11], 'hungarian', 9],
  neapolitan: ['Napolitaine mineure', [0, 1, 3, 5, 7, 8, 11], 'neapolitan', 9],
  ukrainian: ['Dorien ♯4', [0, 2, 3, 6, 7, 9, 10], 'ukrainian', 2],
  lyddom: ['Lydien dominant', [0, 2, 4, 6, 7, 9, 10], 'lyddom', 5],
};
// Progressions propres aux modes, écrites en degrés de la gamme.
const CX_MODE_PROGS = {
  dorian: ['1 4', '1 4 1 7', '1 2 3 4', '1 7 4 1'],
  phrygian: ['1 2', '1 2 3 2', '1 7 6 2', '1 1 2 7'],
  lydian: ['1 2', '1 2 7 1', '1 5 2 1', '1 2 3 2'],
  mixolydian: ['1 7 4 1', '1 5 4 1', '1 4 7 4', '1 7 1 4'],
  locrian: ['1 2 5 1', '1 6 5 1', '1 5 2 7'],
  phrygdom: ['1 2', '1 2 3 2', '1 4 2 1', '1 7 2 1'],
  doubleharm: ['1 2', '1 2 4 1', '1 6 2 1'],
  hungarian: ['1 4 5 1', '1 6 5 1', '1 4 6 5'],
  neapolitan: ['1 2 5 1', '1 6 2 5', '1 4 2 1'],
  ukrainian: ['1 2 1 7', '1 4 2 1', '1 5 2 1'],
  lyddom: ['1 2', '1 2 7 1', '1 5 2 1'],
};

/* nom, groupe, tempo, jeu, voix, complexité, basse, swing, son, couleurs, progressions majeures et mineures */
const cxStyle = (label, group, bpm, rhythm, voicing, complexity, bass, swing, sound, colors, maj, min) =>
  ({ label, group, bpm, rhythm, voicing, complexity, bass, swing, sound, colors, maj, min });
const CX_STYLES = {
  pop: cxStyle('Pop', 'Pop et rock', 104, 'pianopop', 'auto', 2, 'root', 0, 'piano', { sus: 0.2, borrow: 0.15 },
    ['I V vi IV', 'vi IV I V', 'I vi IV V', 'IV I V vi', 'I IV vi V', 'I iii IV iv'], ['i VI III VII', 'i VII VI VII', 'VI VII i i', 'i iv VI V']),
  ballade: cxStyle('Ballade piano', 'Pop et rock', 72, 'ballad', 'auto', 3, 'root', 0, 'piano', { sus: 0.25, borrow: 0.3, secdom: 0.35 },
    ['I V/vi vi IV', 'I Imaj7 IV iv', 'I iii vi V', 'IV V iii vi ii V I I'], ['i VII VI V', 'i iv VII III VI ii° V i', 'i III VII IV']),
  rock: cxStyle('Rock', 'Pop et rock', 120, 'eighths', 'close', 1, 'eighths', 0, 'organ', { borrow: 0.4 },
    ['I bVII IV I', 'I IV V IV', 'vi IV I V', 'I V bVII IV'], ['i VI VII i', 'i III VII iv', 'i VII VI VII']),
  synthwave: cxStyle('Synthwave', 'Pop et rock', 100, 'eighths', 'auto', 2, 'eighths', 0, 'pad', { sus: 0.25 },
    ['I iii IV V', 'IV V iii vi', 'I V ii IV'], ['i VI VII v', 'VI VII III i', 'i VI III VII', 'iv VI i VII']),
  rnb: cxStyle('R&B', 'Soul et jazz', 88, 'soul', 'auto', 4, 'root', 0.2, 'piano', { secdom: 0.35, borrow: 0.3, passing: 0.15 },
    ['IVmaj7 iii7 ii7 Imaj7', 'Imaj7 iii7 vi7 V7', 'ii9 V13 Imaj9 vi9', 'IVmaj7 V iii7 vi7'], ['i9 iv9 VImaj7 V7', 'VImaj7 V7 i9 III', 'iv9 VII IIImaj7 VImaj7']),
  neosoul: cxStyle('Néo-soul', 'Soul et jazz', 82, 'soul', 'rootless', 5, 'smooth', 0.35, 'piano', { secdom: 0.45, borrow: 0.35, tritone: 0.3, passing: 0.25 },
    ['IVmaj9 iii7 vi9 V9', 'ii9 bIImaj7 Imaj9 VI7', 'IVmaj9 III7 vi9 Imaj9', 'Imaj9 IVmaj9 iii7 V/ii'], ['i9 IV9 bIImaj7 V7', 'VImaj9 III7 iv9 i9', 'i11 v9 VImaj9 V7']),
  gospel: cxStyle('Gospel', 'Soul et jazz', 76, 'gospel', 'auto', 4, 'smooth', 0.25, 'organ', { secdom: 0.6, passing: 0.5, sus: 0.3, borrow: 0.35 },
    ['I I7 IV iv', 'IV V/vi vi ii V', 'I V/vi vi V/V V', 'I IV iii V/ii ii V', 'IVmaj7 iii7 ii9 V13'], ['i iv V i', 'VI VII V/i i', 'i VI ii° V']),
  jazz: cxStyle('Jazz', 'Soul et jazz', 120, 'swing', 'rootless', 5, 'walking', 0.45, 'piano', { secdom: 0.35, tritone: 0.35, passing: 0.2 },
    ['ii7 V7 Imaj7 VI7', 'Imaj7 vi7 ii7 V7', 'iii7 VI7 ii7 V7', 'ii7 bII7 Imaj7 Imaj7', 'Imaj7 IVmaj7 iii7 VI7'], ['ii° V7 i i', 'i iv7 ii° V7', 'i VI ii° V7']),
  bossa: cxStyle('Bossa nova', 'Soul et jazz', 132, 'bossa', 'rootless', 4, 'fifth', 0, 'pluck', { secdom: 0.3, tritone: 0.2 },
    ['Imaj7 II7 ii7 V7', 'Imaj7 VI7 ii7 V7', 'iii7 VI7 ii7 V7'], ['i9 iv9 ii° V7', 'i iv V7 i']),
  funk: cxStyle('Funk', 'Soul et jazz', 108, 'funk', 'close', 4, 'funk', 0.15, 'organ', { passing: 0.2 },
    ['I7 IV7', 'ii7 V7', 'I7 IV7 I7 bVII7'], ['i7 IV7', 'i7 iv7', 'i7 VII7 iv7 i7']),
  disco: cxStyle('Disco', 'Soul et jazz', 118, 'offbeat', 'close', 3, 'octave', 0, 'organ', { secdom: 0.2 },
    ['ii7 V7 Imaj7 vi7', 'IVmaj7 iii7 ii7 V7'], ['i7 iv7 VII7 IIImaj7', 'VImaj7 VII i7 v7']),
  lofi: cxStyle('Lo-fi', 'Hip-hop', 78, 'lofi', 'auto', 4, 'root', 0.4, 'piano', { secdom: 0.25, borrow: 0.3, tritone: 0.15 },
    ['ii9 V13 Imaj9 vi9', 'IVmaj7 iii7 vi9 Imaj7', 'Imaj7 vi7 ii7 V7', 'IVmaj9 iv9 iii7 VI7'], ['i9 iv9 VII VImaj7', 'VImaj7 v7 i9 i9', 'iv9 v7 VImaj9 i9']),
  boombap: cxStyle('Boom bap', 'Hip-hop', 90, 'stabs', 'auto', 3, 'root', 0.3, 'piano', { borrow: 0.2 },
    ['ii7 V7', 'IVmaj7 iii7', 'Imaj7 IVmaj7'], ['i7 iv7', 'i VImaj7 V7 i', 'iv7 i7']),
  trap: cxStyle('Trap', 'Hip-hop', 140, 'sustain', 'auto', 2, '808', 0, 'pluck', { sus: 0.1 },
    ['vi IV I V', 'IV iii vi vi'], ['i VI iv V', 'i i VI VII', 'i v VI iv', 'i bII i VII', 'VI VII i i']),
  drill: cxStyle('Drill', 'Hip-hop', 142, 'trapstabs', 'auto', 2, '808', 0, 'piano', { borrow: 0.2 },
    ['vi IV iii iii'], ['i VI bII V', 'i iv VI V', 'i ii° VI V', 'i i bII VII']),
  phonk: cxStyle('Phonk', 'Hip-hop', 130, 'trapstabs', 'close', 2, '808', 0, 'organ', {},
    ['vi V IV iii'], ['i bII i VII', 'i VI bII i', 'i i iv bII']),
  house: cxStyle('House', 'Club', 124, 'offbeat', 'auto', 3, 'offbeat', 0, 'organ', { sus: 0.1 },
    ['IVmaj7 iii7 vi7 ii7', 'vi7 IVmaj7 I V'], ['i7 iv7 VII7 IIImaj7', 'VImaj7 VII i7 i7', 'i7 v7 iv7 iv7']),
  deephouse: cxStyle('Deep house', 'Club', 120, 'deep', 'open', 4, 'offbeat', 0.15, 'piano', { borrow: 0.2 },
    ['ii9 iii7 IVmaj9 iii7', 'IVmaj9 vi9'], ['i9 iv9', 'i9 VImaj9 iv9 v7', 'i11 bIImaj7']),
  techno: cxStyle('Techno mélodique', 'Club', 128, 'pulse', 'open', 2, 'eighths', 0, 'pad', {},
    ['I ii'], ['i i bII i', 'i VI', 'i iv', 'i VI III VII']),
  trance: cxStyle('Trance', 'Club', 138, 'gate', 'open', 2, 'offbeat', 0, 'pluck', { sus: 0.3 },
    ['vi IV I V', 'IV V vi vi'], ['i VI III VII', 'VI VII i i', 'i VII VI VII', 'iv VI VII i']),
  futurebass: cxStyle('Future bass', 'Club', 150, 'future', 'spread', 4, 'root', 0, 'pad', { sus: 0.35, borrow: 0.2 },
    ['IVmaj9 V6 iii7 vi9', 'vi9 V IVmaj9 Imaj7', 'IVmaj7 V iii7 vi7'], ['VImaj9 VII v7 i9', 'i9 VImaj7 III VII']),
  edm: cxStyle('EDM / Big room', 'Club', 128, 'gate', 'spread', 1, 'offbeat', 0, 'pad', { sus: 0.2 },
    ['vi IV I V', 'I V vi IV', 'IV I V vi'], ['i VI III VII', 'i VII VI V']),
  reggaeton: cxStyle('Reggaeton', 'Latino et afro', 94, 'dembow', 'close', 1, 'dembow', 0, 'pluck', {},
    ['vi IV I V', 'I V vi IV'], ['i VI III VII', 'i iv VII III', 'i VII VI V']),
  afrobeat: cxStyle('Afrobeat', 'Latino et afro', 108, 'afro', 'auto', 3, 'afro', 0.1, 'pluck', { sus: 0.15 },
    ['I IV ii V', 'vi IV I V', 'IVmaj7 iii7 ii7 I'], ['i VII iv v', 'i iv VII III', 'VI v i i']),
  amapiano: cxStyle('Amapiano', 'Latino et afro', 112, 'amapiano', 'open', 4, 'afro', 0.15, 'piano', { passing: 0.15 },
    ['ii9 V13 Imaj9 IVmaj7', 'IVmaj9 iii7 ii9 Imaj9'], ['i9 iv9 VII VImaj7', 'VImaj7 v7 iv9 i9']),
  cinema: cxStyle('Cinématique', 'Ambiance et classique', 90, 'sustain', 'spread', 2, 'octave', 0, 'pad', { borrow: 0.45, sus: 0.2 },
    ['I bVI bVII I', 'I III IV iv', 'I V bVI IV', 'vi IV I III'], ['i VI i bVII', 'i III bVII IV', 'VI bVII i i', 'i iv bII i', 'i VI III VII iv i bII V']),
  ambient: cxStyle('Ambient', 'Ambiance et classique', 70, 'sustain', 'spread', 4, 'root', 0, 'pad', { borrow: 0.2, sus: 0.35 },
    ['Imaj9 IVmaj9', 'IVmaj7 I iii IVmaj7', 'Imaj9 iii7'], ['i9 VImaj9', 'i11 iv9', 'VImaj7 III i9 VII']),
  classique: cxStyle('Classique', 'Ambiance et classique', 92, 'alberti', 'close', 1, 'root', 0, 'piano', { secdom: 0.3, passing: 0.1 },
    ['I IV V I', 'I vi ii V', 'I V vi iii IV I IV V', 'I ii V I vi IV V I'], ['i iv V i', 'i VI III VII iv i V V', 'i ii° V i']),
};

// nom, gammes qui lui vont, degrés favorisés, couleur, force, hauteur
const cxMood = (label, scales, bias, color, velocity, register) => ({ label, scales, bias, color, velocity, register });
const CX_MOODS = {
  joyeux: cxMood('Joyeux', ['major', 'lydian', 'mixolydian'], [1.4, 0.7, 0.7, 1.5, 1.5, 1, 0.2], 0, 0.82, 0),
  triste: cxMood('Triste', ['minor', 'harmonic', 'dorian'], [1.3, 0.6, 1, 1.6, 0.8, 1.4, 0.8], 0, 0.62, 0),
  melancolique: cxMood('Mélancolique', ['minor', 'dorian'], [1.2, 0.9, 1.1, 1.5, 0.8, 1.5, 1], 1, 0.66, 0),
  sombre: cxMood('Sombre', ['phrygian', 'minor', 'harmonic', 'doubleharm'], [1.6, 1.4, 0.7, 1, 0.8, 1.3, 0.8], -1, 0.7, -1),
  epique: cxMood('Épique', ['minor', 'major', 'lydian'], [1.2, 0.4, 1.4, 1, 1.1, 1.6, 1.6], -1, 0.92, 0),
  reveur: cxMood('Rêveur', ['lydian', 'major', 'dorian'], [1, 1.4, 1.3, 1.5, 0.7, 1.1, 0.5], 1, 0.6, 1),
  tendu: cxMood('Tendu', ['harmonic', 'locrian', 'hungarian', 'neapolitan'], [1, 1.5, 0.7, 0.9, 1.6, 0.8, 1.5], 0, 0.76, 0),
  romantique: cxMood('Romantique', ['major', 'harmmajor', 'minor'], [1, 1.2, 1.2, 1.4, 1.1, 1.3, 0.2], 1, 0.64, 0),
  nostalgique: cxMood('Nostalgique', ['major', 'dorian', 'mixolydian'], [1, 1, 1.5, 1.4, 0.8, 1.4, 0.4], 1, 0.66, 0),
  mysterieux: cxMood('Mystérieux', ['phrygdom', 'doubleharm', 'ukrainian', 'locrian'], [1.5, 1.6, 0.8, 1, 0.7, 0.8, 1.1], 0, 0.58, 0),
  apaise: cxMood('Apaisé', ['major', 'lydian', 'dorian'], [1.5, 0.8, 1, 1.5, 0.6, 1.1, 0.2], 1, 0.5, 0),
  energique: cxMood('Énergique', ['mixolydian', 'major', 'minor', 'dorian'], [1.3, 0.6, 0.8, 1.4, 1.5, 1, 1.2], -1, 0.9, 0),
  agressif: cxMood('Agressif', ['phrygian', 'phrygdom', 'locrian'], [1.8, 1.7, 0.5, 0.6, 0.7, 0.9, 0.9], -2, 0.96, -1),
  spirituel: cxMood('Spirituel', ['major', 'mixolydian', 'harmmajor'], [1.3, 1.1, 0.9, 1.6, 1.3, 1, 0.2], 1, 0.74, 0),
};

// nom, style, ambiance, gamme, tonalité, tempo
const CX_THEMES = {
  nuit: ['Nuit en ville', 'lofi', 'melancolique', 'dorian', 9, 76],
  soleil: ['Coucher de soleil', 'afrobeat', 'nostalgique', 'major', 5, 104],
  pluie: ['Pluie à la fenêtre', 'lofi', 'apaise', 'major', 3, 72],
  rupture: ['Rupture', 'rnb', 'triste', 'minor', 1, 68],
  amour: ['Déclaration', 'ballade', 'romantique', 'major', 8, 70],
  eglise: ['Dimanche à l’église', 'gospel', 'spirituel', 'major', 8, 74],
  jazzbar: ['Bar jazz', 'jazz', 'nostalgique', 'major', 10, 112],
  plage: ['Été à la plage', 'reggaeton', 'joyeux', 'minor', 4, 94],
  club: ['Club à 3 h', 'techno', 'sombre', 'phrygian', 5, 128],
  festival: ['Grand festival', 'edm', 'energique', 'minor', 9, 128],
  annees80: ['Années 80', 'synthwave', 'nostalgique', 'minor', 4, 100],
  espace: ['Voyage spatial', 'ambient', 'reveur', 'lydian', 2, 68],
  bataille: ['Bataille épique', 'cinema', 'epique', 'minor', 2, 96],
  horreur: ['Film d’horreur', 'cinema', 'tendu', 'hungarian', 0, 66],
  desert: ['Désert', 'trap', 'mysterieux', 'phrygdom', 4, 138],
  rue: ['Rue sombre', 'drill', 'sombre', 'harmonic', 1, 142],
  colere: ['Colère', 'phonk', 'agressif', 'phrygian', 6, 132],
  reve: ['Rêve éveillé', 'futurebass', 'reveur', 'major', 4, 148],
};

const CX_COLORS = [['secdom', 'Dominantes secondaires'], ['borrow', 'Emprunts au mode parallèle'], ['tritone', 'Substitutions tritoniques'], ['passing', 'Accords de passage'], ['sus', 'Suspensions résolues']];
const CX_LEVELS = ['Triades', 'Couleurs (add9, sus)', 'Septièmes', 'Neuvièmes', 'Jazz (11, 13, altérés)'];
const CX_VOICINGS = { auto: 'Automatique (enchaînements doux)', close: 'Position serrée', open: 'Ouvert (drop 2)', drop3: 'Drop 3', spread: 'Large (deux octaves)', rootless: 'Sans fondamentale (jazz)', quartal: 'En quartes (moderne)' };

// [départ, durée] en doubles croches dans la mesure, voix jouées (a : toutes, h : hautes, l : grave), force
const cxHits = (text) => text.split(' ').map((t) => { const [s, l, part = 'a', v = '1'] = t.split(':'); return [Number(s), Number(l), part, Number(v)]; });
const CX_RHYTHMS = {
  sustain: ['Tenu (nappe)'],
  ballad: ['Ballade', cxHits('0:8:a 8:4:h:0.75 12:4:h:0.65')],
  quarters: ['Noires', cxHits('0:3.7:a 4:3.7:a:0.8 8:3.7:a:0.9 12:3.7:a:0.8')],
  eighths: ['Croches pulsées', cxHits('0:1.7:a 2:1.7:a:0.7 4:1.7:a:0.85 6:1.7:a:0.7 8:1.7:a:0.95 10:1.7:a:0.7 12:1.7:a:0.85 14:1.7:a:0.7')],
  pianopop: ['Piano pop', cxHits('0:3.5:a 4:1.7:h:0.7 6:1.7:h:0.6 8:3.5:a:0.9 12:1.7:h:0.7 14:1.7:h:0.6')],
  offbeat: ['Contretemps (house)', cxHits('2:1.6:a 6:1.6:a:0.9 10:1.6:a 14:1.6:a:0.9')],
  deep: ['Deep house', cxHits('0:2:a 3:2.5:a:0.8 10:2:a:0.9 13:1.5:a:0.6')],
  pulse: ['Pulsation (techno)', cxHits('2:1:a 5:1:a:0.8 10:1:a 13:1:a:0.7')],
  gate: ['Gate (trance)', cxHits('0:1.4:a 3:1.4:a:0.8 6:1.4:a 8:1.4:a:0.8 11:1.4:a 14:1.4:a:0.8')],
  future: ['Future bass', cxHits('0:2.8:a 3:2.8:a:0.8 6:1.8:a:0.7 8:2.8:a 11:2.8:a:0.8 14:1.8:a:0.7')],
  soul: ['Soul posé', cxHits('0:6:a 7:1.5:h:0.55 10:5:a:0.8')],
  lofi: ['Lo-fi traînant', cxHits('0:6.5:a 7:1:h:0.45 8:5.5:a:0.8 14:2:h:0.55')],
  swing: ['Comping jazz', cxHits('0:3:a:0.8 6:2:a:0.65 12:2.5:a:0.7')],
  bossa: ['Bossa', cxHits('0:2.5:a 3:2.5:h:0.7 6:2.5:h:0.8 10:2.5:a:0.75 13:2:h:0.65')],
  gospel: ['Gospel', cxHits('0:5.5:a 6:1.8:a:0.7 8:3.5:a:0.95 12:1.8:h:0.65 14:1.8:a:0.8')],
  funk: ['Funk', cxHits('0:1:a 3:0.8:h:0.7 4:0.8:a:0.85 7:0.8:h:0.6 10:1:a:0.9 11:0.8:h:0.6 14:1.2:a:0.75')],
  stabs: ['Stabs boom bap', cxHits('0:3:a 7:1.5:a:0.65 10:3:a:0.85')],
  trapstabs: ['Stabs trap', cxHits('0:5.5:a 6:5.5:a:0.8 12:3.5:a:0.9')],
  dembow: ['Dembow', cxHits('0:2:l:0.7 3:1.4:a 6:1.8:a:0.85 8:2:l:0.7 11:1.4:a 14:1.8:a:0.85')],
  afro: ['Afro', cxHits('0:2:a 3:2:h:0.75 7:1.5:a:0.65 10:2:a:0.9 13:2:h:0.7')],
  amapiano: ['Amapiano', cxHits('0:2.6:a 3:3:a:0.8 7:2:h:0.65 11:2.6:a:0.9 14:1.8:a:0.7')],
  guitar: ['Guitare grattée', cxHits('0:3.8:a 4:1.8:a:0.75 6:3.8:a:0.65 10:1.8:a:0.7 12:1.8:a:0.8 14:1.8:a:0.6')],
  arpup: ['Arpège montant', null, 'up'],
  arpdown: ['Arpège descendant', null, 'down'],
  arpupdown: ['Arpège aller-retour', null, 'updown'],
  arprandom: ['Arpège aléatoire', null, 'random'],
  arpfast: ['Arpège en doubles', null, 'fast'],
  alberti: ['Basse d’Alberti', null, 'alberti'],
  harp: ['Harpe (égrené)', null, 'harp'],
};
const CX_BASSES = { none: 'Sans basse', root: 'Fondamentale tenue', octave: 'Octaves', smooth: 'Basse chantante (renversements)', fifth: 'Fondamentale et quinte', eighths: 'Croches', offbeat: 'Contretemps', walking: 'Walking bass', funk: 'Funk', 808: '808 trap', dembow: 'Dembow', afro: 'Afro / amapiano' };
const CX_BASS_HITS = {
  eighths: cxHits('0:1.7 2:1.7:a:0.75 4:1.7:a:0.9 6:1.7:a:0.75 8:1.7 10:1.7:a:0.75 12:1.7:a:0.9 14:1.7:a:0.75'),
  offbeat: cxHits('2:1.8 6:1.8:a:0.9 10:1.8 14:1.8:a:0.9'),
  funk: cxHits('0:1.5 3:1:o:0.75 6:1:a:0.7 8:1.5 11:1:f:0.75 14:1.5:o:0.8'),
  808: cxHits('0:5.8 6:3.8:a:0.85 10:5.8:a:0.95'),
  dembow: cxHits('0:2.8 3:2.8:a:0.8 6:1.8:f:0.8 8:2.8 11:2.8:a:0.8 14:1.8:f:0.8'),
  afro: cxHits('0:2.5 7:1.5:f:0.7 10:2.5:a:0.9 14:1.5:o:0.7'),
};

/* ---------- accords ---------- */
const cxFlats = (song) => [5, 10, 3, 8, 1].includes(cxMod(song.key - CX_SCALES[song.scale][3]));
const cxScalePcs = (song) => CX_SCALES[song.scale][1].map((i) => cxMod(song.key + i));
function cxNoteName(song, pc, flat = cxFlats(song)) {
  return (flat ? CX_FLAT : CX_SHARP)[cxMod(pc)];
}
/** Demi-tons au-dessus de la fondamentale du degré, `k` crans de gamme plus haut. */
function cxTone(intervals, degree, k) {
  return intervals[(degree + k) % 7] + 12 * Math.floor((degree + k) / 7) - intervals[degree];
}
const cxChord = (root, iv, extra = {}) => ({ root: cxMod(root), iv: [...new Set(iv)].sort((a, b) => a - b), tag: '', kind: 'diat', steps: 16, inv: 0, lock: false, ...extra });
/** Accord de la gamme au degré donné ; `ext` : 0, 'add9', 'sus2', 'sus4', 6, 7, 9, 11 ou 13. */
function cxDegree(song, degree, ext = 0) {
  const scale = CX_SCALES[song.scale][1], tone = (k) => cxTone(scale, degree, k);
  // Tierce diminuée (gammes exotiques) : ces notes forment en réalité la dominante posée un ton plus haut.
  if (tone(2) === 2 && tone(4) === 6) return cxChord(song.key + scale[degree] + 2, [0, 4, ...(ext >= 7 && tone(6) === 9 ? [7] : []), 10]);
  const iv = [0, tone(2), tone(4)];
  if (ext === 'add9' && tone(8) === 14) iv.push(14);
  if (ext === 'sus2' && tone(1) === 2 && tone(4) === 7) iv[1] = 2;
  if (ext === 'sus4' && tone(3) === 5 && tone(4) === 7) iv[1] = 5;
  if (ext === 6 && tone(5) === 9) iv.push(9);
  if (ext >= 7) {
    iv.push(tone(6));
    const dominant = tone(2) === 4 && tone(6) === 10;
    if (ext >= 9 && (tone(8) === 14 || dominant)) iv.push(tone(8));
    // La onzième juste sur un accord majeur, comme la treizième mineure sur un mineur, grince : on les évite.
    if (ext >= 11 && !(tone(2) === 4 && tone(10) === 17)) iv.push(tone(10));
    if (ext >= 13 && !(tone(2) === 3 && tone(12) === 20)) iv.push(tone(12));
  }
  return cxChord(song.key + scale[degree], iv);
}
/** Accord construit à la demande : 'maj', 'min', 'dim' ou 'dom', avec la septième écrite ou celle de l'extension. */
function cxBuild(root, quality, ext, seventh, extra) {
  if (ext === 'sus2' || ext === 'sus4') return cxChord(root, [0, ext === 'sus2' ? 2 : 5, 7, ...(quality === 'dom' ? [10] : [])], extra);
  const third = quality === 'maj' || quality === 'dom' ? 4 : 3, fifth = quality === 'dim' ? 6 : 7;
  const iv = [0, third, fifth];
  if (ext === 'add9') iv.push(14);
  if (ext === 6) iv.push(9);
  if (ext >= 7) {
    iv.push(seventh ?? (quality === 'dim' ? 9 : 10));
    if (ext >= 9 && quality !== 'dim') iv.push(14);
    if (ext >= 11 && quality !== 'dim') iv.push(quality === 'min' ? 17 : 18);
    if (ext >= 13 && quality !== 'dim') iv.push(21);
  }
  return cxChord(root, iv, extra);
}
function cxSuffix(iv) {
  const has = (n) => iv.includes(n);
  const third = has(4) ? 'maj' : has(3) ? 'min' : has(5) ? 'sus4' : has(2) ? 'sus2' : '';
  const fifth = has(7) ? 7 : has(6) ? 6 : has(8) ? 8 : 7;
  const seventh = has(11) ? 11 : has(10) ? 10 : third === 'min' && fifth === 6 && has(9) ? 9 : 0;
  const alterations = [[13, 'b9'], [15, '#9'], [18, '#11'], [20, 'b13']].filter(([n]) => has(n)).map(([, t]) => t);
  const added = alterations.length ? `(${alterations.join(',')})` : '';
  if (!seventh) {
    const six = has(9) ? '6' : '';
    const nine = has(14) ? (six ? '/9' : 'add9') : has(17) ? 'add11' : '';
    const bent = fifth === 6 ? '(b5)' : fifth === 8 ? '(#5)' : '';
    if (third.startsWith('sus')) return six + nine + third + bent + added;
    const base = third === 'maj' ? (fifth === 8 ? 'aug' : bent) : third === 'min' ? (fifth === 6 ? 'dim' : fifth === 8 ? 'm(#5)' : 'm') : '5';
    return base + six + nine + added;
  }
  const top = has(21) ? 13 : has(17) ? 11 : has(14) ? 9 : 7;
  const altered = fifth === 8 ? '#5' : fifth === 6 ? 'b5' : '';
  if (third === 'maj') return (seventh === 11 ? 'maj' : '') + top + altered + added;
  if (third === 'min') {
    if (seventh === 9) return 'dim7' + added;
    if (seventh === 11) return `m(maj${top})${altered}` + added;
    return `m${top}${altered}` + added;
  }
  return (seventh === 11 ? 'maj' : '') + top + third + altered + added;
}
const cxInScale = (song, chord) => { const pcs = cxScalePcs(song); return chord.iv.every((i) => pcs.includes(cxMod(chord.root + i))); };
function cxName(song, chord, bass) {
  const flat = chord.kind === 'diat' || cxScalePcs(song).includes(chord.root) ? cxFlats(song) : !chord.sharp;
  const slash = bass !== undefined && cxMod(bass) !== chord.root ? '/' + cxNoteName(song, bass, flat) : '';
  return cxNoteName(song, chord.root, flat) + cxSuffix(chord.iv) + slash;
}
function cxRoman(song, chord) {
  if (chord.tag) return chord.tag;
  const scale = CX_SCALES[song.scale][1], rel = cxMod(chord.root - song.key);
  let degree = scale.indexOf(rel), accidental = '';
  if (degree < 0) {
    degree = CX_MAJOR.indexOf(rel);
    for (const [step, sign] of chord.sharp ? [[-1, '♯'], [1, '♭']] : [[1, '♭'], [-1, '♯']]) {
      if (degree < 0) { degree = CX_MAJOR.indexOf(cxMod(rel + step)); accidental = sign; }
    }
  }
  let numeral = ['I', 'II', 'III', 'IV', 'V', 'VI', 'VII'][degree];
  if (chord.iv.includes(3)) numeral = numeral.toLowerCase();
  const suffix = cxSuffix(chord.iv).replace(/^m(?!aj)/, '').replace(/^dim/, '°').replace(/^aug/, '+');
  return accidental + numeral + suffix;
}

const CX_ROMAN = { i: 0, ii: 1, iii: 2, iv: 3, v: 4, vi: 5, vii: 6 };
const CX_TOKEN = /^([b#]?)(VII|III|VI|IV|II|V|I|vii|iii|vi|iv|ii|v|i)(maj9|maj7|13|11|9|7|6|°7|°|ø|sus4|sus2|add9)?(?:\/([b#]?(?:VII|III|VI|IV|II|V|I|vii|iii|vi|iv|ii|v|i)))?$/;
/** « IVmaj7 », « bVII », « V/vi », « ii° » ou un degré de gamme « 4 », à la complexité demandée. */
function cxFromToken(song, token, level, color = 0) {
  if (/^[1-7]$/.test(token)) return cxDegree(song, token - 1, cxExtension(level, color, ''));
  const m = CX_TOKEN.exec(token);
  if (!m) throw new Error(`Accord illisible : ${token}`);
  const [, accidental, numeral, written = '', target] = m;
  const degree = CX_ROMAN[numeral.toLowerCase()], upper = numeral === numeral.toUpperCase();
  const ext = cxExtension(level, color, written);
  const scale = CX_SCALES[song.scale][1], shift = accidental === 'b' ? -1 : accidental === '#' ? 1 : 0;
  if (target) {
    const to = CX_TOKEN.exec(target);
    const toRoot = song.key + (to[1] ? CX_MAJOR[CX_ROMAN[to[2].toLowerCase()]] - 1 : scale[CX_ROMAN[to[2].toLowerCase()]]);
    return cxBuild(toRoot + CX_MAJOR[degree] + shift, upper && degree === 4 ? 'dom' : upper ? 'maj' : 'min', level >= 3 && typeof ext !== 'string' ? Math.max(7, Math.min(ext, 9)) : ext, undefined, { tag: token, kind: 'secdom' });
  }
  const wanted = written.startsWith('°') || written === 'ø' ? 'dim' : upper ? 'maj' : 'min';
  if (!shift) {
    const third = cxTone(scale, degree, 2), fifth = cxTone(scale, degree, 4), seventh = cxTone(scale, degree, 6);
    const fits = third === (wanted === 'maj' ? 4 : 3) && fifth === (wanted === 'dim' ? 6 : 7)
      && !(written.startsWith('maj') && seventh !== 11) && !(written === '°7' && seventh !== 9) && !(written === 'ø' && seventh !== 10);
    // « V7 » ou « I7 » sur un degré à septième majeure : c'est une dominante voulue.
    if (fits && !(upper && /^(7|9|13)$/.test(written) && seventh === 11)) return cxDegree(song, degree, ext);
  }
  const root = song.key + (shift ? CX_MAJOR[degree] + shift : scale[degree]);
  let seventh;
  if (written.startsWith('maj')) seventh = 11;
  else if (written === 'ø') seventh = 10;
  else if (wanted === 'maj') seventh = !written && shift && degree !== 6 ? 11 : 10;
  const quality = wanted === 'maj' && seventh === 10 && degree === 4 ? 'dom' : wanted;
  return cxBuild(root, quality, ext, seventh, { kind: cxInScale(song, cxBuild(root, quality, ext, seventh)) ? 'diat' : 'chrom', sharp: shift > 0 });
}
/** Extension d'un accord selon la complexité (1 à 5), la couleur de l'ambiance et ce qui est écrit. */
function cxExtension(level, color, written) {
  if (written === 'sus4' || written === 'sus2') return written;
  if (level <= 1) return 0;
  const named = { maj7: 7, maj9: 9, '°7': 7, ø: 7, 7: 7, 9: 9, 11: 11, 13: 13, 6: 6, add9: 'add9' }[written];
  const roll = Math.random() + color * 0.12;
  if (level === 2) {
    if (named !== undefined) return named === 6 || named === 'add9' ? named : roll > 0.45 ? 7 : 'add9';
    return roll > 0.82 ? 'add9' : roll > 0.72 ? 'sus2' : 0;
  }
  if (level === 3) return named === 6 || named === 'add9' ? named : 7;
  if (named === 6 || named === 'add9') return named;
  if (level === 4) return Math.max(named || 7, roll > 0.35 ? 9 : 7);
  return Math.max(named || 7, roll > 0.72 ? 13 : roll > 0.42 ? 11 : 9);
}

/* ---------- progressions ---------- */
const cxPick = (list) => list[Math.floor(Math.random() * list.length)];
function cxWeighted(weights) {
  const total = weights.reduce((a, [, w]) => a + w, 0);
  let roll = Math.random() * total;
  for (const [value, w] of weights) if ((roll -= w) <= 0) return value;
  return weights[weights.length - 1][0];
}
// D'un degré au suivant : les enchaînements usuels, en majeur puis en mineur.
const CX_NEXT = {
  maj: [[[1, 2], [2, 1], [3, 3], [4, 3], [5, 3], [6, 0.3]], [[4, 5], [2, 1], [0, 0.5], [3, 0.8]], [[5, 3], [3, 3], [1, 1]], [[4, 3], [0, 3], [1, 2], [5, 1]], [[0, 4], [5, 3], [3, 2], [2, 0.5]], [[1, 3], [3, 3], [4, 1.5], [2, 1]], [[0, 3], [2, 2], [5, 1]]],
  min: [[[5, 3], [3, 3], [6, 2.5], [2, 2], [4, 1.5], [1, 0.7]], [[4, 4], [0, 1], [6, 0.7]], [[6, 2], [5, 3], [3, 1.5], [0, 0.5]], [[0, 2], [6, 2], [4, 2], [5, 1.5]], [[0, 4], [5, 2], [3, 1]], [[6, 3], [2, 2], [3, 2], [4, 1.5], [0, 1]], [[0, 3], [2, 3], [5, 1]]],
};
function cxInvent(song, count) {
  const family = CX_SCALES[song.scale][2] === 'maj' || ['lydian', 'mixolydian', 'lyddom'].includes(song.scale) ? 'maj' : 'min';
  const bias = CX_MOODS[song.mood].bias;
  const out = [cxWeighted([[0, 8], [5, family === 'maj' ? 2 : 1], [3, 1.5]])];
  while (out.length < count) {
    const last = out.length === count - 1;
    let choices = CX_NEXT[family][out[out.length - 1]].map(([d, w]) => [d, w * bias[d]]);
    // Le dernier accord relance la boucle.
    if (last) choices = choices.map(([d, w]) => [d, w * (d === 0 ? 0.15 : [4, 3, 6, 1].includes(d) ? 2.5 : 1)]);
    out.push(cxWeighted(choices));
  }
  return out.map((d) => String(d + 1));
}
function cxKnown(song, count) {
  const family = CX_SCALES[song.scale][2], style = CX_STYLES[song.style];
  const templates = family === 'maj' ? style.maj : family === 'min' ? style.min : CX_MODE_PROGS[family];
  const fitting = templates.filter((t) => t.split(' ').length <= Math.max(2, count));
  const tokens = cxPick(fitting.length ? fitting : templates).split(' ');
  return Array.from({ length: count }, (_, i) => tokens[i % tokens.length]);
}
const cxIsDominant = (chord) => chord.iv.includes(4) && chord.iv.includes(10);
/** Couleurs ajoutées à une progression, chacune selon sa case et l'appétit du style. */
function cxColorize(song, chords) {
  const level = song.complexity, style = CX_STYLES[song.style].colors;
  const chance = (name, base) => song.colors[name] && Math.random() < Math.max(base, style[name] || 0) * 1.1;
  const free = (c) => c && !c.lock;
  const major = CX_SCALES[song.scale][2] === 'maj';
  if (chance('borrow', 0.6)) {
    // degré de départ -> accord emprunté
    const swaps = major ? { 3: 'iv', 5: 'bVI', 4: 'bVII', 2: 'bIII', 1: 'bII' } : { 3: 'IV', 4: 'V', 6: 'bII' };
    const places = chords.map((c, i) => [i, cxScalePcs(song).indexOf(c.root)]).filter(([i, d]) => i > 0 && swaps[d] && free(chords[i]));
    if (places.length) {
      const [i, d] = cxPick(places);
      chords[i] = { ...cxFromToken(song, swaps[d], level), steps: chords[i].steps };
    }
  }
  let added = 0;
  for (let i = chords.length - 1; i > 0 && added < 2; i--) {
    const target = chords[i], before = chords[i - 1];
    if (!free(before) || i - 1 === 0 || target.root === song.key || !target.iv.includes(7) || cxIsDominant(before)) continue;
    // Pas deux fois la même dominante de suite.
    if (chords[i - 2]?.root === cxMod(target.root + 7) || !chance('secdom', 0.35)) continue;
    const roman = cxRoman(song, cxChord(target.root, target.iv.slice(0, 3)));
    chords[i - 1] = cxBuild(target.root + 7, 'dom', level >= 4 ? 9 : level >= 3 ? 7 : 0, 10, { tag: `V/${roman}`, kind: 'secdom', steps: before.steps });
    added++;
  }
  chords.forEach((c, i) => {
    const next = chords[(i + 1) % chords.length];
    if (!free(c) || !cxIsDominant(c) || cxMod(c.root - next.root) !== 7 || !chance('tritone', 0.5)) return;
    chords[i] = cxBuild(next.root + 1, 'dom', level >= 4 ? 9 : 7, 10, { tag: 'subV', kind: 'tritone', steps: c.steps });
  });
  const out = [];
  chords.forEach((c, i) => {
    const next = chords[i + 1];
    if (free(c) && c.steps >= 8 && cxIsDominant(c) === false && c.iv.includes(4) && c.root === cxMod(song.key + 7) && chance('sus', 0.6)) {
      out.push(cxChord(c.root, [0, 5, 7, ...(level >= 3 ? [10] : [])], { kind: 'sus', steps: c.steps / 2 }), { ...c, steps: c.steps / 2 });
    } else if (free(c) && c.steps >= 8 && next && cxMod(next.root - c.root) === 2 && chance('passing', 0.5)) {
      out.push({ ...c, steps: c.steps / 2 }, cxBuild(c.root + 1, 'dim', level >= 3 ? 7 : 0, 9, { kind: 'passing', sharp: true, steps: c.steps / 2 }));
    } else out.push(c);
  });
  return out;
}
/** Remet les accords verrouillés à leur place dans le temps, en rognant les nouveaux autour. */
function cxKeepLocked(old, fresh) {
  const slots = [];
  for (const c of fresh) for (let i = 0; i < c.steps; i++) slots.push(c);
  let at = 0;
  for (const c of old) {
    if (c.lock) for (let i = at; i < at + c.steps && i < slots.length; i++) slots[i] = c;
    at += c.steps;
  }
  const out = [];
  for (let i = 0; i < slots.length; i++) {
    if (i && slots[i] === slots[i - 1]) out[out.length - 1].steps++;
    else out.push({ ...slots[i], steps: 1 });
  }
  return out;
}
const cxCount = (song) => Math.max(1, Math.round(song.bars * song.perBar));
function cxGenerate(song) {
  const count = cxCount(song), steps = Math.round(16 / song.perBar), color = CX_MOODS[song.mood].color;
  const invented = song.source === 'invent' || (song.source === 'mix' && Math.random() < 0.35);
  const tokens = invented ? cxInvent(song, count) : cxKnown(song, count);
  let chords = tokens.map((t) => ({ ...cxFromToken(song, t, song.complexity, color), steps }));
  chords = cxColorize(song, chords);
  song.seed = 1 + Math.floor(Math.random() * 1e9);
  song.chords = cxKeepLocked(song.chords, chords);
  return song;
}
/** Autres accords possibles à la place du n°`index`, rangés par famille. */
function cxAlternatives(song, index) {
  const chord = song.chords[index], next = song.chords[(index + 1) % song.chords.length];
  const level = Math.max(1, song.complexity), ext = level >= 4 ? 9 : level >= 3 ? 7 : 0;
  const major = CX_SCALES[song.scale][2] === 'maj';
  const groups = [
    ['Dans la gamme', Array.from({ length: 7 }, (_, d) => cxDegree(song, d, ext))],
    ['Même fondamentale', ['maj', 'min', 'dom', 'dim'].map((q) => cxBuild(chord.root, q, q === 'dom' ? Math.max(7, ext) : ext, q === 'maj' && ext ? 11 : undefined, { kind: 'chrom' }))
      .concat(['sus2', 'sus4', 'add9', 6].map((x) => cxBuild(chord.root, chord.iv.includes(3) ? 'min' : 'maj', x, undefined, { kind: 'chrom' })))],
    ['Empruntés', (major ? ['iv', 'bVII', 'bVI', 'bIII', 'bII', 'v'] : ['IV', 'V', 'bII', 'I', '#iv°', 'VII']).map((t) => cxFromToken(song, t, level))],
    ['Pour amener le suivant', [
      cxBuild(next.root + 7, 'dom', Math.max(7, ext), 10, { tag: 'V→', kind: 'secdom' }),
      cxBuild(next.root + 1, 'dom', Math.max(7, ext), 10, { tag: 'subV→', kind: 'tritone' }),
      cxBuild(next.root - 1, 'dim', 7, 9, { tag: '°→', kind: 'passing', sharp: true }),
      cxBuild(next.root + 2, 'min', Math.max(7, ext), 10, { tag: 'ii→', kind: 'chrom' }),
      cxBuild(next.root + 7, 'dom', 'sus4', 10, { tag: 'Vsus→', kind: 'sus' }),
    ]],
  ];
  return groups.map(([title, list]) => [title, list.map((c) => ({ ...c, steps: chord.steps, inv: 0, lock: chord.lock }))]);
}

/* ---------- voix ---------- */
function cxRandom(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t ^= t + Math.imul(t ^ (t >>> 7), 61 | t);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
function cxTones(song, chord) {
  let tones = [...chord.iv];
  const keep = (t) => { if (tones.length > 5) tones = tones.filter((x) => x !== t); };
  keep(7); keep(14); keep(17);
  if (song.voicing === 'rootless' && tones.length >= 4 && song.bass !== 'none') tones = tones.filter((t) => t !== 0);
  return tones;
}
function cxStackUp(pcs, low) {
  const notes = [low + cxMod(pcs[0] - low)];
  for (let i = 1; i < pcs.length; i++) {
    const last = notes[notes.length - 1];
    notes.push(last + 1 + cxMod(pcs[i] - last - 1));
  }
  return notes;
}
function cxShapes(song, chord, center) {
  const pcs = [...new Set(cxTones(song, chord).map((t) => cxMod(chord.root + t)))];
  const sorted = (n) => [...n].sort((a, b) => a - b);
  const drop = (n, from) => (n.length > from ? sorted(n.map((v, i) => (i === n.length - from ? v - 12 : v))) : n);
  const kinds = {
    close: (n) => [n], open: (n) => [drop(n, 2)], drop3: (n) => [drop(n, n.length > 3 ? 3 : 2)],
    spread: (n) => [sorted(n.map((v, i) => (i % 2 ? v + 12 : v)))], auto: (n) => [n, drop(n, 2)], rootless: (n) => [n, drop(n, 2)],
  };
  const scale = cxScalePcs(song), degree = scale.indexOf(chord.root);
  const shapes = [];
  if (song.voicing === 'quartal' && degree >= 0 && cxInScale(song, chord)) {
    for (const start of [0, 2, 1]) {
      const stack = [0, 3, 6, 9].map((k) => scale[(degree + start + k) % 7]);
      for (const octave of [-12, 0, 12]) shapes.push(cxStackUp(stack, center - 10 + octave));
    }
    return shapes;
  }
  for (let k = 0; k < pcs.length; k++) {
    const order = [...pcs.slice(k), ...pcs.slice(0, k)];
    for (const low of [center - 17, center - 12, center - 7, center - 2]) {
      for (const shape of (kinds[song.voicing] || kinds.close)(cxStackUp(order, low))) shapes.push(shape);
    }
  }
  return shapes;
}
function cxScore(notes, previous, center, song, chord) {
  const mean = notes.reduce((a, b) => a + b, 0) / notes.length;
  let score = Math.abs(mean - center) * 0.7;
  if (previous) {
    const near = (a, list) => Math.min(...list.map((b) => Math.abs(a - b)));
    score += (notes.reduce((s, n) => s + near(n, previous), 0) + previous.reduce((s, n) => s + near(n, notes), 0)) / 2;
    score += Math.abs(notes[notes.length - 1] - previous[previous.length - 1]) * 0.5;
  } else if (song.voicing !== 'rootless' && cxMod(notes[0]) !== chord.root) score += 6;
  for (let i = 1; i < notes.length; i++) if (notes[i] - notes[i - 1] < 3 && notes[i - 1] < 55) score += 9;
  if (notes[0] < center - 19 || notes[notes.length - 1] > center + 22) score += 12;
  return score;
}
/** Renverse l'accord tant que sa note grave passe sous le plancher, où il ne serait qu'un grondement. */
function cxLift(notes, floor) {
  let out = notes;
  while (out[0] < floor) out = [...out.slice(1), out[0] + 12].sort((a, b) => a - b);
  return out;
}
/** Les notes de chaque accord, choisies pour s'enchaîner, et la note de basse. */
function cxVoicings(song) {
  const center = 62 + 12 * song.register;
  let previous = null, bassBefore = 40;
  return song.chords.map((chord) => {
    let best = null, top = Infinity;
    for (const raw of cxShapes(song, chord, center)) {
      const shape = cxLift(raw, 36);
      const s = cxScore(shape, previous, center, song, chord);
      if (s < top) { top = s; best = shape; }
    }
    previous = best;
    let notes = [...best];
    for (let i = 0; i < Math.abs(chord.inv); i++) {
      if (chord.inv > 0) notes.push(notes.shift() + 12);
      else notes.unshift(notes.pop() - 12);
    }
    notes = [...new Set(cxLift(notes, 28).map((n) => Math.min(127, n)))].sort((a, b) => a - b);
    const near = (pc, from) => { let n = 36 + cxMod(pc); if (n - from > 7) n -= 12; if (from - n > 7) n += 12; return Math.max(28, Math.min(50, n)); };
    let bass = 36 + cxMod(chord.root);
    if (song.bass === 'smooth') {
      const options = [[0, 0], [chord.iv[1], 2.5], [chord.iv[2], 3.5]].map(([i, cost]) => { const n = near(chord.root + i, bassBefore); return [n, cost + Math.abs(n - bassBefore)]; });
      bass = options.sort((a, b) => a[1] - b[1])[0][0];
    }
    bassBefore = bass;
    return { notes, bass: song.bass === 'none' ? undefined : bass };
  });
}

/* ---------- jeu ---------- */
/** Toutes les notes de la boucle : s et l en temps (noires), n note MIDI, v force, part 'c' ou 'b'. */
function cxPerform(song) {
  const voicings = cxVoicings(song), random = cxRandom(song.seed || 1);
  const length = song.chords.reduce((a, c) => a + c.steps, 0);
  const base = song.velocity * (0.6 + 0.4 * CX_MOODS[song.mood].velocity);
  const [, hits, arp] = CX_RHYTHMS[song.rhythm];
  const out = [];
  const add = (step, steps, n, v, part, roll = 0, exact = false) => {
    const swing = Math.abs((step % 4) - 2) < 0.01 ? song.swing * 0.66 : 0;
    const jitter = exact ? 0 : (random() - 0.5) * song.humanize * 0.32;
    const s = Math.max(0, (step + swing + jitter) / 4 + roll);
    const l = Math.max(0.05, steps / 4 - roll - 0.01);
    const force = base * v * (1 + (random() - 0.5) * song.humanize * 0.35);
    if (n >= 0 && n <= 127 && s < length / 4) out.push({ s, l: Math.min(l, length / 4 - s), n, v: Math.max(0.05, Math.min(1, force)), part });
  };
  let at = 0, strokes = 0;
  song.chords.forEach((chord, index) => {
    const { notes, bass } = voicings[index], end = at + chord.steps;
    const strum = (list, step, steps, v) => {
      const down = song.rhythm === 'guitar' && strokes++ % 2;
      list.forEach((n, i) => {
        const place = down ? list.length - 1 - i : i;
        add(step, steps, n, v * (i === list.length - 1 ? 1.06 : 0.95), 'c', place * song.strum * (song.rhythm === 'guitar' ? 0.05 : 0.09));
      });
    };
    if (arp === 'harp') notes.forEach((n, i) => add(at + i * Math.min(1.5, chord.steps / 8), chord.steps - i * Math.min(1.5, chord.steps / 8), n, 0.9, 'c'));
    else if (arp === 'alberti') {
      const order = [0, notes.length - 1, Math.floor(notes.length / 2), notes.length - 1];
      for (let p = 0; p < chord.steps; p += 2) add(at + p, Math.min(1.9, chord.steps - p), notes[order[(p / 2) % 4]], p % 8 ? 0.75 : 0.95, 'c');
    } else if (arp) {
      const ladder = [...notes, notes[0] + 12];
      const path = arp === 'down' ? [...ladder].reverse() : arp === 'updown' || arp === 'fast' ? [...ladder, ...ladder.slice(1, -1).reverse()] : ladder;
      const every = arp === 'fast' ? 1 : 2;
      for (let p = 0, i = 0; p < chord.steps; p += every, i++) {
        const n = arp === 'random' ? ladder[Math.floor(random() * ladder.length)] : path[i % path.length];
        add(at + p, Math.min(every * 1.4, chord.steps - p), n, p % 8 ? 0.78 : 1, 'c');
      }
    } else if (!hits) strum(notes, at, chord.steps - 0.15, 1);
    else {
      let played = 0;
      for (let bar = Math.floor(at / 16) * 16; bar < end; bar += 16) {
        for (const [s, l, part, v] of hits) {
          const step = bar + s;
          if (step < at || step >= end) continue;
          const list = part === 'h' && notes.length > 2 ? notes.slice(1) : part === 'l' ? notes.slice(0, 2) : notes;
          strum(list, step, Math.min(l, end - step), v);
          played++;
        }
      }
      if (!played) strum(notes, at, chord.steps - 0.15, 1);
    }
    if (bass !== undefined) {
      const low = (step, steps, n, v) => add(step, steps, n, v * 0.98, 'b', 0, true);
      const fifth = bass + (chord.iv.includes(6) ? 6 : chord.iv.includes(8) ? 8 : 7);
      const pattern = CX_BASS_HITS[song.bass];
      if (song.bass === 'walking') {
        const next = voicings[(index + 1) % voicings.length].bass;
        for (let p = 0, i = 0; p < chord.steps; p += 4, i++) {
          const last = p + 4 >= chord.steps && i > 0;
          const n = last ? next + (random() < 0.5 ? 1 : -1) : i === 0 ? bass : bass + [chord.iv[1], chord.iv[2], chord.iv[3] ?? 12, 12][(i - 1) % 4];
          low(at + p, Math.min(3.8, chord.steps - p), n, i ? 0.82 : 1);
        }
      } else if (song.bass === 'fifth') {
        for (let p = 0, i = 0; p < chord.steps; p += 8, i++) low(at + p, Math.min(7.6, chord.steps - p), i % 2 ? fifth : bass, i % 2 ? 0.85 : 1);
      } else if (pattern) {
        let played = 0;
        for (let bar = Math.floor(at / 16) * 16; bar < end; bar += 16) {
          for (const [s, l, part, v] of pattern) {
            const step = bar + s;
            if (step < at || step >= end) continue;
            low(step, Math.min(l, end - step), part === 'o' ? bass + 12 : part === 'f' ? fifth : bass, v);
            played++;
          }
        }
        if (!played) low(at, chord.steps - 0.2, bass, 1);
      } else {
        low(at, chord.steps - 0.1, bass, 1);
        if (song.bass === 'octave') low(at, chord.steps - 0.1, bass + 12, 0.8);
      }
    }
    at = end;
  });
  // Une même note ne peut pas sonner deux fois : la précédente s'arrête quand la suivante commence.
  out.sort((a, b) => a.s - b.s || a.n - b.n);
  const sounding = new Map(), clean = [];
  for (const note of out) {
    const before = sounding.get(note.n);
    if (before && note.s - before.s < 0.03) { before.l = Math.max(before.l, note.l); continue; }
    if (before && before.s + before.l > note.s) before.l = Math.max(0.03, note.s - before.s - 0.005);
    sounding.set(note.n, note);
    clean.push(note);
  }
  return { length: length / 4, notes: clean };
}

/* ---------- fichier MIDI ---------- */
function cxMidiBlob(notes, bpm) {
  const PPQ = 960, events = [];
  for (const note of notes) {
    const on = Math.round(note.s * PPQ), off = Math.max(on + 1, Math.round((note.s + note.l) * PPQ));
    events.push([on, 1, 0x90, note.n, Math.max(1, Math.round(note.v * 127))], [off, 0, 0x80, note.n, 0]);
  }
  events.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const body = [];
  const delta = (v) => { const bytes = [v & 127]; while ((v >>= 7)) bytes.unshift((v & 127) | 128); body.push(...bytes); };
  const tempo = Math.round(60e6 / bpm);
  delta(0); body.push(0xff, 0x51, 3, (tempo >> 16) & 255, (tempo >> 8) & 255, tempo & 255);
  let last = 0;
  for (const [tick, , status, n, v] of events) { delta(tick - last); body.push(status, n, v); last = tick; }
  delta(0); body.push(0xff, 0x2f, 0);
  const head = [0x4d, 0x54, 0x68, 0x64, 0, 0, 0, 6, 0, 0, 0, 1, PPQ >> 8, PPQ & 255, 0x4d, 0x54, 0x72, 0x6b, (body.length >>> 24) & 255, (body.length >> 16) & 255, (body.length >> 8) & 255, body.length & 255];
  return new Blob([new Uint8Array([...head, ...body])], { type: 'audio/midi' });
}
