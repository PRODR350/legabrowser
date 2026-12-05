#include "Editor.h"
#include <BinaryData.h>
#include <windows.h>

namespace
{
    const juce::Colour background { 0xff0a0b0f };
    constexpr int barHeight = 34;

    bool leftButtonDown()
    {
        return GetAsyncKeyState (GetSystemMetrics (SM_SWAPBUTTON) != 0 ? VK_RBUTTON : VK_LBUTTON) < 0;
    }

    juce::WebBrowserComponent::Options browserOptions (std::function<void (const juce::String&)> onMessage)
    {
        using Options = juce::WebBrowserComponent::Options;
        const auto data = juce::File::getSpecialLocation (juce::File::windowsLocalAppData)
                              .getChildFile ("LegaSplice").getChildFile ("plugin-webview");

        return Options{}
            .withBackend (Options::Backend::webview2)
            // Le dossier par défaut serait à côté du DAW, non inscriptible.
            .withWinWebView2Options (Options::WinWebView2{}
                                         .withUserDataFolder (data)
                                         .withStatusBarDisabled()
                                         .withBackgroundColour (background))
            .withNativeIntegrationEnabled()
            .withKeepPageLoadedWhenBrowserIsHidden()
            .withUserScript (juce::String::fromUTF8 (BinaryData::bridge_js, BinaryData::bridge_jsSize))
            .withEventListener ("ls", [onMessage] (const juce::var& v) { onMessage (v.toString()); });
    }
}

class LegaEditor::Browser final : public juce::WebBrowserComponent
{
public:
    Browser (juce::String allowedOrigin, std::function<void (const juce::String&)> onMessage,
             std::function<void()> onLoaded, std::function<void()> onError)
        : WebBrowserComponent (browserOptions (std::move (onMessage))),
          server (std::move (allowedOrigin)), loaded (std::move (onLoaded)), failed (std::move (onError))
    {
    }

    // La page a accès au pont natif : elle ne doit jamais quitter le serveur choisi.
    bool pageAboutToLoad (const juce::String& url) override { return url == "about:blank" || lega::origin (url) == server; }
    void pageFinishedLoading (const juce::String&) override { loaded(); }
    void newWindowAttemptingToLoad (const juce::String&) override {}
    bool pageLoadHadNetworkError (const juce::String&) override { failed(); return false; }

private:
    juce::String server;
    std::function<void()> loaded, failed;
};

LegaEditor::LegaEditor (LegaProcessor& p) : AudioProcessorEditor (p), processor (p), config (lega::loadConfig())
{
    tempo.setColour (juce::Label::textColourId, juce::Colour (0xffe8e9ee));
    address.setSelectAllWhenFocused (true);
    address.onReturnKey = [this] { open (address.getText()); };
    reload.onClick = [this] { open (address.getText()); };

    addAndMakeVisible (tempo);
    addAndMakeVisible (address);
    addAndMakeVisible (reload);

    setResizable (true, true);
    setResizeLimits (760, 520, 2400, 1600);
    setSize (1100, 720);

    open (processor.serverOverride.isNotEmpty() ? processor.serverOverride : config.server);
    startTimerHz (5);
}

LegaEditor::~LegaEditor()
{
    closing = true;
    pool.removeAllJobs (true, 15000);
}

void LegaEditor::paint (juce::Graphics& g) { g.fillAll (background); }

void LegaEditor::resized()
{
    auto area = getLocalBounds();
    auto bar = area.removeFromTop (barHeight).reduced (6, 5);
    tempo.setBounds (bar.removeFromLeft (190));
    reload.setBounds (bar.removeFromRight (100));
    bar.removeFromRight (6);
    address.setBounds (bar);
    if (browser != nullptr)
        browser->setBounds (area);
}

void LegaEditor::open (const juce::String& text)
{
    const auto server = lega::origin (text);
    if (server.isEmpty())
    {
        address.setText ("Adresse invalide : http://serveur:8787", false);
        return;
    }

    if (server != lega::loadConfig().server)
        processor.serverOverride = server;
    else
        processor.serverOverride.clear();

    config.server = server;
    address.setText (server, false);

    // L'origine autorisée est fixée à la construction : changer de serveur recrée la vue.
    browser.reset();
    browser = std::make_unique<Browser> (
        server,
        [this] (const juce::String& m) { handle (m); },
        [this] { pushTempo (true); },
        [this, server] { address.setText (server + "  (injoignable)", false); });
    addAndMakeVisible (*browser);
    resized();
    browser->goToURL (server + "/");
}

void LegaEditor::notify (const juce::var& value)
{
    if (browser != nullptr)
        browser->evaluateJavascript ("window.LS_native && window.LS_native(" + juce::JSON::toString (value, true) + ")");
}

void LegaEditor::toast (const juce::String& message)
{
    auto* v = new juce::DynamicObject();
    v->setProperty ("type", "toast");
    v->setProperty ("message", message);
    notify (juce::var (v));
}

void LegaEditor::pushTempo (bool force)
{
    const auto bpm = processor.getHostBpm();
    if (! force && std::abs (bpm - shownBpm) < 0.001)
        return;

    shownBpm = bpm;
    const auto text = bpm > 0.0 ? juce::String (std::round (bpm * 1000.0) / 1000.0) : juce::String();
    tempo.setText (bpm > 0.0 ? "Tempo du projet : " + text + " BPM" : juce::String ("Tempo du projet : inconnu"),
                   juce::dontSendNotification);
    if (bpm > 0.0 && browser != nullptr)
        browser->evaluateJavascript ("window.LS_tempo && window.LS_tempo(" + juce::String (bpm, 3) + ")");
}

void LegaEditor::inBackground (std::function<std::function<void (LegaEditor&)>()> work)
{
    pool.addJob ([safe = juce::Component::SafePointer<LegaEditor> (this), work = std::move (work)]
    {
        std::function<void (LegaEditor&)> then;
        try
        {
            then = work();
        }
        catch (const std::runtime_error& e)
        {
            const auto message = "Erreur : " + juce::String::fromUTF8 (e.what());
            then = [message] (LegaEditor& editor) { editor.toast (message); };
        }

        if (then)
            juce::MessageManager::callAsync ([safe, then]
            {
                if (auto* editor = safe.getComponent())
                    then (*editor);
            });
    });
}

void LegaEditor::startDrag (const juce::StringArray& paths)
{
    // Lancer un glisser bouton relâché déposerait le fichier sous le curseur.
    if (! leftButtonDown())
        toast (juce::String::fromUTF8 ("Fichier prêt : glisse-le de nouveau"));
    else if (! juce::DragAndDropContainer::performExternalDragDropOfFiles (paths, false, this))
        toast ("Glisser impossible");
}

void LegaEditor::handleChords (const juce::String& cmd, const juce::var& json, const juce::String& message)
{
    namespace chords = lega::chords;
    const auto text = [] (const char* utf8) { return juce::String::fromUTF8 (utf8); };

    if (cmd == "chords_state")
    {
        auto* v = new juce::DynamicObject();
        v->setProperty ("song", processor.player.song());
        v->setProperty ("follow", processor.player.follows());
        v->setProperty ("play", processor.player.plays());
        if (browser != nullptr)
            browser->evaluateJavascript ("window.LS_chords && window.LS_chords(" + juce::JSON::toString (juce::var (v), true) + ")");
    }
    else if (cmd == "chords_set")
    {
        if (processor.player.set (message))
            processor.updateHostDisplay (juce::AudioProcessor::ChangeDetails().withNonParameterStateChanged (true));
        else
            toast (text ("Grille refusée"));
    }
    else if (cmd == "chords_audition")
    {
        processor.player.audition (json);
    }
    else if (const auto sequence = chords::parse (json))
    {
        if (cmd == "chords_drag")
        {
            const auto target = config.cache.getChildFile ("accords").getChildFile (sequence->name + ".mid");
            if (chords::writeMidi (*sequence, target))
                startDrag ({ target.getFullPathName() });
            else
                toast (text ("Fichier MIDI impossible à écrire"));
        }
        else if (cmd == "chords_save")
        {
            const auto target = config.save.getChildFile ("Accords").getChildFile (sequence->name + ".mid").getNonexistentSibling();
            toast (chords::writeMidi (*sequence, target) ? text ("Enregistré : ") + target.getFullPathName()
                                                         : text ("Fichier MIDI impossible à écrire"));
        }
        else if (cmd == "chords_script")
        {
            const auto folder = chords::scriptsFolder (juce::File::getSpecialLocation (juce::File::userDocumentsDirectory));
            if (folder == juce::File())
            {
                toast (text ("Réglages de FL Studio introuvables dans Documents\\Image-Line"));
                return;
            }
            const auto target = folder.getChildFile ("LegaBrowser Accords.pyscript");
            const auto written = folder.createDirectory().wasOk()
                                 && target.replaceWithText (chords::pianoRollScript (*sequence), false, false, "\n");
            toast (text (written ? "Prêt : dans le piano roll, menu Scripts > LegaBrowser Accords"
                                 : "Script impossible à écrire"));
        }
    }
    else
    {
        toast (text ("Grille refusée"));
    }
}

void LegaEditor::handle (const juce::String& message)
{
    const auto json = juce::JSON::parse (message);
    const auto cmd = json["cmd"].toString();
    if (cmd.startsWith ("chords_"))
    {
        handleChords (cmd, json, message);
        return;
    }
    const auto files = lega::parseFiles (json["files"]);
    const auto current = config;
    auto* cancel = &closing;

    if (cmd == "prepare")
    {
        inBackground ([current, files, cancel]() -> std::function<void (LegaEditor&)>
        {
            for (const auto& f : files)
                lega::prefetch (current, f, *cancel);
            return {};
        });
    }
    else if (cmd == "drag" && ! files.isEmpty())
    {
        juce::StringArray paths;
        for (const auto& f : files)
            if (const auto p = lega::ready (current, f))
                paths.add (p->getFullPathName());

        if (paths.size() == files.size())
        {
            startDrag (paths);
            return;
        }

        inBackground ([current, files, cancel]() -> std::function<void (LegaEditor&)>
        {
            juce::StringArray fetched;
            for (const auto& f : files)
                fetched.add (lega::fetch (current, f, *cancel).getFullPathName());
            return [fetched] (LegaEditor& editor) { editor.startDrag (fetched); };
        });
    }
    else if (cmd == "save")
    {
        inBackground ([current, files, cancel]() -> std::function<void (LegaEditor&)>
        {
            for (const auto& f : files)
                lega::save (current, f, *cancel);
            const auto done = juce::String (files.size()) + " fichier(s) dans " + current.save.getFullPathName();
            return [done] (LegaEditor& editor) { editor.toast (done); };
        });
    }
    else if (cmd == "config")
    {
        auto* v = new juce::DynamicObject();
        v->setProperty ("type", "config");
        v->setProperty ("server_url", current.server);
        v->setProperty ("library_dir", current.library == juce::File() ? juce::var() : juce::var (current.library.getFullPathName()));
        v->setProperty ("save_dir", current.save.getFullPathName());
        v->setProperty ("fl_installed", false);
        v->setProperty ("fl_folder", "");
        v->setProperty ("fl_status", "");
        notify (juce::var (v));
    }
}
