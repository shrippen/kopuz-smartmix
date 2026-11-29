# Code-Audit kopuz-smartmix, 2026-11-29, Stand 5af7d38

## Urteil
Das Repo ist gut wartbar. Jeder Baustein hat eine Aufgabe, die `ARCHITECTURE.md` beschreibt, und hält sich mit einer Ausnahme an die Schichten. Die Kernlogik hat 88 Tests, alle grün. Die Funde sind klein. Die meisten betreffen denselben Wert oder Code, der an zwei Stellen steht und von Hand gleich gehalten werden muss. Das hier ist das erste Audit, einen Vergleich gibt es also noch nicht.

## Kennzahlen
| | letztes Audit | jetzt |
|---|---|---|
| Quelldateien | | 25 |
| Einträge in der Bestandsliste | | 1 |
| größte Datei (Zeilen) | | 623 (`beat/tests/analyze.rs`; im Plugin selbst `src/plan.rs` mit 580) |
| längste Funktion (Zeilen) | | 69 (`transition_with` in `src/lib.rs`) |

## Funde

### 1. Die Verbindung zu kopuz ist zweimal geschrieben, einmal für das echte Plugin und einmal für den Testlauf am Rechner.
`src/host.rs` legt jeden Aufruf an kopuz zweimal an: einmal für den echten Betrieb als WebAssembly-Plugin und einmal als leeren Ersatz für den Testlauf am eigenen Rechner. Die beiden Aufrufe an AudioMuse-AI werden in beiden Fassungen gleich weitergereicht. Dazu kommen zwei Hilfsfunktionen, die es nur wegen dieser Verdopplung gibt, und Vorgaben im Trait (der gemeinsamen Schnittstelle), die dasselbe "nicht verfügbar" noch einmal liefern. Außerdem prüft `Http::start` den Testlauf ein drittes Mal, und zwar erst, nachdem die Anfrage schon gebaut ist. Wer eine neue Funktion von kopuz nutzen will (laut `ARCHITECTURE.md` eine vorgesehene Änderung), muss sie in `host.rs` an zwei Stellen eintragen und beide gleich halten. Vorschlag: Die Unterscheidung echt/Test nur im kleinen Modul `imports` treffen und `Host for Wasm` einmal schreiben. Aufwand klein. Risiko: `host.rs` hat keine eigenen Tests, nur der Wasm-Build in der CI prüft, ob es übersetzt. Beleg: `src/host.rs:43-52`, `src/host.rs:79-82`, `src/host.rs:126-138`, `src/host.rs:146-184`, `src/host.rs:186-215`.

### 2. Die Version der gespeicherten Analysen steht an zwei Stellen.
Das Format, in dem das Plugin seine Analysen ablegt, trägt eine Versionsnummer im ersten Byte (`VERSION` in `record.rs`). Zusätzlich steht eine zweite Kennung als Text vor jedem Speicherschlüssel ("v1" in `analysis.rs`). Laut Kommentar müssen beide "zusammen" erhöht werden, und ein Test schreibt "v1" noch einmal fest hinein. Wer mehr pro Titel speichert, muss an alle drei Stellen denken. Schon das Byte allein sorgt dafür, dass alte Einträge neu analysiert werden. Vorschlag: Die Kennung aus `record::VERSION` ableiten, oder eine der beiden streichen. Aufwand klein, Risiko gering (beide Stellen haben Tests). Beleg: `src/record.rs:14-15`, `src/analysis.rs:38-39`, `src/analysis.rs:344`.

### 3. Die Standardwerte der Einstellungen stehen im Manifest und noch einmal im Code, ohne Prüfung, dass sie übereinstimmen.
Das Manifest `kopuz-plugin.toml` legt fest, was kopuz anzeigt und welcher Wert voreingestellt ist. `src/style.rs` wiederholt jeden dieser Standardwerte und die erlaubten Werte für Mittenabsenkung und Mixlänge, damit eine fehlende Einstellung genauso klingt. Kein Test vergleicht die beiden. Wer im Manifest einen Standardwert oder eine Auswahl ändert und `style.rs` vergisst, bekommt eine Einrichtung, die anders mischt als angezeigt. Vorschlag: Ein Test liest das Manifest (mit `toml` als Abhängigkeit nur für Tests) und vergleicht es mit `Style::default()`, `MID_DIPS_DB` und `FIXED_BARS`. Aufwand klein, Risiko gering (`style.rs` hat Tests). Beleg: `src/style.rs:7-14`, `src/style.rs:95-110`, `kopuz-plugin.toml:48-53`, `kopuz-plugin.toml:68`, `kopuz-plugin.toml:80-85`, `kopuz-plugin.toml:122`.

### 4. Sechs Testmodule bauen sich je ihre eigene Analyse eines Titelendes zusammen.
Die Tests in `lib.rs`, `analysis.rs`, `plan.rs`, `phrase.rs`, `grid.rs` und `record.rs` erzeugen jeweils von Hand ein `EndBeats`, also die gespeicherte Analyse eines Titelendes, mit allen sieben Feldern. Kommt ein Feld hinzu (laut `ARCHITECTURE.md` vorgesehen: "Store more per track"), müssen sechs Testdateien mitgeändert werden. Vorschlag: Eine Testvorlage in `record.rs` unter `#[cfg(test)]`, die die anderen Tests mit `..` abwandeln. Aufwand klein, ohne Risiko (nur Tests). Beleg: `src/lib.rs:313-323`, `src/analysis.rs:242-252`, `src/plan.rs:317-327`, `src/phrase.rs:198-208`, `src/grid.rs:88-98`, `src/record.rs:125-137`.

### 5. In `audiomuse.rs` werden Netzfehler an zwei Stellen gleich übersetzt.
Dieselbe Zuordnung von Netzfehler zu Fehlermeldung (keine Antwort, zu langsam, abgelehnt) steht in `body_of` und in `Muse::start`. Kommt eine neue Art Netzfehler hinzu, müssen beide Stellen gleich geändert werden. Vorschlag: `impl From<Failure> for Error` und `?` an beiden Stellen. Aufwand klein, Risiko gering (der Test `statuses_and_failures_map_to_errors` deckt es ab). Beleg: `src/audiomuse.rs:256-260`, `src/audiomuse.rs:333-337`.

### 6. Zwei begrenzte Zwischenspeicher sind in `audiomuse.rs` je von Hand gebaut, einer davon aus zwei Strukturen, die gleich gehalten werden müssen.
Die zuletzt beantworteten Paare und die gemessenen Tempi werden je in einem Speicher mit fester Obergrenze gehalten: der älteste Eintrag fällt heraus. Beide Speicher sind getrennt von Hand gebaut. Die Tempi stehen außerdem in zwei Strukturen (`tempos` und `tempo_order`), die bei jeder Änderung gemeinsam gepflegt werden müssen. Wer die Regel ändert, nach der Einträge herausfallen, ändert sie zweimal, und ein vergessener Schritt lässt die beiden Tempo-Strukturen auseinanderlaufen. Vorschlag: Ein kleiner Typ für einen begrenzten Speicher, der an beiden Stellen benutzt wird. Aufwand klein. Risiko: Kein Test prüft, wann der älteste Eintrag herausfällt; dieser Test käme zuerst. Beleg: `src/audiomuse.rs:291-293`, `src/audiomuse.rs:474-484`, `src/audiomuse.rs:486-494`.

### 7. Im Analyse-Crate `beat/` stehen das Glätten und der Median mehrfach.
Das Glätten mit drei Punkten (jeder Wert wird mit seinen Nachbarn gemittelt) steht in `peaks::smooth` und noch einmal in `tempo::widen`. `widen` ist nur `smooth` mit zwei Durchgängen. Den Median (den mittleren Wert einer sortierten Liste) rechnen `quality.rs`, `meter.rs` und `track.rs` je selbst aus. Eine Änderung am Glätten oder ein Fix beim Median für leere Listen muss an mehreren Stellen gleich gemacht werden. Vorschlag: `widen` ruft `smooth` zweimal auf, und ein gemeinsames `median` in `quality.rs` ersetzt die Kopien. Dabei bleibt, was jede Kopie heute bei einer leeren Liste tut: die in `track.rs` gibt dann „keins“ zurück, die in `quality.rs` bricht ab. Aufwand klein. Risiko: `beat/` hat keine Tests je Funktion, nur die 19 Tests des ganzen Crates in `beat/tests/analyze.rs`, die aber die Wirkung prüfen. Beleg: `beat/src/peaks.rs:26-31`, `beat/src/tempo.rs:79-88`, `beat/src/quality.rs:24-27`, `beat/src/meter.rs:23-25`, `beat/src/track.rs:79-81`.

### 8. `host.rs` liest die Einstellungen, obwohl es laut `ARCHITECTURE.md` unter ihnen liegt.
Die Schichtenzeichnung stellt `host.rs` unter die Datenbausteine, zu denen `style.rs` gehört. Datenbausteine werden aber nur von den Ebenen darüber gelesen. Trotzdem holt `Wasm::new` die Adresse und den Token aus dem Einstellungstyp `style::Server`. Damit geht ein Aufruf von unten nach oben, und eine Änderung an den Einstellungen kann die Verbindung zu kopuz berühren. Vorschlag: `Wasm::new` bekommt Adresse und Token als Text, oder `ARCHITECTURE.md` nennt die Ausnahme. Aufwand klein, Risiko gering. Beleg: `src/host.rs:6`, `src/host.rs:112-113`, `ARCHITECTURE.md:38-52`.

### 9. Drei Namen stehen jeweils für verschiedene Dinge.
`Mix` ist in `audiomuse.rs` der Stand der Antwort von AudioMuse-AI, in `plan.rs` dagegen die Lage des Übergangs. `Job` heißt in `audiomuse.rs` sowohl eine einzelne laufende Netzanfrage (`Net::Job`) als auch die Gruppe aller Anfragen für ein Paar, daher Ausdrücke wie `Job<N::Job>`. `key` ist die Kennung eines Titels in der Bibliothek (`outgoing.key`), die Tonart (`tail.key`, Modul `key`) und die Tonart-Regel (`style.key`). Wer eine dieser Stellen ändert, muss erst herausfinden, welches `key` oder `Mix` gemeint ist. Vorschlag: Umbenennen, etwa `MuseAnswer`, `PairRequests`, `track` für die Titelkennung und `KeyRule` als Feldname `keys`. Aufwand klein, Risiko gering (der Compiler findet jede Stelle). Beleg: `src/audiomuse.rs:70`, `src/audiomuse.rs:82`, `src/audiomuse.rs:280`, `src/plan.rs:49`, `src/lib.rs:49`, `src/lib.rs:65`, `src/lib.rs:113`, `src/analysis.rs:17`, `src/analysis.rs:114`.

### 10. Bestandsliste: der eine Eintrag lässt sich leicht auflösen.
Der einzige Eintrag ist ein Test, der vier Schleifen (Tempo, Rhythmus, Abtastrate, Startpunkt) und darin eine Prüfung ineinander verschachtelt. Die inneren zwei Schleifen sammeln die sicheren Tempo-Ergebnisse eines Rhythmus und lassen sich als eigene Hilfsfunktion herausziehen. Danach ist der Eintrag weg. Aufwand klein, ohne Risiko (nur Test). Beleg: `beat/tests/analyze.rs:266-299`, `structure.baseline:4`.

## Seit dem letzten Audit
Dies ist das erste Audit des Repos. Es gibt keine früheren Funde, die behoben, offen oder abgelehnt sein könnten.
