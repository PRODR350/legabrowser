# Plugin LegaBrowser (prototype)

Instrument VST3 muet qui affiche l'interface web de LegaBrowser dans WebView2.

## Compiler

Prérequis : Visual Studio 2022, JUCE 9 dans `C:\JUCE`, paquet NuGet `Microsoft.Web.WebView2` 1.0.3719.77.

```powershell
cmake -S plugin -B target\plugin -G "Visual Studio 17 2022" -A x64
cmake --build target\plugin --config Release --target LegaBrowserPlugin_VST3 LegaBrowserTests
```

## Installer

L'installeur de l'application Windows le propose : il le copie dans `C:\Program Files\Common Files\VST3`
(Windows demande les droits administrateur) et le retire à la désinstallation. Relancer ensuite la recherche
de plugins du DAW.

L'adresse du serveur vient de la configuration de l'application Windows ; elle se change aussi dans la barre
du plugin. La connexion au compte se fait une fois dans la fenêtre du plugin.

## À essayer dans FL Studio

1. Glisser un sample vers la Playlist, puis vers le Channel Rack. Si « Fichier prêt : glisse-le de nouveau »
   s'affiche, refaire le geste.
2. Changer le tempo du projet : la barre du plugin et le champ « caler à » doivent suivre.
3. Cliquer dans la recherche et taper : les lettres doivent arriver dans le champ, pas dans FL.

## Limites

- VST3 uniquement (pas de CLAP).
- La pré-écoute sort par WebView2 vers Windows, pas par le mixer du DAW.

## Licence

Le plugin (ce dossier) est distribué sous [AGPLv3](LICENSE), la licence libre de JUCE.
