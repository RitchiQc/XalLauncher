# Politique de confidentialité — XalLauncher

**Version 1.0 — 15 décembre 2026**

- **Éditeur :** Xaltar Studio (« Xaltar Studio », « nous »)
- **Logiciel :** XalLauncher, launcher pour Minecraft: Java Edition (Windows 10/11 x64)
- **Dépôt :** https://github.com/RitchiQc/XalLauncher

## 1. En bref

- **Aucune télémétrie**, aucun compte Xaltar Studio, aucune publicité, aucune revente de données.
- **Aucun serveur Xaltar Studio ne reçoit vos données** : le Logiciel fonctionne localement et dialogue directement avec les services nécessaires (Microsoft, Mojang, Modrinth, CurseForge, GitHub, etc.).
- Vos données (comptes, instances, journaux, caches, sauvegardes) restent **sur votre ordinateur**, dans un dossier que vous pouvez déplacer ou supprimer.
- Les jetons de session sont conservés dans le **Coffre d’identification Windows**, jamais dans les fichiers de configuration.

## 2. Responsable du traitement

Xaltar Studio, éditeur du Logiciel. Contact : https://github.com/RitchiQc/XalLauncher/issues

## 3. Données traitées localement

| Donnée | Emplacement | Finalité |
|---|---|---|
| Identifiant de compte Minecraft (UUID), pseudo, URL de skin, capes, date d’expiration de session | `accounts.json` (dossier de données) | Afficher les comptes et choisir le compte actif |
| Jetons Microsoft et Minecraft | Coffre d’identification Windows, entrées `<uuid>:meta`, `<uuid>:0`, `<uuid>:1`, … | Renouveler la session et lancer le jeu sans redemander la connexion |
| Paramètres (langue, thème, mémoire, options Discord, etc.) | `settings.json` | Mémoriser vos préférences |
| Instances (nom, version, loader, options Java, mémoire, résolution, serveur, icône/couverture) | `instances.json` et `instances/<id>/` | Gérer et lancer vos instances |
| Serveurs enregistrés | `servers.json` | Liste de serveurs du launcher |
| Sauvegardes | `backups.json` et `backups/` | Sauvegarder et restaurer vos mondes |
| Clé API CurseForge personnelle (facultative) | Coffre d’identification Windows | Accéder au catalogue CurseForge avec votre propre quota |
| Journaux du launcher et sortie du jeu | `logs/` | Diagnostic local ; ils peuvent contenir votre pseudo, des chemins de fichiers ou l’adresse d’un serveur |
| Caches (métadonnées, fichiers téléchargés, analyses de modpacks, empreintes) | `cache/` | Éviter de retélécharger et accélérer l’interface |
| Bibliothèques, assets, runtimes Java | `libraries/`, `assets/`, `runtimes/` | Faire tourner Minecraft |
| Captures d’écran et images de couverture | Dossier de l’instance | Affichage local |
| Préférences d’interface (compte actif, instance active, tri et filtres, version ignorée, conseil GC masqué) | Stockage local de la WebView (`localStorage`) | Conserver l’état de l’interface |
| Informations matérielles (processeur, GPU, RAM, cœurs, version de Windows) | Lues à la demande, **non enregistrées** | Afficher `Paramètres > Système` et proposer une mémoire adaptée |
| Diagnostics de plantage | Analysés localement à partir des journaux | Afficher une explication ; **aucun envoi automatique** |
| Chemin du dossier de données | `%APPDATA%\Xaltar\XalLauncher\config\storage.json` | Retrouver vos données au démarrage |

Vous pouvez supprimer ces données à tout moment en supprimant le dossier de données choisi dans `Paramètres > Stockage` (l’ancien dossier est conservé lors d’un déplacement et doit être supprimé manuellement si vous le souhaitez).

## 4. Données transmises à des tiers

Le Logiciel contacte directement les services suivants, uniquement pour les fonctions que vous utilisez. Chaque service reçoit au minimum votre adresse IP et les en-têtes HTTP standard.

| Destinataire | Données | Finalité |
|---|---|---|
| Microsoft (`login.microsoftonline.com`, `login.live.com`) | Requêtes d’authentification ; la saisie du compte se fait **exclusivement sur les pages Microsoft**, dans le navigateur ou dans une fenêtre dédiée du Logiciel qui n’injecte aucun script (le Logiciel ne voit jamais votre mot de passe) | Connexion |
| Xbox Live (`user.auth.xboxlive.com`, `xsts.auth.xboxlive.com`) | Jeton Microsoft | Authentification Xbox |
| Minecraft Services (`api.minecraftservices.com`, `textures.minecraft.net`) | Jeton Minecraft, UUID, skin | Profil, possession du jeu, skin et capes |
| Mojang (`launchermeta.mojang.com`, `piston-meta.mojang.com`, `libraries.minecraft.net`, `resources.download.minecraft.net`) | Version demandée | Manifestes et fichiers de jeu |
| Fabric, Quilt, Forge, NeoForge (métadonnées et dépôts Maven officiels) | Version demandée | Installation du modloader |
| Eclipse Adoptium (`api.adoptium.net`) | Version de Java demandée | Téléchargement du runtime Temurin |
| Modrinth (`api.modrinth.com`, `cdn.modrinth.com`) | Recherche, projet et version demandés | Catalogue et téléchargements |
| CurseForge (`api.curseforge.com`, `www.curseforge.com`) | Recherche, projet et version demandés ; clé API (intégrée au build ou la vôtre) | Catalogue et téléchargements |
| Horizon (`dl.playhorizon.dev`) | Version et fichiers demandés | Registre et builds Horizon |
| GitHub (`github.com`) | Version installée (requête du manifeste de mise à jour) | Vérification et téléchargement des mises à jour signées |
| `mc-heads.net` puis `crafatar.com` | **UUID Minecraft dans l’URL** | Avatar de repli si la texture officielle est indisponible |
| Discord (IPC local, `discord-ipc-0` à `discord-ipc-9`) | Nom de l’application (« XalLauncher »), mention « En jeu », identifiant du processus local du jeu, horodatage de début ; adresse du serveur rejoint **uniquement si l’option est activée** ; **aucun jeton, aucune donnée de compte** | Rich Presence activé par défaut, désactivable à tout moment dans les paramètres ; la session IPC est maintenue **dès le démarrage du launcher** (et non seulement pendant une partie) pour garder le créneau d’activité Discord ; l’adresse du serveur est désactivée par défaut ; le jeu est lancé avec `javaw.exe` et une propriété JVM inerte (`-DXalDiscord=net.minecraft.client.main.Main`), purement locale, pour que Discord reconnaisse Minecraft comme jeu officiel (option `Faire reconnaître Minecraft par Discord`, activée par défaut) |
| Liste des processus locaux (`tasklist`, Windows) | **Noms d’exécutables**, lus localement pour repérer les applications connues de capture/overlay qui écrivent aussi une activité Discord (Medal, CurseForge, Overwolf…) | Diagnostic affiché dans `Paramètres > Discord` ; **aucune donnée n’est transmise ni conservée** |
| Serveur Minecraft que vous rejoignez | Votre identité de jeu | Jouer en multijoueur |

Nous ne contrôlons pas les politiques de confidentialité de ces tiers ; consultez-les (Microsoft, Mojang, Discord, Modrinth, CurseForge/Overwolf, GitHub, Adoptium). Si le Rich Presence est activé, votre statut est visible par les personnes autorisées par **vos** paramètres Discord.

## 5. Base légale et absence de profilage

Les traitements locaux servent à exécuter le service que vous demandez (lancement du jeu, gestion des instances, mises à jour). Le Rich Presence Discord est activé par défaut et se désactive à tout moment dans `Paramètres > Discord`. Aucun profilage publicitaire, aucune décision automatisée, aucune vente de données.

## 6. Durée de conservation

- Les données locales sont conservées jusqu’à ce que **vous** les supprimiez.
- Les jetons restent dans le Coffre Windows jusqu’à la déconnexion dans le Logiciel, leur expiration ou leur révocation côté Microsoft.
- Le cache et les journaux peuvent être supprimés sans casser le Logiciel (ils seront régénérés).
- La désinstallation du programme **ne supprime pas nécessairement** le dossier de données : supprimez-le manuellement pour effacer vos informations.

## 7. Vos droits et vos moyens d’action

- **Accès / portabilité** : vos données sont des fichiers locaux (`settings.json`, `instances.json`, `accounts.json`, etc.), directement consultables et copiables.
- **Suppression** : déconnectez le compte (supprime les jetons), supprimez les instances, la clé CurseForge, puis le dossier de données.
- **Rectification** : modifiez vos paramètres, vos instances ou votre compte dans le Logiciel ou sur le site Microsoft.
- **Opposition / retrait du consentement** : désactivez le Rich Presence Discord dans les paramètres.
- Aucune donnée n’étant collectée par Xaltar Studio, il n’existe pas de base de données à interroger de notre côté ; les demandes peuvent néanmoins être adressées via les issues GitHub.

## 8. Sécurité

- Jetons stockés dans le Coffre d’identification Windows, jamais dans les JSON du launcher ni exposés à l’interface.
- Téléchargements en HTTPS, vérifiés par SHA-1, SHA-256 ou SHA-512 selon les métadonnées disponibles ; mises à jour signées et vérifiées avant installation.
- Le jeton de session Minecraft doit être transmis au jeu : un mod ou un logiciel local capable de lire la ligne de commande Java peut donc y accéder. N’installez que des contenus de confiance.

## 9. Mineurs

Le Logiciel n’est pas destiné aux enfants en dessous de l’âge minimum requis par les conditions de Microsoft et de Minecraft. Les comptes utilisés doivent respecter ces conditions.

## 10. Cookies et traceurs

Aucun cookie publicitaire ni traceur. Le Logiciel n’affiche pas de publicité et n’intègre aucun outil d’analyse d’audience. Le stockage local de la WebView sert uniquement à mémoriser des préférences techniques.

## 11. Modification de cette politique

Cette politique peut évoluer. La version applicable est celle publiée à cette adresse, avec sa date de mise à jour. En cas de changement important, la date est actualisée et, le cas échéant, une note est ajoutée aux notes de version GitHub.

## 12. Contact

https://github.com/RitchiQc/XalLauncher/issues

---

## English summary

XalLauncher has no telemetry, no advertising and no Xaltar Studio account, and no Xaltar Studio server receives your data. Account details, instances, logs, caches and backups stay on your computer in a folder you can move or delete; session tokens are stored in the Windows Credential Manager, never in configuration files. The app contacts third parties only for the features you use: Microsoft/Xbox/Mojang (sign-in and game files), Fabric/Quilt/Forge/NeoForge, Adoptium, Modrinth, CurseForge, Horizon, GitHub (signed updates), mc-heads.net/crafatar.com (fallback avatar, Minecraft UUID in the URL) and, only if you enable it, Discord’s local IPC (app name, “In game” text, the local game process ID, start time and, only with the dedicated option, the joined server address; no token). Every service sees your IP address. Discord Rich Presence is on by default and can be disabled in Settings; its IPC session is kept open from launcher startup (not only while playing) so the launcher holds Discord’s single activity slot, and the local process list is read (executable names only) to flag competing capture/overlay apps, with nothing transmitted. Deleting the data folder removes your local information; uninstalling may leave it in place. Contact: GitHub issues. In case of discrepancy, the French version prevails.