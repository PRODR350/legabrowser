# LegaBrowser

Bibliothèque de samples, presets et projets auto-hébergée et partagée : serveur Rust (Docker) + application Windows pour glisser les fichiers dans FL Studio, avec son onglet dans le navigateur de FL.

Anciennement LegaSplice : les noms `legasplice-*` (programmes, base) sont conservés pour que les installations existantes gardent leurs données.

## Démarrer avec Docker

```powershell
Copy-Item .env.example .env
```

Dans `.env`, `LIBRARY_PATH` désigne le dossier principal de samples. Les packs importés y sont rangés, un dossier par pack.

```powershell
docker compose up -d --build
```

Ouvrir http://localhost:8787. **Le premier compte créé est administrateur.** Pour partager avec d'autres, créer ce compte, puis mettre `LS_HOST=0.0.0.0` et relancer. Sur Internet, placer un proxy HTTPS devant et mettre `LS_SECURE_COOKIE=true`.

### Sur un serveur ZimaOS / CasaOS

L'image n'est publiée sur aucun registre : elle se construit sur le serveur (10 à 20 min la première fois sur un petit processeur).

1. Sur le PC, préparer l'archive des sources (sans `target`, qui pèse plusieurs Go) :

```powershell
Compress-Archive -Force -DestinationPath legasplice-docker.zip -Path Cargo.toml, Cargo.lock, server, desktop, Dockerfile, docker-compose.yml, maj-docker.sh, .dockerignore, .env.example
```

2. La copier sur le serveur, par exemple dans `/DATA/AppData/legasplice-src` via le partage réseau de ZimaOS, puis s'y connecter en SSH (à activer dans les réglages de ZimaOS).

3. Construire et démarrer, en indiquant le dossier de samples du serveur :

```sh
cd /DATA/AppData/legasplice-src && unzip -o legasplice-docker.zip
LIBRARY_PATH=/DATA/Media/Samples sh maj-docker.sh
```

Pour mettre à jour ensuite (ou passer d'un conteneur « LegaSplice » à « LegaBrowser »), remplacer les sources puis lancer `sh maj-docker.sh` : le script reprend les réglages et les données du conteneur en place, les note dans `.env`, construit, puis remplace le conteneur.

Si `docker compose` n'existe pas sur ce système (installation neuve) :

```sh
docker build -t legabrowser .
docker run -d --name legabrowser --restart unless-stopped -p 8787:8787 -v /DATA/Media/Samples:/library -v legabrowser-data:/data legabrowser
```

4. Ouvrir aussitôt `http://<ip-du-serveur>:8787` et créer le compte administrateur avant quelqu'un d'autre du réseau. Ensuite, pour fermer les inscriptions, relancer avec `LS_ALLOW_REGISTRATION=false`.

Le dossier des samples est monté sous `/library` (en lecture et écriture : les packs importés y sont rangés) : dans **Réglages**, garder `/library` (un chemin Windows n'existe pas dans le conteneur). Dans l'application Windows, indiquer `http://<ip-du-serveur>:8787` comme adresse. Pour lire directement les fichiers dans l'explorateur Windows et FL Studio, suivre la section « Disque cloud Windows » ci-dessous.

Suivre le démarrage : `docker logs -f legabrowser`.

## Boutique communautaire ZimaOS / CasaOS

Dans **App Store › Boutique communautaire › +**, ajouter l'une de ces adresses :

- ZimaOS récent : `https://prodr350.github.io/legabrowser/store.json`
- CasaOS, ou ZimaOS acceptant les archives : `https://github.com/PRODR350/legabrowser/archive/refs/heads/main.zip`

L'image `ghcr.io/prodr350/legabrowser` est prête à l'emploi (amd64), rien n'est construit sur le serveur. À l'installation, associer `/library` au dossier de samples (`/DATA/Media/Samples` par défaut). Les mises à jour sont ensuite proposées par la boutique ; la base reste dans le volume `legabrowser-data`. Une installation dont `/library` est en lecture seule doit passer ce dossier en lecture et écriture, sans quoi l'import échoue.

### Passer d'une installation construite à la main à la boutique

Chercher le volume utilisé par le conteneur en place :

```sh
docker inspect legabrowser --format '{{range .Mounts}}{{if eq .Destination "/data"}}{{.Name}}{{end}}{{end}}'
```

Retirer ce conteneur (le volume reste) :

```sh
docker rm -f legabrowser
```

Seulement si le nom trouvé n'est pas `legabrowser-data`, copier les données, en remplaçant `ANCIEN_VOLUME` :

```sh
docker run --rm -v ANCIEN_VOLUME:/from:ro -v legabrowser-data:/to debian:bookworm-slim cp -a /from/. /to/
```

Installer ensuite LegaBrowser depuis la boutique.

### Publier une mise à jour

```sh
git tag v0.3.1 && git push origin v0.3.1
```

GitHub construit l'image, inscrit la version dans `Apps/LegaBrowser/docker-compose.yml`, republie la boutique et joint l'installeur Windows à la release. Faire `git pull` avant le commit suivant.

## Démarrer sans Docker

`.\lancer.ps1` démarre le serveur et l'application sur les packs d'usine de FL Studio 2026 (`-Samples D:\Samples` pour un autre dossier). Ou à la main :

```powershell
$env:LS_LIBRARY_DIR = "D:\Samples"; cargo run --release -p legasplice-server
```

## Application Windows (glisser-déposer)

Installeur prêt à l'emploi : [dernière release](https://github.com/PRODR350/legabrowser/releases/latest), fichier `LegaBrowser-Setup-x.y.z.exe`. Il n'est pas signé : si Windows SmartScreen s'affiche, « Informations complémentaires » puis « Exécuter quand même ». Pour la construire soi-même :

```powershell
cargo build --release -p legasplice-desktop
```

L'exécutable est `target\release\legasplice-desktop.exe` ; l'adresse d'un autre serveur peut être passée en argument. La fenêtre n'a pas de barre système : réduire, agrandir et fermer sont dessinés dans l'interface, et le haut de la fenêtre sert à la déplacer.

Installeur (Inno Setup 6), produit dans `target\installer\`. Il propose aussi le [plugin VST3](plugin/README.md), à construire avant :

```powershell
$env:RUSTFLAGS = "-C target-feature=+crt-static"; cargo build --release --locked -p legasplice-desktop --target x86_64-pc-windows-msvc; Remove-Item Env:RUSTFLAGS
```

```powershell
cmake -S plugin -B target\plugin -A x64; cmake --build target\plugin --config Release --target LegaBrowserPlugin_VST3
```

```powershell
& "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" installer\legasplice.iss
```

Dans **Réglages › Application Windows**, si le disque existe déjà, saisir directement son dossier Samples, par exemple `X:\SamplePacks`, puis cliquer **Utiliser ce dossier**. **Parcourir** permet de le choisir dans l’explorateur. **Installer un nouveau disque réseau** sert uniquement lorsqu’aucun disque n’est déjà monté. L'application ne télécharge plus automatiquement la bibliothèque sur le PC. Les anciennes copies locales sont conservées pour éviter de casser des projets FL qui les référencent.

## Disque cloud Windows

Le conteneur HTTP sur le port 8787 ne peut pas, à lui seul, devenir un disque Windows. Sur le serveur, exposer le dossier hôte utilisé pour `/library` (par exemple `/DATA/Media/Samples`) comme **partage SMB distinct**, ou partager un de ses dossiers parents. Dans ZimaOS, l'app **Files** permet de choisir le dossier puis **Share Samba** ; sélectionner un compte membre avec accès **Read** et copier l'adresse Windows du partage. Activer le chiffrement SMB 3 et réserver l'accès au réseau privé ou au VPN. Les identifiants du partage sont gérés par Windows, séparément des comptes LegaBrowser. Désactiver la disponibilité hors connexion du partage pour éviter que Windows en conserve une copie disque.

Si aucun disque n’existe encore sur le PC, ouvrir **Installer un nouveau disque réseau**, renseigner le chemin exact du dossier Samples, par exemple `\\10.242.0.1\Samples` ou `\\zimaos\DATA\Media\Samples`, choisir une lettre libre et cliquer **Installer le disque**. Windows confirme le partage et exige le chiffrement SMB 3. Le disque apparaît ensuite dans l'explorateur Windows ; **Ajouter le disque à FL Studio** le met dans son navigateur. Si le partage n'existe pas encore ou si le port SMB est fermé, le bouton affiche une erreur et aucun sample n'est copié.

Le glisser-déposer depuis LegaBrowser vers FL Studio utilise le chemin réel du sample sous ce dossier, y compris pour les packs importés dans `/library`. Il ne crée pas de copie locale. Les anciens imports encore rangés hors de `/library` doivent être replacés sur le partage avant de pouvoir être glissés sans téléchargement.

L'écoute dans l'application utilise le flux du serveur avec `Cache-Control: no-store` et un petit tampon en mémoire. L'application ne crée plus de miroir local. Windows, le navigateur ou FL Studio peuvent néanmoins garder des données temporaires en mémoire ou écrire leurs propres fichiers ; on ne peut pas garantir zéro octet local à l'échelle du système.

## Onglet FL Studio

Le navigateur de fichiers de FL Studio ne lit pas une bibliothèque HTTP. Le plugin VST3 LegaBrowser affiche l'application cloud et permet d'écouter les samples sans miroir local. Pour voir des fichiers dans l'explorateur Windows ou FL, le dossier du serveur doit être exposé séparément par un partage réseau sécurisé et monté sur Windows.

- L'ancienne synchronisation automatique des imports, favoris et collections est désactivée. Le lancement historique `--sync` quitte immédiatement et l'installeur retire son entrée de démarrage Windows.
- L'ancien onglet FL peut être retiré depuis les réglages. Ses anciennes copies ne sont jamais effacées automatiquement : vérifie les projets qui y font référence avant de les supprimer.
- Envoyer depuis FL : menu **Tools › LegaBrowser - Envoyer un fichier** si l'outil était déjà installé, ou ouvre l'application et importe directement le fichier dans le cloud.
- Un partage réseau du serveur déjà monté peut être lié dans l'application, puis ajouté à l'onglet FL. Cela ne crée pas de copie complète sur le PC.
- L'icône de l'onglet est choisie parmi celles de FL Studio, qui n'accepte pas d'image.

## Fonctions

- Dossier principal navigable ; le premier niveau de sous-dossiers forme les packs. Le panneau de gauche bascule entre **Tout**, **Samples** et **Presets**.
- Pochettes : la meilleure image trouvée dans le pack (JPG, PNG, WEBP, GIF, BMP ; « cover », « artwork » ou le nom du pack en priorité). Dans **Admin › Packs**, une image du PC peut remplacer la pochette ; elle est copiée à la racine du pack.
- BPM, tonalité (code Camelot), type et catégorie lus dans les noms, sinon estimés à l'écoute. Les estimations peuvent se tromper : bouton ✎ pour corriger.
- Recherche indexée : nom, pack, tag, tonalité (et tonalités compatibles), BPM (avec ½ / ×2), type, catégorie, format, durée. Syntaxe : `key:Am bpm:120-130 pack:trap tag:dark cat:kick type:loop ext:wav user:bob -vocal "dark pad"`.
- Dans **Admin › Packs**, sélectionner les packs puis **Reclasser les samples depuis noms et dossiers** pour recalculer leur type, catégorie, tags et genre sans effacer les corrections manuelles.
- Favoris, collections (privées ou partagées), recherches enregistrées, export ZIP.
- Import de fichiers, dossiers ou ZIP par glisser-déposer ; packs privés ou partagés.
- Pré-écoute calée sur le tempo du projet.
- Pré-écoute des MIDI avec un petit piano roll dans le lecteur : instrument choisi selon la catégorie, modifiable, ou remplacé par un one-shot de la bibliothèque.

## Formats

- **Samples** (écoute et analyse) : WAV, MP3, FLAC, OGG, AIFF, M4A.
- **Presets et banques** : FXP, FXB, VSTPRESET, Serum / Serum 2, Vital, Massive, NI (NKI, NKSF…), SF2 / SFZ, Ableton (ADG, ADV), etc. Le VST est déduit de l'en-tête ou du dossier ; bouton ✎ pour le corriger.
- **MIDI et partitions** : MIDI, FSC, MusicXML, MuseScore, Guitar Pro, Sibelius, Dorico, ABC (les PDF ne sont pas indexés).
- **Projets** : FLP (tempo et plugins lus), ALS et autres DAW.
- **Archives** : ZIP (contenu consultable), RAR et 7z. À l'import, un ZIP est décompressé sauf si « Partager les ZIP tels quels » est coché.

La liste complète des extensions est dans `server/src/formats.rs`. Recherche par VST : `vst:serum`.

## Données

Les packs importés sont dans le dossier principal ; ceux gardés par une version précédente dans les données y sont déplacés au démarrage. La base est dans le volume Docker `legabrowser-data`, ou dans l'ancien volume repris (`LS_VOLUME` dans `.env`) ; `.\data` sans Docker. `docker compose down -v` les efface.

Si le journal affiche `No such file or directory` pendant l'analyse d'un pack importé, vérifier que son dossier est encore accessible sous le montage `/library`. Les fichiers absents restent dans l'index sans être analysés en boucle ; après avoir rétabli le dossier ou le montage, relancer l'analyse dans **Réglages**.

## Tests

```powershell
cargo test --workspace
```
