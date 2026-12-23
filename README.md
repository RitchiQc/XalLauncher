# XalLauncher

Launcher Minecraft Java Edition moderne pour **Windows 10/11 x64**, développé par **Xaltar Studio** avec Tauri 2, React, TypeScript et Rust.

> XalLauncher est en développement actif. La connexion et le lancement avec un vrai compte nécessitent une application Microsoft Entra configurée. Aucun mode crack ou contournement de licence n’est proposé.

## Fonctions implémentées

### Comptes et capes

- Connexion Microsoft par **fenêtre Microsoft intégrée** (mode par défaut), par **device code** ou par **navigateur** (Authorization Code + PKCE avec `prompt=select_account` pour choisir explicitement le compte), puis Xbox Live, XSTS et Minecraft Services.
- La fenêtre Microsoft intégrée reprend le parcours du **launcher officiel Minecraft** (flux Xbox Live `login.live.com`, scope `service::user.auth.xboxlive.com::MBI_SSL`, client public `00000000402b5328`, même principe que les clients comme Lunar) : lorsque le compte n’a pas encore de profil Xbox, Microsoft propose de créer le **gamertag** dans la même fenêtre, ce qui évite l’erreur XSTS `2148916233` avec un deuxième compte.
- Aucun email ni mot de passe n’est demandé par XalLauncher : la saisie se fait uniquement sur les pages officielles Microsoft (fenêtre dédiée ou navigateur). Le mode navigateur écoute la redirection sur `http://localhost:<port>` et nécessite l’URI `http://localhost` dans l’application Entra.
- Les comptes connectés via la fenêtre Microsoft renouvellent leur session sur `login.live.com/oauth20_token.srf` ; ceux des modes device code et navigateur conservent le renouvellement Entra (`login.microsoftonline.com/consumers`). Le flux utilisé est enregistré avec les jetons dans le Coffre Windows.
- Ouverture du lien de code d’appareil en **navigation privée** (Edge, Chrome, Firefox, Brave, Vivaldi, Opera) pour éviter la réutilisation silencieuse d’un compte déjà connecté dans le navigateur.
- Vérification de la possession de Minecraft: Java Edition.
- Plusieurs comptes, changement de compte actif et renouvellement de session.
- Jetons conservés dans le **Coffre d’identification Windows** (backend `windows-native` de `keyring`, secret découpé en segments pour respecter la limite de 2 560 octets par entrée), jamais dans `settings.json`.
- Profil, skin avec aperçu 3D **orienté dos par défaut** pour mettre la cape en valeur, tout en restant tournable à la souris. Bascule **Cape / Élytra** dans l’aperçu pour voir le même emblème sur les ailes, et **aperçu au survol** d’une cape possédée (sans l’appliquer au profil). Liste des capes possédées, activation et masquage d’une cape officielle. Les textures officielles sont forcées en HTTPS pour que l’aperçu 3D et les capes se chargent réellement.
- **Changement de skin** : import d’un PNG officiel (64 × 64 ou 64 × 32, 64 Ko maximum), choix du modèle classique ou fin, et retour au skin par défaut (Steve/Alex). L’envoi utilise l’API Mojang officielle (`POST /minecraft/profile/skins`, `DELETE /minecraft/profile/skins/active`) avec le jeton Minecraft du compte, puis le profil est rafraîchi.
- Têtes de joueur dessinées directement depuis la texture officielle du skin (visage + chapeau), sans dépendre de Crafatar ou mc-heads. Le cadrage est calculé sur les dimensions réelles de la texture (64×32, 64×64 et skins HD), jamais sur une taille supposée.
- Si la texture officielle est indisponible, repli sur mc-heads puis Crafatar, et enfin sur une vignette à l’initiale du pseudo : plus jamais de carré noir.
- Vignettes de capes découpées sur la **face extérieure réelle** de la texture (colonnes 1-10, lignes 1-16), en 64×32 comme en legacy 22×17, avec mise à l’échelle calculée sur les dimensions de l’image.
- Toutes les confirmations d’actions destructives (déconnexion d’un compte, suppression ou restauration de sauvegarde, suppression de contenu ou de serveur, avertissement « code Java ») passent par la boîte de dialogue native `plugin-dialog` : `window.confirm` est remplacé par le plugin et renvoie une Promise, ce qui laissait passer les actions sans attendre la réponse.

### Instances et lancement

- Instances isolées : mods, mondes, configurations et captures séparés.
- Versions release et snapshots du manifeste officiel Mojang, avec source officielle de repli et nouvelle tentative en cas d’échec réseau.
- Vanilla, Fabric, Quilt, Forge et NeoForge, ainsi que **Horizon**, le client natif Rust de Minecraft Java Edition 26.3.
- Installateurs Forge et NeoForge exécutés dans le dossier de données avec un `launcher_profiles.json` minimal créé **à la demande** (jamais écrasé s’il existe, et ignoré si `launcher_profiles_microsoft_store.json` est déjà présent) : l’erreur « There is no minecraft launcher profile » ne peut plus bloquer l’installation. Leur journal est écrit dans `cache/` et joint au message d’erreur en cas d’échec.
- L’`ignoreList` de BootstrapLauncher est complété avec le **nom réel du jar client** (`versions/<version>/<version>.jar`) juste avant le lancement : les instances Forge et NeoForge 1.17+ ne peuvent plus échouer sur l’erreur JPMS `Modules minecraft and _1._21._1 export package net.minecraft.obfuscate` (jar Minecraft chargé deux fois dans la couche de modules).
- Détection automatique de la version Java requise ou choix explicite de **Java 8, 11, 17, 21 ou 25** par instance, avec installation et vérification d’Eclipse Temurin.
- **Détection matérielle** : processeur, carte graphique, RAM totale, cœurs logiques et version de Windows dans `Paramètres > Système`, avec la **mémoire conseillée** (RAM totale − 2 Go, plafonnée à 8 Go, 12 Go au-delà de 32 Go) rappelée sous le curseur mémoire de chaque instance.
- Téléchargements HTTPS vérifiés du client, des bibliothèques, des natives et des assets.
- Reprise des téléchargements, tentatives automatiques et vérification SHA-1, SHA-256 ou SHA-512 selon les métadonnées disponibles.
- Java Temurin vérifié par SHA-256 ; empreinte locale de `java.exe` contrôlée avant chaque lancement. Les runtimes sont mis en cache par version majeure dans `runtimes/` et réutilisés entre les instances.
- RAM, **version de Java** (automatique ou forcée), arguments JVM, résolution, plein écran et serveur au démarrage par instance.
- Une version Java inférieure au minimum exigé par Minecraft est refusée au lancement avec un message explicite.
- Connexion directe à un serveur au lancement : `--quickPlayMultiplayer` sur Minecraft 1.20+, avec repli sur `--server` / `--port` pour les versions antérieures.
- Image de couverture par instance : icône du projet (Modrinth ou CurseForge) pour les modpacks installés depuis le catalogue, image personnelle (PNG, JPEG ou WebP) importable depuis la page de l’instance, couverture spatiale par défaut issue du panorama XalLauncher et logo XalLauncher en repli.
- Dossier de données configurable (instances, bibliothèques, assets, runtimes, journaux, sauvegardes) avec déplacement des données existantes et redémarrage automatique.
- Classpaths longs via fichier d’arguments Java sur les runtimes compatibles.
- Console en direct alimentée par `logs/latest.log` du jeu (le JVM cesse d’écrire sur la sortie standard après l’ouverture de la fenêtre), journal local, arrêt du processus, **fermeture forcée** (`taskkill /T`) d’un jeu figé et temps de jeu.
- **Surveillance des blocages** : si la fenêtre du jeu cesse de répondre, XalLauncher confirme la détection, capture un **rapport de diagnostic** (`jstack` + fin du journal du jeu et du launcher) dans `logs/<instance>-hang-<date>.txt` et prévient l’interface. Le bouton **Arrêter** ferme alors le jeu de force.
- Les parties en cours sont mémorisées dans `running.json` (pid) : après un redémarrage du launcher, une instance déjà lancée reste reconnue et ne peut plus être lancée deux fois en parallèle.
- Import d’instances Modrinth (`.mrpack`), CurseForge (`.zip`), Prism Launcher / MultiMC (`.zip` ou dossier), **ATLauncher** (`instance.json`), **FTB App** (`instance.json` + `logs/latest.log`) et **dossier `.minecraft` brut** (`launcher_profiles.json` ou `versions/`), avec détection automatique du format, restauration des réglages Prism (RAM, serveur) et des réglages XalLauncher (`xallauncher.json`). Seul le contenu de jeu est copié (mods, configs, mondes, options, serveurs), jamais les bibliothèques, assets ou caches du launcher source.
- **Vérification et réparation de l’installation** : contrôle le jar client, les bibliothèques, l’index d’assets et la présence des objets d’assets (empreintes SHA-1), signale les mods `.jar` illisibles, puis **retélécharge uniquement ce qui manque ou est corrompu** avec les mêmes empreintes que le manifeste Mojang. La vérification est en lecture seule ; la réparation est bloquée pendant une partie et ne s’applique pas aux instances Horizon (contrôlées par `horizon-prepare --check`).
- Export d’une instance en `.mrpack` autonome, réimportable dans XalLauncher, Prism Launcher, MultiMC, ATLauncher et Modrinth App, avec inclusion facultative des mondes et des captures.
- L’interface indique les formats supportés dans le dialogue d’import ; les formats non reconnus produisent un message explicite.

### Horizon (moteur natif Rust)

- Instance **Horizon** dédiée à **Minecraft Java Edition 26.3**. La source officielle est le dépôt GitHub `horizon-rust/horizon` ; les builds **Nightly** sont téléchargés depuis le miroir officiel `https://dl.playhorizon.dev` (`releases.json` et `catalog.json`), avec cache local et relecture hors-ligne.
- Archive Windows vérifiée par **SHA-256** contre `SHA256SUMS`, puis extraction complète (`horizon-client`, `horizon-prepare`, `research-lock.json`, `exporters/`).
- Préparation des ressources à partir de la copie Minecraft 26.3 possédée par le joueur : client, bibliothèques Maven, assets et `server.jar` téléchargé depuis le manifeste Mojang, avec vérification des empreintes.
- Le manifeste `26.3.json` est conservé **octet pour octet** (jamais resérialisé), puis son SHA-1 est comparé à `research-lock.json` ; si Mojang republie un fichier non accepté, XalLauncher utilise automatiquement le manifeste épinglé fourni par Horizon.
- **JDK 25 Temurin** dédié à `horizon-prepare` (`runtimes/jdk-25`), séparé du JRE utilisé par les instances Minecraft classiques. Aucun Java n’est utilisé pour exécuter Horizon.
- Lancement natif avec `--resources`, `--game-dir`, `--home`, résolution, plein écran et serveur de démarrage ; le jeton Minecraft est transmis par **stdin** (`--session-stdin`), jamais en ligne de commande.
- `horizon-prepare --check` est exécuté avant chaque partie ; une préparation incomplète est refaite automatiquement.
- Marché **Horizon** intégré aux onglets Mods / Mods natifs / Resource packs / Shaders d’une instance Horizon : registre `https://dl.playhorizon.dev/mods/index.json` (copie officielle du catalogue `horizon-rust/horizon-mods`), filtrage Minecraft 26.3, installation vérifiée par SHA-256 et taille ; les fichiers proviennent de `https://dl.playhorizon.dev/mods/files/`.
- Mods `.hmod` installés dans `horizon-mods/` et activés dans `horizon-mods.txt` (`mod.<id>:true`) ; mods natifs `.hmod` (`kind = "native-mod"`) stockés en paquets source dans `horizon-native-mods/<id>.hmod` et activés de la même façon ; resource packs dans `resourcepacks/`, shaders `.hshader` ou `.zip` dans `shaderpacks/`.
- **Serveur officiel Horizon masqué par défaut** : XalLauncher écrit `horizon_official_server.txt` avec l’adresse `play.playhorizon.dev` avant chaque lancement, ce qui empêche Horizon d’ajouter son SMP « Horizon Official » à `servers.dat`. Les entrées déjà présentes sont retirées avec sauvegarde `servers.dat.xal-backup` ; les serveurs du joueur sont conservés. Une option dans `Paramètres > Horizon` permet de réafficher ce serveur.

### Contenu

- Recherche **Modrinth et CurseForge** de mods, resource packs et shaders directement depuis chaque instance, avec choix du fournisseur.
- Marché Horizon pour les instances Horizon : mods `.hmod`, mods natifs `.hmod` (paquets source), resource packs et shaders compatibles avec Minecraft 26.3, sans exposition des mods Java.
- Les mods natifs Horizon sont installés en **paquets source `.hmod`** et marqués « build requis » : ils ne sont pas compilés par XalLauncher et ne se chargent pas tant qu’un build natif Horizon n’a pas été produit par le launcher officiel. Les anciens `.hnmod` (fichiers ou dossiers extraits) sont détectés comme « ancien format — incompatible », ne sont jamais supprimés automatiquement et peuvent être remplacés depuis le marché ou supprimés.
- Recherche de modpacks **Modrinth, CurseForge et Horizon** depuis la Bibliothèque, avec création automatique d’une nouvelle instance isolée.
- Scroll infini dans les explorateurs (24 résultats par page, chargement automatique) et tri par pertinence, téléchargements, popularité, nouveautés ou dernière mise à jour.
- L’explorateur reste ouvert sur la page « Ajouter » après une installation, pour enchaîner plusieurs contenus sans revenir à la liste. La position de défilement est conservée et un bouton **Remonter en haut** apparaît dès que l’on fait défiler les résultats.
- **Recherche avancée des modpacks** : catégories (Modrinth, CurseForge et Horizon), version Minecraft, environnement client/serveur, open source et téléchargements minimum (facettes Modrinth). Le dialogue « Découvrir des modpacks » s’ouvre dans une fenêtre large à deux colonnes, sans défilement horizontal.
- **Filtre « contient ces mods »** : jusqu’à **10 mods obligatoires** par fournisseur (mode « tous requis » par défaut, ou « au moins un »). Les manifestes (`.mrpack`, `manifest.json` CurseForge, `horizon-modpack.toml`) sont lus **directement dans l’archive distante par requêtes HTTP `Range`** (fin de fichier → répertoire central → entrée du manifeste) : quelques dizaines de kilo-octets au lieu de 40 à 200 Mio, donc plus de « pack trop volumineux » ni de délai dépassé. Un téléchargement complet (plafond 512 Mio) reste le repli si le CDN ignore `Range`. La case **Correspondants seulement** s’active automatiquement dès qu’un mod obligatoire est choisi (et reste **désactivée** sans mod ; un décochage manuel est mémorisé). Quand elle est cochée, l’explorateur **charge et analyse automatiquement les pages suivantes** — jusqu’à **480 packs (20 pages)** sur Modrinth/Horizon et **240 packs (10 pages)** sur CurseForge, à cause de son quota — afin de ne pas « sauter » les correspondants situés plus loin dans le tri choisi (pertinence, téléchargements…) ; un bouton **Arrêter** interrompt la recherche et **Poursuivre** l’étend de 20 pages supplémentaires. Les résultats sont mis en cache **30 jours** dans `cache/pack-contents/` (y compris les échecs, conservés 30 minutes avant nouvelle tentative). Le cache est **persistant** : au démarrage et à chaque réouverture de l’explorateur, les modpacks déjà analysés sont rechargés instantanément depuis le disque (commande `list_pack_contents`). **Aucune carte ne disparaît** : les packs qui contiennent vos mods sont regroupés **tout en haut** dans la section « Contiennent vos mods », puis viennent les « Autres résultats » (masqués par le filtre). Chaque carte affiche son statut : `Analyse du manifeste…`, `2/3 mods requis`, `Il manque des mods requis`, `Archive trop volumineuse`, `Limite de débit CurseForge`, `Bloqué par l’auteur`, avec un bouton **Réessayer** par carte et **Réessayer les échecs** pour tout le lot ; un résumé agrégé des causes est affiché au-dessus des autres résultats. L’analyse se fait aussi par lots manuels de 24 packs (bouton **Analyser 24 packs de plus**), envoyés par paquets de 24 à `modpack_contents` avec une retentative automatique ; CurseForge est analysé **en série** pour respecter son quota (l’API répond `403 Request blocked` via CloudFront sans en-tête de quota, ces réponses sont retentées avec back-off et ne sont plus confondues avec une clé invalide). Les listes de résultats sont mémorisées par signature de recherche (fournisseur, tri, version, catégories, texte) : revenir sur une recherche déjà consultée restaure **toutes** les pages déjà chargées. Chaque analyse est journalisée dans `logs/pack-scan.log` (durée, résultat, cause). La recherche CurseForge envoie toujours un `sortField` explicite : l’API CurseForge ignore `searchFilter` (et renvoie des résultats hors sujet) tant qu’aucun tri n’est fourni. La pertinence est donc mappée sur **Popularity** (et sur **TotalDownloads** pour la navigation de modpacks sans requête), ce qui garantit des résultats réels ; le sélecteur applique en complément un **filtre de pertinence** (nom, slug, auteur) et un **repli par slug** (`/v1/mods/search?slug=…`) comme filet de sécurité.
- **Distribution restreinte CurseForge** : les projets dont l’auteur interdit le téléchargement via l’API (`allowModDistribution = false`, ex. *Create Train Parts*) sont marqués « Téléchargement API indisponible » et leur bouton devient **Ouvrir sur CurseForge**. Pour un modpack, un **pré-vol** (`inspect_curseforge_modpack`) calcule la **vraie liste des mods bloqués avant tout téléchargement** (`/mods` et `/mods/files` par lots de 50, puis cache `pack-contents` marqué `blockedComplete` pendant 30 jours). Pour chaque mod bloqué, XalLauncher cherche ensuite **le fichier binaire identique sur Modrinth** grâce à l’empreinte **SHA‑1** publiée par CurseForge (`POST /v2/version_files`, un seul appel par pack) : s’il existe, il est téléchargé depuis Modrinth et vérifié par la même empreinte — l’auteur autorise la distribution là-bas, rien n’est contourné. Le dialogue distingue donc deux groupes : **récupérés automatiquement depuis Modrinth** (nom du fichier affiché) et **à télécharger manuellement** (lien CurseForge), et son bouton devient **Installer sans les N mods restants** ; les mods récupérables seuls ne déclenchent plus aucune fenêtre. Le récapitulatif final indique le nombre de mods récupérés et la liste des mods restants. L’import d’une archive `.zip` CurseForge téléchargée à la main applique exactement la même logique et remonte les deux catégories en avertissements.
- Filtrage par version de Minecraft et modloader, avec choix de la publication exacte à installer, y compris une version plus ancienne.
- Installation des dépendances obligatoires CurseForge et Modrinth, respect de leurs éventuelles versions imposées et remplacement des anciennes versions d’un projet.
- **Mises à jour des contenus** : chaque section (Mods, Resource packs, Shaders) vérifie automatiquement les contenus installés avec la dernière version compatible (version Minecraft et modloader), avec un cache de 10 minutes. Les contenus à mettre à jour sont **regroupés en haut de la liste** et signalés par un repère visuel ; un badge de version et un bouton **« Mettre à jour »** n’apparaissent que sur les contenus concernés, pour les mettre à jour **individuellement**. Un bouton compact **« Tout mettre à jour (n) »**, confirmé par une liste, permet une application groupée. Les mods ajoutés à la main ou issus d’un import sans métadonnées sont **identifiés automatiquement par empreinte SHA-1 auprès de Modrinth**, et les contenus non vérifiables (non identifiés, fournisseur indisponible, aucune version compatible) sont **listés avec leur raison**. Les dépendances obligatoires sont ajoutées automatiquement et les contenus désactivés sont ignorés (les instances Horizon ne sont pas concernées).
- Identification des contenus et versions déjà installés dans l’explorateur, sans téléchargement redondant, y compris lorsqu’un projet a été installé depuis l’autre plateforme (détection croisée par empreinte CurseForge et SHA-1 Modrinth).
- Les métadonnées des contenus installés (fournisseur, projet, version, icône) sont stockées dans `instances/<id>/metadata/` et non dans `mods`, `resourcepacks` ou `shaderpacks` : les dossiers de jeu restent propres pour les joueurs.
- Téléchargements parallèles des mods et dépendances selon le nombre de tâches configuré, avec progression globale.
- Installation de la dernière publication d’un modpack Modrinth, CurseForge ou Horizon (avec récupération de l’icône du projet), import de fichiers `.mrpack` et des archives `.zip` CurseForge ; les `.hpack` s’installent depuis la Bibliothèque via le registre Horizon.
- Import de contenus locaux **par lot** : plusieurs `.jar` ou `.zip` à la fois, ou glisser-déposer dans l’onglet Mods / Resource packs / Shaders.
- Activation/désactivation et suppression de contenus locaux.
- Avertissement explicite avant l’import de mods locaux et l’installation ou l’import de modpacks : code Java exécutable pour Minecraft, contenu `.hmod` sandboxé pour Horizon, paquet natif `.hmod` destiné à être compilé et exécuté avec les droits du compte.
- Liste des mondes et galerie des captures d’écran : un clic sur une vignette ouvre l’image **en pleine résolution** dans une visionneuse (navigation ← / →, Échap pour fermer).
- Sauvegardes ZIP des mondes, restauration sécurisée et sauvegarde automatique avant restauration.

### Formats d’instances

| Format | Extension | Import | Export |
|---|---|---|---|
| Modrinth | `.mrpack` | ✅ | ✅ (format d’export) |
| CurseForge | `.zip` | ✅ (clé API requise si le pack contient des fichiers) | — |
| Horizon | `.hpack` | ✅ (depuis la Bibliothèque, registre Horizon) | — |
| Prism Launcher / MultiMC | `.zip` ou dossier | ✅ | — |
| ATLauncher | dossier (`instance.json`) | ✅ | — |
| FTB App | dossier (`instance.json` + `logs/latest.log`) | ✅ | — |
| Dossier `.minecraft` | dossier | ✅ | — |
| XalLauncher | `.mrpack` | ✅ | ✅ |

- L’import détecte le format **par le contenu** de l’archive, pas par son extension.
- Un pack exporté par XalLauncher contient `modrinth.index.json`, tous les fichiers dans `overrides/`, `xallauncher.json` (RAM, version de Java, résolution, JVM, modules, serveur) et `xallauncher-content.json` (fournisseur, projet et version des contenus installés). Il se réimporte sans téléchargement dans XalLauncher, Prism Launcher, MultiMC, ATLauncher et Modrinth App.
- Les mondes et les captures sont exclus par défaut à l’export ; deux options permettent de les inclure.
- **Formats non pris en charge** : Technic (`bin/modpack.jar` est détecté puis refusé avec un message explicite).
- **FTB App** : la version Minecraft n’est pas stockée dans `instance.json` ; elle est lue dans `logs/latest.log`, donc le pack doit avoir été lancé au moins une fois dans FTB App. Les packs FTB téléchargés au format CurseForge s’importent normalement en `.zip`.
- **Dossier `.minecraft` brut** : la version et le modloader sont déduits de `launcher_profiles.json` puis du JSON de version (`inheritsFrom`) ; seuls mods, configs, mondes, `options.txt` et `servers.dat` sont copiés.
- **ATLauncher** : seuls `id` (version Minecraft), `launcher.name` et `launcher.loaderVersion` sont lus dans `instance.json` ; les autres champs sont ignorés.
- Le pack de branding XalLauncher, les journaux, les rapports de crash et les caches sont toujours exclus de l’export.

### Modules par instance

Chaque instance possède un onglet **Modules**. Les réglages sont appliqués au lancement et ne modifient jamais l’installation d’un modloader.

- **Performance** (sans mods, **activé par défaut en mode automatique**) :
  - **tout est détecté automatiquement d’après le PC** : `performanceAuto` (défaut `true`) et `performance` (défaut `true`) font que le lancement applique la résolution Rust `performance_resolution` (commande Tauri `performance_resolution(id)`) ; la carte du panneau Modules affiche chaque décision (« Réglages détectés automatiquement » : GC, arguments JVM, priorité, EcoQoS, affinité, analyse GC) avec ses raisons, **« Personnaliser »** bascule en mode manuel (cases pré-remplies depuis la détection) et **« Revenir en automatique »** réactive la détection. Les instances existantes sont migrées une seule fois vers le mode automatique (marqueur `.performance-auto-v1`) : un module coupé ensuite n’est pas réactivé. Les instances Horizon (moteur natif, sans Java) ne reçoivent rien ;
  - arguments JVM Aikar (G1GC, `Xms = Xmx`, `AlwaysPreTouch`…), avec variante Aikar automatique au-delà de 12 Go de heap, `-XX:+ExplicitGCInvokesConcurrent` et `-XX:+UseCompactObjectHeaders` sur Java 24+ (64 bits) : activés d’office pour toute instance Java. `DisableExplicitGC` et `PerfDisableSharedMem` ne sont plus injectés (ils empêchaient la libération de la mémoire native des mods) mais restent nettoyés d’une configuration existante ;
  - **Garbage Collector automatique par instance** (règles Polyfrost/OneLauncher complétées par des paliers Shenandoah) : le mode **`Automatique` est le défaut** et résout le collecteur au lancement — `ZGC générationnel` si Java 21+, 64 bits, au moins **12 cœurs**, un heap ≥ **8 Go** et une RAM totale ≥ **3× le heap** ; sinon `Shenandoah générationnel` (Java 25+) ou `Shenandoah` (Java 15+) si le PC a au moins **5 cœurs** et **2 Go de RAM au-delà du heap** et que la JVM embarque Shenandoah (runtime Temurin géré par le launcher — un `javaPath` personnalisé tel qu’Oracle exclut Shenandoah de l’automatique avec la raison affichée) ; sinon `G1` avec le détail des critères manquants. La version de Java est elle aussi déduite quand l’instance ne force rien (`default_java_major` : Java 21 pour 1.21.x, Java 25 pour 26.x, etc.) et le runtime Temurin correspondant est téléchargé/vérifié au lancement. Le GC résolu est affiché dans le panneau Modules (`gc_resolution` pour le hint « Résolu sur ce PC », `performance_resolution` pour la carte automatique) et le scan GC enregistre le preset réellement utilisé. Les presets manuels restent disponibles (`G1`, `ZGC`, `ZGC générationnel`, `Shenandoah`, `Shenandoah générationnel`) : chaque preset affiche son Java minimum (`G1` 8+, `ZGC`/`Shenandoah` 15+, `ZGC générationnel` 21+, `Shenandoah générationnel` 25+) ; une option incompatible est bloquée avec sa raison au lieu de retomber silencieusement sur un autre GC, et propose **« Passer à Java N et activer ce GC »** : la version de Java et le preset sont enregistrés en une seule action, avec confirmation préalable pour Java 21 sur Minecraft ancien et pour Java 25. Un `-XX:+Use…GC` écrit dans les arguments JVM personnalisés de l’instance reste prioritaire (aucun GC automatique n’est ajouté) ; les instances encore sur l’ancien défaut `g1` sont migrées vers `auto` au démarrage ;
  - **analyse GC dans tous les modes** : journal local `logs/xal-gc.log` (`-Xlog:gc*` en Java 9+ — indispensable pour lire les pauses `[gc,phases]` de ZGC et ZGC générationnel —, `PrintGCDetails` en Java 8) analysé quel que soit le collecteur choisi (`G1`, `ZGC`, `ZGC générationnel`, `Shenandoah`, `Shenandoah générationnel`). Mesures des pauses, du temps GC, du heap (lignes de cycle ZGC `128M(25%)->64M(12%)`, `12M->8M(256M)` de Shenandoah et capacité exacte `Max Capacity: 10240M`) et du taux d’allocation, affichées avec une précision adaptative (`µs` pour les pauses sub-milliseconde de ZGC, trois décimales sous 0,1 % de temps GC) ; la carte indique le preset de la session analysée, **compare les 12 dernières sessions** (pauses max, temps GC, date, meilleure session mise en avant) et permet de revenir à un ancien collecteur en un clic. La recommandation ne force jamais un retour à `G1` quand le preset courant est déjà bon, et propose désormais `Shenandoah`/`Shenandoah générationnel` sur les machines modestes (Java 15+ / 25+, Shenandoah disponible, moins de 12 cœurs ou heap < 8 Go) avant ZGC ; le changement s’applique au lancement suivant. Le scan est désactivable et ne s’applique qu’aux instances Java. **Un conseil de changement est affiché directement** dès qu’une recommandation fiable (au moins 5 collectes, confiance moyenne ou élevée) diffère du preset courant : carte sur la page de l’instance, bandeau global pour l’instance active sur les autres pages, avec mesure des pauses, gain constaté quand une session du preset recommandé existe dans l’historique, bouton d’application en un clic (qui active aussi les arguments JVM) et report **« Plus tard »** mémorisé 7 jours ;
  - **`options.txt` n’est pas modifié par le launcher** : les réglages graphiques restent ceux du joueur (comme OneClient, qui ne livre aucun `options.txt` et laisse le choix en jeu). Seule la clé `preferredGraphicsBackend` est écrite, et uniquement sur 26.2+ (voir Mode graphique ci-dessous) ;
  - priorité Windows élevée et désactivation d’EcoQoS : activées d’office sous Windows (et seulement sous Windows) ;
  - affinité sur les cœurs performance **des seuls CPU hybrides** : les classes d’efficacité sont lues via `GetLogicalProcessorInformationEx` ; un CPU homogène reste sans affinité (« CPU homogène : pas d’affinité P-cores »), un CPU hybride reçoit l’affinité P-cores avec `ActiveProcessorCount` aligné sur ces cœurs.
- **Mode graphique par instance** (`Auto`, `Vulkan` ou `OpenGL`) : en mode automatique, le launcher lit les mods installés dans `mods/` (Sodium, Iris, XalVulkan, Voxy, Distant Horizons…) et choisit le moteur. Minecraft 26.2+ reçoit Vulkan via `preferredGraphicsBackend` dans `options.txt` (`"vulkan"` sur 26.2–26.3 où le moteur est expérimental, `"default"` sur 26.4+ où il est par défaut), avec repli automatique sur OpenGL si un mod l’exige (Voxy, Iris < 1.12, Sodium < 0.9, Distant Horizons). **Sur 1.21.11 et 26.1, la présence de `xalvulkan` suffit à passer en Vulkan** : XalVulkan compose la frame OpenGL du jeu vers la swapchain Vulkan, le rendu reste donc sur le chemin OpenGL interne et les mods OpenGL (Sodium 0.8, Iris 1.10) restent compatibles — ils ne bloquent plus le mode automatique et sont signalés par des avertissements (`warn.readback_cost`, `warn.shaders_gl_only`). Au lancement, le mode Vulkan sur 1.21.11–26.1 ajoute **`-Dxalvulkan.compose=auto`** aux arguments JVM quand `xalvulkan` est présent dans `mods/` : XalVulkan 0.15+ ne compose que si un shaderpack Iris est actif ou si `XALVULKAN_SCALE < 1`, et bascule à chaud quand l’état des shaders change (sinon flip OpenGL natif, aucun coût de copie par frame). Un `-Dxalvulkan.compose=…` déjà fourni dans les arguments JVM de l’instance est respecté, et rien n’est ajouté sans le mod. Le blocage ne s’applique plus qu’au Vulkan **natif** (26.2+). La page de l’instance affiche le moteur retenu, les raisons, les avertissements et les mods détectés ; un avertissement est demandé avant le lancement lorsqu’un moteur forcé est incompatible (Vulkan forcé sous 26.2 sans XalVulkan, ou avec un mod OpenGL uniquement sur Vulkan natif). Les instances Horizon gardent leur moteur natif.
- **Pack performance (Vulkan)** : depuis la page **Instances**, le bouton **Instance XalPackPerf** crée une instance Fabric 1.21.11 neuve et y installe le pack décrit par `perf-bundle.json` (Sodium, Lithium, ImmediatelyFast, EntityCulling, FerriteCore, Sodium Extra, VMP, Particle Core, Ixeris, AsyncLogger, Structure Layout Optimizer, Faster Shadow Mapper, spark, Fabric API) avec deux profils — **Performance (Vulkan)** et **Vulkan + Shaders** (qui ajoute Iris) —, des mods optionnels (Cull Fewer Leaves, More Culling, Debugify, ThreadTweak, Continuity, 3D Skin Layers, **Voxy**) et expérimentaux (C2ME, ScalableLux, alpha). **Voxy** (`voxy-0.2.16-beta`, OpenGL 4.6) fonctionne en 1.21.11 avec **XalVulkan** (le rendu reste OpenGL en interne, seule la frame est composée vers Vulkan ; `weiter` n’est requis que pour le Vulkan natif de 26.3) : il est épinglé sur sa version Modrinth exacte (`version_id`) et impose, via `pins`, **Sodium 0.8.12** et **Sodium Extra 0.9.1** (Sodium Extra 0.9.6 exige Sodium 0.8.15 et Voxy 0.2.16 n’accepte que `=0.8.4/6/7/11/12`) ; dès que Voxy est décoché, la conversion suivante remet Sodium 0.8.15 et Sodium Extra 0.9.6. **Cull Fewer Leaves et More Culling sont exclusifs** : Cull Fewer Leaves déclare `breaks: moreculling *` dans son `fabric.mod.json` (toutes ses versions), donc les deux toggles se décochent mutuellement dans l’interface (`conflicts` dans `perf-bundle.json`) et le backend écarte Cull Fewer Leaves si les deux sont demandés (More Culling est conservé). L’état On/Off des mods optionnels et expérimentaux est **persisté par instance** (`perfOptional`, `perfExperimental` dans `instances.json`) à chaque clic, restauré à l’ouverture du panneau, et le profil retenu (`perfProfile`) est pré-sélectionné. **ModernFix est installé automatiquement via l’API CurseForge** (`provider: "curseforge"`, résolution par slug, clé CurseForge intégrée à la release ou renseignée dans Paramètres > CurseForge) ; la liste « à installer manuellement » ne sert plus que de repli si un auteur interdit le téléchargement par API. Les jars locaux XalVulkan et XalOptimizer sont **téléchargés automatiquement depuis GitHub Releases** (`repo` dans `perf-bundle.json` : `RitchiQc/XalVulkan` et `RitchiQc/XalOptimizer`) : le launcher choisit l’asset jar correspondant à la version de Minecraft (`xalvulkan-<version>+<mc>.jar`, hors `-sources`/`-dev`), vérifie le SHA-256 quand la release publie `SHA256SUMS`, contrôle que le jar déclare bien le mod attendu, puis le met en cache dans `<stockage>/local-mods/<version>/` avant de le copier dans `mods/` (les anciennes versions du même jar sont retirées). Si la release ne contient qu’une archive zip, le jar est extrait de l’archive ; hors-ligne, le cache local sert de repli (un jar de développement déposé à la main dans ce dossier est conservé s’il porte le même nom que l’asset). XalLib est embarqué en jar-in-jar dans les deux mods et n’est pas téléchargé séparément. Dossier créé automatiquement, bouton « Ouvrir le dossier ». L’état installé/absent de chaque mod (identifiant fabric + repli par nom de fichier normalisé), son fournisseur (badges CurseForge / GitHub) et une **barre de progression** (création, installation des mods, jars locaux, réglages) sont affichés.
- **Convertir une instance en XalPackPerf** : une instance Fabric 1.21.11 existante peut être transformée en instance XalPackPerf (profil au choix) — **en place par défaut**, avec sauvegarde ZIP optionnelle ou duplication préalable (les dossiers régénérables `.voxy`, `cache`, `logs`, `crash-reports` et `debug` ne sont jamais copiés, l’espace disque est contrôlé avant la copie et un échec de copie est annulé sans laisser de dossier orphelin) —, installation du pack puis réglages (mode graphique Vulkan quand XalVulkan est copié, module Performance activé, `perfProfile` enregistré sur l’instance). Les mods **incompatibles Vulkan** déjà présents sont écartés du transfert : `gl_only` (Voxy, Iris < 1.12) et `needs_patch` (Distant Horizons, Sodium < 0.9) sont déplacés dans `<instance>/mods-disabled/` (jamais supprimés) — exclusion systématique sur Vulkan natif (26.2+), et aussi sur le chemin XalVulkan quand l’option « strict » est cochée ; **les mods fournis par le pack (dont Sodium 0.8.15) ne sont jamais écartés**. Une barre de progression suit les phases (copie, sauvegarde, mise à l’écart, installation des mods, téléchargement GitHub des jars locaux, réglages) et le panneau se met à jour à la fin (badges Installé/Absent). Relancer la conversion est idempotent : un mod déjà installé dans la version compatible ciblée n’est pas re-téléchargé (seuls les mods absents ou plus anciens que la dernière version compatible sont téléchargés), et un doublon présent dans `mods-disabled/` est supprimé dès que le mod est réinstallé dans `mods/`. Un jar conflictuel déjà présent (ex. `cull-fewer-leaves` à côté de `moreculling`) est déplacé automatiquement dans `mods-disabled/` (réversible), et les conflits inconditionnels `breaks: "*"` entre mods installés sont signalés dans le rapport (`conflicts` et `warnings`). **Avant chaque lancement**, ces mêmes conflits `breaks: "*"` sont revérifiés dans `mods/` : la présence simultanée de deux mods incompatibles (ex. `cull-fewer-leaves` + `moreculling`) bloque le lancement avec un message explicite plutôt que de laisser Fabric échouer.
- **Profils du pack et composition Vulkan (XalVulkan 0.13+)** : le profil **Performance (Vulkan)** n'ajoute **aucune** composition GL → Vulkan (`compose: false`) : le jeu reste en **rendu OpenGL natif** (aucun coût de copie, FPS maximaux, Voxy compatible) et le mode graphique de l'instance est enregistré en `OpenGL` sur 1.21.11. Le profil **Vulkan + Shaders (Iris)** demande la composition (`compose: true`) : le launcher ajoute `-Dxalvulkan.compose=auto` (XalVulkan 0.15+ compose dès qu'un shaderpack Iris est actif, active/coupe à chaud quand l'état change, et laisse le flip OpenGL natif sans shaderpack), et le panneau affiche l'avertissement « perte de FPS attendue (≈ 30 à 50 % vs OpenGL natif) » lorsque des shaders sont utilisés. **Render scale** : avec `XALVULKAN_SCALE=0.75` (ou 0.5) dans les arguments JVM, XalVulkan réduit le framebuffer OpenGL du jeu (mixin `Window.getScreenWidth/Height` + redimensionnement du framebuffer principal) puis agrandit la frame réduite en Vulkan (EASU + RCAS) → gain de FPS réel, compatible Voxy. La lecture de frame utilise par défaut le **PBO asynchrone** (anneau de 3 PBO, `-Dxalvulkan.pbo=false` pour couper).- **Prérequis et réparations automatiques du pack** : à la fin de chaque installation, conversion ou création d'instance XalPackPerf, le launcher remet l'instance dans un état jouable sans réglage manuel — les versions imposées par le pack (Voxy → **Sodium 0.8.12** + **Sodium Extra 0.9.1**, `version_id` et `pins` du manifeste) sont réinstallées si elles ont dérivé, les jars en double d'un même mod sont déplacés vers `mods-disabled/`, et le **Fabric Loader** comme **Java** sont relevés au minimum exigé par le manifeste (`min_loader` = 0.20.1, `min_java` de C2ME = 25) et par les `depends.fabricloader` / `depends.java` lus dans les `fabric.mod.json` installés (XalVulkan, XalOptimizer, Fabric Language Kotlin, C2ME…). Le rapport de conversion affiche « Fabric Loader mis à jour : 0.19.3 → 0.20.1 », « Java passé à 25 », les versions réparées et les doublons écartés ; le panneau signale avant clic un loader ou un Java trop ancien (`loaderOk`, `javaOk`, `requiredJava`, `minLoader` dans `perf_bundle_info`). Un **garde-fou au lancement** vérifie les mêmes exigences et affiche un message clair en français au lieu de l'écran rouge de Fabric. Les **mises à jour de contenu** ne proposent plus de remplacer un mod épinglé par le pack (`pinnedByPack` dans la liste des contenus non vérifiés), ce qui évite de casser Voxy en mettant Sodium à jour.
- **Pile native LWJGL élargie en Vulkan** : les lancements en mode graphique **Vulkan** (composition XalVulkan sur 1.21.11–26.1 ou Vulkan natif 26.2+) reçoivent automatiquement **`-Dorg.lwjgl.system.stackSize=512`** (64 Kio par défaut), sauf si l'instance fixe déjà `-Dorg.lwjgl.system.stackSize=`. Cela corrige le crash « XalVulkan Vulkan indisponible : OutOfMemoryError : Out of stack space » observé avec certains pilotes NVIDIA (sonde Vulkan saturant la `MemoryStack` de LWJGL, équivalent de VulkanMod #665), que Minecraft masquait ensuite par une `NullPointerException` dans `CrashReportCategory.validateStackTrace` (MC-307905, corrigé en 26.2). Le diagnostic de crash reconnaît désormais cette cause (`lwjgl_stack`) au lieu de la confondre avec un manque de tas (`memory`, réservé à `Java heap space`).
- **Branding XalLauncher** (activé par défaut) : resource pack avec panorama cubemap 2048×2048 **pré-calculé et embarqué dans le binaire** (nébuleuse volumétrique, poussière en absorption, étoiles avec profondeur, dithering anti-banding), splashs, icône de pack et titre de fenêtre XalLauncher. Aucun rendu n'a lieu au lancement : le pack est simplement copié dans l'instance. Son `pack.mcmeta` suit le format de la version : `pack_format` + `supported_formats` jusqu'à 1.21.8, puis `pack_format` + `min_format`/`max_format` à partir de 1.21.9 (formats 69 pour 1.21.9–1.21.10 et 75 pour 1.21.11), seuls champs acceptés par les versions récentes — sans eux le pack était rejeté au chargement. Désactivable par instance ; le pack est alors retiré des options du jeu.
- **Diagnostic de crash** (activé par défaut) : après un arrêt anormal — **code de sortie non nul ou arrêt pendant le démarrage sans jamais atteindre l’écran-titre** (code 0 sans `Sound engine started`/`Stopping!`) —, analyse du journal et des rapports de crash, détection des causes fréquentes (mémoire, Java, **mods incompatibles Fabric : `Incompatible mods found!`, `Mod resolution failed`, `breaks`**, Mixin, graphismes, installation corrompue, port, **arrêt pendant le démarrage**) et actions recommandées. Seul un rapport de crash **écrit pendant la session** (postérieur au dernier lancement) est retenu : un vieux `crash-reports/crash-*.txt` n’est plus présenté comme la cause de l’échec courant.
- **Sauvegarde automatique** : ZIP des mondes avant chaque lancement.
- **Mode jeu** : les animations lourdes du launcher (nébuleuse, étoiles, flous) sont coupées pendant une partie.

### Multijoueur et application

- Serveurs favoris avec statut réel, MOTD, version, joueurs et latence.
- Association d’un serveur à une instance et lancement rapide, avec connexion directe via Quick Play sur Minecraft 1.20+.
- Thèmes sombre, clair et **Espace** (nébuleuses animées et étoiles scintillantes), accents, animations réductibles et centre de progression.
- Recherche manuelle ou automatique de mises à jour signées via GitHub Releases (le dépôt ou l’hébergement du manifeste doit être accessible publiquement). Dès qu’une version est disponible, une **fenêtre de mise à jour** s’ouvre au démarrage (notes de version, progression, « Mettre à jour », « Plus tard », « Ignorer cette version » mémorisée et rappel dans la barre latérale) ; rien ne s’installe sans confirmation, et l’installation est bloquée tant que Minecraft tourne. Sous Windows, le launcher se ferme volontairement lorsque l’installeur démarre, puis redémarre à la fin.
- Interface **bilingue français / anglais** (`Paramètres > Apparence > Langue`) : navigation, paramètres, pages métier (accueil, instances, détail d’instance, serveurs, comptes, formulaires), messages du launcher et formatage des dates, nombres et tailles suivent la langue choisie. Les erreurs backend les plus courantes portent un code traduit ; les autres retombent sur leur message français. Les composants secondaires (explorateur de contenus, sauvegardes, dialogues d’import/export, filtres de modpacks) restent en français.
- **Discord Rich Presence** (activé par défaut, désactivable dans **Paramètres → Discord**) : pendant une partie, la carte Discord affiche « XalLauncher », la mention « En jeu » (ou « In game » en anglais), le chrono de la partie et l’illustration du launcher. L’adresse du serveur rejoint peut y être ajoutée via **Afficher l’adresse du serveur** (désactivée par défaut) : elle vient du serveur favori de l’instance, du lancement depuis la page Serveurs, puis du journal du jeu. La session IPC de Discord (named pipe) est ouverte **dès le démarrage du launcher** et conservée : Discord n’affiche qu’une seule activité, celle de la première application connectée. En complément, l’option **Faire reconnaître Minecraft par Discord** (activée par défaut) lance le jeu avec `javaw.exe` et ajoute la propriété JVM inerte `-DXalDiscord=net.minecraft.client.main.Main` : Discord reconnaît alors Minecraft comme jeu officiel et rattache la carte du launcher au jeu, ce qui la priorise face à Medal. L’activité est renvoyée toutes les 4,1 secondes (≈5 mises à jour par 20 secondes, limite de Discord), se rétablit seule après un redémarrage de Discord et porte le pid du jeu. L’option **Afficher « Prêt à jouer » hors partie** occupe le créneau entre deux sessions. Elle nécessite une application Discord dont l’identifiant public est intégré au build (`XAL_DISCORD_CLIENT_ID`) et l’image `logo` téléversée dans le portail développeur.

## Stockage et emplacement des données

- Le dossier choisi dans l’installeur NSIS ne concerne que les fichiers du programme (`XalLauncher.exe`, DLL et ressources). Les données du jeu sont stockées séparément.
- Les nouvelles installations utilisent par défaut `<dossier d’installation>\data` lorsque ce dossier est inscriptible ; sinon, `%LOCALAPPDATA%\Xaltar\XalLauncher\data` reste utilisé.
- Les installations existantes conservent leur dossier AppData. Au premier démarrage après mise à jour, XalLauncher propose de déplacer les données vers le dossier d’installation.
- Le chemin choisi est enregistré dans `%APPDATA%\Xaltar\XalLauncher\config\storage.json`.
- **Paramètres → Stockage** permet d’ouvrir le dossier, de le changer et de reprendre les instances, mods, bibliothèques, assets, runtimes, journaux et sauvegardes. Les chemins absolus des sauvegardes sont réécrits pendant le transfert ; l’ancien dossier est conservé par sécurité, notamment lors d’une copie entre disques.
- Le changement d’emplacement redémarre XalLauncher. Un jeu en cours bloque l’opération.
- Les captures d’écran et les images de couverture locales restent affichables quel que soit le dossier choisi : le protocole `asset` autorise dynamiquement le dossier de données au démarrage et la CSP autorise `asset:`, `http://asset.localhost` (Windows) ainsi que `https://asset.localhost` dans `img-src`.

## Démarrage du développement

### Prérequis

- Windows 10/11 x64 et WebView2.
- Node.js 24+ et npm.
- Rust stable 1.90+ via rustup.
- Visual Studio 2022 Build Tools avec la charge de travail **Développement Desktop en C++**.

```powershell
npm.cmd install
npm.cmd run tauri dev
```

Sous cette machine, PowerShell peut bloquer `npm.ps1` : utilisez donc `npm.cmd`.

### Vérifications

```powershell
npm.cmd run typecheck
npm.cmd test
npm.cmd run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml
```

Régénérer le panorama de branding (hors-ligne, ~45 s en release) :

```powershell
cargo run --release --manifest-path src-tauri/Cargo.toml --example bake_branding -- --size 2048 --ss 2
```

Créer l’installeur et les artefacts de mise à jour :

```powershell
npm.cmd run tauri build
```


## Configuration Microsoft Entra

Les joueurs n’ont aucune configuration à effectuer : l’identifiant public de l’application XalLauncher est intégré au launcher. Les étapes suivantes concernent uniquement les développeurs qui souhaitent utiliser leur propre inscription Microsoft Entra.

1. Ouvrez Microsoft Entra et créez une inscription d’application.
2. Choisissez la prise en charge des **comptes personnels Microsoft**.
3. Configurez l’application comme client public et activez le **flux de code d’appareil**.
4. Pour le **mode navigateur**, ouvrez `Authentification > Ajouter une plateforme > Applications mobiles et de bureau`, puis ajoutez l’URI de redirection **`http://localhost`** (sans port ni chemin) et enregistrez. Le port est ignoré par Microsoft pour les URI `localhost`.
5. Pour utiliser cette inscription, définissez son **Application (client) ID** dans `XAL_MICROSOFT_CLIENT_ID` au moment du build (voir ci-dessous).
6. Ajoutez ensuite un compte depuis `Comptes & capes`.

Le mode navigateur ouvre directement la page Microsoft avec `prompt=select_account` : le sélecteur de comptes s’affiche toujours, y compris l’option « Utiliser un autre compte ». Il est proposé dans la fenêtre de connexion, aux côtés du code d’appareil ; la **fenêtre Microsoft intégrée** reste le mode par défaut.

L’identifiant public de l’application XalLauncher est intégré par défaut : les joueurs n’ont pas besoin de créer leur propre application Entra ni de le configurer dans le launcher. Pour utiliser une autre inscription, définis `XAL_MICROSOFT_CLIENT_ID` à la compilation. Cet identifiant est **public** : ce n’est pas un secret et il ne faut jamais utiliser de secret client Microsoft dans une application desktop.

Pour distribuer le launcher sans demander de configuration aux joueurs, définis cette variable lors du build :

```powershell
$env:XAL_MICROSOFT_CLIENT_ID = "ton-application-client-id"
npm.cmd run tauri build
```

Pour les Releases GitHub, crée la **variable** de dépôt `XAL_MICROSOFT_CLIENT_ID` dans `Settings > Secrets and variables > Actions > Variables`. Le workflow de Release l’intégrera automatiquement comme valeur par défaut. Chaque joueur se connectera ensuite avec son propre compte Microsoft, sans créer sa propre application Entra.

## Publier une release

Le workflow `.github/workflows/release.yml` se déclenche depuis **Actions > Release Windows > Run workflow** (branche `main`) en saisissant la version `X.Y.Z`. Il aligne `package.json` et `Cargo.toml` sur cette version, compile et signe l’installeur NSIS, génère `latest.json` et `SHA256SUMS` signés, puis crée le tag `vX.Y.Z` et la Release GitHub.

Le déclenchement par `push` de tag (`v*`) reste accepté, mais il est **plus lent** : les caches GitHub Actions sont cloisonnés par référence, donc un run déclenché par un tag ne réutilise pas le cache du run précédent et recompile toutes les dépendances. Les runs lancés sur `main` partagent le même cache (rust-cache, exclusions Microsoft Defender, toolchain NSIS mis en cache), ce qui ramène la durée d’une release de ~20 min à ~6-9 min après le premier run. Les tests (`npm test`, `cargo test` en profil dev) tournent dans un job parallèle, et la publication attend la réussite des tests **et** du build.

Le profil `release` est réglé pour la vitesse de compilation (`codegen-units = 16`, `lto = "thin"`, `strip = true`) et la lib est déclarée en `rlib` seule : `staticlib`/`cdylib` ne servent qu’aux cibles mobiles, que le projet ne vise pas.

## Configuration CurseForge

XalLauncher prend en charge le catalogue CurseForge pour les mods, resource packs, shaders et modpacks. Les **Releases officielles intègrent une clé CurseForge dédiée** au moment du build, via le secret GitHub Actions `XAL_CURSEFORGE_API_KEY` : les joueurs n’ont donc **rien à configurer** et aucune clé n’est affichée dans l’interface.

Pour un self-build ou une version de développement sans clé intégrée, deux solutions :

1. Définir `XAL_CURSEFORGE_API_KEY` dans le terminal avant `npm run tauri build` ;
2. ou ouvrir `Paramètres > CurseForge`, coller une clé personnelle (disponible sur `https://console.curseforge.com/?#/api-keys`) et cliquer sur **Enregistrer la clé**. Elle est alors conservée dans le **Coffre d’identification Windows**, jamais renvoyée à l’interface et jamais écrite dans `settings.json`.

La clé intégrée est compilée dans le binaire : elle est invisible dans l’interface, mais un utilisateur avancé peut techniquement l’extraire. Il faut donc une clé dédiée à XalLauncher, surveiller le quota et pouvoir la remplacer sans modifier le code. Les conditions de CurseForge imposent une clé non transférable : vérifiez auprès de CurseForge/Overwolf que votre clé est autorisée pour une distribution publique. Le modèle « clé du projet intégrée aux builds officiels, override possible pour les self-builds » est celui utilisé par plusieurs launchers open source.

Les réponses de l’API ne sont pas mises en cache de façon persistante : les métadonnées minimales des contenus installés (fournisseur, projet, version, icône) sont conservées dans `instances/<id>/metadata/`, hors du dossier de jeu. Les empreintes CurseForge (MurmurHash2) et SHA-1 servent uniquement à reconnaître un contenu déjà installé, y compris depuis l’autre plateforme.

## Configuration Discord

Le Rich Presence est activé par défaut et se désactive dans `Paramètres > Discord`. Il utilise l’IPC local de Discord (named pipe `discord-ipc-0` à `discord-ipc-9`) : aucune connexion réseau, aucun jeton, aucune donnée de compte n’est transmise. La session est ouverte **dès le démarrage du launcher** et conservée tant que l’option reste active ; l’activité est renvoyée toutes les 4,1 secondes pendant une partie et la connexion est rétablie automatiquement après un redémarrage de Discord (reconnexion progressive, Discord n’acceptant que deux connexions IPC par minute).

1. Créez une application sur `https://discord.com/developers/applications`.
2. Copiez son **Application ID** (identifiant public, ce n’est pas un secret).
3. Téléversez l’illustration de la carte : `Rich Presence > Art Assets > Add Image`, avec la clé **`logo`** (`design/xallauncher-portal-1024.png`, 1024 × 1024). Sans cette clé, la carte reste sans image.
4. Pour les Releases, créez la **variable** de dépôt `XAL_DISCORD_CLIENT_ID` dans `Settings > Secrets and variables > Actions > Variables` : le workflow de Release l’intègre au build.
5. Pour un build local : `$env:XAL_DISCORD_CLIENT_ID = "ton-application-id"` puis `npm.cmd run tauri build`.

Sans identifiant intégré, la commande `discord_available` renvoie `false` et les options Discord restent désactivées avec leur raison affichée.

### Priorité face aux autres applications (Medal, CurseForge…)

Discord n’affiche qu’**une seule** activité « Jouer à… » à la fois et arbitre lui-même entre les sources :

1. **Minecraft est reconnu comme jeu officiel** lorsque le processus est `javaw.exe` et que sa ligne de commande contient `net.minecraft.client.main.Main` (règle de détection de Discord, non documentée). XalLauncher applique cette règle par défaut : lancement avec `javaw.exe` et propriété JVM inerte `-DXalDiscord=net.minecraft.client.main.Main` ajoutée aux loaders (Fabric, Quilt, Forge, NeoForge) directement sur la ligne de commande — même quand les arguments passent par `@jvm-args.txt`. La carte du launcher, envoyée avec le pid du jeu, est alors rattachée au jeu officiel et passe devant les activités d’applications tierces. Option : `Paramètres → Discord → Faire reconnaître Minecraft par Discord`.
2. **Un jeu enregistré dans `Discord → Jeux enregistrés`** ou une application connectée avant le launcher peut néanmoins garder le créneau : Medal démarre avec Windows et se connecte à Discord avant l’ouverture de XalLauncher. L’option `Garder la connexion Discord ouverte` ouvre la session dès le démarrage du launcher et la conserve, mais ne peut pas reprendre un créneau déjà pris.
3. Medal documente le réglage `Medal → Paramètres → Confidentialité et sécurité → Promouvoir mon profil Medal avec Rich Presence` ; CurseForge expose `Paramètres → Confidentialité → Discord Rich Presence` ; Modrinth App expose `Paramètres → Confidentialité → Discord RPC`.

Le launcher envoie son activité au maximum de la cadence autorisée (≈5 mises à jour par 20 secondes) avec le pid du jeu, et `Paramètres → Discord` affiche un diagnostic : état de la connexion, pid utilisé (jeu ou launcher), reconnaissance du jeu par Discord, dernière erreur renvoyée par Discord et applications concurrentes détectées localement (`tasklist`). Le bouton **Ouvrir Jeux enregistrés** amène directement à la page Discord concernée via la commande RPC `DEEP_LINK` (`rpc.local`, sans authentification) ; si Discord ne répond pas, le chemin est indiqué à l’écran.

La détection Discord de Minecraft est une règle interne de Discord susceptible d’évoluer : si la carte reste absente alors que Medal tourne, il faut décocher Medal dans `Discord → Jeux enregistrés` ou désactiver son Rich Presence. XalLauncher ne modifie jamais les réglages de Discord ni ceux des applications tierces.

## Dépannage de la connexion Microsoft

### « Ce compte Microsoft n’a pas de profil Xbox » (code 2148916233)

Cette erreur vient de Xbox (XSTS), pas de XalLauncher : le compte Microsoft choisi n’a jamais créé de profil Xbox (gamertag), ce qui est fréquent avec un deuxième compte. Le jeton Minecraft ne peut pas être obtenu sans ce profil, quel que soit le launcher.

1. Utiliser la **fenêtre Microsoft intégrée** (mode par défaut) : le parcours Xbox Live du launcher officiel affiche l’étape de création du gamertag directement dans la fenêtre, puis la connexion aboutit.
2. Ou créer le profil une fois pour toutes : ouvrir `https://www.xbox.com` (ou `https://start.ui.xboxlive.com/CreateAccount`, l’adresse que Microsoft renvoie dans l’erreur) en **navigation privée**, se connecter avec ce compte, choisir un gamertag, puis réessayer dans XalLauncher.

Si le message suivant est « Ce compte Microsoft ne possède pas Minecraft: Java Edition », c’est que le compte n’a pas de licence Java Edition (le profil Xbox, lui, existe désormais).

### Le navigateur réutilise le mauvais compte (code d’appareil)

Microsoft peut ignorer le sélecteur de comptes et réutiliser la session déjà ouverte dans le navigateur. Trois solutions :

1. Cliquer sur **« Utiliser un autre compte Microsoft »** dans la fenêtre de connexion : la page Microsoft s’ouvre avec `prompt=select_account` et propose tous les comptes ainsi que « Utiliser un autre compte ».
2. Cliquer sur **« Navigation privée »** à côté du code d’appareil : le lien s’ouvre sans session Microsoft existante, ce qui force la saisie du bon email.
3. Se déconnecter au préalable sur `https://login.live.com/logout.srf`, puis relancer la connexion.

Si le message « Ce compte Microsoft ne possède pas Minecraft: Java Edition » apparaît, c’est que le compte sélectionné ne possède pas le jeu : utiliser le mode navigateur pour choisir l’email qui possède Minecraft.

### Erreur AADSTS50011 dans le navigateur

L’URI de redirection n’est pas reconnue par l’application Entra. Vérifier que **`http://localhost`** est bien enregistrée dans `Authentification > Applications mobiles et de bureau`, sans port ni chemin, et que la modification a été enregistrée. Attendre quelques minutes, puis réessayer. En attendant, le code d’appareil reste utilisable.

### Aucun email ni mot de passe dans le launcher

Microsoft ne permet pas la connexion par mot de passe direct pour les comptes personnels (ROPC interdit pour les comptes MSA, incompatible avec la double authentification et les passkeys). XalLauncher ne collecte donc jamais ces informations : toute la saisie se fait sur la page officielle Microsoft.

## Sécurité et jetons

- Les jetons de renouvellement Microsoft et de session Minecraft sont conservés dans le Coffre d’identification Windows, en plusieurs entrées (`<uuid>:meta`, `<uuid>:0`, `<uuid>:1`, …) afin de rester sous la limite de 2 560 octets du coffre. Ils ne sont ni enregistrés dans les JSON du launcher ni exposés par une commande Tauri au frontend.
- Les corps des réponses d’erreur Microsoft/Xbox/Minecraft ne sont pas renvoyés à l’interface, afin d’éviter toute fuite accidentelle de données sensibles.
- Les téléchargements exigent HTTPS. Les artefacts exécutables sans empreinte dans leur profil utilisent le checksum Maven SHA-256, avec SHA-1 uniquement comme repli de compatibilité. L’absence de checksum bloque leur utilisation.
- Les publications Modrinth sont vérifiées par SHA-512 en priorité. Les fichiers en cache associés à une empreinte sont revérifiés avant réutilisation.
- Les archives Horizon sont vérifiées par SHA-256, les fichiers du registre Horizon par SHA-256 et taille, avec une liste blanche d’hôtes de téléchargement. Les ressources préparées sont contrôlées par `horizon-prepare --check`.
- Le JDK Temurin 25 est vérifié par SHA-256 avant utilisation ; il est réservé à la préparation Horizon.
- La session Horizon est écrite sur l’entrée standard du processus puis fermée : le jeton Minecraft n’apparaît pas dans la ligne de commande.
- Chaque Release XalLauncher publie `SHA256SUMS` couvrant l’installeur et `latest.json`, avec `SHA256SUMS.sig` signé par la clé minisign Tauri. L’updater vérifie la signature du paquet avant toute installation.
- Les runtimes Java installés avant l’ajout des empreintes locales seront réinstallés une fois avant leur prochain lancement.
- La version (`package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`) est dérivée automatiquement du tag de release (`v1.2.5` → `1.2.5`) par le workflow GitHub Actions, qui **commite la mise à jour sur `main`** après un build réussi. Le dépôt reste ainsi synchronisé avec la dernière version publiée, sans bump manuel.

**Limite importante :** un mod ou modpack est du code Java arbitraire exécuté dans le processus Minecraft. Le jeton de session Minecraft doit être transmis au jeu et reste donc accessible à ce code, ainsi qu’aux processus locaux capables de lire la ligne de commande Java. Un checksum garantit l’intégrité par rapport aux métadonnées de la source, pas l’innocuité de l’auteur ni la protection contre une source amont compromise. N’installez que des contenus de confiance. Le refresh token Microsoft n’est jamais transmis à Minecraft.

## CI/CD et Releases

- `.github/workflows/ci.yml` exécute les contrôles frontend et Rust sur `main` et les pull requests, ainsi que `npm audit` et `cargo audit` installé depuis un binaire Windows précompilé et vérifié.
- `.github/workflows/release.yml` compile et signe Windows sur un tag `v*`, aligne automatiquement `package.json` et `src-tauri/Cargo.toml` sur la version du tag (elle-même lue par `tauri.conf.json` via `"version": "../package.json"`), réutilise les artefacts release des tests Rust, puis publie l’installeur signé, sa signature, `latest.json`, `SHA256SUMS` et `SHA256SUMS.sig`.
- `SHA256SUMS` couvre l’installeur renommé et `latest.json` ; il est signé avec la même clé minisign Tauri que l’updater. Une Release échoue si le manifeste ou sa signature est absent.
- Le profil release utilise un LTO `thin` et 4 unités de génération de code pour réduire la durée des builds.
- Les actions GitHub sont épinglées par SHA de commit pour limiter les risques de supply-chain.
- Le job de publication utilise l’environnement GitHub `release`. Configure dans les paramètres du dépôt des approbateurs obligatoires et une restriction aux tags protégés avant de publier.

Secrets GitHub requis :

- `TAURI_SIGNING_PRIVATE_KEY`
- `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`

Sur la machine de développement initiale, ces valeurs sont conservées hors du dépôt dans `%APPDATA%\XalLauncher\updater`. Sauvegardez-les : leur perte empêche de publier des mises à jour compatibles avec les installations existantes.

```powershell
git tag v1.0.3
git push origin v1.0.3
```

Le tag est la source de vérité : le workflow réécrit `package.json` (et son verrou), `src-tauri/Cargo.toml` et donc la version lue par Tauri avant de compiler. Il vérifie ensuite que l’installeur produit s’appelle exactement `XalLauncher_<version>_x64-setup.exe` et que sa signature porte `version:<version>`, sinon la Release échoue au lieu de publier un binaire mal versionné. Une Release doit rester **publique, publiée et non marquée pre-release** : l’updater ne s’authentifie pas et `/releases/latest/download/latest.json` renvoie 404 sur un dépôt privé, ce qui produit l’erreur « Could not fetch a valid release JSON from the remote ». La première Release doit être publiée avant que la recherche de mise à jour puisse trouver un package.

## Structure

- `src/` : interface React, pages, composants, état et tests.
- `src/i18n/` : dictionnaires FR/EN typés (`fr.ts`, `en.ts`), moteur de traduction hors composant (`translate.ts`) et provider React (`index.tsx`).
- `src/lib/gcAdvice.ts` : règle d’affichage du conseil GC (confiance, preset courant, mise à niveau Java) et report « Plus tard ».
- `src/lib/instanceInput.ts` : conversion `Instance` → `InstanceInput` partagée par les modules, le conseil GC et l’état global.
- `src-tauri/src/auth.rs` : Microsoft, Xbox, Minecraft et capes.
- `src-tauri/src/launch.rs` : préparation et processus Minecraft.
- `src-tauri/src/horizon.rs` : builds Nightly, préparation, JDK 25 et lancement natif Horizon.
- `src-tauri/src/horizon_servers.rs` : masquage du SMP officiel Horizon (`horizon_official_server.txt`) et nettoyage ciblé de `servers.dat` avec sauvegarde.
- `src-tauri/src/loaders.rs` : Fabric, Quilt, Forge et NeoForge.
- `src-tauri/src/providers/` : intégration Modrinth, catalogue CurseForge et registre Horizon (mods `.hmod`, paquets natifs `.hmod`, shaders `.hshader`, modpacks `.hpack`), avec détection croisée par empreintes (`cross.rs`, `fingerprint.rs`).
- `src-tauri/src/providers/curseforge/pack.rs` : import des modpacks CurseForge (`.zip` et catalogue) et overrides.
- `src-tauri/src/secrets.rs` : clé API CurseForge dans le Coffre d’identification Windows.
- `src-tauri/src/content.rs` : contenu local.
- `src-tauri/src/content_meta.rs` : métadonnées des contenus installés, stockées hors du dossier de jeu et migrées depuis les anciens sidecars.
- `src-tauri/src/modpacks.rs` : archives `.mrpack`.
- `src-tauri/src/backup.rs` : sauvegardes des mondes.
- `src-tauri/src/servers.rs` : protocole Server List Ping.
- `src-tauri/src/storage.rs` : dossier de données, configuration et migration.
- `src-tauri/src/modules.rs` : module Performance (mode **automatique par défaut** — `resolve_performance` / `performance_resolution` détecte matériel et réglages, `resolve_auto` + `auto_gc_context` pour le GC avec paliers ZGC générationnel / Shenandoah / G1, `gc_resolution`, presets manuels, arguments JVM, priorité/EcoQoS, affinité P-cores avec détection des CPU hybrides, détection d’un collecteur personnalisé prioritaire).
- `src-tauri/src/perf_bundle.rs` : pack performance à partir de `perf-bundle.json` (profils, optionnels, expérimentaux, mods Modrinth **et CurseForge** via `provider`, jars locaux XalVulkan/XalOptimizer **téléchargés depuis GitHub Releases** avec vérification SHA-256, extraction zip de repli et cache `local-mods/<version>/`, détection installé/absent insensible aux séparateurs, exclusivité des optionnels en conflit (`conflicts`), déplacement des jars conflictuels vers `mods-disabled/`, détection des `breaks` inconditionnels entre mods installés, nettoyage des doublons de `mods-disabled/`, persistance de la sélection On/Off par instance via `set_perf_selection`, progression `download-progress` `operation = "perf"`), création d’une instance XalPackPerf (`create_perf_instance`, `perf_bundle_catalog`) et conversion d’une instance existante (`convert_instance_to_perf`, exclusion des mods incompatibles Vulkan via `graphics::partition_mods` sans jamais écarter les mods du pack) ; `finalize_pack` remet l’instance dans un état jouable après installation/conversion (versions épinglées réinstallées, doublons écartés, Fabric Loader et Java relevés via `min_loader`, `min_java` et les `depends` des `fabric.mod.json`), `check_requirements` sert de garde-fou au lancement et `pinned_mods` alimente les mises à jour (`pinnedByPack`).
- `src-tauri/src/github.rs` : lecture des releases publiques GitHub (`/repos/{repo}/releases`), validation du nom de dépôt, téléchargement d’un asset texte et lecture des empreintes `SHA256SUMS`.
- `perf-bundle.json` : manifeste du pack performance 1.21.11 (profils `vulkan` et `vulkan-shaders`, `min_loader: "0.20.1"`, mods Modrinth avec `mod_id` fabric, `min_java` sur les entrées qui l’exigent (C2ME = 25), ModernFix en `provider: "curseforge"`, jars locaux avec leur dépôt `repo`, conflits `conflicts` entre optionnels, exclusions).
- `src-tauri/src/gc_scan.rs` : analyse du journal GC en direct pour tous les collecteurs (`-Xlog:gc` / Java 8), agrégation pauses/heap, historique comparatif des sessions et recommandation de preset consciente du GC courant (ZGC générationnel sur gros PC, Shenandoah/Shenandoah générationnel sur machines modestes quand la JVM l’embarque, G1 sinon).
- `src-tauri/src/branding.rs` : écriture du resource pack XalLauncher à partir du panorama pré-calculé (`pack.mcmeta` adapté au format de la version, `min_format`/`max_format` à partir de 1.21.9).
- `src-tauri/examples/bake_branding.rs` : rendu hors-ligne du panorama (volume 256³, raymarching, poussière, bloom, dithering) vers `src-tauri/assets/branding/`.
- `src-tauri/src/graphics.rs` : choix du moteur graphique par instance (Vulkan/OpenGL selon la version de Minecraft et les mods installés, écriture de `preferredGraphicsBackend` dans `options.txt`, avertissements pré-lancement).
- `src-tauri/src/options.rs` : lecture/écriture sûre d’`options.txt`.
- `src-tauri/src/crash.rs` : diagnostic des plantages (rapport de crash de la session courante uniquement, causes Fabric `Incompatible mods found`/`Mod resolution failed`/`breaks`, arrêt pendant le démarrage, pile native LWJGL saturée `lwjgl_stack` distincte du manque de tas `memory`).
- `src-tauri/src/discord.rs` : Rich Presence Discord (IPC named pipe, battement toutes les 4 s, reconnexion automatique, pid du jeu, adresse du serveur détectée dans le journal du jeu) ; `src-tauri/src/discord_conflicts.rs` : détection locale des applications concurrentes ; `launch.rs` / `java.rs` : lancement avec `javaw.exe` et propriété JVM inerte pour la détection officielle de Minecraft par Discord.
- `src-tauri/src/verify.rs` : vérification et réparation de l’installation (client, bibliothèques, assets, jars de mods illisibles).
- `src-tauri/src/hardware.rs` : détection matérielle (registre Windows, RAM totale, cœurs logiques) et mémoire conseillée.
- `src-tauri/src/updates.rs` : mises à jour des contenus installés (sélection depuis `metadata/`, dernière version compatible Modrinth/CurseForge, application groupée ; les mods épinglés par le pack performance sont signalés `pinnedByPack` au lieu d'être mis à jour).
- `src-tauri/src/skins.rs` : envoi et réinitialisation du skin officiel (validation PNG, multipart Mojang, rafraîchissement du profil).

## Limites actuelles

- Windows x64 uniquement ; macOS et Linux ne sont pas encore pris en charge.
- Les très anciennes versions de Forge peuvent nécessiter des procédures spécifiques non couvertes.
- CurseForge est activé dans les Releases officielles par une clé intégrée au build. Les self-builds sans secret doivent fournir une clé dans les paramètres ou via `XAL_CURSEFORGE_API_KEY`. La clé est extractible du binaire et son quota est partagé par tous les utilisateurs ; utilisez une clé dédiée et prévoyez sa rotation.
- L’utilisation d’une clé intégrée pour une distribution publique doit être confirmée avec CurseForge/Overwolf ; XalLauncher ne peut pas garantir l’autorisation contractuelle de ce modèle.
- Les mods dont l’auteur interdit la distribution via l’API CurseForge (`allowModDistribution = false`) ne peuvent pas être téléchargés chez CurseForge : XalLauncher récupère automatiquement **le fichier binaire identique publié sur Modrinth** (empreinte SHA‑1 commune) quand il existe, ce qui couvre la majorité des cas. Ceux qui ne sont publiés **que** sur CurseForge restent introuvables : le pré-vol du modpack les liste avant tout téléchargement, l’installation peut se poursuivre sans eux (**Installer sans les N mods restants**) et le récapitulatif final rappelle lesquels ajouter à la main (`Mods > Importer`). Aucun contournement technique n’est proposé (pas de scraping des liens de curseforge.com, pas de réutilisation d’une clé tierce, ce qui violerait les conditions d’utilisation) ; les seules voies autorisées sont : télécharger l’archive ou le mod sur le site officiel puis l’importer localement (`Instances > Importer`, `Mods > Importer`), ou installer le mod depuis Modrinth s’il y est aussi publié.
- La recherche et les dépendances CurseForge ne sont pas mises à jour automatiquement ; les empreintes servent à identifier les contenus déjà installés et à éviter les doublons inter-plateformes. La détection vers CurseForge nécessite la clé API CurseForge. Si un auteur publie des fichiers binairement différents sur Modrinth et CurseForge, la correspondance par empreinte peut échouer. Aucun monde CurseForge n’est géré ; seules les analyses de modpacks (manifestes) sont mises en cache.
- Le canal de mise à jour lit `latest.json` sans authentification : le dépôt (ou l’hébergement du manifeste) doit être public, sinon la vérification échoue.
- Essential n’a pas d’intégration dédiée ; il reste installable comme un mod Modrinth ordinaire.
- Le changement de skin est limité au skin officiel du compte : PNG de 64 × 64 ou 64 × 32 pixels, 64 Ko maximum, modèle classique ou fin. Les capes personnalisées et les cosmétiques Essential ne sont pas modifiés. Mojang peut mettre plusieurs minutes à propager la nouvelle texture dans les clients et sur le CDN.
- Les images de couverture d’instance (personnalisées ou récupérées depuis Modrinth) restent locales et ne sont pas incluses dans les exports `.mrpack`.
- Le module Performance n’installe aucun mod : il agit uniquement sur la JVM, `options.txt` et le processus Windows. Les presets ZGC/Shenandoah privilégient les pauses courtes au débit : sur un client très moddé, G1 peut rester plus rapide en FPS moyens. Shenandoah exige un runtime OpenJDK qui l’embarque (Temurin : oui ; Oracle JDK : non). L’analyse GC ne s’applique qu’aux instances Java (pas à Horizon) : elle tourne pour tous les collecteurs, conserve les 12 dernières sessions pour la comparaison, ne peut pas changer de collecteur en cours de partie et n’applique une recommandation qu’après un clic, au lancement suivant. Le conseil n’apparaît qu’après 5 collectes et une confiance moyenne ou élevée, et un report « Plus tard » le masque 7 jours. Le passage à une version de Java supérieure est enregistré immédiatement, mais le runtime Temurin n’est téléchargé et vérifié qu’au lancement suivant (aucun pré-téléchargement depuis le conseil).
- Le choix manuel d’une version Java récente (21 ou 25) n’est pas garanti avec les anciennes versions de Minecraft ou les anciens installateurs Forge ; le mode **Automatique** reste recommandé.
- Le Branding est un resource pack (menu, splashs, icône, titre) ; l’écran de chargement et l’icône de fenêtre 100 % personnalisés nécessiteraient un mod compagnon, non inclus.
- Le panorama de branding pèse environ 26 Mo de PNG embarqués (~4 à 5 Mo par face), et chaque instance reçoit sa propre copie du pack. Modifier le panorama impose de relancer `bake_branding` puis de reconstruire l’application.
- La traduction anglaise couvre l’interface, les pages métier et les formulaires principaux. Les composants secondaires (explorateur de contenus et de modpacks, sauvegardes, dialogues d’import/export, filtres avancés) restent en français, ainsi que les messages d’erreur du backend sans code (opérations réseau, fichiers, modloader). Les erreurs courantes (instance introuvable, jeu en cours, skin invalide, fournisseur inconnu) sont traduites via leur code. Les identifiants internes de commande Tauri et les journaux ne sont jamais traduits.
- La vérification couvre la couche vanilla (client, bibliothèques Mojang, assets) : les fichiers propres au modloader et les mods ne sont pas retéléchargés par la réparation. Un jar de mod illisible est signalé et doit être réinstallé depuis sa fiche. Les objets d’assets sont contrôlés par existence, pas par empreinte (des milliers de fichiers).
- La mise à jour des contenus est manuelle (bouton **Mises à jour**) et analyse au plus 48 projets par instance. Les modpacks ne sont pas mis à jour en place, et les fichiers importés sans métadonnées (glisser-déposer, import local) ne sont pas suivis.
- Le Rich Presence n’est disponible que si le build contient `XAL_DISCORD_CLIENT_ID` ; sans cet identifiant public, l’option reste désactivée dans les paramètres, mais la détection de Minecraft par Discord (`javaw.exe` + `-DXalDiscord=…`) reste pilotée par `Faire reconnaître Minecraft par Discord` tant que l’option générale Discord est activée. Discord doit être lancé pour qu’une présence apparaisse ; la session IPC est ouverte dès le démarrage du launcher, l’activité est renvoyée toutes les 4,1 secondes pendant une partie et la connexion se rétablit seule après un redémarrage de Discord. La détection de Minecraft (`win32:>javaw.exe` et `net.minecraft.client.main.Main` dans la ligne de commande) est une règle interne non documentée de Discord et peut changer ; une application comme Medal, lancée avec Windows et déjà connectée à Discord, peut conserver la carte tant que son Rich Presence n’est pas désactivé. `Paramètres → Discord` détecte ces applications et affiche le diagnostic correspondant ; aucune modification des réglages de Discord ou des applications tierces n’est effectuée automatiquement.
- Les tests de connexion, de possession du jeu et de lancement authentifié exigent un compte Microsoft réel ; ils ne sont pas simulés en CI.
- **Horizon** ne prend en charge que Minecraft Java Edition 26.3. Les mods Java Fabric/Forge/NeoForge/Quilt sont incompatibles ; le marché Horizon ne les propose pas.
- Les **mods natifs Horizon** (`native-mod`) sont installés en paquets source `.hmod` dans `horizon-native-mods/<id>.hmod` et activés dans `horizon-mods.txt`, mais XalLauncher **ne compile pas** ces mods : ils restent inactifs tant qu’un build natif Horizon n’a pas été produit par le launcher officiel. Les versions marquées `broken_on` sont masquées de l’explorateur ; celles incluses par un modpack sont installées avec l’avertissement « build requis ». Le manifeste `horizon-mod.toml` est validé (id, version, API 0.2, `native.game`, pins `horizon`/`mixins`). Les anciens `.hnmod` et dossiers extraits restent listés comme « ancien format — incompatible » : ils ne se chargent plus avec Horizon actuel, ne sont pas supprimés automatiquement et peuvent être remplacés ou supprimés depuis l’onglet Mods natifs.
- Les **modpacks Horizon** (`.hpack`) sont importés dans une nouvelle instance Horizon : le manifeste `horizon-modpack.toml` est validé, chaque mod est téléchargé et vérifié depuis le registre, les overrides autorisés sont copiés. Les mods natifs du pack sont installés en `.hmod` mais nécessiteront un build natif pour se charger ; les anciens packs qui référencent des projets archivés (comme `Atomic Industry`) ne sont plus proposés par le registre live.
- Le tag `nightly` est mobile et les tags datés sont supprimés après quelques jours ; XalLauncher met en cache chaque build par empreinte SHA-256. La première préparation prend plusieurs minutes et télécharge aussi un JDK 25.
- L’onglet **Modules** (Performance, Branding et sauvegarde automatique) est masqué pour Horizon : le client est natif et ces réglages reposent sur la JVM, `options.txt` ou le pipeline Java. Les sauvegardes manuelles des mondes restent disponibles.
- La signature minisign des projets du registre Horizon et la signature Authenticode de l’exécutable Windows ne sont pas encore vérifiées. L’updater Tauri et le manifeste `SHA256SUMS` des Releases sont signés par minisign.
- Les imports manuels de `.hmod` peuvent nécessiter une activation dans `Options > Mods` si l’identifiant interne du mod diffère du nom de fichier.

## Mentions

XalLauncher n’est pas affilié à Mojang, Microsoft, Modrinth, CurseForge ou Horizon. Minecraft est une marque de Mojang Synergies AB. CurseForge et Overwolf sont des marques de leurs propriétaires respectifs ; les données et téléchargements CurseForge sont fournis par son API et soumis à ses conditions d’utilisation. Horizon est un projet open source non officiel ; ses binaires sont téléchargés depuis ses Releases GitHub et restent soumis à leurs licences (LGPL-3.0 pour le projet Horizon, licences propres à ses dépendances). Les contenus restent soumis aux licences de leurs auteurs et plateformes.
