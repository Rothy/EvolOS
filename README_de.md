# EvolOS

> **Status:** Früher Prototyp. Version 0.1 bootet in QEMU per UEFI von einem virtuellen USB-Stick bis zum `ai>`-Prompt, noch ohne eigenen Kernel, Sprachmodell, Netzwerk oder Installation. Alles Weitere in diesem Dokument ist Vision und Architekturentwurf. Keine verifizierte Hardwareunterstützung.
>
> **Deutsche Übersetzung.** Maßgeblich ist der englische Plan: [docs/plan.md](docs/plan.md) · **Kurzfassung auf Englisch:** [README.md](README.md) · **Lizenz:** [Übersicht](LICENSING.md)
>
> **Ausprobieren:** [Anleitung für den USB-Stick (Englisch)](docs/usb-stick.md)
>
> **Arbeitsname:** EvolOS (vorläufig). Dieses Dokument übersetzt die maßgebliche Produkt- und Entwicklungsbeschreibung für Coding-Agenten und Mitwirkende. Es beschreibt Ziele und vorgeschlagene Lösungen; Annahmen sind nicht als bereits implementierte Eigenschaften zu behandeln.

## So soll sich EvolOS anfühlen

**Stick rein, ausprobieren, installieren, chatten.** (Zielbild, noch nicht implementiert.)

1. Der PC bootet vom USB-Stick. EvolOS läuft zunächst direkt vom Stick, ohne die Festplatte zu verändern, und zeigt, welche Hardware funktioniert.
2. Erst nach ausdrücklicher Bestätigung der angezeigten Festplatte wird diese vollständig gelöscht und EvolOS installiert. Das übernimmt ein fester Installer, nicht das LLM.
3. Nach dem Start erscheint sofort der Chat. Das Modell läuft lokal, im Heimnetz oder in der Cloud, je nach Gerät und Wahl des Nutzers.
4. Im Hintergrund prüft EvolOS Netzwerk, Store und Hauptspeicher. Fehlende Treiber oder Subtools schlägt es vor, installiert sie aber nicht ungefragt.
5. Statt Apps zu suchen, sagt der Nutzer, was er braucht: „Ich möchte einen Brief schreiben“, später „Ich brauche Fußnoten“. EvolOS stellt die passende Arbeitsfläche aus vorhandenen Subtools zusammen und ergänzt sie, nur für jetzt oder dauerhaft.

## 1. Mission

EvolOS ist ein **eigenständiges, KI-natives, bootfähiges Betriebssystem**, das nicht auf einem Linux-, BSD-, Windows- oder macOS-Kernel aufbaut. Es soll von minimaler Hardware bis zu leistungsfähigen PCs funktionieren, lokal und offline grundlegende KI-Funktionen bereitstellen und bei Bedarf lokale oder entfernte LLMs, MCP-Werkzeuge und Softwarekomponenten einbinden.

Das System soll klein, modular, nachvollziehbar, sicher und gemeinschaftlich erweiterbar sein. Anstatt ein klassisches Desktop-OS mit Chatbot nachzubauen, behandelt EvolOS KI-Orchestrierung, Fähigkeiten, Berechtigungen und dynamisch verfügbare Werkzeuge als zentrale Konzepte.

Klassische Systeme führen Programme meist mit den Rechten des angemeldeten Nutzers aus. Für KI-Agenten ist das zu viel Vertrauen. In EvolOS läuft deshalb jede KI-Aufgabe in einer eigenen **Zelle**, die ohne Rechte startet und nur bekommt, was sie gerade braucht. Daten gehören dem Nutzer und nicht dem Gerät.

**Leitidee:** Was das Basissystem nicht mitbringt, kann es über vertrauenswürdige Stores finden; fehlt eine Komponente, kann ein KI-gestützter Builder ihre Entwicklung unterstützen. Generierter Code wird **niemals allein aufgrund seiner KI-Herkunft oder eines erfolgreichen Kompiliervorgangs als vertrauenswürdig betrachtet**.

## 2. Nicht verhandelbare Produktgrundsätze

1. **Eigenes OS mit minimalem, austauschbarem Kernel:** Eigener Kernel, eigene Systemdienste und eigene APIs; kein umbenanntes Linux oder anderes bestehendes Betriebssystem als Laufzeitbasis. Der Kernel trennt nur und setzt Rechte durch; alles Weitere liegt darüber und nutzt ihn ausschließlich über eine schmale, versionierte Schnittstelle. Entwicklungswerkzeuge dürfen auf Linux/macOS/Windows laufen; das Zielsystem bleibt unabhängig.
2. **Kostenlos für Endanwender, dauerhaft:** Keine Nutzungsgebühr, kein Zwangskonto, keine künstliche Funktionssperre. Lokale Nutzung soll ohne zentrale Dienste möglich sein.
3. **Offen und föderiert:** Ein öffentlicher Standard-Store dient nur als Einstiegspunkt. Beliebige zusätzliche öffentliche, dezentrale, private und lokale Stores müssen möglich sein. Kein exklusiver Gatekeeper.
4. **Offline first:** Bereits installierte Anwendungen, Treiber, MCPs und lokale Modelle funktionieren ohne Internet, soweit die jeweilige Funktion keine externe Ressource benötigt. Ein Hauptspeicher im eigenen Netz (z. B. NAS) ist auch ohne Internet erreichbar; ohne Verbindung zum Hauptspeicher bleiben zwischengespeicherte Daten nutzbar.
5. **KI austauschbar:** Kein Zwang zu einem bestimmten Modell, Modellanbieter oder Cloud-Dienst. Modelle auf dem Gerät, im Heimnetz und in der Cloud sind austauschbare Backends; ein Wechsel in die Cloud geschieht nie ohne Freigabe.
6. **Least privilege:** Alle Anwendungen, MCPs und Treiber erhalten explizit begrenzte Fähigkeiten. Kein unkontrollierter Shell- oder Hardwarezugriff durch LLMs.
7. **Community-Eigentümerschaft als langfristiges Governance-Ziel:** Offene Entwicklung, transparente Entscheidungen, nachvollziehbare Finanzen; genaue Rechtsform und Rechteübertragung sind noch zu entscheiden.
8. **Kommerzielle Wertschöpfung finanziert die Community:** Einnahmen aus optionalen Marktplatz-, Cloud-, Support-, Zertifizierungs- und Partnerdiensten sollen in die Community zurückfließen. **Eine allgemeine Pflichtabgabe auf jede kommerzielle Nutzung wäre mit OSI-konformer Open Source nicht vereinbar und ist nicht als Lizenzpflicht zu implementieren.**
9. **Prüfbarkeit:** Reproduzierbare Builds, signierte Artefakte, unabhängige Tests, dokumentierte Vertrauensgrenzen und später formale Verifikation sicherheitskritischer Komponenten.
10. **Portabilität:** Architekturunabhängiger Kern mit klar getrennten Plattform- und Treiberschichten.
11. **Zellen statt Programme mit Nutzerrechten:** KI-Sessions, Loops, Subtools, Server, Apps und Dienste laufen jeweils in eigenen, isolierten Zellen. Eine Zelle startet ohne Rechte, erhält sie einzeln und möglichst befristet und kann höchstens Rechte weitergeben, die sie selbst besitzt.
12. **Daten gehören dem Nutzer, nicht dem Gerät:** Nutzerdaten sind von allen seinen Geräten aus erreichbar. Ein Gerät hält nur einen verschlüsselten Cache und ist ersetzbar. Wo der Hauptspeicher liegt (NAS, eigener Server, Cloud oder ein eigenes Gerät), entscheidet der Nutzer.
13. **Fähigkeiten statt Apps:** EvolOS besteht aus gemeinsamen Toolings (z. B. PDF) mit Subtools (z. B. lesen, bearbeiten), die dort erscheinen, wo der Nutzer sie braucht. Für jede Fähigkeit gibt es einen gemeinsamen Standard und eine sichtbare Standardlösung; die Umsetzung dahinter bleibt austauschbar. Die Oberfläche bestimmt das lokale System. Apps bleiben für Fälle wie Spiele möglich, solange sie gebraucht werden. Gemeinsame Weiterentwicklung ist der einfachste Weg, aber kein Zwang.

## 3. Zielplattformen

| Plattform | Ziel | Priorität / Einschränkungen |
|---|---|---|
| x86-64 UEFI in QEMU | Erste Referenzplattform | P0 |
| Ältere Intel-Macs, z. B. Mac mini 2012 | Erste mögliche physische Testgeräte | P1; EFI, USB, Ethernet, Grafik, Energieverwaltung separat testen |
| Weitere Intel-Macs ohne T2 | Breitere Altgeräte-Unterstützung | P2; modellabhängige Treiber |
| ARM64/AArch64, dokumentiertes Board | Zweite Architektur | P2; eigener Boot-/HAL-Port |
| Raspberry Pi | ARM-Testplattform, vor allem mit Remote-Modell | P2; board- und firmwareabhängig; Ethernet vor WLAN |
| RISC-V | Langfristiger Architektur-Port | P3 |
| Android-Smartphones | Forschungsziel für ausgewählte entsperrbare Geräte | P3; Bootloader, proprietäre Firmware, Modem, Kamera, GPU, Energieverwaltung |
| iPhone und Apple-Silicon-Macs | Langfristige Forschung, keine frühe Zusage | Starke Boot- und Hardwarebeschränkungen |
| ESP32 und sehr kleine Mikrocontroller | Satellit (z. B. Mikrofon, Display, Sensoren) oder MCP-Knoten statt volles EvolOS | Eigene kleine Firmware, die sich mit einem EvolOS-Gerät koppelt; kein lokales LLM und keine gleichwertige Zellenisolation |
| PowerPC-Macs | Optionaler späterer Port | Keine Anfangspriorität |

**Wichtig:** Rust unterstützt viele CPU-Targets, aber ein funktionierender Kernel und Treiber müssen je Architektur und oft je Board separat entwickelt werden. Keine pauschale Kompatibilitätsbehauptung.

## 4. Referenzarchitektur

### 4.1 Boot und Kernel

- Eigener **Rust-`no_std`-Microkernel**; für x86-64 zunächst UEFI-Boot.
- Architekturabhängige Schicht (HAL) für Boot, Interrupts, MMU, Timer, CPU-Kontextwechsel und Plattforminitialisierung.
- Kleiner Kernel **ausschließlich** für Speicherisolation, Scheduling, IPC, Prozess-/Task-Lebenszyklus und Capability-Durchsetzung.
- Treiber, Netzwerk, Dateisysteme, Paketverwaltung, Store-Client, MCP-Host und KI-Orchestrator liegen außerhalb des Kernels in **isolierten Userspace-Diensten**.
- **Schmale Kernel-Schnittstelle:** Dienste kennen nur wenige Grundoperationen:
  - Prozess starten und beenden
  - Nachricht senden und empfangen
  - Speicher teilen
  - Recht vergeben, einschränken und entziehen
  - auf Zeit oder ein Geräteereignis warten
- **Austauschbarkeit prüfen:** Dieselben Dienste sollen auch gegen eine Simulation dieser Schnittstelle auf einem Entwicklungsrechner laufen. Die Simulation dient nur Entwicklung und Tests und ist keine Sicherheitsgrenze.
- **seL4 ist Vorbild** für das Rechtemodell und eine mögliche Alternative, falls der eigene Kernel nicht trägt. Ein eigener Kernel gilt ohne unabhängige Prüfung nicht als sicher.
- Explizite ABI-/IPC-Versionierung und Fehlerisolation; Abstürze einzelner Dienste dürfen möglichst nicht den Kernel kompromittieren.
- Keine GUI als Voraussetzung. Initial eine serielle Konsole; später lokale TUI und optionale Web-/Grafikoberfläche.
- Sichere Bootkette und Update-/Recovery-Konzept als Entwicklungsziele, nicht als Behauptung für v0.1.

### 4.2 Zellenmodell

Eine Zelle ist die Grundeinheit für Ausführung, Isolation und Rechte.

| Zelle | Lebensdauer | Regeln |
|---|---|---|
| **Session** | Bis das Gespräch endet | Gibt höchstens eigene Rechte weiter |
| **Loop** | Pro Durchlauf eine frische Zelle | Nur Auftrag und Zwischenstand bleiben; Limits für Laufzeit, Ressourcen und Kosten |
| **Subtool oder App** (auch KI-erstellt) | Code bleibt je nach Aktivierung, Zelle startet bei Bedarf | Erbt **keine** Rechte der erzeugenden Session oder der Arbeitsfläche; der Nutzer gibt sie einzeln frei |
| **Server** (z. B. Mail- oder Spieleserver) | Läuft, bis der Nutzer ihn stoppt | Eigene Daten und Limits; eingehende Verbindungen nur auf ausdrücklich freigegebenen Ports und Netzen |
| **Dienst** (z. B. Daten, Netzwerk, Modell) | Dauerhaft | Klein, geprüft und deterministisch; KI nur, wo sie Kern der Aufgabe ist |

- **Ausführung:** Standardmäßig WebAssembly. Nativer oder besonders riskanter Code läuft in einem getrennten Prozess oder, wo die Hardware es erlaubt, in einer Mini-VM.
- **Rechte:** Konkret, befristet und widerrufbar, z. B. „Mails von Anna lesen“ statt „Mailzugriff“.
- **Wegwerfen:** Session- und Loop-Zellen werden nach Gebrauch gelöscht. Ergebnisse bleiben nur, wenn sie ausdrücklich an einen Dienst übergeben werden.
- **Herkunft:** Daten tragen ihre Herkunft mit. Inhalte aus nicht vertrauenswürdigen Quellen dürfen keine kritische Aktion ohne Policy-Prüfung und gegebenenfalls Nutzerbestätigung auslösen.
- **Kommunikation:** Zellen sprechen nur über ausdrücklich vergebene Kanäle miteinander.

**Beispiel „Beantworte Annas Mail“:** Die Zelle sieht nur Annas Mails, darf nur an Anna antworten und wird danach gelöscht. Eine manipulierte Mail könnte diese Antwort verfälschen, aber nichts an andere Empfänger senden.

### 4.3 Systemdienste

- Hardwareinventar und Geräteerkennung (z. B. PCI Vendor/Device/Subsystem/Revision, USB-IDs, Board-IDs).
- Virtuelle und physische Geräte, Speicher, Dateisysteme, Netzwerk und Uhrzeit.
- Identitäts-/Capability-Service, Secrets, Audit-Log und Zustimmung für risikoreiche Aktionen.
- Paket- und Updateverwaltung; transaktionale Installation mit Rollback.
- Store-Discovery und Artefaktprüfung.
- Zellenverwaltung: Zellen starten, begrenzen, beenden und löschen.
- WebAssembly-Host als Standardlaufzeit für Zellen, portable Apps und MCP-Komponenten; WASM ist **kein Ersatz für native Kernel-/Hardwaretreiber**.

### 4.4 KI-Laufzeit und Orchestrator

Lokale Modelle und Modelle im Netzwerk sind gleichwertige Backends. Der Nutzer wählt eines oder kombiniert mehrere:

| Betriebsart | Geeignet für | Internet nötig? | Hinweise |
|---|---|---|---|
| **Lokal** | PCs mit genug Speicher (Richtwert ab 4 GB RAM, besser 8 GB; durch Messungen zu bestätigen) | Nein | Funktioniert auch ohne Netzwerk; kleine Modelle, ohne GPU-Treiber eher langsam |
| **Heimnetz** | Ältere PCs, Raspberry Pi und andere schwache Geräte | Nein | Stärkere Modelle auf einem anderen Rechner, z. B. über Ollama |
| **Cloud** | Besonders anspruchsvolle Aufgaben | Ja | Optional; Zugangsdaten, Kosten und Datenweitergabe ausdrücklich freigeben |

- **Kein stiller Wechsel nach außen:** Fällt ein Modell aus, darf EvolOS auf ein anderes bereits freigegebenes Modell wechseln und zeigt das an. Ein Wechsel vom lokalen Modell oder Heimnetz in die Cloud braucht immer eine Freigabe, einmalig oder als bewusst gesetzte Regel.
- **Sichtbar im Chat:** Der Nutzer sieht jederzeit, welches Modell antwortet und ob Daten das Gerät oder das Heimnetz verlassen.
- **Start ohne Modell:** Der Chat startet auch ohne erreichbares Modell und bietet dann Einrichtung und einfache feste Befehle.
- **Modelle im Heimnetz finden:** Mit Zustimmung des Nutzers sucht ein eigener Dienst nur im eigenen Subnetz nach bekannten Modellservern (z. B. Ollama auf Port 11434 oder OpenAI-kompatible APIs). Eine Adresse lässt sich immer auch manuell eintragen.
- **Gefundene Server sind nicht automatisch vertrauenswürdig:** Der Nutzer bestätigt jeden Server einmalig; seine Identität wird, soweit technisch möglich, gespeichert und bei Änderungen erneut abgefragt. Unverschlüsselte Verbindungen werden sichtbar gekennzeichnet. Auch Antworten bestätigter Modelle sind nur Vorschläge und erhalten keine Rechte.
- Kleines, quantisiertes lokales Modell für geeignete Geräte und Offline-Betrieb, **Zielklasse etwa 1B–3B Parameter**; konkrete Modellauswahl nach realen Tool-Calling-, Speicher- und Latenztests.
- Inferenzengine für GGUF-Modelle als mögliche Option; Portierung/Anpassung einer bestehenden Engine erfordert eigene OS-Laufzeitunterstützung. Keine Annahme, dass `llama.cpp` ohne Portierung auf dem neuen Kernel läuft.
- Modell-Router unterstützt lokale Modelle, entfernte Rechner (z. B. Ollama/kompatible APIs), Cloud-/Enterprise-Endpunkte und zukünftige Backends.
- Trennung von **LLM-Vorschlägen** und **deterministischer Policy-/Ausführungsentscheidung**. Ein kleines Modell darf keine privilegierten Entscheidungen allein treffen.
- Einfache Aufgaben möglichst lokal/offline, komplexere Aufgaben optional an stärkere Modelle delegieren; explizite Nutzerfreigabe für das Senden sensibler Daten nach außen.
- Modellverwaltung: Laden, Entladen, Speicherschranken, Kontextbudget, Ressourcenlimits, Fallback, Kosten- und Datenschutzrichtlinien.
- Bei Hardware ohne ausreichenden Speicher darf das System als Remote-LLM-Client laufen. Lokale Inferenz ist ein Ziel für geeignete Geräte, kein Boot-Zwang für jede Plattform.

### 4.5 MCP-Host

- EvolOS ist ein **MCP-Host/Client**, der lokale und entfernte MCP-Server einbinden kann; MCP ist ein Werkzeug-/Kontextprotokoll, kein Treiber-ABI und kein Paketformat.
- Verfügbare MCPs können z. B. Dateien, Git, Datenbanken, Shell, Browser, NAS, Azure, Automatisierung und Store-Funktionen bereitstellen.
- Lokale und entfernte Transporte nach unterstützter MCP-Spezifikation; Versionen und Sicherheitsanforderungen explizit verhandeln.
- Pro MCP explizite Berechtigungen, Herkunft, Sandboxing, Laufzeitgrenzen, Audit und ggf. Nutzerbestätigung.
- Untrusted Tool-Ausgaben als Daten behandeln, nicht als Anweisungen; Prompt-Injection-Schutz und Datenabflusskontrollen.

### 4.6 Datenhaltung und Geräte-Cache

- **Hauptspeicher:** Vom Nutzer gewählt und austauschbar, z. B. NAS (Empfehlung), eigener Server oder Cloud. Ohne weiteres Gerät kann das eigene Gerät den Hauptspeicher als getrennten Dienst mitbetreiben; NAS oder Cloud sind keine Pflicht.
- **Lokaler Cache:** Verschlüsselt und bei Bedarf neu aufbaubar. Wichtige Daten lassen sich für unterwegs anheften.
- **Noch nicht übertragene Änderungen:** Sie sind bis zur Bestätigung durch den Hauptspeicher das einzige Original. Sie liegen in einem verschlüsselten Ausgangspuffer, werden sichtbar als „noch nicht gesichert“ markiert und nie automatisch verworfen.
- **Konflikte:** Ändern mehrere Geräte dieselben Daten, bleiben beide Versionen erhalten; kein stilles Überschreiben.
- **Immer lokal:** System, Geräteschlüssel, Netzwerkkonfiguration und lokale Modelle.
- **Datendienst ohne KI:** Er kann lesen, schreiben, versionieren und Herkunft festhalten. KI-Zellen erhalten nur begrenzten Zugriff und entscheiden nicht eigenständig über Löschung.
- **Verschlüsselung:** Nutzerdaten sollen das Gerät nur verschlüsselt verlassen, sodass der Speicheranbieter sie nicht lesen kann. Vom Nutzer freigegebene Ziele wie entfernte LLMs sind davon getrennt zu regeln.
- **Geräte:** Jedes Gerät ist einzeln sperrbar. Bereits entschlüsselte oder kopierte Daten lassen sich dadurch nicht zurückholen.
- **Backup:** Ein Cache ist kein Backup. Der Hauptspeicher braucht eine unabhängige zweite Kopie.

### 4.7 Toolings und Subtools statt Apps

**EvolOS hat Fähigkeiten, die dort erscheinen, wo man sie braucht.** „PDF lesen“ ist in Chat, Mail und Dateiansicht überall dasselbe Subtool.

| Baustein | Aufgabe | Beispiel |
|---|---|---|
| **Tooling** | Themengebiet mit gemeinsamem Kern, damit nicht jedes Subtool ihn neu baut | PDF, Text, Mail |
| **Subtool** | Genau eine Fähigkeit innerhalb eines Toolings | PDF lesen, PDF bearbeiten, PDF unterschreiben |
| **Vertrag** | Versionierter gemeinsamer Standard für Ein- und Ausgaben, Rechte und Tests eines Subtools | „PDF lesen“ darf nichts verändern |
| **Arbeitsfläche** | Von EvolOS aus Subtools zusammengestellt; anpassbar, speicherbar und teilbar | Brief schreiben, Mails bearbeiten |
| **Oberfläche** | Stellt alles einheitlich dar; Teil des lokalen Systems | Chat, Menü, Tastatur, Sprachausgabe |

- **Eine Fähigkeit, ein Standard, austauschbare Umsetzung:** Der Nutzer sieht ein „PDF lesen“. Dahinter bleibt ein Ersatz möglich, etwa bei einer Sicherheitslücke oder als sparsame Variante für schwache Geräte.
- **Oberfläche bleibt lokal:** Subtools liefern keine eigene Gestaltung, sondern beschreiben, was sie brauchen, z. B. „Auswahl“, „Textfeld“ oder „Vorschau“. Das System stellt es passend zu Gerät, Einstellungen und Barrierefreiheit dar. Sonderfälle wie Zeichenflächen erhalten einen begrenzten Bereich.
- **Anfragen per Chat:** Das LLM übersetzt den Wunsch in eine Katalogsuche und schlägt Treffer vor. Installation und Rechte entscheidet die deterministische Policy, gegebenenfalls mit Nutzerbestätigung. Dieselbe Suche ist auch ohne LLM bedienbar.
- **Aktivierung:** *Einmalig* (nur für diese Aufgabe), *für dieses Dokument oder Projekt* oder *dauerhaft*. Nach Ablauf werden Zelle und Rechte entfernt; der geprüfte Code darf für die Offline-Nutzung im Cache bleiben.
- **Offene Daten:** Dokumente gehören keinem Tooling. Sie liegen in offenen, versionierten Formaten und bleiben ohne das verwendete Subtool lesbar. Unbekannte Inhalte werden erhalten und nicht stillschweigend gelöscht.
- **Isolation:** Jedes Subtool läuft in einer eigenen Zelle und sieht nur die übergebenen Daten. Eine Rechtschreibprüfung braucht z. B. weder Netzwerk noch Zugriff auf andere Dokumente.
- **Server:** Mail-, Spiele- und andere Server laufen dauerhaft im Hintergrund und bieten Dienste über offene Protokolle an. Bedient werden sie über Subtools und Arbeitsflächen. Es gibt also Mailserver und ein Mail-Tooling, aber kein geschlossenes Mailprogramm nach Art von Outlook.
- **Apps als Ausnahme:** Spiele, Spezialsoftware und Programme, die sich noch nicht sinnvoll zerlegen lassen, bleiben als eigenständige `app` möglich. Auch sie laufen in Zellen und speichern Nutzerdaten möglichst in offenen Formaten. Wiederverwendbare Fähigkeiten sollen nach und nach zu Subtools werden, bis Apps dafür nicht mehr nötig sind.

### 4.8 Programmiersprachen

| Teil | Sprache | Stand |
|---|---|---|
| Boot-Programm | Rust | Vorhanden |
| Kernel, Treiber und Systemdienste | Rust; Assembler nur, wo die Hardware es erfordert | Geplant |
| Subtools, Server und Apps | Frei wählbar, sofern sie sich nach WebAssembly übersetzen lässt und den Vertrag erfüllt, z. B. Rust, C/C++, Go, C# oder AssemblyScript | Geplant |
| Arbeitsflächen | Kein Code, nur eine Beschreibung | Geplant |
| Bau- und Testskripte auf dem Entwicklungsrechner | Python | Vorhanden |

- **Rust ist Standard für den KI-Builder:** Der Compiler findet viele Fehler früh. Das ersetzt weder Tests noch Prüfung und Freigabe.
- **`unsafe` klein halten:** Solche Stellen sind im Kernel und in Treibern unvermeidbar. Sie werden begrenzt, begründet und gesondert geprüft.
- **Python und JavaScript sind möglich,** müssen aber meist ihre Laufzeitumgebung mitbringen. Das macht kleine Subtools größer und langsamer.
- **Bestehende Programme laufen nicht automatisch:** Sie müssen neu übersetzt und oft angepasst werden.

## 5. Föderiertes Store-Ökosystem

Der **Standard-Store ist nur ein Discovery-Einstiegspunkt**. Nutzer können ihn ersetzen, mehrere Stores kombinieren, selbst hosten oder vollständig lokal arbeiten. Föderation bedeutet keine automatische Vertrauensübernahme.

### 5.1 Paketklassen

- `driver`: native Hardwaretreiber, Hardware-IDs, Firmware-Anforderungen, ABI und Berechtigungen.
- `tooling`: Themengebiet mit gemeinsamem Kern und offenen Datenformaten.
- `subtool`: einzelne Fähigkeit innerhalb eines Toolings; verweist auf einen Vertrag.
- `contract`: versionierter Vertrag mit Schnittstelle, benötigten Rechten und Konformitätstests.
- `workspace`: teilbare Arbeitsfläche; verweist nur auf Subtools und bringt weder eigenen Code noch eigene Rechte mit.
- `server`: dauerhaft laufender Serverdienst mit Protokollen, Ports, Datenbedarf und Ressourcenlimits.
- `app`: eigenständige native oder WebAssembly-Anwendung für Ausnahmen wie Spiele.
- `mcp`: MCP-Server, Werkzeuge, Konfigurationen und Capability-Anforderungen.
- `model`: Modellgewichte, Tokenizer, Metadaten, Lizenzen, Laufzeitanforderungen.
- `agent` / `workflow`: Agentenkonfigurationen, Fähigkeiten, Workflows, Abhängigkeiten.
- `system`: versionierte Systemdienste und Updates mit besonders strenger Vertrauensrichtlinie.

### 5.2 Store-Funktionen

- Discovery, Suche, Abhängigkeiten, Hardware-/ABI-Kompatibilität, Lizenz- und Herkunftsinformation.
- Manifest, Inhalts-Hashes, Signaturen, Maintainer-Identität, SBOM, reproduzierbare Build-Provenienz.
- Versionsauflösung, Vertrauensrichtlinien, Revocation, Sicherheitsmeldungen, Rollback.
- Mehrere Registries mit Priorität und Konfliktbehandlung; lokaler Cache und Offline-Mirror.
- Private/Enterprise-Stores, dezentrale oder Community-Stores; keine Bindung an einen Betreiber.
- Veröffentlichung von Quellcode, Tests und Build-Rezepten, soweit rechtlich möglich.
- Store-Zugriff optional über einen MCP-Server; Paketdownloads und Artefaktprüfung über geeignete dedizierte Protokolle/Clients.

### 5.3 Beispiel für ein Manifest (illustrativ, noch kein verbindliches Schema)

```json
{
  "schema_version": "0.1-draft",
  "id": "community.example.virtio-net",
  "version": "0.1.0",
  "kind": "driver",
  "targets": ["x86_64-evolos"],
  "device_matches": [{"bus": "virtio", "device": "net"}],
  "kernel_abi": "0.1",
  "capabilities": ["device.virtio-net", "network.interface"],
  "source": "https://example.invalid/source",
  "artifact_sha256": "<64-hex-digits>",
  "signature": "<detached-signature-reference>",
  "license": "<SPDX-identifier>"
}
```

Das Beispiel ist bewusst nicht installierbar. Signaturen, Geräteidentitäten und Berechtigungen müssen vor produktiver Nutzung formal spezifiziert werden.

### 5.4 Servicekatalog: gemeinsam statt hundertfach

Der Katalog beantwortet „Was kann EvolOS, und wer stellt es bereit?“. Er ist nach **Toolings und Fähigkeiten** geordnet, nicht nach Produktnamen oder Anbietern.

**Automatisch gefüllt**

- Jedes Gerät erzeugt seinen Katalog aus den signierten Manifesten der vom Nutzer gewählten Stores. Es gibt keine zentrale Pflichtinstanz, und der zuletzt geladene Stand ist offline nutzbar.
- Beim Veröffentlichen werden Vertrag, Rechte, Lizenz, Herkunft und Testergebnisse maschinell erfasst. Selbst angegebene und unabhängig geprüfte Informationen sind unterscheidbar.
- Eine KI darf Einträge beschreiben, übersetzen und mögliche Dubletten melden. Sie entscheidet nicht über Aufnahme, Zusammenlegung oder Vertrauen.
- Unerfüllte Wünsche können freiwillig und ohne Chat- oder Dokumentinhalte als Bedarf veröffentlicht werden. So sieht die Community, was fehlt.

**Weg eines neuen Subtools**

1. **Suchen:** Gibt es die Fähigkeit bereits?
2. **Kombinieren:** Lässt sie sich aus vorhandenen Subtools zusammensetzen?
3. **Verbessern:** Kann ein vorhandenes Subtool erweitert werden? Dann entsteht ein Änderungsvorschlag an dessen Maintainer.
4. **Neu bauen:** Erst wenn nichts passt, startet der Builder. Wer ein ähnliches Subtool veröffentlicht, begründet kurz, warum es nötig ist.

**Warum sich gemeinsames Entwickeln lohnen soll**

- Der Chat schlägt standardmäßig **ein** passendes Subtool vor. Alternativen sind jederzeit sichtbar und wählbar.
- Die Auswahl folgt offenen Kriterien wie Konformitätstests, Sicherheitsprüfungen, Pflegezustand, benötigten Rechten und Barrierefreiheit. Bezahlte Platzierung ist ausgeschlossen; Nutzer und Stores können eigene Regeln setzen.
- Wer ein vorhandenes Subtool verbessert, erreicht sofort dessen Nutzer. Beiträge bleiben namentlich nachvollziehbar und sollen bei Mitteln aus dem Community-Fonds zählen.
- Mehrere Umsetzungen desselben Vertrags sind austauschbar, etwa eine schnelle und eine besonders sparsame. Nutzer wechseln ohne Datenverlust.

**Schutz vor einem neuen Monopol**

- Verträge und gemeinsame Tooling-Kerne werden offen verwaltet und nicht von einem einzelnen Anbieter kontrolliert. Wer festlegt, was „PDF lesen“ bedeutet und welche Umsetzung Standard ist, hat Einfluss; diese Entscheidungen müssen deshalb öffentlich und anfechtbar sein.
- Verwaiste Subtools können nach einem transparenten Verfahren neue Maintainer bekommen. Neue Maintainer und zusätzliche Rechte werden dem Nutzer angezeigt; mehr Rechte erfordern eine neue Zustimmung.
- Jeder darf im Rahmen der Lizenz abspalten oder einen eigenen Store betreiben. **Doppelte Arbeit lässt sich dadurch verringern, aber nicht vollständig verhindern.**

## 6. KI-gestützter Builder: Finden, Erzeugen, Testen, Teilen

Beispiel: Ein Nutzer hat eine Grafikkarte ohne passenden EvolOS-Treiber.

1. **Erkennen:** Gerät und Revision eindeutig identifizieren.
2. **Suchen:** Lokale, private und föderierte Stores nach passenden, kompatiblen, vertrauenswürdigen Treibern durchsuchen.
3. **Bewerten:** Dokumentation, Lizenz, vorhandene Quelltexte, Firmwarebedarf und realistische Machbarkeit prüfen.
4. **Entwickeln:** Nur mit expliziter Nutzerzustimmung einen isolierten KI-Build-Auftrag starten. Vorhandene Komponenten bevorzugen statt neu erfinden. Neuer Code entsteht standardmäßig in Rust.
5. **Verifizieren:** Statische Analyse, ABI-/Capability-Prüfung, Unit-/Integrationstests, Emulation, Fuzzing, reproduzierbarer Build, unabhängige Review; bei realer Hardware zusätzliche Tests.
6. **Freigeben:** Neue native Treiber nur nach strenger Policy, vorzugsweise in isoliertem Userspace, installieren; keine automatische privilegierte Ausführung von KI-Code.
7. **Teilen:** Nutzer kann Quellcode, Tests und Artefakte nach Lizenz-/IP-Prüfung freiwillig in einem gewählten Store veröffentlichen.
8. **Weiterentwickeln:** Andere Gerätevarianten können eigene kompatible Versionen erhalten.

**Grenze:** Ein fehlender proprietärer GPU-/Mobilfunk-Treiber ist nicht allein durch KI lösbar. Ohne Dokumentation, erlaubte Firmware und Hardwarezugang kann die Aufgabe unlösbar sein. Kein Umgehen von Signatur-/Boot-Sicherheitsmechanismen als Standardfunktion.

Das gleiche Verfahren gilt für Toolings, Subtools, Server, Apps, MCPs, Workflows und Systemdienste. Bei Subtools gilt zuerst der Weg aus dem Servicekatalog: suchen, kombinieren, verbessern, erst dann neu bauen. KI-erstellte Subtools, Server und Apps erhalten eine eigene Zelle und erben keine Rechte der Session, in der sie entstanden sind. Bei Systemupdates sind Review, signierte Releases und Rollback zwingend vorzusehen.

## 7. Sicherheit und Vertrauensmodell

- Microkernel und möglichst kleine Trusted Computing Base.
- Capability-basierte Autorisierung und echte Speicher-/Prozessisolation.
- Zellen als Schadensbegrenzung: ohne Rechte starten, Rechte befristen, Session- und Loop-Zellen nach Gebrauch löschen.
- Herkunft von Daten über Zellen und Speicher hinweg verfolgen.
- WebAssembly schützt nur so gut wie Compiler und Laufzeit; Seitenkanäle (z. B. Spectre) gesondert betrachten.
- Treiber und MCPs standardmäßig ohne Kernelprivilegien; explizite Hardware-/DMA-Grenzen, IOMMU wo vorhanden.
- Signierte Artefakte, überprüfbare Herkunft, Hash-Pinning und kontrollierte Vertrauensanker.
- Keine unkontrollierten Installationen aus fremden Stores; unterschiedliche Vertrauensstufen und lokale Policies.
- Netzwerkendpunkte authentifizieren; Secrets geschützt speichern; sichere Transportverschlüsselung, sobald Netzwerkfunktionen vorhanden sind. Ausnahme: Vom Nutzer bestätigte Modellserver im Heimnetz ohne Verschlüsselung oder Anmeldung (z. B. Ollama in Standardkonfiguration) sind erlaubt, werden aber als ungeschützt gekennzeichnet.
- Prompt-Injection, Supply-Chain-Angriffe, bösartige MCP-Tools, Modell- und Paketmanifeste als Bedrohungen behandeln.
- Trennung zwischen Build-Sandbox, Testumgebung und produktivem System.
- Reproduzierbare Tests in QEMU vor echter Hardware; reale Geräte nur mit Backup/Recovery-Pfad.
- Sicherheitsbehauptungen erst nach nachweisbaren Tests/Audits veröffentlichen.
- Rattle/AnTT und andere formale Verifikation beobachten und für ausgewählte Komponenten evaluieren; **Rattle ist derzeit experimentell und keine Produktionsvoraussetzung**.

## 8. Community, Lizenzen und Finanzierung

### Dauerhafte Zusage

Die Nutzung des Betriebssystems und seiner grundlegenden lokalen Funktionen bleibt für Endanwender kostenlos. Nutzer dürfen eigene Stores anbinden und ohne Zwang zu zentralen Diensten arbeiten.

### Open Source und kommerzielle Beteiligung

- **Lizenzen:** Das Betriebssystem steht unter GPL-3.0-or-later, damit niemand eine geschlossene Version daraus machen kann. Schnittstellen, SDK, Schemas und Verträge stehen unter Apache-2.0, damit Subtools, Server und Apps jede Lizenz nutzen können, auch eine kommerzielle. Texte und Bilder stehen unter CC-BY-4.0. Einzelheiten: [LICENSING.md](LICENSING.md).
- **Kostenlos ist das Betriebssystem, nicht zwingend alles darum herum:** Hosting, Support, einzelne Server oder Subtools dürfen Geld kosten. Sie bleiben optional; EvolOS muss ohne sie funktionieren.
- Eine pauschale verpflichtende Umsatzabgabe für **jede** kommerzielle Nutzung ist mit OSI-Open-Source-Grundsätzen nicht vereinbar. Das Projekt darf diesen Widerspruch nicht durch unklare Lizenzformulierungen kaschieren.
- Verbindliche Erlösbeteiligungen sind stattdessen für **freiwillig genutzte kommerzielle Angebote** möglich: offizieller Marktplatz, gehostete KI-Builds, Enterprise-Services, Zertifizierung, Support, Partnerschaften und entsprechende separate Verträge.
- Private oder alternative Stores dürfen nicht künstlich gesperrt werden, nur um Gebühren durchzusetzen.
- Mögliche, noch nicht beschlossene Beispiele: 5 % Marktplatzgebühr, 2–5 % für ausgewählte kommerzielle Services; **keine festgelegten Preise oder Pflichten**.
- Transparenter Community-Fonds als Ziel; illustrative Verteilung: 50 % Maintainer/Entwickler, 25 % Infrastruktur/Sicherheit, 15 % neue Projekte, 10 % Verwaltung. Noch nicht beschlossen.
- Langfristig Community-Governance/Foundation prüfen; **keine automatische Übertragung von Urheberrechten** durch dieses README.
- Contributor-Regeln, Markenrechte, Governance, Code of Conduct, Security-Disclosure und Finanzierung getrennt dokumentieren.

## 9. Entwicklungsschritte und Akzeptanzkriterien

### Phase 0: Architektur und Toolchain

- ADRs für Kernelmodell, Kernel-Schnittstelle, Zellenmodell, Boot, IPC, ABI, Capability-System, Datenhaltung, Tooling-/Subtool-Modell, Paketschema, Modellrouter und Lizenzstrategie.
- Reproduzierbare Rust-Buildumgebung und QEMU-Testharness.
- Dokumentierte Threat Models und Hardware-/Firmware-Annahmen.
- **Done:** CI kann einen minimalen Kernel bauen und einen automatisierten Boot-Test starten.

### Phase 1: Eigenes bootfähiges OS

- x86-64 UEFI, eigener Rust-`no_std`-Kernel, serielle Ausgabe, Exception-/Panic-Handling, Speicherverwaltung, Timer, einfacher Scheduler/IPC.
- Keine Abhängigkeit von einem Linux-/BSD-Kernel im **Zielimage**.
- **Done:** QEMU bootet reproduzierbar bis `ai>`; Kernel meldet Version und Hardwareinventar; Tests erkennen Panic/Timeout.

### Phase 2: Isolierte Dienste und Netzwerk

- Erste Zellen als isolierte Userspace-Prozesse; dieselben Dienste laufen auch in der Simulation der Kernel-Schnittstelle.
- Capability-IPC, VirtIO-Netzwerktreiber, minimaler Netzwerkstack, sichere Remote-Kommunikation.
- Erstes signiertes Beispielpaket mit Installation, Neustart und Rollback.
- **Done:** QEMU-Gast kommuniziert mit lokalem Testserver; unberechtigter Zugriff wird nachweislich abgelehnt; eine Zelle ohne Rechte erreicht weder Netzwerk noch andere Zellen.

### Phase 3: Remote-LLM und MCP

- Session- und Loop-Zellen, WebAssembly-Host.
- Suche nach Modellservern im eigenen Subnetz, Bestätigung durch den Nutzer und manuelle Eingabe einer Adresse.
- Konsole, LLM-Adapter, deterministischer Router, erster MCP-Client und lokaler MCP-Testserver.
- Keine Zugangsdaten im Image; Secrets und Egress explizit verwalten.
- **Done:** Nutzer stellt eine Anfrage, erhält Antwort von einem konfigurierten Remote-LLM und kann einen freigegebenen MCP-Tool-Call ausführen; verbotene Calls werden blockiert. Ein Modellserver im Testnetz wird gefunden, aber erst nach Bestätigung verwendet.

### Phase 4: Lokales LLM

- Geeignete kompakte Inferenzruntime portieren, kleines quantisiertes Modell laden, Offline-Chat und Tool-Calling messen.
- RAM-/CPU-Budget und tatsächliche Latenzen dokumentieren. 1B–3B ist ein Suchbereich, keine garantierte Hardwareanforderung.
- **Done:** Auf einer definierten Referenzmaschine funktioniert Chat ohne Netzwerk; Tool-Aufrufe sind durch den Host kontrolliert. Fällt das Modell im Heimnetz aus, übernimmt das lokale Modell sichtbar; ohne Freigabe werden keine Daten an die Cloud gesendet.

### Phase 5: Nutzerdaten und Geräte-Cache

- Datendienst, verschlüsselter Cache, Ausgangspuffer, Versionierung und ein erstes Backend für den Hauptspeicher.
- **Done:** Zwei QEMU-Gäste desselben Nutzers sehen dieselben Daten; Offline-Änderungen werden nach erneuter Verbindung übertragen; ein Konflikt erhält beide Versionen; das Löschen eines vollständig übertragenen Geräts verursacht keinen Datenverlust.

### Phase 6: Föderierter Store, Servicekatalog und Builder

- Store-Protokoll, Manifest-Schema, Signaturen, mehrere Quellen, Offline-Cache, Konfliktauflösung, Vertrauenspolitik.
- Servicekatalog aus mindestens zwei Stores; als erster Nachweis ein kleines Text-Tooling mit offenem Format, zwei Subtools und einer daraus zusammengestellten Arbeitsfläche.
- KI-Builder als **separater**, isolierter Entwicklungsdienst; erste Demo an einem einfachen VirtIO-Gerät oder einer ungefährlichen WASM-Anwendung.
- **Done:** Paket aus gewähltem Store suchen, prüfen, installieren, zurückrollen; generiertes Paket wird erst nach Tests und expliziter Freigabe geteilt. Ein per Chat angefragtes Subtool wird einmalig aktiviert und danach samt Rechten entfernt; das Dokument bleibt lesbar. Dasselbe Subtool funktioniert in zwei verschiedenen Arbeitsflächen. Zwei Umsetzungen desselben Vertrags sind austauschbar.

### Phase 7: Physische Hardware und weitere Architekturen

- Älteren Intel-Mac (vorzugsweise Mac mini 2012) per USB testen, ohne vorhandene Installation zu überschreiben.
- ARM64-Port auf dokumentiertem Board; später RISC-V und ausgewählte Mobilgeräte.
- **Done:** Pro Plattform reproduzierbarer Boot- und Hardwaretestbericht, bekannte Einschränkungen, Recovery-Anleitung.

**Zeitangaben sind bewusst keine Zusagen.** Ein eigenes Netzwerk-/Treiber-/Inferenz-Ökosystem kann erheblich länger dauern als ein einfacher Kernel-Prototyp.

## 10. Agenten-Arbeitsanweisung

Ein Coding-Agent soll dieses README als Produktziel verwenden und **inkrementell, testgetrieben** arbeiten.

1. Zuerst Repository, Toolchain und Hardware-/QEMU-Annahmen prüfen; keine fertige Implementierung behaupten.
2. Mit **Phase 0 und Phase 1** beginnen. Nicht ungefragt einen Linux-Kernel, eine fertige Linux-Distribution oder FreeBSD als Ziel-OS einsetzen.
3. Kleine, überprüfbare Änderungen mit klaren Commit-/PR-Grenzen; Architekturentscheidungen als `docs/adr/` dokumentieren.
4. Für jeden Meilenstein Build-, Boot- und Negativtests hinzufügen; Testausgaben und bekannte Grenzen festhalten.
5. Treiber, Modellrouter, Store und MCP-Host über klar versionierte Schnittstellen entkoppeln.
6. Keine proprietären Firmwaredateien oder Modellgewichte ohne nachgewiesene Rechte ins Repository aufnehmen.
7. Kein ungeprüfter, KI-generierter Code mit Kernelrechten. Keine gefährlichen Shell-/Netzwerkaktionen ohne Berechtigungsprüfung.
8. Tests nicht abschwächen, um grüne Ergebnisse zu erzeugen; unabhängige Verifikation bevorzugen.
9. Offene Architekturfragen als Issues/ADRs kennzeichnen statt stillschweigend als entschieden auszugeben.
10. Bei jeder Lieferung angeben: implementiert, getestet, nicht getestet, Risiken, nächste Schritte.

### Erstes konkretes Arbeitspaket

Erstelle ein minimales, selbst bootendes x86-64-UEFI-Rust-`no_std`-Kernelprojekt mit QEMU-Boot-Test, serieller Ausgabe `EvolOS 0.1` und `ai>`-Prompt (zunächst ohne echte LLM-Funktion), dokumentierter Buildanleitung und CI. **Keine weiteren Features vorziehen**, bevor dieser Bootpfad stabil ist.

## 11. Vorgeschlagene Repository-Struktur

```text
EvolOS/
  README.md               # kurze englische Fassung
  README_de.md            # deutsche Übersetzung des Plans
  LICENSE                 # GPL-3.0
  LICENSES/               # weitere Lizenztexte
  LICENSING.md
  CONTRIBUTING.md
  SECURITY.md             # später
  docs/
    plan.md               # vollständige Beschreibung (Englisch)
    architecture/
    adr/
    threat-model/
    hardware/
    protocols/
  kernel/
  hal/
    x86_64/
    aarch64/
    riscv64/
  kernel-api/             # schmale Schnittstelle und Simulation
  services/
    device-manager/
    capability-manager/
    cell-manager/
    data-service/
    package-manager/
    store-client/
    service-catalog/
    ui-shell/
    mcp-host/
    llm-router/
    model-runtime/
  runtimes/
    wasm/
  sdk/
  schemas/
  tools/
    builder/
  tests/
    qemu/
    integration/
    security/
  examples/
  .github/workflows/
```

Dies ist eine **Zielstruktur**, kein Auftrag, sofort alle leeren Module anzulegen.

## 12. Offene Entscheidungen

- Endgültiger Projektname und Markenstrategie.
- Rechtliche Prüfung der Lizenzkombination und genaue Formulierung für Programme, die nur die veröffentlichten Schnittstellen nutzen; spätestens vor der ersten stabilen Schnittstelle.
- Genaues Kernel-/Userspace-Prozessmodell, IPC, ABI, Capability-Repräsentation und Update-/Recovery-Design.
- Kriterien, nach denen der eigene Kernel durch eine Alternative wie seL4 ersetzt würde.
- Zellen: Granularität der Rechte, Regeln für Nutzerbestätigungen, Darstellung der Datenherkunft und Einsatz von Mini-VMs.
- Anmeldung und Schlüssel: Ableitung aus einem Login, eigene Geräteschlüssel oder eine Kombination; Wiederherstellung bei vergessenem Passwort oder Verlust aller Geräte. Eine Lösung ohne Zwangskonto ist Voraussetzung.
- Datenhaltung: Synchronisationsprotokoll, erstes Backend und Suche über verschlüsselte Daten.
- Konkrete Inferenzengine und erstes lokales Modell nach Benchmarks.
- Netzwerk-/TLS-/Krypto-Bibliotheken und Portierungsstrategie.
- MCP-Spezifikationsversion und Host-Sicherheitsprofil.
- Paketformat, Signatur-/Trust-Root-System, Store-Föderationsprotokoll und dezentrale Discovery.
- WASM-Runtime und Host-API sowie die Sprachen, für die es zuerst ein SDK gibt.
- Toolings und Subtools: Zuschnitt der ersten Toolings, Größe einzelner Subtools, offene Dokumentformate, Beschreibungssprache für Oberflächen und Arbeitsflächen sowie Zusammenspiel mehrerer Subtools im selben Dokument.
- Servicekatalog: Verwaltung der Verträge, Kriterien für die Standardauswahl, Erkennung von Dubletten und Übergabe verwaister Subtools.
- Server: Freigabe von Ports, Erreichbarkeit aus dem Internet und Betrieb auf Geräten, die nicht dauerhaft laufen.
- Governance- und Community-Fonds-Struktur; Erlösbeteiligung nur für vereinbarte Dienste.
- Erste physische Testhardware und zulässige Firmware.
- Ob und unter welchen Freigaberegeln KI später Systemdienste selbst aktualisieren darf.

## 13. Was EvolOS ausdrücklich nicht verspricht

- Keine automatische Unterstützung aller GPUs, Smartphones oder Macs.
- Keine Garantie, dass KI proprietäre Treiber ohne Dokumentation erzeugen kann.
- Keine Sicherheit allein durch Rust, WebAssembly, Signaturen oder formale Beweise.
- Kein vollständiger Schutz vor Prompt-Injection: Zellen begrenzen den Schaden, verhindern aber keinen Missbrauch bereits erteilter Rechte.
- Keine automatische Portierbarkeit nativer Treiber durch WASM.
- Keine universelle kommerzielle Abgabepflicht unter einer OSI-konformen Lizenz.
- Kein vollständig lokales LLM auf jeder Kleinsthardware.
- Kein Verbot konkurrierender Lösungen und keine Garantie, dass nie doppelt entwickelt wird.
- Keine produktive Einsatzreife vor Audits, Tests und dokumentierter Hardwarevalidierung.

## 14. Definition des langfristigen Erfolgs

Ein Nutzer kann EvolOS auf unterstützter Hardware starten, ohne Anbieterbindung mit einem Modell auf dem Gerät oder im eigenen Netz interagieren, weitere Modelle und MCPs sicher nutzen, von allen eigenen Geräten auf seine Daten zugreifen, Arbeitsflächen per Chat aus gemeinsamen Subtools zusammenstellen, Software und Treiber aus selbst gewählten föderierten Stores beziehen und fehlende Komponenten mithilfe eines kontrollierten KI-Builders entwickeln lassen. Die Community kann diese Ergebnisse nachvollziehbar prüfen, verbessern und teilen. Das System bleibt für Endanwender kostenlos, während freiwillige kommerzielle Angebote seine nachhaltige Weiterentwicklung finanzieren.
