#pragma once

#include <juce_audio_basics/juce_audio_basics.h>
#include <array>
#include <atomic>
#include <memory>
#include <optional>
#include <vector>

// Grille d'accords composée par la page : contrôle des notes reçues, fichier MIDI,
// script de piano roll FL Studio et jeu en direct vers la sortie MIDI du plugin.
namespace lega::chords
{
struct Note
{
    double start = 0, length = 0; // en temps (noires)
    int pitch = 0;
    float velocity = 0;
    int channel = 0; // 0 : accords, 1 : basse séparée
};

struct Sequence
{
    std::vector<Note> notes;
    double length = 0, bpm = 120;
    juce::String name;
};

/** Notes envoyées par la page ; rien du tout si une seule valeur sort des bornes. */
std::optional<Sequence> parse (const juce::var& message);

bool writeMidi (const Sequence&, const juce::File& target);
/** Le script n'est écrit qu'à partir des nombres contrôlés : la page n'y place aucun code. */
juce::String pianoRollScript (const Sequence&);
/** Dossier des scripts de piano roll ; File() si FL Studio n'a pas de réglages sous `documents`. */
juce::File scriptsFolder (const juce::File& documents);
juce::String safeName (const juce::String& name);

class Player
{
public:
    /** Message « chords_set » de la page ; refusé en bloc s'il est invalide. */
    bool set (const juce::String& message);
    bool audition (const juce::var& message);

    /** Ce que le projet FL garde, et sa reprise (la lecture libre ne repart jamais toute seule). */
    juce::String state() const;
    void restore (const juce::String& message);

    juce::String song() const;
    bool follows() const noexcept { return follow.load(); }
    bool plays() const noexcept { return play.load(); }

    // Fil audio.
    void process (juce::MidiBuffer&, int samples, double sampleRate, double hostBpm,
                  std::optional<double> hostPosition, bool hostPlaying);
    void release (juce::MidiBuffer&);
    void reset() noexcept;

private:
    struct Held
    {
        double remaining = 0;
        int pitch = 0, channel = 0;
        bool on = false;
    };
    using Notes = std::array<Held, 64>;

    bool load (const juce::String& message, bool allowPlay);
    static void off (juce::MidiBuffer&, Held&, int at);
    static void releaseAll (juce::MidiBuffer&, Notes&, int at);
    static void on (juce::MidiBuffer&, Notes&, const Note&, double remaining, int at);
    static void expire (juce::MidiBuffer&, Notes&, double window, double perSample, int samples);
    void chase (juce::MidiBuffer&, const Sequence&, double position);

    juce::CriticalSection textLock;
    juce::String text, songText;

    juce::SpinLock lock; // le fil audio ne fait que l'essayer
    std::shared_ptr<const Sequence> sequence;
    std::array<Note, 32> pending {};
    int pendingCount = 0;
    bool changed = false;

    std::atomic<bool> follow { false }, play { false };

    // Propres au fil audio.
    Notes loop {}, heard {};
    bool running = false, synced = false;
    double position = 0;
};
}
