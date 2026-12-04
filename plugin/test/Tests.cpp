#include <juce_audio_processors/juce_audio_processors.h>
#include <iostream>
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
        double bpm = 0;
        juce::Optional<PositionInfo> getPosition() const override
        {
            PositionInfo p;
            p.setBpm (bpm);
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
        check (true, "vst3 traite un bloc");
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
    if (argc > 1)
        vst3 (juce::String::fromUTF8 (argv[1]));
    if (argc > 4)
        download (argv[2], juce::File (juce::String::fromUTF8 (argv[3])), juce::File (juce::String::fromUTF8 (argv[4])));

    std::cout << failures << " echec(s)" << std::endl;
    return failures == 0 ? 0 : 1;
}
