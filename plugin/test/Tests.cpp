#include <juce_audio_processors/juce_audio_processors.h>
#include <iostream>
#include <set>
#include "../src/Files.h"
#include "../src/Processor.h"

namespace
{
    int failures = 0;

    void check (bool ok, const char* what)
    {
        std::cout << (ok ? "ok    " : "ECHEC ") << what << std::endl;
        failures += ok ? 0 : 1;
    }

    struct Head final : juce::AudioPlayHead
    {
        double bpm = 0, ppq = 0;
        bool playing = false;
        juce::Optional<PositionInfo> getPosition() const override
        {
            PositionInfo p;
            p.setBpm (bpm);
            p.setPpqPosition (ppq);
            p.setIsPlaying (playing);
            return p;
        }
    };

    void paths()
    {
        lega::Config c;
        c.save = juce::File::getCurrentWorkingDirectory().getChildFile ("save");
        const lega::Remote base { 1, 4, "ab", "k.wav", "up", "3/Kicks/k.wav", "My Pack" };

        const auto p = lega::destination (c, base);
        check (p && *p == c.save.getChildFile ("My Pack").getChildFile ("Kicks").getChildFile ("k.wav"), "destination rangee par pack");

        auto bad = base;
        bad.pack = "..";
        check (! lega::destination (c, bad), "pack .. refuse");
        bad = base;
        bad.relPath = "3/../k.wav";
        check (! lega::destination (c, bad), "chemin .. refuse");
        bad = base;
        bad.filename = "k.exe";
        check (! lega::destination (c, bad), "extension executable refusee");

        check (lega::origin ("HTTP://LocalHost:8787/a#b") == "http://localhost:8787", "origine normalisee");
        check (lega::origin ("file:///c:/x").isEmpty() && lega::origin ("http://a@evil.com").isEmpty(), "origines refusees");
    }

    void tempo()
    {
        LegaProcessor processor;
        Head head;
        juce::AudioBuffer<float> buffer (2, 256);
        juce::MidiBuffer midi;
        processor.setPlayHead (&head);
        processor.prepareToPlay (48000.0, 256);

        check (processor.getHostBpm() == 0.0, "tempo inconnu avant le premier bloc");
        for (const auto bpm : { 140.0, 93.5 })
        {
            head.bpm = bpm;
            processor.processBlock (buffer, midi);
            check (processor.getHostBpm() == bpm, "tempo de l'hote lu");
        }
        check (buffer.getMagnitude (0, 256) == 0.0f, "sortie muette");
    }

    // Une grille d'une mesure : deux accords et une basse brève sur le second canal.
    juce::String grid (bool follow, bool play, const juce::String& notes
                       = "[0,2,60,0.8,0],[0,2,64,0.7,0],[0,2,67,0.7,0],[2,2,62,0.8,0],[2,2,65,0.7,0],[2,2,69,0.7,0],[3.5,0.5,36,0.9,1]")
    {
        return juce::String (R"({"cmd":"chords_set","name":"Test","bpm":120,"length":4,"song":"{\"v\":1}","follow":)")
               + (follow ? "true" : "false") + ",\"play\":" + (play ? "true" : "false") + ",\"notes\":[" + notes + "]}";
    }

    void chordMessages (const juce::File& work)
    {
        namespace chords = lega::chords;
        const auto good = chords::parse (juce::JSON::parse (grid (true, false)));
        check (good && good->notes.size() == 7 && good->length == 4.0 && good->bpm == 120.0, "grille lue");

        const auto refused = [] (const juce::String& json) { return ! chords::parse (juce::JSON::parse (json)); };
        bool all = true;
        for (const auto* bad : { "[0,1,128,0.5,0]", "[0,1,-1,0.5,0]", "[4,1,60,0.5,0]", "[-1,1,60,0.5,0]", "[0,0,60,0.5,0]",
                                 "[0,1,60,2,0]", "[0,1,60,0.5,2]", "[0,1,60,0.5]", "[0,1,\"60\",0.5,0]", "\"x\"", "[0,1,true,0.5,0]" })
            all = all && refused (grid (true, false, bad));
        check (all, "notes hors bornes refusees");
        check (refused ("{}") && refused ("[]") && refused (R"({"length":4,"bpm":0,"notes":[]})")
                   && refused (R"({"length":99999,"bpm":120,"notes":[]})"), "grilles incompletes refusees");
        juce::StringArray many;
        for (int i = 0; i < 4001; ++i)
            many.add ("[0,1,60,0.5,0]");
        check (refused (grid (true, false, many.joinIntoString (","))), "trop de notes refuse");

        const auto clipped = chords::parse (juce::JSON::parse (grid (true, false, "[3,9,60,0.5,0],[0,4,50,0.5,0],[1,1,50,0.5,0]")));
        check (clipped && clipped->notes.size() == 3 && clipped->notes[0].length == 1.0 && clipped->notes[2].length == 1.0,
               "notes coupees a la fin et avant leur repetition");

        const auto hostile = chords::safeName ("..\\..\\x'); import os #\n\"\"\"");
        check (! hostile.containsAnyOf ("\\/.'\"#;\n"), "nom de grille nettoye");
        check (chords::safeName ("con") == "Accords" && chords::safeName ("///") == "Accords", "noms reserves remplaces");

        if (! good)
            return;
        const auto file = work.getChildFile ("accords.mid");
        check (chords::writeMidi (*good, file), "fichier midi ecrit");
        juce::FileInputStream in (file);
        juce::MidiFile midi;
        check (in.openedOk() && midi.readFrom (in) && midi.getTimeFormat() == 960 && midi.getNumTracks() >= 1, "fichier midi relu");
        if (midi.getNumTracks() >= 1)
        {
            auto track = *midi.getTrack (midi.getNumTracks() - 1);
            track.updateMatchedPairs();
            int ons = 0;
            bool timed = true, tempoOk = false;
            for (const auto* e : track)
            {
                if (e->message.isTempoMetaEvent())
                    tempoOk = std::abs (e->message.getTempoSecondsPerQuarterNote() - 0.5) < 1.0e-6;
                if (! e->message.isNoteOn())
                    continue;
                const auto& n = good->notes[(size_t) ons++];
                timed = timed && e->noteOffObject != nullptr && e->message.getNoteNumber() == n.pitch
                        && e->message.getChannel() == n.channel + 1 && e->message.getTimeStamp() == n.start * 960
                        && e->noteOffObject->message.getTimeStamp() == (n.start + n.length) * 960;
            }
            check (ons == 7 && timed && tempoOk, "midi : notes, durees, canaux et tempo");
        }

        auto accented = *good;
        accented.name = juce::String::fromUTF8 ("Été à Fa♯");
        const auto script = chords::pianoRollScript (accented);
        bool plain = true;
        for (auto p = script.getCharPointer(); ! p.isEmpty();)
            plain = plain && p.getAndAdvance() < 128;
        check (plain && script.contains ("import flpianoroll as flp") && script.contains ("def apply(form):"), "script en ascii");
        check (work.getChildFile ("accords.pyscript").replaceWithText (script, false, false, "\n"), "script ecrit");

        const auto documents = work.getChildFile ("documents-" + juce::Uuid().toString());
        check (chords::scriptsFolder (documents) == juce::File(), "pas de dossier sans FL Studio");
        documents.getChildFile ("Image-Line/FL Studio/Settings").createDirectory();
        check (chords::scriptsFolder (documents).getFileName() == "Piano roll scripts", "dossier des scripts trouve");
    }

    // Fait tourner le plugin comme un DAW et note chaque évènement à son échantillon.
    struct Rig
    {
        struct Event { juce::int64 at; bool on; int note, channel; };
        static constexpr int block = 512;
        static constexpr double rate = 48000.0, perBeat = 24000.0;

        LegaProcessor processor;
        Head head;
        juce::AudioBuffer<float> buffer { 2, block };
        juce::int64 now = 0;
        std::vector<Event> events;
        std::set<std::pair<int, int>> held;
        bool clean = true, bypass = false;

        Rig()
        {
            head.bpm = 120.0;
            processor.setPlayHead (&head);
            processor.setRateAndBufferSizeDetails (rate, block);
            processor.prepareToPlay (rate, block);
        }

        void run (int blocks)
        {
            for (int i = 0; i < blocks; ++i)
            {
                juce::MidiBuffer midi;
                if (bypass)
                    processor.processBlockBypassed (buffer, midi);
                else
                    processor.processBlock (buffer, midi);
                for (const auto m : midi)
                {
                    const auto message = m.getMessage();
                    const std::pair<int, int> key { message.getChannel(), message.getNoteNumber() };
                    if (message.isNoteOn())
                        clean = held.insert (key).second && clean;
                    else
                        clean = held.erase (key) == 1 && clean;
                    clean = clean && m.samplePosition >= 0 && m.samplePosition < block;
                    events.push_back ({ now + m.samplePosition, message.isNoteOn(), message.getNoteNumber(), message.getChannel() });
                }
                now += block;
                if (head.playing)
                    head.ppq += block / perBeat;
            }
        }

        bool saw (bool on, int note, double beat) const
        {
            for (const auto& e : events)
                if (e.on == on && e.note == note && std::abs ((double) e.at - beat * perBeat) <= 2.0)
                    return true;
            return false;
        }

        int count (bool on) const
        {
            return (int) std::count_if (events.begin(), events.end(), [on] (const Event& e) { return e.on == on; });
        }

        void clear() { events.clear(); now = 0; }
        bool holds (int channel, int note) const { return held.count ({ channel, note }) != 0; }
    };

    void chordPlayer()
    {
        {
            Rig r;
            check (r.processor.producesMidi(), "le plugin produit du midi");
            check (r.processor.player.set (grid (true, false)), "grille acceptee");
            r.run (20);
            check (r.events.empty(), "silence tant que le DAW est arrete");

            r.head.playing = true;
            r.clear();
            r.run ((int) (12.0 * Rig::perBeat / Rig::block)); // trois tours
            bool timed = true;
            for (int turn = 0; turn < 3; ++turn)
            {
                const auto t = turn * 4.0;
                timed = timed && r.saw (true, 60, t) && r.saw (false, 60, t + 2) && r.saw (true, 62, t + 2)
                        && r.saw (true, 36, t + 3.5) && (turn == 2 || (r.saw (false, 62, t + 4) && r.saw (false, 36, t + 4)));
            }
            check (timed && r.count (true) == 21, "suit le transport et boucle a l'echantillon pres");
            check (r.clean, "aucune note doublee ni arretee deux fois");

            r.head.playing = false;
            r.run (1);
            check (r.held.empty(), "tout s'arrete avec le DAW");

            r.head.playing = true;
            r.head.ppq = 0.5;
            r.clear();
            r.run (4);
            check (r.holds (1, 60) && r.holds (1, 67) && r.saw (true, 64, 0.0), "depart au milieu d'un accord : il sonne");
            r.head.ppq = 3.0;
            r.run (1);
            check (! r.holds (1, 60) && r.holds (1, 62) && r.holds (1, 69) && ! r.holds (2, 36), "saut dans le morceau suivi");
            r.head.ppq = 0.0;
            r.run (1);
            check (r.holds (1, 60) && ! r.holds (1, 62) && r.held.size() == 3, "retour au debut suivi");

            r.processor.player.set (grid (true, false, "[0,4,60,0.8,0],[0,4,63,0.8,0]"));
            r.clear();
            r.run (1);
            check (r.holds (1, 60) && r.holds (1, 63) && r.held.size() == 2 && r.count (true) == 1 && r.count (false) == 2,
                   "changement de grille sans reattaquer la note commune");

            r.bypass = true;
            r.run (1);
            check (r.held.empty() && r.clean, "contournement : notes relachees");
        }
        {
            Rig r;
            r.processor.player.set (grid (false, true));
            r.run ((int) (8.0 * Rig::perBeat / Rig::block));
            check (r.saw (true, 60, 0) && r.saw (true, 62, 2) && r.saw (true, 60, 4) && r.saw (true, 36, 7.5), "lecture libre au tempo de la grille");
            r.processor.player.set (grid (false, false));
            r.run (1);
            check (r.held.empty() && r.clean, "arret de la lecture : notes relachees");
            r.clear();
            r.head.playing = true;
            r.run (20);
            check (r.events.empty(), "ni suivi ni lecture : silence");
        }
        {
            Rig r;
            check (r.processor.player.audition (juce::JSON::parse (R"({"notes":[[0,2,72,0.8,0],[0,2,76,0.8,0]]})")), "ecoute acceptee");
            r.run ((int) (3.0 * Rig::perBeat / Rig::block));
            check (r.saw (true, 72, 0) && r.saw (false, 72, 2) && r.held.empty() && r.clean, "ecoute d'un accord, deux temps");
            check (! r.processor.player.audition (juce::JSON::parse (R"({"notes":[[0,2,200,0.8,0]]})")), "ecoute invalide refusee");
        }
        {
            // Répétitions serrées et tailles de bloc : la note repartie ne doit jamais être coupée.
            juce::StringArray notes;
            for (int i = 0; i < 48; ++i)
                notes.add ("[" + juce::String (i / 12.0, 6) + "," + juce::String (1.0 / 12.0, 6) + ",60,0.8,0]");
            Rig r;
            r.processor.player.set (grid (true, false, notes.joinIntoString (",")));
            r.head.playing = true;
            r.run (3000);
            juce::int64 last = -1;
            bool steady = r.clean;
            for (const auto& e : r.events)
                if (e.on)
                {
                    steady = steady && (last < 0 || std::abs ((double) (e.at - last) - 2000.0) <= 2.0);
                    last = e.at;
                }
            check (steady && r.count (true) - r.count (false) <= 1, "notes repetees : aucune perdue ni coupee");
        }
        {
            LegaProcessor first, second, old;
            first.serverOverride = "http://127.0.0.1:8787";
            first.player.set (grid (true, true));
            juce::MemoryBlock state;
            first.getStateInformation (state);
            second.setStateInformation (state.getData(), (int) state.getSize());
            check (second.serverOverride == first.serverOverride && second.player.song() == "{\"v\":1}"
                       && second.player.follows() && ! second.player.plays(), "grille gardee dans le projet");

            juce::MemoryBlock before;
            juce::MemoryOutputStream (before, false).writeString ("http://127.0.0.1:9000");
            old.setStateInformation (before.getData(), (int) before.getSize());
            check (old.serverOverride == "http://127.0.0.1:9000" && old.player.state().isEmpty(), "ancien projet relu");
        }
    }

    // Charge le .vst3 construit comme le ferait un DAW, sans ouvrir son interface.
    void vst3 (const juce::String& path)
    {
        juce::VST3PluginFormat format;
        juce::OwnedArray<juce::PluginDescription> found;
        format.findAllTypesForFile (found, path);
        check (found.size() == 1 && found[0]->name == "LegaBrowser" && found[0]->isInstrument, "vst3 reconnu comme instrument");
        if (found.isEmpty())
            return;

        juce::String error;
        auto instance = format.createInstanceFromDescription (*found[0], 48000.0, 256, error);
        check (instance != nullptr, "vst3 instancie");
        if (instance == nullptr)
            return;

        Head head;
        head.bpm = 128.0;
        instance->setPlayHead (&head);
        instance->prepareToPlay (48000.0, 256);
        juce::AudioBuffer<float> buffer (juce::jmax (2, instance->getTotalNumOutputChannels()), 256);
        juce::MidiBuffer midi;
        instance->processBlock (buffer, midi);
        check (instance->producesMidi() && midi.isEmpty(), "vst3 avec sortie midi, muet sans grille");

        // Un projet contenant une grille : ses notes doivent sortir du .vst3.
        LegaProcessor source;
        source.player.set (grid (true, false));
        juce::MemoryBlock component, wrapped;
        source.getStateInformation (component);
        juce::XmlElement xml ("VST3PluginState");
        xml.createNewChildElement ("IComponent")->addTextElement (component.toBase64Encoding());
        juce::AudioProcessor::copyXmlToBinary (xml, wrapped);
        instance->setStateInformation (wrapped.getData(), (int) wrapped.getSize());

        head.playing = true;
        std::set<int> sounded;
        for (int i = 0; i < 200; ++i)
        {
            midi.clear();
            instance->processBlock (buffer, midi);
            for (const auto m : midi)
                if (m.getMessage().isNoteOn())
                    sounded.insert (m.getMessage().getNoteNumber());
            head.ppq += 256.0 / 22500.0; // 128 BPM
        }
        check (sounded == std::set<int> ({ 60, 62, 64, 65, 67, 69 }), "les accords sortent du vst3 en midi");
        instance->releaseResources();
    }

    // Télécharge un vrai ticket : arguments serveur, JSON du ticket, dossier de travail.
    void download (const juce::String& server, const juce::File& ticket, const juce::File& work)
    {
        lega::Config c;
        c.server = server;
        c.save = work.getChildFile ("save");
        c.cache = work.getChildFile ("cache");
        const auto files = lega::parseFiles (juce::JSON::parse ("[" + ticket.loadFileAsString() + "]"));
        check (files.size() == 1, "ticket lu");
        if (files.size() != 1)
            return;

        const std::atomic<bool> cancel { false };
        try
        {
            check (! lega::ready (c, files[0]), "rien de pret avant telechargement");
            const auto f = lega::fetch (c, files[0], cancel);
            check (f.existsAsFile() && f.getSize() == files[0].size && f.isAChildOf (c.save), "fichier telecharge au bon endroit");
            const auto again = lega::ready (c, files[0]);
            check (again && *again == f, "pret sans reseau ensuite");
        }
        catch (const std::runtime_error& e)
        {
            std::cout << e.what() << std::endl;
            check (false, "telechargement");
        }
    }
}

int main (int argc, char* argv[])
{
    const juce::ScopedJuceInitialiser_GUI juce;
    paths();
    tempo();
    const auto work = juce::File::getCurrentWorkingDirectory().getChildFile ("accords-test");
    work.createDirectory();
    chordMessages (work);
    chordPlayer();
    if (argc > 1)
        vst3 (juce::String::fromUTF8 (argv[1]));
    if (argc > 4)
        download (argv[2], juce::File (juce::String::fromUTF8 (argv[3])), juce::File (juce::String::fromUTF8 (argv[4])));

    std::cout << failures << " echec(s)" << std::endl;
    return failures == 0 ? 0 : 1;
}
