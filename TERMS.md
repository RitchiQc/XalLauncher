# Conditions d’utilisation — XalLauncher

**Version 1.0 — 15 décembre 2026**

- **Éditeur :** Xaltar Studio (« Xaltar Studio », « nous »)
- **Logiciel :** XalLauncher, launcher pour Minecraft: Java Edition (Windows 10/11 x64)
- **Dépôt :** https://github.com/RitchiQc/XalLauncher

## 1. Objet

Les présentes conditions régissent l’installation et l’utilisation de XalLauncher (le « Logiciel »), distribué gratuitement. Elles ne concernent ni Minecraft: Java Edition, ni les services de Microsoft, Mojang, Discord, Modrinth, CurseForge ou Horizon, qui restent soumis à leurs propres conditions.

## 2. Acceptation

En téléchargeant, installant ou utilisant le Logiciel, vous acceptez les présentes conditions. Si vous ne les acceptez pas, n’installez pas le Logiciel et désinstallez-le s’il est déjà installé.

## 3. Conditions préalables

- Vous devez disposer d’un compte Microsoft et d’une licence légitime de **Minecraft: Java Edition**.
- Le Logiciel ne propose **aucun mode « crack »** et ne contourne aucune mesure de licence ou de vérification de possession du jeu.
- Vous devez respecter les conditions d’utilisation de Microsoft, Xbox Live, Mojang, Discord, Modrinth et CurseForge/Overwolf, ainsi que l’âge minimum qu’elles imposent.

## 4. Comptes et identifiants

- XalLauncher ne demande jamais votre adresse e-mail ni votre mot de passe : la connexion se déroule uniquement sur les pages officielles de Microsoft.
- Les jetons de session sont conservés **localement**, dans le Coffre d’identification Windows. Ils ne sont ni transmis à Xaltar Studio, ni écrits dans les fichiers de configuration du Logiciel.
- Vous êtes responsable de la sécurité de votre session Windows et de votre compte Microsoft. La déconnexion dans le Logiciel supprime les jetons stockés localement ; la révocation des accès se fait depuis votre compte Microsoft.

## 5. Données locales et communications réseau

- Le Logiciel n’embarque **aucune télémétrie**, aucun profilage publicitaire et aucun envoi de données personnelles à Xaltar Studio.
- Les données nécessaires au fonctionnement (paramètres, instances, mods, mondes, journaux, caches, sauvegardes, runtimes Java) sont stockées **localement**, dans un dossier configurable depuis les paramètres.
- Les communications réseau se limitent aux services nécessaires : Microsoft/Xbox Live/Mojang, Modrinth, CurseForge, Horizon, GitHub (vérification des mises à jour) et, si vous l’activez, l’IPC local de Discord.
- Le **Rich Presence Discord** est optionnel et activé par défaut. Il utilise uniquement l’IPC local de Discord (named pipe), n’établit aucune connexion réseau propre et ne transmet aucune donnée de compte. La session IPC est ouverte dès le démarrage du launcher (et non seulement pendant une partie) afin de conserver le créneau d’activité de Discord ; les options correspondantes se désactivent dans `Paramètres > Discord`. Le launcher démarre le jeu avec `javaw.exe` et ajoute une propriété JVM inerte (`-DXalDiscord=net.minecraft.client.main.Main`), locale et sans effet sur le jeu, afin que Discord reconnaisse Minecraft comme jeu officiel ; cette option se désactive dans `Paramètres > Discord`. Le launcher lit localement la liste des processus (noms d’exécutables) pour signaler une application concurrente (Medal, CurseForge, Overwolf…), sans transmettre ni conserver cette liste. L’adresse du serveur rejoint n’y figure que si vous activez l’option correspondante, désactivée par défaut.

## 6. Contenus tiers

- Les mods, resource packs, shaders et modpacks sont téléchargés depuis des plateformes tierces et restent soumis aux conditions et licences de leurs auteurs.
- Ces contenus sont du code arbitraire exécuté par Minecraft. Les empreintes vérifient l’intégrité du fichier par rapport à la source, **pas son innocuité**. N’installez que des contenus de confiance.
- Le Logiciel ne contourne pas les restrictions de distribution définies par les plateformes ou les auteurs, et ne redistribue pas leurs fichiers.

## 7. Clé API CurseForge intégrée

- Les versions officielles intègrent une clé API CurseForge destinée au fonctionnement normal du Logiciel.
- L’extraction de cette clé en vue d’un usage abusif, automatisé ou intensif, sa revente ou sa redistribution ne sont pas autorisées.
- Le quota associé est partagé entre les utilisateurs : un usage raisonnable est attendu. Xaltar Studio peut suspendre ou retirer cette fonctionnalité à tout moment.

## 8. Propriété intellectuelle et marques

- XalLauncher, son nom, son logo et son identité visuelle sont la propriété de Xaltar Studio (© 2026).
- Le code source publié sur GitHub l’est à titre informatif. En l’absence de fichier de licence explicite, aucun droit de redistribution, de publication de builds dérivés ou d’usage commercial n’est accordé au-delà des droits impératifs applicables (consultation et fork selon les conditions de GitHub).
- Minecraft, Mojang, Microsoft, Xbox, Discord, Modrinth, CurseForge, Overwolf, Eclipse Adoptium/Temurin et Tauri sont des marques de leurs propriétaires respectifs. Le Logiciel n’est ni affilié, ni approuvé, ni parrainé par eux.
- Il est interdit de diffuser un build modifié en utilisant le nom ou le logo XalLauncher d’une manière laissant croire qu’il s’agit de la version officielle.

## 9. Mises à jour

- Les mises à jour sont publiées via les Releases GitHub et vérifiées par signature avant installation. Aucune mise à jour ne s’installe sans votre confirmation, et vous pouvez ignorer une version.
- Le support des anciennes versions peut être interrompu ; il est recommandé d’utiliser la dernière version publiée.

## 10. Absence de garantie

Le Logiciel est fourni **« en l’état »**, sans garantie expresse ou implicite, y compris d’adéquation à un usage particulier, d’absence d’erreur ou de compatibilité avec un mod, une version de Minecraft ou un matériel donné. Sauvegardez régulièrement vos mondes et vos configurations : vous restez responsable de vos données.

## 11. Limitation de responsabilité

Dans les limites permises par la loi, Xaltar Studio ne peut être tenu responsable des dommages indirects ou consécutifs, des pertes de données, de la perte d’accès à un compte, des interruptions ou modifications des services tiers, ni des conséquences de l’installation de contenus tiers. Rien dans ces conditions n’exclut une responsabilité qui ne peut légalement l’être (dol, faute lourde, atteinte à la vie ou à la santé) ni les droits impératifs reconnus aux consommateurs.

## 12. Utilisation acceptable

Vous vous engagez à ne pas :

- contourner les mesures de licence ou de vérification du jeu ;
- distribuer des builds falsifiés ou modifiés sous le nom officiel ;
- extraire ou exploiter abusivement la clé API intégrée ;
- perturber les services tiers utilisés par le Logiciel ;
- porter atteinte aux autres utilisateurs ou à leur sécurité.

## 13. Modification des conditions

Ces conditions peuvent évoluer. La version applicable est celle publiée à cette adresse, avec sa date de mise à jour. Continuer à utiliser le Logiciel après une modification vaut acceptation de la nouvelle version.

## 14. Droit applicable et contact

Les présentes conditions sont régies par le droit applicable au lieu d’établissement de l’éditeur, sans priver les consommateurs des protections impératives prévues par la loi de leur pays de résidence.

Contact : https://github.com/RitchiQc/XalLauncher/issues

---

## English summary

XalLauncher is a free Minecraft: Java Edition launcher for Windows, published by Xaltar Studio. You must own a legitimate Minecraft: Java Edition licence; no piracy or licence bypass is supported. Credentials are entered only on official Microsoft pages, and session tokens are stored locally in the Windows Credential Manager — never sent to Xaltar Studio. The app has no telemetry; data stays in a local, configurable folder. Third-party mods and modpacks are governed by their authors’ terms and may execute arbitrary code. Discord Rich Presence is on by default, can be disabled in Settings, and uses only Discord’s local IPC; the joined server address is included only when its option is enabled. The software is provided “as is”, without warranty, and Xaltar Studio is not liable for indirect damages or data loss. Using the software means accepting these terms. In case of discrepancy, the French version prevails.