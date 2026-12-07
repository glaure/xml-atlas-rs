# Hilfe zu XML Atlas

XML Atlas öffnet große XML-Dateien schnell und zeigt jede als Baum, als Tabelle und als
Quelltext. Alle drei zeigen dasselbe Dokument, und eine Änderung in einer Ansicht erscheint
auch in den anderen.

## Dateien öffnen

- Datei > Neu (Strg+N) beginnt ein unbenanntes Dokument; beim Speichern wird nach seinem
  Namen gefragt.
- Datei > Öffnen (Strg+O), Dateien auf das Fenster ziehen oder sie auf der Befehlszeile
  nennen. Unter macOS auch per Doppelklick im Finder oder durch Ziehen auf das Symbol im Dock.
- Jede Datei öffnet sich in einem eigenen Tab. Strg+Tab und Strg+Umschalt+Tab wechseln den
  Tab, Strg+W schließt einen. Datei > Zuletzt geöffnet listet die letzten Dateien.
- Dateien in anderen Kodierungen als UTF-8 (Latin-1, UTF-16 und andere) öffnen sich, wie sie
  sind, und werden in ihrer eigenen Kodierung gespeichert.
- Auch eine Datei, die nicht wohlgeformt ist, öffnet sich. Die Liste der Probleme unter dem
  Text nennt jeden Fehler; ein Klick führt dorthin.
- Ändert ein anderes Programm die geöffnete Datei, bietet ein Hinweis über den Ansichten an,
  sie neu zu laden.
- Eine minifizierte Datei, deren Elemente in einer langen Zeile stehen, öffnet sich mit
  Zeilenumbruch und mit einem Hinweis, der anbietet, sie zu formatieren oder sie formatiert
  zu zeigen, ohne sie zu ändern.

## JSON- und TOML-Dateien

- Eine Datei mit der Endung `.json`, `.geojson`, `.jsonld` oder `.webmanifest` wird als JSON
  geöffnet, eine mit `.toml` sowie `Cargo.lock` als TOML. Datei > Neu: JSON und Neu: TOML
  beginnen ein leeres Dokument.
- JSON ist streng: Ein Kommentar oder ein Komma am Ende ist ein Fehler. Eine Datei mit
  Fehlern öffnet sich trotzdem.
- Der Baum einer TOML-Datei folgt ihrem Aufbau: Jede `[table]` und `[[table]]` ist eine Zeile.
- Ist ein Array von Objekten oder eine `[[table]]` ausgewählt, zeigt die Tabelle eine Spalte
  je Schlüssel.
- Im Baum ändern Eingabe oder ein Doppelklick einen Wert, F2 benennt einen Schlüssel um; Entf,
  Strg+D und Alt+Umschalt+Auf und Ab löschen, duplizieren und verschieben. Bearbeiten > Wert
  hat dieselben Befehle. In der Tabelle bearbeiten F2 oder ein Doppelklick eine Zelle.
- Eine Zeichenkette bleibt eine Zeichenkette. Ein anderer Wert nimmt jeden eingegebenen Wert
  an, etwa `null`, `5` oder `"text"` in Anführungszeichen. Neue Einträge werden im Text
  hinzugefügt.
- Beim Löschen einer TOML-Tabelle gehen ihre Schlüssel, die Tabellen darunter und der
  Kommentar direkt darüber mit. Von den Tabellen lassen sich nur `[[tables]]` duplizieren und
  verschieben.
- Formatieren und Kompakt gibt es für JSON, nicht für TOML. XPath, Diagramm, Verweise,
  Schemas, das Übernehmen von Unterschieden und das Zusammenführen gibt es nur für XML.
- Der Vergleich zweier JSON- oder TOML-Dateien vergleicht ihre Daten: Layout und Reihenfolge
  der Schlüssel sind keine Unterschiede, ein TOML-Kommentar auch nicht.

## Die Menüs

- Datei: Neu, Öffnen, Speichern, Schließen, Einstellungen und Beenden.
- Bearbeiten: Rückgängig und Wiederholen, die Zwischenablage, Suchen und Ersetzen sowie
  Element mit Umbenennen, Löschen, Duplizieren, Nach oben und Nach unten.
- Ansicht: die Anordnung, welche Bereiche zu sehen sind, die Optionen des Baums,
  Zeilenumbruch, die geteilte Ansicht, die Symbolleiste, die Schrift und das Farbschema.
- Navigieren: Ebene höher und Ebene tiefer, zum Ziel eines Verweises oder zu einer Zeile
  gehen, den Tab wechseln und Lesezeichen.
- Extras: XPath, Vergleichen mit und Mit Revision vergleichen, Formatieren und Kompakt
  sowie Verweise.
- Ein Eintrag, der gerade nicht anwendbar ist, ist ausgegraut. Ruht der Mauszeiger darauf,
  steht dort, warum.

## Die Symbolleiste

Unter dem Menü: Neu, Öffnen, Speichern, Ausschneiden, Kopieren, Einfügen, Rückgängig,
Wiederholen, Suchen, XPath, Ebene höher, Ebene tiefer, Formatieren und Diagramm. Ruht der
Mauszeiger auf einer Schaltfläche, erscheint ihr Name. Ansicht > Symbolleiste blendet sie aus.

## Der Baum

- Zeigt die Elemente, mit Attributen und Text als eigenen Zeilen (Ansicht > Attribute im Baum
  blendet die Zeilen der Attribute aus).
- Ein Klick wählt ein Element aus: Die Tabelle zeigt seine Kindelemente, der Text hebt es
  hervor.
- Die Pfeiltasten bewegen die Auswahl und klappen auf; Pos1, Ende, Bild auf und Bild ab
  springen. Alt+Pfeil hoch geht eine Ebene höher zum Elternelement, Alt+Pfeil runter eine
  Ebene tiefer in die Auswahl.
- Ein Rechtsklick auf ein Element bietet Umbenennen (F2), Löschen (Entf), Duplizieren
  (Strg+D) sowie Nach oben und Nach unten (Alt+Umschalt+Pfeil hoch und
  Alt+Umschalt+Pfeil runter). Bearbeiten > Element hat dieselben Befehle.

## Die Tabelle

- Zeigt die Kindelemente des ausgewählten Elements als Zeilen. Ihre Attribute (`@name`) und
  Kindelemente sind die Spalten. Eine Zelle, die für Kindelemente steht, zeigt deren Namen
  und Anzahl.
- Eine leere Zelle ist ein leerer Wert; bei einer schraffierten Zelle gibt es das Attribut
  oder Kindelement nicht.
- Ein Klick auf eine Überschrift sortiert nach dieser Spalte, ein weiterer kehrt die
  Reihenfolge um; `#` stellt die Reihenfolge im Dokument wieder her. Ein Rechtsklick auf eine
  Überschrift blendet Spalten aus.
- Ein Doppelklick auf eine Zeile oder die Eingabetaste öffnet sie. Die Rücktaste geht zurück
  zum Elternelement.
- Ein Klick auf eine Zelle und F2 bearbeiten ihren Wert; ein Wert mit mehr als 100.000
  Zeichen wird stattdessen im Text bearbeitet. Der Zellbereich neben der Tabelle zeigt die
  angeklickte Zelle ganz, bis zu 100.000 Zeichen; Ganzen Wert kopieren kopiert einen
  längeren (im Menü Ansicht lässt sich der Bereich abschalten).

## Das Diagramm

- Ansicht > Diagramm (Strg+Umschalt+D) zeigt anstelle der Tabelle den Aufbau des Dokuments:
  einen Kasten je Pfad aus Elementnamen, wie `orders/order/items/item`, mit der Anzahl der
  Elemente, die ihn haben, den Namen ihrer Attribute und `Text`, wenn sie Text enthalten.
  Gelesen wird der Aufbau, wenn das Diagramm zum ersten Mal gezeigt wird, und kurz nach einer
  Änderung erneut.
- Ein Klick auf einen Kasten wählt das erste Element mit diesem Pfad aus; ein weiterer Klick
  oder F3 das nächste. Der Kasten des Elements, das in Baum, Tabelle oder Text ausgewählt
  ist, ist markiert.
- Der kleine Kreis rechts an einem Kasten klappt seine Kinder zu und wieder auf. Jeder Tab
  merkt sich, was zugeklappt ist.
- Ziehen oder das Mausrad verschiebt den Ausschnitt; Strg+Mausrad vergrößert und
  verkleinert, Strg+0 stellt wieder 100 % ein.
- Ein Dokument, das ein Element in sich selbst verschachtelt (Abschnitte in Abschnitten),
  hat einen Pfad je Tiefe; das Diagramm zeigt die ersten 2.000 Pfade und sagt, wenn es mehr
  gibt.

## Der Text

- Der Quelltext, farbig hervorgehoben. Tippen Sie darin wie in jedem Editor; Baum und Tabelle
  folgen.
- Ein Klick auf eine Zeile wählt ihr Element im Baum aus.
- Alt+Z schaltet den Zeilenumbruch ein und aus. Sehr lange Zeilen lassen sich in beiden
  Fällen bis zum Ende lesen.
- Ansicht > Formatierte Ansicht zeigt das Dokument eingerückt, wie Formatieren es schreiben
  würde, ohne ein Byte der Datei zu ändern. In ihr können Sie nicht schreiben: Text der
  Datei zeigen, im Hinweis darüber, führt zurück. Die Nummern daneben zählen ihre Zeilen;
  die Statusleiste nennt weiter Zeile und Spalte in der Datei. Kopieren kopiert die Zeilen
  so, wie sie zu sehen sind.
- Ansicht > Schrift… wählt Schriftart, Stil und Größe von Text, Baum und Tabelle.
  Aufgeführt sind nur Schriften mit fester Zeichenbreite.
- Ansicht > Teilen, oder Teilen im Kontextmenü des Textes, zeigt das Dokument in einer
  weiteren Ansicht über, unter, links oder rechts neben der zuletzt benutzten: bis zu 4
  Ansichten, jede für sich gescrollt. Baum, Tabelle, Suchen und Gehe zu Zeile wirken in der
  Ansicht, in die zuletzt geklickt oder getippt wurde; ihre Kopfzeile ist hervorgehoben.
  Die Schaltfläche zum Teilen oben rechts im Text tut dasselbe: ein Klick teilt nach
  rechts, Alt+Klick nach unten. Jede Ansicht hat dann eine Kopfzeile mit dem Dateinamen.
  Die Grenzen zwischen den Ansichten lassen sich ziehen; das Kreuz hinter dem Namen
  schließt eine Ansicht.

## Verweise

- Für Dateien mit eigenen Verweisen, beschrieben in Regeldateien. Aus, bis Sie
  Extras > Verweise > Verweise auflösen einschalten.
- Datei > Einstellungen > Verweise listet die Regeldateien. Importieren Sie eine oder legen
  Sie eine neue an, schalten Sie sie ein und nennen Sie unter Verwenden für die Dokumente,
  für die sie gilt: `catalog*.xml` nach dem Namen, `*/XML/*catalog.xml` nach dem Pfad, `*`
  für jedes Dokument. Gelten mehrere für ein Dokument, wird die obere verwendet.
- Eine Regeldatei, die neben einer XML-Datei liegt, wird nicht verwendet: Importieren Sie
  sie.
- Bearbeiten (in dieser Liste) oder Regeln bearbeiten (in der Vorschau) öffnet eine
  Regeldatei mit einer Prüfung darunter: Fehler mit ihrer Zeile und wie oft jede Regel im
  angezeigten Dokument zutrifft. Einfügen setzt eine Vorlage an die Schreibmarke; Strg+S im
  Text speichert die Regeln, nicht das Dokument. Die Kopfzeile der Vorschau zeigt das
  Ergebnis der Prüfung; ein Klick darauf öffnet die Regeln.
- Ein Beispiel: `{"includes": [{"element": "Include", "attribute": "src"}], "contexts":
  {"Shared": {"path": "/Doc/Shared"}}}` lässt `<Include src="Shared:Parts"/>` für die
  `Parts` in `/Doc/Shared` stehen. `includes` nennt die Elemente, die Verweise sind, und das
  Attribut, das sagt, wohin; `contexts` gibt den Namen vor dem Doppelpunkt einen Ort.
- F12 geht dann zu dem, was der ausgewählte Verweis findet, und Verweise, die nichts finden,
  werden als Probleme aufgeführt.
- Extras > Verweise > Vorschau mit aufgelösten Verweisen zeigt das ausgewählte Element
  aufgelöst; Baum der Vorschau zeigt das als Baum. Die Datei wird nie geändert.

## Suchen und Ersetzen

- Strg+F sucht, Strg+H sucht und ersetzt. Die Eingabetaste oder F3 geht zum nächsten Treffer,
  Umschalt+Eingabe oder Umschalt+F3 zum vorigen. Groß-/Kleinschreibung und Ganzes Wort
  stehen in der Suchleiste.
- Ersetzen fügt den Ersatz so ein, wie er eingegeben ist, auch in Tags und Namen. Macht das
  das Dokument kaputt, sagt es die Statusleiste, und die Liste der Probleme zeigt, wo;
  Strg+Z nimmt es zurück. Alle ersetzen ist ein einziger Rückgängig-Schritt.

## XPath

- Extras > XPath (Strg+Umschalt+X) öffnet eine Abfrageleiste für einen XPath-1.0-Ausdruck,
  zum Beispiel `//order[@status='open']`, `count(//item)` oder
  `//order[@id='42']/customer/name`. Die Eingabetaste führt ihn aus; die Schaltfläche mit der
  Liste enthält die zuvor ausgeführten Ausdrücke. Im leeren Feld übernimmt Tab das gezeigte
  Beispiel. Während der Eingabe sagt die Leiste, ob der Ausdruck gültig ist. Ein falscher ist
  rot umrandet, die fehlerhafte Stelle ist unterstrichen, und die Meldung sagt, was dort
  erwartet wird.
- Die ausgewählten Knoten werden unten mit Zeile, Pfad und Wert aufgeführt. Ein Klick führt
  zu einem; F3 und Umschalt+F3 gehen sie durch, solange die Leiste offen ist. Eine Zahl, ein
  Text oder true/false wird in der Leiste angezeigt.
- Eine lange Abfrage zeigt eine laufende Anzeige; Anhalten bricht sie ab. Nach einer Änderung
  führt die Eingabetaste die Abfrage erneut aus.
- Namen ohne Präfix passen auch auf Elemente im Standardnamensraum des Wurzelelements. Text
  zwischen Elementen, der nur aus Leerraum besteht, ist kein Knoten.

## Schemas

- Ein Dokument, das sein XML-Schema in `xsi:schemaLocation` oder
  `xsi:noNamespaceSchemaLocation` nennt, wird von selbst dagegen geprüft: nach dem Öffnen
  und nach jeder Pause beim Tippen. Ein relativer Ort wird im Ordner des Dokuments gesucht.
- Fehler kommen in die Problemliste, mit *Schema:* davor, an das Element oder Attribut,
  das sie betreffen. Die Statusleiste sagt *Gültig*, wie viele Schemafehler es gibt, oder
  *Kein Schema*; ein Klick darauf führt zum ersten Fehler oder zu Einstellungen > Schemas.
- Einstellungen > Schemas listet Schemas, die statt des im Dokument genannten gelten:
  mit Hinzufügen… eines aufnehmen und unter „Verwenden für“ die Dokumente angeben, wie bei
  Regeldateien. Es gilt das erste, das an ist und das Dokument nennt.
- Aus dem Netz wird nichts geladen. Ein Schema, das `https://…` importiert, wird aus einer
  lokalen Kopie gelesen: unter Webadressen den Anfang der Adresse einem Ordner zuordnen.
- `xml-atlas-cli validate FILE` tut dasselbe auf der Kommandozeile; `--schema` gibt das
  Schema an.

## Dateien vergleichen

- Extras > Vergleichen mit… vergleicht das Dokument nach Struktur mit einer anderen Datei:
  Layout ist kein Unterschied, eine Datei und ihre formatierte Kopie unterscheiden sich also
  nicht. Leerraum zwischen Tags, die Reihenfolge der Attribute, Anführungszeichen,
  Zeilenenden, die Kodierung und die Schreibweise eines Zeichens werden ignoriert.
- Extras > Tabs vergleichen (Strg+Umschalt+M) vergleicht zwei offene Tabs: Den zweiten mit
  Strg+Klick wählen, oder Vergleichen mit im Kontextmenü eines Tabs. Bei XML lässt sich ein
  Unterschied in beide Richtungen übernehmen.
- Extras > Mit Revision vergleichen… vergleicht das Dokument mit einer früheren Version seiner
  Datei in git: der Index, die Datei auf dem Datenträger oder ein Commit aus der Liste, der
  neueste zuerst. Git wird nur gelesen, im Repository ändert sich nichts.
- Die Unterschiede stehen links in einer Liste und sind in beiden Bäumen und Texten markiert:
  ein grünes Plus für das, was nur die rechte Datei hat, ein rotes Minus für das, was nur die
  linke hat, eine gelbe Tilde für das, was sich geändert hat. Ein Klick darauf oder F8 und
  Umschalt+F8 springen zum nächsten und zum vorherigen; die Bäume klappen bis dorthin auf.
- Kommentare ignorieren und Verarbeitungsanweisungen ignorieren, über den Texten, lassen diese
  weg und vergleichen erneut.
- Gemeinsam blättern, standardmäßig an, hält beide Seiten an derselben Stelle: Blättern in
  einem Text blättert den anderen mit, und ein in einem Baum gewähltes Element wird auch im
  anderen gewählt. Wo ein Teil nur auf einer Seite steht, wartet die andere, bis er vorbei
  ist.
- Aus der anderen Seite übernehmen macht den ausgewählten Unterschied in Ihrem Dokument so,
  wie er dort ist; Alle übernehmen übernimmt alle Unterschiede in einem Schritt. Nur Ihr
  Dokument ändert sich: Die andere Datei oder Revision wird nur gelesen. Jede Übernahme lässt
  sich rückgängig machen, und der Vergleich folgt Ihrem Dokument. Ein Element, das nur auf
  einer Seite steht, wird ganz übernommen.
- Beide Texte sind schreibgeschützt. Vergleich schließen führt zurück zum Dokument. Der
  Vergleich gehört zu seinem Tab und wird mit ihm geschlossen.
- Extras > Dateien zusammenführen… führt zwei Dateien in eine neue zusammen: Meine und
  Andere und, wenn gewünscht, die Basis, also die frühere Version, aus der beide entstanden
  sind. Das Ergebnis ist ein neuer Tab und beginnt als Meine. Das Zusammenführen ändert
  keine der Dateien. Jede Datei mit ihrer Schaltfläche wählen oder ihren Pfad eintippen oder
  einfügen; für zwei Dateien das Feld bei Basis leer lassen.
- Mit einer Basis übernimmt es, was nur die andere geändert hat; ein Konflikt ist, wo beide
  dasselbe geändert haben.
- Ohne Basis sagt nichts, wer was geändert hat, daher ist jeder Unterschied ein Konflikt.
  Alle: meine und Alle: andere lösen die noch offenen auf einmal.
- Die Dateien stehen nebeneinander, darunter das Ergebnis. Links stehen die Änderungen und
  Konflikte. Die Pfeile springen zu den offenen Konflikten, F8 und Umschalt+F8 durch die
  ganze Liste. Einen Konflikt mit Basis, Meine oder Andere lösen; wo beide etwas
  hinzugefügt haben, behält Beide beides.
- Solange ein Konflikt offen ist, lässt sich das Ergebnis weder bearbeiten noch speichern.
  Danach lässt es sich von Hand bearbeiten; um eine Wahl wieder zu ändern, die Änderungen
  rückgängig machen. Ergebnis speichern fragt nach einer Datei und schlägt Meine vor. Das
  Ergebnis darf Meine ersetzen, wenn Sie die Rückfrage des Systems bestätigen; über der
  Basis oder der anderen Datei wird es nie gespeichert.

## Zusammenführen mit git

XML Atlas kann das Programm sein, das git startet, um einen Konflikt in einer XML-Datei zu lösen. Es ändert selbst keine git-Einstellungen. Dazu im Repository einmal Folgendes ausführen (mit `--global` für alle Repositorys):

- `git config merge.tool xml-atlas`
- `git config mergetool.xml-atlas.cmd 'xml-atlas --merge "$BASE" "$LOCAL" "$REMOTE" -o "$MERGED"'`
- `git config mergetool.xml-atlas.trustExitCode true`

Wenn ein Merge mit einem Konflikt angehalten hat, `git mergetool` mit den XML-Dateien ausführen, zum Beispiel `git mergetool -- orders.xml`. Ohne Dateinamen bietet git jede Datei mit Konflikt an, auch solche, die kein XML sind.

- Ein eigenes Fenster mit der Zusammenführung öffnet sich, auch wenn XML Atlas schon läuft. Die Konflikte lösen, Ergebnis speichern wählen, was ohne Rückfrage die Datei schreibt, die git erwartet, und das Fenster schließen.
- Git hält die Datei nur dann für gelöst, wenn das Ergebnis dort gespeichert wurde. Wird das Fenster ohne Speichern geschlossen, bleibt die Datei im Konflikt.
- Haben beide Branches die Datei neu angelegt, gibt es keine Basis, und die zwei werden ohne eine zusammengeführt. Bei einem Rebase ist Meine der Branch, auf den umgesetzt wird.
- `xml-atlas` muss im PATH zu finden sein. Unter macOS im Befehl den ganzen Pfad angeben, zum Beispiel `/Applications/XML Atlas.app/Contents/MacOS/xml-atlas` in Anführungszeichen. Git behält eine Kopie der Datei mit `.orig` hinter dem Namen, außer `mergetool.keepBackup` ist `false`.

Git kann XML-Dateien beim Zusammenführen von Branches auch selbst zusammenführen, wo es keinen Konflikt gibt:

- `git config merge.xml-atlas.driver 'xml-atlas-cli merge3 %O %A %B -o %A'`
- In der Datei `.gitattributes` des Repositorys die Zeile `*.xml merge=xml-atlas` ergänzen.
- Bei einem Konflikt bleibt die Datei so, wie sie im eigenen Branch ist, ohne irgendetwas aus dem anderen, auch ohne die Änderungen ohne Konflikt. So nicht hinzufügen, sondern `git mergetool` ausführen.

## Formatieren

- Extras > Formatieren (Strg+I) rückt das Dokument ein; geändert wird nur der Leerraum
  zwischen Tags. Text, gemischter Inhalt und `xml:space="preserve"` bleiben, wie sie sind.
- Extras > Kompakt setzt das Dokument in eine Zeile.
- Extras > Formatierungsoptionen legt Einrückung, Tabulatoren und Attribute pro Zeile fest
  und ob Kommentare entfernt und Texte von Leerraum befreit werden.
- Jeder dieser Befehle ist ein einziger Rückgängig-Schritt.

## Rückgängig und Speichern

- Strg+Z macht rückgängig, Strg+Y oder Strg+Umschalt+Z wiederholt, auch nach dem
  Formatieren.
- Strg+S speichert, Strg+Umschalt+S speichert unter einem anderen Namen. Gespeichert wird
  atomar: Schlägt es fehl, ist die alte Datei noch ganz. Geändert wird nur, was Sie geändert
  haben; die Bytereihenfolge-Markierung (BOM) und die Zeilenenden bleiben.
- Wird ein Tab oder das Fenster mit nicht gespeicherten Änderungen geschlossen, wird vorher
  nachgefragt.

## Tastatur

- Strg+N neu, Strg+O öffnen, Strg+S speichern, Strg+Umschalt+S speichern unter, Strg+W Tab
  schließen, Strg+Q beenden
- Strg+Tab und Strg+Umschalt+Tab nächster und voriger Tab
- Strg+Z rückgängig, Strg+Y oder Strg+Umschalt+Z wiederholen, Strg+I formatieren
- Strg+F suchen, Strg+H ersetzen, F3 und Umschalt+F3 nächster und voriger Treffer
- Strg+Umschalt+X XPath; bei offener Leiste gehen F3 und Umschalt+F3 durch die Ergebnisse
- Strg+Umschalt+D Diagramm; nach einem Klick auf einen Kasten geht F3 zu seinem nächsten
  Element
- Alt+Pfeil hoch und Alt+Pfeil runter eine Ebene höher und tiefer; Alt+Umschalt+Pfeil hoch
  und Alt+Umschalt+Pfeil runter ein Element verschieben
- F2 umbenennen (Baum) oder eine Zelle bearbeiten (Tabelle); Entf löschen; Strg+D
  duplizieren
- F12 zum Ziel des Verweises; Alt+Z Zeilenumbruch; F1 diese Hilfe

Unter macOS tritt Cmd an die Stelle von Strg.

## KI-Agenten

Ein Agent wie Claude Code kann über XML Atlas mit XML-Dateien arbeiten, mit dem Model
Context Protocol (MCP):

- Mit Dateien, ohne Fenster: `claude mcp add xml-atlas -- xml-atlas-cli mcp --root "$PWD"`.
- In diesem Fenster, mit den offenen Tabs: Schalten Sie in Datei > Einstellungen
  KI-Agenten zulassen (MCP) ein, dann
  `claude mcp add xml-atlas-window -- xml-atlas-cli mcp --window --root "$PWD"`. Jede Änderung eines
  Agenten wird ausgewählt und in der Statusleiste genannt, und Strg+Z macht sie rückgängig.
  Einen Tab mit nicht gespeicherten Änderungen kann ein Agent nicht schließen.

Führen Sie den Befehl in dem Ordner aus, in dem der Agent arbeiten soll. Ein Agent öffnet,
speichert und liest Schemas nur in den Ordnern, die er bekommt: `--root` zum Lesen und
Schreiben, `--read-root` nur zum Lesen, jeweils beliebig oft. Einen Tab, den Sie geöffnet
haben, darf er an seinem Ort speichern, wo auch immer die Datei liegt.

Agenten lesen Elemente, Tabellen von Kindelementen, Textzeilen, Suchtreffer, Probleme und
XPath-Ergebnisse; sie ändern Texte, Attribute und Namen, löschen, duplizieren, verschieben,
ersetzen, formatieren, machen rückgängig und speichern.

## Einstellungen

Datei > Einstellungen… (Strg+,) zeigt alle Einstellungen in einem Fenster: Darstellung,
Lokalisierung, Ansichten, Verweise, Schemas, Formatieren, Updates und KI-Agenten. Eine
Änderung gilt sofort. Unter Darstellung ist zu jedem Farbschema ein Beispiel zu sehen; ein
Klick darauf verwendet es.

Das Feld oben durchsucht alle Abschnitte nach Name oder Beschreibung einer Einstellung;
Esc leert es. Eine Einstellung, die nicht ihren Standardwert hat, ist links mit einem Balken
markiert; ein Rechtsklick darauf und Einstellung zurücksetzen stellen den Standardwert wieder her.

Language / Sprache unter Lokalisierung wählt Englisch (Voreinstellung), Deutsch, Französisch, Spanisch, Japanisch oder
die Sprache des Systems.

## Farbschemas

Ein Farbschema besteht aus Modus und Stil. Der Modus, Wie das System, Hell oder Dunkel, wählt
hell oder dunkel; der Stil, wie beides aussieht: XML Atlas (die Vorgabe), Klassisch wie in
1.0, wie das Betriebssystem oder eine eigene Farbschema-Datei. „Wie das Betriebssystem“
sieht aus wie Ihr System: Windows 11, macOS, Breeze von KDE oder Adwaita von GNOME, und nimmt
unter Windows, macOS und Linux die Akzentfarbe des Systems für die Auswahl. Außerdem verwendet es die Schrift des Systems für Menüs, Schaltflächen und Beschriftungen; Text, Baum und Raster behalten die unter Ansicht > Schrift gewählte Schrift. Beides steht unter
Ansicht > Farbschema und unter Einstellungen > Darstellung.

Ansicht > Farbschema > Eine Kopie dieses Farbschemas speichern schreibt das gezeigte
Farbschema in eine Datei im Ordner der Farbschemas, `themes/` neben `settings.toml`, wählt
sie und öffnet den Ordner. Bearbeiten Sie die Datei in einem Texteditor: Wenn Sie zu
XML Atlas zurückkehren, liest es die Datei neu. Der Name der Datei ist der Name des Stils.
Ansicht > Farbschema > Ordner der Farbschemas öffnen öffnet den Ordner.

Die Datei hat einen Teil `[light]` (hell) und einen Teil `[dark]` (dunkel). Jede Zeile nennt
eine Farbe beim Namen, als `"#rrggbb"` oder mit Transparenz als `"#rrggbbaa"`:

- Das Fenster: `panel` (Menüs, Symbolleisten, Statusleiste, Dialoge), `view` (Baum, Raster,
  Zellbereich, Text), `stripes`, `field` (Eingabefelder), `separator`, `text`, `weak_text`,
  `button`, `button_hover`, `button_active`, `selection`, `selection_text`, `link`,
  `warning`, `error`.
- Das XML im Text und die Symbole im Baum: `code`, `tag`, `attribute_name`,
  `attribute_value`, `comment`, `punctuation`.
- Die Ansichten: `selected_element`, `marked_item`, `marked_item_outline`,
  `text_selection`, `hatch` (Rasterzellen, die einer Zeile fehlen), `active_view` (der
  geteilte Text) sowie `added`, `removed`, `changed` (ein Vergleich).

Ein Teil `[shape]`, für Hell und Dunkel gleich, gibt Ecken und Abstände in Pixeln von 0 bis
24 an: `corner_radius`, `window_corner_radius`, `item_spacing_x`, `item_spacing_y`,
`button_padding_x` und `button_padding_y`.

Eine fehlende Farbe kommt von XML Atlas, und die Abstufungen der Auswahl folgen Ihrer
`selection`. Eine Zeile, die sich nicht lesen lässt, wird ausgelassen; die Statusleiste
sagt, welche.

## Updates

Einmal am Tag fragt XML Atlas GitHub nach seiner neuesten Version. Ist sie neuer, sagt es die
Statusleiste einmal, mit einem Link zur Download-Seite; ein Flatpak wird stattdessen mit der
Softwareverwaltung oder mit `flatpak update` aktualisiert. Die Anfrage enthält die Version
des Programms und sonst nichts, und nichts wird heruntergeladen oder installiert, solange Sie
nicht klicken. Ohne Netzwerk wird nichts angezeigt. Hilfe > Jetzt nach Updates suchen fragt
sofort und sagt auch, wenn Sie die neueste Version haben. Die tägliche Suche lässt sich in
Datei > Einstellungen > Updates abschalten.

Wurde XML Atlas aus dem `.deb`, dem `.rpm`, dem MSI für den aktuellen Benutzer oder dem DMG
installiert, bietet der Hinweis auch Herunterladen und installieren… an. Das speichert dieses
Paket in Ihrem Download-Ordner, sobald seine SHA-256-Prüfsumme die ist, die GitHub nennt, und
öffnet es mit dem Installationsprogramm des Systems, das nach den nötigen Rechten fragt.
Starten Sie XML Atlas unter Linux neu, wenn die Installation fertig ist. Unter Windows und
macOS klicken Sie zuerst auf Schließen und installieren…: XML Atlas fragt nach nicht
gespeicherten Änderungen, schließt sich und öffnet das Installationsprogramm (unter macOS
ziehen Sie die App auf Programme). Beim ZIP und bei einem für alle Benutzer installierten MSI
gibt es nur den Link. Wo kein Installationsprogramm das Paket öffnet, wird stattdessen die
Download-Seite geöffnet.

Anordnung, Farbschema, Ansichtsoptionen, Schrift des Texts, Formatierungsoptionen und zuletzt
geöffnete Dateien werden in `xml-atlas/settings.toml` im Konfigurationsordner des Systems
gespeichert. Ebenso die Größen des Fensters und der Bereiche; Ansicht > Anordnung >
Anordnung zurücksetzen gibt den Bereichen wieder ihre anfänglichen Größen.
