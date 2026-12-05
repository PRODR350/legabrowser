#include "Processor.h"
#include "Editor.h"

LegaProcessor::LegaProcessor()
    : AudioProcessor (BusesProperties().withOutput ("Output", juce::AudioChannelSet::stereo(), true))
{
}

bool LegaProcessor::isBusesLayoutSupported (const BusesLayout& layouts) const
{
    return layouts.getMainOutputChannelSet() == juce::AudioChannelSet::stereo();
}

void LegaProcessor::processBlock (juce::AudioBuffer<float>& buffer, juce::MidiBuffer& midi)
{
    buffer.clear();
    midi.clear();

    std::optional<double> beats;
    bool playing = false;
    if (auto* head = getPlayHead())
        if (const auto position = head->getPosition())
        {
            if (const auto bpm = position->getBpm())
                hostBpm = *bpm;
            if (const auto ppq = position->getPpqPosition())
                beats = *ppq;
            playing = position->getIsPlaying();
        }

    player.process (midi, buffer.getNumSamples(), getSampleRate(), hostBpm.load(), beats, playing);
}

void LegaProcessor::processBlockBypassed (juce::AudioBuffer<float>& buffer, juce::MidiBuffer& midi)
{
    buffer.clear();
    midi.clear();
    player.release (midi);
}

juce::AudioProcessorEditor* LegaProcessor::createEditor() { return new LegaEditor (*this); }

void LegaProcessor::getStateInformation (juce::MemoryBlock& data)
{
    juce::MemoryOutputStream stream (data, false);
    stream.writeString (serverOverride);
    stream.writeString (player.state());
}

void LegaProcessor::setStateInformation (const void* data, int size)
{
    juce::MemoryInputStream stream (data, (size_t) size, false);
    serverOverride = stream.readString();
    if (! stream.isExhausted()) // les anciens projets ne gardaient que l'adresse
        player.restore (stream.readString());
}

juce::AudioProcessor* JUCE_CALLTYPE createPluginFilter() { return new LegaProcessor(); }
