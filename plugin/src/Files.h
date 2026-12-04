#pragma once

#include <juce_core/juce_core.h>
#include <atomic>
#include <optional>

// Mêmes réglages, mêmes règles et mêmes dossiers que l'application Windows (desktop/src/files.rs).
namespace lega
{
struct Remote
{
    juce::int64 id = 0, size = 0;
    juce::String ticket, filename, root, relPath, pack;
};

struct Config
{
    juce::String server { "http://localhost:8787" };
    juce::File library, save, cache;
};

Config loadConfig();
juce::Array<Remote> parseFiles (const juce::var& list);

/** "http://hôte:port" sans chemin ; vide si ce n'est pas une adresse web. */
juce::String origin (const juce::String& url);
std::optional<juce::String> component (const juce::String& name);
bool isAllowed (const juce::String& name);

std::optional<juce::File> original (const Config&, const Remote&);
std::optional<juce::File> destination (const Config&, const Remote&);

/** Chemin utilisable immédiatement, sans réseau. */
std::optional<juce::File> ready (const Config&, const Remote&);

// Les trois suivantes accèdent au réseau et lèvent std::runtime_error.
void prefetch (const Config&, const Remote&, const std::atomic<bool>& cancel);
juce::File fetch (const Config&, const Remote&, const std::atomic<bool>& cancel);
juce::File save (const Config&, const Remote&, const std::atomic<bool>& cancel);
}
