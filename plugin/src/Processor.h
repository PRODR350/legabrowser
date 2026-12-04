#pragma once

#include <juce_audio_processors/juce_audio_processors.h>

// Instrument muet : il n'existe que pour héberger l'interface et lire le transport du DAW.
class LegaProcessor final : public juce::AudioProcessor
{
public:
    LegaProcessor();

    /** Tempo annoncé par l'hôte ; 0 tant qu'il n'en a pas donné. */
    double getHostBpm() const noexcept { return hostBpm.load(); }

    /** Adresse choisie dans ce projet ; vide : celle de l'application Windows. */
    juce::String serverOverride;

    void prepareToPlay (double, int) override {}
    void releaseResources() override {}
    bool isBusesLayoutSupported (const BusesLayout&) const override;
    void processBlock (juce::AudioBuffer<float>&, juce::MidiBuffer&) override;

    juce::AudioProcessorEditor* createEditor() override;
    bool hasEditor() const override { return true; }

    const juce::String getName() const override { return JucePlugin_Name; }
    bool acceptsMidi() const override { return true; }
    bool producesMidi() const override { return false; }
    double getTailLengthSeconds() const override { return 0.0; }
    int getNumPrograms() override { return 1; }
    int getCurrentProgram() override { return 0; }
    void setCurrentProgram (int) override {}
    const juce::String getProgramName (int) override { return {}; }
    void changeProgramName (int, const juce::String&) override {}
    void getStateInformation (juce::MemoryBlock&) override;
    void setStateInformation (const void*, int) override;

private:
    std::atomic<double> hostBpm { 0.0 };

    JUCE_DECLARE_NON_COPYABLE_WITH_LEAK_DETECTOR (LegaProcessor)
};
