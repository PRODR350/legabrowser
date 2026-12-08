//! Décodage audio, forme d'onde, tempo et tonalité.

use anyhow::{anyhow, Result};
use rustfft::{num_complex::Complex, FftPlanner};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::{Duration, Instant};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const PEAKS: usize = 160;
const BLOCK: usize = 256;
const ANALYSIS_SECONDS: usize = 90;

pub struct Decoded {
    pub sample_rate: u32,
    pub channels: u32,
    pub bit_depth: Option<u32>,
    pub frames: u64,
    pub mono: Vec<f32>,
    pub peaks: Vec<u8>,
}

/// Portion d'un fichier présentée comme un fichier à part entière.
struct Slice {
    file: File,
    start: u64,
    len: u64,
    pos: u64,
}

impl Read for Slice {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.len.saturating_sub(self.pos).min(buf.len() as u64) as usize;
        self.file.seek(SeekFrom::Start(self.start + self.pos))?;
        let n = self.file.read(&mut buf[..left])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Slice {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let pos = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => self.len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = pos.ok_or(std::io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

impl MediaSource for Slice {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}

/// Les packs d'usine de FL Studio rangent de l'Ogg Vorbis dans un conteneur WAV.
/// Renvoie le flux Ogg s'il y en a un.
fn embedded_ogg(path: &Path) -> Option<Slice> {
    let mut file = File::open(path).ok()?;
    let total = file.metadata().ok()?.len();
    let mut head = [0u8; 12];
    file.read_exact(&mut head).ok()?;
    if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
        return None;
    }
    let mut at = 12u64;
    while at + 8 <= total {
        let mut chunk = [0u8; 8];
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut chunk).ok()?;
        let size = u64::from(u32::from_le_bytes(chunk[4..].try_into().ok()?));
        if &chunk[..4] == b"data" {
            let mut magic = [0u8; 4];
            file.read_exact(&mut magic).ok()?;
            let start = at + 8;
            return (&magic == b"OggS").then(|| Slice { file, start, len: size.min(total - start), pos: 0 });
        }
        at += 8 + size + (size & 1);
    }
    None
}

fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Formats rares : on remet leur copie WAV, que les logiciels de musique ouvrent.
pub fn rare(path: &Path) -> bool {
    matches!(extension(path).as_str(), "aifc" | "aac" | "opus" | "wma" | "caf" | "w64")
}

/// Formats que le navigateur ne sait pas lire tels quels.
pub fn needs_conversion(path: &Path) -> bool {
    match extension(path).as_str() {
        "aif" | "aiff" => true,
        "wav" => !browser_wav(path).unwrap_or(true),
        _ => false,
    }
}

/// `None` : l'en-tête ne se lit pas comme un WAV, le navigateur reconnaîtra peut-être le contenu.
fn browser_wav(path: &Path) -> Option<bool> {
    let mut file = File::open(path).ok()?;
    let total = file.metadata().ok()?.len();
    let mut head = [0u8; 12];
    file.read_exact(&mut head).ok()?;
    if &head[..4] == b"RF64" || &head[..4] == b"BW64" {
        return Some(false);
    }
    if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
        return None;
    }
    let (mut at, mut format) = (12u64, false);
    while at + 8 <= total {
        let mut chunk = [0u8; 8];
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut chunk).ok()?;
        let size = u64::from(u32::from_le_bytes(chunk[4..].try_into().ok()?));
        let mut body = [0u8; 26];
        let n = file.read(&mut body).ok()?;
        match &chunk[..4] {
            b"fmt " if n >= 16 => {
                let word = |i: usize| u16::from_le_bytes([body[i], body[i + 1]]);
                // Le format « extensible » écrit le véritable codec plus loin.
                let codec = if word(0) == 0xFFFE && n >= 26 { word(24) } else { word(0) };
                format = match codec {
                    1 => [8, 16, 24, 32].contains(&word(14)),
                    3 => word(14) == 32,
                    6 | 7 => true,
                    _ => false,
                };
                if !format {
                    return Some(false);
                }
            }
            b"data" => return Some(format && size > 0 && !body.starts_with(b"OggS")),
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    Some(false)
}

fn open(path: &Path) -> Result<symphonia::core::probe::ProbeResult> {
    let mut hint = Hint::new();
    let source: Box<dyn MediaSource> = match embedded_ogg(path) {
        Some(ogg) => {
            hint.with_extension("ogg");
            Box::new(ogg)
        }
        None => {
            if let Some(e) = path.extension().and_then(|e| e.to_str()) {
                hint.with_extension(e);
            }
            Box::new(File::open(path)?)
        }
    };
    let mss = MediaSourceStream::new(source, Default::default());
    Ok(symphonia::default::get_probe().format(
        &hint,
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    )?)
}

/// Appelle `sink(échantillons entrelacés, canaux, fréquence)` pour chaque paquet.
fn for_each_packet(
    path: &Path,
    mut sink: impl FnMut(&[f32], usize, u32) -> Result<()>,
) -> Result<Option<u32>> {
    let mut format = open(path)?.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| anyhow!("aucune piste audio"))?;
    let (id, bits) = (track.id, track.codec_params.bits_per_sample);
    let mut decoder =
        symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default())?;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        };
        if packet.track_id() != id {
            continue;
        }
        let audio = match decoder.decode(&packet) {
            Ok(a) => a,
            Err(SymError::DecodeError(_)) => continue,
            Err(e) => return Err(e.into()),
        };
        let spec = *audio.spec();
        let mut buf = SampleBuffer::<f32>::new(audio.capacity() as u64, spec);
        buf.copy_interleaved_ref(audio);
        sink(buf.samples(), spec.channels.count().max(1), spec.rate)?;
    }
    Ok(bits)
}

pub fn decode(path: &Path) -> Result<Decoded> {
    let (mut rate, mut channels, mut frames) = (0u32, 0usize, 0u64);
    let mut mono = Vec::new();
    let mut blocks: Vec<f32> = Vec::new();
    let (mut peak, mut count) = (0f32, 0usize);
    let bit_depth = for_each_packet(path, |data, ch, sr| {
        rate = sr;
        channels = ch;
        for frame in data.chunks_exact(ch) {
            let v = frame.iter().sum::<f32>() / ch as f32;
            peak = frame.iter().fold(peak, |p, s| p.max(s.abs()));
            count += 1;
            if count == BLOCK {
                blocks.push(peak);
                peak = 0.0;
                count = 0;
            }
            if mono.len() < sr as usize * ANALYSIS_SECONDS {
                mono.push(v);
            }
            frames += 1;
        }
        Ok(())
    })?;
    if count > 0 {
        blocks.push(peak);
    }
    if frames == 0 || rate == 0 {
        return Err(anyhow!("fichier audio vide"));
    }
    let max = blocks.iter().cloned().fold(0f32, f32::max).max(1e-6);
    let n = blocks.len();
    let peaks = (0..PEAKS)
        .map(|i| {
            let a = i * n / PEAKS;
            let b = ((i + 1) * n / PEAKS).clamp(a + 1, n);
            let v = blocks[a.min(n - 1)..b].iter().cloned().fold(0f32, f32::max);
            (v / max * 255.0) as u8
        })
        .collect();
    Ok(Decoded { sample_rate: rate, channels: channels as u32, bit_depth, frames, mono, peaks })
}

/// Un décodeur qui panique sur un fichier corrompu rend une erreur.
pub fn decode_safe(path: &Path) -> Result<Decoded> {
    std::panic::catch_unwind(|| decode(path)).map_err(|_| anyhow!("décodage interrompu"))?
}

/// Copie WAV lisible partout, gardée dans `dir` et fabriquée au besoin ; l'original n'est pas touché.
pub fn playable_copy(dir: &Path, id: i64, size: i64, src: &Path) -> Result<PathBuf> {
    // Deux versions de même taille doivent recevoir deux écoutes différentes.
    let modified = src.metadata()?.modified()?.duration_since(std::time::UNIX_EPOCH)?.as_nanos();
    let copy = dir.join(format!("{id}-{size}-{modified}.wav"));
    if copy.is_file() {
        return Ok(copy);
    }
    static SERIAL: AtomicUsize = AtomicUsize::new(0);
    let part = dir.join(format!("{id}-{size}.{}.part", SERIAL.fetch_add(1, SeqCst)));
    let made = std::panic::catch_unwind(|| to_wav(src, &part))
        .unwrap_or_else(|_| Err(anyhow!("décodage interrompu")))
        .or_else(|first| ffmpeg(src, &part).map_err(|e| anyhow!("{first:#} ; {e:#}")))
        .and_then(|()| Ok(std::fs::rename(&part, &copy)?));
    if made.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    made.map(|()| copy)
}

/// Second décodeur, pour les codecs rares et les en-têtes abîmés.
fn ffmpeg(src: &Path, dst: &Path) -> Result<()> {
    // Un WAV jamais finalisé annonce une longueur nulle : on la relit alors jusqu'au bout du fichier.
    let attempts: &[&[&str]] =
        if extension(src) == "wav" { &[&[], &["-ignore_length", "1"]] } else { &[&[]] };
    let file = |p: &Path| {
        let mut s = std::ffi::OsString::from("file:");
        s.push(p);
        s
    };
    let mut last = anyhow!("ffmpeg indisponible");
    for extra in attempts {
        let program = std::env::var_os("LS_FFMPEG").unwrap_or_else(|| "ffmpeg".into());
        let mut child = Command::new(program)
            .args(["-nostdin", "-v", "error", "-y", "-err_detect", "ignore_err"])
            // Un fichier déposé ne doit faire lire ni le réseau ni une liste d'autres fichiers.
            .args(["-protocol_whitelist", "file"])
            .args(["-format_whitelist", "wav,w64,aiff,caf,au,mp3,flac,ogg,mov,aac,matroska,asf"])
            .args(*extra)
            .arg("-i")
            .arg(file(src))
            .args(["-map", "0:a:0", "-t", "1800", "-c:a", "pcm_s16le", "-f", "wav"])
            .arg(file(dst))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| anyhow!("ffmpeg indisponible : {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(180);
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break Some(status);
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        // 100 octets : un en-tête seul ne contient aucun son.
        if status.is_some_and(|s| s.success()) && std::fs::metadata(dst).is_ok_and(|m| m.len() > 100) {
            return Ok(());
        }
        last = anyhow!("aucun son récupérable dans le fichier");
    }
    Err(last)
}

/// Convertit en WAV 16 bits pour la pré-écoute.
pub fn to_wav(src: &Path, dst: &Path) -> Result<()> {
    let mut writer: Option<hound::WavWriter<std::io::BufWriter<File>>> = None;
    for_each_packet(src, |data, ch, sr| {
        if writer.is_none() {
            let spec = hound::WavSpec {
                channels: ch as u16,
                sample_rate: sr,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            writer = Some(hound::WavWriter::create(dst, spec)?);
        }
        let w = writer.as_mut().unwrap();
        for s in data {
            w.write_sample((s.clamp(-1.0, 1.0) * 32767.0) as i16)?;
        }
        Ok(())
    })?;
    writer.ok_or_else(|| anyhow!("fichier audio vide"))?.finalize()?;
    Ok(())
}

fn spectra(x: &[f32], size: usize, hop: usize, mut f: impl FnMut(&[f32])) {
    if x.is_empty() {
        return;
    }
    let fft = FftPlanner::<f32>::new().plan_fft_forward(size);
    let window: Vec<f32> = (0..size)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos())
        .collect();
    let mut buf = vec![Complex::new(0.0, 0.0); size];
    let mut mags = vec![0f32; size / 2];
    let mut start = 0;
    loop {
        for (i, b) in buf.iter_mut().enumerate() {
            *b = Complex::new(x.get(start + i).copied().unwrap_or(0.0) * window[i], 0.0);
        }
        fft.process(&mut buf);
        for (m, c) in mags.iter_mut().zip(&buf) {
            *m = c.norm();
        }
        f(&mags);
        start += hop;
        if start + size > x.len() {
            break;
        }
    }
}

/// Tempo par autocorrélation de l'enveloppe d'attaques.
pub fn detect_bpm(mono: &[f32], sr: u32) -> Option<f64> {
    const HOP: usize = 256;
    let duration = mono.len() as f64 / f64::from(sr);
    if duration < 1.5 {
        return None;
    }
    let mut prev = vec![0f32; 512];
    let mut flux = Vec::new();
    let mut level = 0f64;
    spectra(mono, 1024, HOP, |mags| {
        let mut sum = 0.0;
        for (p, m) in prev.iter_mut().zip(mags) {
            let v = (1.0 + 10.0 * m).ln();
            sum += (v - *p).max(0.0);
            level += f64::from(v);
            *p = v;
        }
        flux.push(sum);
    });
    let n = flux.len();
    // Un son tenu n'a pas d'attaques : ses battements ne doivent pas passer pour un tempo.
    let strongest = flux.iter().skip(4).cloned().fold(0f32, f32::max);
    if f64::from(strongest) < 0.2 * level / n as f64 {
        return None;
    }
    let mean = flux.iter().sum::<f32>() / n as f32;
    let env: Vec<f32> = flux.iter().map(|v| v - mean).collect();
    let energy = env.iter().map(|v| v * v).sum::<f32>() / n as f32;
    if energy < 1e-6 {
        return None;
    }
    let fps = f64::from(sr) / HOP as f64;
    let ac = |lag: usize| -> f64 {
        if lag >= n {
            return 0.0;
        }
        let s: f32 = (0..n - lag).map(|i| env[i] * env[i + lag]).sum();
        f64::from(s / (n - lag) as f32 / energy)
    };
    let min = (fps * 60.0 / 200.0).floor() as usize;
    let max = ((fps * 60.0 / 60.0).ceil() as usize).min(n * 3 / 4);
    if max <= min + 2 {
        return None;
    }
    let (mut best, mut best_score) = (0, f64::MIN);
    for lag in min..=max {
        let bpm = 60.0 * fps / lag as f64;
        let prior = (-0.5 * ((bpm / 120.0).log2() / 0.9).powi(2)).exp();
        let score = (ac(lag) + 0.5 * ac(lag * 2)) * prior;
        if score > best_score {
            (best, best_score) = (lag, score);
        }
    }
    if best == 0 || ac(best) < 0.1 {
        return None;
    }
    let (a, b, c) = (ac(best - 1), ac(best), ac(best + 1));
    let denom = a - 2.0 * b + c;
    let delta = if denom.abs() > 1e-9 { (0.5 * (a - c) / denom).clamp(-0.5, 0.5) } else { 0.0 };
    let est = 60.0 * fps / (best as f64 + delta);

    // Une boucle contient un nombre entier de temps : bien plus précis que l'estimation brute.
    if duration <= 40.0 {
        let snapped = [4.0, 8.0, 16.0, 32.0, 64.0]
            .iter()
            .map(|beats| beats * 60.0 / duration)
            .filter(|c| (c - est).abs() / est < 0.04)
            .min_by(|a, b| (a - est).abs().total_cmp(&(b - est).abs()));
        if let Some(c) = snapped {
            return Some((c * 100.0).round() / 100.0);
        }
    }
    Some(if (est - est.round()).abs() < 0.6 { est.round() } else { (est * 10.0).round() / 10.0 })
}

/// Tonalité par chromagramme corrélé aux profils de Krumhansl.
pub fn detect_key(mono: &[f32], sr: u32) -> Option<(u8, bool)> {
    const SIZE: usize = 8192;
    if mono.len() < SIZE / 2 {
        return None;
    }
    let mut chroma = [0f64; 12];
    let bin_hz = f64::from(sr) / SIZE as f64;
    spectra(mono, SIZE, SIZE / 2, |m| {
        for i in 2..m.len() - 1 {
            let f = i as f64 * bin_hz;
            if !(55.0..2000.0).contains(&f) || m[i] <= m[i - 1] || m[i] < m[i + 1] || m[i] < 1.0 {
                continue;
            }
            let (a, b, c) = (f64::from(m[i - 1]), f64::from(m[i]), f64::from(m[i + 1]));
            let denom = a - 2.0 * b + c;
            let delta = if denom.abs() > 1e-9 { 0.5 * (a - c) / denom } else { 0.0 };
            let midi = 69.0 + 12.0 * ((i as f64 + delta) * bin_hz / 440.0).log2();
            chroma[(midi.round() as i64).rem_euclid(12) as usize] += b.sqrt();
        }
    });
    const MAJOR: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
    const MINOR: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
    let corr = |profile: &[f64; 12], root: usize| {
        let ma = chroma.iter().sum::<f64>() / 12.0;
        let mb = profile.iter().sum::<f64>() / 12.0;
        let (mut num, mut da, mut db) = (0.0, 0.0, 0.0);
        for i in 0..12 {
            let a = chroma[(i + root) % 12] - ma;
            let b = profile[i] - mb;
            num += a * b;
            da += a * a;
            db += b * b;
        }
        if da <= 0.0 { 0.0 } else { num / (da * db).sqrt() }
    };
    let mut best = (0u8, false, f64::MIN);
    for root in 0..12 {
        for (profile, minor) in [(&MAJOR, false), (&MINOR, true)] {
            let r = corr(profile, root);
            if r > best.2 {
                best = (root as u8, minor, r);
            }
        }
    }
    (best.2 >= 0.65).then_some((best.0, best.1))
}

/// Tonalité à afficher : majeure ou mineure pour une boucle, la seule note pour un son joué seul.
/// Rien pour les sons sans hauteur ni pour les boucles de batterie.
pub fn find_key(mono: &[f32], sr: u32, is_loop: bool, category: &str) -> Option<(u8, Option<bool>)> {
    let drum = crate::meta::DRUM_CATEGORIES.contains(&category);
    let chord = || (!drum).then(|| detect_key(mono, sr)).flatten().map(|k| (k.0, Some(k.1)));
    if is_loop {
        return chord();
    }
    if ["hat", "cymbal", "drums"].contains(&category) {
        return None;
    }
    detect_note(mono, sr).map(|note| (note, None)).or_else(chord)
}

/// Note d'un son joué seul (kick, 808, note tenue) : hauteur suivie par la méthode YIN ; rien si le
/// son est surtout du bruit ou ne se fixe sur aucune note.
pub fn detect_note(mono: &[f32], sr: u32) -> Option<u8> {
    const WINDOW: usize = 768;
    const HOP: usize = 256;
    // Réduit vers 11 kHz : les fondamentales cherchées restent sous 2 kHz.
    let step = (sr / 11_000).max(1) as usize;
    let rate = f64::from(sr) / step as f64;
    let x: Vec<f32> = mono.chunks_exact(step).take((rate * 3.0) as usize).map(|c| c.iter().sum::<f32>() / step as f32).collect();
    let (min_lag, max_lag) = ((rate / 2000.0) as usize, (rate / 30.0).ceil() as usize);
    // L'attaque d'une frappe glisse en hauteur : sur un son assez long, elle est laissée de côté.
    let mut at = if x.len() as f64 > 0.25 * rate { (0.04 * rate) as usize } else { 0 };
    let mut frames = Vec::new();
    let mut d = vec![0f32; max_lag + 2];
    while at + WINDOW + max_lag + 1 <= x.len() {
        let head = &x[at..at + WINDOW];
        let level = (head.iter().map(|v| v * v).sum::<f32>() / WINDOW as f32).sqrt();
        let mut sum = 0.0;
        for lag in 1..=max_lag + 1 {
            let diff: f32 = head.iter().zip(&x[at + lag..]).map(|(a, b)| (a - b) * (a - b)).sum();
            sum += diff;
            d[lag] = if sum > 0.0 { diff * lag as f32 / sum } else { 1.0 };
        }
        d[0] = 1.0;
        let pitch = (min_lag.max(2)..=max_lag).find(|&l| d[l] < 0.15).map(|mut l| {
            while l < max_lag && d[l + 1] < d[l] {
                l += 1;
            }
            let (a, b, c) = (d[l - 1], d[l], d[l + 1]);
            let denom = a - 2.0 * b + c;
            let delta = if denom.abs() > 1e-9 { (0.5 * (a - c) / denom).clamp(-0.5, 0.5) } else { 0.0 };
            let midi = 69.0 + 12.0 * (rate / f64::from(l as f32 + delta) / 440.0).log2();
            ((midi.round() as i64).rem_euclid(12) as usize, 1.0 - b.max(0.0))
        });
        frames.push((level, pitch));
        at += HOP;
    }
    let loudest = frames.iter().fold(0f32, |m, f| m.max(f.0));
    let mut notes = [0f32; 12];
    let (mut total, mut voiced) = (0f32, 0f32);
    for (level, pitch) in frames.into_iter().filter(|f| f.0 > 0.001 && f.0 >= 0.1 * loudest) {
        total += level;
        if let Some((note, clarity)) = pitch {
            notes[note] += level * clarity;
            voiced += level * clarity;
        }
    }
    let (note, weight) = notes.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    (*weight > 0.0 && *weight >= 0.6 * voiced && *weight >= 0.35 * total).then_some(note as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_copy_changes_when_source_changes_at_same_size() {
        use std::fs::{FileTimes, OpenOptions};
        use std::time::SystemTime;

        let unique = SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("legabrowser-preview-{}-{unique}", std::process::id()));
        let copies = dir.join("copies");
        std::fs::create_dir_all(&copies).unwrap();
        let source = dir.join("source.wav");
        let write = |sample| {
            let spec = hound::WavSpec {
                channels: 1, sample_rate: 8_000, bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut wav = hound::WavWriter::create(&source, spec).unwrap();
            for _ in 0..800 { wav.write_sample::<i16>(sample).unwrap(); }
            wav.finalize().unwrap();
        };
        write(1_000);
        let size = source.metadata().unwrap().len() as i64;
        let first = playable_copy(&copies, 7, size, &source).unwrap();
        let first_bytes = std::fs::read(&first).unwrap();
        write(-1_000);
        OpenOptions::new().write(true).open(&source).unwrap().set_times(
            FileTimes::new().set_modified(SystemTime::now() + Duration::from_secs(30)),
        ).unwrap();
        assert_eq!(source.metadata().unwrap().len() as i64, size);
        let second = playable_copy(&copies, 7, size, &source).unwrap();
        assert_ne!(first, second);
        assert_ne!(first_bytes, std::fs::read(&second).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn click_track_tempo() {
        let sr = 44100;
        let beat = sr as usize * 60 / 125;
        let x: Vec<f32> = (0..beat * 16)
            .map(|i| {
                let t = i % beat;
                if t < 600 { ((t * 7919 % 100) as f32 / 50.0 - 1.0) * (1.0 - t as f32 / 600.0) } else { 0.0 }
            })
            .collect();
        let bpm = detect_bpm(&x, sr).expect("tempo");
        assert!((bpm - 125.0).abs() < 0.5, "{bpm}");
    }

    #[test]
    fn single_notes_and_noise() {
        let sr = 44100u32;
        let tone = |seconds: f32, f: &dyn Fn(f32) -> f32| -> Vec<f32> {
            (0..(sr as f32 * seconds) as usize).map(|i| f(i as f32 / sr as f32)).collect()
        };
        // Kick : la hauteur chute de 175 Hz puis tient sur un la grave.
        let kick = tone(0.45, &|t| {
            let phase = 55.0 * t + 120.0 * 0.012 * (1.0 - (-t / 0.012).exp());
            (std::f32::consts::TAU * phase).sin() * (-t / 0.18).exp()
        });
        assert_eq!(detect_note(&kick, sr), Some(9));
        let saw = tone(0.8, &|t| 2.0 * (138.59 * t).fract() - 1.0);
        assert_eq!(detect_note(&saw, sr), Some(1));
        let bell = tone(0.3, &|t| (std::f32::consts::TAU * 1046.5 * t).sin() * 0.5);
        assert_eq!(detect_note(&bell, sr), Some(0));
        let mut state = 7u32;
        let noise: Vec<f32> = (0..sr / 2)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 16) as f32 / 32768.0 - 1.0
            })
            .collect();
        assert_eq!(detect_note(&noise, sr), None);
        assert_eq!(detect_note(&vec![0.0; sr as usize], sr), None);
        assert_eq!(find_key(&kick, sr, false, "kick"), Some((9, None)));
        assert_eq!(find_key(&saw, sr, false, "hat"), None);
        assert_eq!(find_key(&saw, sr, true, "drums"), None);
    }

    #[test]
    fn chord_key() {
        let sr = 44100;
        let x: Vec<f32> = (0..sr * 3)
            .map(|i| {
                let t = i as f32 / sr as f32;
                [220.0, 261.63, 329.63, 440.0]
                    .iter()
                    .map(|f| (std::f32::consts::TAU * f * t).sin() * 0.2)
                    .sum()
            })
            .collect();
        assert_eq!(detect_key(&x, sr as u32), Some((9, true)));
        assert_eq!(detect_bpm(&x, sr as u32), None);
    }
}
