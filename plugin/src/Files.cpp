#include "Files.h"
#include <stdexcept>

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

    [[noreturn]] void fail (const juce::String& message) { throw std::runtime_error (message.toStdString()); }

    bool hasSize (const juce::File& f, juce::int64 size) { return f.existsAsFile() && f.getSize() == size; }

    juce::File cached (const Config& c, const Remote& r)
    {
        juce::String key;
        for (auto p = c.server.getCharPointer(); ! p.isEmpty(); ++p)
            if (*p < 128 && juce::CharacterFunctions::isLetterOrDigit (*p))
                key += *p;

        return c.cache.getChildFile ("files").getChildFile (key)
                .getChildFile (juce::String (r.id) + "-" + juce::String (r.size));
    }

    juce::File download (const Config& c, const Remote& r, const std::atomic<bool>& cancel)
    {
        const auto target = cached (c, r);
        if (hasSize (target, r.size))
            return target;

        if (r.ticket.isEmpty() || ! r.ticket.containsOnly ("0123456789abcdefABCDEF"))
            fail ("ticket invalide");

        if (target.getParentDirectory().createDirectory().failed())
            fail ("dossier de cache inaccessible");

        int status = 0;
        auto in = juce::URL (c.server + "/api/tickets/" + r.ticket)
                      .createInputStream (juce::URL::InputStreamOptions (juce::URL::ParameterHandling::inAddress)
                                              .withConnectionTimeoutMs (5000)
                                              .withNumRedirectsToFollow (0)
                                              .withStatusCode (&status));
        if (in == nullptr || status != 200)
            fail ("téléchargement refusé (" + juce::String (status) + ")");

        const auto part = target.getSiblingFile (target.getFileName() + "." + juce::Uuid().toString() + ".part");
        {
            juce::FileOutputStream out (part);
            if (! out.openedOk())
                fail ("écriture impossible");

            juce::HeapBlock<char> buffer (65536);
            while (! cancel)
            {
                const auto n = in->read (buffer, 65536);
                if (n <= 0)
                    break;
                if (! out.write (buffer, (size_t) n))
                    fail ("écriture impossible");
            }
        }

        if (cancel || ! hasSize (part, r.size))
        {
            part.deleteFile();
            fail ("téléchargement incomplet");
        }

        if (! part.moveFileTo (target))
        {
            part.deleteFile();
            if (! hasSize (target, r.size))
                fail ("fichier de cache non enregistré");
        }
        return target;
    }

    juce::File place (const Config& c, const juce::File& source, const Remote& r)
    {
        const auto target = destination (c, r);
        if (! target)
            fail ("nom de fichier refusé");

        if (! hasSize (*target, r.size)
            && (target->getParentDirectory().createDirectory().failed() || ! source.copyFileTo (*target)))
            fail ("copie impossible");

        return *target;
    }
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
                         v["root"].toString(), v["rel_path"].toString(), v["pack"].toString() });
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
    if (r.root != "lib" || ! isAllowed (r.relPath) || c.library == juce::File())
        return {};

    auto p = c.library;
    for (const auto& part : juce::StringArray::fromTokens (r.relPath, "/", {}))
    {
        const auto safe = component (part);
        if (! safe)
            return {};
        p = p.getChildFile (*safe);
    }
    if (! hasSize (p, r.size))
        return {};
    return p;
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
    if (auto p = original (c, r))
        return p;

    const auto target = destination (c, r);
    if (! target)
        return {};
    if (hasSize (*target, r.size))
        return target;

    const auto local = cached (c, r);
    if (! hasSize (local, r.size))
        return {};

    try { return place (c, local, r); }
    catch (const std::runtime_error&) { return {}; }
}

void prefetch (const Config& c, const Remote& r, const std::atomic<bool>& cancel)
{
    if (! original (c, r))
        download (c, r, cancel);
}

juce::File fetch (const Config& c, const Remote& r, const std::atomic<bool>& cancel)
{
    if (auto p = original (c, r))
        return *p;
    return place (c, download (c, r, cancel), r);
}

juce::File save (const Config& c, const Remote& r, const std::atomic<bool>& cancel)
{
    if (auto p = original (c, r))
        return place (c, *p, r);
    return place (c, download (c, r, cancel), r);
}
}
