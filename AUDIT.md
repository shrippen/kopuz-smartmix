# Code-Audit kopuz-smartmix, 2026-11-29, Stand db3366c

## Urteil
Das Repo ist gut wartbar und besser als beim letzten Audit. Alle zehn Funde von damals sind behoben, die Bestandsliste ist leer, und die Zahl der Tests stieg von 88 auf 96, alle grün. Die Bausteine halten sich an die Schichten aus `ARCHITECTURE.md`. Übrig sind kleine Doppelungen derselben Art wie beim letzten Mal, an Stellen, die das erste Audit nicht genannt hat, dazu eine Liste von Mixlängen, die an zwei Stellen gepflegt wird.

## Kennzahlen
| | letztes Audit | jetzt |
|---|---|---|
| Quelldateien | 25 | 26 |
| Einträge in der Bestandsliste | 1 | 0 |
| größte Datei (Zeilen) | 623 (`beat/tests/analyze.rs`; im Plugin `src/plan.rs` mit 580) | 630 (`beat/tests/analyze.rs`; im Plugin `src/plan.rs` mit 576) |
| längste Funktion (Zeilen) | 69 (`transition_with` in `src/lib.rs`) | 69 (`transition_with` in `src/lib.rs`) |

## Funde

### 1. Die erlaubten Mixlängen stehen an zwei Stellen, und eine dritte Stelle hängt stillschweigend von ihnen ab.
Die automatische Wahl der Mixlänge hat ihre eigene Liste mit 4, 8 und 16 Takten und eine eigene Reihenfolge, in der sie die Längen ausprobiert. Die Einstellung „Mix length“ hat eine zweite Liste mit denselben Zahlen. Nichts verbindet die beiden. Außerdem behält die Analyse je Titelende 32 Taktanfänge, weil der längste Mix 16 Takte dauert und davor noch 16 Takte gesucht werden. Das steht nur in einem Kommentar. Laut `ARCHITECTURE.md` ändert man für die Länge eines Mixes nur `phrase.rs`. Wer aber eine Länge von 32 Takten hinzufügt, muss auch `style.rs` und `analysis.rs` ändern. Vergisst er `analysis.rs`, hat der lange Mix nie genug Takte, und das Plugin nimmt ohne Meldung einen kürzeren. Vorschlag: eine einzige Liste der Mixlängen, die beide Stellen benutzen, und die Zahl der behaltenen Taktanfänge aus der längsten Länge berechnen (oder ein Test, der prüft, dass sie reicht). Aufwand klein, Risiko gering (`phrase.rs`, `plan.rs` und `style.rs` haben Tests). Beleg: `src/phrase.rs:22-28`, `src/phrase.rs:161`, `src/style.rs:13-14`, `src/analysis.rs:23-25`.

### 2. Im Analyse-Crate `beat/` stehen zwei kleine Rechenwege mehrfach.
Ein Crate ist ein eigenes Teilpaket. Zwischen zwei Messpunkten wird die genaue Lage eines Gipfels bestimmt, indem eine Kurve (eine Parabel) durch drei Nachbarwerte gelegt wird. Diese Rechnung steht in `peaks.rs` und noch einmal fast gleich in `tempo.rs`. Den Mittelwert einer Liste rechnen acht Stellen in sechs Dateien jeweils selbst aus. Bei einer leeren Liste verhalten sie sich nicht gleich: `tempo.rs` teilt ohne Schutz durch null, die anderen fangen das ab. Wer die Gipfelsuche verbessert, muss das zweimal tun, und eine Änderung am Mittelwert erreicht nie alle Stellen. Vorschlag: `tempo.rs` benutzt die Rechnung aus `peaks.rs`, und eine gemeinsame Mittelwert-Funktion kommt neben `median` in `quality.rs`. Aufwand klein. Risiko: Für `beat/` gibt es keine Tests einzelner Funktionen, nur die 19 Tests des ganzen Crates in `beat/tests/analyze.rs`. Beleg: `beat/src/peaks.rs:16-23`, `beat/src/tempo.rs:148-155`, `beat/src/envelope.rs:107`, `beat/src/envelope.rs:122`, `beat/src/bars.rs:80`, `beat/src/quality.rs:83`, `beat/src/meter.rs:26`, `beat/src/tempo.rs:45`, `beat/src/track.rs:44`, `beat/src/track.rs:94`.

### 3. Wie weit das Ende eines Titels unter seinem lautesten Teil liegt, wird in `phrase.rs` zweimal gemessen.
Für die Wahl der Mixlänge prüft das Plugin zweimal, ob Titel A am Ende leiser wird: einmal für „blendet aus“ und einmal für „bleibt voll“. Beide Stellen holen den lautesten Abschnitt und die letzten vier Takte und vergleichen sie. Nur die Schwelle unterscheidet sich. Wer ändern will, was als Ende zählt (etwa acht Takte statt vier), muss beide Stellen gleich ändern. Vorschlag: Eine Funktion gibt diesen Abstand zurück, und die beiden Prüfungen vergleichen nur noch mit ihrer Schwelle. Aufwand klein, Risiko gering (der Test `a_fade_out_gets_a_long_mix_and_two_full_tracks_a_short_one` deckt beide ab). Beleg: `src/phrase.rs:106-114`, `src/phrase.rs:124-132`.

### 4. `analysis.rs` misst die Lautstärke von Audio an zwei Stellen auf zwei Arten.
Beim Abschneiden der Stille am Anfang und Ende eines Ausschnitts rechnet das Plugin die Lautstärke aus und vergleicht sie mit einer Schwelle, die vorher von Dezibel in einen Faktor umgerechnet wird. Für die Lautstärke jedes Takts rechnet es dasselbe noch einmal aus, diesmal direkt in Dezibel. Wer die Messung ändert, ändert sie zweimal. Vergisst er eine Stelle, beurteilen die Erkennung der Stille und die Lautstärke der Takte den Klang verschieden. Vorschlag: eine Funktion, die die Lautstärke in Dezibel liefert und die beide Stellen benutzen. Die Stille-Schwelle bleibt dabei in Dezibel. Aufwand klein, Risiko gering (`silence_at_both_ends_is_trimmed` und `a_click_clip_is_analysed_once` decken beide ab). Beleg: `src/analysis.rs:44-48`, `src/analysis.rs:69-70`.

### 5. In `audiomuse.rs` steht zweimal, was passiert, wenn AudioMuse-AI keinen Plan liefert.
Ob die erste oder die zweite Anfrage an AudioMuse-AI scheitert: Beide Stellen schreiben dieselbe Meldung ins Protokoll und machen daraus „kein Plan“. Die Übersetzung von „Plan oder keiner“ in die Antwort an kopuz steht ebenfalls zweimal, einmal für einen neuen Plan und einmal für einen gemerkten. Wer die Meldung ändert oder sich den Grund für einen fehlenden Plan merken will, muss mehrere Stellen gleich ändern. Vorschlag: Die beiden Schritte geben ihren Fehler zurück, und eine Stelle schreibt ihn ins Protokoll; die Übersetzung in die Antwort kommt in eine Funktion. Aufwand klein, Risiko gering (`what_the_server_cannot_plan_is_unavailable` und `a_failed_request_is_unavailable_and_is_remembered` decken es ab). Beleg: `src/audiomuse.rs:422-429`, `src/audiomuse.rs:438-448`, `src/audiomuse.rs:482`, `src/audiomuse.rs:490-492`.

### 6. Neun Konstanten sind für das ganze Plugin freigegeben, obwohl nur ihre eigene Datei sie benutzt.
Sechs Grenzwerte in `plan.rs` (unter anderem die größte Tempoänderung und die Absenkung des Basses), zwei Vertrauensschwellen in `analysis.rs` und die Liste der Mixlängen in `style.rs` sind als öffentlich markiert. Das sagt dem Leser, dass andere Dateien davon abhängen. Wer einen Wert ändert, sucht deshalb erst im ganzen Plugin nach weiteren Nutzern und findet keine. `RULES.md` verlangt, dass alles privat bleibt, was nicht von außen gebraucht wird. Vorschlag: Die Freigabe entfernen. Aufwand klein, ohne Risiko (der Compiler meldet jede Stelle). Beleg: `src/plan.rs:28`, `src/plan.rs:30`, `src/plan.rs:32`, `src/plan.rs:34`, `src/plan.rs:35`, `src/plan.rs:37`, `src/analysis.rs:29`, `src/analysis.rs:35`, `src/style.rs:14`.

### 7. In `beat/` beschreibt ein Kommentar die falsche Konstante.
In `beat/src/lib.rs` steht „Schläge pro Takt“ über der Konstante, die die Mindestzahl erkannter Schläge festlegt. Beide haben heute den Wert 4. Die Konstante, die der Kommentar eigentlich meint, liegt seit einem früheren Umbau in `bars.rs` und hat dort keine Beschreibung. Wer zum Beispiel Takte mit drei Schlägen einführt, hält leicht die falsche Zahl für die Taktlänge. Vorschlag: Den Kommentar nach `bars.rs` zu seiner Konstante verschieben. Aufwand klein, ohne Risiko. Beleg: `beat/src/lib.rs:22-24`, `beat/src/bars.rs:21`.

### 8. `ARCHITECTURE.md` nennt drei Dateien von AudioMuse-AI nicht.
Die Liste der Bausteine führt nur `src/audiomuse.rs`. Diese Dateien fehlen: der begrenzte Zwischenspeicher, der seit dem letzten Audit dazugekommen ist, die Testdatei mit dem Ersatz für das Netz und der Ordner mit einer echten Antwort von AudioMuse-AI für einen Test. Unter „Where new things go“ steht für eine neue Anfrage an AudioMuse-AI „the fake in its tests“, aber nicht, wo diese Tests liegen. Vorschlag: Bei `src/audiomuse.rs` einen Satz zu den drei Pfaden ergänzen. Aufwand klein, ohne Risiko. Beleg: `ARCHITECTURE.md:19`, `ARCHITECTURE.md:83`, `src/audiomuse.rs:525-527`, `src/audiomuse/tests.rs:346`.

## Seit dem letzten Audit
Alle zehn Funde sind behoben.

1. Die Verbindung zu kopuz ist nur noch einmal geschrieben (#14). Absichtlich geblieben sind die Prüfung in `Http::start`, ob ein Host da ist, und die Vorgaben für die beiden Aufrufe an AudioMuse-AI in der gemeinsamen Schnittstelle, die die Test-Ersätze nutzen.
2. Die Version im Speicherschlüssel kommt jetzt aus der Version des Formats (#6). Der Test schreibt „v1“ absichtlich fest hinein. Nur der Kommentar oben in `src/analysis.rs:5` nennt noch „v1“ und muss bei der nächsten Erhöhung mitgeändert werden.
3. Ein Test vergleicht die Standardwerte und Auswahlen im Manifest mit dem Code (#7).
4. Eine gemeinsame Testvorlage für die Analyse eines Titelendes ersetzt die sechs Kopien (#8).
5. Netzfehler werden an einer Stelle übersetzt (#9).
6. Beide Zwischenspeicher benutzen einen gemeinsamen begrenzten Speicher. Die Tests, wann der älteste Eintrag herausfällt, kamen zuerst (#10).
7. Das Glätten und der Median in `beat/` stehen jeweils einmal (#11). Der Median in `beat/src/track.rs` bleibt bewusst eine eigene Fassung, weil er bei einer leeren Liste „keins“ zurückgibt. Er wird nicht neu gemeldet.
8. `host.rs` bekommt Adresse und Token als Text und liest die Einstellungen nicht mehr.
9. Die Namen sind getrennt: `MuseAnswer`, `PairRequests`, `track` für die Kennung eines Titels und `key_rule` für die Tonart-Regel (#12, #15). `Song.key` bleibt, weil das Paket von kopuz diesen Namen vorgibt.
10. Der verschachtelte Test ist aufgeteilt, und die Bestandsliste ist leer (#13).

Abgelehnt hat der Eigentümer keinen Fund.
