# Datenschutzrichtlinie von Hamsooni Zip

Diese Richtlinie gilt für Hamsooni Zip.

Zuletzt geändert: 2026-11-27. Diese Richtlinie liegt im offiziellen GitHub-Repository als `PRIVACY.md`. Andere Sprachen finden Sie unter `docs/privacy/`.

## Kurze Zusammenfassung

Hamsooni Zip erhebt keine personenbezogenen Daten.

Es sendet keine Informationen über das Internet.

Das Erstellen und Entpacken von Archiven findet nur auf diesem PC statt.

## Erhebung und Übertragung

Hamsooni Zip erstellt keine Konten.

Namen, E-Mail-Adressen, Standort oder Werbekennungen werden nicht erhoben.

Nutzungsprotokolle werden nicht an einen externen Server gesendet.

Es wird keine Verbindung hergestellt, um nach Updates zu suchen.

Stand 2026-11-27 hat diese App keine Funktion, die Anfragen über das Internet sendet. Hinweise zu Cloud-Ordnern betrachten nur Pfad und Dateieigenschaften. Das Netzwerk wird nicht genutzt.

## Dateien, die nur auf diesem PC bleiben

Passwörter werden nicht in den Einstellungen gespeichert.

Die von Ihnen gewählten Einstellungen bleiben nur auf diesem PC.

Die Standardorte sind:

Wenn Sie neben der exe-Datei eine Datei `hamsooni-zip.portable` ablegen, werden die Einstellungen neben der exe-Datei als `hamsooni-zip.settings` gespeichert.

- Einstellungen: `%LOCALAPPDATA%\HamsooniZip\settings.txt`
- Zeitplanliste: `schedules.txt` im selben Ordner
- Zeitplanprotokoll: `schedule-log.txt` im selben Ordner
- Wenn das Passwort für geplante Sicherungen an ist: `sched-pw-<Nummer>.bin` im selben Ordner (das Passwort wird mit dem Windows-Datenschutz (DPAPI) so gesperrt gespeichert, dass nur dieser Windows-Benutzer auf diesem PC es entsperren kann. Es wird gelöscht, wenn der Zeitplan gelöscht oder das Passwort ausgeschaltet wird)
- Wenn die Einstellungssperre an ist: `settings-lock.txt` im selben Ordner (nur Hash und Salt, nicht das Passwort selbst) und `settings-lock.fail`
- Temporärer Ordner: `%LOCALAPPDATA%\HamsooniZip\tmp` (wird nach einem Auftrag oder beim nächsten Start bereinigt)
- Absturzaufzeichnungen: `%LOCALAPPDATA%\HamsooniZip\crash` (im Normalbetrieb nicht erstellt; höchstens 5 Dateien)

Wenn Sie die geplante Komprimierung einschalten, wird im Windows-Taskplaner eine Benutzeraufgabe registriert. Das Löschen des Zeitplans oder das Deinstallieren der App soll diese Aufgabe ebenfalls entfernen.

Wenn Sie geplante Sicherungen verwenden, wird standardmäßig eine Sicherungsprotokoll-Textdatei (`_햄순이zip 백업 기록.txt`) in die Sicherungsdatei aufgenommen. Das Protokoll kann Sicherungszeit, Zeitplanname, Dateinamen als Pfade relativ zum gesicherten Ordner und das jeweilige Ergebnis enthalten; Benutzer- und PC-Name gehören nicht dazu. Das Protokoll wird nur auf Ihrem Gerät oder am von Ihnen gewählten Speicherort gespeichert; der Herausgeber erhält oder sammelt es nicht. Das Zeitplan-Protokoll auf diesem PC (`schedule-log.txt`) enthält nur Anzahlen und Ergebnisse, keine Dateinamen. Sie können diese Funktion für jeden Zeitplan abschalten.

Wenn Sie die ZIP-Reparatur nutzen, kann im Ordner Dokumente ein Ordner `Hamsooni Zip recovered` erscheinen, aber nur wenn reparierte Dateien vorhanden sind. Dieser Ordner kann nach der Deinstallation bleiben.

Archive, die Sie erstellen oder entpacken, liegen an den von Ihnen gewählten Orten. Die App sendet sie nicht nach außen.

Die Einstellungsdatei enthält Werte wie Design, Sprache, Modus (Einfach, Allgemein, Detail) und Anzeigeoptionen. Wenn Sie bevorzugte Speicherordner hinzugefügt haben, werden diese Pfade mitgespeichert. Das Zeitplanprotokoll kann Auftragsergebnisse und Pfade enthalten. Diese Dateien bleiben nur auf diesem PC.

## Index-ZIP und geplanter Index (optional)

Nur wenn Sie ein Index-ZIP wählen oder bei einer geplanten Sicherung das Einfügen eines Index einschalten, kann eine Indexdatei (`AI_INDEX.json` und ähnliche) im Archiv enthalten sein. Der Index kann relative Pfade im Archiv, Größen, Arten und von Ihnen geschriebene Notizen enthalten und je nach Einstellung Änderungszeiten und einen Teil einer Prüfsumme. Der Index wird nur im von Ihnen erstellten Archiv gespeichert, und der Herausgeber empfängt oder sammelt ihn nicht. Wenn Sie den Index öffentlich machen, können Index und Notizen auch ohne das Passwort gelesen werden. Wenn Sie das Archiv oder den Index zu einem KI- oder Cloud-Dienst hochladen, kann dieser Inhalt an diesen Dienst gelangen; die App lädt ihn nicht für Sie hoch.

## Absturzaufzeichnungen

Eine Absturzaufzeichnung wird nur geschrieben, wenn das Programm unerwartet endet oder Sie Diagnosedaten speichern.

Die Aufzeichnung enthält Werte zur Ursachensuche, etwa App-Version, eine Commit-Kennung, Windows-Version, Speichergröße, Prozessorname, Anzahl der Kerne und die Art des Auftrags.

Dateipfade werden verborgen. Passwörter sind nicht enthalten.

Die App sendet diese Aufzeichnungen nicht über das Internet. Sie bleiben auf diesem PC, sofern Sie die Datei nicht selbst kopieren.

## Malware-Prüfung (optional)

Nur wenn Sie diese Funktion einschalten, wird der Inhalt eines Archivs der auf diesem PC bereits installierten Antivirenschnittstelle (Windows AMSI) gezeigt.

Die Dateien werden nicht zuerst auf die Festplatte entpackt.

Hamsooni Zip sendet diesen Inhalt nicht über das Internet.

Was das Antivirusprogramm nach eigenen Regeln tut, folgt der Anleitung dieses Produkts.

## Kinder

Diese App ist nicht ausschließlich für Kinder bestimmt.

Sie fragt nicht nach dem Alter, legt keine Kinderkonten an und erhebt weder Standort noch Kontakte.

## Kontakt

Kontakt: E-Mail wholog.kr@gmail.com

Name des Herausgebers: Wholog

## Änderungen

Wenn sich diese Richtlinie ändert, wird das Datum in diesem Dokument angepasst.

Es ist derzeit nicht vorgesehen, Netzwerkfunktionen hinzuzufügen. Bei einer solchen Änderung wird zuerst diese Richtlinie aktualisiert.
