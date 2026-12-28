# Politique de confidentialité de Hamsooni Zip

Cette politique s’applique à Hamsooni Zip.

Dernière modification : 2026-11-27. Cette politique est conservée dans le dépôt GitHub officiel sous `PRIVACY.md`. Les autres langues sont dans `docs/privacy/`.

## Résumé en une ligne

Hamsooni Zip ne collecte pas d’informations personnelles.

Elle n’envoie pas d’informations sur Internet.

La création et l’extraction d’archives se font uniquement sur ce PC.

## Collecte et transmission

Hamsooni Zip ne crée pas de comptes.

Elle ne collecte ni noms, ni adresses e-mail, ni localisation, ni identifiants publicitaires.

Elle n’envoie pas de journaux d’utilisation vers un serveur externe.

Elle ne se connecte pas pour rechercher des mises à jour.

Au 2026-11-27, cette application n’a aucune fonction qui envoie des requêtes sur Internet. Les messages sur les dossiers cloud examinent uniquement le chemin et les attributs du fichier. Ils n’utilisent pas le réseau.

## Fichiers qui restent uniquement sur ce PC

Les mots de passe ne sont pas enregistrés dans les paramètres.

Les réglages que vous choisissez restent uniquement sur ce PC.

Les emplacements par défaut sont :

Si vous placez un fichier `hamsooni-zip.portable` à côté de l’exe, les paramètres sont enregistrés à côté de l’exe sous le nom `hamsooni-zip.settings`.

- Paramètres : `%LOCALAPPDATA%\HamsooniZip\settings.txt`
- Liste des planifications : `schedules.txt` dans le même dossier
- Journal d’exécution : `schedule-log.txt` dans le même dossier
- Si le mot de passe des sauvegardes planifiées est activé : `sched-pw-<numéro>.bin` dans le même dossier (le mot de passe est verrouillé avec la protection des données Windows (DPAPI), de sorte que seul cet utilisateur Windows sur ce PC peut le déverrouiller. Il est supprimé lorsque la planification est supprimée ou que le mot de passe est désactivé)
- Si le verrouillage des paramètres est activé : `settings-lock.txt` dans le même dossier (un hachage et un sel uniquement, pas le mot de passe lui-même) et `settings-lock.fail`
- Dossier temporaire : `%LOCALAPPDATA%\HamsooniZip\tmp` (nettoyé à la fin d’une tâche ou au démarrage suivant)
- Journaux d’arrêt inattendu : `%LOCALAPPDATA%\HamsooniZip\crash` (non créés en usage normal ; 5 fichiers au plus)

Si vous activez la compression planifiée, une tâche utilisateur est enregistrée dans le Planificateur de tâches Windows. La suppression de la planification ou la désinstallation de l’application est conçue pour supprimer aussi cette tâche.

Si vous utilisez les sauvegardes planifiées, un fichier texte de suivi (`_햄순이zip 백업 기록.txt`) est inclus par défaut dans le fichier de sauvegarde. Ce suivi peut contenir l'heure de la sauvegarde, le nom de la planification, les noms de fichiers sous forme de chemins relatifs au dossier sauvegardé et le résultat pour chacun ; il ne contient ni votre nom d'utilisateur ni le nom du PC. Le suivi est enregistré uniquement sur votre appareil ou à l'emplacement que vous avez choisi, et l'éditeur ne le reçoit ni ne le collecte. Le journal des planifications de ce PC (`schedule-log.txt`) ne garde que des nombres et des résultats, sans noms de fichiers. Vous pouvez désactiver cette fonction pour chaque planification.

Si vous utilisez la réparation ZIP, un dossier `Hamsooni Zip recovered` peut apparaître dans Documents uniquement lorsqu’il existe des fichiers réparés. Ce dossier peut rester après la désinstallation.

Les archives que vous créez ou extrayez se trouvent aux emplacements que vous avez choisis. L’application ne les envoie pas à l’extérieur.

Le fichier de paramètres contient des valeurs comme le thème, la langue, le mode (Simple, Normal, Détaillé) et les choix d’affichage. Si vous avez ajouté des dossiers d’enregistrement favoris, ces chemins sont aussi enregistrés. Le journal de planification peut conserver des résultats et des chemins. Ces fichiers restent uniquement sur ce PC.

## ZIP avec index et index planifié (facultatif)

Uniquement si vous choisissez un ZIP avec index, ou si vous activez l’ajout d’un index pour une sauvegarde planifiée, un fichier d’index (`AI_INDEX.json` et similaires) peut être inclus dans l’archive. L’index peut contenir les chemins relatifs dans l’archive, les tailles, les types et les notes que vous avez écrites, et selon les paramètres la date de modification et une partie d’une valeur de contrôle. L’index est enregistré uniquement dans l’archive que vous avez créée, et l’éditeur ne le reçoit ni ne le collecte. Si vous choisissez de rendre l’index public, l’index et les notes peuvent être lus même sans le mot de passe. Si vous téléversez l’archive ou l’index vers un service d’IA ou de cloud, ce contenu peut être transmis à ce service ; l’application ne le téléverse pas à votre place.

## Journaux d’arrêt inattendu

Un journal n’est écrit que lorsque le programme s’arrête de façon inattendue, ou lorsque vous choisissez d’enregistrer des informations de diagnostic.

Le journal contient des valeurs servant à trouver la cause, comme la version de l’application, un identifiant de commit, la version de Windows, la taille de la mémoire, le nom du processeur, le nombre de cœurs et le type de tâche.

Les chemins de fichiers sont masqués. Les mots de passe ne sont pas inclus.

L’application n’envoie pas ces journaux sur Internet. Ils restent sur ce PC, sauf si vous copiez le fichier vous-même.

## Analyse des logiciels malveillants (facultatif)

Uniquement lorsque vous activez cette fonction, le contenu d’une archive est présenté à l’interface antivirus déjà installée sur ce PC (Windows AMSI).

Les fichiers ne sont pas d’abord extraits sur le disque.

Hamsooni Zip n’envoie pas ce contenu sur Internet.

Ce que fait l’antivirus selon ses propres règles suit le guide de ce produit.

## Enfants

Cette application n’est pas destinée uniquement aux enfants.

Elle ne demande pas l’âge, ne crée pas de comptes enfants et ne collecte ni localisation ni contacts.

## Contact

Contact : e-mail wholog.kr@gmail.com

Nom de l’éditeur : Wholog

## Modifications

Si cette politique change, la date de ce document est mise à jour.

Il n’est pas prévu pour le moment d’ajouter des fonctions réseau. En cas de changement de ce type, cette politique sera d’abord mise à jour.
