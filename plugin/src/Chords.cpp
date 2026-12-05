#include "Chords.h"
#include <algorithm>
#include <cmath>

namespace lega::chords
{
namespace
{
    constexpr int ticksPerBeat = 960, maxNotes = 4000;
    constexpr double maxBeats = 4096.0, epsilon = 1.0e-6;

    std::optional<double> number (const juce::var& v, double low, double high)
    {
        if (! (v.isInt() || v.isInt64() || v.isDouble()))
            return {};
        const double d = v;
        if (! std::isfinite (d) || d < low || d > high)
            return {};
        return d;
    }

    std::optional<std::vector<Note>> readNotes (const juce::var& list, double length, int limit)
    {
        const auto* items = list.getArray();
        if (items == nullptr || items->size() > limit)
            return {};

        std::vector<Note> notes;
        notes.reserve ((size_t) items->size());
        for (const auto& item : *items)
        {
            const auto* v = item.getArray();
            if (v == nullptr || v->size() != 5)
                return {};
            const auto start = number (v->getReference (0), 0.0, maxBeats);
            const auto duration = number (v->getReference (1), 1.0e-3, maxBeats);
            const auto pitch = number (v->getReference (2), 0.0, 127.0);
            const auto velocity = number (v->getReference (3), 0.0, 1.0);
            const auto channel = number (v->getReference (4), 0.0, 1.0);
            if (! (start && duration && pitch && velocity && channel) || *start >= length)
                return {};
            notes.push_back ({ *start, juce::jmin (*duration, length - *start), (int) *pitch,
                               juce::jmax (0.01f, (float) *velocity), (int) *channel });
        }

        // Deux fois la même note au même moment sur un canal : la précédente s'arrête quand la suivante part.
        std::stable_sort (notes.begin(), notes.end(), [] (const Note& a, const Note& b) { return a.start < b.start; });
        std::array<Note*, 256> last {};
        for (auto& n : notes)
        {
            auto*& previous = last[(size_t) (n.channel * 128 + n.pitch)];
            if (previous != nullptr)
                previous->length = juce::jmin (previous->length, n.start - previous->start);
            previous = &n;
        }
        notes.erase (std::remove_if (notes.begin(), notes.end(), [] (const Note& n) { return n.length < 1.0e-3; }), notes.end());
        return notes;
    }

    // Le script reste en ASCII : les accents passent par les échappements de Python.
    juce::String ascii (const juce::String& text)
    {
        juce::String out;
        for (auto p = text.getCharPointer(); ! p.isEmpty();)
        {
            const auto c = (juce::uint32) p.getAndAdvance();
            if (c < 128)
                out << juce::String::charToString ((juce::juce_wchar) c);
            else if (c < 0x10000)
                out << "\\u" << juce::String::toHexString ((int) c).paddedLeft ('0', 4);
            else
                out << "\\U" << juce::String::toHexString ((int) c).paddedLeft ('0', 8);
        }
        return out;
    }
}

std::optional<Sequence> parse (const juce::var& message)
{
    const auto length = number (message["length"], 0.25, maxBeats);
    const auto bpm = number (message["bpm"], 20.0, 999.0);
    if (! length || ! bpm)
        return {};
    auto notes = readNotes (message["notes"], *length, maxNotes);
    if (! notes)
        return {};
    return Sequence { std::move (*notes), *length, *bpm, safeName (message["name"].toString()) };
}

juce::String safeName (const juce::String& name)
{
    juce::String out;
    for (auto p = name.getCharPointer(); ! p.isEmpty();)
    {
        const auto c = p.getAndAdvance();
        if (juce::CharacterFunctions::isLetterOrDigit (c) || juce::String (" -_()").containsChar (c))
            out << juce::String::charToString (c);
    }
    out = out.trim().substring (0, 60).trim();
    // Noms que Windows réserve à ses périphériques.
    const juce::StringArray reserved { "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "lpt1", "lpt2", "lpt3" };
    return out.isEmpty() || reserved.contains (out, true) ? juce::String ("Accords") : out;
}

bool writeMidi (const Sequence& sequence, const juce::File& target)
{
    juce::MidiMessageSequence track;
    track.addEvent (juce::MidiMessage::tempoMetaEvent (juce::roundToInt (60.0e6 / sequence.bpm)), 0.0);
    const auto begin = [] (const Note& n) { return std::round (n.start * ticksPerBeat); };
    const auto end = [&] (const Note& n) { return juce::jmax (begin (n) + 1.0, std::round ((n.start + n.length) * ticksPerBeat)); };
    // Les fins d'abord : à date égale, une note s'arrête avant que la même ne reparte.
    for (const auto& n : sequence.notes)
        track.addEvent (juce::MidiMessage::noteOff (n.channel + 1, n.pitch), end (n));
    for (const auto& n : sequence.notes)
        track.addEvent (juce::MidiMessage::noteOn (n.channel + 1, n.pitch, n.velocity), begin (n));

    juce::MidiFile file;
    file.setTicksPerQuarterNote (ticksPerBeat);
    file.addTrack (track);

    if (target.getParentDirectory().createDirectory().failed())
        return false;
    juce::MemoryOutputStream bytes;
    return file.writeTo (bytes) && target.replaceWithData (bytes.getData(), bytes.getDataSize());
}

juce::String pianoRollScript (const Sequence& sequence)
{
    const auto decimal = [] (double v) { return juce::String (v, 4); };
    juce::String s;
    s << "# Fichier genere par LegaBrowser : a recreer apres un changement de grille.\n"
      << "import flpianoroll as flp\n\n"
      << "# (debut, duree) en temps, note MIDI, force, couleur\n"
      << "NOTES = [\n";
    for (const auto& n : sequence.notes)
        s << "    (" << decimal (n.start) << ", " << decimal (n.length) << ", " << n.pitch << ", "
          << decimal (n.velocity) << ", " << n.channel << "),\n";
    s << "]\n"
      << "LENGTH = " << decimal (sequence.length) << "\n\n\n"
      << "def createDialog():\n"
      << "    form = flp.ScriptDialog('LegaBrowser Accords', '" << ascii (safeName (sequence.name)) << " : "
      << juce::String ((int) sequence.notes.size()) << " notes')\n"
      << "    form.AddInputCombo('Notes d\\u00e9j\\u00e0 l\\u00e0', ['Garder', 'Remplacer'], 0)\n"
      << "    form.AddInputKnobInt('Mesure de d\\u00e9part', 1, 1, 256)\n"
      << "    form.AddInputKnobInt('R\\u00e9p\\u00e9titions', 1, 1, 32)\n"
      << "    form.AddInputKnobInt('Octave', 0, -3, 3)\n"
      << "    return form\n\n\n"
      << "def apply(form):\n"
      << "    ppq = flp.score.PPQ\n"
      << "    if form.GetInputValue('Notes d\\u00e9j\\u00e0 l\\u00e0') == 1:\n"
      << "        flp.score.clearNotes(True)\n"
      << "    first = (int(form.GetInputValue('Mesure de d\\u00e9part')) - 1) * 4\n"
      << "    shift = 12 * int(form.GetInputValue('Octave'))\n"
      << "    for turn in range(int(form.GetInputValue('R\\u00e9p\\u00e9titions'))):\n"
      << "        for start, length, number, velocity, color in NOTES:\n"
      << "            note = flp.Note()\n"
      << "            note.number = min(127, max(0, number + shift))\n"
      << "            note.time = int(round((first + turn * LENGTH + start) * ppq))\n"
      << "            note.length = max(1, int(round(length * ppq)))\n"
      << "            note.velocity = velocity\n"
      << "            note.color = color\n"
      << "            flp.score.addNote(note)\n";
    return s;
}

juce::File scriptsFolder (const juce::File& documents)
{
    const auto settings = documents.getChildFile ("Image-Line").getChildFile ("FL Studio").getChildFile ("Settings");
    return settings.isDirectory() ? settings.getChildFile ("Piano roll scripts") : juce::File();
}

/* ---------- réglages reçus de la page ---------- */
bool Player::load (const juce::String& message, bool allowPlay)
{
    const auto json = juce::JSON::parse (message);
    auto parsed = parse (json);
    if (! parsed)
        return false;

    auto fresh = std::make_shared<const Sequence> (std::move (*parsed));
    {
        const juce::ScopedLock guard (textLock);
        text = message;
        songText = json["song"].toString();
    }
    follow = (bool) json["follow"];
    play = allowPlay && (bool) json["play"];

    std::shared_ptr<const Sequence> old; // détruite ici, jamais sur le fil audio
    {
        const juce::SpinLock::ScopedLockType guard (lock);
        old = std::move (sequence);
        sequence = std::move (fresh);
        changed = true;
    }
    return true;
}

bool Player::set (const juce::String& message) { return load (message, true); }

void Player::restore (const juce::String& message)
{
    if (message.isNotEmpty())
        load (message, false);
}

juce::String Player::state() const
{
    const juce::ScopedLock guard (textLock);
    return text;
}

juce::String Player::song() const
{
    const juce::ScopedLock guard (textLock);
    return songText;
}

bool Player::audition (const juce::var& message)
{
    const auto notes = readNotes (message["notes"], 1.0, (int) pending.size());
    const auto* items = message["notes"].getArray();
    if (! notes || items == nullptr)
        return false;

    const juce::SpinLock::ScopedLockType guard (lock);
    pendingCount = (int) notes->size();
    for (int i = 0; i < pendingCount; ++i)
    {
        pending[(size_t) i] = (*notes)[(size_t) i];
        // Une écoute dure ce que la page demande, au-delà de la « boucle » d'un temps qui sert au contrôle.
        pending[(size_t) i].length = juce::jlimit (0.25, 16.0, (double) items->getReference (i)[1]);
    }
    return true;
}

/* ---------- jeu ---------- */
void Player::off (juce::MidiBuffer& midi, Held& h, int at)
{
    midi.addEvent (juce::MidiMessage::noteOff (h.channel + 1, h.pitch), at);
    h.on = false;
}

void Player::releaseAll (juce::MidiBuffer& midi, Notes& notes, int at)
{
    for (auto& h : notes)
        if (h.on)
            off (midi, h, at);
}

void Player::on (juce::MidiBuffer& midi, Notes& notes, const Note& n, double remaining, int at)
{
    Held* free = nullptr;
    for (auto& h : notes)
    {
        if (h.on && h.pitch == n.pitch && h.channel == n.channel)
            off (midi, h, at);
        if (! h.on && free == nullptr)
            free = &h;
    }
    if (free == nullptr)
        return;
    midi.addEvent (juce::MidiMessage::noteOn (n.channel + 1, n.pitch, n.velocity), at);
    *free = { remaining, n.pitch, n.channel, true };
}

// Arrête ce qui finit dans les `window` prochains temps et décompte le reste.
// Les fins sont arrondies un rien plus tôt que les départs : à date égale, la fin passe toujours avant.
void Player::expire (juce::MidiBuffer& midi, Notes& notes, double window, double perSample, int samples)
{
    for (auto& h : notes)
    {
        if (! h.on)
            continue;
        if (h.remaining < window)
            off (midi, h, juce::jlimit (0, samples - 1, (int) (h.remaining / perSample - 0.01)));
        else
            h.remaining -= window;
    }
}

// Après un saut ou un changement de grille : ce qui devrait sonner ici sonne, sans réattaquer ce qui sonne déjà.
void Player::chase (juce::MidiBuffer& midi, const Sequence& s, double at)
{
    const auto here = std::fmod (at, s.length);
    const auto find = [&] (int pitch, int channel) -> const Note*
    {
        for (const auto& n : s.notes)
            if (n.pitch == pitch && n.channel == channel && n.start < here - epsilon && n.start + n.length > here + epsilon)
                return &n;
        return nullptr;
    };
    for (auto& h : loop)
    {
        if (! h.on)
            continue;
        if (const auto* n = find (h.pitch, h.channel))
            h.remaining = n->start + n->length - here;
        else
            off (midi, h, 0);
    }
    for (const auto& n : s.notes)
    {
        if (n.start >= here - epsilon || n.start + n.length <= here + 0.05)
            continue;
        bool already = false;
        for (const auto& h : loop)
            already = already || (h.on && h.pitch == n.pitch && h.channel == n.channel);
        if (! already)
            on (midi, loop, n, n.start + n.length - here, 0);
    }
}

void Player::process (juce::MidiBuffer& midi, int samples, double sampleRate, double hostBpm,
                      std::optional<double> hostPosition, bool hostPlaying)
{
    if (samples <= 0 || sampleRate <= 0.0)
        return;

    const juce::SpinLock::ScopedTryLockType guard (lock);
    if (! guard.isLocked())
        return; // la grille change à cet instant : le bloc suivant rattrape

    const auto wanted = follow.load(), free = play.load();
    const auto sync = (wanted || free) && hostPlaying && hostPosition && *hostPosition >= 0.0;
    const auto active = sequence != nullptr && (sync || free);
    const auto bpm = sync && hostBpm > 0.0 ? hostBpm : sequence != nullptr ? sequence->bpm : 120.0;
    const auto perSample = bpm / (60.0 * sampleRate), window = perSample * samples;

    // Écoute d'un accord seul, indépendante de la boucle.
    if (pendingCount > 0)
        releaseAll (midi, heard, 0);
    expire (midi, heard, window, perSample, samples);
    for (int i = 0; i < pendingCount; ++i)
    {
        const auto& n = pending[(size_t) i];
        on (midi, heard, n, juce::jmax (0.0, n.length - window), 0);
    }
    pendingCount = 0;

    if (! active)
    {
        releaseAll (midi, loop, 0);
        running = changed = false;
        return;
    }

    const auto& s = *sequence;
    bool jumped = ! running || sync != synced;
    if (sync)
    {
        // L'écart toléré absorbe les arrondis et rattrape un bloc sauté ; au-delà, FL s'est déplacé.
        jumped = jumped || std::abs (*hostPosition - position) > 2.0 * window + 0.01;
        if (jumped)
            position = *hostPosition;
    }
    else if (jumped)
        position = 0.0;

    const auto from = position;
    const auto to = sync ? *hostPosition + window : from + window;
    const auto span = juce::jmax (0.0, to - from);

    if (jumped)
        releaseAll (midi, loop, 0);
    if (jumped || changed)
        chase (midi, s, from);
    changed = false;

    expire (midi, loop, span, perSample, samples);

    for (auto turn = std::floor (from / s.length); turn * s.length < to; turn += 1.0)
    {
        for (const auto& n : s.notes)
        {
            const auto at = turn * s.length + n.start;
            if (at < from - epsilon || at >= to - epsilon)
                continue;
            const auto offset = juce::jlimit (0, samples - 1, (int) ((at - from) / perSample + 0.01));
            const auto left = at - from + n.length - span;
            on (midi, loop, n, juce::jmax (0.0, left), offset);
            if (left < 0.0)
                for (auto& h : loop)
                    if (h.on && h.pitch == n.pitch && h.channel == n.channel)
                        off (midi, h, juce::jlimit (offset, samples - 1, (int) ((at - from + n.length) / perSample - 0.01)));
        }
    }

    position = juce::jmax (from, to);
    running = true;
    synced = sync;
}

void Player::release (juce::MidiBuffer& midi)
{
    releaseAll (midi, loop, 0);
    releaseAll (midi, heard, 0);
    running = false;
}

// Les notes tenues restent connues : le bloc suivant les arrêtera proprement.
void Player::reset() noexcept { running = false; }
}
