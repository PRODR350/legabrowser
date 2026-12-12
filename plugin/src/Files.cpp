#include "Files.h"

namespace lega
{
namespace
{
    // À garder aligné avec desktop/src/files.rs.
    const char* const allowed =
        "wav mp3 flac ogg aif aiff m4a aifc aac opus wma caf w64 "
        "fxp fxb vstpreset fst aupreset vital vitalbank vitaltable serumpreset "
        "nmsv nksf nksfx nki nkm nkb ens ism nrkt ksd nfm8 h2p h4p "
        "syx sf2 sf3 sfz dspreset dslibrary exs adg adv ffp vpreset spf "
        "spf2 sbf phaseplant phasebank multipass pgtx prt_omn mlt_omn bwpreset "
        "mxsnd mxgrp mxfx repatch pst helm nxp preset "
        "mid midi rmi kar fsc musicxml mxl mscz mscx gp gp3 gp4 gp5 "
        "gpx sib dorico abc "
        "flp als alc alp cpr rpp ptx song bwproject rns reason mxprj "
        "zip rar 7z";

    bool hasSize (const juce::File& f, juce::int64 size) { return f.existsAsFile() && f.getSize() == size; }

}

Config loadConfig()
{
    using F = juce::File;
    const auto documents = F::getSpecialLocation (F::userDocumentsDirectory);
    Config c;
    c.save = documents.getChildFile ("LegaSplice").isDirectory() ? documents.getChildFile ("LegaSplice")
                                                                 : documents.getChildFile ("LegaBrowser");
    c.cache = F::getSpecialLocation (F::windowsLocalAppData).getChildFile ("LegaSplice");

    const auto json = juce::JSON::parse (F::getSpecialLocation (F::userApplicationDataDirectory)
                                             .getChildFile ("LegaSplice").getChildFile ("config.json"));
    if (const auto server = origin (json["server_url"].toString()); server.isNotEmpty())
        c.server = server;
    if (const auto path = json["library_dir"].toString(); F::isAbsolutePath (path))
        c.library = F (path);
    if (const auto path = json["save_dir"].toString(); F::isAbsolutePath (path))
        c.save = F (path);
    return c;
}

juce::Array<Remote> parseFiles (const juce::var& list)
{
    juce::Array<Remote> files;
    if (const auto* items = list.getArray())
        for (const auto& v : *items)
            files.add ({ (juce::int64) v["id"], (juce::int64) v["size"], v["ticket"].toString(), v["filename"].toString(),
                         v["root"].toString(), v["rel_path"].toString(), v["disk_rel_path"].toString(), v["pack"].toString() });
    return files;
}

juce::String origin (const juce::String& url)
{
    const auto text = url.trim();
    const auto scheme = text.upToFirstOccurrenceOf ("://", false, false).toLowerCase();
    if (! text.contains ("://") || (scheme != "http" && scheme != "https"))
        return {};

    const auto rest = text.fromFirstOccurrenceOf ("://", false, false);
    const auto end = rest.indexOfAnyOf ("/?#");
    const auto host = (end < 0 ? rest : rest.substring (0, end)).toLowerCase();
    if (host.isEmpty() || host.containsAnyOf ("@\\ \""))
        return {};

    return scheme + "://" + host;
}

std::optional<juce::String> component (const juce::String& name)
{
    juce::String s;
    for (auto p = name.getCharPointer(); ! p.isEmpty(); ++p)
    {
        const auto ch = *p;
        const bool bad = ch < 32 || (ch >= 127 && ch < 160) || juce::String ("<>:\"|?*\\/").containsChar (ch);
        s += bad ? (juce::juce_wchar) '_' : ch;
    }
    s = s.trim().trimCharactersAtEnd (". ");
    if (s.isEmpty() || s == "..")
        return {};
    return s;
}

bool isAllowed (const juce::String& name)
{
    const auto dot = name.lastIndexOfChar ('.');
    return dot >= 0
        && juce::StringArray::fromTokens (allowed, " ", {}).contains (name.substring (dot + 1).toLowerCase());
}

std::optional<juce::File> original (const Config& c, const Remote& r)
{
    if ((r.root != "lib" && r.root != "up") || c.library == juce::File())
        return {};
    juce::StringArray candidates;
    if (r.diskRelPath.isNotEmpty()) candidates.add (r.diskRelPath);
    if (r.root == "lib") candidates.add (r.relPath);
    if (r.root == "up" && r.relPath.containsChar ('/'))
        candidates.add (r.pack + "/" + r.relPath.fromFirstOccurrenceOf ("/", false, false));
    std::optional<juce::File> existing;
    for (const auto& rel : candidates)
    {
        if (! isAllowed (rel)) continue;
        auto p = c.library;
        bool valid = true;
        for (const auto& part : juce::StringArray::fromTokens (rel, "/", {}))
        {
            const auto safe = component (part);
            if (! safe || *safe != part) { valid = false; break; }
            p = p.getChildFile (*safe);
        }
        if (valid && p.existsAsFile())
        {
            if (hasSize (p, r.size)) return p;
            if (! existing) existing = p;
        }
    }
    return existing;
}

std::optional<juce::File> destination (const Config& c, const Remote& r)
{
    const auto pack = component (r.pack);
    const auto name = component (r.filename);
    if (! isAllowed (r.filename) || ! pack || ! name)
        return {};

    auto dir = c.save.getChildFile (*pack);
    const auto parts = juce::StringArray::fromTokens (r.relPath, "/", {});
    // Le premier niveau désigne le pack, le dernier le fichier.
    for (int i = 1; i + 1 < parts.size(); ++i)
    {
        const auto safe = component (parts[i]);
        if (! safe)
            return {};
        dir = dir.getChildFile (*safe);
    }

    const auto target = dir.getChildFile (*name);
    if (! target.exists() || hasSize (target, r.size))
        return target;

    return dir.getChildFile (name->upToLastOccurrenceOf (".", false, false) + " (" + juce::String (r.id) + ")."
                             + name->fromLastOccurrenceOf (".", false, false));
}

std::optional<juce::File> ready (const Config& c, const Remote& r)
{
    return original (c, r);
}

}
