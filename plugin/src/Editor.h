#pragma once

#include <juce_gui_extra/juce_gui_extra.h>
#include "Files.h"
#include "Processor.h"

class LegaEditor final : public juce::AudioProcessorEditor, private juce::Timer
{
public:
    explicit LegaEditor (LegaProcessor&);
    ~LegaEditor() override;

    void paint (juce::Graphics&) override;
    void resized() override;

private:
    class Browser;

    void open (const juce::String& address);
    void handle (const juce::String& message);
    void handleChords (const juce::String& cmd, const juce::var& json, const juce::String& message);
    void startDrag (const juce::StringArray& paths);
    void toast (const juce::String& message);
    void notify (const juce::var& value);
    void pushTempo (bool force);
    void timerCallback() override { pushTempo (false); }

    /** Exécute work hors du fil d'interface, puis la fonction qu'il rend sur ce fil si la fenêtre existe encore. */
    void inBackground (std::function<std::function<void (LegaEditor&)>()> work);

    LegaProcessor& processor;
    lega::Config config;
    std::atomic<bool> closing { false };
    double shownBpm = -1.0;

    juce::Label tempo;
    juce::TextEditor address;
    juce::TextButton reload { "Recharger" };
    std::unique_ptr<Browser> browser;
    juce::ThreadPool pool { juce::ThreadPoolOptions{}.withNumberOfThreads (2) };

    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR (LegaEditor)
};
