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

    if (auto* head = getPlayHead())
        if (const auto position = head->getPosition())
            if (const auto bpm = position->getBpm())
                hostBpm = *bpm;
}

juce::AudioProcessorEditor* LegaProcessor::createEditor() { return new LegaEditor (*this); }

void LegaProcessor::getStateInformation (juce::MemoryBlock& data)
{
    juce::MemoryOutputStream (data, false).writeString (serverOverride);
}

void LegaProcessor::setStateInformation (const void* data, int size)
{
    serverOverride = juce::MemoryInputStream (data, (size_t) size, false).readString();
}

juce::AudioProcessor* JUCE_CALLTYPE createPluginFilter() { return new LegaProcessor(); }
